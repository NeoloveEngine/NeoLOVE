//! Files and processes on Windows. Paths are NUL-terminated UTF-16.
use super::Result;
use alloc::vec::Vec;
use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_ALWAYS, CreateDirectoryW, CreateFileW, DeleteFileW, FILE_ATTRIBUTE_NORMAL, FILE_BEGIN,
    FILE_SHARE_READ, GetFileAttributesW, GetFileSizeEx, GetTempPathW, INVALID_FILE_ATTRIBUTES,
    MOVEFILE_REPLACE_EXISTING, MoveFileExW, OPEN_EXISTING, ReadFile, SetFilePointerEx, WriteFile,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Environment::{
    GetCommandLineW, GetEnvironmentVariableW, SetEnvironmentVariableW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

pub type Path = Vec<u16>;

#[unsafe(no_mangle)]
extern "C" fn main(_count: i32, _arguments: *const *const u8) -> i32 {
    super::main()
}

fn wide(text: &str) -> Path {
    text.encode_utf16().chain([0]).collect()
}

pub fn report(error: &str) {
    // A game has no console to print to.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(error).as_ptr(),
            wide("NeoLOVE launch error").as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

pub struct File(HANDLE);

impl File {
    pub fn open(path: &Path) -> Result<Self> {
        Self::create(path, GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING)
            .ok_or("could not open the game's own file")
    }

    fn create(path: &Path, access: u32, share: u32, disposition: u32) -> Option<Self> {
        let file = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                share,
                null(),
                disposition,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        (file != INVALID_HANDLE_VALUE).then_some(Self(file))
    }

    pub fn length(&self) -> Result<u64> {
        let mut length = 0;
        if unsafe { GetFileSizeEx(self.0, &mut length) } == 0 {
            return Err("could not read the game's own file");
        }
        Ok(length as u64)
    }

    pub fn read_at(&self, offset: u64, mut buffer: &mut [u8]) -> Result<()> {
        const FAILED: &str = "could not read the game's own file";
        if unsafe { SetFilePointerEx(self.0, offset as i64, null_mut(), FILE_BEGIN) } == 0 {
            return Err(FAILED);
        }
        while !buffer.is_empty() {
            let mut read = 0;
            let size = buffer.len().min(1 << 30) as u32;
            let done =
                unsafe { ReadFile(self.0, buffer.as_mut_ptr(), size, &mut read, null_mut()) };
            if done == 0 || read == 0 {
                return Err(FAILED);
            }
            buffer = &mut buffer[read as usize..];
        }
        Ok(())
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut written = 0;
        let size = bytes.len() as u32;
        let done = unsafe { WriteFile(self.0, bytes.as_ptr(), size, &mut written, null_mut()) };
        if done == 0 || written != size {
            return Err("could not write the game's engine; is the disk full?");
        }
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn launcher_path() -> Result<Path> {
    let mut path = alloc::vec![0u16; 1 << 15];
    let length =
        unsafe { GetModuleFileNameW(null_mut(), path.as_mut_ptr(), path.len() as u32) } as usize;
    if length == 0 || length >= path.len() {
        return Err("could not find the game's own file");
    }
    path.truncate(length + 1);
    Ok(path)
}

/// Without a separator at its end.
fn cache_folder() -> Path {
    let mut path = alloc::vec![0u16; 1 << 15];
    let size = path.len() as u32;
    let mut length =
        unsafe { GetEnvironmentVariableW(wide("LOCALAPPDATA").as_ptr(), path.as_mut_ptr(), size) };
    let mut folder = "\\NeoLOVE\\runtimes";
    if length == 0 || length >= size {
        length = unsafe { GetTempPathW(size, path.as_mut_ptr()) };
        // The temporary folder's path ends in a separator.
        folder = "neolove-runtimes";
    }
    path.truncate(length as usize);
    path.extend(wide(folder));
    path
}

fn create_folders(path: &mut Path) {
    for index in 1..path.len() {
        if path[index] == u16::from(b'\\') || path[index] == 0 {
            let separator = core::mem::replace(&mut path[index], 0);
            unsafe { CreateDirectoryW(path.as_ptr(), null()) };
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
    let mut stem = folder.clone();
    stem.pop();
    stem.push(u16::from(b'\\'));
    stem.extend(name.iter().map(|byte| u16::from(*byte)));
    let mut target = stem.clone();
    target.extend(wide(".exe"));
    let exists = || unsafe { GetFileAttributesW(target.as_ptr()) } != INVALID_FILE_ATTRIBUTES;
    if exists() {
        return Ok(target);
    }
    create_folders(&mut folder);
    // Written under another name first, so that a game that starts at the same
    // time never sees half a file.
    let mut temporary = stem;
    temporary.push(u16::from(b'.'));
    let mut process = unsafe { GetCurrentProcessId() };
    while process > 0 {
        temporary.push(u16::from(b'0') + (process % 10) as u16);
        process /= 10;
    }
    temporary.extend(wide(".tmp"));
    let file = File::create(&temporary, GENERIC_WRITE, 0, CREATE_ALWAYS)
        .ok_or("could not create the cache for the game's engine")?;
    let result = create(&mut |bytes| file.write(bytes));
    drop(file);
    let moved = result.is_ok()
        && unsafe {
            MoveFileExW(
                temporary.as_ptr(),
                target.as_ptr(),
                MOVEFILE_REPLACE_EXISTING,
            )
        } != 0;
    if !moved {
        unsafe { DeleteFileW(temporary.as_ptr()) };
    }
    result?;
    if moved || exists() {
        Ok(target)
    } else {
        Err("could not cache the game's engine")
    }
}

pub fn start(engine: &Path, launcher: &Path) -> Result<i32> {
    const FAILED: &str = "could not start the game's engine";
    unsafe {
        SetEnvironmentVariableW(wide("NEOLOVE_LAUNCHER_PATH").as_ptr(), launcher.as_ptr());
        // CreateProcessW may write to the command line, so give it a copy.
        let original = GetCommandLineW();
        let mut length = 0;
        while *original.add(length) != 0 {
            length += 1;
        }
        let mut arguments = core::slice::from_raw_parts(original, length + 1).to_vec();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: GetStdHandle(STD_INPUT_HANDLE),
            hStdOutput: GetStdHandle(STD_OUTPUT_HANDLE),
            hStdError: GetStdHandle(STD_ERROR_HANDLE),
            ..core::mem::zeroed()
        };
        let mut process: PROCESS_INFORMATION = core::mem::zeroed();
        let started = CreateProcessW(
            engine.as_ptr(),
            arguments.as_mut_ptr(),
            null(),
            null(),
            1,
            0,
            null(),
            null(),
            &startup,
            &mut process,
        );
        if started == 0 {
            return Err(FAILED);
        }
        CloseHandle(process.hThread);
        WaitForSingleObject(process.hProcess, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(process.hProcess, &mut code);
        CloseHandle(process.hProcess);
        Ok(code as i32)
    }
}
