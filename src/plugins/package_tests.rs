use std::{collections::BTreeSet, path::Path};

use super::{
    library::{self, TEST_FOLDER},
    packages::{self, dependents, uses},
    tests::{GitHub, Project, digest},
    *,
};

const FAMILY: Family = Family::Package;

impl Project {
    fn of_kind(self, kind: &str, language: &str) -> Self {
        self.write(
            "neolove.toml",
            &format!("[project]\nkind = \"{kind}\"\nlanguage = \"{language}\"\n"),
        );
        self
    }
    /// The file of a package that is written in this project.
    fn packed(&self, name: &str, version: &str, more: &str) -> Vec<u8> {
        self.write(
            &format!("packages/{name}/package.json"),
            &format!(r#"{{"name": "{name}", "version": "{version}"{more}}}"#),
        );
        packages::pack(&self.0.join("packages").join(name), FAMILY).expect("a package")
    }
    fn package_named(&self, name: &str) -> Plugin {
        let (found, errors) = find_all(&self.0, FAMILY);
        assert!(errors.is_empty(), "{errors:?}");
        found
            .into_iter()
            .find(|package| package.manifest.name == name)
            .unwrap_or_else(|| panic!("no package {name}"))
    }
    fn names(&self) -> Vec<String> {
        let (found, _) = find_all(&self.0, FAMILY);
        found
            .into_iter()
            .map(|package| format!("{} {}", package.manifest.name, package.manifest.version))
            .collect()
    }
    fn add(&self, what: &str) -> Result<Vec<Manifest>, String> {
        packages::add(&self.0, FAMILY, what, false)
    }
    fn run(&self) -> crate::window::Runtime {
        let mut runtime = crate::window::Runtime::new(self.0.clone());
        runtime.set_platform_window_state(640.0, 480.0);
        runtime
            .start()
            .unwrap_or_else(|error| panic!("{}: {error}", self.0.display()));
        runtime
    }
}

/// A library of its own for one test.
struct Library {
    _folder: Project,
}
impl Library {
    fn new() -> Self {
        let folder = Project::new();
        TEST_FOLDER.set(Some(folder.0.clone()));
        Self { _folder: folder }
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        TEST_FOLDER.set(None);
    }
}

fn example(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/packages")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn with_examples(kind: &str, language: &str) -> Project {
    let project = Project::new().of_kind(kind, language);
    for name in ["toolbox", "collectibles"] {
        project.add(&example(name)).expect(name);
    }
    project
}

#[test]
fn package_manifests_say_what_is_wrong_with_them() {
    let parse = |more: &str| {
        Manifest::parse(
            &format!(r#"{{"name": "kit", "version": "1.2.3"{more}}}"#),
            FAMILY,
        )
    };
    assert!(parse("").expect("a manifest").supports("native"));
    let manifest = parse(r#", "kinds": ["2d", "3d"], "icon": "a/b.png""#).expect("a manifest");
    assert!(manifest.supports("2d") && !manifest.supports("native"));
    assert_eq!(manifest.kinds_text(), "2D and 3D");
    for (more, reason) in [
        (r#", "commands": []"#, "is for plugins"),
        (r#", "requires": {"a": "b/c"}"#, "is for plugins"),
        (r#", "main": "../x.luau""#, "in the package's folder"),
        (r#", "kinds": ["4d"]"#, "kinds has \"4d\""),
        (r#", "icon": "../a.png""#, "icon"),
        (r#", "dependencies": {"a": "one"}"#, "is not a version"),
        (r#", "dependencies": {"A": "*"}"#, "not a package's name"),
        (r#", "dependencies": {"kit": "*"}"#, "itself"),
    ] {
        let error = parse(more).expect_err(more);
        assert!(error.contains(reason), "{more}: {error}");
    }
    let plugin = r#"{"name": "a", "version": "1.0.0", "kinds": ["2d"]}"#;
    assert!(Manifest::parse(plugin, Family::Plugin).is_err());
}

/// What a game in each language does with the two examples.
const GAMES: [(&str, &str, &str); 8] = [
    (
        "luau",
        "main.luau",
        r#"
        local toolbox = packages.require("toolbox")
        packages.spawn("collectibles", "prefabs/coin", nil, { x = toolbox.approach(1, 10, 4) * 40, y = 90 })
        "#,
    ),
    (
        "python",
        "main.py",
        r#"
from neolove import packages

toolbox = packages.require("toolbox")
packages.spawn("collectibles", "prefabs/coin", None, {"x": toolbox.approach(1, 10, 4) * 40, "y": 90})
"#,
    ),
    (
        "javascript",
        "main.js",
        r#"
        const toolbox = packages.require("toolbox");
        packages.spawn("collectibles", "prefabs/coin", null, { x: toolbox.approach(1, 10, 4) * 40, y: 90 });
        "#,
    ),
    (
        "typescript",
        "main.ts",
        r#"
        const toolbox: any = packages.require("toolbox");
        packages.spawn("collectibles", "prefabs/coin", null, { x: toolbox.approach(1, 10, 4) * 40, y: 90 });
        "#,
    ),
    (
        "csharp",
        "main.cs",
        r#"
using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        var toolbox = game.Packages.Require("toolbox");
        double near = toolbox.approach(1, 10, 4);
        game.Packages.Spawn("collectibles", "prefabs/coin", null, new { x = near * 40, y = 90 });
    }
}
"#,
    ),
    (
        "rust",
        "native/src/game.rs",
        r#"
use neolove::Value;
pub fn start() -> neolove::Result<()> {
    let packages = neolove::api::packages()?;
    let near = packages.require("toolbox")?.get("approach")?.call((1, 10, 4))?;
    let near = near.as_f64();
    let place = neolove::record([("x", Value::from(near * 40.0)), ("y", Value::from(90))]);
    packages.spawn("collectibles", "prefabs/coin", None, Some(place))?;
    Ok(())
}
"#,
    ),
    (
        "c",
        "native/src/game.c",
        r#"
#include "neolove_api.h"
void game_start(void *user) {
    NeoApiPackagesModule packages = neo_api_packages();
    NeoValue numbers[] = {neo_number(1), neo_number(10), neo_number(4)};
    NeoValue toolbox = neo_api_packages_module_require(packages, "toolbox");
    double near = neo_to_number(neo_call(neo_get(toolbox, "approach"), numbers, 3));
    NeoValue place[] = {neo_string("x"), neo_number(near * 40), neo_string("y"), neo_number(90)};
    (void)user;
    neo_api_packages_module_spawn(packages, "collectibles", "prefabs/coin", neo_api_entity_none(), neo_record(place, 2));
}
"#,
    ),
    (
        "cpp",
        "native/src/game.cpp",
        r#"
#include "neolove_api.hpp"
extern "C" void game_start(void *user) {
    (void)user;
    auto packages = neo::api::packages();
    double near = packages.require("toolbox")["approach"](1, 10, 4).number();
    packages.spawn("collectibles", "prefabs/coin", {}, neo::Value::record({{"x", near * 40}, {"y", 90}}));
}
"#,
    ),
];

#[test]
fn the_example_packages_work_in_every_language() {
    for (language, file, code) in GAMES {
        let project = with_examples("2d", language);
        let parsed = ProjectLanguage::parse(language).expect(language);
        if parsed.is_native() {
            crate::native_module::create_project(&project.0, parsed, "\"\"").expect(language);
        }
        project.write(file, code);
        let mut runtime = project.run();
        runtime
            .lua()
            .load(
                r#"
                coin = ecs.findFirstChild(ecs.root, "Coin")
                assert(coin.x == 200 and coin.y == 90 and coin.size_x == 48)
                assert(coin.components[1].image)
                collectibles = packages.require("collectibles")
                collectibles.onCollected(function(kind, total) heard = kind .. total end)
                player = ecs.newEntity("Hero", ecs.root, 0, 0)
                ecs.addComponent(player, core.Tag).tag = "Player"
                "#,
            )
            .exec()
            .unwrap_or_else(|error| panic!("{language}: {error}"));
        runtime.update(0.1).expect(language);
        runtime
            .lua()
            .load("assert(not heard and coin.y ~= 90); player.x, player.y = 190, 80")
            .exec()
            .unwrap_or_else(|error| panic!("{language}: {error}"));
        runtime.update(0.1).expect(language);
        runtime
            .lua()
            .load(
                r#"
                assert(heard == "coin1" and collectibles.total("coin") == 1, tostring(heard))
                assert(not ecs.findFirstChild(ecs.root, "Coin"))
                "#,
            )
            .exec()
            .unwrap_or_else(|error| panic!("{language}: {error}"));
    }
}

#[test]
fn the_example_packages_work_in_3d_and_with_timers() {
    let project = with_examples("3d", "luau");
    project.write(
        "main.luau",
        r#"
        assert(packages.path("collectibles", "sounds/coin.wav") == "packages/collectibles/sounds/coin.wav")
        assert(packages.path("toolbox") == "packages/toolbox")
        local files = packages.files("collectibles", "images")
        assert(#files == 3 and files[1] == "packages/collectibles/images/coin.png", files[1])
        assert(assets.loadImage(packages.path("collectibles", "images/gem.png")))
        assert(packages.has("toolbox") and not packages.has("other"))
        assert(packages.list()[2].title == "Toolbox")
        for _, wrong in {
            function() packages.require("other") end,
            function() packages.path("toolbox", "../../main.luau") end,
            function() packages.path("toolbox", "missing.png") end,
            function() packages.require("toolbox/../../main.luau") end,
            function() packages.spawn("collectibles", "prefabs/coin", nil, { id = 5 }) end,
        } do
            assert(not pcall(wrong))
        end
        assert(packages.require("toolbox/motion.luau").turn(350, 10) == 20)

        coin = packages.spawn("collectibles", "prefabs/coin-3d", nil, { x = 5, y = 1, position_z = 2 })
        assert(coin.position_z == 2 and #coin.children == 1)
        again = packages.spawn("collectibles", "prefabs/coin-3d")
        assert(again.x == 0 and again ~= coin)

        local toolbox = packages.require("toolbox")
        assert(toolbox.clock(125) == "2:05" and toolbox.remap(5, 0, 10, 0, 1) == 0.5)
        ticks, late = 0, false
        toolbox.after(0.5, function() late = true end)
        local stop
        stop = toolbox.every(0.1, function()
            ticks += 1
            if ticks == 3 then stop() end
        end)
        ready = toolbox.cooldown(1)
        assert(ready() and not ready())
        machine = toolbox.machine({
            idle = { update = function(self) self.go("run") end },
            run = { enter = function(self) self.fast = true end },
        }, "idle")
        machine.update(0.1)
        assert(machine.state == "run" and machine.fast)
        "#,
    );
    let mut runtime = project.run();
    for _ in 0..11 {
        runtime.update(0.1).expect("a frame");
    }
    runtime
        .lua()
        .load("assert(ticks == 3 and late and ready(), ticks); assert(coin.rotation_y > 100)")
        .exec()
        .expect("time went by");
}

#[test]
fn packages_can_be_written_in_any_language() {
    let project = Project::new();
    project.write("packages/kit/package.json", "");
    for (name, main, file, code) in [
        (
            "snake",
            "main.py",
            "main.py",
            "from .part import double\nexports = {'double': double}\n",
        ),
        (
            "script",
            "main.js",
            "main.js",
            "module.exports = { double: require('./part').double };",
        ),
        (
            "typed",
            "main.ts",
            "main.ts",
            "module.exports = { double: (n: number) => n * 2 };",
        ),
        (
            "sharp",
            "Sharp.cs",
            "Sharp.cs",
            "public class Sharp { public double Double(double n) => n * 2; }",
        ),
        (
            "metal",
            "native",
            "native/src/main.c",
            "#include \"neolove_api.h\"\nstatic NeoValue twice(const NeoValue *a, size_t n, void *u) { (void)n; (void)u; return neo_number(neo_to_number(a[0]) * 2); }\nNEO_REGISTER { neo_export(\"double\", twice, NULL); }",
        ),
        (
            "with-dash",
            "main.py",
            "main.py",
            "from . import part\nexports = {'double': part.double}\n",
        ),
    ] {
        project.write(
            &format!("packages/{name}/package.json"),
            &format!(r#"{{"name": "{name}", "version": "1.0.0", "main": "{main}"}}"#),
        );
        project.write(&format!("packages/{name}/{file}"), code);
    }
    for name in ["snake", "with-dash"] {
        project.write(
            &format!("packages/{name}/part.py"),
            "def double(n):\n    return n * 2\n",
        );
        project.write(
            &format!("packages/{name}/Mover.py"),
            "def update(entity, self, dt):\n    entity.x += self.speed\n\nBehaviour = {'speed': 3, 'update': update}\n",
        );
    }
    project.write(
        "packages/script/part.js",
        "module.exports = { double: (n) => n * 2 };",
    );
    std::fs::remove_dir_all(project.0.join("packages/kit")).expect("a folder");
    // A prefab whose component is not in Luau.
    let mut entity = crate::scene::Entity::new(1, "Moved", 1.0, 2.0);
    entity.components.push(crate::scene::Component::Script {
        path: "packages/with-dash/Mover.py".into(),
        enabled: true,
        variables: Vec::new(),
    });
    crate::scene::save_prefab(
        &project.0.join("packages/with-dash/moved.neoprefab"),
        &[entity],
    )
    .expect("a prefab");
    project.write(
        "main.luau",
        r#"
        for _, name in { "snake", "with-dash", "script", "typed", "metal" } do
            assert(packages.require(name).double(21) == 42, name)
        end
        assert(packages.require("sharp").Double(21) == 42)
        moved = packages.spawn("with-dash", "moved")
        "#,
    );
    let mut runtime = project.run();
    runtime.update(0.1).expect("a frame");
    runtime
        .lua()
        .load("assert(moved.x == 4, moved.x)")
        .exec()
        .expect("it moved");
}

#[test]
fn new_packages_work_in_the_language_that_was_chosen() {
    for language in ["luau", "python", "javascript", "csharp", "rust", "c", "cpp"] {
        let project = Project::new();
        let parsed = ProjectLanguage::parse(language).expect(language);
        packages::create(&project.0, FAMILY, "my-kit", parsed).expect(language);
        assert!(!project.0.join("packages/my-kit/command.luau").exists());
        project.write(
            "main.luau",
            "local kit = packages.require('my-kit'); (kit.greet or kit.Greet)()",
        );
        project.run();
    }
    let error = packages::create(&Project::new().0, FAMILY, "My Kit", ProjectLanguage::Luau);
    assert!(error.expect_err("a wrong name").contains("package's name"));
}

/// A small game with something in it that names every kind of file.
fn game() -> Project {
    let project = Project::new();
    for file in [
        "art/enemy.png",
        "art/walk_1.png",
        "art/walk_2.png",
        "art/other.png",
        "art/metal.png",
    ] {
        project.write(file, "");
        std::fs::copy(
            Path::new(&example("collectibles")).join("images/coin.png"),
            project.0.join(file),
        )
        .expect("a picture");
    }
    project.write(
        "art/metal.neomaterial",
        r#"{"name": "Metal", "base_color_texture": {"source": "metal.png"}}"#,
    );
    project.write(
        "scripts/Enemy.luau",
        r#"-- It's "art/other.png" that is only in a comment.
local shared = require("./shared/tools")
local Enemy = { frame = 1 }
function Enemy.awake(entity, self)
    self.image = assets.loadImage("art/walk_" .. self.frame .. ".png")
    self.child = prefabs.instantiate(prefabs.load('prefabs/shot.neoprefab'), entity)
    self.steps = shared.steps(packages.require("toolbox"))
end
return Enemy
"#,
    );
    project.write(
        "scripts/shared/tools.luau",
        "return { steps = function(toolbox) return toolbox.approach(0, 9, 2) end }",
    );
    project.write("scripts/unused.luau", "return 1");
    use crate::scene::{Component, Entity, PropValue};
    let picture = |name: &str, property: &str, value: PropValue| {
        let mut component = Component::core(name);
        if let Component::Core { props, .. } = &mut component {
            props
                .iter_mut()
                .find(|prop| prop.name == property)
                .expect(property)
                .value = value;
        }
        component
    };
    let mut enemy = Entity::new(1, "Enemy", 0.0, 0.0);
    enemy.components = vec![
        picture(
            "Sprite2D",
            "image",
            PropValue::Image("art/enemy.png".into()),
        ),
        Component::Script {
            path: "scripts/Enemy.luau".into(),
            enabled: true,
            variables: Vec::new(),
        },
    ];
    let mut shot = Entity::new(1, "Shot", 0.0, 0.0);
    shot.components = vec![picture(
        "MeshRenderer3D",
        "material",
        PropValue::Material("art/metal.neomaterial".into()),
    )];
    std::fs::create_dir_all(project.0.join("prefabs")).expect("a folder");
    for (name, entity) in [("enemy", enemy), ("shot", shot)] {
        crate::scene::save_prefab(
            &project.0.join(format!("prefabs/{name}.neoprefab")),
            &[entity],
        )
        .expect("a prefab");
    }
    project.add(&example("toolbox")).expect("toolbox");
    project
}

#[test]
fn a_package_made_from_a_project_brings_what_it_needs() {
    let _library = Library::new();
    let project = game();
    let found = export::collect(&project.0, &["prefabs/enemy.neoprefab".into()]).expect("files");
    let files: BTreeSet<_> = found.files.keys().map(String::as_str).collect();
    assert_eq!(
        files.into_iter().collect::<Vec<_>>(),
        [
            "art/enemy.png",
            "art/metal.neomaterial",
            "art/metal.png",
            "art/walk_1.png",
            "art/walk_2.png",
            "prefabs/enemy.neoprefab",
            "prefabs/shot.neoprefab",
            "scripts/Enemy.luau",
            "scripts/shared/tools.luau",
        ]
    );
    assert_eq!(found.files["prefabs/enemy.neoprefab"], None);
    assert_eq!(
        found.files["prefabs/shot.neoprefab"].as_deref(),
        Some("scripts/Enemy.luau")
    );
    assert_eq!(found.dependencies["toolbox"], "^1.0.0");
    assert!(
        found.warnings.is_empty() && found.kinds.is_empty(),
        "{found:?}"
    );
    let before = std::fs::read(project.0.join("prefabs/enemy.neoprefab")).expect("a prefab");
    let manifest = Manifest {
        name: "enemies".into(),
        version: "1.0.0".into(),
        main: "scripts/shared/tools.luau".into(),
        icon: "art/enemy.png".into(),
        ..Default::default()
    };
    let package = export::make(&project.0, &found, &manifest).expect("a package");
    assert_eq!(
        std::fs::read(project.0.join("prefabs/enemy.neoprefab")).expect("a prefab"),
        before
    );
    assert_eq!(
        library::keep(&package, false).expect("kept").title(),
        "enemies"
    );

    // Into a project where nothing has the paths that it had, in another language.
    let other = Project::new().of_kind("3d", "python");
    let error = other.add("enemies").expect_err("no toolbox");
    assert!(
        error.contains("needs toolbox") && other.names().is_empty(),
        "{error}"
    );
    library::keep(
        &packages::pack(Path::new(&example("toolbox")), FAMILY).expect("a package"),
        false,
    )
    .expect("kept");
    other.add("enemies").expect("installed");
    assert_eq!(other.names(), ["enemies 1.0.0", "toolbox 1.0.0"]);
    other.write(
        "main.py",
        "from neolove import packages\npackages.spawn('enemies', 'prefabs/enemy')\n",
    );
    let runtime = other.run();
    runtime
        .lua()
        .load(
            r#"
            local enemy = ecs.findFirstChild(ecs.root, "Enemy")
            local sprite, script = enemy.components[1], enemy.components[2]
            assert(sprite.image and script.image and script.steps == 2)
            assert(script.child.components[1].material)
            "#,
        )
        .exec()
        .expect("the enemy");

    // What only makes sense in 3D says so.
    let found = export::collect(&project.0, &["prefabs/shot.neoprefab".into()]).expect("files");
    assert_eq!(found.kinds, ["3d"]);
    let folder = export::collect(&project.0, &["scripts/shared".into()]).expect("files");
    assert_eq!(
        (folder.base.as_str(), folder.scripts()),
        ("scripts/shared/", vec!["tools.luau"])
    );
    for wrong in ["missing", "packages/toolbox", "../other"] {
        assert!(
            export::collect(&project.0, &[wrong.into()]).is_err(),
            "{wrong}"
        );
    }
}

#[test]
fn code_in_other_languages_keeps_working_in_a_package() {
    let project = Project::new().of_kind("2d", "python");
    project.write("game/enemy.py", "import json\nfrom game.tools import speed\nimport game.more as more\nfrom game import extra\n\nexports = {'speed': speed() + more.VALUE + extra.VALUE, 'path': 'game/data.json'}\n");
    project.write(
        "game/tools.py",
        "from . import extra\n\n\ndef speed():\n    return extra.VALUE\n",
    );
    project.write("game/extra.py", "VALUE = 1\n");
    project.write("game/more.py", "VALUE = 10\n");
    project.write("game/data.json", "{}");
    project.write(
        "Foe.cs",
        "public class Foe { public double Speed() => FoeTools.Speed; }",
    );
    project.write(
        "code/FoeTools.cs",
        "public static class FoeTools { public const double Speed = 7; }",
    );
    project.write("web/foe.js", "const { speed } = require('./tools');\nmodule.exports = { speed, other: requireJavaScript('web/tools.js').speed };");
    project.write("web/tools.js", "exports.speed = 9;");
    let other = Project::new();
    for (name, chosen, main) in [
        ("snake", "game/enemy.py", "enemy.py"),
        ("sharp", "Foe.cs", "Foe.cs"),
        ("script", "web/foe.js", "foe.js"),
    ] {
        let found = export::collect(&project.0, &[chosen.into()]).expect(name);
        let manifest = Manifest {
            name: name.into(),
            version: "1.0.0".into(),
            main: main.into(),
            ..Default::default()
        };
        let package = export::make(&project.0, &found, &manifest).expect(name);
        let file = other.0.join(format!("{name}.neopackage"));
        std::fs::write(&file, package).expect("a file");
        other.add(&file.to_string_lossy()).expect(name);
    }
    other.write(
        "main.luau",
        r#"
        local snake = packages.require("snake")
        assert(snake.speed == 12 and snake.path == "packages/snake/data.json", snake.path)
        assert(packages.require("sharp").Speed() == 7)
        local script = packages.require("script")
        assert(script.speed == 9 and script.other == 9)
        "#,
    );
    other.run();

    // The project it was made from has these classes itself.
    let file = other.0.join("sharp.neopackage");
    let error = project
        .add(&file.to_string_lossy())
        .expect_err("two classes");
    assert!(error.contains("a class Foe"), "{error}");
}

#[test]
fn versions_that_suit_everyone_are_found() {
    let _library = Library::new();
    let author = Project::new();
    let keep = |name: &str, version: &str, needs: &str| {
        let package = author.packed(name, version, &format!(r#", "dependencies": {{{needs}}}"#));
        library::keep(&package, false).expect(name)
    };
    for version in ["1.0.0", "1.2.0", "1.10.0", "2.0.0"] {
        keep("base", version, "");
    }
    keep("old", "1.0.0", r#""base": "^1.0.0""#);
    keep("exact", "1.0.0", r#""base": "1.2.0""#);
    keep("new", "1.0.0", r#""base": ">=2.0.0""#);
    keep("both", "1.0.0", r#""old": "*", "exact": "*""#);
    keep("missing", "1.0.0", r#""nowhere": "*""#);
    assert_eq!(library::next_version("base"), "2.0.1");
    assert_eq!(library::next_version("never"), "1.0.0");
    assert_eq!(library::list().0.len(), 6);

    let project = Project::new();
    let installed = project.add("old").expect("installed");
    assert_eq!(
        installed
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["old", "base"]
    );
    assert_eq!(project.names(), ["base 1.10.0", "old 1.0.0"]);
    // Another version of what is there is found if one suits both.
    project.add("exact").expect("installed");
    assert_eq!(project.names(), ["base 1.2.0", "exact 1.0.0", "old 1.0.0"]);
    let error = project.add("new").expect_err("a conflict");
    assert!(
        error.contains("exact needs 1.2.0") && error.contains("new needs >=2.0.0"),
        "{error}"
    );
    let error = project.add("base@2.0.0").expect_err("too new");
    assert!(error.contains("does not suit this project"), "{error}");
    let error = project.add("missing").expect_err("nowhere");
    assert!(
        error.contains("nowhere") && error.contains("nothing was installed"),
        "{error}"
    );
    assert_eq!(project.names().len(), 3);

    // Updates stay within what the others can work with.
    let base = |project: &Project| packages::newer(&project.0, &project.package_named("base"));
    assert!(base(&project).expect("versions").is_none());
    let error = packages::remove(&project.0, FAMILY, "base", false).expect_err("used");
    assert!(error.contains("needs base"), "{error}");
    assert_eq!(dependents(&project.0, FAMILY, "base").len(), 2);
    packages::remove(&project.0, FAMILY, "exact", false).expect("removed");
    assert_eq!(
        base(&project)
            .expect("versions")
            .map(|new| new.version().to_owned())
            .as_deref(),
        Some("1.10.0")
    );
    let updated = packages::update(&project.0, &project.package_named("base"), false);
    assert_eq!(
        updated.expect("updated").expect("a newer one").version,
        "1.10.0"
    );

    // What was only there for another goes with it, unless something uses it.
    assert_eq!(
        packages::remove(&project.0, FAMILY, "old", false),
        Ok(vec!["old".into(), "base".into()])
    );
    project.add("both").expect("installed");
    assert_eq!(
        project.names(),
        ["base 1.2.0", "both 1.0.0", "exact 1.0.0", "old 1.0.0"]
    );
    project.write("main.luau", "packages.require('base')");
    project.write("other.luau", "local base = 'base'");
    assert_eq!(uses(&project.0, FAMILY, "base"), ["main.luau"]);
    packages::remove(&project.0, FAMILY, "both", false).expect("removed");
    assert_eq!(project.names(), ["base 1.2.0"]);

    // The library keeps the first file with a version.
    let changed = author.packed("base", "2.0.0", r#", "title": "Changed""#);
    assert!(
        library::keep(&changed, false)
            .expect_err("other files")
            .contains("newer version")
    );
    library::keep(&changed, true).expect("replaced");
    library::forget("base").expect("forgotten");
    assert!(library::versions("base").is_empty() && library::forget("../base").is_err());
}

#[test]
fn packages_come_from_github_with_versions_and_for_plugins() {
    let _library = Library::new();
    let github = GitHub::new();
    let author = Project::new();
    let versions: Vec<_> = ["1.0.0", "1.5.0", "2.0.0"]
        .into_iter()
        .map(|version| (version, author.packed("base", version, "")))
        .collect();
    let mut releases = Vec::new();
    for (version, package) in &versions {
        github.release("ann/base", version, package, &digest(package));
        let page = format!("/repos/ann/base/releases/tags/v{version}");
        let page = github.read(&page).replace("it.neoplugin", "it.neopackage");
        github.page("/repos/ann/base/releases/latest", page.clone());
        releases.push(serde_json::from_str::<serde_json::Value>(&page).expect("JSON"));
    }
    github.page(
        "/repos/ann/base/releases?per_page=100",
        serde_json::Value::from(releases).to_string(),
    );
    // A plugin can use a package.
    let plugin = author.plugin(
        "tool",
        "1.0.0",
        r#", "dependencies": {"base": "ann/base@^1.0.0"}, "main": "main.luau""#,
    );
    author.write("plugins/tool/main.luau", "return packages.has('base')");
    let project = Project::new();
    packages::add(&project.0, Family::Plugin, &plugin.to_string_lossy(), false).expect("installed");
    assert_eq!(project.names(), ["base 1.5.0"]);
    let record = project.package_named("base").record.expect("a record");
    assert_eq!(
        (record.source.as_str(), record.automatic),
        ("ann/base", true)
    );
    project.write("main.luau", "assert(plugins.require('tool'))");
    project.run();
    // The same name from somewhere else is not the same package.
    author.packed(
        "other",
        "1.0.0",
        r#", "dependencies": {"base": "bob/base"}"#,
    );
    let error = project
        .add(&author.0.join("packages/other").to_string_lossy())
        .expect_err("another base");
    assert!(
        error.contains("bob/base") && error.contains("ann/base"),
        "{error}"
    );
    let removed = packages::remove(&project.0, Family::Plugin, "tool", false);
    assert_eq!(removed, Ok(vec!["tool".into(), "base".into()]));
}

#[test]
fn packages_for_other_projects_are_refused_and_changes_kept() {
    let author = Project::new();
    author.packed("deep", "1.0.0", r#", "kinds": ["3d"]"#);
    author.write("packages/deep/a.txt", "one");
    author.write("packages/deep/README.md", "About");
    author.write("packages/deep/examples/a.luau", "return 1");
    let folder = author
        .0
        .join("packages/deep")
        .to_string_lossy()
        .into_owned();
    let flat = Project::new().of_kind("2d", "luau");
    let error = flat.add(&folder).expect_err("3D");
    assert!(
        error.contains("for 3D projects, and this one is 2D"),
        "{error}"
    );
    let project = Project::new().of_kind("3d", "luau");
    project.add(&folder).expect("installed");
    assert_eq!(
        project
            .package_named("deep")
            .record
            .expect("a record")
            .source,
        "./deep"
    );
    project.write("packages/deep/a.txt", "two");
    for result in [
        project.add(&folder).map(|_| ()),
        packages::remove(&project.0, FAMILY, "deep", false).map(|_| ()),
    ] {
        assert!(result.expect_err("changed").contains("were changed"));
    }
    assert_eq!(
        std::fs::read_to_string(project.0.join("packages/deep/a.txt")).expect("a file"),
        "two"
    );
    // What people read is not part of the game.
    for (path, out) in [
        ("README.md", true),
        ("examples", true),
        ("a.txt", false),
        ("package.json", false),
    ] {
        let path = format!("packages/deep/{path}");
        assert_eq!(
            content::left_out(&project.0, Path::new(&path)),
            out,
            "{path}"
        );
    }
}
