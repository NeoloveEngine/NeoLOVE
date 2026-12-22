<!-- page: servers | Servers API -->
# Servers API

Global: `servers`

NeoLOVE offers two layers:

- class-like in-process services with named, serialized events; and
- a low-level buffer transport which may run a separate Luau server script.

Both layers use HTTP/HTTPS by default. Desktop games can opt into Steam peer-to-peer transport with the same service definitions, client handles, and events.

## Server templates

Use `servers.template(factory)` to package a lobby provider. The factory receives
an options table and returns a new client with `host(name, options, callback)`,
`join(name, codeOrRoomId, callback)`, and `listRooms(callback)` methods. Call these
methods with the client as the receiver. Callbacks receive `(result, error)`.
Providers with private lobbies can return an empty list from `listRooms`.

`servers.use(template, options?)` creates a client with its own configuration.
For a provider that follows the lobby interface, the `host` and `join` callbacks
return a room with `poll(callback)`, `send(data, callback)` and `leave(callback)`.
Keep the game’s lobby code against that interface and select the provider and
its options at startup.

A provider module can export a template directly. For example, if
`./LobbyClient` exports the constructor for your transport:

::: tabs
== Luau
```luau
local LobbyClient = require("./LobbyClient")

return servers.template(function(options)
    return LobbyClient.new(options.endpoint, options.timeout)
end)
```

== Python
```python
from neolove import servers
from lobby_client import LobbyClient

def create(options):
    lobby = LobbyClient(options.endpoint, options.timeout)
    # Functions in a dict: the engine cannot call methods of a Python object.
    return {
        "host": lambda self, name, room, callback: lobby.host(name, room, callback),
        "join": lambda self, name, code, callback: lobby.join(name, code, callback),
        "listRooms": lambda self, callback: lobby.list_rooms(callback),
    }

template = servers.template(create)
```

== C#
```csharp
static class Lobby
{
    public static readonly ServerTemplate<dynamic> Template = Engine.Servers.Template<dynamic>(value =>
    {
        dynamic options = value;
        var lobby = new LobbyClient((string)options.endpoint, (double)options.timeout);
        return Engine.Table(
            ("host", (Action<dynamic, string, dynamic, dynamic>)((self, name, room, callback) => lobby.Host(name, room, callback))),
            ("join", (Action<dynamic, string, string, dynamic>)((self, name, code, callback) => lobby.Join(name, code, callback))),
            ("listRooms", (Action<dynamic, dynamic>)((self, callback) => lobby.ListRooms(callback))));
    });
}
```

== JavaScript
```javascript
const LobbyClient = require("./LobbyClient");

module.exports = servers.template((options) => {
    const lobby = new LobbyClient(options.endpoint, options.timeout);
    // Plain functions: the engine cannot call methods of a class instance.
    return {
        host: (self, name, room, callback) => lobby.host(name, room, callback),
        join: (self, name, code, callback) => lobby.join(name, code, callback),
        listRooms: (self, callback) => lobby.listRooms(callback),
    };
});
```

== TypeScript
```typescript
import LobbyClient from "./LobbyClient.ts";

export default servers.template((options: any) => {
    const lobby = new LobbyClient(options.endpoint, options.timeout);
    // Plain functions: the engine cannot call methods of a class instance.
    return {
        host: (self: any, name: string, room: any, callback: any) => lobby.host(name, room, callback),
        join: (self: any, name: string, code: string, callback: any) => lobby.join(name, code, callback),
        listRooms: (self: any, callback: any) => lobby.listRooms(callback),
    };
});
```
:::

Select a template from the game’s entry point:

::: tabs
== Luau
```luau
local gameApiTemplate = require("./NeoAPIConnector")
local multiplayer = servers.use(gameApiTemplate, {
    apiUrl = "https://example.com/gameapi/multiplayer/APP_ID",
})

multiplayer:host("Alex", { title = "Schach" }, function(room, err)
    if err then
        print(err.message)
        return
    end
    print("Invite", room.code or room.id)
end)
```

== Python
```python
from neolove import servers
from neo_api_connector import template as game_api_template

multiplayer = servers.use(game_api_template, {
    "apiUrl": "https://example.com/gameapi/multiplayer/APP_ID",
})

def hosted(room, err):
    if err:
        print(err.message)
        return
    print("Invite", room.code or room.id)

multiplayer.host("Alex", {"title": "Schach"}, hosted)
```

== C#
```csharp
var multiplayer = game.Servers.Use(Lobby.Template, new
{
    apiUrl = "https://example.com/gameapi/multiplayer/APP_ID",
});
multiplayer.host("Alex", new { title = "Schach" }, (Action<dynamic, dynamic>)((room, err) =>
{
    if (err != null)
    {
        game.Print((string)err.message);
        return;
    }
    game.Print($"Invite {room.code ?? room.id}");
}));
```

== JavaScript
```javascript
const gameApiTemplate = require("./NeoAPIConnector");

const multiplayer = servers.use(gameApiTemplate, {
    apiUrl: "https://example.com/gameapi/multiplayer/APP_ID",
});

multiplayer.host("Alex", { title: "Schach" }, (room, err) => {
    if (err) {
        console.log(err.message);
        return;
    }
    console.log("Invite", room.code ?? room.id);
});
```

== TypeScript
```typescript
import gameApiTemplate from "./NeoAPIConnector.ts";

const multiplayer = servers.use(gameApiTemplate, {
    apiUrl: "https://example.com/gameapi/multiplayer/APP_ID",
});

multiplayer.host("Alex", { title: "Schach" }, (room: any, err: any) => {
    if (err) {
        console.log(err.message);
        return;
    }
    console.log("Invite", room.code ?? room.id);
});
```
:::

Templates run on desktop and web. Providers can use NeoLOVE’s `http.request`
for browser-compatible networking. Local hosts created with
`servers.host` or `servers.define` require a native build.

## Steam transport

Use the Valve Steamworks SDK for the game's desktop target. During development,
set `NEOLOVE_STEAMWORKS_SDK` to the SDK directory containing
`redistributable_bin`, or place the target's redistributable at the project root.
For example, use `libsteam_api.so` on Linux, `steam_api64.dll` on 64-bit Windows,
or `libsteam_api.dylib` on macOS. To keep binaries for multiple targets in one project,
place them under `steamworks/<SDK platform directory>/`, such as
`steamworks/linux64/libsteam_api.so` or `steamworks/win64/steam_api64.dll`.
Desktop builds embed the project copies. You can also supply a matching binary
beside the exported game executable. The SDK environment variable is a runtime
lookup for development.

Launch the game through Steam with your App ID. For local testing outside the
Steam launcher, run a signed-in Steam client and put a `steam_appid.txt` containing
your App ID in the project directory. NeoLOVE excludes this local test file from
exported packages. See Valve's [Steamworks API overview](https://partner.steamgames.com/doc/sdk/api).

::: tabs
== Luau
```luau
local gameService = servers.define({
    onMessage = function(_self, peer, event, data)
        if event == "ping" then
            peer:emit("pong", data)
        end
    end,
})

local ready, reason = servers.initSteam()
if ready then
    local hosted = gameService:host(0, { transport = "steam" })
    print("Share this address:", hosted.url)
end
```

== Python
```python
from neolove import servers

def on_message(self, peer, event, data):
    if event == "ping":
        peer.emit("pong", data)

game_service = servers.define({"onMessage": on_message})

ready, reason = servers.initSteam()
if ready:
    hosted = game_service.host(0, {"transport": "steam"})
    print("Share this address:", hosted.url)
```

== C#
```csharp
var gameService = game.Servers.Define(Engine.Table(
    ("onMessage", (Action<dynamic, dynamic, string, dynamic>)((self, peer, name, data) =>
    {
        if (name == "ping") peer.emit("pong", data);
    }))));

var (ready, reason) = game.Servers.InitSteam();
if (ready)
{
    var hosted = gameService.Host(0, new ServerHostOptions { Transport = "steam" });
    game.Print($"Share this address: {hosted.Url}");
}
```

== JavaScript
```javascript
const gameService = servers.define({
    onMessage(self, peer, event, data) {
        if (event === "ping") peer.emit("pong", data);
    },
});

const [ready, reason] = servers.initSteam();
if (ready) {
    const hosted = gameService.host(0, { transport: "steam" });
    console.log("Share this address:", hosted.url);
}
```

== TypeScript
```typescript
const gameService = servers.define({
    onMessage(self, peer, event, data) {
        if (event === "ping") peer.emit("pong", data);
    },
});

const [ready, reason] = servers.initSteam();
if (ready) {
    const hosted = gameService.host(0, { transport: "steam" });
    console.log("Share this address:", hosted.url);
}
```
:::

On another machine running the same Steam app, pass the host's
`steam://<SteamID64>:<virtual port>` address to `gameService:connect(url)`.
Use `servers.host("server.luau", 0, { transport = "steam" })` and
`servers.connect(url)` for raw buffer messages. Virtual port `0` is the default
Steam port. HTTP bind addresses and TLS settings apply to HTTP/HTTPS hosts.
Steam packets are reliable, ordered, and limited to 512 KiB each.

- `servers.initSteam()` returns `true, nil` or `false, reason`. Creating a Steam
  host or client also attempts initialization. HTTP/HTTPS games can start without the SDK.
- `servers.getSteamId()` and `servers.getSteamPersonaName()` return the local
  Steam user's ID as a string and display name after initialization.
- `servers.requestSteamTicket(identity)` asks Steam for a sign-in ticket that your own
  server can check with `ISteamUserAuth/AuthenticateUserTicket`. `identity` names that
  server. It returns `true, nil` or `false, reason`. Poll `servers.pollSteamTicket()` until
  it returns the ticket as hex text, or `nil, reason` if Steam refused.
- `peer.steamId` gives the Steam ID of a connected Steam peer. Low-level server
  scripts can look it up with `server.getClientSteamId(clientKey)`.
- `servers.inviteSteam(hosted.url)` opens the Steam overlay's friend invite
  dialog when the overlay is enabled.
- `servers.inviteSteamFriend(steamId, hosted.url)` sends an invite straight to one
  friend, without the overlay. It returns `true, nil` or `false, reason`.
- `servers.getSteamFriends()` returns a list of `{ steamId, name, status, playing }`.
  `status` is `"online"`, `"busy"`, `"away"` or `"offline"`, and `playing` is `true`
  when the friend is in this game. Call it when you open a friend list, not every frame.
- `servers.takeSteamJoinRequest()` consumes the next requested address or returns
  `nil`. Poll it from your game update and pass the address to the usual connect
  method when ready. To receive invitations that launch a closed game, enable
  Steamworks' **Use Steam API for Launch Parameters** setting.

The web runtime exposes matching names. Its host and connect operations report
an unsupported-platform error.

### Steam overlay on Linux

When a project has a `steam_appid.txt` and Steam is running, NeoLOVE relaunches
itself with Steam's overlay renderer (Shift+Tab). While the overlay is open, it
takes mouse input before the game does. This works without calling
`servers.initSteam()`. After `servers.initSteam()`, NeoLOVE also knows when the
overlay is open and releases a locked mouse so the cursor can move. Set `DISABLE_VK_LAYER_VALVE_steam_overlay_1=1` to
launch without the overlay.

## Module definition

**Shared API contract (Luau type notation):**

```luau
export type SteamFriend = {
    steamId: string,
    name: string,
    status: "online" | "busy" | "away" | "offline",
    playing: boolean,
}

export type ServerHostOptions = {
    transport: ("http" | "steam")?,
    host: string?,
    certPath: string?,
    keyPath: string?,
    cert_path: string?,
    key_path: string?,
}

export type ServersModule = {
    initSteam: () -> (boolean, string?),
    getSteamId: () -> string?,
    getSteamPersonaName: () -> string?,
    inviteSteam: (url: string) -> boolean,
    getSteamFriends: () -> { SteamFriend },
    inviteSteamFriend: (steamId: string, url: string) -> (boolean, string?),
    takeSteamJoinRequest: () -> string?,
    host: (scriptPath: string, port: number, options: ServerHostOptions?) -> HostedServerHandle,
    connect: (url: string) -> ServerClientHandle,
    define: (definition: { [string]: any }) -> ServerService,
    service: (definition: { [string]: any }) -> ServerService,
    createService: (definition: { [string]: any }) -> ServerService,
    create_service: (definition: { [string]: any }) -> ServerService,
    serializeTable: (value: any) -> buffer,
    serialize_table: (value: any) -> buffer,
    deserializeTable: (payload: buffer) -> any,
    deserialize_table: (payload: buffer) -> any,
    generateUuid4: () -> string,
    generate_uuid4: () -> string,
    generateUuid7: () -> string,
    generate_uuid7: () -> string,
    sha256: (value: string | buffer) -> string,
    sha128: (value: string | buffer) -> string,
    _poll: () -> (),
}
```

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `servers.host(scriptPath, port, options?)` | Project-contained server script; numeric port; optional bind/TLS options. | `HostedServerHandle`. | Starts a separate low-level Luau server runtime. Port `0` asks the OS for a free HTTP port or uses the default Steam virtual port. Bind, script load/compile, project-boundary, and incomplete/invalid TLS configuration raise. Startup of the script can report asynchronously through server logging. |
| `servers.connect(url)` | Complete `http://`, `https://`, or Steam server URL. | `ServerClientHandle`. | Creates a low-level client and starts connection work; the returned handle can exist before the connection succeeds. Bad URL/TLS/transport ultimately leaves it disconnected and gives `getKickReason()` a diagnostic where available. Unsupported web targets raise. |
| `servers.define(definition)` (`service`, `createService`, `create_service` aliases) | Mutable service-definition table. | The same table, decorated as `ServerService`. | Mutates in place by installing class-service methods/metadata. Re-defining a decorated table is idempotent. Non-table definitions raise. User keys can be callbacks or arbitrary service state; avoid replacing installed methods. |
| `servers.serializeTable(value)` (`serialize_table` alias) | Supported Luau table root. | MessagePack `buffer`. | Preserves supported nested values and table shape as described below. Unsupported values, non-table roots where the implementation requires a table, excessive/cyclic structure, and serialization failures raise. |
| `servers.deserializeTable(payload)` (`deserialize_table` alias) | MessagePack `buffer` created by the compatible serializer. | Reconstructed Luau table. | Malformed/truncated payloads, unsupported encoded values, or a non-table root raise; failure is never returned as `nil`. |
| `servers.generateUuid4()` (`generate_uuid4` alias) | None. | Lowercase standard random UUID string. | Produces a new v4 value per call; randomness is suitable for identifiers, not a secret/authentication proof. |
| `servers.generateUuid7()` (`generate_uuid7` alias) | None. | Lowercase standard time-ordered UUID string. | Encodes current time ordering plus randomness. Clock rollback/concurrency can affect strict textual ordering; uniqueness does not imply authorization. |
| `servers.sha256(value)` | String bytes or `buffer`. | 64-character lowercase hexadecimal digest. | Hashes exact bytes, including embedded NULs; it is not keyed and should not be used as a password hash or MAC. |
| `servers.sha128(value)` | String bytes or `buffer`. | 32-character lowercase hexadecimal digest. | Returns the first 128 bits of the SHA-256 digest. The truncation has less collision resistance than `sha256`. |
| `servers._poll()` | None. | `()` | Delivers pending host/client work and callbacks. Engine-managed; manual calls can alter ordering/re-enter callbacks. |

Serialization accepts table roots containing nils, booleans, integers,
numbers, UTF-8 strings, buffers, and nested tables. Consecutive 1-based keys
round-trip as arrays; other key/value pairs round-trip as maps. Functions,
threads, userdata, and cyclic tables raise errors.

For HTTP/HTTPS, `host` binds `127.0.0.1` by default. Use `{ host = "0.0.0.0" }` for LAN
access, then clients connect to the machine's actual address. TLS requires both
certificate and private-key paths; camel and snake spellings are accepted, and
both files must stay inside the project.

::: tabs
== Luau
```luau
local packet = servers.serializeTable({ kind = "ready", players = 4 })
local decoded = servers.deserializeTable(packet)
assert(decoded.kind == "ready")
print(servers.generateUuid7(), servers.sha256("lobby:" .. decoded.players))
```

== Python
```python
import math
import neolove as neo
from neolove import *

packet = servers.serializeTable({"kind": "ready", "players": 4})
decoded = servers.deserializeTable(packet)
assert((decoded.kind == "ready"))
print(servers.generateUuid7(), servers.sha256(("lobby:" + decoded.players)))
```

== C#
```csharp
dynamic packet = servers.serializeTable(Engine.Table(("kind", "ready"), ("players", 4)));
dynamic decoded = servers.deserializeTable(packet);
Engine.Global("assert")((decoded.kind == "ready"));
print(servers.generateUuid7(), servers.sha256(("lobby:" + decoded.players)));
```

== JavaScript
```javascript
let packet = servers.serializeTable({"kind": "ready", "players": 4});
let decoded = servers.deserializeTable(packet);
neolove.assert((decoded.kind == "ready"));
print(servers.generateUuid7(), servers.sha256(("lobby:" + decoded.players)));
```

== TypeScript
```typescript
let packet = servers.serializeTable({"kind": "ready", "players": 4});
let decoded = servers.deserializeTable(packet);
neolove.assert((decoded.kind == "ready"));
print(servers.generateUuid7(), servers.sha256(("lobby:" + decoded.players)));
```
:::

## Class service

**Shared API contract (Luau type notation):**

```luau
export type ServerService = {
    name: string?,
    onStart: ((self: ServerService, host: HostedServerHandle) -> ())?,
    onConnect: ((self: ServerService, client: ServerPeer) -> ())?,
    onMessage: ((self: ServerService, client: ServerPeer, eventName: string, data: any) -> ())?,
    onDisconnect: ((self: ServerService, client: ServerPeer) -> ())?,
    host: (self: ServerService, port: number, options: ServerHostOptions?) -> HostedServerHandle,
    connect: (self: ServerService, url: string) -> ServerClientHandle,
    [string]: any,
}
```

::: tabs
== Luau
```luau
local Chat = servers.define({
    onStart = function(self, host)
        self.hostHandle = host
    end,
    onConnect = function(self, client)
        client:emit("welcome", { id = client.key })
    end,
    onMessage = function(self, client, event, data)
        if event == "chat" then
            self.hostHandle:emit("chat", {
                from = client.key,
                text = data.text,
            })
        end
    end,
    onDisconnect = function(self, client)
    end,
})

local hosted = Chat:host(9000)
local client = Chat:connect(hosted.url)
client:on("welcome", function(data) print(data.id) end)
client:emit("chat", { text = "hello" })
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(self, host):
    self.hostHandle = host
def onEvent2(self, client):
    client.emit("welcome", {"id": client.key})
def onEvent3(self, client, event, data):
    if bool((event == "chat")):
        self.hostHandle.emit("chat", {"from": client.key, "text": data.text})
def onEvent4(self, client):
    pass
Chat = servers.define({"onStart": onEvent1, "onConnect": onEvent2, "onMessage": onEvent3, "onDisconnect": onEvent4})
hosted = Chat.host(9000)
client = Chat.connect(hosted.url)
def onEvent5(data):
    print(data.id)
client.on("welcome", onEvent5)
client.emit("chat", {"text": "hello"})
```

== C#
```csharp
dynamic Chat = servers.define(Engine.Table(("onStart", (Action<dynamic, dynamic>)((self, host) => {
    self.hostHandle = host;
})), ("onConnect", (Action<dynamic, dynamic>)((self, client) => {
    client.emit("welcome", Engine.Table(("id", client.key)));
})), ("onMessage", (Action<dynamic, dynamic, dynamic, dynamic>)((self, client, @event, data) => {
    if (Engine.Truth((@event == "chat"))) {
        self.hostHandle.emit("chat", Engine.Table(("from", client.key), ("text", data.text)));
    }
})), ("onDisconnect", (Action<dynamic, dynamic>)((self, client) => {

}))));
dynamic hosted = Chat.host(9000);
dynamic client = Chat.connect(hosted.url);
client.on("welcome", (Action<dynamic>)((data) => {
    print(data.id);
}));
client.emit("chat", Engine.Table(("text", "hello")));
```

== JavaScript
```javascript
let Chat = servers.define({"onStart": (self, host) => {
    self.hostHandle = host;
}, "onConnect": (self, client) => {
    client.emit("welcome", {"id": client.key});
}, "onMessage": (self, client, event, data) => {
    if (neolove.truth((event == "chat"))) {
        self.hostHandle.emit("chat", {"from": client.key, "text": data.text});
    }
}, "onDisconnect": (self, client) => {

}});
let hosted = Chat.host(9000);
let client = Chat.connect(hosted.url);
client.on("welcome", (data) => {
    print(data.id);
});
client.emit("chat", {"text": "hello"});
```

== TypeScript
```typescript
let Chat = servers.define({"onStart": (self: any, host: any) => {
    self.hostHandle = host;
}, "onConnect": (self: any, client: any) => {
    client.emit!("welcome", {"id": client.key});
}, "onMessage": (self: any, client: any, event: any, data: any) => {
    if (neolove.truth((event == "chat"))) {
        self.hostHandle.emit("chat", {"from": client.key, "text": data.text});
    }
}, "onDisconnect": (self: any, client: any) => {

}});
let hosted = Chat.host(9000);
let client = Chat.connect(hosted.url);
client.on!("welcome", (data: any) => {
    print(data.id);
});
client.emit!("chat", {"text": "hello"});
```
:::

`define` marks and mutates the provided table. Re-defining an already decorated
table returns it. Named event packets are ordinary serialized tables; an
unwrapped low-level payload arrives to a class service as event `"message"`
with the buffer as data.

### Service callbacks and methods

| Member | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `service:host(port, options?)` | Port and the same bind/TLS options as `servers.host`; `self` is implicit. | `HostedServerServiceHandle`. | Starts the service without a separate user server script, attaches `service`, calls `onStart(self, host)` after setup, and routes named events. Callback errors are logged and do not become a return value from later polling. |
| `service:connect(url)` | Server URL. | `ServerEventClientHandle`. | Creates a low-level connection and enables `on`/`once`/`emit` event wrappers for this service protocol. Connection establishment remains asynchronous. |
| `onStart(self, host)` | Decorated service and new host. | Return values ignored. | Optional lifecycle callback, once per successful host invocation. |
| `onConnect(self, client)` | Service and connected `ServerPeer`. | Return values ignored. | Optional callback for a non-host peer becoming available. The peer may disconnect before later sends. |
| `onMessage(self, client, eventName, data)` | Service, sending peer, decoded event name, decoded data. | Return values ignored. | Optional callback per event. Decode/callback failures are reported; malformed payloads do not produce a valid user event. |
| `onDisconnect(self, client)` | Service and the disconnected peer snapshot. | Return values ignored. | Optional final notification. `client:isConnected()` is false by this point and sends fail. |

## Client handle

**Shared API contract (Luau type notation):**

```luau
export type ServerClientHandle = {
    key: string,
    is_host: boolean,
    send: (payload: buffer) -> boolean,
    addCallback: (callback: (payload: buffer) -> ()) -> (),
    addcallback: (callback: (payload: buffer) -> ()) -> (),
    disconnect: () -> boolean,
    isConnected: () -> boolean,
    getKey: () -> string,
    isHost: () -> boolean,
    getKickReason: () -> string?,
    on: (self: ServerClientHandle, eventName: string,
        callback: (data: any, eventName: string, client: ServerClientHandle) -> ())
        -> ((data: any, eventName: string, client: ServerClientHandle) -> ()),
    once: (self: ServerClientHandle, eventName: string,
        callback: (data: any, eventName: string, client: ServerClientHandle) -> ())
        -> ((data: any, eventName: string, client: ServerClientHandle) -> ()),
    off: (self: ServerClientHandle, eventName: string, callback: (...any) -> ()) -> boolean,
    onAny: (self: ServerClientHandle,
        callback: (eventName: string, data: any, client: ServerClientHandle) -> ())
        -> ((eventName: string, data: any, client: ServerClientHandle) -> ()),
    emit: (self: ServerClientHandle, eventName: string, data: any) -> boolean,
    sendEvent: (self: ServerClientHandle, eventName: string, data: any) -> boolean,
}
```

The raw callbacks registered through `addCallback` receive buffers; class
listeners receive decoded data.

| Canonical operation | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `client.send(payload)` | Raw `buffer`; this low-level operation uses dot syntax. | `true` if queued for an active connection, otherwise `false`. | Success means queued, not acknowledged or delivered. A disconnected/closing connection returns `false`; serialization is the caller's responsibility. |
| `client.addCallback(callback)` (`addcallback` alias) | Function receiving one raw buffer. | `()` | Registers an additional persistent low-level callback. There is no removal handle; avoid adding one each frame. Callback errors are logged during polling. |
| `client.disconnect()` | None. | `true` if this call began disconnection; `false` if already disconnected/closing. | Idempotent. Queued messages are not guaranteed to flush. |
| `client.isConnected()` | None. | `boolean`. | Snapshot of current transport state. A newly returned client can be false until connection setup completes. |
| `client.getKey()` | None. | Stable connection-key string. | Matches public `key`; it remains readable after disconnect for correlation. |
| `client.isHost()` | None. | `boolean`. | Reports whether this is the service's internal host client; normal remote clients are false. |
| `client.getKickReason()` | None. | Server/closure diagnostic string, or `nil`. | `nil` means no reason has been recorded, not necessarily that the connection is healthy. |
| `client:on(eventName, callback)` | Event name and `(data, eventName, client)` callback; colon syntax. | The same callback function. | Registers persistently. Duplicate registration can invoke the function multiple times. Return it (or retain the original) for `off`. Available on class-enabled clients. |
| `client:once(eventName, callback)` | Same arguments as `on`. | The same callback. | Removes this registration before/when its first matching event is delivered. It may never run if disconnected first. |
| `client:off(eventName, callback)` | Exact event name and exact previously registered function. | `true` if a registration was removed; otherwise `false`. | Does not remove a different closure with identical code. |
| `client:onAny(callback)` | `(eventName, data, client)` callback. | The same callback. | Observes all decoded named events. Register sparingly; no event-name filter is applied. |
| `client:emit(eventName, data)` (`sendEvent` alias) | Event name and serializable data. | `true` if the encoded event was queued; otherwise `false`. | Encoding errors raise; transport loss returns `false`. It provides no delivery/remote-handler acknowledgement. |

::: tabs
== Luau
```luau
local listener
listener = client:on("score", function(data)
    print("score", data.value)
    client:off("score", listener)
end)
if not client:emit("ready", { at = os.clock() }) then
    print("not connected")
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

listener = None
def onEvent1(data):
    print("score", data.value)
    client.off("score", listener)
listener = client.on("score", onEvent1)
if bool(not (bool(client.emit("ready", {"at": neo.os.clock()})))):
    print("not connected")
```

== C#
```csharp
dynamic listener = null;
listener = client.on("score", (Action<dynamic>)((data) => {
    print("score", data.value);
    client.off("score", listener);
}));
if (Engine.Truth(!(Engine.Truth(client.emit("ready", Engine.Table(("at", Engine.Global("os").clock()))))))) {
    print("not connected");
}
```

== JavaScript
```javascript
let listener = null;
listener = client.on("score", (data) => {
    print("score", data.value);
    client.off("score", listener);
});
if (neolove.truth(!(neolove.truth(client.emit("ready", {"at": neolove.os.clock()}))))) {
    print("not connected");
}
```

== TypeScript
```typescript
let listener: any = null;
listener = client.on!("score", (data: any) => {
    print("score", data.value);
    client.off("score", listener);
});
if (neolove.truth(!(neolove.truth(client.emit!("ready", {"at": neolove.os.clock()}))))) {
    print("not connected");
}
```
:::

## Host and peer handles

**Shared API contract (Luau type notation):**

```luau
export type HostedServerHandle = {
    client: ServerClientHandle,
    port: number,
    url: string,
    service: ServerService?,
    stop: () -> boolean,
    getPort: () -> number,
    getUrl: () -> string,
    send: (self: HostedServerHandle, clientKey: string, payload: buffer) -> boolean,
    broadcast: (self: HostedServerHandle, payload: buffer) -> number,
    getClients: (self: HostedServerHandle) -> { string },
    getClientCount: (self: HostedServerHandle) -> number,
    emit: ((self: HostedServerHandle, eventName: string, data: any) -> number)?,
    sendEvent: ((self: HostedServerHandle, clientKey: string, eventName: string, data: any) -> boolean)?,
}

export type ServerPeer = {
    key: string,
    is_host: boolean,
    tags: { string },
    send: (self: ServerPeer, payload: buffer) -> boolean,
    emit: (self: ServerPeer, eventName: string, data: any) -> boolean,
    sendEvent: (self: ServerPeer, eventName: string, data: any) -> boolean,
    kick: (self: ServerPeer, reason: string?) -> (),
    isConnected: (self: ServerPeer) -> boolean,
}
```

| Host operation | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `host.stop()` | None. | `true` if an active host was stopped; otherwise `false`. | Idempotent. Disconnects clients and prevents new sends; queued work may be discarded. |
| `host.getPort()` | None. | Bound port integer. | For requested port `0`, this is the actual assigned port. Remains readable after stop. |
| `host.getUrl()` | None. | Connection URL string. | Matches `url`; wildcard binds may still require clients to replace the host portion with a reachable address. |
| `host:send(clientKey, payload)` | Target key and raw buffer. | `true` when queued to that connected peer; otherwise `false`. | Unknown, host-internal, or disconnected keys fail without acknowledgement. |
| `host:broadcast(payload)` | Raw buffer. | Number of peers for which queuing succeeded. | Excludes the internal host client. Partial success is represented by a count smaller than `getClientCount()`. |
| `host:getClients()` | None. | Array of connected non-host key strings. | Snapshot only; a key can disconnect immediately after return. Ordering should not be treated as stable. |
| `host:getClientCount()` | None. | Non-negative number of connected non-host peers. | Equivalent to the current snapshot count, excluding internal host. |
| `host:emit(eventName, data)` | Event name and serializable value. | Number of peers successfully queued. | Class-service handles only; nil/absent on raw hosts. Encoding errors raise. |
| `host:sendEvent(clientKey, eventName, data)` | Peer key, event name, serializable value. | `true` if queued; otherwise `false`. | Class-service handles only. Unknown/disconnected clients return false; encoding errors raise. |

| Peer operation | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `peer:send(payload)` | Raw buffer. | `boolean` queued status. | Success is not delivery acknowledgement; disconnected peers return false. |
| `peer:emit(eventName, data)` (`sendEvent` alias) | Event name and serializable data. | `boolean` queued status. | Uses the class event envelope; encoding errors raise. |
| `peer:kick(reason?)` | Optional reason sent to the peer. | `()` | Begins disconnection. Omitted reason uses the runtime default. Repeated kicks have no additional effect; delivery of the textual reason is best-effort. |
| `peer:isConnected()` | None. | `boolean`. | Snapshot of the peer transport state. |

`broadcast` and `getClients` exclude the internal host client. `emit` and
`sendEvent` are added only to class-service handles; those handles also receive
`service`, pointing to the decorated service definition.

## Separate server-script environment

A script started by `servers.host(path,...)` receives `server`, `fs`, `http`,
`https` (alias of `http`), `commands`, `cli` (alias of `commands`), and
project-relative `require`:

**Shared API contract (Luau type notation):**

```luau
export type ServerScriptModule = {
    addCallback: (callback: (clientKey: string, payload: buffer) -> ()) -> (),
    addcallback: (callback: (clientKey: string, payload: buffer) -> ()) -> (),
    send: (clientKey: string, payload: buffer) -> (),
    kick: (clientKey: string, reason: string?) -> (),
    isHost: (clientKey: string) -> boolean,
    getClientTags: (clientKey: string) -> { string },
    getHostClientKey: () -> string,
    serializeTable: (value: any) -> buffer,
    serialize_table: (value: any) -> buffer,
    deserializeTable: (payload: buffer) -> any,
    deserialize_table: (payload: buffer) -> any,
    generateUuid4: () -> string,
    generate_uuid4: () -> string,
    generateUuid7: () -> string,
    generate_uuid7: () -> string,
    sha256: (value: string | buffer) -> string,
    sha128: (value: string | buffer) -> string,
}
```

Lifecycle connect/disconnect notifications are not sent to low-level script
callbacks; callbacks receive client key and payload messages.

The server-script functions use dot syntax. `server.addCallback(callback)`
(`addcallback`) registers a persistent `(clientKey, payload)` listener and
returns nothing. `server.send(clientKey, payload)` queues raw bytes and returns
nothing (invalid/disconnected keys are reported by the server runtime rather
than a boolean). `server.kick(clientKey, reason?)` begins removal and returns
nothing. `server.isHost(clientKey)` returns a boolean; unknown keys are false.
`server.getClientTags(clientKey)` returns a new array (empty for no/unknown
tags), and `server.getHostClientKey()` returns the internal host key string.
The serialization, UUID, and hash helpers have exactly the parameter, result,
and failure contracts documented for the `servers` module above.

::: tabs
== Luau
```luau
-- server_main.luau, started by servers.host(...)
server.addCallback(function(clientKey, payload)
    local message = server.deserializeTable(payload)
    if message.kind == "ping" then
        server.send(clientKey, server.serializeTable({ kind = "pong" }))
    end
end)
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(clientKey, payload):
    message = server.deserializeTable(payload)
    if bool((message.kind == "ping")):
        server.send(clientKey, server.serializeTable({"kind": "pong"}))
server.addCallback(onEvent1)
```

== C#
```csharp
// Separate C# server-script entry points are not supported.
// Save the JavaScript tab as server_main.js, then host it from your C# game.
dynamic host = servers.host("server_main.js", 9000);
print(host.url);
```

== JavaScript
```javascript
server.addCallback((clientKey, payload) => {
    let message = server.deserializeTable(payload);
    if (neolove.truth((message.kind == "ping"))) {
        server.send(clientKey, server.serializeTable({"kind": "pong"}));
    }
});
```

== TypeScript
```typescript
server.addCallback((clientKey: any, payload: any) => {
    let message = server.deserializeTable(payload);
    if (neolove.truth((message.kind == "ping"))) {
        server.send(clientKey, server.serializeTable({"kind": "pong"}));
    }
});
```
:::
