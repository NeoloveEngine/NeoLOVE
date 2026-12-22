<!-- page: http | HTTP API -->
# HTTP API

Global: `http`

**Shared API contract (Luau type notation):**

```luau
export type HttpHeaders = { [string]: string }

export type HttpResponse = {
    ok: boolean,
    url: string,
    status: number?,
    body: string,
    error: string?,
    headers: HttpHeaders,
}

export type HttpRequestOptions = {
    url: string,
    method: string?,
    headers: HttpHeaders?,
    body: string?,
}

export type HttpModule = {
    request: ((url: string, callback: (response: HttpResponse) -> ()) -> number)
        & ((options: HttpRequestOptions, callback: (response: HttpResponse) -> ()) -> number)
        & ((url: string, options: HttpRequestOptions,
            callback: (response: HttpResponse) -> ()) -> number),
    get: ((url: string, callback: (response: HttpResponse) -> ()) -> number)
        & ((options: HttpRequestOptions, callback: (response: HttpResponse) -> ()) -> number)
        & ((url: string, options: HttpRequestOptions,
            callback: (response: HttpResponse) -> ()) -> number),
    _poll: () -> (),
}
```

::: tabs
== Luau
```luau
http.request({
    url = "https://example.com/api",
    method = "POST",
    headers = { ["Content-Type"] = "application/json" },
    body = "{\"hello\":true}",
}, function(response)
    print(response.status, response.body)
end)
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(response):
    print(response.status, response.body)
http.request({"url": "https://example.com/api", "method": "POST", "headers": {"Content-Type": "application/json"}, "body": "{\"hello\":true}"}, onEvent1)
```

== C#
```csharp
http.request(Engine.Table(("url", "https://example.com/api"), ("method", "POST"), ("headers", Engine.Table(("Content-Type", "application/json"))), ("body", "{\"hello\":true}")), (Action<dynamic>)((response) => {
    print(response.status, response.body);
}));
```

== JavaScript
```javascript
http.request({"url": "https://example.com/api", "method": "POST", "headers": {"Content-Type": "application/json"}, "body": "{\"hello\":true}"}, (response) => {
    print(response.status, response.body);
});
```

== TypeScript
```typescript
http.request({"url": "https://example.com/api", "method": "POST", "headers": {"Content-Type": "application/json"}, "body": "{\"hello\":true}"}, (response: any) => {
    print(response.status, response.body);
});
```
:::

### `http.request(...) -> number` (`http.get` alias)

Accepted forms are `(url, callback)`, `(options, callback)`, and
`(url, options, callback)`. `url`/`options.url` is the HTTP(S) destination;
`options.method` defaults to `"GET"`; `headers` maps header names to string
values; `body` is the request bytes in a Luau string. The callback receives one
`HttpResponse`. In the three-argument form, the positional URL overrides
`options.url`, while the options method/headers/body still apply. Despite its
name, `get` is an exact alias and does not override an explicitly supplied
method.

The function returns a monotonically increasing request id immediately. The id
is for correlation only—there is no public cancellation/query operation.
Callbacks run at the start of a later frame, exactly once for work accepted by
the runtime. `response.ok` means no transport error, not a `2xx` status; inspect
`response.status`. HTTP error responses can therefore have `ok = true`, a
status such as `404`, body bytes, and `error = nil`. DNS/TLS/connect/fetch
failure can produce `ok = false`, `status = nil`, an empty/partial body, and an
`error`. Response header keys follow the underlying platform and should be
treated case-insensitively.

Missing/blank URLs, malformed options, unsupported schemes, or a non-function
callback raise during submission. Native builds support `http://` and
`https://` with bundled WebPKI roots. Web builds use browser `fetch`, obey CORS,
and may reject headers/methods prohibited by browser policy.

### `http._poll() -> ()`

Takes no parameters and returns nothing. It drains completed work and invokes
ready callbacks. The engine calls it automatically; gameplay calls can move
callbacks earlier in the frame and re-enter user code unexpectedly, so the
underscore marks it engine-managed rather than a normal update primitive.

::: tabs
== Luau
```luau
local requestId = http.get("https://example.com/health", function(response)
    if not response.ok then
        print("transport failed", response.error)
    elseif response.status and response.status >= 200 and response.status < 300 then
        print("healthy", response.body)
    else
        print("HTTP status", response.status)
    end
end)
print("queued request", requestId)
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(response):
    if bool(not (bool(response.ok))):
        print("transport failed", response.error)

    elif bool(((response.status and (response.status >= 200)) and (response.status < 300))):
        print("healthy", response.body)

    else:
        print("HTTP status", response.status)
requestId = http.get("https://example.com/health", onEvent1)
print("queued request", requestId)
```

== C#
```csharp
dynamic requestId = http.get("https://example.com/health", (Action<dynamic>)((response) => {
    if (Engine.Truth(!(Engine.Truth(response.ok)))) {
        print("transport failed", response.error);
    }
    else if (Engine.Truth((Engine.Truth((Engine.Truth(response.status) ? (response.status >= 200) : response.status)) ? (response.status < 300) : (Engine.Truth(response.status) ? (response.status >= 200) : response.status)))) {
        print("healthy", response.body);
    }
    else {
        print("HTTP status", response.status);
    }
}));
print("queued request", requestId);
```

== JavaScript
```javascript
let requestId = http.get("https://example.com/health", (response) => {
    if (neolove.truth(!(neolove.truth(response.ok)))) {
        print("transport failed", response.error);
    }
    else if (neolove.truth((neolove.truth((neolove.truth(response.status) ? (response.status >= 200) : response.status)) ? (response.status < 300) : (neolove.truth(response.status) ? (response.status >= 200) : response.status)))) {
        print("healthy", response.body);
    }
    else {
        print("HTTP status", response.status);
    }
});
print("queued request", requestId);
```

== TypeScript
```typescript
let requestId = http.get("https://example.com/health", (response: any) => {
    if (neolove.truth(!(neolove.truth(response.ok)))) {
        print("transport failed", response.error);
    }
    else if (neolove.truth((neolove.truth((neolove.truth(response.status) ? (response.status >= 200) : response.status)) ? (response.status < 300) : (neolove.truth(response.status) ? (response.status >= 200) : response.status)))) {
        print("healthy", response.body);
    }
    else {
        print("HTTP status", response.status);
    }
});
print("queued request", requestId);
```
:::
