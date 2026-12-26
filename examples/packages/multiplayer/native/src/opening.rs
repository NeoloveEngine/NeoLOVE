//! Opening a game, finding one and joining it, over Steam or the local network.
use crate::engine::object_id;
use crate::game::*;
use crate::net::{local_address, parse_address, Alone, Rough, Udp, PORT};
use crate::session::{new_code, Address, Session, Settings, Wire};
use crate::steam::{Call, News, Steam, SteamWire};
use neolove::{Result, Value};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::rc::Rc;

/// Marks lobbies of this package, whatever the game.
const MARK: &str = "neolove";

impl Default for Options {
    fn default() -> Self {
        let file = std::fs::read_to_string("neolove.toml").unwrap_or_default();
        let value = |section: &str, key: &str| toml_text(&file, section, key);
        let title = value("window", "title").or_else(|| value("package", "name"));
        let game = value("package", "name")
            .or_else(|| title.clone())
            .unwrap_or_else(|| {
                let program = std::env::current_exe().ok();
                let name = program.as_deref().and_then(|path| path.file_stem());
                name.map_or_else(|| "game".into(), |name| name.to_string_lossy().into_owned())
            });
        Self {
            transport: Transport::Auto,
            version: value("package", "version").unwrap_or_default(),
            title: title.unwrap_or_else(|| game.clone()),
            game,
            name: String::new(),
            password: String::new(),
            most_players: 8,
            send_rate: 30.0,
            messages: 120.0,
            hidden: false,
            friends_only: false,
            dedicated: false,
            port: PORT,
            app_id: None,
        }
    }
}
/// Enough of TOML for the few texts that are needed.
fn toml_text(file: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in file.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.trim_matches(['[', ']']) == section;
        } else if inside {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            if name.trim() == key {
                let value = value.trim().strip_prefix('"')?;
                return Some(value.split('"').next()?.to_owned()).filter(|text| !text.is_empty());
            }
        }
    }
    None
}
fn is_3d() -> bool {
    let file = std::fs::read_to_string("neolove.toml").unwrap_or_default();
    toml_text(&file, "project", "kind").as_deref() == Some("3d")
}

impl Options {
    /// Changes what a table of the game names.
    pub fn read(&mut self, table: &Value) -> Result<()> {
        if table.is_nil() {
            return Ok(());
        }
        let words = [
            ("game", &mut self.game),
            ("version", &mut self.version),
            ("title", &mut self.title),
            ("name", &mut self.name),
            ("password", &mut self.password),
        ];
        for (key, target) in words {
            if let Some(value) = option(table, key)?.as_ref().and_then(text) {
                *target = value.trim().to_owned();
            }
        }
        for (key, target) in [
            ("hidden", &mut self.hidden),
            ("friendsOnly", &mut self.friends_only),
            ("dedicated", &mut self.dedicated),
        ] {
            if let Some(value) = option(table, key)? {
                *target = value.as_bool();
            }
        }
        if let Some(value) = option(table, "maxPlayers")? {
            self.most_players = value.as_i64().clamp(1, 250) as usize;
        }
        if let Some(value) = option(table, "sendRate")? {
            self.send_rate = value.as_f64().clamp(5.0, 60.0);
        }
        if let Some(value) = option(table, "messagesPerSecond")? {
            self.messages = value.as_f64().clamp(1.0, 100_000.0);
        }
        if let Some(value) = option(table, "port")? {
            self.port = u16::try_from(value.as_i64()).unwrap_or(PORT);
        }
        if let Some(value) = option(table, "appId")? {
            self.app_id = u32::try_from(value.as_i64()).ok();
        }
        if let Some(value) = option(table, "transport")? {
            self.transport = match value.as_str() {
                Some("auto") => Transport::Auto,
                Some("steam") => Transport::Steam,
                Some("lan") => Transport::Lan,
                Some("offline") => Transport::Offline,
                _ => return fail("transport is \"auto\", \"steam\", \"lan\" or \"offline\""),
            };
        }
        Ok(())
    }
    fn settings(&self, name: String) -> Settings {
        Settings {
            game: self.game.clone(),
            version: self.version.clone(),
            name,
            password: self.password.clone(),
            most_players: self.most_players,
            every: (60.0 / self.send_rate).round().clamp(1.0, 12.0) as u32,
            // Pixels need less than meters.
            precision: if is_3d() { 1.0 / 1024.0 } else { 1.0 / 64.0 },
            messages: self.messages,
            dedicated: self.dedicated,
            code: String::new(),
            title: self.title.clone(),
            hidden: self.hidden,
            ..Settings::default()
        }
    }
}

/// A game that can be joined.
#[derive(Clone)]
pub struct Offer {
    code: String,
    title: String,
    players: usize,
    most: usize,
    password: bool,
    place: Place,
}
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Lobby(u64),
    Net(Address),
}
#[derive(Clone, PartialEq)]
enum Want {
    Code(String),
    Any,
    List,
}
/// Looking for a game, or entering its lobby.
pub struct Opening {
    want: Want,
    options: Options,
    /// Told how it ended.
    code: Option<Value>,
    until: f64,
    next: f64,
    lan: Option<Udp>,
    offers: Vec<Offer>,
    entering: Option<u64>,
}

// ---- Steam --------------------------------------------------------------------

/// Starts Steam, if it wasn't yet. The engine's own Steam support goes first.
pub fn steam(options: &Options) -> std::result::Result<Rc<Steam>, String> {
    if let Some(steam) = with(|game| game.steam.clone()) {
        return Ok(steam);
    }
    if let Some(id) = options.app_id {
        std::env::set_var("SteamAppId", id.to_string());
        std::env::set_var("SteamGameId", id.to_string());
    }
    let shared = neolove::global("servers")
        .and_then(|servers| servers.invoke("getSteamId", ()))
        .is_ok_and(|id| !id.is_nil());
    let steam = Steam::start(shared)?;
    with(|game| game.steam = Some(steam.clone()));
    Ok(steam)
}
/// Steam starts with the game if it can, so that "Join game" at a friend works
/// before anything was hosted or joined.
pub fn start_early() {
    let ready = std::path::Path::new("steam_appid.txt").is_file()
        || std::env::var_os("SteamAppId").is_some();
    if !ready || with(|game| game.steam.is_some()) {
        return;
    }
    let options = with(|game| game.options.clone());
    if let Ok(steam) = steam(&options) {
        if let Some(lobby) = steam.launch_lobby() {
            enter(&steam, lobby, options, None, Want::Code(String::new()));
        }
    }
}
/// The transport that is used, after a try of Steam.
fn choose(options: &Options) -> std::result::Result<Option<Rc<Steam>>, String> {
    match options.transport {
        Transport::Lan | Transport::Offline => Ok(None),
        Transport::Steam => steam(options).map(Some),
        Transport::Auto => match steam(options) {
            Ok(steam) => Ok(Some(steam)),
            Err(error) => {
                warn(&format!(
                    "playing over the local network, as Steam can't be used: {error}"
                ));
                Ok(None)
            }
        },
    }
}

// ---- hosting ------------------------------------------------------------------

pub fn host(options: Options) -> std::result::Result<(), String> {
    finish_opening("cancelled");
    leave();
    let steam = choose(&options)?;
    let name = own_name(&options, steam.as_deref());
    let mut settings = options.settings(name);
    if settings.name.is_empty() {
        settings.name = "Player 1".into();
    }
    let mut address = None;
    let wire: Box<dyn Wire> = match (&steam, options.transport) {
        (Some(steam), _) => Box::new(SteamWire::new(steam.clone())),
        (None, Transport::Offline) => Box::new(Alone),
        (None, _) => {
            let udp = Udp::host(options.port)?;
            address = local_address().map(|ip| SocketAddr::new(ip, udp.port).to_string());
            settings.code = new_code();
            Box::new(udp)
        }
    };
    let me = steam.as_ref().map_or(0, |steam| steam.me());
    let now = with(|game| game.now);
    let session = Session::host(settings, me, now);
    begin(session, wire, steam.is_some(), None);
    playing(|play| play.address = address);
    if let Some(steam) = steam {
        // The game begins at once; the lobby follows in a moment.
        let kind = if options.friends_only { 1 } else { 2 };
        let call = steam.create(kind, options.most_players);
        with(|game| game.calls.push(call));
    }
    Ok(())
}
fn own_name(options: &Options, steam: Option<&Steam>) -> String {
    if options.name.is_empty() {
        steam.map(Steam::name).unwrap_or_default()
    } else {
        options.name.clone()
    }
}
fn begin(session: Session, wire: Box<dyn Wire>, steam: bool, joined: Option<Value>) {
    with(|game| {
        let clock = game.now;
        game.waiting.clear();
        game.play = Some(Play {
            session,
            wire: Rough::new(wire, game.weather),
            entities: BTreeMap::new(),
            by_raw: HashMap::new(),
            players: BTreeMap::new(),
            player_raw: HashMap::new(),
            lobby: None,
            greeted: Vec::new(),
            address: None,
            steam,
            joined,
            asked: HashMap::new(),
            started: false,
            seen_lobby: 0.0,
            clock,
            loading: false,
        });
    });
}

// ---- joining ------------------------------------------------------------------

/// `net.join`: a code, an address, or a game from `net.list`.
pub fn join(
    target: &Value,
    options: Options,
    code: Option<Value>,
) -> std::result::Result<(), String> {
    let target = match target {
        Value::Object(_) => target
            .get("id")
            .ok()
            .as_ref()
            .and_then(text)
            .unwrap_or_default(),
        target => text(target).unwrap_or_default(),
    };
    let target = target.trim().to_owned();
    if target.is_empty() {
        return Err("net.join needs the code of a game, or an address".into());
    }
    finish_opening("cancelled");
    leave();
    if let Some(lobby) = target.strip_prefix("lobby:").and_then(|id| id.parse().ok()) {
        let steam = steam(&options)?;
        enter(&steam, lobby, options, code, Want::Code(String::new()));
        return Ok(());
    }
    if let Some(address) = parse_address(&target, options.port) {
        return connect(Address::Net(address?), &options, code);
    }
    look(Want::Code(target.to_uppercase()), options, code)
}
/// `net.play`: joins an open game, or opens one.
pub fn play(options: Options, code: Option<Value>) -> std::result::Result<(), String> {
    finish_opening("cancelled");
    leave();
    if options.transport == Transport::Offline {
        host(options)?;
        playing(|play| play.joined = code);
        return Ok(());
    }
    look(Want::Any, options, code)
}
pub fn list(options: Options, code: Value) -> std::result::Result<(), String> {
    finish_opening("cancelled");
    look(Want::List, options, Some(code))
}

fn look(want: Want, options: Options, code: Option<Value>) -> std::result::Result<(), String> {
    let steam = choose(&options)?;
    let lan = if let Some(steam) = &steam {
        let mut filters = vec![
            (MARK, options.game.as_str()),
            ("version", options.version.as_str()),
        ];
        match &want {
            Want::Code(code) => filters.push(("code", code)),
            Want::Any | Want::List => filters.push(("open", "yes")),
        }
        let call = steam.search(&filters, 50);
        with(|game| game.calls.push(call));
        None
    } else {
        Some(Udp::guest()?)
    };
    with(|game| {
        let wait = match (&lan, &want) {
            (None, _) => 20.0,
            (_, Want::Code(_)) => 2.0,
            _ => 0.8,
        };
        game.opening = Some(Opening {
            want,
            options,
            code,
            until: game.now + wait,
            next: 0.0,
            lan,
            offers: Vec::new(),
            entering: None,
        });
    });
    Ok(())
}
fn enter(steam: &Rc<Steam>, lobby: u64, options: Options, code: Option<Value>, want: Want) {
    let call = steam.enter(lobby);
    with(|game| {
        game.calls.push(call);
        game.opening = Some(Opening {
            want,
            options,
            code,
            until: game.now + 20.0,
            next: 0.0,
            lan: None,
            offers: Vec::new(),
            entering: Some(lobby),
        });
    });
}
fn connect(
    address: Address,
    options: &Options,
    code: Option<Value>,
) -> std::result::Result<(), String> {
    let steam = with(|game| game.steam.clone());
    let on_steam = matches!(address, Address::Steam(_));
    let wire: Box<dyn Wire> = match steam.as_ref().filter(|_| on_steam) {
        Some(steam) => Box::new(SteamWire::new(steam.clone())),
        None => Box::new(Udp::guest()?),
    };
    let settings = options.settings(own_name(options, steam.as_deref()));
    let now = with(|game| game.now);
    clear_state();
    begin(Session::join(settings, address, now), wire, on_steam, code);
    Ok(())
}

/// Ends a search without a game.
fn finish_opening(reason: &str) {
    let Some(opening) = with(|game| game.opening.take()) else {
        return;
    };
    if let Some(lobby) = opening.entering {
        if let Some(steam) = with(|game| game.steam.clone()) {
            steam.exit(lobby);
        }
    }
    if let Some(code) = opening.code {
        match opening.want {
            Want::List => run(&code, vec![Value::Array(Vec::new())]),
            _ => run(&code, vec![Value::Bool(false), Value::from(reason)]),
        }
    }
    if opening.want != Want::List && reason != "cancelled" {
        emit("stop", &[Value::from(reason)]);
    }
}

// ---- every frame --------------------------------------------------------------

/// Goes on with searches, lobbies and what Steam says.
pub fn advance() -> Result<()> {
    let steam = with(|game| game.steam.clone());
    if let Some(steam) = &steam {
        let mut calls = with(|game| std::mem::take(&mut game.calls));
        let news = steam.poll(&mut calls);
        with(|game| game.calls.extend::<Vec<Call>>(calls));
        for news in news {
            on_news(steam, news)?;
        }
        look_after_lobby(steam);
    }
    look_around();
    let now = with(|game| game.now);
    if with(|game| {
        game.opening
            .as_ref()
            .is_some_and(|opening| opening.until <= now)
    }) {
        decide()?;
    }
    Ok(())
}
/// Asks the local network for games.
fn look_around() {
    with(|game| {
        let now = game.now;
        let Some(opening) = &mut game.opening else {
            return;
        };
        let Some(lan) = &mut opening.lan else { return };
        let code = if let Want::Code(code) = &opening.want {
            code.as_str()
        } else {
            ""
        };
        if now >= opening.next {
            opening.next = now + 0.25;
            lan.look(
                &opening.options.settings(String::new()),
                code,
                opening.options.port,
            );
        }
        while let Some(found) = lan.found() {
            // A computer answers for each of its networks.
            if opening.offers.iter().any(|offer| offer.code == found.code) {
                continue;
            }
            opening.offers.push(Offer {
                code: found.code,
                title: found.title,
                players: found.players,
                most: found.most,
                password: found.password,
                place: Place::Net(found.address),
            });
            if opening.want != Want::List {
                opening.until = now;
            }
        }
    });
}
/// The search is over: joins, opens or tells.
fn decide() -> Result<()> {
    let Some(mut opening) = with(|game| game.opening.take()) else {
        return Ok(());
    };
    if opening.entering.is_some() {
        with(|game| game.opening = Some(opening));
        finish_opening("Steam doesn't answer");
        return Ok(());
    }
    if opening.want == Want::List {
        let offers = opening.offers.iter().map(offer_table).collect();
        if let Some(code) = &opening.code {
            run(code, vec![Value::Array(offers)]);
        }
        return Ok(());
    }
    let any = opening.want == Want::Any;
    let good = |offer: &Offer| !any || (offer.players < offer.most && !offer.password);
    let index = opening.offers.iter().position(good);
    let failed = match index.map(|index| opening.offers.remove(index)) {
        Some(Offer {
            place: Place::Lobby(lobby),
            ..
        }) => {
            let Some(steam) = with(|game| game.steam.clone()) else {
                return Ok(());
            };
            let offers = std::mem::take(&mut opening.offers);
            enter(&steam, lobby, opening.options, opening.code, opening.want);
            with(|game| {
                if let Some(opening) = &mut game.opening {
                    opening.offers = offers;
                }
            });
            return Ok(());
        }
        Some(Offer {
            place: Place::Net(address),
            ..
        }) => connect(address, &opening.options, opening.code.clone()),
        None if any => {
            let result = host(opening.options.clone());
            playing(|play| play.joined = opening.code.clone());
            result
        }
        None => Err("there is no open game with this code".into()),
    };
    if let Err(reason) = failed {
        with(|game| game.opening = Some(opening));
        finish_opening(&reason);
    }
    Ok(())
}
fn offer_table(offer: &Offer) -> Value {
    let id = match offer.place {
        Place::Lobby(lobby) => format!("lobby:{lobby}"),
        Place::Net(Address::Net(address)) => address.to_string(),
        Place::Net(_) => String::new(),
    };
    neolove::record([
        ("id", Value::from(id)),
        ("code", Value::from(offer.code.as_str())),
        ("title", Value::from(offer.title.as_str())),
        ("players", Value::from(offer.players as f64)),
        ("maxPlayers", Value::from(offer.most as f64)),
        ("password", Value::from(offer.password)),
    ])
}

fn on_news(steam: &Rc<Steam>, news: News) -> Result<()> {
    match news {
        News::Created(Ok(lobby)) => {
            let wanted =
                playing(|play| play.steam && play.session.is_host() && play.lobby.is_none());
            if wanted != Some(true) {
                steam.exit(lobby);
                return Ok(());
            }
            let code = new_code();
            let Some(settings) = playing(|play| {
                play.lobby = Some(lobby);
                play.session.settings.code.clone_from(&code);
                play.session.settings.clone()
            }) else {
                return Ok(());
            };
            for (key, value) in [
                (MARK, settings.game.as_str()),
                ("version", &settings.version),
                ("code", &code),
                ("title", &settings.title),
                ("host", &steam.me().to_string()),
                (
                    "password",
                    if settings.password.is_empty() {
                        ""
                    } else {
                        "yes"
                    },
                ),
                ("open", if settings.hidden { "no" } else { "yes" }),
            ] {
                steam.set(lobby, key, value);
            }
            emit("code", &[Value::from(code)]);
        }
        News::Created(Err(error)) => {
            warn(&format!("nobody can join this game: {error}"));
        }
        News::Lobbies(lobbies) => {
            with(|game| {
                let Some(opening) = &mut game.opening else {
                    return;
                };
                opening.until = game.now;
                opening.offers = lobbies
                    .into_iter()
                    .map(|lobby| {
                        let (players, most) = steam.lobby_size(lobby);
                        Offer {
                            code: steam.get(lobby, "code"),
                            title: steam.get(lobby, "title"),
                            players,
                            most,
                            password: steam.get(lobby, "password") == "yes",
                            place: Place::Lobby(lobby),
                        }
                    })
                    .collect();
            });
        }
        News::Entered(result) => {
            let Some(mut opening) = with(|game| game.opening.take()) else {
                // This was cancelled.
                if let Ok(lobby) = result {
                    steam.exit(lobby);
                }
                return Ok(());
            };
            let lobby = match result {
                Ok(lobby) => lobby,
                // It filled up or ended since the search: try the next one.
                Err(_) if opening.want == Want::Any => {
                    opening.entering = None;
                    opening.until = 0.0;
                    with(|game| game.opening = Some(opening));
                    return Ok(());
                }
                Err(reason) => {
                    opening.entering = None;
                    with(|game| game.opening = Some(opening));
                    finish_opening(&reason);
                    return Ok(());
                }
            };
            let host = steam.get(lobby, "host").parse().ok().filter(|id| *id != 0);
            let host = host.unwrap_or_else(|| steam.lobby_owner(lobby));
            match connect(Address::Steam(host), &opening.options, opening.code.clone()) {
                Ok(()) => {
                    playing(|play| play.lobby = Some(lobby));
                }
                Err(reason) => {
                    with(|game| game.opening = Some(opening));
                    finish_opening(&reason);
                }
            }
        }
        News::JoinAsked(lobby) => {
            if playing(|play| play.lobby) == Some(Some(lobby)) {
                return Ok(());
            }
            finish_opening("cancelled");
            leave();
            let options = with(|game| game.options.clone());
            enter(steam, lobby, options, None, Want::Code(String::new()));
        }
        News::Lost => {
            if playing(|play| play.steam) == Some(true) {
                stop("Steam was closed")?;
            }
            with(|game| game.steam = None);
        }
    }
    Ok(())
}
/// The host greets everyone in its lobby: Steam lets those through who were
/// spoken to, even if the engine gets Steam's events and not this package.
fn look_after_lobby(steam: &Rc<Steam>) {
    let Some((lobby, greeted)) = playing(|play| {
        if !play.session.is_host() || play.clock - play.seen_lobby < 0.3 {
            return None;
        }
        play.seen_lobby = play.clock;
        Some((play.lobby?, play.greeted.clone()))
    })
    .flatten() else {
        return;
    };
    let me = steam.me();
    let members: Vec<u64> = steam
        .members(lobby)
        .into_iter()
        .filter(|id| *id != me)
        .collect();
    playing(|play| {
        for member in members.iter().filter(|id| !greeted.contains(id)) {
            // Not a packet of a session, so it only opens the way.
            play.wire
                .wire
                .send(Address::Steam(*member), b"hi", play.clock);
        }
        play.greeted = members;
    });
}

// ---- ending -------------------------------------------------------------------

/// Leaves the game, if there is one.
pub fn leave() {
    let running = playing(|play| {
        let now = play.clock;
        play.session.leave(&mut play.wire, now);
        play.wire.flush(f64::INFINITY);
        play.session.happened.clear();
    });
    if running.is_some() {
        trouble(stop(""));
    }
}
pub fn cancel() {
    finish_opening("cancelled");
}
fn clear_state() {
    let table = with(|game| game.state_table.clone());
    if let Some(table) = table {
        for key in table.keys().unwrap_or_default() {
            if let Some(key) = key.as_str() {
                trouble(table.set(key, Value::Nil));
            }
        }
    }
}
/// The session is over: removes what it made, and tells the game.
pub fn stop(reason: &str) -> Result<()> {
    let Some((entities, lobby, joined, asked, started)) = playing(|play| {
        let entities = std::mem::take(&mut play.entities);
        play.by_raw.clear();
        (
            entities,
            play.lobby.take(),
            play.joined.take(),
            std::mem::take(&mut play.asked),
            play.started,
        )
    }) else {
        return Ok(());
    };
    with(|game| game.play = None);
    if let (Some(lobby), Some(steam)) = (lobby, with(|game| game.steam.clone())) {
        steam.exit(lobby);
    }
    for (_, entity) in entities {
        if entity.shared {
            for (component, field, old) in entity.held {
                trouble(component.set(field, old));
            }
        } else if object_id(&entity.object).is_some() {
            trouble(entity.object.invoke("delete", ()).map(drop));
        }
    }
    let reason = if reason.is_empty() { "left" } else { reason };
    for code in asked.into_values() {
        run(&code, vec![Value::Nil, Value::from(reason)]);
    }
    if let Some(joined) = joined.filter(|_| !started) {
        run(&joined, vec![Value::Bool(false), Value::from(reason)]);
    }
    emit("stop", &[Value::from(reason)]);
    if with(|game| game.play.is_none()) {
        clear_state();
    }
    Ok(())
}
