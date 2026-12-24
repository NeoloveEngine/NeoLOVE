use super::*;
use libloading::Library;
use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

pub(super) const MAX_PAYLOAD: usize = 512 * 1024;
const MAX_PER_POLL: usize = 64;
// Steam reserves codes above 2999 for transport errors.
const KICKED: i32 = 1001;
const HELLO: &[u8] = b"NeoLOVE Steam v1\0";
const ACCEPTED: &[u8] = b"NeoLOVE Steam ready\0";
const TIMEOUT: Duration = Duration::from_secs(30);
const RESULT_OK: i32 = 1;
const RESULT_LIMIT_EXCEEDED: i32 = 25;
pub(super) const MAX_QUEUED_BYTES: usize = 4 * MAX_PAYLOAD;
pub(super) const MAX_QUEUED_PACKETS: usize = 256;
static INITIALIZED: AtomicBool = AtomicBool::new(false);

type Interface = *mut c_void;
type Accessor = unsafe extern "C" fn() -> Interface;

// Valve's flat API structures. On Unix the SDK packs callback structures
// to four bytes, while on Windows it uses the usual eight-byte maximum.
#[repr(C)]
#[derive(Clone, Copy)]
struct Identity([u8; 136]);

#[repr(C)]
#[cfg_attr(not(windows), repr(packed(4)))]
#[derive(Clone, Copy)]
struct ConnectionInfo {
    identity: Identity,
    user_data: i64,
    listen_socket: u32,
    address_and_padding: [u8; 20],
    pop_remote: u32,
    pop_relay: u32,
    state: i32,
    end_reason: i32,
    debug: [u8; 128],
}

#[repr(C)]
#[cfg_attr(not(windows), repr(packed(4)))]
#[derive(Clone, Copy)]
struct ConnectionChange {
    handle: u32,
    info: ConnectionInfo,
}

#[repr(C)]
#[cfg_attr(not(windows), repr(packed(4)))]
struct Callback {
    user: i32,
    id: i32,
    data: *const u8,
    len: i32,
}

#[repr(C)]
struct Message {
    data: *const u8,
    len: i32,
}

// Keep the library alive for all calls through its function pointers. Resolve
// every symbol before initializing so an incompatible binary fails cleanly.
macro_rules! steam_api {
    ($($field:ident: $ty:ty = $symbol:literal),* $(,)?) => {
        struct Api {
            $($field: $ty,)*
            _library: Library,
        }

        impl Api {
            fn load(path: &Path) -> Result<Self, String> {
                let library = unsafe { Library::new(path) }
                    .map_err(|err| format!("Could not load Steamworks from {}: {err}", path.display()))?;
                $(let $field = unsafe { *library.get::<$ty>(concat!($symbol, "\0").as_bytes())
                    .map_err(|err| format!("Incompatible Steamworks library ({}): {err}", $symbol))? };)*
                Ok(Self { $($field,)* _library: library })
            }
        }
    };
}

steam_api! {
    init: unsafe extern "C" fn(*mut c_char) -> i32 = "SteamAPI_InitFlat",
    is_running: unsafe extern "C" fn() -> bool = "SteamAPI_IsSteamRunning",
    shutdown: unsafe extern "C" fn() = "SteamAPI_Shutdown",
    manual_init: unsafe extern "C" fn() = "SteamAPI_ManualDispatch_Init",
    pipe: unsafe extern "C" fn() -> i32 = "SteamAPI_GetHSteamPipe",
    run_frame: unsafe extern "C" fn(i32) = "SteamAPI_ManualDispatch_RunFrame",
    next_callback: unsafe extern "C" fn(i32, *mut Callback) -> bool = "SteamAPI_ManualDispatch_GetNextCallback",
    free_callback: unsafe extern "C" fn(i32) = "SteamAPI_ManualDispatch_FreeLastCallback",
    call_result: unsafe extern "C" fn(i32, u64, *mut c_void, i32, i32, *mut bool) -> bool = "SteamAPI_ManualDispatch_GetAPICallResult",
    matchmaking: Accessor = "SteamAPI_SteamMatchmaking_v009",
    create_lobby: unsafe extern "C" fn(Interface, i32, i32) -> u64 = "SteamAPI_ISteamMatchmaking_CreateLobby",
    leave_lobby: unsafe extern "C" fn(Interface, u64) = "SteamAPI_ISteamMatchmaking_LeaveLobby",
    set_lobby_data: unsafe extern "C" fn(Interface, u64, *const c_char, *const c_char) -> bool = "SteamAPI_ISteamMatchmaking_SetLobbyData",
    get_lobby_data: unsafe extern "C" fn(Interface, u64, *const c_char) -> *const c_char = "SteamAPI_ISteamMatchmaking_GetLobbyData",
    request_lobbies: unsafe extern "C" fn(Interface) -> u64 = "SteamAPI_ISteamMatchmaking_RequestLobbyList",
    filter_lobby_string: unsafe extern "C" fn(Interface, *const c_char, *const c_char, i32) = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListStringFilter",
    filter_lobby_distance: unsafe extern "C" fn(Interface, i32) = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListDistanceFilter",
    filter_lobby_count: unsafe extern "C" fn(Interface, i32) = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListResultCountFilter",
    lobby_at: unsafe extern "C" fn(Interface, i32) -> u64 = "SteamAPI_ISteamMatchmaking_GetLobbyByIndex",
    network: Accessor = "SteamAPI_SteamNetworkingSockets_SteamAPI_v013",
    network_utils: Accessor = "SteamAPI_SteamNetworkingUtils_SteamAPI_v004",
    init_relay: unsafe extern "C" fn(Interface) = "SteamAPI_ISteamNetworkingUtils_InitRelayNetworkAccess",
    user: Accessor = "SteamAPI_SteamUser_v023",
    steam_id: unsafe extern "C" fn(Interface) -> u64 = "SteamAPI_ISteamUser_GetSteamID",
    web_ticket: unsafe extern "C" fn(Interface, *const c_char) -> u32 = "SteamAPI_ISteamUser_GetAuthTicketForWebApi",
    friends: Accessor = "SteamAPI_SteamFriends_v018",
    utils: Accessor = "SteamAPI_SteamUtils_v011",
    overlay_enabled: unsafe extern "C" fn(Interface) -> bool = "SteamAPI_ISteamUtils_IsOverlayEnabled",
    persona: unsafe extern "C" fn(Interface) -> *const c_char = "SteamAPI_ISteamFriends_GetPersonaName",
    invite: unsafe extern "C" fn(Interface, *const c_char) = "SteamAPI_ISteamFriends_ActivateGameOverlayInviteDialogConnectString",
    invite_friend: unsafe extern "C" fn(Interface, u64, *const c_char) -> bool = "SteamAPI_ISteamFriends_InviteUserToGame",
    friend_count: unsafe extern "C" fn(Interface, i32) -> i32 = "SteamAPI_ISteamFriends_GetFriendCount",
    friend_at: unsafe extern "C" fn(Interface, i32, i32) -> u64 = "SteamAPI_ISteamFriends_GetFriendByIndex",
    friend_name: unsafe extern "C" fn(Interface, u64) -> *const c_char = "SteamAPI_ISteamFriends_GetFriendPersonaName",
    friend_state: unsafe extern "C" fn(Interface, u64) -> i32 = "SteamAPI_ISteamFriends_GetFriendPersonaState",
    friend_game: unsafe extern "C" fn(Interface, u64, *mut FriendGame) -> bool = "SteamAPI_ISteamFriends_GetFriendGamePlayed",
    app_id: unsafe extern "C" fn(Interface) -> u32 = "SteamAPI_ISteamUtils_GetAppID",
    apps: Accessor = "SteamAPI_SteamApps_v009",
    launch_command: unsafe extern "C" fn(Interface, *mut c_char, i32) -> i32 = "SteamAPI_ISteamApps_GetLaunchCommandLine",
    set_id: unsafe extern "C" fn(*mut Identity, u64) = "SteamAPI_SteamNetworkingIdentity_SetSteamID64",
    get_id: unsafe extern "C" fn(*const Identity) -> u64 = "SteamAPI_SteamNetworkingIdentity_GetSteamID64",
    listen: unsafe extern "C" fn(Interface, i32, i32, *const c_void) -> u32 = "SteamAPI_ISteamNetworkingSockets_CreateListenSocketP2P",
    connect: unsafe extern "C" fn(Interface, *const Identity, i32, i32, *const c_void) -> u32 = "SteamAPI_ISteamNetworkingSockets_ConnectP2P",
    accept: unsafe extern "C" fn(Interface, u32) -> i32 = "SteamAPI_ISteamNetworkingSockets_AcceptConnection",
    close_listen: unsafe extern "C" fn(Interface, u32) -> bool = "SteamAPI_ISteamNetworkingSockets_CloseListenSocket",
    close: unsafe extern "C" fn(Interface, u32, i32, *const c_char, bool) -> bool = "SteamAPI_ISteamNetworkingSockets_CloseConnection",
    send: unsafe extern "C" fn(Interface, u32, *const u8, u32, i32, *mut i64) -> i32 = "SteamAPI_ISteamNetworkingSockets_SendMessageToConnection",
    receive: unsafe extern "C" fn(Interface, u32, *mut *mut Message, i32) -> i32 = "SteamAPI_ISteamNetworkingSockets_ReceiveMessagesOnConnection",
    release: unsafe extern "C" fn(*mut Message) = "SteamAPI_SteamNetworkingMessage_t_Release",
}

fn library_path(root: &Path) -> Result<PathBuf, String> {
    let (platform, library) = if cfg!(windows) {
        if cfg!(target_arch = "x86") {
            ("", "steam_api.dll")
        } else {
            ("win64", "steam_api64.dll")
        }
    } else if cfg!(target_os = "macos") {
        ("osx", "libsteam_api.dylib")
    } else {
        let platform = if cfg!(target_arch = "aarch64") {
            "linuxarm64"
        } else if cfg!(target_arch = "x86") {
            "linux32"
        } else {
            "linux64"
        };
        (platform, "libsteam_api.so")
    };
    let candidates = [
        Some(root.join("steamworks").join(platform).join(library)),
        Some(root.join(library)),
        std::env::var_os("NEOLOVE_LAUNCHER_PATH")
            .and_then(|path| Some(PathBuf::from(path).parent()?.join(library))),
        std::env::var_os("NEOLOVE_STEAMWORKS_SDK").map(|path| {
            PathBuf::from(path)
                .join("redistributable_bin")
                .join(platform)
                .join(library)
        }),
    ];
    let path = candidates.into_iter().flatten().find(|path| path.is_file())
        .ok_or_else(|| format!("Steamworks library {library} was not found. Supply it in your project or set NEOLOVE_STEAMWORKS_SDK."))?;
    path.canonicalize()
        .map_err(|err| format!("Could not resolve {}: {err}", path.display()))
}

fn parse_url(url: &str) -> Result<(u64, u16), String> {
    let parts = url
        .trim()
        .strip_prefix("steam://")
        .and_then(|url| url.split_once(':'));
    if let Some((id, port)) = parts
        && let (Ok(id), Ok(port)) = (id.parse::<u64>(), port.parse::<u16>())
        && id > 0
    {
        return Ok((id, port));
    }
    Err("Expected a Steam server URL of the form steam://<SteamID64>:<virtual port>".into())
}

struct ServerPeer {
    shared: Arc<HostedServerShared>,
    steam_id: u64,
    key: Option<String>,
    deadline: Instant,
}

struct Outgoing {
    events: Sender<ClientEvent>,
    hello: Option<Vec<u8>>,
    ready: Rc<Cell<bool>>,
    pending: VecDeque<Vec<u8>>,
    pending_bytes: usize,
    deadline: Instant,
}

// Spacewar's directory is shared, so both metadata keys are specific to Schach.
const CODE_KEY: &CStr = c"schach-join-code-v1";
const ADDRESS_KEY: &CStr = c"schach-address-v1";
const LOBBY_LIST: i32 = 510;
const LOBBY_CREATED: i32 = 513;
#[cfg(target_os = "linux")]
const OVERLAY_ACTIVATED: i32 = 331;
// GetTicketForWebApiResponse_t: handle, result and length, then the ticket itself.
const WEB_TICKET: i32 = 168;
const WEB_TICKET_HEADER: usize = 12;
const WEB_TICKET_MAX: usize = 2560;

#[repr(C)]
#[cfg_attr(not(windows), repr(packed(4)))]
#[derive(Clone, Copy)]
struct LobbyCreated {
    result: i32,
    lobby_id: u64,
}

const FRIEND_IMMEDIATE: i32 = 4;
/// The low 24 bits of a CGameID are the app ID.
const GAME_APP_MASK: u64 = 0xff_ffff;

/// FriendGameInfo_t, which has no padding under any packing.
#[derive(Default)]
#[repr(C)]
struct FriendGame {
    game_id: u64,
    ip: u32,
    port: u16,
    query_port: u16,
    lobby_id: u64,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct CallCompleted {
    handle: u64,
    kind: i32,
    size: u32,
}

enum CodeRequest {
    Publish { code: CString, address: CString },
    Search,
    CancelledPublish,
}

enum CodeResult {
    Published(String),
    Found(String),
    Error(String),
}

fn join_code(code: &str) -> Result<CString, String> {
    if code.len() != 4 || !code.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Enter a four-letter Steam lobby code".into());
    }
    Ok(CString::new(code.to_ascii_uppercase()).expect("ASCII letters cannot contain NUL"))
}

pub(super) struct Steam {
    api: Api,
    network: Interface,
    pipe: i32,
    id: u64,
    #[cfg(target_os = "linux")]
    process: Option<super::super::LinuxSteamProcess>,
    listeners: HashMap<u32, Arc<HostedServerShared>>,
    incoming: HashMap<u32, ServerPeer>,
    outgoing: HashMap<u32, Outgoing>,
    join_requests: VecDeque<String>,
    #[cfg(target_os = "linux")]
    overlay_active: bool,
    code_lobby: Option<u64>,
    code_requests: HashMap<u64, CodeRequest>,
    code_result: Option<CodeResult>,
    ticket_request: Option<u32>,
    ticket_result: Option<Result<String, String>>,
}

impl Steam {
    fn initialize(root: &Path) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        let process = super::super::LinuxSteamProcess::read()?;
        let api = Api::load(&library_path(root)?)?;
        if !unsafe { (api.is_running)() } {
            return Err("Open Steam and sign in before using Steam multiplayer.".into());
        }
        if INITIALIZED.swap(true, Ordering::AcqRel) {
            return Err(
                "Steamworks is already in use by another NeoLOVE runtime in this process".into(),
            );
        }
        let mut error = [0_i8; 1024];
        let result = unsafe { (api.init)(error.as_mut_ptr().cast()) };
        if result != 0 {
            INITIALIZED.store(false, Ordering::Release);
            let error = read_text(unsafe {
                std::slice::from_raw_parts(error.as_ptr().cast(), error.len())
            });
            return Err(format!(
                "Steamworks initialization failed ({result}): {error}"
            ));
        }
        let (network, utils, user, pipe) = unsafe {
            (
                (api.network)(),
                (api.network_utils)(),
                (api.user)(),
                (api.pipe)(),
            )
        };
        if network.is_null() || utils.is_null() || user.is_null() || pipe == 0 {
            unsafe { (api.shutdown)() };
            INITIALIZED.store(false, Ordering::Release);
            return Err(
                "Steam networking interfaces are unavailable for this Steam session".into(),
            );
        }

        let id = unsafe {
            (api.manual_init)();
            (api.init_relay)(utils);
            (api.steam_id)(user)
        };
        let mut steam = Self {
            api,
            network,
            pipe,
            id,
            #[cfg(target_os = "linux")]
            process,
            listeners: HashMap::new(),
            incoming: HashMap::new(),
            outgoing: HashMap::new(),
            join_requests: VecDeque::new(),
            #[cfg(target_os = "linux")]
            overlay_active: false,
            code_lobby: None,
            code_requests: HashMap::new(),
            code_result: None,
            ticket_request: None,
            ticket_result: None,
        };
        let mut command = [0_u8; 1024];
        unsafe {
            let apps = (steam.api.apps)();
            if !apps.is_null() {
                (steam.api.launch_command)(apps, command.as_mut_ptr().cast(), command.len() as i32);
            }
        }
        if let Some(url) = read_text(&command)
            .split_whitespace()
            .find(|value| parse_url(value).is_ok())
        {
            steam.push_join_request(url.to_owned());
        }
        Ok(steam)
    }

    fn check_ipc(&mut self) -> bool {
        if self.pipe == 0 {
            return false;
        }
        #[cfg(target_os = "linux")]
        if self
            .process
            .as_ref()
            .is_some_and(|process| !process.is_alive())
        {
            self.abandon_ipc();
            return false;
        }
        true
    }

    fn abandon_ipc(&mut self) {
        // Calling the SDK again after losing its pipe can cause a native fatal
        // assertion. Keep the failed session inert for the rest of this run.
        const REASON: &str = "Steam disconnected. Restart the game after Steam is running again.";
        self.pipe = 0;
        #[cfg(target_os = "linux")]
        {
            self.overlay_active = false;
        }
        self.join_requests.clear();
        self.code_lobby = None;
        self.code_requests.clear();
        self.code_result = Some(CodeResult::Error(REASON.into()));
        if self.ticket_request.take().is_some() {
            self.ticket_result = Some(Err(REASON.into()));
        }
        for (_, shared) in self.listeners.drain() {
            stop_hosted_server(&shared, REASON);
        }
        for (_, client) in self.outgoing.drain() {
            client.ready.set(false);
            let _ = client.events.send(ClientEvent::Closed(Some(REASON.into())));
        }
        self.incoming.clear();
        eprintln!("{REASON}");
    }

    #[cfg(target_os = "linux")]
    pub(super) fn overlay_active(&self) -> bool {
        self.overlay_active
    }

    fn clear_join_code(&mut self) {
        if let Some(lobby) = self.code_lobby.take() {
            let matchmaking = unsafe { (self.api.matchmaking)() };
            if !matchmaking.is_null() {
                unsafe { (self.api.leave_lobby)(matchmaking, lobby) };
            }
        }
        self.code_requests.retain(|_, request| {
            if matches!(request, CodeRequest::Search) {
                false
            } else {
                *request = CodeRequest::CancelledPublish;
                true
            }
        });
        self.code_result = None;
    }

    fn publish_join_code(&mut self, code: &str, address: &str) -> Result<(), String> {
        let code = join_code(code)?;
        if parse_url(address)?.0 != self.id {
            return Err("The lobby address must belong to this Steam account".into());
        }
        let address = CString::new(address).map_err(|error| error.to_string())?;
        let matchmaking = unsafe { (self.api.matchmaking)() };
        if matchmaking.is_null() {
            return Err("Steam matchmaking is unavailable".into());
        }
        self.clear_join_code();
        // A public, joinable Steam lobby is visible in the directory. Guests
        // use its address to connect to NeoLOVE and do not join the Steam lobby.
        let handle = unsafe { (self.api.create_lobby)(matchmaking, 2, 2) };
        if handle == 0 {
            return Err("Steam could not create a lobby code".into());
        }
        self.code_requests
            .insert(handle, CodeRequest::Publish { code, address });
        Ok(())
    }

    fn find_join_code(&mut self, code: &str) -> Result<(), String> {
        let code = join_code(code)?;
        let matchmaking = unsafe { (self.api.matchmaking)() };
        if matchmaking.is_null() {
            return Err("Steam matchmaking is unavailable".into());
        }
        self.code_requests
            .retain(|_, request| !matches!(request, CodeRequest::Search));
        self.code_result = None;
        let handle = unsafe {
            (self.api.filter_lobby_string)(matchmaking, CODE_KEY.as_ptr(), code.as_ptr(), 0);
            (self.api.filter_lobby_distance)(matchmaking, 3);
            // Two results suffice to detect an ambiguous code.
            (self.api.filter_lobby_count)(matchmaking, 2);
            (self.api.request_lobbies)(matchmaking)
        };
        if handle == 0 {
            return Err("Steam could not start the lobby lookup".into());
        }
        self.code_requests.insert(handle, CodeRequest::Search);
        Ok(())
    }

    fn read_call_result<T: Copy>(&self, call: CallCompleted, expected: i32) -> Option<T> {
        if call.kind != expected || call.size as usize != size_of::<T>() {
            return None;
        }
        let mut payload = std::mem::MaybeUninit::<T>::uninit();
        let mut failed = false;
        let read = unsafe {
            (self.api.call_result)(
                self.pipe,
                call.handle,
                payload.as_mut_ptr().cast(),
                size_of::<T>() as i32,
                expected,
                &mut failed,
            )
        };
        if read && !failed {
            Some(unsafe { payload.assume_init() })
        } else {
            None
        }
    }

    fn finish_code_request(&mut self, call: CallCompleted) {
        let Some(request) = self.code_requests.remove(&call.handle) else {
            return;
        };
        let matchmaking = unsafe { (self.api.matchmaking)() };
        if matchmaking.is_null() {
            self.code_result = Some(CodeResult::Error("Steam matchmaking is unavailable".into()));
            return;
        }
        match request {
            CodeRequest::Publish { code, address } => {
                let result = self.read_call_result::<LobbyCreated>(call, LOBBY_CREATED);
                let Some(lobby) = result.filter(|lobby| lobby.result == RESULT_OK) else {
                    self.code_result = Some(CodeResult::Error(
                        "Steam could not publish the lobby code".into(),
                    ));
                    return;
                };
                let lobby_id = lobby.lobby_id;
                let published = unsafe {
                    (self.api.set_lobby_data)(
                        matchmaking,
                        lobby_id,
                        ADDRESS_KEY.as_ptr(),
                        address.as_ptr(),
                    ) && (self.api.set_lobby_data)(
                        matchmaking,
                        lobby_id,
                        CODE_KEY.as_ptr(),
                        code.as_ptr(),
                    )
                };
                self.code_result = Some(if published {
                    self.code_lobby = Some(lobby_id);
                    CodeResult::Published(code.to_string_lossy().into_owned())
                } else {
                    unsafe { (self.api.leave_lobby)(matchmaking, lobby_id) };
                    CodeResult::Error("Steam could not publish the lobby code".into())
                });
            }
            CodeRequest::CancelledPublish => {
                if let Some(lobby) = self
                    .read_call_result::<LobbyCreated>(call, LOBBY_CREATED)
                    .filter(|lobby| lobby.result == RESULT_OK)
                {
                    unsafe { (self.api.leave_lobby)(matchmaking, lobby.lobby_id) };
                }
            }
            CodeRequest::Search => {
                self.code_result = Some(match self.read_call_result::<u32>(call, LOBBY_LIST) {
                    Some(0) => CodeResult::Error("No open lobby with that code".into()),
                    Some(1) => {
                        let address = unsafe {
                            let lobby = (self.api.lobby_at)(matchmaking, 0);
                            let raw =
                                (self.api.get_lobby_data)(matchmaking, lobby, ADDRESS_KEY.as_ptr());
                            if raw.is_null() {
                                None
                            } else {
                                CStr::from_ptr(raw).to_str().ok()
                            }
                        };
                        match address.filter(|address| parse_url(address).is_ok()) {
                            Some(address) => CodeResult::Found(address.to_owned()),
                            None => CodeResult::Error("The Steam lobby lost its address".into()),
                        }
                    }
                    Some(_) => CodeResult::Error(
                        "Code matches multiple lobbies. Ask for the Steam address".into(),
                    ),
                    None => CodeResult::Error("Steam could not look up the lobby code".into()),
                });
            }
        }
    }

    pub(super) fn listen(
        &mut self,
        port: u16,
        shared: Arc<HostedServerShared>,
    ) -> Result<String, String> {
        self.close_stopped_listeners();
        let handle = unsafe { (self.api.listen)(self.network, port.into(), 0, ptr::null()) };
        if handle == 0 {
            return Err(format!("Could not listen on Steam virtual port {port}"));
        }
        self.listeners.insert(handle, shared);
        Ok(format!("steam://{}:{port}", self.id))
    }

    fn connect(
        &mut self,
        url: &str,
        sender: Sender<ClientEvent>,
    ) -> Result<(u32, String, Rc<Cell<bool>>), String> {
        let (host_id, port) = parse_url(url)?;
        let mut identity = Identity([0; 136]);
        let handle = unsafe {
            (self.api.set_id)(&mut identity, host_id);
            (self.api.connect)(self.network, &identity, port.into(), 0, ptr::null())
        };
        if handle == 0 {
            return Err(format!("Could not start Steam connection to {url}"));
        }
        let token = Uuid::now_v7();
        let mut hello = HELLO.to_vec();
        hello.extend_from_slice(token.as_bytes());
        let ready = Rc::new(Cell::new(false));
        self.outgoing.insert(
            handle,
            Outgoing {
                events: sender,
                hello: Some(hello),
                ready: ready.clone(),
                pending: VecDeque::new(),
                pending_bytes: 0,
                deadline: Instant::now() + TIMEOUT,
            },
        );
        Ok((handle, format!("{}:{token}", self.id), ready))
    }

    pub(super) fn send_client(&mut self, handle: u32, payload: Vec<u8>) -> bool {
        if payload.len() > MAX_PAYLOAD {
            return false;
        }
        let Some(client) = self.outgoing.get_mut(&handle) else {
            return false;
        };
        if client.pending_bytes + payload.len() > MAX_QUEUED_BYTES
            || client.pending.len() >= MAX_QUEUED_PACKETS
        {
            return false;
        }
        client.pending_bytes += payload.len();
        client.pending.push_back(payload);
        true
    }

    pub(super) fn disconnect(&mut self, handle: u32) {
        if self.check_ipc() && self.outgoing.remove(&handle).is_some() {
            self.close(handle, 0, "", false);
        }
    }

    fn send(&self, handle: u32, bytes: &[u8]) -> i32 {
        // Reliable ordered messages, including the first handshake message.
        unsafe {
            (self.api.send)(
                self.network,
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                8,
                ptr::null_mut(),
            )
        }
    }

    fn close(&self, handle: u32, code: i32, reason: &str, linger: bool) {
        let mut end = reason.len().min(127);
        while !reason.is_char_boundary(end) {
            end -= 1;
        }
        let reason = CString::new(reason[..end].replace('\0', " ")).unwrap_or_default();
        unsafe { (self.api.close)(self.network, handle, code, reason.as_ptr(), linger) };
    }

    fn close_stopped_listeners(&mut self) {
        self.listeners.retain(|&handle, shared| {
            if shared.stop_flag.load(Ordering::SeqCst) {
                unsafe { (self.api.close_listen)(self.network, handle) };
                false
            } else {
                true
            }
        });
    }

    fn push_join_request(&mut self, url: String) {
        if self.join_requests.len() == MAX_PER_POLL {
            self.join_requests.pop_front();
        }
        self.join_requests.push_back(url);
    }

    fn request_ticket(&mut self, identity: &str) -> Result<(), String> {
        let identity = CString::new(identity).map_err(|_| "Invalid ticket identity")?;
        if !self.check_ipc() {
            return Err("Steam disconnected".into());
        }
        let user = unsafe { (self.api.user)() };
        if user.is_null() {
            return Err("Steam sign-in is unavailable".into());
        }
        let handle = unsafe { (self.api.web_ticket)(user, identity.as_ptr()) };
        if handle == 0 {
            return Err("Steam could not create a sign-in ticket".into());
        }
        self.ticket_request = Some(handle);
        self.ticket_result = None;
        Ok(())
    }

    fn receive_ticket(&mut self, data: &[u8]) {
        let field =
            |at: usize| i32::from_ne_bytes(data[at..at + 4].try_into().expect("four bytes"));
        if self.ticket_request != Some(field(0) as u32) {
            return;
        }
        self.ticket_request = None;
        let length = usize::try_from(field(8)).unwrap_or(0);
        let ticket = data.get(WEB_TICKET_HEADER..WEB_TICKET_HEADER + length);
        self.ticket_result = Some(match ticket {
            Some(ticket) if field(4) == RESULT_OK && (1..=WEB_TICKET_MAX).contains(&length) => {
                Ok(ticket.iter().map(|byte| format!("{byte:02x}")).collect())
            }
            _ => Err("Steam could not create a sign-in ticket".into()),
        });
    }

    pub(super) fn poll(&mut self) {
        if !self.check_ipc() {
            return;
        }
        self.close_stopped_listeners();
        unsafe { (self.api.run_frame)(self.pipe) };
        for _ in 0..MAX_PER_POLL {
            let mut callback = Callback {
                user: 0,
                id: 0,
                data: ptr::null(),
                len: 0,
            };
            if !unsafe { (self.api.next_callback)(self.pipe, &mut callback) } {
                break;
            }
            if matches!(callback.id, 117 | 704) {
                // IPCFailure_t and SteamShutdown_t invalidate this SDK session.
                unsafe { (self.api.free_callback)(self.pipe) };
                self.abandon_ipc();
                return;
            }
            let change = if callback.id == 1221
                && callback.len >= size_of::<ConnectionChange>() as i32
                && !callback.data.is_null()
            {
                Some(unsafe { callback.data.cast::<ConnectionChange>().read_unaligned() })
            } else {
                None
            };
            #[cfg(target_os = "linux")]
            if callback.id == OVERLAY_ACTIVATED && callback.len >= 1 && !callback.data.is_null() {
                self.overlay_active = unsafe { *callback.data != 0 };
            }
            if callback.id == WEB_TICKET
                && callback.len >= WEB_TICKET_HEADER as i32
                && !callback.data.is_null()
            {
                let data =
                    unsafe { std::slice::from_raw_parts(callback.data, callback.len as usize) };
                self.receive_ticket(data);
            }
            if callback.id == 703
                && callback.len >= size_of::<CallCompleted>() as i32
                && !callback.data.is_null()
            {
                let call = unsafe { callback.data.cast::<CallCompleted>().read_unaligned() };
                self.finish_code_request(call);
            }
            if callback.id == 337 && callback.len >= 264 && !callback.data.is_null() {
                // GameRichPresenceJoinRequested_t stores the string after the 64-bit friend ID.
                let url =
                    read_text(unsafe { std::slice::from_raw_parts(callback.data.add(8), 256) });
                if parse_url(&url).is_ok() {
                    self.push_join_request(url);
                }
            }
            unsafe { (self.api.free_callback)(self.pipe) };
            if let Some(change) = change {
                self.connection_changed(change);
            }
        }

        let connections: Vec<u32> = self
            .incoming
            .keys()
            .chain(self.outgoing.keys())
            .copied()
            .collect();
        for handle in connections {
            for _ in 0..MAX_PER_POLL {
                let mut message = ptr::null_mut();
                if unsafe { (self.api.receive)(self.network, handle, &mut message, 1) } != 1
                    || message.is_null()
                {
                    break;
                }
                let bytes = unsafe {
                    let message_ref = &*message;
                    let len = message_ref.len;
                    let bytes = if len == 0 {
                        Some(Vec::new())
                    } else if (1..=MAX_PAYLOAD as i32).contains(&len) && !message_ref.data.is_null()
                    {
                        Some(std::slice::from_raw_parts(message_ref.data, len as usize).to_vec())
                    } else {
                        None
                    };
                    (self.api.release)(message);
                    bytes
                };
                if !bytes.is_some_and(|bytes| self.receive(handle, bytes)) {
                    self.finish(handle, "Invalid Steam server packet".into(), false);
                    break;
                }
            }
            self.flush_server(handle);
            self.flush_outgoing(handle);
        }
    }

    fn connection_changed(&mut self, change: ConnectionChange) {
        let handle = change.handle;
        match change.info.state {
            1 if change.info.listen_socket != 0 => {
                let listener = change.info.listen_socket;
                let identity = change.info.identity;
                let id = unsafe { (self.api.get_id)(&identity) };
                if let Some(shared) = self.listeners.get(&listener)
                    && id != 0
                    && unsafe { (self.api.accept)(self.network, handle) } == RESULT_OK
                {
                    self.incoming.insert(
                        handle,
                        ServerPeer {
                            shared: shared.clone(),
                            steam_id: id,
                            key: None,
                            deadline: Instant::now() + TIMEOUT,
                        },
                    );
                } else {
                    self.close(handle, 0, "Steam server is unavailable", false);
                }
            }
            3 => {
                if let Some(client) = self.outgoing.get_mut(&handle)
                    && let Some(hello) = client.hello.take()
                {
                    if self.send(handle, &hello) != RESULT_OK {
                        self.finish(
                            handle,
                            "Could not send Steam connection handshake".into(),
                            false,
                        );
                    }
                }
            }
            0 | 4 | 5 => {
                let debug = read_text(&change.info.debug);
                let reason = if debug.is_empty() {
                    "Steam connection closed".to_owned()
                } else {
                    debug
                };
                self.finish(handle, reason, change.info.end_reason == KICKED);
            }
            _ => {}
        }
    }

    fn receive(&mut self, handle: u32, bytes: Vec<u8>) -> bool {
        if let Some(client) = self.outgoing.get(&handle) {
            if !client.ready.get() {
                if bytes != ACCEPTED || client.hello.is_some() {
                    return false;
                }
                client.ready.set(true);
                return true;
            }
            return client.events.send(ClientEvent::Payload(bytes)).is_ok();
        }
        let Some(peer) = self.incoming.get(&handle) else {
            return false;
        };
        if let Some(key) = &peer.key {
            if client_is_active(&peer.shared, key) {
                let _ = peer
                    .shared
                    .inbound_sender
                    .send(ServerInboundEvent::Payload {
                        client_key: key.clone(),
                        payload: bytes,
                    });
            }
            return true;
        }
        let Some(token) = bytes
            .strip_prefix(HELLO)
            .and_then(|token| Uuid::from_slice(token).ok())
        else {
            return false;
        };
        let client_key = format!("{}:{token}", peer.steam_id);
        {
            let mut clients = lock_clients(&peer.shared);
            if clients.contains_key(&client_key) || peer.shared.stop_flag.load(Ordering::SeqCst) {
                return false;
            }
            if self.send(handle, ACCEPTED) != RESULT_OK {
                return false;
            }
            let mut client = new_runtime_client_state(false, None);
            client.steam_id = Some(peer.steam_id.to_string());
            clients.insert(client_key.clone(), client);
        }
        let peer = self.incoming.get_mut(&handle).expect("Steam peer exists");
        peer.key = Some(client_key.clone());
        let _ = peer
            .shared
            .inbound_sender
            .send(ServerInboundEvent::Connected { client_key });
        true
    }

    fn flush_server(&mut self, handle: u32) {
        let Some(peer) = self.incoming.get(&handle) else {
            return;
        };
        if peer.shared.stop_flag.load(Ordering::SeqCst) {
            self.finish(handle, "Steam server stopped".into(), false);
            return;
        }
        let Some(key) = &peer.key else {
            if Instant::now() >= peer.deadline {
                self.finish(handle, "Steam connection handshake timed out".into(), false);
            }
            return;
        };
        for _ in 0..MAX_PER_POLL {
            match wait_for_client_event(&peer.shared, key, Duration::ZERO) {
                PollResult::Message(bytes) => match self.send(handle, &bytes) {
                    RESULT_OK => {}
                    RESULT_LIMIT_EXCEEDED => {
                        if let Some(client) = lock_clients(&peer.shared).get_mut(key) {
                            client.outbound_messages.push_front(bytes);
                        }
                        return;
                    }
                    _ => {
                        self.finish(handle, "Could not send Steam server packet".into(), false);
                        return;
                    }
                },
                PollResult::Empty => return,
                PollResult::Kicked(reason) => {
                    self.incoming.remove(&handle);
                    self.close(handle, KICKED, &reason.unwrap_or_default(), true);
                    return;
                }
                PollResult::UnknownClient => {
                    self.finish(handle, "Steam server client disappeared".into(), false);
                    return;
                }
            }
        }
    }

    fn flush_outgoing(&mut self, handle: u32) {
        let Some(client) = self.outgoing.get(&handle) else {
            return;
        };
        if !client.ready.get() {
            if Instant::now() >= client.deadline {
                self.finish(handle, "Steam connection timed out".into(), false);
            }
            return;
        }
        for _ in 0..MAX_PER_POLL {
            let Some(payload) = self
                .outgoing
                .get(&handle)
                .and_then(|client| client.pending.front())
            else {
                return;
            };
            match self.send(handle, payload) {
                RESULT_OK => {
                    let client = self.outgoing.get_mut(&handle).expect("Steam client exists");
                    if let Some(payload) = client.pending.pop_front() {
                        client.pending_bytes -= payload.len();
                    }
                }
                RESULT_LIMIT_EXCEEDED => return,
                _ => {
                    self.finish(handle, "Could not send Steam client packet".into(), false);
                    return;
                }
            }
        }
    }

    fn finish(&mut self, handle: u32, reason: String, kicked: bool) {
        if let Some(client) = self.outgoing.remove(&handle) {
            client.ready.set(false);
            let event = if kicked {
                ClientEvent::Kicked(Some(reason.clone()))
            } else {
                ClientEvent::Closed(Some(reason.clone()))
            };
            let _ = client.events.send(event);
        } else if let Some(peer) = self.incoming.remove(&handle) {
            if let Some(key) = &peer.key {
                disconnect_client(&peer.shared, key, Some(reason.clone()));
            }
        } else {
            return;
        }
        self.close(handle, 0, &reason, false);
    }
}

impl Steam {
    pub(super) fn shutdown(&mut self) {
        if !self.check_ipc() {
            return;
        }

        for &handle in self.incoming.keys().chain(self.outgoing.keys()) {
            self.close(handle, 0, "Steam session ended", false);
        }
        self.incoming.clear();
        self.outgoing.clear();
        for (handle, shared) in self.listeners.drain() {
            stop_hosted_server(&shared, "Steam session ended");
            unsafe { (self.api.close_listen)(self.network, handle) };
        }
        self.clear_join_code();
        unsafe { (self.api.shutdown)() };
        self.pipe = 0;
        INITIALIZED.store(false, Ordering::Release);
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn read_text(buffer: &[u8]) -> String {
    let end = buffer
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

pub(super) fn get_or_init(
    state: &Rc<RefCell<ServersState>>,
    root: &Path,
) -> Result<Rc<RefCell<Steam>>, String> {
    let mut state = state.borrow_mut();
    if let Some(steam) = &state.steam {
        return if steam.borrow_mut().check_ipc() {
            Ok(steam.clone())
        } else {
            Err("Steam disconnected. Restart the game after Steam is running again.".into())
        };
    }
    let steam = Rc::new(RefCell::new(Steam::initialize(root)?));
    state.steam = Some(steam.clone());
    Ok(steam)
}

pub(super) fn connect_client(
    lua: &Lua,
    state: Rc<RefCell<ServersState>>,
    root: &Path,
    url: &str,
) -> mlua::Result<Table> {
    parse_url(url).map_err(mlua::Error::external)?;
    let steam = get_or_init(&state, root).map_err(mlua::Error::external)?;
    let (events, receiver) = mpsc::channel();
    let (handle, key, ready) = steam
        .borrow_mut()
        .connect(url, events)
        .map_err(mlua::Error::external)?;
    let client_id = {
        let mut state = state.borrow_mut();
        let id = state.next_client_id;
        state.next_client_id = state.next_client_id.saturating_add(1);
        state.clients.insert(
            id,
            ClientHandleState {
                key,
                is_host: false,
                connected: true,
                kick_reason: None,
                callbacks: Vec::new(),
                receiver,
                transport: ClientTransport::Steam {
                    handle,
                    steam,
                    ready,
                },
            },
        );
        id
    };
    create_client_handle(lua, state, client_id)
}

pub(super) fn install(
    lua: &Lua,
    module: &Table,
    state: &Rc<RefCell<ServersState>>,
    root: PathBuf,
) -> mlua::Result<()> {
    let init = state.clone();
    let init_root = root.clone();
    module.set(
        "initSteam",
        lua.create_function(move |_, ()| {
            Ok(match get_or_init(&init, &init_root) {
                Ok(_) => (true, None),
                Err(error) => (false, Some(error)),
            })
        })?,
    )?;
    let id = state.clone();
    module.set(
        "getSteamId",
        lua.create_function(move |_, ()| {
            Ok(id
                .borrow()
                .steam
                .as_ref()
                .filter(|steam| steam.borrow().pipe != 0)
                .map(|steam| steam.borrow().id.to_string()))
        })?,
    )?;
    let persona = state.clone();
    module.set(
        "getSteamPersonaName",
        lua.create_function(move |_, ()| {
            let state = persona.borrow();
            Ok(state.steam.as_ref().and_then(|steam| {
                let mut steam = steam.borrow_mut();
                if !steam.check_ipc() {
                    return None;
                }
                let friends = unsafe { (steam.api.friends)() };
                if friends.is_null() {
                    return None;
                }
                let name = unsafe { (steam.api.persona)(friends) };
                (!name.is_null()).then(|| {
                    unsafe { CStr::from_ptr(name) }
                        .to_string_lossy()
                        .into_owned()
                })
            }))
        })?,
    )?;
    let invite = state.clone();
    module.set(
        "inviteSteam",
        lua.create_function(move |_, url: String| {
            parse_url(&url).map_err(mlua::Error::external)?;
            let state = invite.borrow();
            let Some(steam) = &state.steam else {
                return Ok(false);
            };
            let mut steam = steam.borrow_mut();
            if !steam.check_ipc() {
                return Ok(false);
            }
            let friends = unsafe { (steam.api.friends)() };
            let utils = unsafe { (steam.api.utils)() };
            if friends.is_null()
                || utils.is_null()
                || !unsafe { (steam.api.overlay_enabled)(utils) }
            {
                return Ok(false);
            }
            let url = CString::new(url.trim()).map_err(mlua::Error::external)?;
            unsafe { (steam.api.invite)(friends, url.as_ptr()) };
            Ok(true)
        })?,
    )?;
    let friend_list = state.clone();
    module.set(
        "getSteamFriends",
        lua.create_function(move |lua, ()| {
            let list = lua.create_table()?;
            let state = friend_list.borrow();
            let Some(steam) = &state.steam else {
                return Ok(list);
            };
            let mut steam = steam.borrow_mut();
            if !steam.check_ipc() {
                return Ok(list);
            }
            let api = &steam.api;
            let (friends, utils) = unsafe { ((api.friends)(), (api.utils)()) };
            if friends.is_null() || utils.is_null() {
                return Ok(list);
            }
            let app_id = u64::from(unsafe { (api.app_id)(utils) });
            for index in 0..unsafe { (api.friend_count)(friends, FRIEND_IMMEDIATE) } {
                let id = unsafe { (api.friend_at)(friends, index, FRIEND_IMMEDIATE) };
                if id == 0 {
                    continue;
                }
                let name = unsafe { (api.friend_name)(friends, id) };
                let name = if name.is_null() {
                    String::new()
                } else {
                    unsafe { CStr::from_ptr(name) }
                        .to_string_lossy()
                        .into_owned()
                };
                let mut game = FriendGame::default();
                let in_game = unsafe { (api.friend_game)(friends, id, &mut game) };
                let friend = lua.create_table()?;
                friend.set("steamId", id.to_string())?;
                friend.set("name", name)?;
                friend.set(
                    "status",
                    match unsafe { (api.friend_state)(friends, id) } {
                        1 | 5 | 6 => "online",
                        2 => "busy",
                        3 | 4 => "away",
                        _ => "offline",
                    },
                )?;
                friend.set("playing", in_game && game.game_id & GAME_APP_MASK == app_id)?;
                list.push(friend)?;
            }
            Ok(list)
        })?,
    )?;
    let invite_friend = state.clone();
    module.set(
        "inviteSteamFriend",
        lua.create_function(move |_, (steam_id, url): (String, String)| {
            let steam_id = steam_id
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|id| *id != 0)
                .ok_or_else(|| mlua::Error::external("Steam IDs must be numeric strings"))?;
            parse_url(&url).map_err(mlua::Error::external)?;
            let url = CString::new(url.trim()).map_err(mlua::Error::external)?;
            let state = invite_friend.borrow();
            let Some(steam) = &state.steam else {
                return Ok((false, Some("Call servers.initSteam() first")));
            };
            let mut steam = steam.borrow_mut();
            if !steam.check_ipc() {
                return Ok((false, Some("Steam is not running")));
            }
            let friends = unsafe { (steam.api.friends)() };
            if friends.is_null() {
                return Ok((false, Some("Steam friends are unavailable")));
            }
            // Unlike the invite dialog, this does not need the overlay.
            Ok(
                if unsafe { (steam.api.invite_friend)(friends, steam_id, url.as_ptr()) } {
                    (true, None)
                } else {
                    (false, Some("Steam could not send the invite"))
                },
            )
        })?,
    )?;
    let ticket = state.clone();
    let ticket_root = root.clone();
    module.set(
        "requestSteamTicket",
        lua.create_function(move |_, identity: String| {
            let result = get_or_init(&ticket, &ticket_root)
                .and_then(|steam| steam.borrow_mut().request_ticket(&identity));
            Ok((result.is_ok(), result.err()))
        })?,
    )?;
    let tickets = state.clone();
    module.set(
        "pollSteamTicket",
        lua.create_function(move |_, ()| {
            let state = tickets.borrow();
            let result = state
                .steam
                .as_ref()
                .and_then(|steam| steam.borrow_mut().ticket_result.take());
            Ok(match result {
                Some(Ok(ticket)) => (Some(ticket), None),
                Some(Err(error)) => (None, Some(error)),
                None => (None, None),
            })
        })?,
    )?;
    let publish = state.clone();
    let publish_root = root.clone();
    module.set(
        "publishSteamJoinCode",
        lua.create_function(move |_, (code, address): (String, String)| {
            let result = get_or_init(&publish, &publish_root)
                .and_then(|steam| steam.borrow_mut().publish_join_code(&code, &address));
            Ok((result.is_ok(), result.err()))
        })?,
    )?;
    let find = state.clone();
    module.set(
        "findSteamJoinCode",
        lua.create_function(move |_, code: String| {
            let result = get_or_init(&find, &root)
                .and_then(|steam| steam.borrow_mut().find_join_code(&code));
            Ok((result.is_ok(), result.err()))
        })?,
    )?;
    let results = state.clone();
    module.set(
        "pollSteamJoinCode",
        lua.create_function(move |_, ()| {
            let result = results
                .borrow()
                .steam
                .as_ref()
                .and_then(|steam| steam.borrow_mut().code_result.take());
            Ok(match result {
                Some(CodeResult::Published(code)) => (Some("published"), Some(code)),
                Some(CodeResult::Found(address)) => (Some("found"), Some(address)),
                Some(CodeResult::Error(error)) => (Some("error"), Some(error)),
                None => (None, None),
            })
        })?,
    )?;
    let clear = state.clone();
    module.set(
        "clearSteamJoinCode",
        lua.create_function(move |_, ()| {
            if let Some(steam) = &clear.borrow().steam {
                let mut steam = steam.borrow_mut();
                if steam.check_ipc() {
                    steam.clear_join_code();
                }
            }
            Ok(())
        })?,
    )?;
    let requests = state.clone();
    module.set(
        "takeSteamJoinRequest",
        lua.create_function(move |_, ()| {
            Ok(requests
                .borrow()
                .steam
                .as_ref()
                .and_then(|steam| steam.borrow_mut().join_requests.pop_front()))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the Steamworks binary, a signed-in Steam client, and an App ID"]
    fn live_steam_service_round_trips_named_events() -> mlua::Result<()> {
        let lua = Lua::new();
        add_servers_module(
            &lua,
            std::env::current_dir().map_err(mlua::Error::external)?,
        )?;
        lua.load(
            r#"
            local ready, reason = servers.initSteam()
            assert(ready, reason)
            assert(servers.getSteamPersonaName() ~= nil)
            local service = servers.define({
                onConnect = function(_, peer)
                    steamPeerId = peer.steamId
                end,
                onMessage = function(_, peer, event, data)
                    if event == "probe" then
                        peer:emit("pong", data)
                    end
                end,
            })
            host = service:host(88, { transport = "steam" })
            assert(host.url == "steam://" .. servers.getSteamId() .. ":88")
            client = service:connect(host.url)
            client:on("pong", function(data) pong = data.message end)
            assert(client:emit("probe", {message = "live echo"}))
        "#,
        )
        .exec()?;

        let module: Table = lua.globals().get("servers")?;
        let poll: Function = module.get("_poll")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while lua.globals().get::<Option<String>>("pong")?.is_none() && Instant::now() < deadline {
            poll.call::<()>(())?;
            thread::sleep(Duration::from_millis(20));
        }
        lua.load(
            r#"
            assert(client.isConnected(), client.getKickReason())
            assert(steamPeerId == servers.getSteamId())
            assert(pong == "live echo")
            assert(client.disconnect())
            assert(host.stop())
        "#,
        )
        .exec()?;
        poll.call::<()>(())
    }
}
