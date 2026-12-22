//! Discord integration, exposed to Luau as the `discord` global.
//!
//! Like Steamworks, Discord's SDKs are redistributables that the game developer
//! supplies. NeoLOVE loads one at runtime and runs without it:
//!
//! - the Discord Social SDK (`discord_partner_sdk`), preferred when present. It
//!   adds sign-in with Discord, which exposes the player's display name and
//!   avatar;
//! - the older Discord Game SDK (`discord_game_sdk`), used as a fallback so
//!   existing projects keep working.
//!
//! Both back the same Luau API: Rich Presence, join requests and invitations.

use mlua::Lua;
use std::path::PathBuf;

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod game_sdk;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod social_sdk;

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod native {
    use super::{game_sdk, social_sdk};
    use mlua::{Lua, Table, Value};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::time::{SystemTime, UNIX_EPOCH};

    const MAX_QUEUED: usize = 64;

    /// Another player asking to join, or inviting the local player.
    pub(crate) struct Request {
        pub(crate) kind: &'static str,
        pub(crate) user_id: u64,
        pub(crate) username: String,
        pub(crate) display_name: String,
    }

    /// Events written by SDK callbacks and read from Luau.
    #[derive(Default)]
    pub(crate) struct Inbox {
        /// Whether the current activity has a party and join secret to invite to.
        pub(crate) invitable: bool,
        pub(crate) joins: VecDeque<String>,
        pub(crate) spectates: VecDeque<String>,
        pub(crate) join_asks: VecDeque<Request>,
        pub(crate) invites: VecDeque<Request>,
        pub(crate) overlay_active: bool,
        pub(crate) last_error: Option<String>,
    }

    pub(crate) fn push<T>(queue: &mut VecDeque<T>, value: T) {
        if queue.len() == MAX_QUEUED {
            queue.pop_front();
        }
        queue.push_back(value);
    }

    impl Inbox {
        pub(crate) fn error(&mut self, message: String) {
            eprintln!("{message}");
            self.last_error = Some(message);
        }
    }

    #[derive(Clone)]
    pub(crate) struct UserInfo {
        pub(crate) id: u64,
        pub(crate) username: String,
        pub(crate) display_name: String,
        pub(crate) global_name: Option<String>,
        pub(crate) avatar_url: String,
        pub(crate) discriminator: Option<String>,
        pub(crate) provisional: bool,
    }

    pub(crate) struct Friend {
        pub(crate) user: UserInfo,
        pub(crate) status: &'static str,
        pub(crate) playing: bool,
    }

    #[derive(Default)]
    pub(crate) struct ActivityInput {
        pub(crate) kind: i32,
        pub(crate) state: Option<String>,
        pub(crate) details: Option<String>,
        pub(crate) start: Option<u64>,
        pub(crate) end: Option<u64>,
        pub(crate) large_image: Option<String>,
        pub(crate) large_text: Option<String>,
        pub(crate) small_image: Option<String>,
        pub(crate) small_text: Option<String>,
        pub(crate) party_id: Option<String>,
        pub(crate) party_size: Option<i32>,
        pub(crate) party_max: Option<i32>,
        pub(crate) party_public: bool,
        pub(crate) match_secret: Option<String>,
        pub(crate) join_secret: Option<String>,
        pub(crate) spectate_secret: Option<String>,
        pub(crate) instance: bool,
    }

    /// What each SDK backend provides to the Luau API.
    pub(crate) trait Backend {
        fn name(&self) -> &'static str;
        fn alive(&self) -> bool;
        fn app_id(&self) -> u64;
        fn inbox(&self) -> &RefCell<Inbox>;
        fn poll(&mut self);
        fn status(&self) -> &'static str;
        fn signed_in(&self) -> bool;
        fn sign_in(&mut self) -> Result<(), String>;
        fn sign_out(&mut self);
        fn user(&mut self) -> Option<UserInfo>;
        /// The user logged in to the running Discord app, who need not have signed in to the game.
        fn app_user(&mut self) -> Option<UserInfo> {
            self.user()
        }
        fn set_activity(&mut self, activity: &ActivityInput) -> Result<(), String>;
        fn clear_activity(&mut self);
        fn register_command(&mut self, command: &str) -> bool;
        fn register_steam(&mut self, steam_app_id: u32) -> bool;
        fn respond_join_ask(&mut self, user_id: u64, accept: bool) -> bool;
        fn accept_invite(&mut self, user_id: u64) -> bool;
        fn friends(&mut self) -> Vec<Friend>;
        /// Sends the party in the current activity. Discord reports failures later.
        fn send_invite(&mut self, user_id: u64, message: &str) -> Result<(), String>;
        fn ask_to_join(&mut self, user_id: u64) -> Result<(), String>;
    }

    fn user_table(lua: &Lua, user: Option<UserInfo>) -> mlua::Result<Option<Table>> {
        let Some(user) = user else {
            return Ok(None);
        };
        let table = lua.create_table()?;
        table.set("id", user.id.to_string())?;
        table.set("username", user.username)?;
        table.set("displayName", user.display_name)?;
        table.set("globalName", user.global_name)?;
        table.set("avatarUrl", user.avatar_url)?;
        table.set("discriminator", user.discriminator)?;
        table.set("provisional", user.provisional)?;
        Ok(Some(table))
    }

    /// Finds an SDK library supplied with the project, the exported game or a
    /// development SDK folder. `sdk_dirs` are relative to the `sdk_env` folder.
    pub(crate) fn find_library(
        root: &Path,
        library: &str,
        sdk_env: &str,
        sdk_dirs: &[&str],
    ) -> Option<PathBuf> {
        let arch = if cfg!(target_arch = "x86") {
            "x86"
        } else if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "x86_64"
        };
        let mut candidates = vec![
            root.join("discord").join(arch).join(library),
            root.join(library),
        ];
        if let Some(launcher) = std::env::var_os("NEOLOVE_LAUNCHER_PATH")
            && let Some(dir) = Path::new(&launcher).parent()
        {
            candidates.push(dir.join(library));
        }
        if let Some(sdk) = std::env::var_os(sdk_env) {
            candidates.extend(
                sdk_dirs
                    .iter()
                    .map(|dir| Path::new(&sdk).join(dir).join(library)),
            );
        }
        candidates
            .into_iter()
            .find(|path| path.is_file())
            .and_then(|path| path.canonicalize().ok())
    }

    /// Discord's CDN address for an avatar, or for the default avatar.
    pub(crate) fn avatar_url(id: u64, hash: Option<&str>, discriminator: Option<&str>) -> String {
        match hash.filter(|hash| !hash.is_empty()) {
            Some(hash) => {
                let ext = if hash.starts_with("a_") { "gif" } else { "png" };
                format!("https://cdn.discordapp.com/avatars/{id}/{hash}.{ext}?size=256")
            }
            None => {
                let index = match discriminator.and_then(|tag| tag.parse::<u64>().ok()) {
                    Some(tag) if tag != 0 => tag % 5,
                    _ => (id >> 22) % 6,
                };
                format!("https://cdn.discordapp.com/embed/avatars/{index}.png")
            }
        }
    }

    fn parse_activity(table: &Table) -> mlua::Result<ActivityInput> {
        let kind = match table.get::<Option<String>>("type")?.as_deref() {
            None | Some("playing") => 0,
            Some("streaming") => 1,
            Some("listening") => 2,
            Some("watching") => 3,
            Some("competing") => 5,
            Some(other) => {
                return Err(mlua::Error::external(format!(
                    "unknown Discord activity type {other:?}"
                )));
            }
        };
        let text = |key: &str| -> mlua::Result<Option<String>> {
            let value = table.get::<Option<String>>(key)?;
            if value
                .as_ref()
                .is_some_and(|value| value.len() >= 128 || value.contains('\0'))
            {
                return Err(mlua::Error::external(format!(
                    "Discord activity field {key} must be under 128 bytes without NUL characters"
                )));
            }
            Ok(value)
        };
        Ok(ActivityInput {
            kind,
            state: text("state")?,
            details: text("details")?,
            start: table.get::<Option<u64>>("startTimestamp")?,
            end: table.get::<Option<u64>>("endTimestamp")?,
            large_image: text("largeImage")?,
            large_text: text("largeText")?,
            small_image: text("smallImage")?,
            small_text: text("smallText")?,
            party_id: text("partyId")?,
            party_size: table.get("partySize")?,
            party_max: table.get("partyMax")?,
            party_public: table.get::<Option<bool>>("partyPublic")?.unwrap_or(false),
            match_secret: text("matchSecret")?,
            join_secret: text("joinSecret")?,
            spectate_secret: text("spectateSecret")?,
            instance: table.get::<Option<bool>>("instance")?.unwrap_or(false),
        })
    }

    pub(crate) fn parse_snowflake(value: Value) -> Result<u64, String> {
        let id = match value {
            Value::String(text) => text
                .to_str()
                .ok()
                .and_then(|text| text.trim().parse::<u64>().ok()),
            Value::Integer(id) => u64::try_from(id).ok(),
            Value::Number(id) if id.fract() == 0.0 && id > 0.0 => Some(id as u64),
            _ => None,
        };
        id.filter(|id| *id != 0)
            .ok_or_else(|| "Discord IDs must be a positive number or a numeric string".into())
    }

    fn read_app_id(root: &Path, value: Option<Value>) -> Result<u64, String> {
        if let Some(value) = value.filter(|value| !value.is_nil()) {
            return parse_snowflake(value);
        }
        let file = root.join("discord_appid.txt");
        let text = std::fs::read_to_string(&file).map_err(|_| {
            "Pass your Discord application ID to discord.init(), or put it in discord_appid.txt."
                .to_string()
        })?;
        text.trim()
            .parse::<u64>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or_else(|| format!("{} must contain only the application ID", file.display()))
    }

    fn open(root: &Path, data_root: &Path, app_id: u64) -> Result<Box<dyn Backend>, String> {
        if let Some(path) = social_sdk::library_path(root) {
            return Ok(Box::new(social_sdk::Social::initialize(
                &path, data_root, app_id,
            )?));
        }
        if let Some(path) = game_sdk::library_path(root) {
            return Ok(Box::new(game_sdk::Game::initialize(&path, app_id)?));
        }
        Err(format!(
            "No Discord SDK library was found. Supply {} (Discord Social SDK) or {} (Discord Game SDK) in your project.",
            social_sdk::LIBRARY,
            game_sdk::LIBRARY,
        ))
    }

    type Shared = Rc<RefCell<Option<Box<dyn Backend>>>>;

    /// Runs `f` against a live Discord session.
    fn with_live<R>(state: &Shared, f: impl FnOnce(&mut dyn Backend) -> R) -> Option<R> {
        let mut state = state.borrow_mut();
        let backend = state.as_mut().filter(|backend| backend.alive())?;
        Some(f(backend.as_mut()))
    }

    /// Reads the inbox even after the session ended, so a final error or join
    /// is still delivered.
    fn with_inbox<R>(state: &Shared, f: impl FnOnce(&mut Inbox) -> R) -> Option<R> {
        let state = state.borrow();
        let backend = state.as_ref()?;
        Some(f(&mut backend.inbox().borrow_mut()))
    }

    fn request_table(lua: &Lua, request: Request) -> mlua::Result<Table> {
        let table = lua.create_table()?;
        table.set("type", request.kind)?;
        table.set("userId", request.user_id.to_string())?;
        table.set("username", request.username)?;
        table.set("displayName", request.display_name)?;
        Ok(table)
    }

    fn outcome(result: Result<(), String>) -> (bool, Option<String>) {
        match result {
            Ok(()) => (true, None),
            Err(error) => (false, Some(error)),
        }
    }

    pub(super) const OVERLAY_ACTIVE: &str = "neolove.discord.overlay.active";
    pub(super) const SHUTDOWN: &str = "neolove.discord.shutdown";

    pub(super) fn install(
        lua: &Lua,
        module: &Table,
        root: PathBuf,
        data_root: PathBuf,
    ) -> mlua::Result<()> {
        let state: Shared = Rc::new(RefCell::new(None));

        let init = state.clone();
        module.set(
            "init",
            lua.create_function(move |_, app_id: Option<Value>| {
                Ok(outcome(read_app_id(&root, app_id).and_then(|app_id| {
                    let mut state = init.borrow_mut();
                    if let Some(backend) = state.as_ref()
                        && backend.alive()
                    {
                        return if backend.app_id() == app_id {
                            Ok(())
                        } else {
                            Err("Discord is already initialized with another application ID".into())
                        };
                    }
                    // Release a closed session before loading a new one.
                    *state = None;
                    *state = Some(open(&root, &data_root, app_id)?);
                    Ok(())
                })))
            })?,
        )?;

        let backend = state.clone();
        module.set(
            "getBackend",
            lua.create_function(move |_, ()| Ok(with_live(&backend, |backend| backend.name())))?,
        )?;

        let ready = state.clone();
        module.set(
            "isReady",
            lua.create_function(move |_, ()| Ok(with_live(&ready, |_| ()).is_some()))?,
        )?;

        let status = state.clone();
        module.set(
            "getStatus",
            lua.create_function(move |_, ()| {
                Ok(with_live(&status, |backend| backend.status()).unwrap_or("disconnected"))
            })?,
        )?;

        let sign_in = state.clone();
        module.set(
            "signIn",
            lua.create_function(move |_, ()| {
                Ok(outcome(
                    with_live(&sign_in, |backend| backend.sign_in())
                        .unwrap_or_else(|| Err("Call discord.init() first".into())),
                ))
            })?,
        )?;

        let sign_out = state.clone();
        module.set(
            "signOut",
            lua.create_function(move |_, ()| {
                with_live(&sign_out, |backend| backend.sign_out());
                Ok(())
            })?,
        )?;

        let signed_in = state.clone();
        module.set(
            "isSignedIn",
            lua.create_function(move |_, ()| {
                Ok(with_live(&signed_in, |backend| backend.signed_in()).unwrap_or(false))
            })?,
        )?;

        let user = state.clone();
        module.set(
            "getUser",
            lua.create_function(move |lua, ()| {
                user_table(lua, with_live(&user, |backend| backend.user()).flatten())
            })?,
        )?;

        let app_user = state.clone();
        module.set(
            "getAppUser",
            lua.create_function(move |lua, ()| {
                user_table(
                    lua,
                    with_live(&app_user, |backend| backend.app_user()).flatten(),
                )
            })?,
        )?;

        let activity = state.clone();
        module.set(
            "setActivity",
            lua.create_function(move |_, table: Table| {
                let input = parse_activity(&table)?;
                Ok(outcome(
                    with_live(&activity, |backend| {
                        backend.inbox().borrow_mut().invitable =
                            input.party_id.is_some() && input.join_secret.is_some();
                        backend.set_activity(&input)
                    })
                    .unwrap_or_else(|| Err("Call discord.init() first".into())),
                ))
            })?,
        )?;

        let clear = state.clone();
        module.set(
            "clearActivity",
            lua.create_function(move |_, ()| {
                Ok(with_live(&clear, |backend| {
                    backend.inbox().borrow_mut().invitable = false;
                    backend.clear_activity();
                })
                .is_some())
            })?,
        )?;

        let register = state.clone();
        module.set(
            "registerCommand",
            lua.create_function(move |_, command: String| {
                if command.contains('\0') {
                    return Err(mlua::Error::external("launch commands cannot contain NUL"));
                }
                Ok(
                    with_live(&register, |backend| backend.register_command(&command))
                        .unwrap_or(false),
                )
            })?,
        )?;

        let steam = state.clone();
        module.set(
            "registerSteam",
            lua.create_function(move |_, app_id: u32| {
                Ok(with_live(&steam, |backend| backend.register_steam(app_id)).unwrap_or(false))
            })?,
        )?;

        let joins = state.clone();
        module.set(
            "takeJoinRequest",
            lua.create_function(move |_, ()| {
                Ok(with_inbox(&joins, |inbox| inbox.joins.pop_front()).flatten())
            })?,
        )?;

        let spectates = state.clone();
        module.set(
            "takeSpectateRequest",
            lua.create_function(move |_, ()| {
                Ok(with_inbox(&spectates, |inbox| inbox.spectates.pop_front()).flatten())
            })?,
        )?;

        let asks = state.clone();
        module.set(
            "takeJoinAsk",
            lua.create_function(move |lua, ()| {
                with_inbox(&asks, |inbox| inbox.join_asks.pop_front())
                    .flatten()
                    .map(|request| request_table(lua, request))
                    .transpose()
            })?,
        )?;

        let reply = state.clone();
        module.set(
            "respondJoinAsk",
            lua.create_function(move |_, (user_id, accept): (Value, bool)| {
                let user_id = parse_snowflake(user_id).map_err(mlua::Error::external)?;
                Ok(
                    with_live(&reply, |backend| backend.respond_join_ask(user_id, accept))
                        .unwrap_or(false),
                )
            })?,
        )?;

        let invites = state.clone();
        module.set(
            "takeInvite",
            lua.create_function(move |lua, ()| {
                with_inbox(&invites, |inbox| inbox.invites.pop_front())
                    .flatten()
                    .map(|request| request_table(lua, request))
                    .transpose()
            })?,
        )?;

        let accept = state.clone();
        module.set(
            "acceptInvite",
            lua.create_function(move |_, user_id: Value| {
                let user_id = parse_snowflake(user_id).map_err(mlua::Error::external)?;
                Ok(with_live(&accept, |backend| backend.accept_invite(user_id)).unwrap_or(false))
            })?,
        )?;

        let friends = state.clone();
        module.set(
            "getFriends",
            lua.create_function(move |lua, ()| {
                let list = lua.create_table()?;
                for friend in with_live(&friends, |backend| backend.friends()).unwrap_or_default() {
                    if let Some(table) = user_table(lua, Some(friend.user))? {
                        table.set("status", friend.status)?;
                        table.set("playing", friend.playing)?;
                        list.push(table)?;
                    }
                }
                Ok(list)
            })?,
        )?;

        let send = state.clone();
        module.set(
            "sendInvite",
            lua.create_function(move |_, (user_id, message): (Value, Option<String>)| {
                let user_id = parse_snowflake(user_id).map_err(mlua::Error::external)?;
                let message = message.unwrap_or_default();
                if message.contains('\0') {
                    return Err(mlua::Error::external(
                        "Discord invite messages cannot contain NUL",
                    ));
                }
                Ok(outcome(
                    with_live(&send, |backend| {
                        if !backend.inbox().borrow().invitable {
                            return Err(
                                "Call discord.setActivity() with a partyId and joinSecret first"
                                    .into(),
                            );
                        }
                        backend.send_invite(user_id, &message)
                    })
                    .unwrap_or_else(|| Err("Call discord.init() first".into())),
                ))
            })?,
        )?;

        let ask = state.clone();
        module.set(
            "askToJoin",
            lua.create_function(move |_, user_id: Value| {
                let user_id = parse_snowflake(user_id).map_err(mlua::Error::external)?;
                Ok(outcome(
                    with_live(&ask, |backend| backend.ask_to_join(user_id))
                        .unwrap_or_else(|| Err("Call discord.init() first".into())),
                ))
            })?,
        )?;

        let overlay = state.clone();
        module.set(
            "isOverlayActive",
            lua.create_function(move |_, ()| {
                Ok(with_inbox(&overlay, |inbox| inbox.overlay_active).unwrap_or(false))
            })?,
        )?;

        let errors = state.clone();
        module.set(
            "getLastError",
            lua.create_function(move |_, ()| {
                Ok(with_inbox(&errors, |inbox| inbox.last_error.take()).flatten())
            })?,
        )?;

        module.set(
            "now",
            lua.create_function(|_, ()| {
                Ok(SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs() as i64)
                    .unwrap_or(0))
            })?,
        )?;

        let poll = state.clone();
        module.set(
            "_poll",
            lua.create_function(move |_, ()| {
                if let Some(backend) = poll.borrow_mut().as_mut() {
                    backend.poll();
                }
                Ok(())
            })?,
        )?;

        let overlay = state.clone();
        lua.set_named_registry_value(
            OVERLAY_ACTIVE,
            lua.create_function(move |_, ()| {
                Ok(with_inbox(&overlay, |inbox| inbox.overlay_active).unwrap_or(false))
            })?,
        )?;

        let shutdown = state.clone();
        module.set(
            "shutdown",
            lua.create_function(move |_, ()| {
                shutdown.borrow_mut().take();
                Ok(())
            })?,
        )?;
        lua.set_named_registry_value(
            SHUTDOWN,
            lua.create_function(move |_, ()| {
                state.borrow_mut().take();
                Ok(())
            })?,
        )?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn invites_before_init_fail_without_raising() {
            let lua = mlua::Lua::new();
            crate::discord::add_discord_module(&lua, std::env::temp_dir(), std::env::temp_dir())
                .unwrap();
            lua.load(
                r#"
                assert(#discord.getFriends() == 0)
                local sent, reason = discord.sendInvite("42", "hi")
                assert(sent == false and type(reason) == "string")
                assert(discord.askToJoin("42") == false)
                assert(not pcall(discord.sendInvite, "not an id"))
                "#,
            )
            .exec()
            .unwrap();
        }

        #[test]
        fn ids_parse_from_strings_and_numbers() {
            assert_eq!(parse_snowflake(Value::Integer(42)), Ok(42));
            let lua = Lua::new();
            let text = Value::String(lua.create_string(" 1234567890123456789 ").unwrap());
            assert_eq!(parse_snowflake(text), Ok(1234567890123456789));
            assert!(parse_snowflake(Value::Integer(0)).is_err());
            assert!(parse_snowflake(Value::Boolean(true)).is_err());
        }

        #[test]
        fn activity_text_rejects_overlong_values() {
            let lua = Lua::new();
            let table = lua.create_table().unwrap();
            table.set("state", "In a match").unwrap();
            table.set("partySize", 2).unwrap();
            table.set("partyMax", 4).unwrap();
            let activity = parse_activity(&table).unwrap();
            assert_eq!(activity.state.as_deref(), Some("In a match"));
            assert_eq!(
                (activity.party_size, activity.party_max),
                (Some(2), Some(4))
            );
            table.set("details", "x".repeat(128)).unwrap();
            assert!(parse_activity(&table).is_err());
        }

        #[test]
        fn avatar_urls_follow_discord_cdn_rules() {
            assert_eq!(
                avatar_url(
                    80351110224678912,
                    Some("8342729096ea3675442027381ff50dfe"),
                    None
                ),
                "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.png?size=256"
            );
            assert!(avatar_url(1, Some("a_abc"), None).ends_with("a_abc.gif?size=256"));
            assert_eq!(
                avatar_url(1, None, Some("1337")),
                "https://cdn.discordapp.com/embed/avatars/2.png"
            );
            let id = 80351110224678912_u64;
            assert_eq!(
                avatar_url(id, Some(""), Some("0")),
                format!(
                    "https://cdn.discordapp.com/embed/avatars/{}.png",
                    (id >> 22) % 6
                )
            );
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) fn add_discord_module(
    lua: &Lua,
    env_root: PathBuf,
    data_root: PathBuf,
) -> mlua::Result<()> {
    let module = lua.create_table()?;
    native::install(lua, &module, env_root, data_root)?;
    lua.globals().set("discord", module)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub(crate) fn add_discord_module(
    lua: &Lua,
    _env_root: PathBuf,
    _data_root: PathBuf,
) -> mlua::Result<()> {
    const UNAVAILABLE: &str = "Discord is only available on desktop";
    let module = lua.create_table()?;
    let unavailable = lua.create_function(|_, _: mlua::MultiValue| Ok((false, UNAVAILABLE)))?;
    for name in ["init", "signIn", "setActivity", "sendInvite", "askToJoin"] {
        module.set(name, unavailable.clone())?;
    }
    module.set(
        "getStatus",
        lua.create_function(|_, ()| Ok("disconnected"))?,
    )?;
    module.set(
        "getFriends",
        lua.create_function(|lua, ()| lua.create_table())?,
    )?;
    let no = lua.create_function(|_, _: mlua::MultiValue| Ok(false))?;
    let none = lua.create_function(|_, _: mlua::MultiValue| Ok(mlua::Value::Nil))?;
    for name in [
        "isReady",
        "isSignedIn",
        "clearActivity",
        "registerCommand",
        "registerSteam",
        "respondJoinAsk",
        "acceptInvite",
        "isOverlayActive",
    ] {
        module.set(name, no.clone())?;
    }
    for name in [
        "getBackend",
        "getUser",
        "getAppUser",
        "takeJoinRequest",
        "takeSpectateRequest",
        "takeJoinAsk",
        "takeInvite",
        "getLastError",
        "signOut",
        "shutdown",
        "_poll",
    ] {
        module.set(name, none.clone())?;
    }
    module.set(
        "now",
        lua.create_function(|_, ()| {
            Ok(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or(0))
        })?,
    )?;
    lua.globals().set("discord", module)
}

/// True while the Discord overlay holds input.
pub(crate) fn overlay_active(lua: &Lua) -> bool {
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    {
        lua.named_registry_value::<mlua::Function>(native::OVERLAY_ACTIVE)
            .and_then(|active| active.call::<bool>(()))
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = lua;
        false
    }
}

pub(crate) fn shutdown(lua: &Lua) {
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    if let Ok(shutdown) = lua.named_registry_value::<mlua::Function>(native::SHUTDOWN) {
        let _ = shutdown.call::<()>(());
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let _ = lua;
}
