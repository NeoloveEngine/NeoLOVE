//! Named actions such as "jump" that several keys and mouse buttons can trigger.
use crate::platform::{InputState, SharedPlatformState, lock_platform_state};
use crate::user_input::normalize_name;
use mlua::{Lua, Table, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The names that every platform reports.
pub(crate) const KEYS: &[&str] = &[
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "space",
    "escape",
    "enter",
    "tab",
    "backspace",
    "left",
    "right",
    "up",
    "down",
    "leftshift",
    "rightshift",
    "leftcontrol",
    "rightcontrol",
    "leftalt",
    "rightalt",
    "leftsuper",
    "rightsuper",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

type Actions = Rc<RefCell<BTreeMap<String, Vec<String>>>>;

#[derive(Clone, Copy, Default)]
struct Button {
    down: bool,
    pressed: bool,
    released: bool,
}

fn is_binding(name: &str) -> bool {
    matches!(
        name,
        "mouseleft" | "mouseright" | "mousemiddle" | "mouseother" | "wheelup" | "wheeldown"
    ) || KEYS.contains(&name)
}

fn button(input: &InputState, binding: &str) -> Button {
    let wheel = |turned: bool| Button {
        down: turned,
        pressed: turned,
        released: false,
    };
    match binding {
        "wheelup" => return wheel(input.wheel_y > 0.0),
        "wheeldown" => return wheel(input.wheel_y < 0.0),
        _ => {}
    }
    match binding.strip_prefix("mouse") {
        Some(name) => Button {
            down: input.mouse_down.contains(name),
            pressed: input.mouse_pressed.contains(name),
            released: input.mouse_released.contains(name),
        },
        None => Button {
            down: input.keys_down.contains(binding),
            pressed: input.keys_pressed.contains(binding),
            released: input.keys_released.contains(binding),
        },
    }
}

/// An action goes down with the first of its buttons and up with the last one.
fn combine(input: &InputState, bindings: &[String]) -> Button {
    let mut all = Button::default();
    let mut already_down = false;
    for binding in bindings {
        let button = button(input, binding);
        all.down |= button.down;
        all.pressed |= button.pressed;
        all.released |= button.released;
        already_down |= !button.pressed && (button.down || button.released);
    }
    all.pressed &= !already_down;
    all.released &= !all.down;
    all
}

fn unknown_action(
    function: &str,
    name: &str,
    actions: &BTreeMap<String, Vec<String>>,
) -> mlua::Error {
    let known = if actions.is_empty() {
        "there are none yet".to_string()
    } else {
        let names: Vec<&str> = actions.keys().map(String::as_str).collect();
        format!("there are: {}", names.join(", "))
    };
    mlua::Error::external(format!(
        "input.{function}: unknown action '{name}' ({known}); add it with input.bindAction"
    ))
}

fn parse_bindings(value: Value) -> mlua::Result<Vec<String>> {
    let values = match value {
        Value::String(_) => vec![value],
        Value::Table(list) => list
            .sequence_values::<Value>()
            .collect::<mlua::Result<_>>()?,
        other => {
            return Err(mlua::Error::external(format!(
                "input.bindAction needs a key name or a list of them, got {}",
                crate::lua_error::type_name(&other)
            )));
        }
    };
    let mut bindings = Vec::with_capacity(values.len());
    for value in values {
        let Value::String(name) = &value else {
            return Err(mlua::Error::external(format!(
                "input.bindAction: key names must be strings, got {}",
                crate::lua_error::type_name(&value)
            )));
        };
        let name = name.to_string_lossy();
        let binding = normalize_name(&name);
        if !is_binding(&binding) {
            return Err(mlua::Error::external(format!(
                "input.bindAction: unknown key '{name}'; use a key name such as \"space\" or \"leftshift\", \"mouse left\", \"mouse right\", \"mouse middle\", \"wheel up\" or \"wheel down\""
            )));
        }
        if !bindings.contains(&binding) {
            bindings.push(binding);
        }
    }
    Ok(bindings)
}

pub(crate) fn install(lua: &Lua, input: &Table, platform: SharedPlatformState) -> mlua::Result<()> {
    let actions = Actions::default();

    let shared = Rc::clone(&actions);
    input.set(
        "bindAction",
        lua.create_function(move |_, (name, bindings): (String, Value)| {
            if name.trim().is_empty() {
                return Err(mlua::Error::external(
                    "input.bindAction needs a name for the action",
                ));
            }
            let bindings = parse_bindings(bindings)?;
            shared.borrow_mut().insert(name, bindings);
            Ok(())
        })?,
    )?;

    let shared = Rc::clone(&actions);
    input.set(
        "unbindAction",
        lua.create_function(move |_, name: String| {
            Ok(shared.borrow_mut().remove(&name).is_some())
        })?,
    )?;

    let shared = Rc::clone(&actions);
    input.set(
        "getActionBindings",
        lua.create_function(move |_, name: String| Ok(shared.borrow().get(&name).cloned()))?,
    )?;

    let read = {
        let actions = Rc::clone(&actions);
        move |function: &str, name: &str| -> mlua::Result<Button> {
            let actions = actions.borrow();
            let bindings = actions
                .get(name)
                .ok_or_else(|| unknown_action(function, name, &actions))?;
            Ok(combine(lock_platform_state(&platform).input(), bindings))
        }
    };
    for (function, answer) in [
        ("isActionDown", (|button| button.down) as fn(Button) -> bool),
        ("isActionPressed", |button| button.pressed),
        ("isActionReleased", |button| button.released),
    ] {
        let read = read.clone();
        input.set(
            function,
            lua.create_function(move |_, name: String| read(function, &name).map(answer))?,
        )?;
    }

    let axis = move |function: &str, negative: &str, positive: &str| -> mlua::Result<f64> {
        let value =
            |name: &str| read(function, name).map(|button| f64::from(u8::from(button.down)));
        Ok(value(positive)? - value(negative)?)
    };
    let get_axis = axis.clone();
    input.set(
        "getAxis",
        lua.create_function(move |_, (negative, positive): (String, String)| {
            get_axis("getAxis", &negative, &positive)
        })?,
    )?;
    input.set(
        "getVector",
        lua.create_function(
            move |_, (left, right, up, down): (String, String, String, String)| {
                let x = axis("getVector", &left, &right)?;
                let y = axis("getVector", &up, &down)?;
                // Diagonal movement is as fast as straight movement.
                let length = x.hypot(y).max(1.0);
                Ok((x / length, y / length))
            },
        )?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> mlua::Result<(Lua, SharedPlatformState)> {
        let lua = Lua::new();
        let platform = crate::platform::new_shared_platform_state();
        crate::user_input::add_user_input_module(&lua, platform.clone())?;
        Ok((lua, platform))
    }

    fn frame(platform: &SharedPlatformState, change: impl FnOnce(&mut InputState)) {
        let mut platform = lock_platform_state(platform);
        platform.begin_frame();
        change(platform.input_mut());
    }

    fn press(input: &mut InputState, key: &str) {
        input.keys_down.insert(key.into());
        input.keys_pressed.insert(key.into());
    }

    fn release(input: &mut InputState, key: &str) {
        input.keys_down.remove(key);
        input.keys_released.insert(key.into());
    }

    #[test]
    fn an_action_follows_all_of_its_keys() -> mlua::Result<()> {
        let (lua, platform) = runtime()?;
        lua.load(
            r#"
            input.bindAction("jump", {"Space", "w", "mouse left", "space", "Wheel Up"})
            assert(table.concat(input.getActionBindings("jump"), " ") == "space w mouseleft wheelup")
            function state()
                return (input.isActionDown("jump") and "d" or "-")
                    .. (input.isActionPressed("jump") and "p" or "-")
                    .. (input.isActionReleased("jump") and "r" or "-")
            end
        "#,
        )
        .exec()?;
        let expect = |expected: &str, change: fn(&mut InputState)| -> mlua::Result<()> {
            frame(&platform, change);
            assert_eq!(lua.load("state()").eval::<String>()?, expected);
            Ok(())
        };
        expect("---", |_| {})?;
        expect("dp-", |input| press(input, "space"))?;
        expect("d--", |_| {})?;
        // A second key neither presses the action again nor releases it early.
        expect("d--", |input| press(input, "w"))?;
        expect("d--", |input| release(input, "space"))?;
        expect("d--", |input| {
            release(input, "w");
            press(input, "space");
        })?;
        expect("--r", |input| release(input, "space"))?;
        // A tap that fits in one frame.
        expect("-pr", |input| {
            press(input, "w");
            release(input, "w");
        })?;
        expect("dp-", |input| {
            input.mouse_down.insert("left".into());
            input.mouse_pressed.insert("left".into());
        })?;
        expect("--r", |input| {
            input.mouse_down.clear();
            input.mouse_released.insert("left".into());
        })?;
        expect("dp-", |input| input.wheel_y = 1.0)?;
        expect("---", |input| input.wheel_y = -1.0)
    }

    #[test]
    fn axes_and_vectors_come_from_actions() -> mlua::Result<()> {
        let (lua, platform) = runtime()?;
        frame(&platform, |input| {
            press(input, "d");
            press(input, "up");
        });
        lua.load(
            r#"
            input.bindAction("left", {"a", "left"})
            input.bindAction("right", {"d", "right"})
            input.bindAction("up", "up")
            input.bindAction("down", {})
            assert(input.getAxis("left", "right") == 1 and input.getAxis("right", "left") == -1)
            assert(input.getAxis("left", "down") == 0 and input.getAxis("right", "right") == 0)
            local x, y = input.getVector("left", "right", "up", "down")
            assert(math.abs(x - math.sqrt(0.5)) < 1e-12 and y == -x)
            x, y = input.getVector("left", "right", "down", "down")
            assert(x == 1 and y == 0)
        "#,
        )
        .exec()
    }

    #[test]
    fn mistakes_are_explained() -> mlua::Result<()> {
        runtime()?
            .0
            .load(
                r#"
            local function fails(expected, call, ...)
                local ok, problem = pcall(call, ...)
                assert(not ok and string.find(tostring(problem), expected, 1, true), tostring(problem))
            end
            fails("unknown action 'jump' (there are none yet)", input.isActionDown, "jump")
            input.bindAction("jump", "space")
            fails("input.isActionPressed: unknown action 'jmup' (there are: jump)", input.isActionPressed, "jmup")
            fails("input.getAxis: unknown action 'left'", input.getAxis, "left", "jump")
            fails("unknown key 'spacebar'", input.bindAction, "jump", {"w", "spacebar"})
            fails("key names must be strings, got number", input.bindAction, "jump", {1})
            fails("a list of them, got nil", input.bindAction, "jump")
            fails("needs a name", input.bindAction, " ", "space")
            -- A failed change keeps the earlier keys.
            assert(input.getActionBindings("jump")[1] == "space")
            assert(input.unbindAction("jump") and not input.unbindAction("jump"))
            assert(input.getActionBindings("jump") == nil)
        "#,
            )
            .exec()
    }
}
