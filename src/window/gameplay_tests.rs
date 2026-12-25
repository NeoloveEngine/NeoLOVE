//! Runs the manual's examples of timers, saves and input actions in every
//! language that is installed.
use super::Runtime;
use crate::platform::{InputState, lock_platform_state};
use crate::project_language::ProjectLanguage;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn installed(language: ProjectLanguage) -> bool {
    let programs: &[&str] = match language {
        ProjectLanguage::Luau => return true,
        ProjectLanguage::Python => &["python3", "python"],
        ProjectLanguage::CSharp => &["dotnet"],
        ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => &["node"],
        ProjectLanguage::Rust => &["cargo"],
        ProjectLanguage::C => &["cc"],
        ProjectLanguage::Cpp => &["c++"],
    };
    let found = programs.iter().any(|program| {
        Command::new(program)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    });
    if !found {
        eprintln!("skipped {}: it is not installed", language.label());
    }
    found
}

/// Writes the files that a page's example has for the language. Each is a line
/// with the file's name followed by its code.
fn example(page: &str, language: ProjectLanguage) -> mlua::Result<Project> {
    let project = Project(std::env::temp_dir().join(format!(
        "neolove_gameplay_{}_{}",
        language.as_str(),
        uuid::Uuid::new_v4()
    )));
    std::fs::create_dir_all(&project.0).map_err(mlua::Error::external)?;
    if language.is_native() {
        crate::native_module::create_project(&project.0, language, "\"hello\"")
            .map_err(mlua::Error::external)?;
    }
    std::fs::write(
        project.0.join("neolove.toml"),
        format!("[project]\nlanguage = \"{}\"\n", language.as_str()),
    )
    .map_err(mlua::Error::external)?;
    let fence = format!("`:\n\n```{}\n", language.code_tag());
    let mut files = 0;
    let mut parts = page.split(&fence).peekable();
    while let Some(part) = parts.next() {
        let Some(next) = parts.peek() else { break };
        let name = part.rsplit('`').next().unwrap_or_default();
        let code = next.split("\n```").next().unwrap_or_default();
        std::fs::write(project.0.join(name), code).map_err(mlua::Error::external)?;
        files += 1;
    }
    assert!(files > 0, "no example for {}", language.label());
    Ok(project)
}

fn start(project: &Path) -> mlua::Result<Runtime> {
    let mut runtime = Runtime::new(project.to_path_buf());
    runtime.set_platform_window_state(640.0, 480.0);
    runtime.start()?;
    Ok(runtime)
}

fn update(runtime: &mut Runtime, dt: f32) -> mlua::Result<()> {
    runtime.update(dt).map_err(mlua::Error::external)
}

fn in_every_language(page: &str, check: impl Fn(&Project) -> mlua::Result<()>) -> mlua::Result<()> {
    for language in ProjectLanguage::ALL {
        if installed(language) {
            eprintln!("{}", language.label());
            check(&example(page, language)?)?;
        }
    }
    Ok(())
}

#[test]
fn timers_example_runs_in_every_language() -> mlua::Result<()> {
    in_every_language(include_str!("../../docs/manual/timers.md"), |project| {
        let mut runtime = start(&project.0)?;
        runtime
            .lua
            .load("enemy = ecs.findFirstChild(ecs.root, 'Enemy') assert(enemy.x == 100 and timers.count() == 2)")
            .exec()?;
        for (seconds, x) in [(0.4, 100.0), (0.4, 120.0), (0.8, 160.0), (1.0, 180.0)] {
            update(&mut runtime, seconds)?;
            assert_eq!(runtime.lua.load("enemy.x").eval::<f64>()?, x);
        }
        runtime.lua.load("assert(timers.count() == 1)").exec()?;
        update(&mut runtime, 0.5)?;
        runtime
            .lua
            .load("assert(ecs.findFirstChild(ecs.root, 'Enemy') == nil and timers.count() == 0)")
            .exec()
    })
}

#[test]
fn saves_example_runs_in_every_language() -> mlua::Result<()> {
    in_every_language(include_str!("../../docs/manual/saves.md"), |project| {
        for launch in 1..=3 {
            let runtime = start(&project.0)?;
            runtime
                .lua
                .load(
                    r#"
                    local progress = saves.load("progress")
                    assert(progress.launches == ..., progress.launches)
                    assert(#progress.levels == 1 and progress.levels[1] == "forest")
                    local fields = 0
                    for _ in progress do fields += 1 end
                    assert(fields == 2, fields)
                    "#,
                )
                .call::<()>(launch)?;
        }
        Ok(())
    })
}

#[test]
fn actions_example_runs_in_every_language() -> mlua::Result<()> {
    in_every_language(include_str!("../../docs/manual/input.md"), |project| {
        let mut runtime = start(&project.0)?;
        let mut frame = |change: fn(&mut InputState), x: f64, y: f64| -> mlua::Result<()> {
            {
                let platform = runtime.platform_state();
                let mut platform = lock_platform_state(&platform);
                platform.begin_frame();
                change(platform.input_mut());
            }
            update(&mut runtime, 0.5)?;
            let (at_x, at_y): (f64, f64) = runtime
                .lua
                .load("local player = ecs.findFirstChild(ecs.root, 'Player') return player.x, player.y")
                .eval()?;
            assert!(
                (at_x - x).abs() < 1e-3 && (at_y - y).abs() < 1e-3,
                "{at_x}, {at_y}"
            );
            Ok(())
        };
        frame(|_| {}, 100.0, 100.0)?;
        frame(
            |input| {
                input.keys_down.insert("d".into());
                input.mouse_down.insert("left".into());
                input.mouse_pressed.insert("left".into());
            },
            300.0,
            100.0,
        )?;
        let side = 100.0 * std::f64::consts::FRAC_1_SQRT_2;
        frame(
            |input| {
                input.keys_down.insert("up".into());
            },
            300.0 + side,
            100.0 - side,
        )
    })
}

#[test]
fn timers_end_with_the_entity_that_owns_them() -> mlua::Result<()> {
    let project = example(
        "`main.luau`:\n\n```luau\n-- empty\n```",
        ProjectLanguage::Luau,
    )?;
    let mut runtime = start(&project.0)?;
    runtime
        .lua
        .load(
            r#"
            runs = {}
            local function run(name) return function() table.insert(runs, name) end end
            local parent = ecs.newEntity("Parent", ecs.root)
            local child = ecs.newEntity("Child", parent)
            timers.after(0.1, function() parent:delete() end, parent)
            owned = timers.every(0.2, run("owned"), nil, child)
            timers.after(0.2, run("free"))
            sceneTimer = timers.every(0.5, run("scene"), nil, ecs.newEntity("Scene entity", ecs.root))
            "#,
        )
        .exec()?;
    update(&mut runtime, 1.0)?;
    runtime
        .lua
        .load(
            r#"
            assert(table.concat(runs, " ") == "free scene scene", table.concat(runs, " "))
            assert(owned:isDone() and not sceneTimer:isDone() and timers.count() == 1)
            for _, entity in table.clone(ecs.root.children) do entity:delete() end
            assert(sceneTimer:isDone() and timers.count() == 0)
            timers.after(0.1, function() error("broken callback") end)
            "#,
        )
        .exec()?;
    let problem = runtime.update(1.0).unwrap_err();
    assert!(
        problem.contains("failed to run a timer") && problem.contains("broken callback"),
        "{problem}"
    );
    // A user variable of the same name does not stop the timers.
    runtime
        .lua
        .load("timers.after(0.1, function() late = true end) timers = nil")
        .exec()?;
    update(&mut runtime, 1.0)?;
    assert!(runtime.lua.load("late").eval::<bool>()?);
    Ok(())
}
