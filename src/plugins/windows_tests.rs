use super::super::commands::TEST_PAGES;
use super::*;

/// A window whose editor is this test.
struct Stage {
    root: PathBuf,
    runtime: crate::window::Runtime,
    window: Shared,
    edit: Rc<RefCell<Edit>>,
    script: Function,
    said: Rc<RefCell<Vec<ToEditor>>>,
    /// What the editor would send if it is asked for the scene.
    scene: Rc<RefCell<Scene>>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn project() -> PathBuf {
    let root = std::env::temp_dir().join(format!("neolove-window-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("a folder");
    let root = dunce::canonicalize(root).expect("its path");
    std::fs::write(root.join("neolove.toml"), "[project]\n").expect("settings");
    root
}

impl Stage {
    /// A plugin with this script and nothing else.
    fn new(source: &str) -> Self {
        let root = project();
        let folder = root.join("plugins/tool");
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("window.luau"), source).expect("a script");
        std::fs::write(
            folder.join("plugin.json"),
            r#"{"name": "tool", "version": "1.0.0",
                "windows": [{"title": "Tool", "script": "window.luau"}]}"#,
        )
        .expect("a manifest");
        Self::open(root, "tool", "window.luau")
    }

    /// The plugin that is in `examples/plugins/assets`.
    fn assets() -> Self {
        let root = project();
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/assets");
        let example = example.to_string_lossy();
        super::super::packages::add(&root, super::super::Family::Plugin, &example, false)
            .expect("installed");
        Self::open(root, "assets", "window.luau")
    }

    fn open(root: PathBuf, plugin: &str, script: &str) -> Self {
        let said = Rc::new(RefCell::new(Vec::new()));
        let scene = Rc::new(RefCell::new(Scene::default()));
        let outbox = Rc::new(RefCell::new(None::<Sender<Message>>));
        let tell = {
            let (said, scene, outbox) = (said.clone(), scene.clone(), outbox.clone());
            move |message| {
                match &message {
                    ToEditor::WantsScene => {
                        let scene = ToPlugin::Scene(scene.borrow().to_bytes().expect("bytes"));
                        let outbox: std::cell::Ref<Option<Sender<Message>>> = outbox.borrow();
                        let outbox = outbox.as_ref().expect("a window");
                        outbox.send(Message::Editor(scene)).expect("sent");
                    }
                    ToEditor::Changed(new) => {
                        *scene.borrow_mut() = Scene::from_bytes(new).expect("a scene");
                    }
                    _ => {}
                }
                said.borrow_mut().push(message);
            }
        };
        let window = Window::new(&root, plugin, script, Box::new(tell));
        *outbox.borrow_mut() = Some(window.outbox.clone());
        let window = Rc::new(RefCell::new(window));
        window.borrow_mut().look = Look {
            width: 1000.0,
            height: 700.0,
            ..Look::default()
        };
        let edit = Rc::new(RefCell::new(commands::test_edit(&root)));
        let mut runtime = crate::window::Runtime::new(root.clone());
        runtime
            .start_editor_scene(&Scene::default())
            .expect("modules");
        commands::install(runtime.lua(), &edit, Some(&window)).expect("installed");
        let (plugins, _) = super::super::find(&root);
        let plugin = plugins
            .iter()
            .find(|found| found.manifest.name == plugin)
            .expect("the plugin");
        let script = commands::function_of(runtime.lua(), &root, plugin, script, "draw")
            .unwrap_or_else(|error| panic!("{error}"));
        Self {
            root,
            runtime,
            window,
            edit,
            script,
            said,
            scene,
        }
    }

    fn try_draw(&self, events: &[(&str, Json)]) -> Result<Vec<Node>, String> {
        let lua = self.runtime.lua();
        let events = events
            .iter()
            .map(|(id, value)| ((*id).to_owned(), value.clone()))
            .collect();
        draw(lua, &self.script, &self.window, &self.edit, events)
    }

    fn draw(&self, events: &[(&str, Json)]) -> Vec<Node> {
        self.try_draw(events)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn click(&self, id: &str) -> Vec<Node> {
        self.draw(&[(id, true.into())])
    }

    fn actions(&self) -> Vec<Action> {
        let said = std::mem::take(&mut *self.said.borrow_mut());
        said.into_iter()
            .filter_map(|message| match message {
                ToEditor::Do(action) => Some(action),
                _ => None,
            })
            .collect()
    }
}

/// Every part, with those inside others.
fn all(nodes: &[Node]) -> Vec<&Node> {
    nodes
        .iter()
        .flat_map(|node| {
            let inside = match node {
                Node::Row(children, _)
                | Node::Column(children, _)
                | Node::Box(children, _)
                | Node::Scroll(children, _)
                | Node::Section(_, children, _) => all(children),
                _ => Vec::new(),
            };
            std::iter::once(node).chain(inside)
        })
        .collect()
}

fn texts(nodes: &[Node]) -> Vec<&str> {
    all(nodes)
        .into_iter()
        .filter_map(|node| match node {
            Node::Text(text, _) | Node::Notice(text, _, _) | Node::Badge(text, _) => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect()
}

fn buttons(nodes: &[Node]) -> Vec<&str> {
    all(nodes)
        .into_iter()
        .filter_map(|node| match node {
            Node::Button(label, _) => Some(label.as_str()),
            _ => None,
        })
        .collect()
}

fn grid(nodes: &[Node]) -> (&[Item], &GridOptions) {
    all(nodes)
        .into_iter()
        .find_map(|node| match node {
            Node::Grid(items, options) => Some((items.as_slice(), options)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no grid in {:?}", texts(nodes)))
}

#[test]
fn what_a_click_changes_shows_at_once() {
    let stage = Stage::new(
        r#"
        local count, name, size, kind, sure = 0, "Ada", 2, "b", false
        return { draw = function()
            panel.text(`{name} has {count}, {size}, {kind}, {sure}`)
            if panel.button("Add") then count += 1 end
            if panel.button("Add") then count += 10 end
            if panel.button("Never", { disabled = "not now" }) then count = -1 end
            name = panel.input("Name", name)
            size = panel.number("Size", size, { min = 0 })
            kind = panel.dropdown("Kind", kind, { { id = "a", name = "First" }, "b", { id = 3 } })
            sure = panel.checkbox("Sure", sure)
        end }"#,
    );
    let first = |nodes: Vec<Node>| texts(&nodes)[0].to_owned();
    assert_eq!(first(stage.draw(&[])), "Ada has 0, 2, b, false");
    assert_eq!(first(stage.click("Add")), "Ada has 1, 2, b, false");
    assert_eq!(first(stage.click("Add\n2")), "Ada has 11, 2, b, false");
    assert_eq!(first(stage.click("Never")), "Ada has 11, 2, b, false");
    let twice = stage.draw(&[("Add", true.into()), ("Add", true.into())]);
    assert_eq!(first(twice), "Ada has 13, 2, b, false");
    let typed = stage.draw(&[
        ("Name", "Bo".into()),
        ("Size", 4.5.into()),
        ("Kind", "3".into()),
        ("Sure", true.into()),
    ]);
    assert_eq!(first(typed), "Bo has 13, 4.5, 3, true");
    // What was never offered is not chosen.
    let odd = stage.draw(&[("Kind", "x".into())]);
    assert_eq!(first(odd), "Bo has 13, 4.5, 3, true");
}

#[test]
fn groups_hold_their_parts_and_mistakes_are_explained() {
    let stage = Stage::new(
        r#"
        mistake = nil
        return function()
            panel.row(function()
                panel.column(function() panel.text("left") end, { width = 90 })
                panel.scroll(function() panel.text("right", { size = "title" }) end)
            end)
            panel.section("More", function() panel.separator() end, { open = false })
            if mistake then mistake() end
        end"#,
    );
    let nodes = stage.draw(&[]);
    let [Node::Row(row, _), Node::Section(title, more, options)] = nodes.as_slice() else {
        panic!("{nodes:?}");
    };
    assert!(
        matches!(&row[..], [Node::Column(_, column), Node::Scroll(..)] if column.width == Some(90.0))
    );
    assert_eq!(
        (title.as_str(), more.len(), options.open),
        ("More", 1, Some(false))
    );
    // Between the processes it stays the same.
    let sent = serde_json::to_string(&nodes).expect("json");
    assert_eq!(
        serde_json::from_str::<Vec<Node>>(&sent).expect("nodes"),
        nodes
    );

    for (mistake, reason) in [
        (
            r#"panel.text("x", { colour = "red" })"#,
            "unknown field `colour`",
        ),
        (
            r#"panel.text("x", { size = "huge" })"#,
            "unknown variant `huge`",
        ),
        (r#"panel.button("x", 3)"#, "options must be a table"),
        (r#"panel.row(function() error("inside") end)"#, "inside"),
        (r#"panel.grid("x", { { image = "a.png" } })"#, "needs an id"),
        (r#"editor.use("missing.png")"#, "has no file missing.png"),
        (
            r#"editor.openPage("file:///etc/passwd")"#,
            "not the address of a page",
        ),
        (r#"editor.job(77)"#, "no job 77"),
    ] {
        let code = format!("mistake = function() {mistake} end");
        stage.runtime.lua().load(code).exec().expect("set");
        let error = stage.try_draw(&[]).expect_err(mistake);
        assert!(error.contains(reason), "{mistake}: {error}");
    }
    stage
        .runtime
        .lua()
        .load("mistake = nil")
        .exec()
        .expect("set");
    assert_eq!(stage.draw(&[]).len(), 2, "it works again");
}

#[test]
fn a_window_changes_the_scene_that_is_open_now() {
    let stage = Stage::new(
        r#"
        return { draw = function()
            panel.text(`{#editor.entities()} entities, {#editor.selection()} selected`)
            if panel.button("Box") then
                local box = editor.create("Box", { x = 5 })
                editor.addComponent(box, "Rect2D")
                editor.select({ box })
                editor.message("Made a box")
            end
            if panel.button("Half") then
                editor.create("Lost")
                error("no more")
            end
        end }"#,
    );
    // A new scene is not empty.
    stage.scene.borrow_mut().entities.clear();
    assert_eq!(texts(&stage.draw(&[])), ["0 entities, 0 selected"]);
    stage.scene.borrow_mut().add_entity("Other", 0.0, 0.0);
    assert_eq!(texts(&stage.draw(&[])), ["1 entities, 0 selected"]);
    stage.actions();
    assert_eq!(texts(&stage.click("Box")), ["2 entities, 1 selected"]);
    assert_eq!(stage.scene.borrow().entities[1].name, "Box");
    let said = stage.said.borrow();
    let changes = said
        .iter()
        .filter(|message| matches!(message, ToEditor::Changed(_)));
    assert_eq!(changes.count(), 1, "nothing is sent twice");
    assert!(
        said.iter()
            .any(|message| matches!(message, ToEditor::Select(ids) if ids.len() == 1))
    );
    drop(said);
    assert_eq!(stage.actions(), [Action::Message("Made a box".into())]);
    stage
        .try_draw(&[("Half", true.into())])
        .expect_err("an error");
    assert_eq!(stage.scene.borrow().entities.len(), 2, "not half of it");
}

#[test]
fn slow_work_runs_beside_the_window() {
    let stage = Stage::new(
        r#"
        local job
        return {
            add = function(numbers) return { sum = numbers[1] + numbers[2] } end,
            fail = function() error("too hard") end,
            draw = function()
                if panel.button("Add") then job = editor.start("add", { 3, 4 }) end
                if panel.button("Fail") then job = editor.start("fail") end
                if panel.button("None") then job = editor.start("nothing") end
                local now = job and editor.job(job)
                if now and now.error then panel.text(now.error)
                elseif now and not now.running then panel.text(`{now.result.sum}`) end
            end,
        }"#,
    );
    assert_eq!(texts(&stage.click("Add")), ["7"]);
    assert!(
        stage
            .said
            .borrow()
            .iter()
            .any(|message| matches!(message, ToEditor::Files))
    );
    assert!(texts(&stage.click("Fail"))[0].contains("too hard"));
    assert!(texts(&stage.click("None"))[0].contains("no function nothing"));
}

#[test]
fn commands_are_told_that_windows_have_more() {
    let lua = Lua::new();
    let edit = Rc::new(RefCell::new(commands::test_edit(Path::new("nowhere"))));
    commands::install(&lua, &edit, None).expect("installed");
    for code in [
        "panel.text('x')",
        "panel.row(function() end)",
        "editor.close()",
    ] {
        let error = lua.load(code).exec().expect_err(code).to_string();
        assert!(
            error.contains("only the script of a plugin's window"),
            "{error}"
        );
    }
}

fn page(address: &str, body: &str) {
    TEST_PAGES.with_borrow_mut(|pages| pages.insert(address.into(), body.as_bytes().to_vec()));
}

fn font(id: usize) -> Json {
    serde_json::json!({"id": format!("font-{id}"), "family": format!("Font {id}"), "category": "serif",
        "subsets": ["latin"], "weights": [400], "styles": ["normal"], "defSubset": "latin",
        "license": if id == 1 { "GPL" } else { "OFL-1.1" }, "type": "google", "variable": false})
}

#[test]
fn the_assets_window_searches_and_installs() {
    let stage = Stage::assets();
    let list: Vec<_> = (0..3).map(font).collect();
    page(
        "https://api.fontsource.org/v1/fonts",
        &Json::from(list).to_string(),
    );

    let mut details = font(0);
    details["variants"] = serde_json::json!({"400": {"normal": {"latin":
        {"url": {"ttf": "https://cdn.example/font-0.ttf"}}}}});
    page(
        "https://api.fontsource.org/v1/fonts/font-0",
        &details.to_string(),
    );

    // It opens on what most games need first.
    let nodes = stage.draw(&[]);
    assert!(
        texts(&nodes)[0].contains("OpenGameArt"),
        "{:?}",
        texts(&nodes)
    );

    let nodes = stage.draw(&[("kind", "font".into())]);
    let (items, options) = grid(&nodes);
    let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["Font 0", "Font 1", "Font 2"]);
    assert_eq!(items[0].badge_color, "info", "{:?}", items[0]);
    let more = format!("{}\nmore", options.id);
    let nodes = stage.click(&more);
    let (items, options) = grid(&nodes);
    assert_eq!((items.len(), options.more), (3, false), "there are no more");

    // The filter, and a search without a result.
    let nodes = stage.draw(&[("license", "credit".into())]);
    assert_eq!(grid(&nodes).0.len(), 2);
    let nodes = stage.draw(&[("search", "zebra".into())]);
    assert!(
        texts(&nodes)[0].contains("matches \"zebra\""),
        "{:?}",
        texts(&nodes)
    );

    let nodes = stage.draw(&[("search", "".into()), ("license", "any".into())]);
    let id = grid(&nodes).1.id.clone();
    let nodes = stage.draw(&[(&id, "font-0".into())]);
    assert_eq!(grid(&nodes).1.selected, "font-0");
    assert!(
        buttons(&nodes).contains(&"Download"),
        "{:?}",
        buttons(&nodes)
    );
    let nodes = stage.click("download");
    let failed = texts(&nodes)
        .iter()
        .any(|text| text.starts_with("Font 0: "));
    assert!(failed, "nothing is there yet: {:?}", texts(&nodes));

    // As if it had been downloaded.
    let folder = "assets/fonts/fontsource/font-0";
    std::fs::create_dir_all(stage.root.join(folder)).expect("a folder");
    for file in ["font-0.ttf", "SOURCE.txt"] {
        std::fs::write(stage.root.join(folder).join(file), "x").expect("a file");
    }
    let uses = HashMap::from([("font".to_owned(), "Use for selection".to_owned())]);
    stage.window.borrow_mut().look.uses = uses;
    let nodes = stage.draw(&[]);
    assert!(grid(&nodes).0[0].check);
    assert!(
        buttons(&nodes).contains(&"Use for selection"),
        "{:?}",
        buttons(&nodes)
    );
    stage.actions();
    stage.click("use");
    let file = format!("{folder}/font-0.ttf");
    assert_eq!(stage.actions(), [Action::Use(file, None)]);

    // Small windows show one thing at a time.
    stage.window.borrow_mut().look.width = 420.0;
    let nodes = stage.draw(&[]);
    assert!(buttons(&nodes).contains(&"Back"));
    let nodes = stage.click("Back");
    assert_eq!(grid(&nodes).0.len(), 3);

    // The window that chooses materials wants more of them.
    stage.window.borrow_mut().look.place = "materials".into();
    let nodes = stage.draw(&[]);
    let kind = all(&nodes).into_iter().find_map(|node| match node {
        Node::Tabs(value, _, options) if options.id == "kind" => Some(value.clone()),
        _ => None,
    });
    assert_eq!(kind.as_deref(), Some("material"));
}

#[test]
fn both_sides_of_the_connection_understand_each_other() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let window = std::thread::spawn(move || {
        // Someone who does not know the secret is sent away.
        let mut other = TcpStream::connect(("127.0.0.1", port)).expect("connected");
        send(&mut other, &ToEditor::Hello("guess".into())).expect("sent");
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connected");
        send(&mut stream, &ToEditor::Hello("secret".into())).expect("sent");
        let look = Look {
            width: 3.0,
            ..Look::default()
        };
        let got = receive::<ToPlugin>(&mut stream).expect("a message");
        assert!(matches!(got, ToPlugin::Draw { number: 4, look: l, .. } if l == look));
    });
    let mut stream = accept(&listener, "secret").expect("the window");
    let look = Look {
        width: 3.0,
        ..Look::default()
    };
    let events = vec![("a".to_owned(), Json::Null)];
    send(
        &mut stream,
        &ToPlugin::Draw {
            number: 4,
            look,
            events,
        },
    )
    .expect("sent");
    window.join().expect("understood");

    let scene = Scene::default().to_bytes().expect("bytes");
    let sent = serde_json::to_vec(&ToPlugin::Scene(scene.clone())).expect("json");
    let got = serde_json::from_slice(&sent).expect("a message");
    assert!(matches!(got, ToPlugin::Scene(got) if got == scene));
}

/// An example of the section, in the language that a tab is called.
fn manual_example(tab: &str, number: usize) -> String {
    let manual = include_str!("../../docs/manual/plugins.md");
    let section = manual.split("### Windows in the editor").nth(1);
    let example = section.and_then(|text| text.split(&format!("== {tab}\n")).nth(number));
    let example = example.and_then(|text| text.split("```").nth(1));
    let (_, code) = example.and_then(|text| text.split_once('\n')).expect(tab);
    code.to_owned()
}

fn the_manual_example_works(tab: &str, language: crate::project_language::ProjectLanguage) {
    let root = project();
    let family = super::super::Family::Plugin;
    let folder = super::super::packages::create(&root, family, "row", language).expect(tab);
    let code = manual_example(tab, 1);
    let (script, code) = match tab {
        "Luau" => ("window.luau", code),
        "Python" => ("window.py", code),
        "C#" => ("RowWindow.cs", code),
        "JavaScript" => ("window.js", code),
        "TypeScript" => ("window.ts", code),
        "Rust" => (
            "native/src/lib.rs",
            format!("use neolove::Value;\nneolove::entry!(|native| {{\n{code}\n}});\n"),
        ),
        "C" => (
            "native/src/main.c",
            format!("#include <stdio.h>\n#include \"neolove_api.h\"\n{code}"),
        ),
        _ => (
            "native/src/main.cpp",
            format!("#include <string>\n#include \"neolove_api.hpp\"\n{code}"),
        ),
    };
    std::fs::write(folder.join(script), code).expect("the script");
    let script = if script.starts_with("native/") {
        super::super::NATIVE
    } else {
        script
    };
    let stage = Stage::open(root, "row", script);
    stage.scene.borrow_mut().entities.clear();
    let nodes = stage.draw(&[]);
    assert_eq!(texts(&nodes), ["0 entities in the scene"], "{tab}");
    assert_eq!(buttons(&nodes), ["Add them"], "{tab}");
    stage.draw(&[("Name", "Box".into()), ("How many", 2.into())]);
    let nodes = stage.click("Add them");
    assert_eq!(texts(&nodes), ["2 entities in the scene"], "{tab}");
    let scene = stage.scene.borrow();
    assert_eq!(scene.entities[1].name, "Box 2", "{tab}");
    assert_eq!((scene.entities[1].x, scene.entities[1].y), (120.0, 100.0));
    drop(scene);
    assert_eq!(stage.actions(), [Action::Message("Added them".into())]);
}

#[test]
fn the_manual_example_of_a_job_works() {
    page("https://stones.example/news", "New stones");
    for (tab, script) in [
        ("Luau", "window.luau"),
        ("Python", "window.py"),
        ("C#", "NewsWindow.cs"),
        ("JavaScript", "window.js"),
        ("TypeScript", "window.ts"),
    ] {
        let root = project();
        let folder = root.join("plugins/tool");
        std::fs::create_dir_all(&folder).expect("a folder");
        let manifest = format!(
            r#"{{"name": "tool", "version": "1.0.0", "windows": [{{"title": "Tool", "script": "{script}"}}]}}"#
        );
        std::fs::write(folder.join("plugin.json"), manifest).expect("a manifest");
        std::fs::write(folder.join(script), manual_example(tab, 2)).expect("a script");
        let stage = Stage::open(root, "tool", script);
        assert!(texts(&stage.draw(&[])).is_empty(), "{tab}");
        assert_eq!(
            texts(&stage.click("Load the news")),
            ["New stones"],
            "{tab}"
        );
    }
}

#[test]
fn a_window_in_python_starts_its_own_functions() {
    let root = project();
    let folder = root.join("plugins/tool");
    std::fs::create_dir_all(&folder).expect("a folder");
    let manifest = r#"{"name": "tool", "version": "1.0.0", "windows": [{"title": "Tool", "script": "window.py"}]}"#;
    std::fs::write(folder.join("plugin.json"), manifest).expect("a manifest");
    let code = r#"
from neolove import editor, panel

job = None


def double(number):
    return {"number": number * 2}


def draw():
    global job
    if job is None:
        job = editor.start("double", 21)
    now = editor.job(job)
    panel.row(lambda: panel.text("running" if now.running else str(int(now.result.number))))
"#;
    std::fs::write(folder.join("window.py"), code).expect("a script");
    let stage = Stage::open(root, "tool", "window.py");
    assert_eq!(texts(&stage.draw(&[])), ["42"]);
}

macro_rules! manual_examples {
    ($($name:ident: $tab:literal, $language:ident;)*) => {$(
        #[test]
        fn $name() {
            the_manual_example_works($tab, crate::project_language::ProjectLanguage::$language);
        }
    )*};
}

manual_examples! {
    the_manual_example_works_in_luau: "Luau", Luau;
    the_manual_example_works_in_python: "Python", Python;
    the_manual_example_works_in_csharp: "C#", CSharp;
    the_manual_example_works_in_javascript: "JavaScript", JavaScript;
    the_manual_example_works_in_typescript: "TypeScript", TypeScript;
    the_manual_example_works_in_rust: "Rust", Rust;
    the_manual_example_works_in_c: "C", C;
    the_manual_example_works_in_cpp: "C++", Cpp;
}
