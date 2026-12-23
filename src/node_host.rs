//! Node's C++ embedding API, kept behind a small C ABI.
use crate::native_runtime::NativeValue;
use std::{
    ffi::{CStr, CString, c_char},
    path::Path,
    sync::{Arc, OnceLock},
};
#[repr(C)]
#[derive(Default)]
struct Session {
    id: u64,
    dispatch: usize,
    error: *mut c_char,
}
#[link(name = "neolove_node_host", kind = "static")]
#[link(name = "node")]
#[cfg_attr(not(windows), link(name = "uv"))]
unsafe extern "C" {
    fn neolove_node_initialize(error: *mut *mut c_char) -> i32;
    fn neolove_node_open(
        root: *const c_char,
        source: *const c_char,
        context: u64,
        callback: usize,
        session: *mut Session,
    );
    fn neolove_node_close(session: u64);
    fn neolove_node_error_free(error: *mut c_char);
}
pub(crate) struct Host;
static HOST: OnceLock<Result<Arc<Host>, String>> = OnceLock::new();
unsafe fn error_text(error: *mut c_char) -> String {
    if error.is_null() {
        return "Node embedding failed".into();
    }
    let text = unsafe { CStr::from_ptr(error) }
        .to_string_lossy()
        .into_owned();
    unsafe {
        neolove_node_error_free(error);
    }
    text
}
impl Host {
    pub(crate) fn get() -> Result<Arc<Self>, String> {
        HOST.get_or_init(|| {
            let mut error = std::ptr::null_mut();
            // SAFETY: the host copies all input data, and owns error strings.
            if unsafe { neolove_node_initialize(&mut error) } != 0 {
                Err(unsafe { error_text(error) })
            } else {
                Ok(Arc::new(Self))
            }
        })
        .clone()
    }
    pub(crate) fn open(
        &self,
        root: &Path,
        context: u64,
        callback: usize,
    ) -> Result<(u64, usize), String> {
        let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
        let root = CString::new(root.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let bootstrap =
            CString::new(include_str!("javascript_worker.cjs")).map_err(|e| e.to_string())?;
        let mut session = Session::default();
        // SAFETY: the synchronous bootstrap borrows these strings only for this call.
        unsafe {
            neolove_node_open(
                root.as_ptr(),
                bootstrap.as_ptr(),
                context,
                callback,
                &mut session,
            );
        }
        if !session.error.is_null() {
            return Err(unsafe { error_text(session.error) });
        }
        if session.id == 0 || session.dispatch == 0 {
            return Err("Node returned an empty session".into());
        }
        Ok((session.id, session.dispatch))
    }
    pub(crate) fn close(&self, session: u64) {
        unsafe {
            neolove_node_close(session);
        }
    }
}
// Ensure native ABI changes cannot silently diverge on common desktop targets.
const _: () = assert!(
    std::mem::size_of::<NativeValue>()
        == if cfg!(target_pointer_width = "64") {
            48
        } else {
            40
        }
);

#[cfg(test)]
mod tests {
    use crate::native_runtime::NativeRuntime;
    use mlua::{Lua, Value};
    use std::{path::PathBuf, rc::Rc};

    fn project(code: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("neolove_native_node_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("main.js"), code).unwrap();
        root
    }

    #[test]
    fn native_node_batches_use_live_members_and_reentrant_callbacks() -> mlua::Result<()> {
        let root = project(
            r#"
            const assert = require('node:assert/strict');
            const neo = neolove;
            neo.callMany(neo.record, [[1], [2]]);
            neo.invokeMany(neo.object, 'move', [[3], [4]]);
            neo.callMany(neo.invoke, [[() => neo.callMany(neo.record, [[5]])]]);
            assert.throws(() => neo.callMany(neo.record, [[6], [-1], [100]]), /index 1/);
            const object = neo.object;
            neo.writeFields([object, object], ['x', 'flag'], [[10, false], [12, true]]);
            assert.deepEqual(neo.readFields([object], ['x', 'flag', 'missing']), [[12, true, null]]);
            neo.writeFields([object], ['callback'], [[() => object.x]]);
            assert.equal(object.callback(), 12);
            const saved = object.move;
            object.move = (self, amount) => { self.x += amount * 2; };
            neo.callMany(saved, [[2]]);
            assert.equal(object.x, 16);
            assert.deepEqual([...object.values], [10, 20]);
            assert.deepEqual([...neo.echo(new Uint8Array([255, 0, 128]))], [255, 0, 128]);
            assert.equal(neo.echo(Infinity), Infinity);
            assert.ok(Number.isNaN(neo.echo(NaN)));
            assert.equal(neo.echo(9007199254740991), 9007199254740991);
            const multiple = neo.multiple();
            assert.equal(multiple[0], 7);
            assert.equal(multiple[1], object);
            assert.deepEqual([...multiple[2]], [255, 0]);
            assert.equal(multiple[3], false);
            const rows = neo.readFields([object], ['link', 'blob']);
            assert.equal(rows[0][0], object);
            assert.deepEqual([...rows[0][1]], [255, 0]);
            rows[0][0] = null;
            assert.equal(object.link, object); // rows are local copies
            assert.equal(neo.invoke_values((entity, bytes, values, flag, infinite) => {
                assert.equal(entity, object);
                assert.deepEqual([...bytes], [255, 0]);
                assert.deepEqual([...values], [10, 20]);
                assert.equal(flag, false);
                assert.equal(infinite, Infinity);
                return entity;
            }), object);
        "#,
        );
        let lua = Lua::new();
        lua.load(r#"
            calls = {}
            function record(value) if value < 0 then error('record failure') end; table.insert(calls, value) end
            function invoke(callback) return callback() end
            function invoke_values(callback) return callback(object, string.char(255,0), {10,20}, false, math.huge) end
            function echo(value) return value end
            object = {x = 0, values = {10,20}, __neolove_bound_methods = {move = true}}
            function object:move(value) record(value); self.x += value end
            object.link = object
            object.blob = string.char(255, 0)
            function multiple() return 7, object, string.char(255, 0), false end
        "#).exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        assert_eq!(
            lua.load("return calls")
                .eval::<mlua::Table>()?
                .sequence_values::<i64>()
                .collect::<mlua::Result<Vec<_>>>()?,
            vec![1, 2, 3, 4, 5, 6]
        );
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_node_modules_isolation_event_loop_and_shutdown() -> mlua::Result<()> {
        let root = project(
            r#"
            const assert = require('node:assert/strict');
            const fs = require('node:fs');
            const crypto = require('node:crypto');
            const zlib = require('node:zlib');
            const helper = require('./helper.cjs');
            assert.equal(helper.count++, 0);
            assert.equal(crypto.createHash('sha256').update('test').digest('hex').length, 64);
            assert.equal(zlib.gunzipSync(zlib.gzipSync('hello')).toString(), 'hello');
            assert.equal(require('local-package'), 42);
            if (process.platform !== 'win32') assert.equal(require('./addon.node').answer(), 42);
            assert.equal(fs.readFileSync(require('node:path').join(__dirname, 'asset.txt'), 'utf8'), 'asset');
            neolove.hold(() => ++helper.count);
            process.nextTick(() => neolove.object.nextTick = true);
            Promise.resolve().then(() => neolove.object.promise = true);
            setTimeout(() => neolove.object.timer = true, 0);
            setImmediate(() => neolove.object.immediate = true);
            fs.readFile(require('node:path').join(__dirname, 'asset.txt'), 'utf8', (error, value) => {
                if (error) throw error;
                neolove.object.file = value;
            });
        "#,
        );
        std::fs::write(root.join("helper.cjs"), "module.exports = {count: 0};").unwrap();
        std::fs::write(root.join("asset.txt"), "asset").unwrap();
        let package = root.join("node_modules/local-package");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("index.js"), "module.exports = 42;").unwrap();
        #[cfg(unix)]
        {
            std::fs::write(root.join("addon.c"), r#"
#include <node_api.h>
static napi_value answer(napi_env env, napi_callback_info info) {
    napi_value result; napi_create_int32(env, 42, &result); return result;
}
NAPI_MODULE_INIT() {
    napi_value function; napi_create_function(env, "answer", NAPI_AUTO_LENGTH, answer, NULL, &function);
    napi_set_named_property(env, exports, "answer", function); return exports;
}
"#).unwrap();
            let include = std::env::var_os("NEOLOVE_NODE_INCLUDE_DIR")
                .unwrap_or_else(|| "/usr/include/node".into());
            let mut compiler = std::process::Command::new("cc");
            compiler
                .args(["-shared", "-fPIC", "-I"])
                .arg(include)
                .arg(root.join("addon.c"))
                .arg("-o")
                .arg(root.join("addon.node"));
            #[cfg(target_os = "macos")]
            compiler.args(["-undefined", "dynamic_lookup"]);
            let output = compiler.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let mut runtimes = Vec::new();
        let mut states = Vec::new();
        for _ in 0..2 {
            let lua = Lua::new();
            lua.load("object = {}; function hold(callback) held = callback end")
                .exec()?;
            let runtime = NativeRuntime::start_javascript(&lua, &root)?;
            runtime.run(&root.join("main.js"))?;
            for _ in 0..100 {
                runtime.tick()?;
                if lua
                    .load("return object.file == 'asset' and object.timer and object.immediate")
                    .eval::<bool>()?
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            lua.load("assert(object.promise and object.nextTick and object.timer and object.immediate and object.file == 'asset'); assert(held() == 2)").exec()?;
            states.push(lua);
            runtimes.push(runtime);
        }
        let weak = Rc::downgrade(&runtimes[0]);
        drop(runtimes);
        assert!(weak.upgrade().is_none());
        for lua in states {
            assert!(
                lua.load("held()")
                    .exec()
                    .unwrap_err()
                    .to_string()
                    .contains("runtime stopped")
            );
        }
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_node_reference_cache_survives_collection_and_recreates_live_lua_objects()
    -> mlua::Result<()> {
        let root = project(
            r#"
require('node:v8').setFlagsFromString('--expose_gc');
const gc = require('node:vm').runInNewContext('gc');
const fetch = neolove.fetch;
let previous;
neolove.install(collect => {
    if (collect) {
        gc();
        if (previous.deref() !== undefined) throw new Error('native cache retained a dead proxy');
        return 0;
    }
    const object = fetch();
    previous = new WeakRef(object);
    object.x += 1;
    return object.x;
});
"#,
        );
        let lua = Lua::new();
        lua.load("object = {x=0}; function fetch() return object end; function install(callback) held = callback end").exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        let callback: mlua::Function = lua.globals().get("held")?;
        for expected in 1..=64 {
            assert_eq!(callback.call::<i64>(false)?, expected);
            runtime.tick()?;
            assert_eq!(callback.call::<i64>(true)?, 0);
            runtime.tick()?;
        }
        assert_eq!(lua.load("return object.x").eval::<i64>()?, 64);
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_node_direct_callbacks_release_functions_after_the_lua_lease_ends() -> mlua::Result<()>
    {
        let root = project(
            r#"
require('node:v8').setFlagsFromString('--expose_gc');
const gc = require('node:vm').runInNewContext('gc');
let callback = () => 123;
const weak = new WeakRef(callback);
neolove.install(callback);
callback = null;
neolove.install_check(() => { gc(); return weak.deref() === undefined; });
"#,
        );
        let lua = Lua::new();
        lua.load("function install(callback) held = callback end; function install_check(callback) check = callback end").exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        let callback: mlua::Function = lua.globals().get("held")?;
        assert_eq!(callback.call::<i64>(())?, 123);
        drop(callback);
        lua.globals().set("held", Value::Nil)?;
        lua.gc_collect()?;
        runtime.tick()?;
        let check: mlua::Function = lua.globals().get("check")?;
        assert!(check.call::<bool>(())?);
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_node_errors_exit_and_reload_leave_the_engine_alive() -> mlua::Result<()> {
        let root = project("throw new Error('native-js-stack-test');");
        let lua = Lua::new();
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        let error = runtime.run(&root.join("main.js")).unwrap_err().to_string();
        assert!(
            error.contains("native-js-stack-test") && error.contains("main.js"),
            "{error}"
        );
        drop(runtime);
        std::fs::write(root.join("main.js"), "process.exit(7);").unwrap();
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        assert!(runtime.run(&root.join("main.js")).is_err());
        assert!(runtime.tick().is_err());
        drop(runtime);
        std::fs::write(root.join("main.js"), "neolove.object.answer = 42;").unwrap();
        lua.load("object = {}").exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        assert_eq!(lua.load("return object.answer").eval::<i64>()?, 42);
        // Failed argument encoding and callback errors must not poison the host.
        std::fs::write(root.join("more.js"), r#"
            const assert = require('node:assert/strict');
            assert.throws(() => neolove.echo(Promise.resolve(1)), /synchronous/);
            const cycle = {}; cycle.self = cycle;
            assert.throws(() => neolove.echo(cycle), /Cyclic/);
            assert.throws(() => neolove.invoke(() => { throw new Error('callback-failure'); }), /callback-failure/);
            assert.throws(() => neolove.invoke(() => Promise.resolve(1)), /synchronous/);
            assert.equal(neolove.echo('ok'), 'ok');
        "#).unwrap();
        lua.globals()
            .set("echo", lua.create_function(|_, value: Value| Ok(value))?)?;
        lua.load("function invoke(callback) return callback() end")
            .exec()?;
        runtime.run(&root.join("more.js"))?;
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_node_small_and_large_arguments_preserve_lengths_keys_and_results() -> mlua::Result<()>
    {
        let root = project(
            r#"
const assert = require('node:assert/strict');
const object = neolove.object;
for (const key of ['x', '', 'nul\0é😀', '😀'.repeat(256)]) {
    object[key] = 42;
    assert.equal(object[key], 42);
}
for (let count = 0; count <= 12; count++) {
    const values = Array.from({length: count}, (_, i) => i + 1);
    assert.equal(neolove.sum(...values), count * (count + 1) / 2);
    neolove.install(count, function() { return [arguments.length, ...arguments]; });
}
neolove.install(20, (entity, state, dt) => {
    entity.x += dt;
    state.frames += 1;
    return state.frames;
});
"#,
        );
        let lua = Lua::new();
        lua.load("object = {}; held = {}; function install(id, callback) held[id] = callback end; function sum(...) local n=0; for _,v in {...} do n+=v end; return n end").exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        let held: mlua::Table = lua.globals().get("held")?;
        for count in 0..=12 {
            let callback: mlua::Function = held.get(count)?;
            let args: mlua::MultiValue = (1..=count).map(mlua::Value::Integer).collect();
            let result: mlua::Table = callback.call(args)?;
            assert_eq!(result.raw_len(), count as usize + 1);
            assert_eq!(result.get::<i64>(1)?, count);
            for index in 1..=count {
                assert_eq!(result.get::<i64>(index + 1)?, index);
            }
        }
        let entity = lua.create_table()?;
        entity.set("x", 0.0)?;
        let state = lua.create_table()?;
        state.set("frames", 0)?;
        let update: mlua::Function = held.get(20)?;
        for expected in 1..=1000 {
            assert_eq!(
                update.call::<i64>((entity.clone(), state.clone(), 0.25))?,
                expected
            );
        }
        assert_eq!(entity.get::<f64>("x")?, 250.0);
        runtime.tick()?;
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    #[ignore = "manual native Node/worker/Luau engine-call and callback benchmark"]
    fn benchmark_native_node_calls_and_callbacks() -> mlua::Result<()> {
        use crate::script_runtime::{ProjectRuntime, ScriptRuntime};
        let root = project(
            r#"
const step = neolove.step;
const label = neolove.label;
for (let i = 0; i < 1000; i++) if (step(1) !== 2) throw new Error('warmup');
for (let trial = 0; trial < 5; trial++) {
    let value = 0; const start = performance.now();
    for (let i = 0; i < 10000; i++) value = step(value);
    const elapsed = performance.now() - start;
    if (value !== 10000) throw new Error('result');
    process.stderr.write(`${label} call trial ${trial}: ${elapsed.toFixed(3)} ms / 10000 calls\n`);
}
neolove.install((entity, state, dt) => dt * 2);
"#,
        );
        std::fs::copy(root.join("main.js"), root.join("main.ts")).unwrap();
        let lua = Lua::new();
        lua.globals()
            .set("step", lua.create_function(|_, n: i64| Ok(n + 1))?)?;
        lua.globals().set(
            "install",
            lua.create_function(|lua, callback: mlua::Function| {
                lua.globals().set("update", callback)
            })?,
        )?;
        let luau = lua
            .load("local step=step; local x=0; for i=1,10000 do x=step(x) end; return x")
            .into_function()?;
        assert_eq!(luau.call::<i64>(())?, 10000);
        for trial in 0..5 {
            let start = std::time::Instant::now();
            assert_eq!(luau.call::<i64>(())?, 10000);
            println!(
                "Luau call trial {trial}: {:.3} ms / 10000 calls",
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
        let entity = crate::window::create_entity_table(&lua, "callback", 0., 0., None)?;
        let state = lua.create_table()?;
        let luau = lua
            .load("return function(entity,state,dt) return dt*2 end")
            .eval::<mlua::Function>()?;
        for trial in 0..6 {
            let start = std::time::Instant::now();
            for _ in 0..2000 {
                assert_eq!(
                    luau.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                    0.5
                );
            }
            if trial > 0 {
                println!(
                    "Luau callback trial {trial}: {:.3} ms / 2000 callbacks",
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        for extension in ["js", "ts"] {
            for native in [false, true] {
                let label = format!("{} {extension}", if native { "Embedded" } else { "Worker" });
                lua.globals().set("label", label.clone())?;
                let runtime = if native {
                    ProjectRuntime::Node(NativeRuntime::start_javascript(&lua, &root)?)
                } else {
                    ProjectRuntime::Worker(ScriptRuntime::start_javascript(&lua, &root)?)
                };
                runtime.run(&lua, &root.join(format!("main.{extension}")))?;
                let callback: mlua::Function = lua.globals().get("update")?;
                for trial in 0..6 {
                    let start = std::time::Instant::now();
                    for _ in 0..2000 {
                        assert_eq!(
                            callback.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                            0.5
                        );
                    }
                    if trial > 0 {
                        println!(
                            "{label} callback trial {trial}: {:.3} ms / 2000 callbacks",
                            start.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                }
                drop(runtime);
            }
        }
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}
