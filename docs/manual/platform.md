<!-- page: platform | Android and Mobile APIs -->
# Android and Mobile APIs

## Android

Global: `android`

**Shared API contract (Luau type notation):**

```luau
export type AndroidModule = {
    isAndroid: () -> boolean,
    getDeviceId: () -> string?,
    getSdkInt: () -> number?,
    getApiLevel: () -> number?,
    getBrand: () -> string?,
    getManufacturer: () -> string?,
    getModel: () -> string?,
    getDevice: () -> string?,
    getProduct: () -> string?,
    showKeyboard: (implicit: boolean?) -> boolean,
    openKeyboard: (implicit: boolean?) -> boolean,
    hideKeyboard: (implicitOnly: boolean?) -> boolean,
    closeKeyboard: (implicitOnly: boolean?) -> boolean,
}
```

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `android.isAndroid()` | None. | `boolean`. | `true` only inside the Android runtime. Desktop mobile emulation does not change this result. |
| `android.getDeviceId()` | None. | Device-id string, or `nil`. | Returns the Android property supplied to the runtime. It is not promised to be globally unique, permanent, or suitable as an authentication secret. Returns `nil` outside Android or when unavailable. |
| `android.getSdkInt()` (`getApiLevel` alias) | None. | Android API-level integer, or `nil`. | Returns `nil` outside Android or when the platform omitted/failed to parse the property. |
| `android.getBrand()` | None. | Brand string, or `nil`. | Direct platform metadata; it can be blank/spoofed and is absent off Android. |
| `android.getManufacturer()` | None. | Manufacturer string, or `nil`. | Same availability caveats as `getBrand`. |
| `android.getModel()` | None. | Model string, or `nil`. | Same availability caveats as `getBrand`. |
| `android.getDevice()` | None. | Android device-code string, or `nil`. | This is the platform's device value, not a NeoLOVE entity/device handle. |
| `android.getProduct()` | None. | Product-code string, or `nil`. | Same availability caveats as the other metadata getters. |
| `android.showKeyboard(implicit?)` (`openKeyboard` alias) | Optional implicit-show flag, default `true`. | Whether the current Android activity accepted the request. | Returns `false` outside Android or without an activity; acceptance does not guarantee the IME becomes visible. |
| `android.hideKeyboard(implicitOnly?)` (`closeKeyboard` alias) | Optional implicit-only flag, default `false`. | Whether an Android activity accepted the request. | Returns `false` when unsupported/unavailable. |

::: tabs
== Luau
```luau
if android.isAndroid() then
    print("Android API", android.getSdkInt() or "unknown")
    android.showKeyboard(false)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

if bool(android.isAndroid()):
    print("Android API", (android.getSdkInt() or "unknown"))
    android.showKeyboard(False)
```

== C#
```csharp
if (Engine.Truth(android.isAndroid())) {
    print("Android API", (Engine.Truth(android.getSdkInt()) ? android.getSdkInt() : "unknown"));
    android.showKeyboard(false);
}
```

== JavaScript
```javascript
if (neolove.truth(android.isAndroid())) {
    print("Android API", (neolove.truth(android.getSdkInt()) ? android.getSdkInt() : "unknown"));
    android.showKeyboard(false);
}
```

== TypeScript
```typescript
if (neolove.truth(android.isAndroid())) {
    print("Android API", (neolove.truth(android.getSdkInt()) ? android.getSdkInt() : "unknown"));
    android.showKeyboard(false);
}
```
:::

## Mobile state

Global: `mobile`

**Shared API contract (Luau type notation):**

```luau
export type MobileModule = {
    isMobile: () -> boolean,
    isEmulated: () -> boolean,
    isOnline: () -> boolean,
    isWifiEnabled: () -> boolean,
    isCellularEnabled: () -> boolean,
    isLowPowerMode: () -> boolean,
    getNetworkType: () -> "wifi" | "cellular" | "offline",
    getOrientation: () -> "portrait" | "landscape",
    isLandscape: () -> boolean,
    getDeviceSize: () -> (number, number),
    getSafeAreaInsets: () -> (number, number, number, number),
}
```

`getNetworkType` prefers Wi-Fi over cellular. `getDeviceSize` returns the
oriented emulator size when enabled, otherwise the current window size.
`getSafeAreaInsets` returns `top, right, bottom, left`; the current runtime
models portrait mobile as `47, 0, 34, 0` and all other states as zeros.

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `mobile.isMobile()` | None. | `boolean`. | `true` on Android/iOS or when editor/desktop mobile emulation is enabled. |
| `mobile.isEmulated()` | None. | `boolean`. | `true` only for emulation; native mobile returns `false`. |
| `mobile.isOnline()` | None. | `boolean`. | Simulated connectivity: `true` when Wi-Fi or cellular state is enabled. It does not prove Internet reachability. |
| `mobile.isWifiEnabled()` | None. | `boolean`. | Current simulated Wi-Fi flag. |
| `mobile.isCellularEnabled()` | None. | `boolean`. | Current simulated cellular flag. |
| `mobile.isLowPowerMode()` | None. | `boolean`. | Current simulated low-power flag; not a live native battery query. |
| `mobile.getNetworkType()` | None. | `"wifi"`, `"cellular"`, or `"offline"`. | Prefers `"wifi"` when both flags are enabled, then cellular, otherwise offline. |
| `mobile.getOrientation()` | None. | `"portrait"` or `"landscape"`. | Derived from current/emulated dimensions; a square uses the runtime's portrait fallback. |
| `mobile.isLandscape()` | None. | `boolean`. | Convenience test equivalent to `getOrientation() == "landscape"`. |
| `mobile.getDeviceSize()` | None. | Width, then height as numbers. | Returns oriented emulator size when enabled, otherwise current logical window dimensions. Values can change after resize/orientation events. |
| `mobile.getSafeAreaInsets()` | None. | `top, right, bottom, left` numeric insets. | Current model returns `47, 0, 34, 0` for portrait mobile and zeros otherwise; callers should still read all four rather than hard-code them. |

The network and low-power values are simulation state, not a live native
connectivity probe.

::: tabs
== Luau
```luau
local width, height = mobile.getDeviceSize()
local top, right, bottom, left = mobile.getSafeAreaInsets()
hud.x, hud.y = left, top
hud.size_x, hud.size_y = width - left - right, height - top - bottom
```

== Python
```python
import math
import neolove as neo
from neolove import *

width, height = mobile.getDeviceSize()
top, right, bottom, left = mobile.getSafeAreaInsets()
hud.x, hud.y = left, top
hud.size_x, hud.size_y = ((width - left) - right), ((height - top) - bottom)
```

== C#
```csharp
object[] values1 = mobile.getDeviceSize();
dynamic width = values1[0];
dynamic height = values1[1];
object[] values2 = mobile.getSafeAreaInsets();
dynamic top = values2[0];
dynamic right = values2[1];
dynamic bottom = values2[2];
dynamic left = values2[3];
(hud.x, hud.y) = (left, top);
(hud.size_x, hud.size_y) = (((width - left) - right), ((height - top) - bottom));
```

== JavaScript
```javascript
let [width, height] = mobile.getDeviceSize();
let [top, right, bottom, left] = mobile.getSafeAreaInsets();
[hud.x, hud.y] = [left, top];
[hud.size_x, hud.size_y] = [((width - left) - right), ((height - top) - bottom)];
```

== TypeScript
```typescript
let [width, height] = mobile.getDeviceSize();
let [top, right, bottom, left] = mobile.getSafeAreaInsets();
[hud.x, hud.y] = [left, top];
[hud.size_x, hud.size_y] = [((width - left) - right), ((height - top) - bottom)];
```
:::
