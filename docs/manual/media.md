<!-- page: media | Microphone and Camera API -->
# Microphone and Camera API

Globals: `media`, `microphone` (`media.microphone` is the same table)

NeoLOVE never opens a microphone/camera or displays a permission prompt merely
because the module exists. Device enumeration and permission-status reads do
not open hardware. Only an explicit `media.requestAccess(...)`,
`microphone.requestAccess(...)`, or `microphone.requestDevice(...)` call
requests capture permission and starts devices. Make that call in response to a
clear user action, explain what will be captured, retain the returned stream
only as long as needed, and stop it when the feature ends.

All discovery/access callbacks are asynchronous and are delivered at the start
of a later engine frame. Submission returns a request id, never a stream
directly. Callback errors in game code are logged and do not make the request
callback run again.

## Devices, permissions, and support

**Shared API contract (Luau type notation):**

```luau
export type MediaPermissionStatus = "prompt" | "granted" | "denied" | "unavailable"
export type MediaDeviceKind = "microphone" | "camera"
export type MediaEnumerationKind = MediaDeviceKind | "all" | "both"

export type MediaDevice = {
    id: string,
    kind: MediaDeviceKind,
    label: string,
    isDefault: boolean,
}

export type MediaDeviceResult = {
    ok: boolean,
    devices: { MediaDevice }?,
    code: string?,
    error: string?,
}
```

Device ids are opaque selections for a later constraint's `deviceId`; do not
parse, persist as identity, or expose them unnecessarily. They can change after
reboot, reconnect, browser permission changes, or site-data clearing. Browser
labels/ids may be blank, generic, or anonymized until permission is granted.

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `media.enumerateDevices(callback)` / `media.enumerateDevices(kind, callback)` | Optional `"microphone"`, `"camera"`, `"all"`, or `"both"` filter; callback receives `MediaDeviceResult`. Omitted kind means both. | Monotonically increasing request-id number. | Enumerates asynchronously without opening a device. Success has `ok = true` and a `devices` array, which can legitimately be empty. Failure has `ok = false`, `code`, and `error`. When both kinds are requested, native enumeration succeeds with devices from the working kind if the other kind failed; it fails only when no devices were returned and at least one enumeration failed. Runtime compatibility spellings `mic`/`audio`/`audioinput` and `video`/`videoinput` are accepted, but canonical code should use the declared names. Invalid call shapes/kinds raise synchronously and do not schedule a callback. |
| `media.getPermissionStatus(kind)` | Exactly `"microphone"` or `"camera"`. | `"prompt"`, `"granted"`, `"denied"`, or `"unavailable"`. | Read-only snapshot; never prompts. `prompt` means access has not produced a known decision, not a guarantee the next request will show UI. `unavailable` means the backend/policy cannot request that kind. `"all"`/`"both"` and unknown kinds raise. Browser Permissions API updates can arrive asynchronously, so a later call can differ. |
| `media.permissions()` | None. | New `{ microphone = status, camera = status }` table. | Snapshot equivalent to two permission reads. Mutating it does not change permission state. A failed combined audio+video request does not mark both denied when the runtime cannot know which permission failed; query each status or request separately when the distinction matters. |
| `media.isSupported(kind)` | One device/enumeration kind. | `boolean`. | Reports backend capability, **not** attached hardware, current permission, or whether a requested format will work. `all`/`both` is true only when the backend supports both categories. Linux, Windows, and macOS can return true with no device connected. Web requires a secure context and `getUserMedia`; Android and native platforms without a capture backend return false. Invalid kinds raise. |

::: tabs
== Luau
```luau
local statuses = media.permissions()
print("microphone", statuses.microphone, "camera", statuses.camera)

media.enumerateDevices("camera", function(result)
    if not result.ok then
        print("camera discovery failed", result.code, result.error)
        return
    end
    for _, device in ipairs(result.devices or {}) do
        print(device.id, device.label, device.isDefault)
    end
end)
```

== Python
```python
import math
import neolove as neo
from neolove import *

statuses = media.permissions()
print("microphone", statuses.microphone, "camera", statuses.camera)
def onEvent1(result):
    if bool(not (bool(result.ok))):
        print("camera discovery failed", result.code, result.error)
        return
    for device in (result.devices or {}):
        print(device.id, device.label, device.isDefault)
media.enumerateDevices("camera", onEvent1)
```

== C#
```csharp
dynamic statuses = media.permissions();
print("microphone", statuses.microphone, "camera", statuses.camera);
media.enumerateDevices("camera", (Action<dynamic>)((result) => {
    if (Engine.Truth(!(Engine.Truth(result.ok)))) {
        print("camera discovery failed", result.code, result.error);
        return;
    }
    foreach (dynamic device in (Engine.Truth(result.devices) ? result.devices : Engine.Table())) {
        print(device.id, device.label, device.isDefault);
    }
}));
```

== JavaScript
```javascript
let statuses = media.permissions();
print("microphone", statuses.microphone, "camera", statuses.camera);
media.enumerateDevices("camera", (result) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("camera discovery failed", result.code, result.error);
        return;
    }
    for (const device of (neolove.truth(result.devices) ? result.devices : {})) {
        print(device.id, device.label, device.isDefault);
    }
});
```

== TypeScript
```typescript
let statuses = media.permissions();
print("microphone", statuses.microphone, "camera", statuses.camera);
media.enumerateDevices("camera", (result: any) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("camera discovery failed", result.code, result.error);
        return;
    }
    for (const device of (neolove.truth(result.devices) ? result.devices : {})) {
        print(device.id, device.label, device.isDefault);
    }
});
```
:::

## Focused `microphone` library

The focused library exposes the common list → choose → request flow without a
mixed audio/video options table. `microphone` and `media.microphone` refer to
the same object and use the same asynchronous backend, request ids, streams,
permission rules, and errors as `media`. Listing devices never opens a
microphone or prompts for permission.

**Shared API contract (Luau type notation):**

```luau
export type MicrophoneModule = {
    listDevices: (callback: (MediaDeviceResult) -> ()) -> number,
    enumerateDevices: (callback: (MediaDeviceResult) -> ()) -> number,
    requestAccess: (((MediaAccessResult) -> ()) -> number)
        & ((MediaAudioConstraints, (MediaAccessResult) -> ()) -> number)
        & ((string, (MediaAccessResult) -> ()) -> number),
    requestDevice: (deviceId: string, callback: (MediaAccessResult) -> ()) -> number,
    cancelRequest: (requestId: number) -> boolean,
    getPermissionStatus: () -> MediaPermissionStatus,
    isSupported: () -> boolean,
}
```

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `microphone.listDevices(callback)` (`enumerateDevices` alias) | Callback receiving `MediaDeviceResult`. | Monotonically increasing request-id number. | Enumerates only microphone devices. A successful result can contain an empty `devices` array. Device ids and labels have the privacy/lifetime caveats above. Invalid callback types raise synchronously. |
| `microphone.requestAccess(callback)` | Access-result callback. | Request-id number. | Requests the default microphone with backend defaults. It is asynchronous and may display a permission prompt. |
| `microphone.requestAccess(constraints, callback)` | `MediaAudioConstraints` table and result callback. | Request-id number. | Requests one microphone with the supplied device/rate/channel/processing preferences. Actual negotiated format can differ; inspect `stream:getAudioFormat()`. Invalid constraints raise before a request is queued. |
| `microphone.requestAccess(deviceId, callback)` | Opaque enumeration id and result callback. | Request-id number. | Shorthand for `{ deviceId = deviceId }`. A stale/unknown id completes with `device_unavailable`; an empty id selects the default. |
| `microphone.requestDevice(deviceId, callback)` | Opaque enumeration id and result callback. | Request-id number. | Explicitly named alias of the string overload above, useful after a device picker. It does not validate that the id is still attached until asynchronous startup. |
| `microphone.cancelRequest(requestId)` | Pending enumeration/access request id. | `boolean`. | Same cancellation function as `media.cancelRequest`; `true` means this call first cancelled a pending request. The callback still runs once with code `cancelled`. |
| `microphone.getPermissionStatus()` | None. | `MediaPermissionStatus`. | Read-only microphone permission snapshot; never prompts. |
| `microphone.isSupported()` | None. | `boolean`. | Reports backend microphone capability, not whether a device is attached or permission is granted. |

::: tabs
== Luau
```luau
local microphoneStream: MediaStream? = nil

microphone.listDevices(function(result)
    if not result.ok then
        print("Microphone discovery failed", result.code, result.error)
        return
    end

    local devices = result.devices or {}
    for index, device in ipairs(devices) do
        print(index, device.label, device.id, device.isDefault)
    end
    if #devices == 0 then
        print("No microphone is attached")
        return
    end

    -- In a real settings screen, pass the id chosen by the user.
    microphone.requestDevice(devices[1].id, function(access)
        if access.ok then
            microphoneStream = access.stream
            local format = microphoneStream:getAudioFormat()
            if format then
                print("Using microphone", devices[1].label, format.sampleRate, format.channels)
            end
        else
            print("Microphone could not start", access.code, access.error)
        end
    end)
end)

-- When voice mode ends:
-- if microphoneStream then microphoneStream:stop(); microphoneStream = nil end
```

== Python
```python
import math
import neolove as neo
from neolove import *

microphoneStream = None
def onEvent1(result):
    if bool(not (bool(result.ok))):
        print("Microphone discovery failed", result.code, result.error)
        return
    devices = (result.devices or {})
    index = 0
    for device in devices:
        index += 1
        print(index, device.label, device.id, device.isDefault)
    if bool((len(devices) == 0)):
        print("No microphone is attached")
        return
    def onEvent2(access):
        global microphoneStream
        if bool(access.ok):
            microphoneStream = access.stream
            format = microphoneStream.getAudioFormat()
            if bool(format):
                print("Using microphone", devices[1].label, format.sampleRate, format.channels)

        else:
            print("Microphone could not start", access.code, access.error)
    microphone.requestDevice(devices[1].id, onEvent2)
microphone.listDevices(onEvent1)
```

== C#
```csharp
dynamic microphoneStream = null;
microphone.listDevices((Action<dynamic>)((result) => {
    if (Engine.Truth(!(Engine.Truth(result.ok)))) {
        print("Microphone discovery failed", result.code, result.error);
        return;
    }
    dynamic devices = (Engine.Truth(result.devices) ? result.devices : Engine.Table());
    int index = 0;
    foreach (dynamic device in devices) {
        index += 1;
        print(index, device.label, device.id, device.isDefault);
    }
    if (Engine.Truth((Engine.Length(devices) == 0))) {
        print("No microphone is attached");
        return;
    }
    microphone.requestDevice(devices[1].id, (Action<dynamic>)((access) => {
    if (Engine.Truth(access.ok)) {
        microphoneStream = access.stream;
        dynamic format = microphoneStream.getAudioFormat();
        if (Engine.Truth(format)) {
            print("Using microphone", devices[1].label, format.sampleRate, format.channels);
        }
    }
    else {
        print("Microphone could not start", access.code, access.error);
    }
}));
}));
```

== JavaScript
```javascript
let microphoneStream = null;
microphone.listDevices((result) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("Microphone discovery failed", result.code, result.error);
        return;
    }
    let devices = (neolove.truth(result.devices) ? result.devices : {});
    let index = 0;
    for (const device of devices) {
        index += 1;
        print(index, device.label, device.id, device.isDefault);
    }
    if (neolove.truth((neolove.length(devices) == 0))) {
        print("No microphone is attached");
        return;
    }
    microphone.requestDevice(devices[1].id, (access) => {
    if (neolove.truth(access.ok)) {
        microphoneStream = access.stream;
        let format = microphoneStream.getAudioFormat();
        if (neolove.truth(format)) {
            print("Using microphone", devices[1].label, format.sampleRate, format.channels);
        }
    }
    else {
        print("Microphone could not start", access.code, access.error);
    }
});
});
```

== TypeScript
```typescript
let microphoneStream: any = null;
microphone.listDevices((result: any) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("Microphone discovery failed", result.code, result.error);
        return;
    }
    let devices = (neolove.truth(result.devices) ? result.devices : {});
    let index = 0;
    for (const device of devices) {
        index += 1;
        print(index, device.label, device.id, device.isDefault);
    }
    if (neolove.truth((neolove.length(devices) == 0))) {
        print("No microphone is attached");
        return;
    }
    microphone.requestDevice(devices[1].id, (access: any) => {
    if (neolove.truth(access.ok)) {
        microphoneStream = access.stream;
        let format = microphoneStream.getAudioFormat();
        if (neolove.truth(format)) {
            print("Using microphone", devices[1].label, format.sampleRate, format.channels);
        }
    }
    else {
        print("Microphone could not start", access.code, access.error);
    }
});
});
```
:::

## Requesting access

**Shared API contract (Luau type notation):**

```luau
export type MediaAudioConstraints = {
    deviceId: string?,
    sampleRate: number?,
    channels: number?,
    echoCancellation: boolean?,
    noiseSuppression: boolean?,
    autoGainControl: boolean?,
}

export type MediaVideoConstraints = {
    deviceId: string?,
    width: number?,
    height: number?,
    frameRate: number?,
    facingMode: ("user" | "environment" | "left" | "right")?,
}

export type MediaRequestOptions = {
    audio: (boolean | MediaAudioConstraints)?,
    video: (boolean | MediaVideoConstraints)?,
    microphone: (boolean | MediaAudioConstraints)?,
    camera: (boolean | MediaVideoConstraints)?,
}

export type MediaAccessResult = {
    ok: boolean,
    stream: MediaStream?,
    code: string?,
    error: string?,
}
```

`audio` and `video` are canonical; `microphone` and `camera` are fallback
aliases used only when their canonical key is nil. Thus `audio = false` disables
audio even if `microphone` also contains a table. `true` requests backend
defaults, `false`/nil disables that track, and a table requests it with
constraints. At least one track must be enabled.

| Constraint | Accepted values | Negotiation and edge cases |
| --- | --- | --- |
| `audio.deviceId` | Id from microphone enumeration, or a platform id string. | Selects that input. Empty/default ids choose the default. A stale/unknown exact id fails with `device_unavailable`. |
| `audio.sampleRate` | Whole number `8000..384000`. | Native selects the closest supported rate/config; web sends an ideal constraint and reports the AudioContext's actual rate. Read `stream:getAudioFormat()` rather than assuming the request was exact. |
| `audio.channels` | Whole number `1..32`. | Native selects the closest supported channel configuration; browser support varies. Samples are always returned interleaved at the negotiated count. |
| `echoCancellation`, `noiseSuppression`, `autoGainControl` | Optional booleans. | Passed to browser media constraints. The current desktop backend accepts but does not implement these software-processing hints. |
| `video.deviceId` | Camera enumeration id/platform id. | Selects the device; stale ids fail. Empty/default uses the first/default camera. |
| `video.width`, `video.height` | Whole numbers `1..16384`. | Desired dimensions. Desktop selects the closest decodable format; browser treats them as ideal. Actual frame dimensions can differ and can change, so inspect each frame. |
| `video.frameRate` | Whole number `1..240`. | Desired FPS, not a delivery guarantee. Slow game reads drop intermediate frames rather than building an unbounded queue. |
| `video.facingMode` | `user`, `environment`, `left`, or `right`. | Browser ideal-facing hint. The current desktop backend accepts but ignores it; choose a desktop `deviceId` instead. Values are case-sensitive and unknown values raise synchronously. |

All numeric constraints must be finite integers in range. Wrong types,
fractional/out-of-range values, a non-table options argument, a non-function
callback, or enabling neither track raises synchronously; no request id is
returned and no callback runs.

### `media.requestAccess(options, callback) -> number`

Validates the options, registers the callback, starts an asynchronous
all-or-nothing capture request, and returns its id. Success invokes the callback
once with `{ ok = true, stream = MediaStream }`. Failure invokes it once with
`{ ok = false, code = ..., error = ... }`. A combined request succeeds only
when both requested tracks open; if either fails, partially opened tracks are
stopped. Native startup times out after about 60 seconds rather than waiting
forever for a device/permission response.

Keep a strong reference to `result.stream`. Dropping the last Luau stream
handle stops its devices automatically; saving only a frame image does not keep
capture alive.

### `media.cancelRequest(requestId) -> boolean`

Returns `true` only when this call first marks a still-pending enumeration or
access request cancelled. It returns `false` for an unknown, already completed,
or already cancelled id. A successful cancellation still invokes the original
callback exactly once on a later frame with `ok = false`, `code = "cancelled"`;
any stream that races to completion is immediately stopped. Cancellation
cannot retract a permission choice the user already made at the OS/browser
prompt.

### Result error codes

Every asynchronous failure includes a human-readable `error`; branch on the
stable `code` and show/log the message. Backends may add codes in future.

| Code | Meaning and likely recovery |
| --- | --- |
| `cancelled` | The matching pending request was cancelled. Usually no user-facing error is needed. |
| `permission_denied` | User, OS privacy settings, browser policy, insecure/security policy, or a permission timeout denied capture. Explain how to re-enable permission; do not immediately reprompt in a loop. |
| `device_unavailable` | No matching/default device exists, or a selected id went stale. Re-enumerate and let the user choose another device. |
| `device_busy` | Another application/session owns the device or it could not be read. Offer retry after the other use ends. |
| `constraints_unsatisfied` | Browser could not satisfy a requested constraint. Relax dimensions/rate/channels or request defaults. |
| `unsupported_format` | Native microphone hardware exposed a sample format this build cannot convert. Choose another device/config. |
| `unsupported` | Capture API/backend/context is unavailable (including current Android builds and insecure web capture). Hide/disable the feature or direct web users to HTTPS/localhost. |
| `invalid_options` | Backend rejected encoded options. Most invalid Luau options instead raise synchronously before submission. |
| `capture_failed` | Generic startup/runtime worker, decode, timeout, or browser failure not covered above. The accompanying message is diagnostic. |

## Stream methods and capture formats

**Shared API contract (Luau type notation):**

```luau
export type MediaAudioFormat = { sampleRate: number, channels: number }
export type MediaVideoFormat = { width: number, height: number, frameRate: number }

export type MediaAudioSamples = MediaAudioFormat & {
    frameCount: number,
    droppedSamples: number,
    peak: number,
    rms: number,
    format: "f32le",
    samples: { number },
}

export type MediaAudioBytes = MediaAudioFormat & {
    frameCount: number,
    droppedSamples: number,
    peak: number,
    rms: number,
    format: "f32le",
    data: string,
}

export type MediaVideoFrame = {
    image: ImageHandle,
    width: number,
    height: number,
    timestamp: number,
    droppedFrames: number,
}
```

| Method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `stream:stop()` | None. | `()` | Idempotently stops all tracks, clears buffered audio/video, releases device/backend nodes, and wipes the stream's privacy-sensitive live camera image (including retained clones) to one transparent pixel. The image handle remains safely renderable while a preview is removed. The stream remains queryable for state, formats, and its last runtime error, but read methods raise `media stream is stopped`. Always stop promptly when leaving voice/camera mode. |
| `stream:isActive()` | None. | `boolean`. | True while the backend has at least one live track and no stop/runtime-failure flag. A cable disconnect, browser track end, runtime capture error, explicit stop, or `stopAll` makes it false. |
| `stream:hasAudio()` | None. | `boolean`. | Reports whether the negotiated stream was created with an audio track. It remains a format/capability fact after stop; it is not active-state. |
| `stream:hasVideo()` | None. | `boolean`. | Same rule for the video track. |
| `stream:getAudioFormat()` | None. | New `{ sampleRate, channels }`, or `nil` without audio. | Actual negotiated values. Browser processing can update internal capture details, but returned chunks also carry their exact format. Mutating the table has no effect. |
| `stream:getVideoFormat()` | None. | New `{ width, height, frameRate }`, or `nil` without video. | Initial negotiated/settings values; web width/height/FPS can be `0` before metadata is ready. Each returned frame is authoritative if the camera changes resolution. |
| `stream:readAudio(maxFrames?)` | Optional whole frame limit, default `1024`, valid `1..16384`. | `MediaAudioSamples`, or `nil` when no complete frame is buffered. | Consumes oldest buffered complete channel frames. Raises if the stream has no microphone track, has stopped, or the limit is invalid. `samples` is 1-based, interleaved floating-point PCM (frame 1 channel 1, frame 1 channel 2, ...), normally `-1..1`. |
| `stream:readAudioBytes(maxFrames?)` | Same frame limit. | `MediaAudioBytes`, or `nil`. | Consumes from the **same FIFO** as `readAudio`; choose one representation per consumer. Raises without a microphone track, after stop, or for an invalid limit. `data` is a binary-safe Luau string of interleaved IEEE-754 32-bit little-endian floats. Its byte length is `frameCount * channels * 4`. Use this form for compact network/storage conversion. |
| `stream:readVideoFrame()` | None. | New frame record, or `nil` when no newer frame is available. | Consumes the newest available camera frame; intermediate frames are intentionally replaced/dropped. Raises if there is no camera track, the stream has stopped, or a frame cannot be copied/decoded. Updating the frame image is CPU/GPU revision-aware; do not call `image:upload()`. |
| `stream:getLastError()` | None. | Runtime error/track-ended message string, or `nil`. | Startup failures arrive through `MediaAccessResult`, not here. This reports an error after a previously successful stream; it may remain readable after activity ends. A normal explicit stop need not set an error. |

Audio capture retains at most approximately five seconds. If the game does not
read quickly enough, oldest interleaved samples are discarded.
`peak` and `rms` are native-computed linear amplitude meters over all channel samples in the returned chunk. Both read formats include them; an empty buffer still returns nil.

`droppedSamples` reports the number of individual channel samples discarded
since the previous successful audio read (divide by `channels` for dropped
frames); it resets when a non-empty chunk is returned. `frameCount` is the
number of complete multi-channel frames actually returned, never the raw sample
array length.

Camera capture retains only its newest unread frame. `droppedFrames` reports
frames overwritten since the previous successful frame read. `timestamp` is a
monotonic seconds value useful for ordering within that stream/session, but its
origin differs by backend and must not be compared across machines/streams.

::: warning Live camera image
Each stream owns exactly one mutable camera `ImageHandle`. Every successful
`readVideoFrame()` updates that same image's pixels, dimensions, and renderer
revision. A previously retained `oldFrame.image` therefore shows the **newest
read frame**, not a snapshot. This avoids allocating a texture every frame and
lets a `Sprite2D` keep the first image handle. Copy/export pixels before the next
read when a snapshot is required. The live handle has no export destination of
its own: copy its pixels into an `assets.newImage(...)` handle, then export that
copy. Do not unload this live image while its
stream is active. Stopping the stream wipes the image and every retained clone
to one transparent pixel so captured pixels are not kept implicitly; explicitly
copy a frame first when the application has informed consent to retain it.
:::

### `media.stopAll() -> number`

Stops every still-referenced active media stream and backend capture session,
returning how many tracked streams were active immediately before stopping.
Repeated calls normally return `0`. It does not cancel pending access/device
requests; cancel those ids separately. Runtime shutdown/module teardown stops
pending work and active streams, and the web build also stops tracks on page
hide/unload.

### `media._poll() -> ()`

Drains device/access completions and invokes callbacks. The engine calls it at
the start of each update. Manual calls return nothing but can re-enter user code
and change callback ordering, so `_poll` is engine-managed.

## Camera preview example

Request access from a button/click handler on web. The stream and component are
retained outside the callback; the same sprite image then updates without
allocation on each successful read.

::: tabs
== Luau
```luau
local cameraStream: MediaStream? = nil
local previewSprite: Sprite2D? = nil

local function startCamera()
    if not media.isSupported("camera") then
        print("Camera capture is unavailable")
        return
    end

    media.requestAccess({
        video = { width = 640, height = 480, frameRate = 30, facingMode = "user" },
    }, function(result)
        if not result.ok then
            print("Camera failed", result.code, result.error)
            return
        end
        cameraStream = result.stream -- retain it or capture stops
    end)
end

local previewEntity = ecs.newEntity("Camera preview", ecs.root, 32, 32)
previewEntity.size_x, previewEntity.size_y = 320, 240
previewSprite = previewEntity:AddComponent(core.Sprite2D)

function update(dt)
    if cameraStream and cameraStream:isActive() then
        local frame = cameraStream:readVideoFrame()
        if frame then
            previewSprite.image = frame.image -- same live handle after first frame
            previewEntity.size_y = previewEntity.size_x * frame.height / frame.width
        end
    end
end

-- Wire this to a visible opt-in button:
-- permissionButton.onClick = function() startCamera() end
-- On leaving the camera mode: cameraStream:stop(); cameraStream = nil
```

== Python
```python
import math
import neolove as neo
from neolove import *

cameraStream = None
previewSprite = None
def startCamera():
    if bool(not (bool(media.isSupported("camera")))):
        print("Camera capture is unavailable")
        return
    def onEvent1(result):
        global cameraStream
        if bool(not (bool(result.ok))):
            print("Camera failed", result.code, result.error)
            return
        cameraStream = result.stream
    media.requestAccess({"video": {"width": 640, "height": 480, "frameRate": 30, "facingMode": "user"}}, onEvent1)
previewEntity = ecs.newEntity("Camera preview", ecs.root, 32, 32)
previewEntity.size_x, previewEntity.size_y = 320, 240
previewSprite = previewEntity.AddComponent(core.Sprite2D)
def update(dt):
    if bool((cameraStream and cameraStream.isActive())):
        frame = cameraStream.readVideoFrame()
        if bool(frame):
            previewSprite.image = frame.image
            previewEntity.size_y = ((previewEntity.size_x * frame.height) / frame.width)
```

== C#
```csharp
dynamic cameraStream = null;
dynamic previewSprite = null;
void startCamera() {
    if (Engine.Truth(!(Engine.Truth(media.isSupported("camera"))))) {
        print("Camera capture is unavailable");
        return;
    }
    media.requestAccess(Engine.Table(("video", Engine.Table(("width", 640), ("height", 480), ("frameRate", 30), ("facingMode", "user")))), (Action<dynamic>)((result) => {
    if (Engine.Truth(!(Engine.Truth(result.ok)))) {
        print("Camera failed", result.code, result.error);
        return;
    }
    cameraStream = result.stream;
}));
}
dynamic previewEntity = ecs.newEntity("Camera preview", ecs.root, 32, 32);
(previewEntity.size_x, previewEntity.size_y) = (320, 240);
previewSprite = previewEntity.AddComponent(core.Sprite2D);
void update(dynamic dt) {
    if (Engine.Truth((Engine.Truth(cameraStream) ? cameraStream.isActive() : cameraStream))) {
        dynamic frame = cameraStream.readVideoFrame();
        if (Engine.Truth(frame)) {
            previewSprite.image = frame.image;
            previewEntity.size_y = ((previewEntity.size_x * frame.height) / frame.width);
        }
    }
}
```

== JavaScript
```javascript
let cameraStream = null;
let previewSprite = null;
function startCamera() {
    if (neolove.truth(!(neolove.truth(media.isSupported("camera"))))) {
        print("Camera capture is unavailable");
        return;
    }
    media.requestAccess({"video": {"width": 640, "height": 480, "frameRate": 30, "facingMode": "user"}}, (result) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("Camera failed", result.code, result.error);
        return;
    }
    cameraStream = result.stream;
});
}
let previewEntity = ecs.newEntity("Camera preview", ecs.root, 32, 32);
[previewEntity.size_x, previewEntity.size_y] = [320, 240];
previewSprite = previewEntity.AddComponent(core.Sprite2D);
function update(dt) {
    if (neolove.truth((neolove.truth(cameraStream) ? cameraStream.isActive() : cameraStream))) {
        let frame = cameraStream.readVideoFrame();
        if (neolove.truth(frame)) {
            previewSprite.image = frame.image;
            previewEntity.size_y = ((previewEntity.size_x * frame.height) / frame.width);
        }
    }
}
```

== TypeScript
```typescript
let cameraStream: any = null;
let previewSprite: any = null;
function startCamera() {
    if (neolove.truth(!(neolove.truth(media.isSupported("camera"))))) {
        print("Camera capture is unavailable");
        return;
    }
    media.requestAccess({"video": {"width": 640, "height": 480, "frameRate": 30, "facingMode": "user"}}, (result: any) => {
    if (neolove.truth(!(neolove.truth(result.ok)))) {
        print("Camera failed", result.code, result.error);
        return;
    }
    cameraStream = result.stream;
});
}
let previewEntity = ecs.newEntity("Camera preview", ecs.root, 32, 32);
[previewEntity.size_x, previewEntity.size_y] = [320, 240];
previewSprite = previewEntity.AddComponent(core.Sprite2D);
function update(dt: number) {
    if (neolove.truth((neolove.truth(cameraStream) ? cameraStream.isActive() : cameraStream))) {
        let frame = cameraStream.readVideoFrame();
        if (neolove.truth(frame)) {
            previewSprite.image = frame.image;
            previewEntity.size_y = ((previewEntity.size_x * frame.height) / frame.width);
        }
    }
}
```
:::

## Proximity-voice transport example

`readAudioBytes` supplies capture PCM; it does not provide a codec, jitter
buffer, echo mixer, encryption, or networking. This compact example sends
20-ms-ish PCM packets through a class-service client. A production game should
add an audio codec, sequence/timestamps, authentication/moderation, jitter
buffering, resampling, packet-loss handling, and bandwidth/rate limits.

::: tabs
== Luau
```luau
local voiceStream: MediaStream? = nil

local function startVoiceAfterUserConsent()
    media.requestAccess({
        audio = {
            sampleRate = 48_000,
            channels = 1,
            echoCancellation = true,
            noiseSuppression = true,
        },
    }, function(result)
        if result.ok then
            voiceStream = result.stream
        else
            print("Voice unavailable", result.code, result.error)
        end
    end)
end

local function sendVoice(networkClient, player)
    if not voiceStream or not voiceStream:isActive() then return end
    local format = voiceStream:getAudioFormat()
    if not format then return end

    local framesPerPacket = math.max(1, math.floor(format.sampleRate * 0.02))
    local chunk = voiceStream:readAudioBytes(framesPerPacket)
    if not chunk then return end
    local x, y = player:GetWorldPosition()
    networkClient:emit("voice", {
        sampleRate = chunk.sampleRate,
        channels = chunk.channels,
        frameCount = chunk.frameCount,
        pcm = buffer.fromstring(chunk.data),
        x = x,
        y = y,
    })
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

voiceStream = None
def startVoiceAfterUserConsent():
    def onEvent1(result):
        global voiceStream
        if bool(result.ok):
            voiceStream = result.stream

        else:
            print("Voice unavailable", result.code, result.error)
    media.requestAccess({"audio": {"sampleRate": 48000, "channels": 1, "echoCancellation": True, "noiseSuppression": True}}, onEvent1)
def sendVoice(networkClient, player):
    if bool((not (bool(voiceStream)) or not (bool(voiceStream.isActive())))):
        return
    format = voiceStream.getAudioFormat()
    if bool(not (bool(format))):
        return
    framesPerPacket = max(1, math.floor((format.sampleRate * 0.02)))
    chunk = voiceStream.readAudioBytes(framesPerPacket)
    if bool(not (bool(chunk))):
        return
    x, y = player.GetWorldPosition()
    networkClient.emit("voice", {"sampleRate": chunk.sampleRate, "channels": chunk.channels, "frameCount": chunk.frameCount, "pcm": neo.buffer.fromstring(chunk.data), "x": x, "y": y})
```

== C#
```csharp
dynamic voiceStream = null;
void startVoiceAfterUserConsent() {
    media.requestAccess(Engine.Table(("audio", Engine.Table(("sampleRate", 48000), ("channels", 1), ("echoCancellation", true), ("noiseSuppression", true)))), (Action<dynamic>)((result) => {
    if (Engine.Truth(result.ok)) {
        voiceStream = result.stream;
    }
    else {
        print("Voice unavailable", result.code, result.error);
    }
}));
}
void sendVoice(dynamic networkClient, dynamic player) {
    if (Engine.Truth((Engine.Truth(!(Engine.Truth(voiceStream))) ? !(Engine.Truth(voiceStream)) : !(Engine.Truth(voiceStream.isActive()))))) {
        return;
    }
    dynamic format = voiceStream.getAudioFormat();
    if (Engine.Truth(!(Engine.Truth(format)))) {
        return;
    }
    dynamic framesPerPacket = Math.Max(1, Math.Floor((format.sampleRate * 0.02)));
    dynamic chunk = voiceStream.readAudioBytes(framesPerPacket);
    if (Engine.Truth(!(Engine.Truth(chunk)))) {
        return;
    }
    object[] values2 = player.GetWorldPosition();
    dynamic x = values2[0];
    dynamic y = values2[1];
    networkClient.emit("voice", Engine.Table(("sampleRate", chunk.sampleRate), ("channels", chunk.channels), ("frameCount", chunk.frameCount), ("pcm", Engine.Global("buffer").fromstring(chunk.data)), ("x", x), ("y", y)));
}
```

== JavaScript
```javascript
let voiceStream = null;
function startVoiceAfterUserConsent() {
    media.requestAccess({"audio": {"sampleRate": 48000, "channels": 1, "echoCancellation": true, "noiseSuppression": true}}, (result) => {
    if (neolove.truth(result.ok)) {
        voiceStream = result.stream;
    }
    else {
        print("Voice unavailable", result.code, result.error);
    }
});
}
function sendVoice(networkClient, player) {
    if (neolove.truth((neolove.truth(!(neolove.truth(voiceStream))) ? !(neolove.truth(voiceStream)) : !(neolove.truth(voiceStream.isActive()))))) {
        return;
    }
    let format = voiceStream.getAudioFormat();
    if (neolove.truth(!(neolove.truth(format)))) {
        return;
    }
    let framesPerPacket = Math.max(1, Math.floor((format.sampleRate * 0.02)));
    let chunk = voiceStream.readAudioBytes(framesPerPacket);
    if (neolove.truth(!(neolove.truth(chunk)))) {
        return;
    }
    let [x, y] = player.GetWorldPosition();
    networkClient.emit("voice", {"sampleRate": chunk.sampleRate, "channels": chunk.channels, "frameCount": chunk.frameCount, "pcm": neolove.buffer.fromstring(chunk.data), "x": x, "y": y});
}
```

== TypeScript
```typescript
let voiceStream: any = null;
function startVoiceAfterUserConsent() {
    media.requestAccess({"audio": {"sampleRate": 48000, "channels": 1, "echoCancellation": true, "noiseSuppression": true}}, (result: any) => {
    if (neolove.truth(result.ok)) {
        voiceStream = result.stream;
    }
    else {
        print("Voice unavailable", result.code, result.error);
    }
});
}
function sendVoice(networkClient: any, player: any) {
    if (neolove.truth((neolove.truth(!(neolove.truth(voiceStream))) ? !(neolove.truth(voiceStream)) : !(neolove.truth(voiceStream.isActive()))))) {
        return;
    }
    let format = voiceStream.getAudioFormat();
    if (neolove.truth(!(neolove.truth(format)))) {
        return;
    }
    let framesPerPacket = Math.max(1, Math.floor((format.sampleRate * 0.02)));
    let chunk = voiceStream.readAudioBytes(framesPerPacket);
    if (neolove.truth(!(neolove.truth(chunk)))) {
        return;
    }
    let [x, y] = player.GetWorldPosition();
    networkClient.emit("voice", {"sampleRate": chunk.sampleRate, "channels": chunk.channels, "frameCount": chunk.frameCount, "pcm": neolove.buffer.fromstring(chunk.data), "x": x, "y": y});
}
```
:::

A minimal receiver can turn one packet into a generated sound and place it in
world space. This is intentionally simple and allocates per packet; a real
voice player should reuse buffers and queue decoded frames smoothly.

::: tabs
== Luau
```luau
networkClient:on("voice", function(packet)
    local sampleCount = packet.frameCount * packet.channels
    local sound = assets.newSound(packet.sampleRate, packet.channels, sampleCount)
    for index = 0, sampleCount - 1 do
        sound:setSample(index, buffer.readf32(packet.pcm, index * 4))
    end
    sound:upload()
    audio.playSpatial(sound, packet.x, packet.y, false, 1)
end)
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(packet):
    sampleCount = (packet.frameCount * packet.channels)
    sound = assets.newSound(packet.sampleRate, packet.channels, sampleCount)
    for index in range(0, (sampleCount - 1) + 1, 1):
        sound.setSample(index, neo.buffer.readf32(packet.pcm, (index * 4)))
    sound.upload()
    audio.playSpatial(sound, packet.x, packet.y, False, 1)
networkClient.on("voice", onEvent1)
```

== C#
```csharp
networkClient.on("voice", (Action<dynamic>)((packet) => {
    dynamic sampleCount = (packet.frameCount * packet.channels);
    dynamic sound = assets.newSound(packet.sampleRate, packet.channels, sampleCount);
    for (int index = 0; index <= (sampleCount - 1); index += 1) {
        sound.setSample(index, Engine.Global("buffer").readf32(packet.pcm, (index * 4)));
    }
    sound.upload();
    audio.playSpatial(sound, packet.x, packet.y, false, 1);
}));
```

== JavaScript
```javascript
networkClient.on("voice", (packet) => {
    let sampleCount = (packet.frameCount * packet.channels);
    let sound = assets.newSound(packet.sampleRate, packet.channels, sampleCount);
    for (let index = 0; index <= (sampleCount - 1); index += 1) {
        sound.setSample(index, neolove.buffer.readf32(packet.pcm, (index * 4)));
    }
    sound.upload();
    audio.playSpatial(sound, packet.x, packet.y, false, 1);
});
```

== TypeScript
```typescript
networkClient.on("voice", (packet: any) => {
    let sampleCount = (packet.frameCount * packet.channels);
    let sound = assets.newSound(packet.sampleRate, packet.channels, sampleCount);
    for (let index = 0; index <= (sampleCount - 1); index += 1) {
        sound.setSample(index, neolove.buffer.readf32(packet.pcm, (index * 4)));
    }
    sound.upload();
    audio.playSpatial(sound, packet.x, packet.y, false, 1);
});
```
:::

## Platform and privacy notes

- Linux, Windows, and macOS desktop builds support microphone/camera discovery and capture. Requested
  formats are best-fit; `isSupported` does not promise hardware is attached.
  macOS can show an OS camera prompt; other desktop privacy controls can still
  deny or hide devices.
- Web builds require a secure context (HTTPS or browser-trusted localhost) and
  `navigator.mediaDevices.getUserMedia`. Permissions Policy, embedding iframe
  policy, browser settings, and OS privacy settings still apply. Start access
  from a click/tap/key gesture; the audio track also uses Web Audio and browsers
  can keep its context suspended until a gesture. Enumeration may conceal
  labels before permission.
- Native Android capture is not available in this build:
  `isSupported(...)` is false, permission statuses are `unavailable`, device
  enumeration succeeds with an empty list, and access callbacks fail with
  `code = "unsupported"`. The iOS simulator is not currently documented as a
  supported capture deployment target.
- Never treat permission as permanent. Provide an obvious mute/camera-off
  control, stop on disconnect/scene exit, avoid recording/transmitting without
  an active indicator, and protect captured/networked data according to the
  user's jurisdiction and your game's privacy policy.
