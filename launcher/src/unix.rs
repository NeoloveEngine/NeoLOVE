//! Files and processes on Linux and macOS. Paths are NUL-terminated.
use super::Result;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char, c_int};

pub type Path = Vec<u8>;

static mut ARGUMENTS: *const *const c_char = core::ptr::null();

#[unsafe(no_mangle)]
extern "C" fn main(_count: c_int, arguments: *const *const c_char) -> c_int {
    unsafe { ARGUMENTS = arguments };
    super::main()
}

pub fn report(error: &str) {
    for part in ["NeoLOVE launch error: ", error, "\n"] {
        unsafe { libc::write(2, part.as_ptr().cast(), part.len()) };
    }
}

pub struct File(c_int);

impl File {
    pub fn open(path: &Path) -> Result<Self> {
        let file = unsafe { libc::open(path.as_ptr().cast(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if file < 0 {
            Err("could not open the game's own file")
        } else {
            Ok(Self(file))
        }
    }

    pub fn length(&self) -> Result<u64> {
        let length = unsafe { libc::lseek(self.0, 0, libc::SEEK_END) };
        u64::try_from(length).map_err(|_| "could not read the game's own file")
    }

    pub fn read_at(&self, mut offset: u64, mut buffer: &mut [u8]) -> Result<()> {
        while !buffer.is_empty() {
            let read = unsafe {
                libc::pread(
                    self.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    offset as libc::off_t,
                )
            };
            if read < 0 && interrupted() {
                continue;
            }
            if read <= 0 {
                return Err("could not read the game's own file");
            }
            offset += read as u64;
            buffer = &mut buffer[read as usize..];
        }
        Ok(())
    }

    fn write(&self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            let written = unsafe { libc::write(self.0, bytes.as_ptr().cast(), bytes.len()) };
            if written < 0 && interrupted() {
                continue;
            }
            if written <= 0 {
                return Err("could not write the game's engine; is the disk full?");
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}

fn error_number() -> c_int {
    #[cfg(target_os = "macos")]
    unsafe {
        *libc::__error()
    }
    #[cfg(not(target_os = "macos"))]
    unsafe {
        *libc::__errno_location()
    }
}

fn interrupted() -> bool {
    error_number() == libc::EINTR
}

fn variable(name: &CStr) -> Option<&'static [u8]> {
    let value = unsafe { libc::getenv(name.as_ptr()) };
    if value.is_null() {
        return None;
    }
    let value = unsafe { CStr::from_ptr(value) }.to_bytes();
    (!value.is_empty()).then_some(value)
}

fn set_variable(name: &CStr, value: &[u8]) {
    unsafe { libc::setenv(name.as_ptr(), value.as_ptr().cast(), 1) };
}

fn join(parts: &[&[u8]]) -> Path {
    let mut path = parts.concat();
    path.push(0);
    path
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // The replacement is a crate of its own.
pub fn launcher_path() -> Result<Path> {
    let mut found = alloc::vec![0u8; libc::PATH_MAX as usize];
    let mut size = found.len() as u32;
    let mut resolved = alloc::vec![0u8; libc::PATH_MAX as usize];
    unsafe {
        if libc::_NSGetExecutablePath(found.as_mut_ptr().cast(), &mut size) != 0
            || libc::realpath(found.as_ptr().cast(), resolved.as_mut_ptr().cast()).is_null()
        {
            return Err("could not find the game's own file");
        }
    }
    Ok(resolved)
}

#[cfg(not(target_os = "macos"))]
pub fn launcher_path() -> Result<Path> {
    let mut path = alloc::vec![0u8; libc::PATH_MAX as usize];
    let length = unsafe {
        libc::readlink(
            c"/proc/self/exe".as_ptr(),
            path.as_mut_ptr().cast(),
            path.len() - 1,
        )
    };
    if length <= 0 {
        return Err("could not find the game's own file");
    }
    Ok(path)
}

fn cache_folder() -> Path {
    #[cfg(target_os = "macos")]
    if let Some(home) = variable(c"HOME") {
        return join(&[home, b"/Library/Caches/NeoLOVE/runtimes"]);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(cache) = variable(c"XDG_CACHE_HOME") {
            return join(&[cache, b"/neolove/runtimes"]);
        }
        if let Some(home) = variable(c"HOME") {
            return join(&[home, b"/.cache/neolove/runtimes"]);
        }
    }
    join(&[variable(c"TMPDIR").unwrap_or(b"/tmp"), b"/neolove-runtimes"])
}

fn create_folders(path: &mut Path) {
    for index in 1..path.len() {
        if path[index] == b'/' || path[index] == 0 {
            let separator = core::mem::replace(&mut path[index], 0);
            unsafe { libc::mkdir(path.as_ptr().cast(), 0o777) };
            path[index] = separator;
        }
    }
}

/// The path of the cached file `name`, which `create` writes if it is missing.
pub fn cached(
    name: &[u8],
    create: impl FnOnce(&mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>,
) -> Result<Path> {
    let mut folder = cache_folder();
    let target = join(&[&folder[..folder.len() - 1], b"/", name]);
    let exists = || unsafe { libc::access(target.as_ptr().cast(), libc::X_OK) } == 0;
    if exists() {
        return Ok(target);
    }
    create_folders(&mut folder);
    // Written under another name first, so that a game that starts at the same
    // time never sees half a file.
    let mut temporary = join(&[&target[..target.len() - 1], b".XXXXXX"]);
    let descriptor = unsafe { libc::mkstemp(temporary.as_mut_ptr().cast()) };
    if descriptor < 0 {
        return Err("could not create the cache for the game's engine");
    }
    let file = File(descriptor);
    let result = create(&mut |bytes| file.write(bytes)).and_then(|()| {
        if unsafe { libc::fchmod(descriptor, 0o755) } == 0 {
            Ok(())
        } else {
            Err("could not make the game's engine executable")
        }
    });
    drop(file);
    let moved = result.is_ok()
        && unsafe { libc::rename(temporary.as_ptr().cast(), target.as_ptr().cast()) } == 0;
    if !moved {
        unsafe { libc::unlink(temporary.as_ptr().cast()) };
    }
    result?;
    if moved || exists() {
        Ok(target)
    } else {
        Err("could not cache the game's engine")
    }
}

/// The engine changes to the project's folder before Steam starts, so pass on
/// the App ID in the file next to the game.
#[cfg(target_os = "linux")]
fn pass_on_steam_app(launcher: &Path) {
    if variable(c"SteamAppId").is_some() {
        return;
    }
    let folder = launcher.iter().rposition(|byte| *byte == b'/').unwrap_or(0);
    let Ok(file) = File::open(&join(&[&launcher[..folder], b"/steam_appid.txt"])) else {
        return;
    };
    let mut contents = [0; 32];
    let Some(length) = file
        .length()
        .ok()
        .filter(|length| *length < contents.len() as u64)
    else {
        return;
    };
    if file.read_at(0, &mut contents[..length as usize]).is_err() {
        return;
    }
    let digits = contents[..length as usize].trim_ascii();
    let app = core::str::from_utf8(digits)
        .ok()
        .and_then(|text| text.parse::<u32>().ok());
    if app.is_some_and(|app| app != 0) {
        let value = join(&[digits]);
        for name in [c"SteamAppId", c"SteamGameId", c"SteamOverlayGameId"] {
            if variable(name).is_none() {
                set_variable(name, &value);
            }
        }
    }
}

pub fn start(engine: &Path, launcher: &Path) -> Result<i32> {
    #[cfg(target_os = "linux")]
    pass_on_steam_app(launcher);
    set_variable(c"NEOLOVE_LAUNCHER_PATH", launcher);
    let mut arguments = alloc::vec![engine.as_ptr().cast::<c_char>()];
    unsafe {
        let mut argument = ARGUMENTS;
        // The first one is this program.
        while !(*argument).is_null() {
            argument = argument.add(1);
            arguments.push(*argument);
        }
        if arguments.len() == 1 {
            arguments.push(core::ptr::null());
        }
        libc::execv(engine.as_ptr().cast(), arguments.as_ptr());
    }
    Err("could not start the game's engine")
}
