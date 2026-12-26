//! What apps ask of the desktop besides windows: the clipboard, other
//! programs, notifications and command-line arguments.

use super::bitmap::Bitmap;
use mlua::Function;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

/// The system clipboard; headless tests have one of their own.
pub(super) enum Clipboard {
    System(Option<arboard::Clipboard>),
    Test {
        text: String,
        picture: Option<Bitmap>,
    },
}

impl Clipboard {
    pub(super) fn new(testing: bool) -> Self {
        if testing {
            Self::Test {
                text: String::new(),
                picture: None,
            }
        } else {
            Self::System(None)
        }
    }

    fn open(slot: &mut Option<arboard::Clipboard>) -> Result<&mut arboard::Clipboard, String> {
        if slot.is_none() {
            *slot = Some(arboard::Clipboard::new().map_err(|error| format!("the clipboard is not available: {error}"))?);
        }
        slot.as_mut().ok_or_else(|| "the clipboard is not available".to_string())
    }

    /// Nothing when the clipboard holds something other than text.
    pub(super) fn text(&mut self) -> Result<String, String> {
        match self {
            Self::Test { text, .. } => Ok(text.clone()),
            Self::System(slot) => match Self::open(slot)?.get_text() {
                Ok(text) => Ok(text),
                Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
                Err(error) => Err(format!("could not read the clipboard: {error}")),
            },
        }
    }

    pub(super) fn set_text(&mut self, new: &str) -> Result<(), String> {
        match self {
            Self::Test { text, picture } => {
                *text = new.to_string();
                *picture = None;
                Ok(())
            }
            Self::System(slot) => Self::open(slot)?
                .set_text(new)
                .map_err(|error| format!("could not write to the clipboard: {error}")),
        }
    }

    pub(super) fn picture(&mut self) -> Result<Option<Bitmap>, String> {
        match self {
            Self::Test { picture, .. } => Ok(picture.clone()),
            Self::System(slot) => match Self::open(slot)?.get_image() {
                Ok(image) => Ok(Some(Bitmap {
                    width: image.width as u32,
                    height: image.height as u32,
                    rgba: image.bytes.into_owned(),
                })),
                Err(arboard::Error::ContentNotAvailable) => Ok(None),
                Err(error) => Err(format!("could not read the clipboard: {error}")),
            },
        }
    }

    pub(super) fn set_picture(&mut self, new: Bitmap) -> Result<(), String> {
        match self {
            Self::Test { text, picture } => {
                text.clear();
                *picture = Some(new);
                Ok(())
            }
            Self::System(slot) => Self::open(slot)?
                .set_image(arboard::ImageData {
                    width: new.width as usize,
                    height: new.height as usize,
                    bytes: new.rgba.into(),
                })
                .map_err(|error| format!("could not write to the clipboard: {error}")),
        }
    }
}

/// What a program that ran left behind.
pub(super) struct Finished {
    /// `None` when it was stopped.
    pub(super) code: Option<i32>,
    pub(super) output: String,
    pub(super) errors: String,
}

/// A program started by `forms.run`.
pub(super) struct Process {
    pub(super) id: u64,
    pub(super) callback: Option<Function>,
    child: Arc<Mutex<Child>>,
    done: Receiver<Finished>,
}

/// Start `program` without waiting for it. No shell sees the arguments.
pub(super) fn start(
    id: u64,
    program: &str,
    args: &[String],
    folder: &Path,
    callback: Option<Function>,
) -> Result<Process, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashes up.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not run {program:?}: {error}"))?;
    let (output, errors) = (child.stdout.take(), child.stderr.take());
    let child = Arc::new(Mutex::new(child));
    let (sender, done) = channel();
    let watched = child.clone();
    std::thread::spawn(move || {
        fn read(stream: Option<impl Read>) -> String {
            let mut bytes = Vec::new();
            if let Some(mut stream) = stream {
                let _ = stream.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
        let errors = std::thread::spawn(move || read(errors));
        let output = read(output);
        let errors = errors.join().unwrap_or_default();
        // Its output ended, but it may still run; leave the lock free so that
        // it can be stopped.
        let code = loop {
            let status = watched.lock().map(|mut child| child.try_wait());
            match status {
                Ok(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Ok(Ok(Some(status))) => break status.code(),
                _ => break None,
            }
        };
        let _ = sender.send(Finished { code, output, errors });
    });
    Ok(Process {
        id,
        callback,
        child,
        done,
    })
}

impl Process {
    /// What it left, once it has ended.
    pub(super) fn poll(&self) -> Option<Finished> {
        match self.done.try_recv() {
            Ok(finished) => Some(finished),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Finished {
                code: None,
                output: String::new(),
                errors: String::new(),
            }),
        }
    }

    pub(super) fn stop(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

/// Run a helper program of the desktop and forget it.
fn launch(program: &str, args: &[&str]) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// "https://...", "mailto:...": something with a scheme, not a path.
pub(super) fn is_address(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        // One letter is a Windows drive.
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// Open a web address, a file or a folder with the program the user chose for
/// it.
pub(super) fn open(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                window: *mut std::ffi::c_void,
                verb: *const u16,
                file: *const u16,
                parameters: *const u16,
                folder: *const u16,
                show: i32,
            ) -> isize;
        }
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(target));
        // SAFETY: NUL-terminated strings that outlive the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        return if result > 32 {
            Ok(())
        } else {
            Err(format!("Windows could not open {target:?} (code {result})"))
        };
    }
    #[cfg(not(windows))]
    {
        // A leading dash would be read as an option.
        if target.starts_with('-') {
            return Err(format!("{target:?} is not an address or a file"));
        }
        launch(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, &[target])
    }
}

/// A notification from the desktop, where the toolkit has none of its own.
pub(super) fn notify(title: &str, text: &str) {
    let result = if cfg!(target_os = "macos") {
        let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        let script = format!("display notification {} with title {}", quote(text), quote(title));
        launch("osascript", &["-e", &script])
    } else {
        launch("notify-send", &["--", title, text])
    };
    if let Err(error) = result {
        eprintln!("NeoLOVE: no notification was shown: {error}");
    }
}

static ARGUMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The app's own command-line arguments: all of them for an exported app,
/// those after `--` when the engine runs a project.
pub(crate) fn set_arguments(arguments: Vec<String>) {
    if let Ok(mut slot) = ARGUMENTS.lock() {
        *slot = arguments;
    }
}

pub(super) fn arguments() -> Vec<String> {
    ARGUMENTS.lock().map(|arguments| arguments.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_told_from_paths() {
        assert!(is_address("https://example.com"));
        assert!(is_address("mailto:someone@example.com"));
        for path in ["C:\\notes.txt", "notes/today.txt", "/tmp/a:b", "a b:c"] {
            assert!(!is_address(path), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_run_without_waiting_and_can_be_stopped() {
        let here = std::env::temp_dir();
        let wait = |process: &Process| {
            for _ in 0..500 {
                if let Some(finished) = process.poll() {
                    return finished;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("it never ended");
        };
        let args = ["-c", "echo out; echo err >&2; exit 3"].map(String::from);
        let finished = wait(&start(1, "sh", &args, &here, None).unwrap());
        assert_eq!(
            (finished.code, finished.output.as_str(), finished.errors.as_str()),
            (Some(3), "out\n", "err\n")
        );
        let sleeper = start(2, "sleep", &["60".to_string()], &here, None).unwrap();
        assert!(sleeper.poll().is_none());
        sleeper.stop();
        assert_eq!(wait(&sleeper).code, None);
        assert!(start(3, "no-such-program-here", &[], &here, None).err().unwrap().contains("no-such-program"));
    }
}
