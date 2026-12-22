# Language performance investigation

Latest native runtime results: [native Node weak reference cache](#native-node-weak-reference-cache).
Latest results for the default Python and JavaScript/TypeScript builds: [watching the pipe](#watching-the-pipe).

The `benchmark_language_calls` test compares Luau, Python, JavaScript,
TypeScript, and C# calling the same Rust function 10,000 times. Every iteration
consumes the previous result, and each trial checks the final value. Function
handles are cached before timing. Runtime startup and C# compilation are excluded.
Each language prints five trials after warmup; C# tiered compilation can continue
during those trials, so retain individual results.

```sh
cargo test --release --bin neolove benchmark_language_calls -- --ignored --nocapture --test-threads=1
```

This is a synchronous engine-call benchmark, not a whole-game or local arithmetic
benchmark. Python, Node.js, and the .NET SDK must all be installed. The test fails
if any runtime is unavailable rather than silently omitting a language.

Initial debug validation on 2026-09-12 passed all result checks. It measured
1.32–1.38 ms for Luau, 218–248 ms for Python, 175–189 ms for JavaScript,
171–186 ms for TypeScript, and 184–288 ms for C#. These are diagnostic debug
numbers, not release performance claims.

The initial release baseline completed successfully. Across five trials, 10,000
dependent calls took 0.244–0.291 ms in Luau, 122.554–132.972 ms in Python,
92.246–108.161 ms in JavaScript, 87.661–98.396 ms in TypeScript, and
130.699–174.377 ms in C#. These results isolate tiny engine calls; they do not
measure the performance of native language computation.

Ordinary external-runtime calls serialize each synchronous engine operation
through a JSON pipe request and response. Existing method-shape caching, bulk
sequence reads, and base64 buffer transfer reduce some of that overhead, but do
not remove the per-call process transition. Reaching competitive performance
requires addressing that path, then verifying representative update/draw work,
callbacks, object lifetime, and large transfers as well as local computation.

Outstanding work includes evaluating a lower-overhead execution/transport path
for each language, implementing the measured improvements, checking behavior
under nested callbacks and errors, and reporting release comparisons against
Luau. The cross-language performance goal is not yet complete.


## Bulk calls

All external runtimes now expose ordered bulk function/member calls that discard
return values. See [the language guide](programming-languages.md#bridge-performance)
for signatures and examples. A batch uses one request/response, with extra nested
exchanges only when an operation calls back into the script. Arguments are
prepared before execution, members resolve live per row, and errors stop at the
first failing row without rolling back earlier effects.

`bulk_calls_preserve_order_callbacks_errors_and_leases` verifies all four external
languages, nested bulk callbacks, ordering, malformed rows, failure indices,
live method replacement, discarded result handles, and unused callback cleanup.
The full bridge regression suite also passes.

```sh
cargo test --bin neolove script_runtime::tests -- --test-threads=1
cargo test --release --bin neolove benchmark_language_bulk_calls -- --ignored --nocapture --test-threads=1
```

The bulk benchmark compares ordinary calls with ten batches of 1,000 operations,
including construction and encoding of argument rows. Both paths execute the same
native side effect 10,000 times per trial. The host checks the total call count;
startup and warmup are excluded. Luau runs the same native side effect directly.

Bulk calls address repeated operations with unused return values. They do not
accelerate dependent reads, per-entity callback dispatch, or local language
computation. The entity-update benchmark below measures a field-batch path. Per-entity callback
cost and individual calls still need work before claiming the overall
language-performance goal is complete.

## Bulk-call release results

The bulk-call release run passed all 11 bridge tests and benchmarks available
at that point. The table
reports medians of five trials for 10,000 calls; bulk timing includes constructing
the argument rows.

| Language | Ordinary calls (ms) | Bulk calls (ms) | Speedup |
| --- | ---: | ---: | ---: |
| Python | 121.036 | 5.639 | 21.5× |
| JavaScript | 89.074 | 3.211 | 27.7× |
| TypeScript | 87.549 | 3.020 | 29.0× |
| C# | 133.910 | 6.457 | 20.7× |

Luau ran the same native side effect in a median of 0.341 ms. Bulk calls
substantially reduce the gap but do not reach Luau parity. These are CPU bridge
microbenchmarks, not game frame rates.

[Raw trials, runtime versions, and source hashes](language-performance-results.json)
identify the measured implementation.


## Field batches and entity updates

All external languages now support selecting fields from many objects and
writing rows back in one request each. The normal getters and setters remain
active, including synchronous nested callbacks. See the
[language guide](programming-languages.md#bridge-performance) for usage and
snapshot semantics.

The maintained benchmark creates 1,000 entities using the engine's real entity
constructor. A system-style script callback integrates their positions using
four reads and two writes per entity. It compares ordinary property access and
field batches, includes script callback dispatch and local computation, and
checks every resulting position. Each trial times ten frames, with three warmup
frames per mode. The order of direct and batched measurements alternates between
trials. Initial state resets and verification run outside the timed interval.

```sh
cargo test --release --bin neolove benchmark_entity_updates -- --ignored --nocapture --test-threads=1
```

| Language | Ordinary fields (ms/frame) | Field batches (ms/frame) | Speedup |
| --- | ---: | ---: | ---: |
| Python | 75.044 | 3.567 | 21.0× |
| JavaScript | 54.480 | 2.263 | 24.1× |
| TypeScript | 54.780 | 2.320 | 23.6× |
| C# | 54.666 | 2.922 | 18.7× |

These are medians of five trials. Luau executed the same integration in a median
of 0.028 ms/frame. Batching leaves considerably more of a 16.7 ms frame
budget for other work, but this benchmark excludes renderer, physics, the full
runtime update pipeline, and GPU work; it is not a whole-game FPS measurement.
The callback operates on all entities as a group. Games using a separate callback
per component still pay that callback overhead.

The release run passed all 13 bridge tests and benchmarks. Debug integration
checks also passed for Python/C# ECS lifecycle, JavaScript/TypeScript scene
loading and components, and the Python/C# Dodge sample games. Field-specific
regressions cover local copies, missing fields, object identity, booleans,
duplicate columns, empty batches, malformed dimensions, native userdata,
getter/setter ordering and failures, nested callbacks, and lease cleanup.

[Raw field-update trials and source hashes](language-field-performance-results.json)
identify this measured implementation. Ordinary individual field accesses remain
unchanged and expensive. The broader language-performance goal remains active.


## Automatic transport optimizations

The bundled workers now use compact arrays for individual engine operations,
results, and callbacks. Control and batch operations keep named envelopes. This
reduces JSON parsing and temporary maps without changing game APIs. The host
reuses its input buffer; the V8 worker grows and reuses its framing buffer and
scans each incoming byte once. C# avoids a redundant flush and temporary request
maps; V8 creates cycle-detection sets only for structured arguments.

A large-message regression also exposed partial writes when Node's public stdout
stream initialized its protocol pipe as nonblocking. The worker redirects that
stream before initialization and retries interrupted or temporarily unavailable
pipe operations while preserving the partial-message offset. Tests cover large
Unicode strings, nested replies, repeated transitions between small and large
messages, and a preload that initializes stdout before the worker starts.
Error results now release temporary host handles before propagating the error.

The component-callback benchmark measures 2,000 separate callbacks per trial,
passing a real entity, state table, and delta time. It checks every returned
value. This isolates the cost still paid by per-component script updates.

```sh
cargo test --release --bin neolove benchmark_component_callback_dispatch -- --ignored --nocapture --test-threads=1
```


Release measurements for the automatic changes (median of five trials):

| Language | 10,000 native calls before (ms) | After (ms) | Reduction | 2,000 component callbacks (ms) |
| --- | ---: | ---: | ---: | ---: |
| Python | 125.141 | 115.069 | 8.0% | 30.171 |
| JavaScript | 94.736 | 80.203 | 15.3% | 26.043 |
| TypeScript | 99.196 | 78.814 | 20.5% | 25.242 |
| C# | 146.776 | 134.654 | 8.3% | 39.194 |

These are separate before/after runs on the same machine, not randomized paired
trials. Runtime warmup and scheduling introduce noise, especially for C#; the
percentages describe this run rather than guaranteed gains. The unchanged Luau
native-call median moved from 0.302 to 0.334 ms. Luau's callback median was
0.140 ms. The external callback measurements demonstrate that individual
component dispatch remains a significant gap even with compact messages.

All 16 release bridge tests and benchmarks passed, as did the debug ECS,
scene/component, and Dodge integration checks. The
[raw transport results and source hashes](language-transport-performance-results.json)
preserve the full release output and baseline identities. The next performance
work must reduce synchronous callback round trips or their underlying transport
cost; the full language-performance goal is still open.


## Repeated callback object handles

The host now interns live object handles. Repeated transmissions of the same
entity, component state, function, or other referenced value reuse a host entry
with a counted lease for each occurrence. Releasing the final lease removes
both the value and its pointer index. A later transmission receives a new ID,
so delayed releases cannot affect a newer handle even if Lua reuses an address.
V8 uses this ID directly for proxy identity, eliminating formatted pointer
strings. This preserves synchronous callback ordering and live property access.

The lease regression holds 101 references to one object, releases them one at a
time, verifies validity until the last release, and verifies that an expired ID
cannot release a newly issued handle. Existing cross-language checks cover
nested callbacks, object identity, field/bulk operations, and error cleanup.


| Language | 2,000 callbacks before (ms) | After (ms) |
| --- | ---: | ---: |
| Luau | 0.169 | 0.170 |
| Python | 35.687 | 36.304 |
| JavaScript | 29.612 | 25.919 |
| TypeScript | 30.418 | 30.356 |
| C# | 50.365 | 49.030 |

These five-trial medians show a JavaScript reduction of about 12%, but no clear
callback throughput gain for Python, TypeScript, or C#. The baseline ran before
the new build, with no concurrent test/build job from this task. They are still
separate runs subject to machine load, JIT, GC, and scheduling noise. Handle
reuse is retained for bounded host storage under overlapping leases and the
smaller V8 identity representation; it does not solve callback round-trip cost.

All 17 release bridge tests/benchmarks passed. Debug lease-lifetime, ECS lifecycle,
and scene/component checks passed too.
[Raw handle trials and source hashes](language-handle-performance-results.json)
record this implementation. Further progress requires addressing the external
execution boundary, beyond reducing allocation inside the same protocol.


## CPython embedding feasibility

A standalone C API probe now measures the cost of calling Python without pipe
I/O. Run it with a C compiler and CPython embedding development files installed:

```sh
python tools/benchmark_python_embedding.py
```

The runner uses `python3-config --embed` flags, compiles in a temporary directory,
and emits JSON with source identity, compiler flags, and five trials. Override
`PYTHON_CONFIG` and `CC` to choose the development installation and compiler.
This POSIX probe is separate from the game runtime; it does not select or install
an embedded backend.

On CPython 3.14.7, medians were:

| Probe | Operations/trial | Median (ms) |
| --- | ---: | ---: |
| Python loop calling a C increment function | 10,000 | 0.362 |
| C calling Python with opaque entity/state references and numeric dt | 2,000 | 0.096 |
| C calling Python with a JSON packet and JSON result | 2,000 | 3.839 |

Every result is checked, including the native-call checksum. The probe also
checks nested Python → C → Python calls and propagation of a nested exception.
Direct callbacks include numeric argument/result conversion. They reuse opaque
capsules, **not engine proxies**, and the C increment does **not dispatch through
mlua**. The JSON case includes packet allocation and Python encoding/decoding,
but excludes the current proxy/lease machinery. These are feasibility timings,
not achieved game performance or directly comparable engine speedups.

[Raw embedding probe results](language-python-embedding-results.json) show that
removing both IPC and JSON deserves implementation work. Further pipe-envelope
optimizations cannot reach this cost range. The next backend must preserve the
existing engine bindings, live getters/setters, reentrant callbacks, exception
tracebacks, and object lifetime rules while converting values directly.
Initialization, GIL ownership, concurrent runtime instances, repeated project
startup/shutdown, module isolation, native extension imports, and supported
platform packaging need explicit coverage before selecting it by default.
Python embedding alone will not finish the JavaScript/TypeScript/C# scope.

The probe follows the official
[CPython embedding API](https://docs.python.org/3/extending/embedding.html) and
[initialization configuration API](https://docs.python.org/3/c-api/init_config.html).

## C# integration and idle components

The C# adapter now provides typed views of live engine entities and component
state, typed lifecycle hooks, and matching ECS entry points. See
[typed C# components](programming-languages.md#typed-c-components-and-entities).
The typed API uses the same getters, setters, handles, and callback ordering as
the dynamic API. Public Inspector fields still declare defaults; callbacks read
the live state explicitly so scene overrides take effect.

Method invokers now compile once and call methods or delegates directly, avoiding
`MethodInfo.Invoke` and a second argument array on every callback. Delegate
invocation preserves multicast and open-delegate behavior. C# also caches live
namespace handles, binds methods read through dynamic attributes, detects cyclic
arguments, and rejects asynchronous lifecycle hooks and delegates. Failed
argument encoding removes only callbacks created by that conversion, preserving
callbacks successfully sent by nested engine calls.

Inherited empty lifecycle methods no longer create worker callbacks. Components
without an update override receive a native host no-op update function, which
preserves the engine's component contract without a process exchange. Explicit
overrides still execute normally. The maintained idle benchmark compares an
inherited empty update against an explicitly empty worker update, using the same
real entity and component arguments. Both check nil results, run warmup, and time
2,000 callbacks per trial; measurement order alternates.

```sh
cargo test --bin neolove csharp_ -- --test-threads=1
cargo test --release --bin neolove script_runtime::tests -- --include-ignored --nocapture --test-threads=1
```

The regressions cover typed entity hierarchy and transforms, typed field batches,
live state edits, component removal/destruction, typed scene loading, legacy
dynamic components, nullable/enum conversion, optional callback parameters,
multicast/open delegates, multiple returns, nested errors, cyclic arguments,
reentrant encoding cleanup, and asynchronous-hook rejection. The Python and C#
Dodge integration checks also pass in debug mode.

The 2026-11-18 release run passed all 19 bridge tests and benchmarks. Medians of
five trials for 2,000 callbacks were:

| Workload | Median (ms) |
| --- | ---: |
| C# inherited empty update, executed in host | 0.302 |
| C# explicitly empty update, executed in worker | 34.982 |
| C# active callback | 30.501 |
| Luau active callback | 0.131 |

The idle comparison is about 116× faster for the inherited empty hook in this
run. It removes useless process exchanges; it does not accelerate user code in
an active callback. The active-callback diagnostic baseline measured 33.559 ms
for C#, versus 30.501 ms after these changes. Those separate runs have substantial
tiered-compilation, GC, and scheduling variation, so they do not establish a
reliable active-callback speedup. The retained baseline executable and its
embedded C# source identify that earlier build.

[Raw trials, source hashes, runtime versions, and executable identities](language-csharp-integration-results.json)
record the final implementation. The measured release executable was checked
to contain the exact current `Bridge.cs` source.

This historical run used the C# worker pipe. The direct CLR backend described
below now removes that boundary in default desktop builds. These measurements
alone do not establish the broader language-performance objective.

## Direct Python project runtime

The `embedded-python` feature now loads Python projects inside CPython, using
direct value conversion over the same engine bindings. It implements project
entry points, component module loading, live object properties, bound methods,
callbacks, buffers, sequences, bulk calls, and field batches. No JSON or pipe
exchange occurs on this path. See the [backend selection and deployment
requirements](programming-languages.md#embedded-python).

Project source modules have a per-runtime cache and private registry names.
Normal imports and `requirePython` share module identity within one runtime;
different runtimes do not overwrite each other's project modules. Tests cover
packages and relative imports, dataclasses, `importlib.import_module`, installed
native extensions through SQLite and math, module-load errors and retries,
concurrent engine threads, shutdown with retained proxies, thread rejection,
live getters/setters, nested exceptions, buffer copies, bulk validation and
failure indices, method replacement, multiple returns with nil positions, and
handle cleanup. The existing ECS lifecycle and Dodge integration checks run
through the embedded project loader when selected.

The maintained call benchmark compares Luau, the Python worker, and embedded
Python with the same dependent 10,000-call result check. It also invokes 2,000
component-style callbacks with real entity/state tables and checks every result.
Startup and warmup are excluded.

```sh
cargo test --release --features embedded-python --bin neolove python_embedded::tests -- --include-ignored --nocapture --test-threads=1
```

The 2026-11-18 release run passed all six embedded tests/benchmarks. Five-trial
medians on the same native engine bindings were:

| Backend | 10,000 dependent native calls (ms) | 2,000 callbacks (ms) |
| --- | ---: | ---: |
| Luau | 0.298 | 0.127 |
| Python worker | 117.122 | 30.327 |
| Embedded Python | 2.397 | 1.291 |

That is about 49× faster for native calls and 23.5× for callbacks than the worker
in this run. Embedded Python still takes about 8× Luau's native-call time and
10× its callback time. This removes IPC overhead; it does not establish Luau
parity for small operations.

A second benchmark uses the complete runtime update pipeline with 1,000 real
entities, one script component and one Rect2D component each. Every frame
generates and drains 1,000 rectangle commands. Every trial checks all positions
and component frame counts. It reports five ten-frame trials after warmup and
includes engine update, callback dispatch, local computation, live field
access, rendering command generation, and command draining. It excludes window
presentation, rasterization, and GPU execution; it is not a whole-game FPS test.
Each command below also measures the same Luau project as a control.

```sh
NEOLOVE_PYTHON_BACKEND=worker cargo test --release --features embedded-python --bin neolove benchmark_python_project_component_frames -- --ignored --nocapture --test-threads=1
NEOLOVE_PYTHON_BACKEND=embedded cargo test --release --features embedded-python --bin neolove benchmark_python_project_component_frames -- --ignored --nocapture --test-threads=1
```

| Selected Python backend | Python frame median (ms) | Luau control median (ms) |
| --- | ---: | ---: |
| Worker | 76.023 | 6.132 |
| Embedded | 7.882 | 6.913 |

Both frame runs passed every state and command-count check. The observed Python
frame reduction is about 9.6×. These are separate sequential runs with a control
in each process, rather than randomized paired trials; the control drift shows
why the raw trials matter. The shared engine pipeline contributes much more to
these frame timings than it does to the tiny-call microbenchmark.

[Raw native-runtime measurements, validation, source hashes, and executable identities](language-python-native-runtime-results.json)
identify the measured implementation and retain every trial.

The adapter remains opt-in while matching-runtime distribution, native extension
and import compatibility, and cross-platform packaging are completed. Broader
language performance is still an active goal; a faster Python backend does not
complete JavaScript, TypeScript, or C# performance work.

## Direct CLR project runtime

Default desktop builds now host C# inside the engine. The CLR adapter uses tagged
values over the same live engine bindings, without JSON, base64 or synchronous
pipe exchanges. Each game has an isolated, collectible assembly context, including
its own dynamic binder. Reload and concurrent-instance tests verify isolation and
collection after shutdown. See [backend selection and runtime requirements](programming-languages.md#embedded-c).

Typed entity and component field accesses use direct native reads and writes.
`EngineValue.Call<T>` avoids the dynamic binder; cached
`EngineFunction<TArgument, TResult>.Invoke` also avoids argument arrays and boxing
for supported primitive arguments and results. Ordinary dynamic calls use the
same native backend, with a stack argument buffer for small calls. Scalar callback
results avoid a temporary array and an extra allocator-release transition.
Structured arguments, callbacks, exceptions and tuple returns preserve their
normal conversion and lifetime rules.

The final Linux x86_64 release run used .NET 8.0.31. Every trial checks the final
value of 10,000 dependent calls; callback trials check all 2,000 results. Startup
and compilation are excluded. The medians of five trials were:

| Call mode | C# worker (ms) | Native C# (ms) |
| --- | ---: | ---: |
| Dynamic calls | 142.122 | 2.716 |
| EngineValue.Call<T> | 91.860 | 2.621 |
| Bound typed Invoke | 89.554 | 1.832 |
| 2,000 callbacks | 21.946 | 1.515 |

The Luau control took 0.286 ms for 10,000 dependent calls and
0.127 ms for 2,000 callbacks. Native C# removes the process boundary
but still costs more than Luau for these tiny operations. The modes run in a fixed
sequence; .NET tiered compilation, GC and scheduling can affect the comparisons,
so retain the raw trials rather than treating differences as universal guarantees.

The frame benchmark runs the same workload described for Python above: 1,000
entities with a script component and Rect2D, full runtime updates and command
draining, and verification of every entity position, component frame count and
rectangle-command count. Five ten-frame trials after warmup measured:

| Selected C# backend | C# frame median (ms) | Luau control median (ms) |
| --- | ---: | ---: |
| Worker | 55.738 | 5.612 |
| Native | 8.102 | 5.925 |

The frame reduction in these sequential runs was about
6.9×. Rendering stops at command generation; these are not whole-game
FPS measurements. Each process has its own Luau control, and their drift shows
why the individual trials matter.

```sh
cargo test --release --features embedded-python --bin neolove csharp_embedded::tests -- --include-ignored --nocapture --test-threads=1
NEOLOVE_CSHARP_BACKEND=worker cargo test --release --bin neolove benchmark_csharp_project_component_frames -- --ignored --nocapture --test-threads=1
NEOLOVE_CSHARP_BACKEND=embedded cargo test --release --bin neolove benchmark_csharp_project_component_frames -- --ignored --nocapture --test-threads=1
```

The full debug suite passed 633 tests before the last scalar-result optimization.
The final C# debug suite passed 14 tests and all seven native C# release tests
passed. Regressions cover real ECS lifecycle and scene loading, live typed state,
delegates and numeric conversions, thread checks, nested errors, tuples and array
results, buffers and Unicode, field failures, handle cleanup, reloads, concurrent
instances and collectible-context shutdown. The worker-only build still compiles.
The production release executable was rebuilt with native C# and embedded Python.

[Raw measurements, validation logs, source hashes and executable identities](language-csharp-native-runtime-results.json)
identify this implementation. Local native CLR validation covered Linux x86_64;
Windows and macOS execution and runtime distribution need further verification.
JavaScript/TypeScript still use workers. The broader language-performance goal
remains active.

## Direct Node/V8 hosting

An optional `embedded-node` build now runs JavaScript and TypeScript in-process
with Node's native modules and TypeScript stripping. Engine calls use the shared
tagged-value bridge instead of JSON pipes. The produced local release binary
also includes embedded Python and the default embedded C# backend. See
[build instructions and backend selection](programming-languages.md#embedded-javascript-and-typescript).

Linux x86_64 release medians with Node 24.13.1:

| Workload | JavaScript worker | JavaScript native | TypeScript worker | TypeScript native |
| --- | ---: | ---: | ---: | ---: |
| 10,000 dependent engine calls | 87.780 ms | 3.096 ms | 91.676 ms | 3.261 ms |
| 2,000 entity/state callbacks | 23.004 ms | 5.558 ms | 22.999 ms | 4.930 ms |
| Frame: 1,000 scripts + 1,000 rectangles | 52.466 ms | 12.736 ms | 57.419 ms | 12.952 ms |

Native calls improved about 28×, callbacks 4.1–4.7×, and full script/command
frames 4.1–4.4×. Luau ran the call and callback controls in 0.308 ms and
0.152 ms. Its frame controls were about 6 ms; native Node still trails Luau.
These frame measurements include `Runtime.update` and draining rectangle
commands, and exclude rasterization, GPU work, and presentation. Each trial
checks every entity position and component frame counter.

The debug suite passed 636 tests (24 ignored); separate native-addon validation
passed, and release validation passed all 9 selected Node/V8 tests and all 3
benchmarks. Checks cover both language syntaxes, scene/component lifecycle,
Dodge gameplay, packages, a compiled N-API addon, buffers, nonfinite numbers,
identity, live methods, batches, reentrant callbacks, asynchronous I/O, timers,
promises, source stacks, process exit, independent module caches, reload, and
shutdown. Timings ran after the production compile with no concurrent engine
build or test suite. Startup and compilation are excluded.

The feature still requires matching shared Node development/runtime files;
standalone exports do not automatically bundle Node or CPython. Only Linux
x86_64 executed locally. The performance goal is not yet at Luau parity across
languages.

[Raw trials, controls, runtime provenance, validation, and source/binary hashes](language-node-native-runtime-results.json).

## Direct Node reference decoding

The native Node bridge now passes references directly to its proxy cache and
invokes callbacks without building worker messages or decoding intermediate
reference descriptors. Its normal per-callback Node scopes and microtask
behavior are preserved. Pending redundant handle leases also flush on the next
engine update when callbacks make no further engine requests.

Fresh paired release runs, using the same Node 24.13.1 runtime:

| Workload | JavaScript before | JavaScript after | TypeScript before | TypeScript after |
| --- | ---: | ---: | ---: | ---: |
| 2,000 callbacks | 4.310 ms | 2.846 ms | 4.657 ms | 2.791 ms |
| Frame: 1,000 scripts + 1,000 rectangles | 10.402 ms | 9.245 ms | 10.133 ms | 9.042 ms |

Callbacks took 34–40% less time, and component/command frames took about 11%
less time. Workers took 49.919 ms and 50.491 ms per frame in this run, about
5.4–5.6× the native frame cost. Luau controls were 5.5–5.8 ms. Cross-run drift
means these paired results should be used for this optimization rather than
subtracting the earlier section's timings.

All 637 debug tests passed (24 ignored), as did 10 selected release Node/V8
checks and all five paired benchmarks. A lifetime regression verifies 1,000
redundant callback reference leases return to their initial count on the next
update. The optimized local binary contains these changes.

[Paired raw trials, validation, limits and source/binary hashes](language-node-reference-performance-results.json).


## Small call arguments and callback allocation

Native Node and CLR lifecycle callbacks now borrow small argument lists from
stack storage. Node engine calls also borrow small argument arrays and short
UTF-8 keys, including embedded NULs and Unicode. Node result arenas move to the
heap only when a result owns buffers. Common Node callback arities skip an
intermediate JavaScript array; redundant reference leases flush in bounded
batches or on the next engine tick.

The full debug suite passed 650 tests (24 ignored), and 19 selected release
checks passed (2 benchmarks ignored). A new regression covers 0–12 callback and
engine-call arguments, large keys, empty/Unicode/NUL keys, array results,
reentrant updates, and repeated entity/state access. Existing module, native
addon, event-loop, error, lifetime, reload and concurrent CLR checks also pass.

Release callback medians, before/after this change:

| Workload | Before | After |
| --- | ---: | ---: |
| JavaScript, 2,000 callbacks | 2.791 ms | 2.266 ms |
| TypeScript, 2,000 callbacks | 2.737 ms | 2.251 ms |
| C#, 2,000 callbacks | 1.432 ms | 1.292 ms |

Luau callback controls also dropped from 0.146–0.151 ms to 0.120–0.130 ms.
These runs therefore do not isolate callback gains from machine variation.
Three alternating before/after Node frame comparisons pinned to one CPU gave
pooled medians of 10.386 → 9.692 ms for JavaScript and 9.632 → 9.432 ms for
TypeScript, with substantial variation across repeats. They do not establish a
consistent frame-time gain. Fresh CLR/Python component-frame medians were
7.743/7.676 ms; their Luau controls were 5.777/5.646 ms.

Frames include the real runtime update, 1,000 script components and generation
of 1,000 rectangle commands. They exclude rasterization and presentation. The
changes remove specific unnecessary allocations, but these results do not prove
Luau parity. Native Node still costs more on these engine-heavy workloads.

[Raw trials, alternating comparisons, controls, commands, validation, limits and source hashes](language-native-call-allocation-results.json).


## Indexed script handles

Embedded Python, CLR and Node now resolve value handles through an indexed store
with generation checks. Freed slots can be reused without reviving expired IDs.
IDs remain exact JavaScript integers; a generation that reaches its limit retires
instead of wrapping. No Lua or Rust addresses cross the language boundary.

Release validation also caught an existing C# lifetime bug: a wrapper could be
finalized after its numeric ID was read but before the engine call finished.
Typed and dynamic calls now retain their receivers and argument graphs through
the operation. Worker reference descriptors retain temporary handles too. A
forced-GC regression exercises both CLR and worker paths. All 654 debug and all
654 release tests pass, with 24 manual tests ignored in each run.

Python's 2,000-callback median moved from 1.433 to 1.201 ms (about 16% less time),
while its Luau control moved from 0.129 to 0.126 ms. Node callback medians moved
from 2.338/2.297 to 2.247/2.211 ms for JavaScript/TypeScript; C# moved from 1.345
to 1.313 ms. The smaller changes should be interpreted cautiously.

Latest release component/command frames:

| Language | Native frame | Paired Luau control |
| --- | ---: | ---: |
| Python | 7.805 ms | 6.034 ms |
| C# | 7.848 ms | 6.249 ms |
| JavaScript | 9.351 ms | 5.774 ms |
| TypeScript | 8.807 ms | 5.922 ms |

Each frame updates 1,000 script components and generates/drains 1,000 rectangle
commands. Rasterization and presentation are excluded. The alternating frame
repeats varied, as did their controls, so these data do not establish a consistent
frame-time improvement across languages or prove Luau parity. The raw report
separates the indexed prototype measurements from the final C# lifetime repair.

[Raw trials, repeated comparisons, validation, commands, limits and source hashes](language-indexed-handles-results.json).


## Direct Node operations

Native JavaScript/TypeScript proxies now pass call, get, set, invocation and
iteration arguments directly to the C++ codec. They skip temporary worker
request objects. Native results also skip the wire descriptor decoder and its
extra array maps, since the codec already returns complete JS values. Ordinary
nonnumeric property names skip the numeric-index regex.

All 654 debug and 654 release tests pass (24 manual tests ignored). The native
regression includes mixed multiple returns, buffers, reference identity, and
local field-result arrays, alongside callbacks, errors, modules and gameplay.

| Release workload | Before | After |
| --- | ---: | ---: |
| JavaScript, 10,000 dependent native calls | 3.008 ms | 2.710 ms |
| TypeScript, 10,000 dependent native calls | 2.720 ms | 2.542 ms |
| TypeScript component/command frame, pooled alternating repeats | 9.288 ms | 8.724 ms |

Luau's native-call control was 0.294 → 0.298 ms. TypeScript frames improved in
each of three alternating pairs; the pooled Luau frame control was 5.813 →
5.775 ms. JavaScript frame medians varied (pooled 11.159 → 10.739 ms), so these
results are not a general frame-rate guarantee.

The initial callback-only microbenchmark regressed: 2.172 → 2.502 ms for
JavaScript and 2.235 → 2.688 ms for TypeScript, per 2,000 callbacks. Longer
600-frame scenes with 2,000 callbacks, discarding the first 100 frames, varied
in direction across alternating production-binary runs. Those runs include the
ECS loop between callbacks and do not resolve callback cost conclusively. The
raw report retains both outcomes; Luau parity remains unproven.

[Raw trials, alternating frames, longer callback scenes, validation, commands and source/binary hashes](language-direct-node-operations-results.json).


## Native Node weak reference cache

V8 sampling attributed about 29% of the callback-heavy profile's self samples to
JavaScript reference/proxy lookup. The native host now resolves repeated handles
through isolate-owned weak V8 references in C++. Hits skip the JavaScript proxy
factory and its WeakRef lookup. Redundant Rust leases batch in C++, using stable
buffers across reentrant release calls. The worker retains its existing path.

All 655 debug and all 655 release tests pass (24 manual tests ignored). A new
64-round forced-GC regression verifies that the cache does not retain discarded
proxies, then recreates proxies for still-live Lua objects. Existing identity,
pending-lease, callback, module, reload and shutdown tests pass too.

| Release workload | Before | After |
| --- | ---: | ---: |
| JavaScript, 2,000 callbacks | 2.158 ms | 1.812 ms |
| TypeScript, 2,000 callbacks | 2.129 ms | 1.954 ms |

The Luau callback control remained 0.148 ms. In two alternating production-binary
runs of the longer 2,000-callback scene, discarding 100 warmup frames, median
callback-phase times moved from 4.107 → 3.650 ms and 4.197 → 3.619 ms (about
11–14% lower). These phases include the ECS loop between callbacks and omit
property work, so they are not whole-game frame times.

The targeted JavaScript proxy/reference self-sample path disappears from the
post-change callback profile. Sampling shares are diagnostic: native/external
work may appear as program/anonymous nodes, and profiled timings are not used as
benchmarks. TypeScript component/command medians decreased in all three
alternating pairs (pooled 8.366 → 8.100 ms); JavaScript frame repeats varied,
including a pooled regression of 8.806 → 9.445 ms. Native-call timings also
varied. The result supports lower reference/callback overhead, not universal
frame improvement or Luau parity.

[Raw measurements, profiles, fixture source, comparisons, validation and source/binary hashes](language-node-weak-cache-results.json).

## Direct native Node callbacks

Registered JS/TS functions now run directly from C++. Scalar returns avoid the private JS dispatcher; complex returns keep the existing encoder and identity/error checks. A GC regression verifies that releasing the Lua callback also releases the C++ and JS function references. C# unload tests now check their own session rather than racing a global count.

All 656 tests passed in debug and release (24 benchmark tests ignored). Three alternating before/after benchmark pairs measured pooled component-frame medians of JS 9.567 → 8.920 ms, TS 7.810 → 7.778 ms, and Luau 5.689 → 5.593 ms. These changes do not establish Luau parity. Raw trial data and scope are in [language-node-direct-callback-results.json](language-node-direct-callback-results.json).

## Direct named native fields

Python attribute access and C#/Node scalar field operations now push the named key together with the table/userdata access. This removes temporary Lua String/Value registry handles and their clones. Metatable getters/setters, bound method metadata, Unicode/NUL names, and distinct numeric/string keys retain their behavior; binary and non-string keys keep the general decoder.

All 670 tests pass in debug and release (24 manual benchmarks ignored). Three alternating release benchmark pairs per runtime measured the following pooled medians for 1,000 components plus 1,000 rectangles. Every entity position, component counter, and rectangle count is verified.

| Language | Before ms/frame | After ms/frame |
| --- | ---: | ---: |
| Luau control | 5.707 | 5.570 |
| Python | 7.778 | 7.400 |
| C# | 7.607 | 7.236 |
| JavaScript | 9.133 | 9.202 |
| TypeScript | 7.896 | 7.591 |

Python/C# medians improved about 4.9%, TS about 3.9%, while JS regressed 0.8% in this sample. The Luau control improved 2.4%, so not all of the observed gain can be assigned to the field change. These results do not establish Luau parity. [Raw trials, validation, and scope](language-named-field-results.json).

In the longer 2,000-callback JavaScript field-update scene, excluding 100 warmup frames, the two alternating pairs measured median callback-phase times of 5.954 → 5.484 ms and 5.957 → 5.774 ms (7.9% and 3.1% faster). Each run contains 500 timed frames and verifies the final position/counter. These are callback-phase timings, not full-frame timings; the shorter component/rectangle JS result above remains unchanged.

## Watching the pipe

Builds without `embedded-python` or `embedded-node` run Python and JavaScript/TypeScript in a separate process. Most of a small call was spent putting each process to sleep and waking it again: an empty round trip took 6.2 µs, against 1.9 µs when both sides watch the pipe. The engine and the workers now watch for up to about 50 µs before sleeping. Python also reuses its JSON encoder and reads and writes the pipe directly.

Measured on 2026-12-22 with the test build described in [runtime-performance.md](runtime-performance.md#3d-frames), as medians of five trials.

| 10,000 dependent engine calls | Before | After |
| --- | ---: | ---: |
| Python | 118.3 ms | 48.0 ms |
| JavaScript | 81.2 ms | 48.1 ms |
| TypeScript | 85.4 ms | 46.9 ms |
| C# (in-process, the default) | 2.9 ms | unchanged |
| Luau | 0.27 ms | unchanged |

On computers with one processor both sides sleep right away as before. The engine watches on Linux and macOS, Python wherever `select.poll` exists, and Node on Linux.
