<!-- page: async | Async Tasks -->
# Async Tasks

Global: `async`

`async` is a callable module for cooperative Luau coroutines. It does not create
OS threads. Every unfinished task resumes at most once per engine frame.

**Shared API contract (Luau type notation):**

```luau
export type AsyncModule = {
    yield: (...any) -> ...any,
    count: () -> number,
    cancelAll: () -> number,
} & ((callback: () -> ...any) -> AsyncTask)

export type AsyncTask = {
    id: number,
    done: boolean,
    cancelled: boolean,
    status: "queued" | "running" | "suspended" | "completed" | "cancelled" | "error",
    error: string?,
    result: any,
    results: { any },
    cancel: (self: AsyncTask) -> boolean,
    Cancel: (self: AsyncTask) -> boolean,
    isDone: (self: AsyncTask) -> boolean,
    IsDone: (self: AsyncTask) -> boolean,
    getStatus: (self: AsyncTask) -> string,
    GetStatus: (self: AsyncTask) -> string,
    getError: (self: AsyncTask) -> string?,
    GetError: (self: AsyncTask) -> string?,
    getResult: (self: AsyncTask) -> ...any,
    GetResult: (self: AsyncTask) -> ...any,
}
```

::: tabs
== Luau
```luau
local task = async(function()
    for chunk = 1, 100 do
        generateChunk(chunk)
        async.yield()
    end
    return "finished", 100
end)
```

== Python
```python
from neolove import ecs

chunk = 0

def update(system, dt):
    global chunk
    if chunk < 100:
        chunk += 1
        generateChunk(chunk)

ecs.addSystem({"update": update})
```

== C#
```csharp
int chunk = 0;
ecs.addSystem(Engine.Table(("update", (Action<dynamic, double>)((system, dt) => {
    if (chunk < 100) generateChunk(++chunk);
}))));
```

== JavaScript
```javascript
let chunk = 0;
ecs.addSystem({update: (system, dt) => {
    if (chunk < 100) generateChunk(++chunk);
}});
```

== TypeScript
```typescript
let chunk = 0;
ecs.addSystem({update: (system: any, dt: number) => {
    if (chunk < 100) generateChunk(++chunk);
}});
```
:::

## Module-function reference

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `async(callback)` | `callback`: zero-argument function whose return values become the task result. | A new `AsyncTask` in `"queued"` state. | Queues but does not immediately invoke the callback; first execution is on the next engine update. A callback error is captured on the task and printed rather than returned by this call. |
| `async.yield(...values)` | Any values to yield through the Luau coroutine. | Values supplied when the coroutine is next resumed, following ordinary coroutine semantics. | Suspends only the calling coroutine until a later engine update. Calling outside a yieldable coroutine raises. Engine scheduling does not currently inject resume values, so normal task use receives no values. |
| `async.count()` | None. | Non-negative number of queued/running/suspended unfinished tasks. | Completed, cancelled, and errored handles are excluded even while user code still references them. |
| `async.cancelAll()` | None. | Number of tasks newly changed to cancelled. | Already terminal tasks are ignored. Cancellation is cooperative between resumes; it cannot interrupt a callback while that callback is currently executing. |

## Handle fields and method reference

`result` is the first return value and `results` stores all return values as a
1-based table. Errors set `status = "error"`, `done = true`, and `error`, and
are also printed. Completed and cancelled tasks cannot be resumed.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `task:cancel()` (`Cancel` alias) | None beyond `self`. | `true` if this call changed an unfinished task; otherwise `false`. | Marks a queued or suspended task cancelled. It is idempotent and cannot interrupt Lua code already running during the same resume. |
| `task:isDone()` (`IsDone` alias) | None. | `boolean`. | `true` for `completed`, `cancelled`, and `error`; `false` for queued/running/suspended. Equivalent to the current `done` field. |
| `task:getStatus()` (`GetStatus` alias) | None. | One status string from the declared status union. | Returns a snapshot; retaining the string does not track later state. |
| `task:getError()` (`GetError` alias) | None. | Error message `string`, or `nil`. | Only errored tasks normally have a message. A not-yet-finished, completed, or cancelled task returns `nil`. |
| `task:getResult()` (`GetResult` alias) | None. | Every callback return value as multiple results. | Before successful completion, or after cancellation/error, it returns no values. Nil holes follow normal Luau multiple-return/table limitations; use `status` to distinguish unfinished from a callback that intentionally returned nothing. |

::: tabs
== Luau
```luau
local job = async(function()
    async.yield()
    return "ready", 42
end)

-- In a later frame:
if job:isDone() and job:getStatus() == "completed" then
    local label, value = job:getResult()
    print(label, value)
end
```

== Python
```python
from neolove import ecs

job = {"done": False, "result": None}
frames = 0

def update(system, dt):
    global frames
    frames += 1
    if frames == 2:
        job["result"] = ("ready", 42)
        job["done"] = True

ecs.addSystem({"update": update})

# In a later frame:
if job["done"]:
    print(*job["result"])
```

== C#
```csharp
dynamic job = Engine.Table(("done", false), ("result", null));
int frames = 0;
ecs.addSystem(Engine.Table(("update", (Action<dynamic, double>)((system, dt) => {
    if (++frames == 2) {
        job.result = new object[] { "ready", 42 };
        job.done = true;
    }
}))));

// In a later frame:
if (job.done) {
    object[] result = job.result;
    print(result[0], result[1]);
}
```

== JavaScript
```javascript
const job = {done: false, result: null};
let frames = 0;
ecs.addSystem({update(system, dt) {
    if (++frames === 2) {
        job.result = ["ready", 42];
        job.done = true;
    }
}});

// In a later frame:
if (job.done) print(...job.result);
```

== TypeScript
```typescript
const job: {done: boolean; result: [string, number] | null} = {
    done: false,
    result: null,
};
let frames = 0;
ecs.addSystem({update(system: System, dt: number) {
    if (++frames === 2) {
        job.result = ["ready", 42];
        job.done = true;
    }
}});

// In a later frame:
if (job.done && job.result) print(...job.result);
```
:::

::: warning
Synchronous asset, filesystem, networking setup, and command calls still block
the frame in which they execute. Break CPU-heavy Luau work into bounded chunks
and yield regularly.
:::
