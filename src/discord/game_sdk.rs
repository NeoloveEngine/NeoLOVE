//! Backend for the deprecated Discord Game SDK 3.x (`discord_game_sdk`).
//!
//! It talks to the running Discord client, so it needs no sign-in, but Discord
//! no longer updates it and its user record has no display name.

use super::native::{
    ActivityInput, Backend, Friend, Inbox, Request, UserInfo, avatar_url, find_library, push,
};
use libloading::Library;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;

pub(super) const LIBRARY: &str = if cfg!(windows) {
    "discord_game_sdk.dll"
} else if cfg!(target_os = "macos") {
    "discord_game_sdk.dylib"
} else {
    "discord_game_sdk.so"
};

pub(super) fn library_path(root: &Path) -> Option<PathBuf> {
    // The SDK zip keeps each architecture under lib/<arch>/.
    let arch_dir = if cfg!(target_arch = "x86") {
        "lib/x86"
    } else if cfg!(target_arch = "aarch64") {
        "lib/aarch64"
    } else {
        "lib/x86_64"
    };
    find_library(root, LIBRARY, "NEOLOVE_DISCORD_SDK", &[arch_dir])
}

const DISCORD_VERSION: i32 = 3;
const RELATIONSHIP_FRIEND: i32 = 1;
const ACTION_JOIN: i32 = 1;
const RESULT_OK: i32 = 0;
const RESULT_INVALID_VERSION: i32 = 2;
const RESULT_NOT_RUNNING: i32 = 27;
const CREATE_NO_REQUIRE_DISCORD: u64 = 1;

type Callback = unsafe extern "system" fn(*mut c_void, i32);

// Layouts from discord_game_sdk.h 3.2.1. The header uses default packing.
#[repr(C)]
#[derive(Clone, Copy)]
struct User {
    id: i64,
    username: [c_char; 256],
    discriminator: [c_char; 8],
    avatar: [c_char; 128],
    bot: bool,
}

#[repr(C)]
struct Activity {
    kind: i32,
    application_id: i64,
    name: [c_char; 128],
    state: [c_char; 128],
    details: [c_char; 128],
    start: i64,
    end: i64,
    large_image: [c_char; 128],
    large_text: [c_char; 128],
    small_image: [c_char; 128],
    small_text: [c_char; 128],
    party_id: [c_char; 128],
    party_size: i32,
    party_max: i32,
    party_privacy: i32,
    match_secret: [c_char; 128],
    join_secret: [c_char; 128],
    spectate_secret: [c_char; 128],
    instance: bool,
    supported_platforms: u32,
}

#[repr(C)]
struct ActivityEvents {
    on_join: unsafe extern "system" fn(*mut c_void, *const c_char),
    on_spectate: unsafe extern "system" fn(*mut c_void, *const c_char),
    on_join_request: unsafe extern "system" fn(*mut c_void, *mut User),
    on_invite: unsafe extern "system" fn(*mut c_void, i32, *mut User, *mut Activity),
}

#[repr(C)]
struct OverlayEvents {
    on_toggle: unsafe extern "system" fn(*mut c_void, bool),
}

#[repr(C)]
struct ActivityManager {
    register_command: unsafe extern "system" fn(*mut ActivityManager, *const c_char) -> i32,
    register_steam: unsafe extern "system" fn(*mut ActivityManager, u32) -> i32,
    update_activity:
        unsafe extern "system" fn(*mut ActivityManager, *mut Activity, *mut c_void, Callback),
    clear_activity: unsafe extern "system" fn(*mut ActivityManager, *mut c_void, Callback),
    send_request_reply:
        unsafe extern "system" fn(*mut ActivityManager, i64, i32, *mut c_void, Callback),
    send_invite: unsafe extern "system" fn(
        *mut ActivityManager,
        i64,
        i32,
        *const c_char,
        *mut c_void,
        Callback,
    ),
    accept_invite: unsafe extern "system" fn(*mut ActivityManager, i64, *mut c_void, Callback),
}

#[repr(C)]
struct UserManager {
    get_current_user: unsafe extern "system" fn(*mut UserManager, *mut User) -> i32,
}

#[repr(C)]
struct Relationship {
    kind: i32,
    user: User,
    status: i32,
    activity: Activity,
}

type RelationshipFilter = unsafe extern "system" fn(*mut c_void, *mut Relationship) -> bool;

#[repr(C)]
struct RelationshipManager {
    filter: unsafe extern "system" fn(*mut RelationshipManager, *mut c_void, RelationshipFilter),
    count: unsafe extern "system" fn(*mut RelationshipManager, *mut i32) -> i32,
    get: *const c_void,
    get_at: unsafe extern "system" fn(*mut RelationshipManager, u32, *mut Relationship) -> i32,
}

unsafe extern "system" fn is_friend(_: *mut c_void, relationship: *mut Relationship) -> bool {
    unsafe { relationship.as_ref() }
        .is_some_and(|relationship| relationship.kind == RELATIONSHIP_FRIEND)
}

#[repr(C)]
struct Core {
    destroy: unsafe extern "system" fn(*mut Core),
    run_callbacks: unsafe extern "system" fn(*mut Core) -> i32,
    set_log_hook: *const c_void,
    get_application_manager: *const c_void,
    get_user_manager: unsafe extern "system" fn(*mut Core) -> *mut UserManager,
    get_image_manager: *const c_void,
    get_activity_manager: unsafe extern "system" fn(*mut Core) -> *mut ActivityManager,
    get_relationship_manager: unsafe extern "system" fn(*mut Core) -> *mut RelationshipManager,
}

#[repr(C)]
struct CreateParams {
    client_id: i64,
    flags: u64,
    events: *mut c_void,
    event_data: *mut c_void,
    application_events: *mut c_void,
    application_version: i32,
    user_events: *mut c_void,
    user_version: i32,
    image_events: *mut c_void,
    image_version: i32,
    activity_events: *mut ActivityEvents,
    activity_version: i32,
    relationship_events: *mut c_void,
    relationship_version: i32,
    lobby_events: *mut c_void,
    lobby_version: i32,
    network_events: *mut c_void,
    network_version: i32,
    overlay_events: *mut OverlayEvents,
    overlay_version: i32,
    storage_events: *mut c_void,
    storage_version: i32,
    store_events: *mut c_void,
    store_version: i32,
    voice_events: *mut c_void,
    voice_version: i32,
    achievement_events: *mut c_void,
    achievement_version: i32,
}

type Create = unsafe extern "system" fn(i32, *mut CreateParams, *mut *mut Core) -> i32;

/// `event_data` for every callback. It lives in its own allocation so it is
/// never aliased by a borrow of [`Game`] while `run_callbacks` dispatches.
unsafe fn inbox<'a>(data: *mut c_void) -> Option<&'a RefCell<Inbox>> {
    unsafe { data.cast::<RefCell<Inbox>>().as_ref() }
}

fn text(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn array_text(buffer: &[c_char]) -> String {
    let bytes: Vec<u8> = buffer
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn request(kind: &'static str, user: *const User) -> Request {
    let (user_id, username) = match unsafe { user.as_ref() } {
        Some(user) => (user.id as u64, array_text(&user.username)),
        None => (0, String::new()),
    };
    Request {
        kind,
        user_id,
        display_name: username.clone(),
        username,
    }
}

unsafe extern "system" fn on_join(data: *mut c_void, secret: *const c_char) {
    if let Some(inbox) = unsafe { inbox(data) } {
        push(&mut inbox.borrow_mut().joins, text(secret));
    }
}

unsafe extern "system" fn on_spectate(data: *mut c_void, secret: *const c_char) {
    if let Some(inbox) = unsafe { inbox(data) } {
        push(&mut inbox.borrow_mut().spectates, text(secret));
    }
}

unsafe extern "system" fn on_join_request(data: *mut c_void, user: *mut User) {
    if let Some(inbox) = unsafe { inbox(data) } {
        push(&mut inbox.borrow_mut().join_asks, request("join", user));
    }
}

unsafe extern "system" fn on_invite(
    data: *mut c_void,
    kind: i32,
    user: *mut User,
    _activity: *mut Activity,
) {
    if let Some(inbox) = unsafe { inbox(data) } {
        let kind = if kind == 2 { "spectate" } else { "join" };
        push(&mut inbox.borrow_mut().invites, request(kind, user));
    }
}

unsafe extern "system" fn on_overlay_toggle(data: *mut c_void, locked: bool) {
    // "Locked" means input belongs to the game, so the overlay is closed.
    if let Some(inbox) = unsafe { inbox(data) } {
        inbox.borrow_mut().overlay_active = !locked;
    }
}

unsafe extern "system" fn on_result(data: *mut c_void, result: i32) {
    if result != RESULT_OK
        && let Some(inbox) = unsafe { inbox(data) }
    {
        inbox
            .borrow_mut()
            .error(format!("Discord request failed: {}", result_name(result)));
    }
}

fn result_name(result: i32) -> String {
    let name = match result {
        1 => "service unavailable",
        2 => "invalid SDK version",
        3 => "lock failed",
        4 => "internal error",
        5 => "invalid payload",
        7 => "invalid permissions",
        8 => "not fetched yet",
        9 => "not found",
        11 => "invalid secret",
        12 => "invalid join secret",
        13 => "no eligible activity",
        14 => "invalid invite",
        15 => "not authenticated",
        17 => "application mismatch",
        26 => "Discord is not installed",
        27 => "Discord is not running",
        _ => return format!("error {result}"),
    };
    name.to_owned()
}

fn copy_text(target: &mut [c_char; 128], value: &Option<String>) {
    // Lengths were checked when the activity was parsed.
    if let Some(value) = value {
        for (slot, byte) in target.iter_mut().take(127).zip(value.bytes()) {
            *slot = byte as c_char;
        }
    }
}

fn build_activity(input: &ActivityInput) -> Activity {
    // SAFETY: every field is an integer, a bool or a byte array.
    let mut activity: Activity = unsafe { std::mem::zeroed() };
    activity.kind = if input.kind > 3 { 0 } else { input.kind };
    copy_text(&mut activity.state, &input.state);
    copy_text(&mut activity.details, &input.details);
    activity.start = input.start.unwrap_or(0) as i64;
    activity.end = input.end.unwrap_or(0) as i64;
    copy_text(&mut activity.large_image, &input.large_image);
    copy_text(&mut activity.large_text, &input.large_text);
    copy_text(&mut activity.small_image, &input.small_image);
    copy_text(&mut activity.small_text, &input.small_text);
    copy_text(&mut activity.party_id, &input.party_id);
    activity.party_size = input.party_size.unwrap_or(0);
    activity.party_max = input.party_max.unwrap_or(0);
    activity.party_privacy = i32::from(input.party_public);
    copy_text(&mut activity.match_secret, &input.match_secret);
    copy_text(&mut activity.join_secret, &input.join_secret);
    copy_text(&mut activity.spectate_secret, &input.spectate_secret);
    activity.instance = input.instance;
    activity.supported_platforms = 1; // desktop
    activity
}

pub(super) struct Game {
    core: *mut Core,
    activity: *mut ActivityManager,
    users: *mut UserManager,
    app_id: u64,
    inbox: Box<RefCell<Inbox>>,
    // The SDK keeps these pointers for the life of the core.
    _activity_events: Box<ActivityEvents>,
    _overlay_events: Box<OverlayEvents>,
    // Declared last so it is dropped after the core is destroyed.
    _library: Library,
}

impl Game {
    pub(super) fn initialize(path: &Path, app_id: u64) -> Result<Self, String> {
        let library = unsafe { Library::new(path) }.map_err(|err| {
            format!(
                "Could not load the Discord Game SDK from {}: {err}",
                path.display()
            )
        })?;
        let create = unsafe {
            library
                .get::<Create>(b"DiscordCreate\0")
                .map(|symbol| *symbol)
        }
        .map_err(|err| format!("Incompatible Discord Game SDK library: {err}"))?;

        let inbox = Box::new(RefCell::new(Inbox::default()));
        let mut activity_events = Box::new(ActivityEvents {
            on_join,
            on_spectate,
            on_join_request,
            on_invite,
        });
        let mut overlay_events = Box::new(OverlayEvents {
            on_toggle: on_overlay_toggle,
        });
        let mut params = CreateParams {
            client_id: app_id as i64,
            // Without this flag the SDK quits and relaunches the game through
            // Discord when Discord is closed.
            flags: CREATE_NO_REQUIRE_DISCORD,
            events: ptr::null_mut(),
            event_data: (&*inbox as *const RefCell<Inbox>).cast_mut().cast(),
            application_events: ptr::null_mut(),
            application_version: 1,
            user_events: ptr::null_mut(),
            user_version: 1,
            image_events: ptr::null_mut(),
            image_version: 1,
            activity_events: &mut *activity_events,
            activity_version: 1,
            relationship_events: ptr::null_mut(),
            relationship_version: 1,
            lobby_events: ptr::null_mut(),
            lobby_version: 1,
            network_events: ptr::null_mut(),
            network_version: 1,
            overlay_events: &mut *overlay_events,
            overlay_version: 2,
            storage_events: ptr::null_mut(),
            storage_version: 1,
            store_events: ptr::null_mut(),
            store_version: 1,
            voice_events: ptr::null_mut(),
            voice_version: 1,
            achievement_events: ptr::null_mut(),
            achievement_version: 1,
        };
        let mut core: *mut Core = ptr::null_mut();
        let result = unsafe { create(DISCORD_VERSION, &mut params, &mut core) };
        if result == RESULT_INVALID_VERSION {
            return Err("The Discord Game SDK library is too old. Use version 3.x.".into());
        }
        if result != RESULT_OK || core.is_null() {
            return Err(format!(
                "Discord could not start: {}. Open Discord and sign in.",
                result_name(result)
            ));
        }
        let (activity, users) = unsafe {
            (
                ((*core).get_activity_manager)(core),
                ((*core).get_user_manager)(core),
            )
        };
        if activity.is_null() || users.is_null() {
            unsafe { ((*core).destroy)(core) };
            return Err("Discord activity services are unavailable".into());
        }
        Ok(Self {
            core,
            activity,
            users,
            app_id,
            inbox,
            _activity_events: activity_events,
            _overlay_events: overlay_events,
            _library: library,
        })
    }

    fn callback_data(&self) -> *mut c_void {
        (&*self.inbox as *const RefCell<Inbox>).cast_mut().cast()
    }

    fn shutdown(&mut self) {
        if !self.core.is_null() {
            unsafe { ((*self.core).destroy)(self.core) };
            self.core = ptr::null_mut();
            self.inbox.borrow_mut().overlay_active = false;
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn user_info(user: &User) -> UserInfo {
    let id = user.id as u64;
    let username = array_text(&user.username);
    let discriminator = array_text(&user.discriminator);
    UserInfo {
        id,
        avatar_url: avatar_url(id, Some(&array_text(&user.avatar)), Some(&discriminator)),
        display_name: username.clone(),
        username,
        global_name: None,
        discriminator: Some(discriminator),
        provisional: false,
    }
}

impl Backend for Game {
    fn name(&self) -> &'static str {
        "game"
    }

    fn alive(&self) -> bool {
        !self.core.is_null()
    }

    fn app_id(&self) -> u64 {
        self.app_id
    }

    fn inbox(&self) -> &RefCell<Inbox> {
        &self.inbox
    }

    fn poll(&mut self) {
        if !self.alive() {
            return;
        }
        if unsafe { ((*self.core).run_callbacks)(self.core) } == RESULT_NOT_RUNNING {
            // The SDK cannot reconnect a core after Discord exits.
            self.shutdown();
            self.inbox
                .borrow_mut()
                .error("Discord closed. Call discord.init() again after it restarts.".into());
        }
    }

    fn status(&self) -> &'static str {
        if self.alive() {
            "ready"
        } else {
            "disconnected"
        }
    }

    fn signed_in(&self) -> bool {
        // The Game SDK always acts as the user signed in to the Discord app.
        self.alive()
    }

    fn sign_in(&mut self) -> Result<(), String> {
        Err("Signing in needs the Discord Social SDK. The Game SDK uses the account signed in to the Discord app.".into())
    }

    fn sign_out(&mut self) {}

    fn user(&mut self) -> Option<UserInfo> {
        // SAFETY: plain data, filled by the SDK.
        let mut user: User = unsafe { std::mem::zeroed() };
        if unsafe { ((*self.users).get_current_user)(self.users, &mut user) } != RESULT_OK {
            return None;
        }
        Some(user_info(&user))
    }

    fn set_activity(&mut self, input: &ActivityInput) -> Result<(), String> {
        let mut activity = build_activity(input);
        // The SDK copies the activity before returning.
        unsafe {
            ((*self.activity).update_activity)(
                self.activity,
                &mut activity,
                self.callback_data(),
                on_result,
            )
        };
        Ok(())
    }

    fn clear_activity(&mut self) {
        unsafe {
            ((*self.activity).clear_activity)(self.activity, self.callback_data(), on_result)
        };
    }

    fn register_command(&mut self, command: &str) -> bool {
        let Ok(command) = CString::new(command) else {
            return false;
        };
        unsafe { ((*self.activity).register_command)(self.activity, command.as_ptr()) == RESULT_OK }
    }

    fn register_steam(&mut self, steam_app_id: u32) -> bool {
        unsafe { ((*self.activity).register_steam)(self.activity, steam_app_id) == RESULT_OK }
    }

    fn respond_join_ask(&mut self, user_id: u64, accept: bool) -> bool {
        unsafe {
            ((*self.activity).send_request_reply)(
                self.activity,
                user_id as i64,
                i32::from(accept),
                self.callback_data(),
                on_result,
            )
        };
        true
    }

    fn accept_invite(&mut self, user_id: u64) -> bool {
        unsafe {
            ((*self.activity).accept_invite)(
                self.activity,
                user_id as i64,
                self.callback_data(),
                on_result,
            )
        };
        true
    }

    fn friends(&mut self) -> Vec<Friend> {
        let mut friends = Vec::new();
        unsafe {
            let manager = ((*self.core).get_relationship_manager)(self.core);
            if manager.is_null() {
                return friends;
            }
            ((*manager).filter)(manager, ptr::null_mut(), is_friend);
            let mut count = 0;
            if ((*manager).count)(manager, &mut count) != RESULT_OK {
                return friends;
            }
            for index in 0..u32::try_from(count).unwrap_or(0) {
                // SAFETY: plain data, filled by the SDK.
                let mut friend: Relationship = std::mem::zeroed();
                if ((*manager).get_at)(manager, index, &mut friend) == RESULT_OK {
                    friends.push(Friend {
                        user: user_info(&friend.user),
                        status: match friend.status {
                            1 => "online",
                            2 => "idle",
                            3 => "dnd",
                            _ => "offline",
                        },
                        playing: friend.activity.application_id as u64 == self.app_id,
                    });
                }
            }
        }
        friends
    }

    fn send_invite(&mut self, user_id: u64, message: &str) -> Result<(), String> {
        let message = CString::new(message).map_err(|error| error.to_string())?;
        unsafe {
            ((*self.activity).send_invite)(
                self.activity,
                user_id as i64,
                ACTION_JOIN,
                message.as_ptr(),
                self.callback_data(),
                on_result,
            )
        };
        Ok(())
    }

    fn ask_to_join(&mut self, _: u64) -> Result<(), String> {
        Err("Asking to join needs the Discord Social SDK".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_sdk_header() {
        // Sizes computed from discord_game_sdk.h 3.2.1 with default packing.
        assert_eq!(std::mem::size_of::<User>(), 8 + 256 + 8 + 128 + 8);
        assert_eq!(std::mem::offset_of!(Activity, application_id), 8);
        assert_eq!(std::mem::offset_of!(Activity, start), 16 + 3 * 128);
        assert_eq!(
            std::mem::offset_of!(Activity, party_size),
            16 + 3 * 128 + 16 + 5 * 128
        );
        assert_eq!(
            std::mem::offset_of!(Activity, match_secret),
            16 + 3 * 128 + 16 + 5 * 128 + 12
        );
        assert_eq!(
            std::mem::offset_of!(Activity, supported_platforms),
            16 + 3 * 128 + 16 + 5 * 128 + 12 + 3 * 128 + 4
        );
        assert_eq!(std::mem::size_of::<CreateParams>() % 8, 0);
        assert_eq!(std::mem::size_of::<Relationship>(), 1888);
        assert_eq!(std::mem::offset_of!(Relationship, user), 8);
        assert_eq!(std::mem::offset_of!(Relationship, status), 416);
        assert_eq!(std::mem::offset_of!(Relationship, activity), 424);
        assert_eq!(
            std::mem::offset_of!(Core, get_relationship_manager),
            7 * std::mem::size_of::<usize>()
        );
    }

    #[test]
    fn activity_text_is_copied_with_a_terminator() {
        let input = ActivityInput {
            state: Some("In a match".into()),
            party_size: Some(2),
            ..Default::default()
        };
        let activity = build_activity(&input);
        assert_eq!(array_text(&activity.state), "In a match");
        assert_eq!(activity.party_size, 2);
        assert_eq!(activity.supported_platforms, 1);
    }
}
