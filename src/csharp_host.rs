//! hostfxr bootstrap only. The CLR stays loaded for the engine process lifetime;
//! each game is opened in a separately collectible AssemblyLoadContext.
use std::{
    ffi::{CStr, CString, c_void},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[cfg(windows)]
type Char = u16;
#[cfg(not(windows))]
type Char = u8;
#[repr(C)]
#[derive(Default)]
pub(crate) struct Session {
    pub id: u64,
    pub dispatch: usize,
    error: *const i8,
}
type Open = unsafe extern "C" fn(*const i8, u64, usize, *mut Session);
type Close = unsafe extern "C" fn(u64, *const i8);
type Load = unsafe extern "system" fn(
    *const Char,
    *const Char,
    *const Char,
    *const Char,
    *const c_void,
    *mut *mut c_void,
) -> i32;
pub(crate) struct Host {
    _library: libloading::Library,
    open: Open,
    close: Close,
    _collect: unsafe extern "C" fn() -> u64,
    #[cfg(test)]
    collect_session: unsafe extern "C" fn(u64) -> u64,
}
static HOST: Mutex<Option<Arc<Host>>> = Mutex::new(None);
fn chars(text: &str) -> Result<Vec<Char>, String> {
    if text.contains('\0') {
        return Err(".NET host path contains a null byte".into());
    }
    #[cfg(windows)]
    {
        Ok(text.encode_utf16().chain([0]).collect())
    }
    #[cfg(not(windows))]
    {
        Ok(text.bytes().chain([0]).collect())
    }
}
fn hostfxr() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("NEOLOVE_HOSTFXR") {
        return Ok(path.into());
    }
    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("DOTNET_ROOT") {
        roots.push(PathBuf::from(root));
    }
    roots.extend(crate::csharp_runtime::sdk_roots()?);
    let filename = if cfg!(windows) {
        "hostfxr.dll"
    } else if cfg!(target_os = "macos") {
        "libhostfxr.dylib"
    } else {
        "libhostfxr.so"
    };
    let mut candidates = Vec::new();
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(root.join("host/fxr")) {
            for entry in entries.flatten() {
                let path = entry.path().join(filename);
                if path.is_file() {
                    let version: Vec<u64> = entry
                        .file_name()
                        .to_string_lossy()
                        .split('.')
                        .map(|p| p.parse().unwrap_or(0))
                        .collect();
                    candidates.push((version, path));
                }
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates
        .pop()
        .map(|(_, path)| path)
        .ok_or_else(|| "Could not find hostfxr; set NEOLOVE_HOSTFXR to its library path".into())
}
impl Host {
    pub(crate) fn get() -> Result<Arc<Self>, String> {
        let mut slot = HOST.lock().map_err(|e| e.to_string())?;
        if let Some(host) = &*slot {
            return Ok(host.clone());
        }
        let (assembly, config) = crate::csharp_runtime::prepare_host()?;
        // SAFETY: exact signatures are from hostfxr.h/coreclr_delegates.h. The
        // library is retained in Host and the global slot keeps it loaded.
        let host = unsafe {
            let library = libloading::Library::new(hostfxr()?).map_err(|e| e.to_string())?;
            type Init = unsafe extern "C" fn(*const Char, *const c_void, *mut *mut c_void) -> i32;
            type Delegate = unsafe extern "C" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
            type Finish = unsafe extern "C" fn(*mut c_void) -> i32;
            let init: Init = *library
                .get(b"hostfxr_initialize_for_runtime_config\0")
                .map_err(|e| e.to_string())?;
            let get: Delegate = *library
                .get(b"hostfxr_get_runtime_delegate\0")
                .map_err(|e| e.to_string())?;
            let finish: Finish = *library.get(b"hostfxr_close\0").map_err(|e| e.to_string())?;
            let mut context = std::ptr::null_mut();
            let code = init(
                chars(&config.to_string_lossy())?.as_ptr(),
                std::ptr::null(),
                &mut context,
            );
            if code < 0 || context.is_null() {
                return Err(format!(
                    "hostfxr initialization failed: 0x{:08x}",
                    code as u32
                ));
            }
            let mut load = std::ptr::null_mut();
            let code = get(context, 5, &mut load);
            finish(context);
            if code < 0 || load.is_null() {
                return Err(format!("hostfxr delegate failed: 0x{:08x}", code as u32));
            }
            let load: Load = std::mem::transmute(load);
            let dll = chars(&assembly.to_string_lossy())?;
            let name = chars("NeoLOVE.NativeHost, NeoLOVE.NativeHost")?;
            let export = |method: &str| -> Result<*mut c_void, String> {
                let mut pointer = std::ptr::null_mut();
                let code = load(
                    dll.as_ptr(),
                    name.as_ptr(),
                    chars(method)?.as_ptr(),
                    usize::MAX as *const Char,
                    std::ptr::null(),
                    &mut pointer,
                );
                if code < 0 || pointer.is_null() {
                    return Err(format!(
                        ".NET export {method} failed: 0x{:08x}",
                        code as u32
                    ));
                }
                Ok(pointer)
            };
            Host {
                open: std::mem::transmute::<*mut c_void, Open>(export("Open")?),
                close: std::mem::transmute::<*mut c_void, Close>(export("Close")?),
                _collect: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> u64>(
                    export("Collect")?,
                ),
                #[cfg(test)]
                collect_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u64) -> u64>(
                    export("CollectSession")?,
                ),
                _library: library,
            }
        };
        let host = Arc::new(host);
        *slot = Some(host.clone());
        Ok(host)
    }
    pub(crate) fn open(
        &self,
        path: &Path,
        context: u64,
        callback: usize,
    ) -> Result<Session, String> {
        let path = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let mut session = Session::default();
        // SAFETY: Open initializes Session and copies the borrowed UTF-8 path.
        unsafe {
            (self.open)(path.as_ptr(), context, callback, &mut session);
        }
        if !session.error.is_null() {
            let error = unsafe { CStr::from_ptr(session.error) }
                .to_string_lossy()
                .into_owned();
            unsafe {
                (self.close)(0, session.error);
            }
            return Err(error);
        }
        if session.id == 0 || session.dispatch == 0 {
            return Err(".NET returned an invalid session".into());
        }
        Ok(session)
    }
    pub(crate) fn close(&self, id: u64) {
        unsafe {
            (self.close)(id, std::ptr::null());
        }
    }
    #[cfg(test)]
    pub(crate) fn collect_session(&self, id: u64) -> u64 {
        unsafe { (self.collect_session)(id) }
    }
}
