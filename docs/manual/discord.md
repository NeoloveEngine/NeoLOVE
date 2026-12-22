<!-- page: discord | Discord -->
# Discord

The `discord` global adds Discord Rich Presence, join requests and invitations on
Windows, Linux and macOS. As with Steamworks, you supply Discord's SDK library and
games run without it. NeoLOVE supports two SDKs and uses the first one it finds:

| SDK | Library | Sign-in | Player profile |
| --- | --- | --- | --- |
| **Discord Social SDK** (recommended) | `discord_partner_sdk.dll`, `libdiscord_partner_sdk.so`, `libdiscord_partner_sdk.dylib` | Optional, once per player | Display name and avatar after sign-in |
| Discord Game SDK 3.x (deprecated) | `discord_game_sdk.dll`, `discord_game_sdk.so`, `discord_game_sdk.dylib` | None; uses the Discord app's account | Username and avatar |

Download the Social SDK from your application's **Discord Social SDK → Downloads**
page in the Discord Developer Portal. Discord lists Linux support as experimental
(glibc 2.31 or newer). Put the library for your target in the project:

- at the project root, or
- under `discord/<arch>/` to keep several targets, for example
  `discord/x86_64/libdiscord_partner_sdk.so` and `discord/x86_64/discord_partner_sdk.dll`
  (`<arch>` is `x86_64`, `aarch64` or `x86`).

Desktop builds embed these files. You can also place the library beside the
exported executable. During development, set `NEOLOVE_DISCORD_SOCIAL_SDK` to the
extracted Social SDK folder, or `NEOLOVE_DISCORD_SDK` to the extracted Game SDK folder.

::: tabs
== Luau
```luau
local ok, reason = discord.init("1234567890123456789") -- or put the ID in discord_appid.txt
if ok then
    discord.setActivity({
        details = "Ranked match",
        state = "In a party",
        startTimestamp = discord.now(),
        largeImage = "map_forest", -- asset key from the Developer Portal
        partyId = "party-42",
        partySize = 1,
        partyMax = 4,
        joinSecret = hosted.url, -- e.g. a servers host URL
    })
end

-- Call from a "Sign in with Discord" button. Later launches sign in silently.
local function onSignInPressed()
    discord.signIn()
end

function update()
    local user = discord.isSignedIn() and discord.getUser()
    if user then
        print(user.displayName, user.avatarUrl) -- load the URL with the http module
    end

    local secret = discord.takeJoinRequest()
    if secret then
        gameService:connect(secret)
    end
    local ask = discord.takeJoinAsk()
    if ask then
        discord.respondJoinAsk(ask.userId, true)
    end
    local invite = discord.takeInvite()
    if invite then
        discord.acceptInvite(invite.userId) -- its secret arrives through takeJoinRequest
    end
end
```

== Python
```python
from neolove import *

ok, reason = discord.init("1234567890123456789")  # or put the ID in discord_appid.txt
if ok:
    discord.setActivity({
        "details": "Ranked match",
        "state": "In a party",
        "startTimestamp": discord.now(),
        "largeImage": "map_forest",  # asset key from the Developer Portal
        "partyId": "party-42",
        "partySize": 1,
        "partyMax": 4,
        "joinSecret": hosted.url,  # e.g. a servers host URL
    })

# Call from a "Sign in with Discord" button. Later launches sign in silently.
def on_sign_in_pressed():
    discord.signIn()

def update(dt):
    user = discord.getUser() if discord.isSignedIn() else None
    if user:
        print(user.displayName, user.avatarUrl)  # load the URL with the http module

    secret = discord.takeJoinRequest()
    if secret:
        game_service.connect(secret)
    ask = discord.takeJoinAsk()
    if ask:
        discord.respondJoinAsk(ask.userId, True)
    invite = discord.takeInvite()
    if invite:
        discord.acceptInvite(invite.userId)  # its secret arrives through takeJoinRequest
```

== C#
```csharp
var (ok, reason) = game.Discord.Init("1234567890123456789"); // or put the ID in discord_appid.txt
if (ok)
{
    game.Discord.SetActivity(new DiscordActivity
    {
        Details = "Ranked match",
        State = "In a party",
        StartTimestamp = game.Discord.Now(),
        LargeImage = "map_forest", // asset key from the Developer Portal
        PartyId = "party-42",
        PartySize = 1,
        PartyMax = 4,
        JoinSecret = hosted.Url, // e.g. a servers host URL
    });
}

// Call from a "Sign in with Discord" button. Later launches sign in silently.
void OnSignInPressed() => game.Discord.SignIn();

void Update(double dt)
{
    var user = game.Discord.IsSignedIn() ? game.Discord.GetUser() : null;
    if (user != null)
        game.Print($"{user.DisplayName} {user.AvatarUrl}"); // load the URL with the http module

    var secret = game.Discord.TakeJoinRequest();
    if (secret != null) gameService.Connect(secret);
    var ask = game.Discord.TakeJoinAsk();
    if (ask != null) game.Discord.RespondJoinAsk(ask.UserId, true);
    var invite = game.Discord.TakeInvite();
    if (invite != null) game.Discord.AcceptInvite(invite.UserId); // its secret arrives through TakeJoinRequest
}
```

== JavaScript
```javascript
const [ok, reason] = discord.init("1234567890123456789"); // or put the ID in discord_appid.txt
if (ok) {
    discord.setActivity({
        details: "Ranked match",
        state: "In a party",
        startTimestamp: discord.now(),
        largeImage: "map_forest", // asset key from the Developer Portal
        partyId: "party-42",
        partySize: 1,
        partyMax: 4,
        joinSecret: hosted.url, // e.g. a servers host URL
    });
}

// Call from a "Sign in with Discord" button. Later launches sign in silently.
function onSignInPressed() {
    discord.signIn();
}

function update(dt) {
    const user = discord.isSignedIn() ? discord.getUser() : null;
    if (user) console.log(user.displayName, user.avatarUrl); // load the URL with the http module

    const secret = discord.takeJoinRequest();
    if (secret) gameService.connect(secret);
    const ask = discord.takeJoinAsk();
    if (ask) discord.respondJoinAsk(ask.userId, true);
    const invite = discord.takeInvite();
    if (invite) discord.acceptInvite(invite.userId); // its secret arrives through takeJoinRequest
}
```

== TypeScript
```typescript
const [ok, reason] = discord.init("1234567890123456789"); // or put the ID in discord_appid.txt
if (ok) {
    discord.setActivity({
        details: "Ranked match",
        state: "In a party",
        startTimestamp: discord.now(),
        largeImage: "map_forest", // asset key from the Developer Portal
        partyId: "party-42",
        partySize: 1,
        partyMax: 4,
        joinSecret: hosted.url, // e.g. a servers host URL
    });
}

// Call from a "Sign in with Discord" button. Later launches sign in silently.
function onSignInPressed() {
    discord.signIn();
}

function update(dt: number) {
    const user = discord.isSignedIn() ? discord.getUser() : null;
    if (user) console.log(user.displayName, user.avatarUrl); // load the URL with the http module

    const secret = discord.takeJoinRequest();
    if (secret) gameService.connect(secret);
    const ask = discord.takeJoinAsk();
    if (ask) discord.respondJoinAsk(ask.userId, true);
    const invite = discord.takeInvite();
    if (invite) discord.acceptInvite(invite.userId); // its secret arrives through takeJoinRequest
}
```
:::

To invite friends from your own menu:

::: tabs
== Luau
```luau
for _, friend in discord.getFriends() do
    if friend.status ~= "offline" then
        addInviteButton(friend.displayName, function()
            local sent, reason = discord.sendInvite(friend.id, "Join my match!")
            if not sent then print(reason) end
        end)
    end
end
```

== Python
```python
from neolove import *

for friend in discord.getFriends():
    if friend.status != "offline":
        def invite(friend_id=friend.id):
            sent, reason = discord.sendInvite(friend_id, "Join my match!")
            if not sent:
                print(reason)
        add_invite_button(friend.displayName, invite)
```

== C#
```csharp
foreach (var friend in game.Discord.GetFriends())
{
    if (friend.Status == "offline") continue;
    AddInviteButton(friend.DisplayName, () =>
    {
        var (sent, reason) = game.Discord.SendInvite(friend.Id, "Join my match!");
        if (!sent) game.Print(reason);
    });
}
```

== JavaScript
```javascript
for (const friend of discord.getFriends()) {
    if (friend.status === "offline") continue;
    addInviteButton(friend.displayName, () => {
        const [sent, reason] = discord.sendInvite(friend.id, "Join my match!");
        if (!sent) console.log(reason);
    });
}
```

== TypeScript
```typescript
for (const friend of discord.getFriends()) {
    if (friend.status === "offline") continue;
    addInviteButton(friend.displayName, () => {
        const [sent, reason] = discord.sendInvite(friend.id, "Join my match!");
        if (!sent) console.log(reason);
    });
}
```
:::

**Signing in (Social SDK).** Rich Presence and Discord's own Join and Invite buttons
work through the Discord app without signing in. The friend list and
`discord.sendInvite()` need sign-in. `discord.signIn()` asks the player to authorize
your game in Discord, or in the browser if the app is not installed. NeoLOVE then
saves a refresh token in the game's save folder (`.neolove/discord/`, readable
only by the player on Linux and macOS) and signs in silently on later launches.
In the Developer Portal, under **OAuth2**, add the redirect
`http://127.0.0.1/callback` and turn on **Public Client**. NeoLOVE uses the PKCE
flow, so no client secret is shipped with the game.

- `discord.init(applicationId?)` returns `true, nil` or `false, reason`. Without
  an argument it reads `discord_appid.txt` in the project directory.
- `discord.getBackend()` returns `"social"`, `"game"` or `nil`.
- `discord.signIn()` starts sign-in and returns `true, nil` or `false, reason`.
  Watch `discord.getStatus()`: it is `"signingIn"` while the player decides and
  `"ready"` once signed in. A refusal or failure is reported by `discord.getLastError()`.
  The Game SDK has no sign-in and returns `false`.
- `discord.isSignedIn()` returns `true` once the player's profile is available.
  `discord.signOut()` forgets the saved sign-in.
- `discord.getUser()` returns `{ id, username, displayName, globalName, avatarUrl,
  discriminator, provisional }` or `nil`. With the Social SDK this needs sign-in.
  `displayName` is the player's chosen name, falling back to their username.
  `avatarUrl` points at Discord's CDN and gives the default avatar when none is set.
  The Game SDK reports the username as `displayName`.
- `discord.getAppUser()` returns the same fields for the account logged in to the running
  Discord app, without sign-in. It returns `nil` until Discord answers, so keep polling it.
- `discord.setActivity(activity)` updates Rich Presence and returns `true, nil` or
  `false, reason`. `discord.clearActivity()` removes it. Text fields must be under
  128 bytes. Timestamps are Unix seconds; `discord.now()` returns the current one.
  Discord reports a rejected update later through `discord.getLastError()`.
  `matchSecret`, `spectateSecret` and `instance` exist only in the Game SDK.
- `discord.takeJoinRequest()` returns the next join secret the player accepted,
  from Discord's Join button or an accepted invite, or `nil`.
  `discord.takeSpectateRequest()` does the same for spectating (Game SDK only).
- `discord.takeJoinAsk()` returns `{ type, userId, username, displayName }` when
  another player asks to join. Answer with `discord.respondJoinAsk(userId, accept)`.
- `discord.takeInvite()` returns invitations the player received. Accept one with
  `discord.acceptInvite(userId)`.
- `discord.sendInvite(userId, message?)` invites a player to your party. Set an activity
  with `partyId` and `joinSecret` first; the secret is what the other player receives.
  It returns `true, nil` once the request is handed to Discord, or `false, reason`.
  If Discord later refuses it, `discord.getLastError()` says why. With the Social SDK
  this needs sign-in. Discord delivers the invite as a direct message, so the two players
  must be friends, both be online in the game, or share a server and have messaged before.
- `discord.getFriends()` returns a list of friends with the `getUser()` fields plus
  `status` (`"online"`, `"idle"`, `"dnd"` or `"offline"`) and `playing`, which is `true`
  when they are in this game. It is empty before sign-in. Call it when you open a friend
  list, not every frame.
- `discord.askToJoin(userId)` asks to join another player's party (Social SDK, signed in).
  They receive it through `discord.takeJoinAsk()`.
- `discord.registerCommand(command)` or `discord.registerSteam(appId)` tells Discord
  how to launch the game when a player joins while it is closed. With the Social
  SDK, an empty command registers the running executable.
- `discord.isOverlayActive()` reports the Game SDK overlay state. While it is
  open, NeoLOVE releases a locked mouse.
- `discord.shutdown()` disconnects. NeoLOVE also disconnects when the game exits.
  If Discord closes while the Game SDK is in use, call `discord.init()` again later.

Callbacks run during NeoLOVE's frame update, so each `take*` call is safe to poll
from your update function. On web and mobile, `discord.init()` returns `false` and
the other functions do nothing.
