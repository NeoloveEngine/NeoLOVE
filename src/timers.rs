//! Delayed and repeating callbacks that follow game time: they stop while the
//! game does, and end with the entity they belong to.
use mlua::{Function, Lua, Table, UserData, UserDataMethods, Value};
use std::cell::RefCell;
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};
use std::rc::Rc;

/// How often one timer may run in one frame. After a long stall it continues
/// from the present instead of holding up the game further.
const MAX_RUNS_PER_FRAME: u32 = 100;
/// Frame times are added up, so a sum can end just before the exact time.
const EPSILON: f64 = 1e-9;

struct Timer {
    callback: Function,
    owner: Option<Table>,
    due: f64,
    interval: Option<f64>,
    runs_left: Option<u64>,
    /// Time that was left when the timer was paused.
    paused: Option<f64>,
}

#[derive(Default)]
struct Timers {
    now: f64,
    next_id: u64,
    live: HashMap<u64, Timer>,
}

type Shared = Rc<RefCell<Timers>>;

/// A timer that is due in this frame, ordered by time and then by age.
#[derive(PartialEq)]
struct Due {
    time: f64,
    id: u64,
    runs: u32,
}
impl Eq for Due {}
impl Ord for Due {
    fn cmp(&self, other: &Self) -> Ordering {
        self.time
            .total_cmp(&other.time)
            .then_with(|| self.id.cmp(&other.id))
    }
}
impl PartialOrd for Due {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Timers {
    fn pause(&mut self, id: u64) -> bool {
        let now = self.now;
        match self.live.get_mut(&id) {
            Some(timer) if timer.paused.is_none() => {
                timer.paused = Some((timer.due - now).max(0.0));
                true
            }
            _ => false,
        }
    }

    fn resume(&mut self, id: u64) -> bool {
        let now = self.now;
        let Some(timer) = self.live.get_mut(&id) else {
            return false;
        };
        let Some(left) = timer.paused.take() else {
            return false;
        };
        timer.due = now + left;
        true
    }

    /// Prepares the next run of a due timer. `None` if it was cancelled, paused
    /// or moved since it was found to be due.
    fn take_run(&mut self, due: &Due, frame_end: f64) -> Option<Function> {
        let timer = self.live.get_mut(&due.id)?;
        if timer.paused.is_some() || timer.due != due.time {
            return None;
        }
        self.now = due.time;
        let callback = timer.callback.clone();
        let last = match (&mut timer.runs_left, timer.interval) {
            (_, None) => true,
            (Some(left), _) => {
                *left -= 1;
                *left == 0
            }
            (None, _) => false,
        };
        if last {
            self.live.remove(&due.id);
        } else if let Some(interval) = timer.interval {
            timer.due = if due.runs + 1 >= MAX_RUNS_PER_FRAME {
                frame_end + interval
            } else {
                due.time + interval
            };
        }
        Some(callback)
    }
}

fn is_deleted(owner: &Option<Table>) -> bool {
    owner.as_ref().is_some_and(|owner| {
        owner
            .raw_get::<Option<bool>>("__neolove_deleting")
            .is_ok_and(|deleting| deleting == Some(true))
    })
}

/// Advances game time and runs every callback that is due, in order. Timers
/// started by a callback wait for the next frame at least.
pub(crate) fn update(lua: &Lua, dt: f64) -> mlua::Result<()> {
    let Some(timers) = lua
        .app_data_ref::<Shared>()
        .map(|timers| Rc::clone(&timers))
    else {
        return Ok(());
    };
    if !dt.is_finite() || dt <= 0.0 {
        return Ok(());
    }
    let mut state = timers.borrow_mut();
    let end = state.now + dt;
    if state.live.is_empty() {
        state.now = end;
        return Ok(());
    }
    state.live.retain(|_, timer| !is_deleted(&timer.owner));
    let limit = end + EPSILON;
    let mut queue: BinaryHeap<_> = state
        .live
        .iter()
        .filter(|(_, timer)| timer.paused.is_none() && timer.due <= limit)
        .map(|(&id, timer)| {
            Reverse(Due {
                time: timer.due,
                id,
                runs: 0,
            })
        })
        .collect();
    drop(state);

    let mut result = Ok(());
    while let Some(Reverse(due)) = queue.pop() {
        let mut state = timers.borrow_mut();
        // An earlier callback may have deleted the entity.
        if state
            .live
            .get(&due.id)
            .is_some_and(|timer| is_deleted(&timer.owner))
        {
            state.live.remove(&due.id);
        }
        let Some(callback) = state.take_run(&due, end) else {
            continue;
        };
        drop(state);
        result = callback.call::<()>(());
        if result.is_err() {
            break;
        }
        if let Some(timer) = timers.borrow().live.get(&due.id)
            && timer.paused.is_none()
            && timer.due <= limit
        {
            queue.push(Reverse(Due {
                time: timer.due,
                id: due.id,
                runs: due.runs + 1,
            }));
        }
    }
    timers.borrow_mut().now = end;
    result
}

struct TimerHandle {
    id: u64,
    timers: Shared,
}

impl UserData for TimerHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("cancel", |_, this, ()| {
            Ok(this.timers.borrow_mut().live.remove(&this.id).is_some())
        });
        methods.add_method("pause", |_, this, ()| {
            Ok(this.timers.borrow_mut().pause(this.id))
        });
        methods.add_method("resume", |_, this, ()| {
            Ok(this.timers.borrow_mut().resume(this.id))
        });
        methods.add_method("isDone", |_, this, ()| {
            let timers = this.timers.borrow();
            Ok(timers
                .live
                .get(&this.id)
                .is_none_or(|timer| is_deleted(&timer.owner)))
        });
        methods.add_method("isPaused", |_, this, ()| {
            let timers = this.timers.borrow();
            Ok(timers
                .live
                .get(&this.id)
                .is_some_and(|timer| timer.paused.is_some()))
        });
        methods.add_method("remaining", |_, this, ()| {
            let timers = this.timers.borrow();
            Ok(timers.live.get(&this.id).map_or(0.0, |timer| {
                timer
                    .paused
                    .unwrap_or_else(|| (timer.due - timers.now).max(0.0))
            }))
        });
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Number(value) => Some(*value),
        _ => None,
    }
}

fn callback(function: &str, value: Value) -> mlua::Result<Function> {
    match value {
        Value::Function(callback) => Ok(callback),
        other => Err(mlua::Error::external(format!(
            "{function} needs a callback function, got {}",
            crate::lua_error::type_name(&other)
        ))),
    }
}

fn owner(function: &str, value: Value) -> mlua::Result<Option<Table>> {
    match value {
        Value::Nil => Ok(None),
        Value::Table(entity) if entity.raw_get::<Value>("components")?.is_table() => {
            Ok(Some(entity))
        }
        _ => Err(mlua::Error::external(format!(
            "{function}: owner must be an entity"
        ))),
    }
}

fn start(timers: &Shared, timer: Timer) -> TimerHandle {
    let mut state = timers.borrow_mut();
    let id = state.next_id;
    state.next_id += 1;
    let due = state.now + timer.due;
    state.live.insert(id, Timer { due, ..timer });
    TimerHandle {
        id,
        timers: Rc::clone(timers),
    }
}

pub(crate) fn add_timers_module(lua: &Lua) -> mlua::Result<()> {
    let timers = Shared::default();
    lua.set_app_data(Rc::clone(&timers));
    let module = lua.create_table()?;

    let shared = Rc::clone(&timers);
    module.set(
        "after",
        lua.create_function(move |_, (seconds, action, entity): (Value, Value, Value)| {
            let seconds = number(&seconds)
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .ok_or_else(|| {
                    mlua::Error::external("timers.after: seconds must be a number of at least 0")
                })?;
            Ok(start(
                &shared,
                Timer {
                    callback: callback("timers.after", action)?,
                    owner: owner("timers.after", entity)?,
                    due: seconds,
                    interval: None,
                    runs_left: None,
                    paused: None,
                },
            ))
        })?,
    )?;

    let shared = Rc::clone(&timers);
    module.set(
        "every",
        lua.create_function(
            move |_, (seconds, action, count, entity): (Value, Value, Value, Value)| {
                let seconds = number(&seconds)
                    .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                    .ok_or_else(|| {
                        mlua::Error::external("timers.every: seconds must be a number above 0")
                    })?;
                let runs_left = match &count {
                    Value::Nil => None,
                    count => Some(
                        number(count)
                            .filter(|count| *count >= 1.0 && *count <= 1e15 && count.fract() == 0.0)
                            .ok_or_else(|| {
                                mlua::Error::external(
                                    "timers.every: count must be a whole number of at least 1",
                                )
                            })? as u64,
                    ),
                };
                Ok(start(
                    &shared,
                    Timer {
                        callback: callback("timers.every", action)?,
                        owner: owner("timers.every", entity)?,
                        due: seconds,
                        interval: Some(seconds),
                        runs_left,
                        paused: None,
                    },
                ))
            },
        )?,
    )?;

    let shared = Rc::clone(&timers);
    module.set(
        "cancelAll",
        lua.create_function(move |_, ()| {
            let live = std::mem::take(&mut shared.borrow_mut().live);
            Ok(live.len())
        })?,
    )?;
    for (name, change) in [
        ("pauseAll", Timers::pause as fn(&mut Timers, u64) -> bool),
        ("resumeAll", Timers::resume),
    ] {
        let shared = Rc::clone(&timers);
        module.set(
            name,
            lua.create_function(move |_, ()| {
                let mut timers = shared.borrow_mut();
                let ids: Vec<u64> = timers.live.keys().copied().collect();
                Ok(ids
                    .into_iter()
                    .filter(|&id| change(&mut timers, id))
                    .count())
            })?,
        )?;
    }
    module.set(
        "count",
        lua.create_function(move |_, ()| {
            let timers = timers.borrow();
            Ok(timers
                .live
                .values()
                .filter(|timer| !is_deleted(&timer.owner))
                .count())
        })?,
    )?;
    lua.globals().set("timers", module)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> mlua::Result<Lua> {
        let lua = Lua::new();
        add_timers_module(&lua)?;
        lua.globals()
            .set("step", lua.create_function(|lua, dt: f64| update(lua, dt))?)?;
        Ok(lua)
    }

    #[test]
    fn timers_run_in_order_repeat_and_stop() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
            local log = {}
            local function say(text) return function() table.insert(log, text) end end
            timers.after(0.5, say("late"))
            local once = timers.after(0.2, say("early"))
            local ticks = timers.every(0.25, say("tick"), 3)
            assert(timers.count() == 3 and not once:isDone())
            step(0)
            assert(#log == 0)
            step(0.6)
            assert(table.concat(log, " ") == "early tick late tick", table.concat(log, " "))
            assert(once:isDone() and once:remaining() == 0 and not once:cancel())
            assert(math.abs(ticks:remaining() - 0.15) < 1e-9)
            step(10)
            assert(#log == 5 and ticks:isDone() and timers.count() == 0)

            local endless = timers.every(1, say("again"))
            assert(endless:cancel() and endless:isDone())
            step(5)
            assert(#log == 5)
        "#,
            )
            .exec()
    }

    #[test]
    fn callbacks_can_change_timers() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
            local log = {}
            -- A chain keeps exact time, but goes on in the next frame at the earliest.
            timers.after(0.1, function()
                table.insert(log, "a")
                timers.after(0, function() table.insert(log, "b") end)
                timers.after(0.1, function() table.insert(log, "c") end)
            end)
            step(1)
            assert(table.concat(log) == "a")
            step(0.001)
            assert(table.concat(log) == "abc")

            local ticks, victim = 0, nil
            local own
            own = timers.every(0.1, function()
                ticks += 1
                victim:cancel()
                if ticks == 2 then own:cancel() end
            end)
            victim = timers.after(0.15, function() error("cancelled timer ran") end)
            step(1)
            assert(ticks == 2 and timers.count() == 0)

            -- A failing callback is reported and does not break the others.
            timers.after(0.1, function() error("oops") end)
            timers.after(0.2, function() table.insert(log, "d") end)
            local ok, problem = pcall(step, 1)
            assert(not ok and string.find(tostring(problem), "oops"))
            step(0.001)
            assert(log[#log] == "d")
        "#,
            )
            .exec()
    }

    #[test]
    fn paused_timers_keep_their_time() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
            local runs = 0
            local timer = timers.after(1, function() runs += 1 end)
            step(0.4)
            assert(timer:pause() and timer:isPaused() and not timer:pause())
            step(5)
            assert(runs == 0 and math.abs(timer:remaining() - 0.6) < 1e-9)
            assert(timer:resume() and not timer:resume() and not timer:isPaused())
            step(0.5)
            assert(runs == 0)
            step(0.1)
            assert(runs == 1 and not timer:pause() and not timer:resume())

            timers.after(1, function() runs += 1 end)
            timers.after(1, function() runs += 1 end)
            assert(timers.pauseAll() == 2 and timers.pauseAll() == 0)
            step(2)
            assert(runs == 1 and timers.resumeAll() == 2)
            step(2)
            assert(runs == 3 and timers.cancelAll() == 0)
        "#,
            )
            .exec()
    }

    #[test]
    fn a_long_frame_does_not_run_a_timer_without_end() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
            local runs = 0
            timers.every(0.001, function() runs += 1 end)
            step(3600)
            assert(runs == 100, runs)
            step(0.0105)
            assert(runs == 110, runs)
        "#,
            )
            .exec()
    }

    #[test]
    fn invalid_arguments_are_explained() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
            local function fails(expected, call, ...)
                local ok, problem = pcall(call, ...)
                assert(not ok and string.find(tostring(problem), expected, 1, true), tostring(problem))
            end
            local function nothing() end
            for _, seconds in { -1, 0/0, 1/0, "1" } do
                fails("seconds must be a number of at least 0", timers.after, seconds, nothing)
                fails("seconds must be a number above 0", timers.every, seconds, nothing)
            end
            fails("seconds must be a number above 0", timers.every, 0, nothing)
            fails("needs a callback function, got nil", timers.after, 1)
            fails("needs a callback function, got table", timers.every, 1, {})
            for _, count in { 0, 1.5, -2, 0/0, 1/0, "3" } do
                fails("count must be a whole number", timers.every, 1, nothing, count)
            end
            fails("owner must be an entity", timers.after, 1, nothing, {})
            fails("owner must be an entity", timers.every, 1, nothing, nil, "Player")
            assert(timers.count() == 0)
        "#,
            )
            .exec()
    }
}
