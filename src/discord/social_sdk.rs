//! Backend for the Discord Social SDK (`discord_partner_sdk`), through its C
//! API (`cdiscord.h`).
//!
//! Rich Presence and invitations work through the running Discord app without
//! signing in. After the player signs in once (OAuth2 with PKCE, no client
//! secret), the SDK also exposes their display name and avatar. The refresh
//! token is saved in the game's save folder so later launches sign in silently.
//!
//! Ownership rules from the SDK's C++ wrapper (`discordpp.h`), which this
//! follows: strings the SDK returns or passes to callbacks are freed with
//! `Discord_Free`; handles it returns or passes to callbacks belong to the
//! caller and are dropped with their `_Drop` function; setters copy their
//! arguments.

use super::native::{ActivityInput, Backend, Friend, Inbox, Request, UserInfo, find_library, push};
use libloading::Library;
use std::cell::{Cell, RefCell, UnsafeCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, Instant};

pub(super) const LIBRARY: &str = if cfg!(windows) {
    "discord_partner_sdk.dll"
} else if cfg!(target_os = "macos") {
    "libdiscord_partner_sdk.dylib"
} else {
    "libdiscord_partner_sdk.so"
};

pub(super) fn library_path(root: &Path) -> Option<PathBuf> {
    // Folders inside the extracted SDK download.
    let sdk_dir = if cfg!(all(windows, target_arch = "aarch64")) {
        "bin/release/arm64"
    } else if cfg!(windows) {
        "bin/release"
    } else {
        "lib/release"
    };
    find_library(root, LIBRARY, "NEOLOVE_DISCORD_SOCIAL_SDK", &[sdk_dir])
}

/// Every SDK object is a struct holding one opaque pointer.
#[repr(C)]
#[derive(Clone, Copy)]
struct Handle {
    opaque: *mut c_void,
}

impl Handle {
    const NULL: Self = Self {
        opaque: ptr::null_mut(),
    };
}

#[repr(C)]
struct HandleSpan {
    ptr: *mut Handle,
    size: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DString {
    ptr: *mut u8,
    size: usize,
}

impl DString {
    const EMPTY: Self = Self {
        ptr: ptr::null_mut(),
        size: 0,
    };

    /// Borrows `text` for the duration of one SDK call, which copies it.
    fn of(text: &str) -> Self {
        Self {
            ptr: text.as_ptr().cast_mut(),
            size: text.len(),
        }
    }
}

type FreeFn = unsafe extern "C" fn(*mut c_void);
type StatusCb = unsafe extern "C" fn(i32, i32, i32, *mut c_void);
type ResultCb = unsafe extern "C" fn(*mut Handle, *mut c_void);
type AuthorizeCb = unsafe extern "C" fn(*mut Handle, DString, DString, *mut c_void);
type TokenCb = unsafe extern "C" fn(*mut Handle, DString, DString, i32, i32, DString, *mut c_void);
type JoinCb = unsafe extern "C" fn(DString, *mut c_void);
type InviteCb = unsafe extern "C" fn(*mut Handle, *mut c_void);
type AcceptCb = unsafe extern "C" fn(*mut Handle, DString, *mut c_void);
type AppUserCb = unsafe extern "C" fn(*mut Handle, *mut Handle, *mut c_void);
type VoidCb = unsafe extern "C" fn(*mut c_void);

// Keep the library alive for all calls through its function pointers. Resolve
// every symbol up front so an incompatible binary fails cleanly.
macro_rules! social_api {
    ($($field:ident: fn($($arg:ty),*) $(-> $ret:ty)? = $symbol:literal),* $(,)?) => {
        struct Api {
            $($field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            _library: Library,
        }

        impl Api {
            fn load(path: &Path) -> Result<Self, String> {
                let library = unsafe { Library::new(path) }.map_err(|err| {
                    format!("Could not load the Discord Social SDK from {}: {err}", path.display())
                })?;
                $(let $field = unsafe {
                    library
                        .get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(concat!($symbol, "\0").as_bytes())
                        .map(|symbol| *symbol)
                        .map_err(|err| format!("Incompatible Discord Social SDK library ({}): {err}", $symbol))?
                };)*
                Ok(Self { $($field,)* _library: library })
            }
        }
    };
}

social_api! {
    free: fn(*mut c_void) = "Discord_Free",
    run_callbacks: fn() = "Discord_RunCallbacks",
    client_init: fn(*mut Handle) = "Discord_Client_Init",
    client_drop: fn(*mut Handle) = "Discord_Client_Drop",
    set_application_id: fn(*mut Handle, u64) = "Discord_Client_SetApplicationId",
    connect: fn(*mut Handle) = "Discord_Client_Connect",
    disconnect: fn(*mut Handle) = "Discord_Client_Disconnect",
    set_status_callback: fn(*mut Handle, StatusCb, FreeFn, *mut c_void) = "Discord_Client_SetStatusChangedCallback",
    presence_scopes: fn(*mut DString) = "Discord_Client_GetDefaultPresenceScopes",
    create_verifier: fn(*mut Handle, *mut Handle) = "Discord_Client_CreateAuthorizationCodeVerifier",
    authorize: fn(*mut Handle, *mut Handle, AuthorizeCb, FreeFn, *mut c_void) = "Discord_Client_Authorize",
    abort_authorize: fn(*mut Handle) = "Discord_Client_AbortAuthorize",
    get_token: fn(*mut Handle, u64, DString, DString, DString, TokenCb, FreeFn, *mut c_void) = "Discord_Client_GetToken",
    refresh_token: fn(*mut Handle, u64, DString, TokenCb, FreeFn, *mut c_void) = "Discord_Client_RefreshToken",
    update_token: fn(*mut Handle, i32, DString, ResultCb, FreeFn, *mut c_void) = "Discord_Client_UpdateToken",
    set_token_expiration_callback: fn(*mut Handle, VoidCb, FreeFn, *mut c_void) = "Discord_Client_SetTokenExpirationCallback",
    current_user: fn(*mut Handle, *mut Handle) -> bool = "Discord_Client_GetCurrentUserV2",
    app_user: fn(*mut Handle, u64, AppUserCb, FreeFn, *mut c_void) = "Discord_Client_GetDiscordClientConnectedUser",
    get_user: fn(*mut Handle, u64, *mut Handle) -> bool = "Discord_Client_GetUser",
    update_presence: fn(*mut Handle, *mut Handle, ResultCb, FreeFn, *mut c_void) = "Discord_Client_UpdateRichPresence",
    clear_presence: fn(*mut Handle) = "Discord_Client_ClearRichPresence",
    register_launch_command: fn(*mut Handle, u64, DString) -> bool = "Discord_Client_RegisterLaunchCommand",
    register_launch_steam: fn(*mut Handle, u64, u32) -> bool = "Discord_Client_RegisterLaunchSteamApplication",
    set_join_callback: fn(*mut Handle, JoinCb, FreeFn, *mut c_void) = "Discord_Client_SetActivityJoinCallback",
    set_invite_callback: fn(*mut Handle, InviteCb, FreeFn, *mut c_void) = "Discord_Client_SetActivityInviteCreatedCallback",
    accept_invite: fn(*mut Handle, *mut Handle, AcceptCb, FreeFn, *mut c_void) = "Discord_Client_AcceptActivityInvite",
    join_request_reply: fn(*mut Handle, *mut Handle, ResultCb, FreeFn, *mut c_void) = "Discord_Client_SendActivityJoinRequestReply",
    send_invite: fn(*mut Handle, u64, DString, ResultCb, FreeFn, *mut c_void) = "Discord_Client_SendActivityInvite",
    send_join_request: fn(*mut Handle, u64, ResultCb, FreeFn, *mut c_void) = "Discord_Client_SendActivityJoinRequest",
    relationships: fn(*mut Handle, i32, *mut HandleSpan) = "Discord_Client_GetRelationshipsByGroup",
    relationship_drop: fn(*mut Handle) = "Discord_RelationshipHandle_Drop",
    relationship_discord_type: fn(*mut Handle) -> i32 = "Discord_RelationshipHandle_DiscordRelationshipType",
    relationship_game_type: fn(*mut Handle) -> i32 = "Discord_RelationshipHandle_GameRelationshipType",
    relationship_user: fn(*mut Handle, *mut Handle) -> bool = "Discord_RelationshipHandle_User",
    user_status: fn(*mut Handle) -> i32 = "Discord_UserHandle_Status",
    result_drop: fn(*mut Handle) = "Discord_ClientResult_Drop",
    result_successful: fn(*mut Handle) -> bool = "Discord_ClientResult_Successful",
    result_to_string: fn(*mut Handle, *mut DString) = "Discord_ClientResult_ToString",
    args_init: fn(*mut Handle) = "Discord_AuthorizationArgs_Init",
    args_drop: fn(*mut Handle) = "Discord_AuthorizationArgs_Drop",
    args_set_client_id: fn(*mut Handle, u64) = "Discord_AuthorizationArgs_SetClientId",
    args_set_scopes: fn(*mut Handle, DString) = "Discord_AuthorizationArgs_SetScopes",
    args_set_code_challenge: fn(*mut Handle, *mut Handle) = "Discord_AuthorizationArgs_SetCodeChallenge",
    verifier_drop: fn(*mut Handle) = "Discord_AuthorizationCodeVerifier_Drop",
    verifier_challenge: fn(*mut Handle, *mut Handle) = "Discord_AuthorizationCodeVerifier_Challenge",
    verifier_verifier: fn(*mut Handle, *mut DString) = "Discord_AuthorizationCodeVerifier_Verifier",
    challenge_drop: fn(*mut Handle) = "Discord_AuthorizationCodeChallenge_Drop",
    user_drop: fn(*mut Handle) = "Discord_UserHandle_Drop",
    user_id: fn(*mut Handle) -> u64 = "Discord_UserHandle_Id",
    user_username: fn(*mut Handle, *mut DString) = "Discord_UserHandle_Username",
    user_display_name: fn(*mut Handle, *mut DString) = "Discord_UserHandle_DisplayName",
    user_global_name: fn(*mut Handle, *mut DString) -> bool = "Discord_UserHandle_GlobalName",
    user_avatar_url: fn(*mut Handle, i32, i32, *mut DString) = "Discord_UserHandle_AvatarUrl",
    user_is_provisional: fn(*mut Handle) -> bool = "Discord_UserHandle_IsProvisional",
    activity_init: fn(*mut Handle) = "Discord_Activity_Init",
    activity_drop: fn(*mut Handle) = "Discord_Activity_Drop",
    activity_set_type: fn(*mut Handle, i32) = "Discord_Activity_SetType",
    activity_set_state: fn(*mut Handle, *mut DString) = "Discord_Activity_SetState",
    activity_set_details: fn(*mut Handle, *mut DString) = "Discord_Activity_SetDetails",
    activity_set_assets: fn(*mut Handle, *mut Handle) = "Discord_Activity_SetAssets",
    activity_set_timestamps: fn(*mut Handle, *mut Handle) = "Discord_Activity_SetTimestamps",
    activity_set_party: fn(*mut Handle, *mut Handle) = "Discord_Activity_SetParty",
    activity_set_secrets: fn(*mut Handle, *mut Handle) = "Discord_Activity_SetSecrets",
    activity_set_platforms: fn(*mut Handle, i32) = "Discord_Activity_SetSupportedPlatforms",
    assets_init: fn(*mut Handle) = "Discord_ActivityAssets_Init",
    assets_drop: fn(*mut Handle) = "Discord_ActivityAssets_Drop",
    assets_set_large_image: fn(*mut Handle, *mut DString) = "Discord_ActivityAssets_SetLargeImage",
    assets_set_large_text: fn(*mut Handle, *mut DString) = "Discord_ActivityAssets_SetLargeText",
    assets_set_small_image: fn(*mut Handle, *mut DString) = "Discord_ActivityAssets_SetSmallImage",
    assets_set_small_text: fn(*mut Handle, *mut DString) = "Discord_ActivityAssets_SetSmallText",
    timestamps_init: fn(*mut Handle) = "Discord_ActivityTimestamps_Init",
    timestamps_drop: fn(*mut Handle) = "Discord_ActivityTimestamps_Drop",
    timestamps_set_start: fn(*mut Handle, u64) = "Discord_ActivityTimestamps_SetStart",
    timestamps_set_end: fn(*mut Handle, u64) = "Discord_ActivityTimestamps_SetEnd",
    party_init: fn(*mut Handle) = "Discord_ActivityParty_Init",
    party_drop: fn(*mut Handle) = "Discord_ActivityParty_Drop",
    party_set_id: fn(*mut Handle, DString) = "Discord_ActivityParty_SetId",
    party_set_current_size: fn(*mut Handle, i32) = "Discord_ActivityParty_SetCurrentSize",
    party_set_max_size: fn(*mut Handle, i32) = "Discord_ActivityParty_SetMaxSize",
    party_set_privacy: fn(*mut Handle, i32) = "Discord_ActivityParty_SetPrivacy",
    secrets_init: fn(*mut Handle) = "Discord_ActivitySecrets_Init",
    secrets_drop: fn(*mut Handle) = "Discord_ActivitySecrets_Drop",
    secrets_set_join: fn(*mut Handle, DString) = "Discord_ActivitySecrets_SetJoin",
    invite_drop: fn(*mut Handle) = "Discord_ActivityInvite_Drop",
    invite_sender_id: fn(*mut Handle) -> u64 = "Discord_ActivityInvite_SenderId",
    invite_type: fn(*mut Handle) -> i32 = "Discord_ActivityInvite_Type",
}

const STATUS_DISCONNECTED: i32 = 0;
const STATUS_READY: i32 = 3;
const TOKEN_BEARER: i32 = 1;
const AVATAR_GIF: i32 = 0;
const AVATAR_PNG: i32 = 2;
const PLATFORM_DESKTOP: i32 = 1;
const INVITE_JOIN: i32 = 1;
const INVITE_JOIN_REQUEST: i32 = 5;
const RELATIONSHIP_FRIEND: i32 = 1;
const GROUP_PLAYING: i32 = 0;
const GROUP_ONLINE: i32 = 1;
const GROUP_OFFLINE: i32 = 2;
const NOT_SIGNED_IN: &str = "Sign in with discord.signIn() first";
const MAX_PENDING: usize = 64;
const APP_USER_RETRY: Duration = Duration::from_secs(2);

struct PendingInvite {
    kind: i32,
    sender: u64,
    handle: Handle,
}

/// Everything callbacks touch. It is allocated once and only ever shared, so
/// callbacks dispatched from `Discord_RunCallbacks` never alias a `&mut`.
struct Shared {
    client: UnsafeCell<Handle>,
    app_id: u64,
    inbox: RefCell<Inbox>,
    status: Cell<i32>,
    signing_in: Cell<bool>,
    verifier: RefCell<Option<(Handle, String)>>,
    pending: RefCell<Vec<PendingInvite>>,
    refresh: RefCell<Option<String>>,
    app_user: RefCell<Option<UserInfo>>,
    app_user_asked: Cell<Option<Instant>>,
    token_path: PathBuf,
    // Declared last so the library is unloaded after everything else.
    api: Api,
}

/// The SDK frees callback state with this. NeoLOVE's state outlives the client.
unsafe extern "C" fn keep(_: *mut c_void) {}

unsafe fn shared<'a>(data: *mut c_void) -> &'a Shared {
    unsafe { &*data.cast::<Shared>() }
}

impl Shared {
    fn client(&self) -> *mut Handle {
        self.client.get()
    }

    fn data(&self) -> *mut c_void {
        (self as *const Shared).cast_mut().cast()
    }

    /// Copies and frees a string the SDK handed over.
    fn take(&self, value: DString) -> String {
        if value.ptr.is_null() {
            return String::new();
        }
        let text =
            String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(value.ptr, value.size) })
                .into_owned();
        unsafe { (self.api.free)(value.ptr.cast()) };
        text
    }

    fn read(&self, f: impl FnOnce(*mut DString)) -> String {
        let mut value = DString::EMPTY;
        f(&mut value);
        self.take(value)
    }

    /// Consumes a `ClientResult` passed to a callback.
    fn check(&self, result: *mut Handle) -> Result<(), String> {
        if result.is_null() {
            return Ok(());
        }
        let outcome = if unsafe { (self.api.result_successful)(result) } {
            Ok(())
        } else {
            Err(self.read(|out| unsafe { (self.api.result_to_string)(result, out) }))
        };
        unsafe { (self.api.result_drop)(result) };
        outcome
    }

    fn save_refresh_token(&self, token: &str) {
        *self.refresh.borrow_mut() = Some(token.to_owned());
        if let Err(error) = write_private(&self.token_path, token) {
            eprintln!("Could not save the Discord sign-in: {error}");
        }
    }

    fn forget_token(&self) {
        self.refresh.borrow_mut().take();
        let _ = std::fs::remove_file(&self.token_path);
    }

    fn refresh_session(&self) {
        let Some(token) = self.refresh.borrow().clone() else {
            return;
        };
        self.signing_in.set(true);
        unsafe {
            (self.api.refresh_token)(
                self.client(),
                self.app_id,
                DString::of(&token),
                on_token,
                keep,
                self.data(),
            )
        };
    }

    /// Copies and drops a user handle that the SDK handed over.
    fn take_user(&self, mut user: Handle) -> UserInfo {
        let api = &self.api;
        unsafe {
            let mut global = DString::EMPTY;
            let global_name =
                (api.user_global_name)(&mut user, &mut global).then(|| self.take(global));
            let info = UserInfo {
                id: (api.user_id)(&mut user),
                username: self.read(|out| (api.user_username)(&mut user, out)),
                display_name: self.read(|out| (api.user_display_name)(&mut user, out)),
                global_name,
                avatar_url: self
                    .read(|out| (api.user_avatar_url)(&mut user, AVATAR_GIF, AVATAR_PNG, out)),
                discriminator: None,
                provisional: (api.user_is_provisional)(&mut user),
            };
            (api.user_drop)(&mut user);
            info
        }
    }

    fn user_names(&self, user_id: u64) -> (String, String) {
        let mut user = Handle::NULL;
        if !unsafe { (self.api.get_user)(self.client(), user_id, &mut user) } {
            return (String::new(), String::new());
        }
        let username = self.read(|out| unsafe { (self.api.user_username)(&mut user, out) });
        let display = self.read(|out| unsafe { (self.api.user_display_name)(&mut user, out) });
        unsafe { (self.api.user_drop)(&mut user) };
        (username, display)
    }

    fn take_pending(&self, kind: i32, sender: u64) -> Option<Handle> {
        let mut pending = self.pending.borrow_mut();
        let index = pending
            .iter()
            .position(|invite| invite.kind == kind && invite.sender == sender)?;
        Some(pending.remove(index).handle)
    }
}

fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    std::io::Write::write_all(&mut options.open(path)?, contents.as_bytes())
}

unsafe extern "C" fn on_status(status: i32, error: i32, detail: i32, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    shared.status.set(status);
    if status == STATUS_READY {
        shared.signing_in.set(false);
    }
    if error != 0 {
        let reason = match error {
            1 => "connection failed",
            2 => "connection closed unexpectedly",
            3 => "connection canceled",
            _ => "connection error",
        };
        shared.signing_in.set(false);
        shared
            .inbox
            .borrow_mut()
            .error(format!("Discord {reason} ({detail})"));
    }
}

unsafe extern "C" fn on_authorize(
    result: *mut Handle,
    code: DString,
    redirect: DString,
    data: *mut c_void,
) {
    let shared = unsafe { shared(data) };
    let outcome = shared.check(result);
    let code = shared.take(code);
    let redirect = shared.take(redirect);
    if let Err(error) = outcome {
        shared.signing_in.set(false);
        shared
            .verifier
            .borrow_mut()
            .take()
            .map(|(mut handle, _)| unsafe { (shared.api.verifier_drop)(&mut handle) });
        shared
            .inbox
            .borrow_mut()
            .error(format!("Discord sign-in failed: {error}"));
        return;
    }
    let verifier = shared
        .verifier
        .borrow()
        .as_ref()
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    unsafe {
        (shared.api.get_token)(
            shared.client(),
            shared.app_id,
            DString::of(&code),
            DString::of(&verifier),
            DString::of(&redirect),
            on_token,
            keep,
            shared.data(),
        )
    };
}

unsafe extern "C" fn on_token(
    result: *mut Handle,
    access: DString,
    refresh: DString,
    token_type: i32,
    _expires_in: i32,
    scopes: DString,
    data: *mut c_void,
) {
    let shared = unsafe { shared(data) };
    let outcome = shared.check(result);
    let access = shared.take(access);
    let refresh = shared.take(refresh);
    shared.take(scopes);
    if let Some((mut handle, _)) = shared.verifier.borrow_mut().take() {
        unsafe { (shared.api.verifier_drop)(&mut handle) };
    }
    if let Err(error) = outcome {
        // A rejected refresh token will not work later either.
        shared.forget_token();
        shared.signing_in.set(false);
        shared
            .inbox
            .borrow_mut()
            .error(format!("Discord sign-in failed: {error}"));
        return;
    }
    if !refresh.is_empty() {
        shared.save_refresh_token(&refresh);
    }
    let token_type = if token_type == 0 { 0 } else { TOKEN_BEARER };
    unsafe {
        (shared.api.update_token)(
            shared.client(),
            token_type,
            DString::of(&access),
            on_token_set,
            keep,
            shared.data(),
        )
    };
}

unsafe extern "C" fn on_token_set(result: *mut Handle, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    match shared.check(result) {
        Ok(()) => unsafe { (shared.api.connect)(shared.client()) },
        Err(error) => {
            shared.signing_in.set(false);
            shared
                .inbox
                .borrow_mut()
                .error(format!("Discord sign-in failed: {error}"));
        }
    }
}

unsafe extern "C" fn on_token_expired(data: *mut c_void) {
    unsafe { shared(data) }.refresh_session();
}

unsafe extern "C" fn on_result(result: *mut Handle, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    if let Err(error) = shared.check(result) {
        shared
            .inbox
            .borrow_mut()
            .error(format!("Discord request failed: {error}"));
    }
}

unsafe extern "C" fn on_app_user(result: *mut Handle, user: *mut Handle, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    // A failure only means that the Discord app is not running, so it is not reported.
    let outcome = shared.check(result);
    let user = unsafe { user.as_ref() }.map(|&user| shared.take_user(user));
    if outcome.is_ok() {
        *shared.app_user.borrow_mut() = user.filter(|user| user.id != 0);
    }
}

unsafe extern "C" fn on_join(secret: DString, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    let secret = shared.take(secret);
    push(&mut shared.inbox.borrow_mut().joins, secret);
}

unsafe extern "C" fn on_invite(invite: *mut Handle, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    let Some(&handle) = (unsafe { invite.as_ref() }) else {
        return;
    };
    let mut handle = handle;
    let kind = unsafe { (shared.api.invite_type)(&mut handle) };
    if kind != INVITE_JOIN && kind != INVITE_JOIN_REQUEST {
        unsafe { (shared.api.invite_drop)(&mut handle) };
        return;
    }
    let sender = unsafe { (shared.api.invite_sender_id)(&mut handle) };
    let (username, display_name) = shared.user_names(sender);
    if let Some(mut old) = shared.take_pending(kind, sender) {
        unsafe { (shared.api.invite_drop)(&mut old) };
    }
    {
        let mut pending = shared.pending.borrow_mut();
        if pending.len() == MAX_PENDING {
            let mut oldest = pending.remove(0).handle;
            unsafe { (shared.api.invite_drop)(&mut oldest) };
        }
        pending.push(PendingInvite {
            kind,
            sender,
            handle,
        });
    }
    let request = Request {
        kind: "join",
        user_id: sender,
        username,
        display_name,
    };
    let mut inbox = shared.inbox.borrow_mut();
    if kind == INVITE_JOIN_REQUEST {
        push(&mut inbox.join_asks, request);
    } else {
        push(&mut inbox.invites, request);
    }
}

unsafe extern "C" fn on_invite_accepted(result: *mut Handle, secret: DString, data: *mut c_void) {
    let shared = unsafe { shared(data) };
    let outcome = shared.check(result);
    let secret = shared.take(secret);
    match outcome {
        Ok(()) => push(&mut shared.inbox.borrow_mut().joins, secret),
        Err(error) => shared
            .inbox
            .borrow_mut()
            .error(format!("Could not accept the Discord invite: {error}")),
    }
}

pub(super) struct Social {
    shared: *mut Shared,
}

impl Social {
    pub(super) fn initialize(path: &Path, data_root: &Path, app_id: u64) -> Result<Self, String> {
        let api = Api::load(path)?;
        let token_path = data_root
            .join(".neolove")
            .join("discord")
            .join(format!("{app_id}.token"));
        let refresh = std::fs::read_to_string(&token_path)
            .ok()
            .map(|token| token.trim().to_owned())
            .filter(|token| !token.is_empty());
        let shared = Box::into_raw(Box::new(Shared {
            client: UnsafeCell::new(Handle::NULL),
            app_id,
            inbox: RefCell::new(Inbox::default()),
            status: Cell::new(STATUS_DISCONNECTED),
            signing_in: Cell::new(false),
            verifier: RefCell::new(None),
            pending: RefCell::new(Vec::new()),
            refresh: RefCell::new(refresh),
            app_user: RefCell::new(None),
            app_user_asked: Cell::new(None),
            token_path,
            api,
        }));
        let social = Self { shared };
        let shared = social.shared();
        let (api, client, data) = (&shared.api, shared.client(), shared.data());
        unsafe {
            (api.client_init)(client);
            // Rich Presence and invitations work through the Discord app with
            // only the application ID; signing in adds the player's profile.
            (api.set_application_id)(client, app_id);
            (api.set_status_callback)(client, on_status, keep, data);
            (api.set_token_expiration_callback)(client, on_token_expired, keep, data);
            // Register before connecting, or a join that launched the game is lost.
            (api.set_join_callback)(client, on_join, keep, data);
            (api.set_invite_callback)(client, on_invite, keep, data);
        }
        shared.refresh_session();
        Ok(social)
    }

    fn shared(&self) -> &Shared {
        unsafe { &*self.shared }
    }

    fn with_text<R>(value: &Option<String>, f: impl FnOnce(*mut DString) -> R) -> Option<R> {
        let text = value.as_ref()?;
        let mut value = DString::of(text);
        Some(f(&mut value))
    }
}

impl Drop for Social {
    fn drop(&mut self) {
        let shared = unsafe { Box::from_raw(self.shared) };
        unsafe {
            for mut invite in shared.pending.borrow_mut().drain(..) {
                (shared.api.invite_drop)(&mut invite.handle);
            }
            if let Some((mut handle, _)) = shared.verifier.borrow_mut().take() {
                (shared.api.verifier_drop)(&mut handle);
            }
            (shared.api.client_drop)(shared.client());
        }
    }
}

impl Backend for Social {
    fn name(&self) -> &'static str {
        "social"
    }

    fn alive(&self) -> bool {
        true
    }

    fn app_id(&self) -> u64 {
        self.shared().app_id
    }

    fn inbox(&self) -> &RefCell<Inbox> {
        &self.shared().inbox
    }

    fn poll(&mut self) {
        unsafe { (self.shared().api.run_callbacks)() };
    }

    fn status(&self) -> &'static str {
        let shared = self.shared();
        match shared.status.get() {
            STATUS_READY => "ready",
            _ if shared.signing_in.get() => "signingIn",
            1 => "connecting",
            2 => "connected",
            4 => "reconnecting",
            5 => "disconnecting",
            6 => "httpWait",
            _ => "disconnected",
        }
    }

    fn signed_in(&self) -> bool {
        self.shared().status.get() == STATUS_READY
    }

    fn sign_in(&mut self) -> Result<(), String> {
        let shared = self.shared();
        if shared.status.get() == STATUS_READY || shared.signing_in.get() {
            return Ok(());
        }
        let api = &shared.api;
        unsafe {
            let mut verifier = Handle::NULL;
            (api.create_verifier)(shared.client(), &mut verifier);
            let verifier_text = shared.read(|out| (api.verifier_verifier)(&mut verifier, out));
            let mut challenge = Handle::NULL;
            (api.verifier_challenge)(&mut verifier, &mut challenge);
            let scopes = shared.read(|out| (api.presence_scopes)(out));

            let mut args = Handle::NULL;
            (api.args_init)(&mut args);
            (api.args_set_client_id)(&mut args, shared.app_id);
            (api.args_set_scopes)(&mut args, DString::of(&scopes));
            (api.args_set_code_challenge)(&mut args, &mut challenge);
            if let Some((mut old, _)) = shared
                .verifier
                .borrow_mut()
                .replace((verifier, verifier_text))
            {
                (api.verifier_drop)(&mut old);
            }
            shared.signing_in.set(true);
            // Opens Discord, or the browser when the app is not installed.
            (api.authorize)(
                shared.client(),
                &mut args,
                on_authorize,
                keep,
                shared.data(),
            );
            (api.args_drop)(&mut args);
            (api.challenge_drop)(&mut challenge);
        }
        Ok(())
    }

    fn sign_out(&mut self) {
        let shared = self.shared();
        shared.signing_in.set(false);
        shared.forget_token();
        unsafe {
            (shared.api.abort_authorize)(shared.client());
            (shared.api.disconnect)(shared.client());
        }
    }

    fn user(&mut self) -> Option<UserInfo> {
        let shared = self.shared();
        let mut user = Handle::NULL;
        if !unsafe { (shared.api.current_user)(shared.client(), &mut user) } {
            return None;
        }
        Some(shared.take_user(user))
    }

    fn app_user(&mut self) -> Option<UserInfo> {
        let shared = self.shared();
        let user = shared.app_user.borrow().clone();
        if user.is_none()
            && shared
                .app_user_asked
                .get()
                .is_none_or(|asked| asked.elapsed() >= APP_USER_RETRY)
        {
            shared.app_user_asked.set(Some(Instant::now()));
            unsafe {
                (shared.api.app_user)(
                    shared.client(),
                    shared.app_id,
                    on_app_user,
                    keep,
                    shared.data(),
                )
            };
        }
        user
    }

    fn set_activity(&mut self, input: &ActivityInput) -> Result<(), String> {
        let shared = self.shared();
        let api = &shared.api;
        unsafe {
            let mut activity = Handle::NULL;
            (api.activity_init)(&mut activity);
            (api.activity_set_type)(&mut activity, input.kind);
            (api.activity_set_platforms)(&mut activity, PLATFORM_DESKTOP);
            Self::with_text(&input.state, |text| {
                (api.activity_set_state)(&mut activity, text)
            });
            Self::with_text(&input.details, |text| {
                (api.activity_set_details)(&mut activity, text)
            });

            let images = [
                &input.large_image,
                &input.large_text,
                &input.small_image,
                &input.small_text,
            ];
            if images.iter().any(|value| value.is_some()) {
                let mut assets = Handle::NULL;
                (api.assets_init)(&mut assets);
                Self::with_text(&input.large_image, |text| {
                    (api.assets_set_large_image)(&mut assets, text)
                });
                Self::with_text(&input.large_text, |text| {
                    (api.assets_set_large_text)(&mut assets, text)
                });
                Self::with_text(&input.small_image, |text| {
                    (api.assets_set_small_image)(&mut assets, text)
                });
                Self::with_text(&input.small_text, |text| {
                    (api.assets_set_small_text)(&mut assets, text)
                });
                (api.activity_set_assets)(&mut activity, &mut assets);
                (api.assets_drop)(&mut assets);
            }
            if input.start.is_some() || input.end.is_some() {
                let mut timestamps = Handle::NULL;
                (api.timestamps_init)(&mut timestamps);
                // The SDK takes milliseconds and converts small values from seconds.
                if let Some(start) = input.start {
                    (api.timestamps_set_start)(&mut timestamps, start);
                }
                if let Some(end) = input.end {
                    (api.timestamps_set_end)(&mut timestamps, end);
                }
                (api.activity_set_timestamps)(&mut activity, &mut timestamps);
                (api.timestamps_drop)(&mut timestamps);
            }
            if input.party_id.is_some() || input.party_size.is_some() || input.party_max.is_some() {
                let mut party = Handle::NULL;
                (api.party_init)(&mut party);
                (api.party_set_id)(
                    &mut party,
                    DString::of(input.party_id.as_deref().unwrap_or("")),
                );
                (api.party_set_current_size)(&mut party, input.party_size.unwrap_or(0));
                (api.party_set_max_size)(&mut party, input.party_max.unwrap_or(0));
                (api.party_set_privacy)(&mut party, i32::from(input.party_public));
                (api.activity_set_party)(&mut activity, &mut party);
                (api.party_drop)(&mut party);
            }
            if let Some(secret) = &input.join_secret {
                let mut secrets = Handle::NULL;
                (api.secrets_init)(&mut secrets);
                (api.secrets_set_join)(&mut secrets, DString::of(secret));
                (api.activity_set_secrets)(&mut activity, &mut secrets);
                (api.secrets_drop)(&mut secrets);
            }
            (api.update_presence)(
                shared.client(),
                &mut activity,
                on_result,
                keep,
                shared.data(),
            );
            (api.activity_drop)(&mut activity);
        }
        if input.spectate_secret.is_some() || input.match_secret.is_some() {
            return Err(
                "Rich Presence was updated, but the Social SDK has no spectate or match secrets"
                    .into(),
            );
        }
        Ok(())
    }

    fn clear_activity(&mut self) {
        let shared = self.shared();
        unsafe { (shared.api.clear_presence)(shared.client()) };
    }

    fn register_command(&mut self, command: &str) -> bool {
        let shared = self.shared();
        unsafe {
            (shared.api.register_launch_command)(
                shared.client(),
                shared.app_id,
                DString::of(command),
            )
        }
    }

    fn register_steam(&mut self, steam_app_id: u32) -> bool {
        let shared = self.shared();
        unsafe { (shared.api.register_launch_steam)(shared.client(), shared.app_id, steam_app_id) }
    }

    fn respond_join_ask(&mut self, user_id: u64, accept: bool) -> bool {
        let shared = self.shared();
        let Some(mut invite) = shared.take_pending(INVITE_JOIN_REQUEST, user_id) else {
            return false;
        };
        unsafe {
            // Declining is silent: Discord expires the request.
            if accept {
                (shared.api.join_request_reply)(
                    shared.client(),
                    &mut invite,
                    on_result,
                    keep,
                    shared.data(),
                );
            }
            (shared.api.invite_drop)(&mut invite);
        }
        true
    }

    fn accept_invite(&mut self, user_id: u64) -> bool {
        let shared = self.shared();
        let Some(mut invite) = shared.take_pending(INVITE_JOIN, user_id) else {
            return false;
        };
        unsafe {
            (shared.api.accept_invite)(
                shared.client(),
                &mut invite,
                on_invite_accepted,
                keep,
                shared.data(),
            );
            (shared.api.invite_drop)(&mut invite);
        }
        true
    }

    fn friends(&mut self) -> Vec<Friend> {
        let shared = self.shared();
        if !self.signed_in() {
            return Vec::new();
        }
        let api = &shared.api;
        let mut friends = Vec::new();
        for group in [GROUP_PLAYING, GROUP_ONLINE, GROUP_OFFLINE] {
            let mut span = HandleSpan {
                ptr: std::ptr::null_mut(),
                size: 0,
            };
            unsafe { (api.relationships)(shared.client(), group, &mut span) };
            if span.ptr.is_null() {
                continue;
            }
            for index in 0..span.size {
                unsafe {
                    let relationship = span.ptr.add(index);
                    let friend = (api.relationship_discord_type)(relationship)
                        == RELATIONSHIP_FRIEND
                        || (api.relationship_game_type)(relationship) == RELATIONSHIP_FRIEND;
                    let mut user = Handle::NULL;
                    if friend && (api.relationship_user)(relationship, &mut user) {
                        let status = match (api.user_status)(&mut user) {
                            0 | 6 => "online",
                            3 => "idle",
                            4 => "dnd",
                            _ => "offline",
                        };
                        friends.push(Friend {
                            user: shared.take_user(user),
                            status,
                            playing: group == GROUP_PLAYING,
                        });
                    }
                    (api.relationship_drop)(relationship);
                }
            }
            unsafe { (api.free)(span.ptr.cast()) };
        }
        friends
    }

    fn send_invite(&mut self, user_id: u64, message: &str) -> Result<(), String> {
        if !self.signed_in() {
            return Err(NOT_SIGNED_IN.into());
        }
        let shared = self.shared();
        unsafe {
            (shared.api.send_invite)(
                shared.client(),
                user_id,
                DString::of(message),
                on_result,
                keep,
                shared.data(),
            )
        };
        Ok(())
    }

    fn ask_to_join(&mut self, user_id: u64) -> Result<(), String> {
        if !self.signed_in() {
            return Err(NOT_SIGNED_IN.into());
        }
        let shared = self.shared();
        unsafe {
            (shared.api.send_join_request)(shared.client(), user_id, on_result, keep, shared.data())
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_and_strings_match_the_c_layout() {
        assert_eq!(
            std::mem::size_of::<Handle>(),
            std::mem::size_of::<*mut c_void>()
        );
        assert_eq!(
            std::mem::size_of::<DString>(),
            2 * std::mem::size_of::<usize>()
        );
    }

    /// Loads the real SDK from `NEOLOVE_DISCORD_SOCIAL_SDK`, starts a client,
    /// sends a presence update and shuts down. Discord does not have to run.
    #[test]
    #[ignore = "needs NEOLOVE_DISCORD_SOCIAL_SDK"]
    fn real_sdk_starts_and_stops_cleanly() {
        let path = library_path(Path::new(".")).expect("set NEOLOVE_DISCORD_SOCIAL_SDK");
        let data =
            std::env::temp_dir().join(format!("neolove-discord-live-{}", std::process::id()));
        let mut social = Social::initialize(&path, &data, 1).unwrap();
        social
            .set_activity(&ActivityInput {
                state: Some("Testing".into()),
                start: Some(1),
                ..Default::default()
            })
            .unwrap();
        for _ in 0..20 {
            social.poll();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(social.user().is_none());
        assert!(!social.signed_in());
        assert!(!social.respond_join_ask(42, true));
        assert!(social.friends().is_empty());
        assert!(social.send_invite(42, "").is_err());
        assert!(social.ask_to_join(42).is_err());
        // The raw list call must be safe while disconnected too.
        let shared = social.shared();
        let mut span = HandleSpan {
            ptr: std::ptr::null_mut(),
            size: 0,
        };
        unsafe { (shared.api.relationships)(shared.client(), GROUP_ONLINE, &mut span) };
        assert_eq!(span.size, 0);
        unsafe { (shared.api.free)(span.ptr.cast()) };
        drop(social);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn saved_sign_in_is_private() {
        let dir = std::env::temp_dir().join(format!("neolove-discord-{}", std::process::id()));
        let path = dir.join("nested").join("1.token");
        write_private(&path, "secret").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "secret");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
