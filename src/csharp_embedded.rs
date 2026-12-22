//! CLR project adapter with direct native value conversion and engine operations.
pub(crate) use crate::native_runtime::NativeRuntime as EmbeddedCSharp;
#[cfg(test)]
use crate::{csharp_host as host, script_runtime::ScriptRuntime};
#[cfg(test)]
use mlua::Lua;
#[cfg(test)]
use std::rc::Rc;

#[cfg(test)]
mod tests {
    use super::*;
    fn drop_and_check_context(runtime: Rc<EmbeddedCSharp>) {
        let id = runtime.test_session_id();
        drop(runtime);
        assert_eq!(
            host::Host::get().unwrap().collect_session(id),
            0,
            "game context retained after shutdown"
        );
    }
    fn project(code: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("neolove_native_csharp_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("main.cs"), code).unwrap();
        root
    }
    #[test]
    fn native_field_failure_issues_no_unreturned_object_handles() -> mlua::Result<()> {
        let root = project(
            r#"
using System;
using NeoLOVE;
public class Game : IGame {
 public void Start(GameContext game) {
  var counter=(EngineValue)(object)game.Global("handle_count");
  var target=(EngineValue)(object)game.Global("field_target");
  long before=(long)counter.Call(Array.Empty<object>());
  try { Engine.ReadFields(new[] { target },new[] {"good","bad"}); throw new Exception("failure lost"); }
  catch(InvalidOperationException e) when(e.Message.Contains("getter-failure")) { }
  long after=(long)counter.Call(Array.Empty<object>());
  if(before!=after)throw new Exception($"failed field read leaked handles: {before} -> {after}");
  GC.KeepAlive(counter);GC.KeepAlive(target);
 }
}
"#,
        );
        let lua = Lua::new();
        lua.load("field_target = setmetatable({}, { __index=function(_,key) if key=='good' then return {} end; error('getter-failure') end })").exec()?;
        let runtime = EmbeddedCSharp::start(&lua, &root)?;
        let weak = Rc::downgrade(&runtime);
        lua.globals().set(
            "handle_count",
            lua.create_function(move |_, ()| {
                let runtime = weak.upgrade().unwrap();
                let count = runtime.values.borrow().len();
                Ok(count)
            })?,
        )?;
        runtime.run(&root.join("main.cs"))?;
        drop_and_check_context(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_concurrent_instances_share_no_game_statics() {
        let root = project(
            "using NeoLOVE; public class Game : IGame { static int count; public void Start(GameContext game) { game.Global(\"mark\")(++count); } }",
        );
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let root = root.clone();
                std::thread::spawn(move || {
                    let lua = Lua::new();
                    lua.globals()
                        .set(
                            "mark",
                            lua.create_function(|lua, n: i64| lua.globals().set("value", n))
                                .unwrap(),
                        )
                        .unwrap();
                    let runtime = EmbeddedCSharp::start(&lua, &root).unwrap();
                    runtime.run(&root.join("main.cs")).unwrap();
                    assert_eq!(lua.globals().get::<i64>("value").unwrap(), 1);
                    let id = runtime.test_session_id();
                    drop(runtime);
                    id
                })
            })
            .collect();
        for thread in threads {
            let id = thread.join().unwrap();
            assert_eq!(host::Host::get().unwrap().collect_session(id), 0);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "manual native C#/worker/Luau engine-call benchmark"]
    fn benchmark_native_csharp_engine_calls() -> mlua::Result<()> {
        let root = project(
            r#"
using System;
using System.Diagnostics;
using NeoLOVE;
public class Game : IGame {
 public void Start(GameContext game) {
  dynamic step=game.Global("step");
  for(int i=0;i<1000;i++) if((long)step(1)!=2) throw new Exception("warmup");
  string label=(string)game.Global("label");
  Console.Error.WriteLine($"{label} runtime: {System.Runtime.InteropServices.RuntimeInformation.FrameworkDescription}");
  for(int trial=0;trial<5;trial++) {
   long x=0;var timer=Stopwatch.StartNew();
   for(int i=0;i<10000;i++)x=(long)step(x);
   timer.Stop();if(x!=10000)throw new Exception("result");
   Console.Error.WriteLine($"{label} native trial {trial}: {timer.Elapsed.TotalMilliseconds:F3} ms / 10000 calls");
  }
  var typedStep=game.Function("step");
  for(int i=0;i<1000;i++) if(typedStep.Call<long>(1)!=2) throw new Exception("typed warmup");
  for(int trial=0;trial<5;trial++) {
   long x=0;var timer=Stopwatch.StartNew();
   for(int i=0;i<10000;i++)x=typedStep.Call<long>(x);
   timer.Stop();if(x!=10000)throw new Exception("typed result");
   Console.Error.WriteLine($"{label} typed trial {trial}: {timer.Elapsed.TotalMilliseconds:F3} ms / 10000 calls");
  }
  var boundStep=game.Function<long,long>("step");
  for(int i=0;i<1000;i++) if(boundStep.Invoke(1)!=2) throw new Exception("bound warmup");
  for(int trial=0;trial<5;trial++) {
   long x=0;var timer=Stopwatch.StartNew();
   for(int i=0;i<10000;i++)x=boundStep.Invoke(x);
   timer.Stop();if(x!=10000)throw new Exception("bound result");
   Console.Error.WriteLine($"{label} bound trial {trial}: {timer.Elapsed.TotalMilliseconds:F3} ms / 10000 calls");
  }
  game.Global("install")((Func<object,object,double,double>)((entity,state,dt)=>dt*2));
 }
}
"#,
        );
        let lua = Lua::new();
        lua.globals()
            .set("step", lua.create_function(|_, n: i64| Ok(n + 1))?)?;
        lua.globals().set(
            "install",
            lua.create_function(|lua, update: mlua::Function| lua.globals().set("update", update))?,
        )?;
        let luau = lua
            .load("local step=step; local x=0; for i=1,10000 do x=step(x) end; return x")
            .into_function()?;
        assert_eq!(luau.call::<i64>(())?, 10000);
        for trial in 0..5 {
            let start = std::time::Instant::now();
            assert_eq!(luau.call::<i64>(())?, 10000);
            println!(
                "Luau native trial {trial}: {:.3} ms / 10000 calls",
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
        for native in [false, true] {
            let label = if native { "Embedded C#" } else { "Worker C#" };
            lua.globals().set("label", label)?;
            let runtime = if native {
                crate::script_runtime::ProjectRuntime::CSharp(EmbeddedCSharp::start(&lua, &root)?)
            } else {
                crate::script_runtime::ProjectRuntime::Worker(ScriptRuntime::start_csharp(
                    &lua, &root,
                )?)
            };
            runtime.run(&lua, &root.join("main.cs"))?;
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
        }
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_calls_without_dlr_unload() -> mlua::Result<()> {
        let root = project(
            "using NeoLOVE; public class Game : IGame { public void Start(GameContext game) { var function=(EngineValue)(object)game.Global(\"mark\"); function.Call(new object[] { 1 }); } }",
        );
        let lua = Lua::new();
        lua.globals()
            .set("mark", lua.create_function(|_, _: i64| Ok(()))?)?;
        let runtime = EmbeddedCSharp::start(&lua, &root)?;
        runtime.run(&root.join("main.cs"))?;
        drop_and_check_context(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
    #[test]
    fn csharp_receivers_and_arguments_stay_alive_during_forced_collection() -> mlua::Result<()> {
        let root = project(
            r#"
using System;
using System.Collections.Generic;
using NeoLOVE;
public class CollectingArgument {
 readonly GameContext game;
 public CollectingArgument(GameContext game) { this.game = game; }
 public object Handle => (EngineValue)(object)game.Global("echo");
 public object Value { get { GC.Collect(); GC.WaitForPendingFinalizers(); return 1; } }
}
public class Game : IGame {
 public void Start(GameContext game) {
  for (int i=0; i<64; i++) {
   var function=(EngineValue)(object)game.Global("echo");
   dynamic returned = function.Call(new CollectingArgument(game));
   if ((long)returned.Handle(42) != 42) throw new Exception("temporary argument handle");
   var entity=new Entity((EngineValue)(object)game.Global("object"));
   entity.Set("argument", new CollectingArgument(game));
   entity.X = i;
   if (entity.X != i) throw new Exception("typed field after GC");
   Engine.CallMany((EngineValue)(object)game.Global("echo"), new[] { new object[] { new CollectingArgument(game) } });
   Engine.InvokeMany((EngineValue)(object)game.Global("object"), "echo", new[] { new object[] { new CollectingArgument(game) } });
   var typed=game.Function<long,long>("echo");
   if (typed.Invoke(42) != 42) throw new Exception("typed function after GC");
   GC.KeepAlive(entity);
  }
 }
}
"#,
        );
        let lua = Lua::new();
        lua.load("object = {x=0}; function echo(value) return value end; function object.echo(value) return value end").exec()?;
        let runtime = EmbeddedCSharp::start(&lua, &root)?;
        runtime.run(&root.join("main.cs"))?;
        drop_and_check_context(runtime);
        let worker = ScriptRuntime::start_csharp(&lua, &root)?;
        worker.run(&lua, &root.join("main.cs"))?;
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn native_empty_context_unloads() -> mlua::Result<()> {
        let root = project(
            "using NeoLOVE; public class Game : IGame { public void Start(GameContext game) {} }",
        );
        let runtime = EmbeddedCSharp::start(&Lua::new(), &root)?;
        drop_and_check_context(runtime);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
    #[test]
    fn native_values_callbacks_batches_and_lifetimes() -> mlua::Result<()> {
        let root = project(
            r#"
using System;
using System.Collections.Generic;
using NeoLOVE;
public class Game : IGame {
 public void Start(GameContext game) {
  dynamic echo = game.Global("echo"), call = game.Global("call"), obj = game.Global("object");
  if ((string)echo("") != "" || (string)echo("🌏é\n\0") != "🌏é\n\0") throw new Exception("strings");
  byte[] bytes = new byte[256 * 1024]; for (int i=0;i<bytes.Length;i++) bytes[i]=(byte)i;
  byte[] returned = (byte[])echo(bytes); if (!bytes.AsSpan().SequenceEqual(returned)) throw new Exception("buffer");
  if (!double.IsNaN((double)echo(double.NaN))) throw new Exception("NaN");
  dynamic record = echo(new Dictionary<object,object> { ["name"]="data", [3]=false });
  if ((string)record.name != "data" || (bool)record[3] != false) throw new Exception("record");
  if ((long)call((Func<long,long>)(n => n*2),21) != 42) throw new Exception("nested callback");
  object[] tuple = call((Func<(long,object,long)>)(() => (3,null,5)));
  if (tuple.Length != 3 || (long)tuple[0]!=3 || tuple[1]!=null || (long)tuple[2]!=5) throw new Exception("returns");
  dynamic arrayResult = call((Func<object[]>)(() => new object[] {3,5}));
  if ((long)arrayResult[1]!=3 || (long)arrayResult[2]!=5) throw new Exception("array result mistaken for multiple returns");
  if (call((Action)(() => {})) != null) throw new Exception("void return");
  try { call((Action)(() => throw new Exception("nested-native-failure"))); throw new Exception("lost failure"); }
  catch (InvalidOperationException e) when (e.Message.Contains("nested-native-failure")) { }
  dynamic method = obj.move;
  if ((long)method(2) != 3) throw new Exception("bound method");
  var fields = Engine.ReadFields(new[] {(EngineValue)obj}, new[] {"x","flag","missing","x"});
  if ((long)fields[0][0]!=3 || (bool)fields[0][1]!=true || fields[0][2]!=null || (long)fields[0][3]!=3) throw new Exception("fields");
  fields[0][0]=100;
  if ((long)obj.x!=3) throw new Exception("snapshot");
  Engine.WriteFields(new[] {(EngineValue)obj},new[] {"x","flag"},new[] {new object[] {5,false}});
  Engine.InvokeMany((EngineValue)obj,"move",new[] {new object[] {1},new object[] {2}});
  if ((long)obj.x!=8 || (bool)obj.flag!=false) throw new Exception("writes/bulk");
  Engine.CallMany((EngineValue)game.Global("record"),new[] {new object[] {1},new object[] {2}});
  try { Engine.CallMany((EngineValue)game.Global("fail"),new[] {new object[] {1},new object[] {2},new object[] {3}}); }
  catch (InvalidOperationException e) when (e.Message.Contains("index 1")) { }
  var cycle = new Dictionary<string,object>(); cycle["self"]=cycle;
  try { echo(cycle); throw new Exception("cycle accepted"); } catch (ArgumentException) { }
  game.Global("install")((Func<long,long>)(n => n+1));
  int errors=0;
  var thread=new System.Threading.Thread(() => { try { echo(1); } catch (InvalidOperationException) { errors++; } });
  thread.Start();thread.Join(); if(errors!=1) throw new Exception("thread affinity");
 }
}
"#,
        );
        let lua = Lua::new();
        lua.load(
            r#"
            object = {x=1,flag=true,__neolove_bound_methods={move=true}}
            function object:move(n) self.x+=n; return self.x end
            function echo(v) return v end
            function call(callback, ...) return callback(...) end
            events={}; function record(n) table.insert(events,n) end
            function fail(n) if n==2 then error('bulk-failure') end; record(n) end
            function install(callback) saved=callback end
        "#,
        )
        .exec()?;
        let runtime = EmbeddedCSharp::start(&lua, &root)?;
        runtime.run(&root.join("main.cs"))?;
        let callback: mlua::Function = lua.globals().get("saved")?;
        assert_eq!(callback.call::<i64>(41)?, 42);
        lua.load("assert(#events==3 and events[1]==1 and events[2]==2 and events[3]==1)")
            .exec()?;
        let id = runtime.test_session_id();
        drop(runtime);
        assert!(
            callback
                .call::<i64>(1)
                .unwrap_err()
                .to_string()
                .contains("runtime stopped")
        );
        assert_eq!(
            host::Host::get().unwrap().collect_session(id),
            0,
            "game context retained after shutdown"
        );
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
    #[test]
    fn native_game_statics_are_isolated_and_reloads_read_new_sources() -> mlua::Result<()> {
        let root = project(
            r#"using NeoLOVE; public class Game : IGame { static int starts; public void Start(GameContext game) { game.Global("mark") (++starts); } }"#,
        );
        let first = Lua::new();
        let second = Lua::new();
        for lua in [&first, &second] {
            lua.globals().set(
                "mark",
                lua.create_function(|lua, value: i64| lua.globals().set("value", value))?,
            )?;
        }
        let a = EmbeddedCSharp::start(&first, &root)?;
        a.run(&root.join("main.cs"))?;
        let b = EmbeddedCSharp::start(&second, &root)?;
        b.run(&root.join("main.cs"))?;
        assert_eq!(first.globals().get::<i64>("value")?, 1);
        assert_eq!(second.globals().get::<i64>("value")?, 1);
        // Keep both old assemblies alive while recompiling the same output.
        std::fs::write(root.join("main.cs"),"using NeoLOVE; public class Game : IGame { public void Start(GameContext game) { game.Global(\"mark\")(99); } }").unwrap();
        let c = EmbeddedCSharp::start(&first, &root)?;
        c.run(&root.join("main.cs"))?;
        assert_eq!(first.globals().get::<i64>("value")?, 99);
        drop_and_check_context(a);
        drop_and_check_context(b);
        drop_and_check_context(c);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}
