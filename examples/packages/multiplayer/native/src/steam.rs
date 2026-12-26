//! Steam: who is playing, lobbies to find each other, and packets through
//! Valve's network, which works behind every router and hides IP addresses.
//!
//! Valve's library is loaded while the game runs, so games without Steam don't
//! need it. If the engine's `servers` module has started Steam already, that one
//! gets Steam's events, and everything here works by asking instead.
use crate::session::{Address, Wire};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;

type Interface = *mut c_void;
type Accessor = unsafe extern "C" fn() -> Interface;

/// SteamNetworkingIdentity.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Identity([u8; 136]);

/// CallbackMsg_t. Valve packs its structures to four bytes, except on Windows.
#[repr(C)]
#[cfg_attr(not(windows), repr(packed(4)))]
struct Callback {
    user: i32,
    id: i32,
    data: *const u8,
    length: i32,
}

/// The start of SteamNetworkingMessage_t.
#[repr(C)]
struct Message {
    data: *const u8,
    length: i32,
    connection: u32,
    from: Identity,
}

const CALL_COMPLETED: i32 = 703;
const LOBBY_CREATED: i32 = 513;
const LOBBY_ENTER: i32 = 504;
const LOBBY_LIST: i32 = 510;
const JOIN_REQUESTED: i32 = 333;
const SHUTDOWN: i32 = 704;
const SESSION_REQUEST: i32 = 1251;

/// Unreliable, at once, and starting a new session where an old one broke.
const SEND: i32 = 1 | 32;
const CHANNEL: i32 = 27;

#[cfg(unix)]
mod library {
    use super::*;
    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    extern "C" {
        fn dlopen(path: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }
    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        use std::os::unix::ffi::OsStrExt;
        let name = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: a terminated path, and 2 is RTLD_NOW everywhere.
        let library = unsafe { dlopen(name.as_ptr(), 2) };
        if library.is_null() {
            // SAFETY: dlerror returns a terminated text or null.
            return Err(unsafe { text(dlerror()) });
        }
        Ok(library)
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is never closed.
        unsafe { dlsym(library, name.as_ptr()) }
    }
}
#[cfg(windows)]
mod library {
    use super::*;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(path: *const u16) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        use std::os::windows::ffi::OsStrExt;
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a terminated path.
        let library = unsafe { LoadLibraryW(name.as_ptr()) };
        if library.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(library)
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is never closed.
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
}
#[cfg(not(any(unix, windows)))]
mod library {
    use super::*;
    pub fn open(_path: &Path) -> Result<*mut c_void, String> {
        Err("there is no Steam on this system".into())
    }
    pub fn find(_library: *mut c_void, _name: &CStr) -> *mut c_void {
        ptr::null_mut()
    }
}

unsafe fn text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: Steam's texts are terminated.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

macro_rules! steam_api {
    ($($field:ident: fn($($arg:ty),*) $(-> $out:ty)? = $symbol:literal),* $(,)?) => {
        struct Functions { $($field: unsafe extern "C" fn($($arg),*) $(-> $out)?,)* }
        impl Functions {
            fn load(library: *mut c_void) -> Result<Self, String> {
                Ok(Self { $($field: {
                    let name = concat!("SteamAPI_", $symbol, "\0");
                    // SAFETY: the name ends with the only zero.
                    let name = unsafe { CStr::from_bytes_with_nul_unchecked(name.as_bytes()) };
                    let found = library::find(library, name);
                    if found.is_null() {
                        return Err(format!("the Steamworks library has no {name:?}; use a newer one"));
                    }
                    // SAFETY: the signature is the one in Valve's steam_api_flat.h.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $out)?>(found) }
                },)* })
            }
        }
        #[cfg(test)]
        const SYMBOLS: &[&str] = &[$(concat!("SteamAPI_", $symbol)),*];
    };
}

steam_api! {
    init: fn(*mut c_char) -> i32 = "InitFlat",
    running: fn() -> bool = "IsSteamRunning",
    manual: fn() = "ManualDispatch_Init",
    pipe: fn() -> i32 = "GetHSteamPipe",
    run_frame: fn(i32) = "ManualDispatch_RunFrame",
    next: fn(i32, *mut Callback) -> bool = "ManualDispatch_GetNextCallback",
    free: fn(i32) = "ManualDispatch_FreeLastCallback",
    result: fn(i32, u64, *mut u8, i32, i32, *mut bool) -> bool = "ManualDispatch_GetAPICallResult",
    call_done: fn(Interface, u64, *mut bool) -> bool = "ISteamUtils_IsAPICallCompleted",
    call_result: fn(Interface, u64, *mut u8, i32, i32, *mut bool) -> bool = "ISteamUtils_GetAPICallResult",
    steam_id: fn(Interface) -> u64 = "ISteamUser_GetSteamID",
    my_name: fn(Interface) -> *const c_char = "ISteamFriends_GetPersonaName",
    invite_dialog: fn(Interface, u64) = "ISteamFriends_ActivateGameOverlayInviteDialog",
    overlay: fn(Interface) -> bool = "ISteamUtils_IsOverlayEnabled",
    launch: fn(Interface, *mut c_char, i32) -> i32 = "ISteamApps_GetLaunchCommandLine",
    lobby_create: fn(Interface, i32, i32) -> u64 = "ISteamMatchmaking_CreateLobby",
    lobby_join: fn(Interface, u64) -> u64 = "ISteamMatchmaking_JoinLobby",
    lobby_leave: fn(Interface, u64) = "ISteamMatchmaking_LeaveLobby",
    lobby_invite: fn(Interface, u64, u64) -> bool = "ISteamMatchmaking_InviteUserToLobby",
    lobby_set: fn(Interface, u64, *const c_char, *const c_char) -> bool = "ISteamMatchmaking_SetLobbyData",
    lobby_get: fn(Interface, u64, *const c_char) -> *const c_char = "ISteamMatchmaking_GetLobbyData",
    lobby_owner: fn(Interface, u64) -> u64 = "ISteamMatchmaking_GetLobbyOwner",
    lobby_members: fn(Interface, u64) -> i32 = "ISteamMatchmaking_GetNumLobbyMembers",
    lobby_member: fn(Interface, u64, i32) -> u64 = "ISteamMatchmaking_GetLobbyMemberByIndex",
    lobby_limit: fn(Interface, u64) -> i32 = "ISteamMatchmaking_GetLobbyMemberLimit",
    list: fn(Interface) -> u64 = "ISteamMatchmaking_RequestLobbyList",
    list_text: fn(Interface, *const c_char, *const c_char, i32) = "ISteamMatchmaking_AddRequestLobbyListStringFilter",
    list_distance: fn(Interface, i32) = "ISteamMatchmaking_AddRequestLobbyListDistanceFilter",
    list_count: fn(Interface, i32) = "ISteamMatchmaking_AddRequestLobbyListResultCountFilter",
    list_at: fn(Interface, i32) -> u64 = "ISteamMatchmaking_GetLobbyByIndex",
    relay: fn(Interface) = "ISteamNetworkingUtils_InitRelayNetworkAccess",
    set_id: fn(*mut Identity, u64) = "SteamNetworkingIdentity_SetSteamID64",
    get_id: fn(*const Identity) -> u64 = "SteamNetworkingIdentity_GetSteamID64",
    send: fn(Interface, *const Identity, *const u8, u32, i32, i32) -> i32 = "ISteamNetworkingMessages_SendMessageToUser",
    receive: fn(Interface, i32, *mut *mut Message, i32) -> i32 = "ISteamNetworkingMessages_ReceiveMessagesOnChannel",
    accept: fn(Interface, *const Identity) -> bool = "ISteamNetworkingMessages_AcceptSessionWithUser",
    release: fn(*mut Message) = "SteamNetworkingMessage_t_Release",
}

const UTILS: &[&CStr] = &[c"SteamAPI_SteamUtils_v011", c"SteamAPI_SteamUtils_v010"];
const USER: &[&CStr] = &[c"SteamAPI_SteamUser_v023", c"SteamAPI_SteamUser_v024"];
const FRIENDS: &[&CStr] = &[
    c"SteamAPI_SteamFriends_v018",
    c"SteamAPI_SteamFriends_v017",
    c"SteamAPI_SteamFriends_v019",
];
const APPS: &[&CStr] = &[
    c"SteamAPI_SteamApps_v009",
    c"SteamAPI_SteamApps_v008",
    c"SteamAPI_SteamApps_v010",
];
const MATCHMAKING: &[&CStr] = &[
    c"SteamAPI_SteamMatchmaking_v009",
    c"SteamAPI_SteamMatchmaking_v010",
];
const MESSAGES: &[&CStr] = &[c"SteamAPI_SteamNetworkingMessages_SteamAPI_v002"];
const NETWORK: &[&CStr] = &[c"SteamAPI_SteamNetworkingUtils_SteamAPI_v004"];

/// What Steam tells.
#[derive(Debug, PartialEq)]
pub enum News {
    Created(Result<u64, String>),
    Entered(Result<u64, String>),
    Lobbies(Vec<u64>),
    /// The player chose "Join game" at a friend, or accepted an invitation.
    JoinAsked(u64),
    Lost,
}

pub struct Steam {
    api: Functions,
    pipe: i32,
    /// Whether nobody else asks Steam for its events.
    owner: bool,
    utils: Interface,
    user: Interface,
    friends: Interface,
    apps: Interface,
    matchmaking: Interface,
    messages: Interface,
}

fn library_name() -> (&'static str, &'static str) {
    if cfg!(windows) {
        if cfg!(target_arch = "x86") {
            ("", "steam_api.dll")
        } else {
            ("win64", "steam_api64.dll")
        }
    } else if cfg!(target_os = "macos") {
        ("osx", "libsteam_api.dylib")
    } else if cfg!(target_arch = "aarch64") {
        ("linuxarm64", "libsteam_api.so")
    } else if cfg!(target_arch = "x86") {
        ("linux32", "libsteam_api.so")
    } else {
        ("linux64", "libsteam_api.so")
    }
}
/// The places where the engine looks too.
fn library_path() -> Result<PathBuf, String> {
    let (platform, name) = library_name();
    let program = std::env::current_exe().ok();
    let places = [
        Some(Path::new("steamworks").join(platform).join(name)),
        Some(PathBuf::from(name)),
        std::env::var_os("NEOLOVE_LAUNCHER_PATH")
            .and_then(|path| Some(Path::new(&path).parent()?.join(name))),
        program.and_then(|path| Some(path.parent()?.join(name))),
        std::env::var_os("NEOLOVE_STEAMWORKS_SDK").map(|path| {
            Path::new(&path)
                .join("redistributable_bin")
                .join(platform)
                .join(name)
        }),
    ];
    let path = places
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "Valve's library is missing: put {name} into steamworks/{platform} of your project"
            )
        })?;
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
}

impl Steam {
    /// `shared` says that the engine has started Steam already.
    pub fn start(shared: bool) -> Result<Rc<Self>, String> {
        let library = library::open(&library_path()?)?;
        let api = Functions::load(library)?;
        // SAFETY: called as Valve's documentation says, in its order.
        unsafe {
            if !(api.running)() {
                return Err("Steam isn't running".into());
            }
            if !shared {
                let mut message = [0 as c_char; 1024];
                if (api.init)(message.as_mut_ptr()) != 0 {
                    let message = text(message.as_ptr());
                    return Err(format!(
                        "{message} (is your App ID in steam_appid.txt, and are you signed in?)"
                    ));
                }
                (api.manual)();
            }
        }
        let interface = |names: &[&CStr]| -> Result<Interface, String> {
            for name in names {
                let accessor = library::find(library, name);
                if !accessor.is_null() {
                    // SAFETY: all accessors have this signature.
                    let found = unsafe { std::mem::transmute::<*mut c_void, Accessor>(accessor)() };
                    if !found.is_null() {
                        return Ok(found);
                    }
                }
            }
            Err(format!("Steam has no {:?}", names[0]))
        };
        let network = interface(NETWORK)?;
        let steam = Self {
            // SAFETY: Steam is started.
            pipe: unsafe { (api.pipe)() },
            owner: !shared,
            utils: interface(UTILS)?,
            user: interface(USER)?,
            friends: interface(FRIENDS)?,
            apps: interface(APPS)?,
            matchmaking: interface(MATCHMAKING)?,
            messages: interface(MESSAGES)?,
            api,
        };
        // Finds the way to Valve's network now rather than when someone joins.
        // SAFETY: the interface was found above.
        unsafe { (steam.api.relay)(network) };
        Ok(Rc::new(steam))
    }

    pub fn me(&self) -> u64 {
        // SAFETY: here and below, the interfaces live as long as the process.
        unsafe { (self.api.steam_id)(self.user) }
    }
    pub fn name(&self) -> String {
        unsafe { text((self.api.my_name)(self.friends)) }
    }
    /// A lobby that the game was started for, by an invitation.
    pub fn launch_lobby(&self) -> Option<u64> {
        let mut line = [0 as c_char; 1024];
        let line = unsafe {
            (self.api.launch)(self.apps, line.as_mut_ptr(), line.len() as i32);
            text(line.as_ptr())
        };
        let arguments: Vec<String> = std::env::args().collect();
        let words = line
            .split_whitespace()
            .chain(arguments.iter().map(String::as_str));
        lobby_in(words)
    }
    fn identity(&self, id: u64) -> Identity {
        let mut identity = Identity([0; 136]);
        unsafe { (self.api.set_id)(&mut identity, id) };
        identity
    }

    // ---- lobbies ----------------------------------------------------------------

    /// `kind`: 0 by invitation, 1 for friends, 2 for everyone.
    pub fn create(&self, kind: i32, most: usize) -> Call {
        let most = most.clamp(1, 250) as i32;
        let id = unsafe { (self.api.lobby_create)(self.matchmaking, kind, most) };
        Call {
            id,
            kind: LOBBY_CREATED,
        }
    }
    pub fn enter(&self, lobby: u64) -> Call {
        let id = unsafe { (self.api.lobby_join)(self.matchmaking, lobby) };
        Call {
            id,
            kind: LOBBY_ENTER,
        }
    }
    pub fn exit(&self, lobby: u64) {
        unsafe { (self.api.lobby_leave)(self.matchmaking, lobby) };
    }
    /// Lobbies in the whole world with these values.
    pub fn search(&self, filters: &[(&str, &str)], most: i32) -> Call {
        for (key, value) in filters {
            let (Ok(key), Ok(value)) = (CString::new(*key), CString::new(*value)) else {
                continue;
            };
            unsafe { (self.api.list_text)(self.matchmaking, key.as_ptr(), value.as_ptr(), 0) };
        }
        let id = unsafe {
            (self.api.list_distance)(self.matchmaking, 3);
            (self.api.list_count)(self.matchmaking, most);
            (self.api.list)(self.matchmaking)
        };
        Call {
            id,
            kind: LOBBY_LIST,
        }
    }
    pub fn set(&self, lobby: u64, key: &str, value: &str) {
        let (Ok(key), Ok(value)) = (CString::new(key), CString::new(value)) else {
            return;
        };
        unsafe { (self.api.lobby_set)(self.matchmaking, lobby, key.as_ptr(), value.as_ptr()) };
    }
    pub fn get(&self, lobby: u64, key: &str) -> String {
        let Ok(key) = CString::new(key) else {
            return String::new();
        };
        unsafe { text((self.api.lobby_get)(self.matchmaking, lobby, key.as_ptr())) }
    }
    pub fn lobby_owner(&self, lobby: u64) -> u64 {
        unsafe { (self.api.lobby_owner)(self.matchmaking, lobby) }
    }
    /// Players in a lobby, and how many fit.
    pub fn lobby_size(&self, lobby: u64) -> (usize, usize) {
        unsafe {
            let count = (self.api.lobby_members)(self.matchmaking, lobby);
            let most = (self.api.lobby_limit)(self.matchmaking, lobby);
            (count.max(0) as usize, most.max(0) as usize)
        }
    }
    /// Everyone in a lobby that this player is in.
    pub fn members(&self, lobby: u64) -> Vec<u64> {
        let count = unsafe { (self.api.lobby_members)(self.matchmaking, lobby) };
        (0..count)
            .map(|index| unsafe { (self.api.lobby_member)(self.matchmaking, lobby, index) })
            .collect()
    }
    /// Shows Steam's window to invite friends. False if it can't be shown.
    pub fn invite(&self, lobby: u64) -> bool {
        unsafe {
            if !(self.api.overlay)(self.utils) {
                return false;
            }
            (self.api.invite_dialog)(self.friends, lobby);
        }
        true
    }
    pub fn invite_friend(&self, lobby: u64, friend: u64) -> bool {
        unsafe { (self.api.lobby_invite)(self.matchmaking, lobby, friend) }
    }

    // ---- news -------------------------------------------------------------------

    /// Asks Steam what happened. Call it once a frame.
    pub fn poll(&self, calls: &mut Vec<Call>) -> Vec<News> {
        let mut news = Vec::new();
        if self.owner {
            // SAFETY: one thread, and each callback is freed after its use.
            unsafe {
                (self.api.run_frame)(self.pipe);
                let mut callback = Callback {
                    user: 0,
                    id: 0,
                    data: ptr::null(),
                    length: 0,
                };
                while (self.api.next)(self.pipe, &mut callback) {
                    let length = usize::try_from(callback.length).unwrap_or(0);
                    let data = if callback.data.is_null() {
                        &[]
                    } else {
                        std::slice::from_raw_parts(callback.data, length)
                    };
                    if callback.id == CALL_COMPLETED {
                        // Valve wants the result to be taken here.
                        let done = long(data, 0);
                        if let Some(at) = calls.iter().position(|call| Some(call.id) == done) {
                            news.extend(self.finished(&calls.swap_remove(at), true));
                        }
                    } else {
                        self.callback(callback.id, data, &mut news);
                    }
                    (self.api.free)(self.pipe);
                }
            }
        }
        calls.retain(|call| {
            let result = self.finished(call, false);
            let waits = result.is_none();
            news.extend(result);
            waits
        });
        news
    }
    fn callback(&self, id: i32, data: &[u8], news: &mut Vec<News>) {
        match id {
            JOIN_REQUESTED => news.extend(long(data, 0).map(News::JoinAsked)),
            SHUTDOWN => news.push(News::Lost),
            SESSION_REQUEST if data.len() >= 136 => {
                // Who may play is decided by the handshake.
                let mut identity = Identity([0; 136]);
                identity.0.copy_from_slice(&data[..136]);
                unsafe { (self.api.accept)(self.messages, &identity) };
            }
            _ => {}
        }
    }
    /// `now` says that this is Steam's news of the result.
    fn finished(&self, call: &Call, now: bool) -> Option<News> {
        let mut failed = false;
        let mut data = [0u8; 64];
        // On Windows the structures are aligned to eight bytes.
        let wide = if cfg!(windows) { 4 } else { 0 };
        let size = match call.kind {
            LOBBY_CREATED => 12 + wide,
            LOBBY_ENTER => 20 + wide,
            _ => 4,
        };
        // SAFETY: the buffer is larger than each of the results.
        let good = unsafe {
            let (into, kind) = (data.as_mut_ptr(), call.kind);
            if call.id == 0 {
                false
            } else if now {
                (self.api.result)(self.pipe, call.id, into, size, kind, &mut failed) && !failed
            } else if !(self.api.call_done)(self.utils, call.id, &mut failed) {
                return None;
            } else {
                (self.api.call_result)(self.utils, call.id, into, size, kind, &mut failed)
                    && !failed
            }
        };
        let number =
            |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let trouble = "Steam didn't answer".to_owned();
        Some(match call.kind {
            LOBBY_CREATED => News::Created(if !good {
                Err(trouble)
            } else if number(0) == 1 {
                long(&data, 4 + wide as usize).ok_or(trouble)
            } else {
                Err(format!("Steam can't open a lobby (result {})", number(0)))
            }),
            LOBBY_ENTER => News::Entered(if !good {
                Err(trouble)
            } else {
                match number(16) {
                    1 => long(&data, 0).ok_or(trouble),
                    2 => Err("the game is over".into()),
                    4 => Err("the game is full".into()),
                    6 | 10 | 11 => Err("you can't join this game".into()),
                    code => Err(format!("the game can't be joined (Steam says {code})")),
                }
            }),
            _ => {
                let count = if good { number(0).min(200) as i32 } else { 0 };
                News::Lobbies(
                    (0..count)
                        .map(|i| unsafe { (self.api.list_at)(self.matchmaking, i) })
                        .filter(|lobby| *lobby != 0)
                        .collect(),
                )
            }
        })
    }
}

/// Something that Steam works on.
pub struct Call {
    id: u64,
    kind: i32,
}

fn long(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}
fn lobby_in<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<u64> {
    words.find(|word| *word == "+connect_lobby")?;
    words
        .next()?
        .trim_matches('"')
        .parse()
        .ok()
        .filter(|lobby| *lobby != 0)
}

pub struct SteamWire {
    steam: Rc<Steam>,
    waiting: VecDeque<(Address, Vec<u8>)>,
}
impl SteamWire {
    pub fn new(steam: Rc<Steam>) -> Self {
        Self {
            steam,
            waiting: VecDeque::new(),
        }
    }
}
impl Wire for SteamWire {
    fn receive(&mut self, _now: f64) -> Option<(Address, Vec<u8>)> {
        if self.waiting.is_empty() {
            let steam = &self.steam;
            let mut messages = [ptr::null_mut::<Message>(); 64];
            // SAFETY: Steam fills as many as it says, and each is released once.
            unsafe {
                let count = (steam.api.receive)(steam.messages, CHANNEL, messages.as_mut_ptr(), 64);
                for message in messages.into_iter().take(count.max(0) as usize) {
                    if message.is_null() {
                        continue;
                    }
                    let from = (steam.api.get_id)(&(*message).from);
                    let length = usize::try_from((*message).length).unwrap_or(0);
                    if !(*message).data.is_null() && from != 0 {
                        let bytes = std::slice::from_raw_parts((*message).data, length).to_vec();
                        self.waiting.push_back((Address::Steam(from), bytes));
                    }
                    (steam.api.release)(message);
                }
            }
        }
        self.waiting.pop_front()
    }
    fn send(&mut self, to: Address, bytes: &[u8], _now: f64) {
        let Address::Steam(to) = to else { return };
        let steam = &self.steam;
        let identity = steam.identity(to);
        // SAFETY: Steam copies the bytes before it returns.
        unsafe {
            let length = bytes.len() as u32;
            (steam.api.send)(
                steam.messages,
                &identity,
                bytes.as_ptr(),
                length,
                SEND,
                CHANNEL,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invitations_are_found_in_the_command_line() {
        assert_eq!(
            lobby_in("game +connect_lobby 109775 -x".split(' ')),
            Some(109775)
        );
        assert_eq!(lobby_in("game +connect_lobby".split(' ')), None);
        assert_eq!(lobby_in("game 5".split(' ')), None);
    }
    #[test]
    fn structures_are_as_large_as_valves() {
        assert_eq!(
            std::mem::size_of::<Callback>(),
            if cfg!(windows) { 24 } else { 20 }
        );
        assert_eq!(std::mem::offset_of!(Message, from), 16);
    }
    /// Set STEAM_API_LIBRARY to Valve's library to check the names.
    #[test]
    fn valves_library_has_all_functions() {
        let Some(path) = std::env::var_os("STEAM_API_LIBRARY") else {
            return;
        };
        let library = library::open(Path::new(&path)).unwrap();
        for symbol in SYMBOLS {
            let name = CString::new(*symbol).unwrap();
            assert!(!library::find(library, &name).is_null(), "{symbol}");
        }
        for names in [UTILS, USER, FRIENDS, APPS, MATCHMAKING, MESSAGES, NETWORK] {
            assert!(
                names.iter().any(|n| !library::find(library, n).is_null()),
                "{names:?}"
            );
        }
    }
}
