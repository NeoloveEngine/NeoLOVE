use super::super::tests::Harness;
use super::*;
use crate::editor::FrameInput;
use crate::editor::docs::InputState;

/// An editor whose project has a plugin with two windows. Their scripts do not run:
/// tests say what these would draw.
fn harness(kind: SceneKind) -> Harness {
    let mut harness = Harness::new(Scene::new_for_kind(kind));
    let plugin = harness.app.project_root.join("plugins/tool");
    std::fs::create_dir_all(&plugin).expect("plugin folder");
    std::fs::write(
        plugin.join("plugin.json"),
        r#"{"name": "tool", "version": "1.0.0", "windows": [
            {"title": "Tool", "script": "tool.luau", "icon": "cloud", "width": 500, "height": 400,
             "places": ["project"]},
            {"title": "Other", "script": "tool.luau"}]}"#,
    )
    .expect("plugin.json");
    std::fs::write(plugin.join("tool.luau"), "return {}").expect("script");
    harness.app.forget_plugin_windows();
    harness
}

struct Window {
    id: u32,
    size: (usize, usize),
    input: InputState,
}

impl Window {
    fn open(harness: &mut Harness, nodes: Vec<Node>) -> Self {
        harness.app.perform(Action::OpenPluginWindow("tool".into(), 0, "menu"));
        let id = *harness.app.open_plugin_panels().last().expect("a window");
        let mut window = Self { id, size: (500, 400), input: InputState::default() };
        window.draws(harness, nodes);
        window
    }

    /// The script answers everything that was asked, and is busy again: events wait.
    fn draws(&mut self, harness: &mut Harness, nodes: Vec<Node>) {
        let number = self.panel(harness).number;
        let view = ToEditor::View { number, nodes, title: None };
        harness.app.panel_message(self.id, view);
        self.panel(harness).asked = Some(Instant::now());
        self.frame(harness, FrameInput::default());
    }

    fn panel<'a>(&self, harness: &'a mut Harness) -> &'a mut Panel {
        harness.app.panels.get(self.id).expect("a panel")
    }

    fn frame(&mut self, harness: &mut Harness, input: FrameInput) -> Vec<u32> {
        let (w, h) = self.size;
        let mut pixels = vec![0; w * h];
        let painter = Painter::new(&mut pixels, w, h, crate::editor::ui::load_fonts().expect("fonts"));
        let theme = harness.app.theme();
        self.input.frame(painter, input, theme, |ui| harness.app.frame_plugin_panel(ui, self.id));
        pixels
    }

    fn click(&mut self, harness: &mut Harness, x: f32, y: f32) {
        let at = FrameInput { mouse_x: x, mouse_y: y, ..FrameInput::default() };
        self.frame(harness, FrameInput { mouse_pressed: true, mouse_down: true, ..at.clone() });
        self.frame(harness, at);
    }

    /// What the script is told next.
    fn events(&self, harness: &mut Harness) -> Vec<(String, Json)> {
        std::mem::take(&mut self.panel(harness).events)
    }
}

fn nodes(json: Json) -> Vec<Node> {
    serde_json::from_value(json).expect("nodes")
}

fn event(id: &str, value: impl Into<Json>) -> (String, Json) {
    (id.to_owned(), value.into())
}

#[test]
fn windows_are_in_the_menus_and_open_once() {
    let mut harness = harness(SceneKind::TwoD);
    let windows = harness.app.plugin_windows();
    let items = harness.app.plugin_window_items(&windows, "menu");
    let labels: Vec<_> = items.iter().map(|item| (item.label.as_str(), item.glyph)).collect();
    assert_eq!(labels, [("Tool", icon::CLOUD_DOWNLOAD), ("Other", icon::EXTENSION)]);
    assert_eq!(harness.app.plugin_windows_at("project").len(), 1);

    harness.app.perform(items[0].action.clone());
    harness.app.perform(items[1].action.clone());
    harness.app.perform(items[0].action.clone());
    let open = harness.app.open_plugin_panels();
    assert_eq!(open.len(), 2);
    let first = EditorWidget::Plugin(open[0]);
    assert_eq!(harness.app.widget_title(first), "Tool");
    assert_eq!(harness.app.widget_window_size(first), (500.0, 400.0));
    assert!(harness.app.take_plugin_panel_raise(open[0]) && !harness.app.take_plugin_panel_raise(open[0]));
    harness.app.close_detached_widget(first);
    assert!(!harness.app.widget_undocked(first) && harness.app.widget_undocked(EditorWidget::Plugin(open[1])));
    harness.frame(FrameInput::default());
    assert_eq!(harness.app.panels.panels.len(), 1, "nothing is left of it");

    harness.app.perform(Action::OpenPluginWindow("gone".into(), 0, "menu"));
    assert!(harness.app.status.contains("no longer has this window"));
}

#[test]
fn clicks_and_texts_reach_the_script() {
    let mut harness = harness(SceneKind::TwoD);
    let mut window = Window::open(
        &mut harness,
        nodes(serde_json::json!([
            {"Button": ["Go", {"id": "go", "width": 100.0}]},
            {"Checkbox": [false, {"id": "sure", "label": "Sure"}]},
            {"Input": ["a", {"id": "name"}]},
            {"Search": ["", {"id": "find", "label": "Find"}]},
            {"Number": [2.0, {"id": "size", "min": 1.0, "max": 5.0}]},
            {"Dropdown": ["x", [{"id": "x", "name": "First"}, {"id": "y", "name": "Second"}], {"id": "kind"}]},
            {"Button": ["No", {"id": "no", "disabled": "why"}]},
            {"Tabs": ["1", [{"id": "1", "name": "One"}, {"id": "2", "name": "Two"}], {"id": "tab"}]},
        ])),
    );
    // Lines of 26 with 8 between them, from 12 on.
    let y = |line: usize| 12.0 + 34.0 * line as f32 + 13.0;
    window.events(&mut harness);
    window.click(&mut harness, 60.0, y(0));
    window.click(&mut harness, 60.0, y(0));
    assert_eq!(window.events(&mut harness), [event("go", true), event("go", true)]);
    window.click(&mut harness, 21.0, y(1));
    assert_eq!(window.events(&mut harness), [event("sure", true)]);
    window.click(&mut harness, 21.0, y(1));
    assert_eq!(window.events(&mut harness), [event("sure", false)], "its box shows the click at once");

    window.click(&mut harness, 300.0, y(2));
    window.frame(&mut harness, FrameInput { typed: "b".into(), ..Default::default() });
    window.frame(&mut harness, FrameInput { typed: "c".into(), ..Default::default() });
    assert_eq!(window.events(&mut harness), [event("name", "abc")]);

    window.click(&mut harness, 300.0, y(3));
    window.frame(&mut harness, FrameInput { typed: "tree".into(), ..Default::default() });
    assert!(window.events(&mut harness).is_empty(), "not while it is typed");
    window.frame(&mut harness, FrameInput { enter: true, ..Default::default() });
    assert_eq!(window.events(&mut harness), [event("find", "tree")]);

    window.click(&mut harness, 300.0, y(4));
    window.frame(&mut harness, FrameInput { typed: "9".into(), ..Default::default() });
    window.click(&mut harness, 480.0, 390.0);
    assert_eq!(window.events(&mut harness), [event("size", 5.0)], "it counts when the field is left");

    window.click(&mut harness, 300.0, y(5));
    assert!(window.events(&mut harness).is_empty());
    // The menu is below, on top of the other parts.
    window.click(&mut harness, 300.0, y(5) + 13.0 + 7.0 + 28.0 + 14.0);
    assert_eq!(window.events(&mut harness), [event("kind", "y")]);
    window.click(&mut harness, 60.0, y(6));
    assert!(window.events(&mut harness).is_empty());
    window.click(&mut harness, 200.0, y(7));
    assert_eq!(window.events(&mut harness), [event("tab", "2")]);
}

#[test]
fn grids_ask_for_more_and_say_what_was_clicked() {
    let mut harness = harness(SceneKind::TwoD);
    let grid = |count: usize| {
        let items: Vec<_> = (0..count).map(|id| serde_json::json!({"id": id, "name": "Tree"})).collect();
        nodes(serde_json::json!([
            {"Text": ["Trees", {}]},
            {"Row": [[{"Grid": [items, {"id": "trees", "more": true}]},
                      {"Box": [[{"Text": ["One of them", {}]}], {"width": 120.0}]}], {}]},
            {"Text": ["status", {"size": "small"}]},
        ]))
    };
    let mut window = Window::open(&mut harness, grid(4));
    assert_eq!(window.events(&mut harness), [event("trees\nmore", true)], "there is room for more");
    window.frame(&mut harness, FrameInput::default());
    assert!(window.events(&mut harness).is_empty(), "once is enough");
    window.draws(&mut harness, grid(60));
    assert!(window.events(&mut harness).is_empty());
    window.click(&mut harness, 40.0, 80.0);
    assert_eq!(window.events(&mut harness), [event("trees", "0")]);
    for _ in 0..30 {
        let scroll = FrameInput { mouse_x: 40.0, mouse_y: 80.0, scroll: -5.0, ..Default::default() };
        window.frame(&mut harness, scroll);
    }
    assert_eq!(window.events(&mut harness), [event("trees\nmore", true)]);
}

#[test]
fn every_part_fits_in_every_size() {
    let mut harness = harness(SceneKind::ThreeD);
    let every = serde_json::json!([
        {"Text": ["A text that is so long that it needs several lines in a small window", {"lines": 2}]},
        {"Row": [[{"Text": ["Left, which gives way", {}]}, {"Input": ["", {"id": "a", "label": "Name"}]},
                  {"Button": ["Add", {"id": "b", "icon": "add", "primary": true}]},
                  {"Button": ["Bin", {"id": "c", "icon": "delete", "compact": true}]}], {}]},
        {"Slider": [0.4, {"id": "d", "label": "Much", "min": 0.0, "max": 1.0, "step": 0.1}]},
        {"Image": ["missing.png", {}]}, {"Badge": ["CC0", {"color": "good"}]},
        {"Link": ["Page", "https://example.com", {"icon": "link"}]}, {"Listen": ["pop.wav", {}]},
        {"Progress": [null, {"text": "Working"}]}, "Separator", {"Space": 4.0},
        {"List": [[{"id": "1", "name": "One", "icon": "file", "badge": "new"}], {"id": "e"}]},
        {"Section": ["More", [{"Text": ["inside", {}]}], {"id": "f"}]},
        {"Scroll": [[{"Text": ["scrolls", {}]}, {"Grid": [[{"id": "1", "name": "x"}], {"id": "g"}]}], {"id": "h"}]},
        {"Notice": ["Nothing", {"text": "Look elsewhere"}, "search"]},
    ]);
    let mut window = Window::open(&mut harness, nodes(every));
    for size in [(200, 200), (420, 300), (500, 1400), (1200, 700)] {
        window.size = size;
        for scroll in [0.0, -3.0, -90.0, 90.0] {
            let input = FrameInput { mouse_x: 100.0, mouse_y: 100.0, scroll, ..Default::default() };
            let pixels = window.frame(&mut harness, input);
            assert!(pixels.iter().any(|pixel| *pixel != pixels[0]), "{size:?}");
        }
    }
}

#[test]
fn a_script_changes_the_scene_in_one_step() {
    let mut harness = harness(SceneKind::TwoD);
    let window = Window::open(&mut harness, Vec::new());
    harness.frame(FrameInput::default());
    harness.app.panel_message(window.id, ToEditor::WantsScene);
    let mut scene = Scene::from_bytes(window.panel(&mut harness).given.as_ref().expect("the scene")).expect("a scene");
    let count = scene.entities.len();
    let ids = [scene.add_entity("One", 0.0, 0.0).id, scene.add_entity("Two", 0.0, 0.0).id];
    let changed = scene.to_bytes().expect("bytes");
    harness.app.panel_message(window.id, ToEditor::Changed(changed.clone()));
    harness.app.panel_message(window.id, ToEditor::Select(vec![ids[1], 99_999]));
    assert_eq!(harness.app.scene.entities.len(), count + 2);
    assert_eq!(harness.app.selection_ids_ordered(), [ids[1]]);
    harness.frame(FrameInput::default());
    harness.frame(FrameInput::default());
    harness.frame(FrameInput { undo: true, ..Default::default() });
    assert_eq!(harness.app.scene.entities.len(), count);

    // Nothing is lost if the person was faster.
    harness.app.panel_message(window.id, ToEditor::WantsScene);
    harness.app.scene.add_entity("Mine", 0.0, 0.0);
    harness.app.panel_message(window.id, ToEditor::Changed(changed));
    assert_eq!(harness.app.scene.entities.len(), count + 1);
    assert!(harness.app.status.contains("Try again"));
}

#[test]
fn a_problem_is_shown_until_it_starts_again() {
    let mut harness = harness(SceneKind::TwoD);
    let mut window = Window::open(&mut harness, Vec::new());
    harness.app.panel_message(window.id, ToEditor::Failed("window.luau:3: oh no".into()));
    window.frame(&mut harness, FrameInput::default());
    window.click(&mut harness, 60.0, 372.0);
    assert!(window.panel(&mut harness).problem.is_none());
}

// ---- Using files -------------------------------------------------------------------

fn component_json(harness: &Harness, name: &str) -> String {
    let found = harness.app.scene.entities.iter().flat_map(|entity| &entity.components);
    let found = found.filter(|component| component.label() == name).collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "one {name}");
    serde_json::to_string(found[0]).expect("json")
}

#[test]
fn a_picture_and_a_sound_go_in_the_middle_of_a_2d_scene() {
    let mut harness = harness(SceneKind::TwoD);
    let path = "assets/tree.png";
    std::fs::create_dir_all(harness.app.project_root.join("assets")).expect("a folder");
    image::RgbaImage::from_pixel(640, 320, image::Rgba([200, 80, 40, 255]))
        .save(harness.app.project_root.join(path))
        .expect("a picture");
    assert_eq!(harness.app.asset_use(path), Some("Add to scene"));
    assert_eq!(harness.app.uses().get("picture").map(String::as_str), Some("Add to scene"));
    assert!(!harness.app.uses().contains_key("model"));
    harness.app.use_file(path, None);
    assert!(component_json(&harness, "Sprite2D").contains(path));
    let entity = harness.app.scene.entities.last().expect("an entity");
    assert_eq!((entity.name.as_str(), entity.size_x, entity.size_y), ("tree", 512.0, 256.0));

    harness.app.use_file("assets/sounds/pop.wav", None);
    assert!(component_json(&harness, "SpatialSound2D").contains("pop.wav"));
    harness.app.use_file("notes.txt", None);
    assert_eq!(harness.app.status, "Nothing here can use notes.txt");
}

#[test]
fn a_sky_and_a_material_find_their_place_in_3d() {
    let mut harness = harness(SceneKind::ThreeD);
    let folder = harness.app.project_root.join("assets/hdris/haven");
    std::fs::create_dir_all(&folder).expect("a folder");
    for name in ["dawn_2k.hdr", "noon_2k.hdr"] {
        let sky = crate::hdri::tests::radiance(16, 8, |_, _| [2.0, 1.0, 0.5]);
        std::fs::write(folder.join(name), sky).expect("a sky");
    }
    harness.app.use_file("assets/hdris/haven/dawn_2k.hdr", None);
    let sky = component_json(&harness, "Environment3D");
    assert!(sky.contains("dawn_2k.hdr") && sky.contains("equirectangular"), "{sky}");
    harness.app.use_file("assets/hdris/haven/noon_2k.hdr", None);
    let sky = component_json(&harness, "Environment3D");
    assert!(sky.contains("noon_2k.hdr"), "the environment is used again: {sky}");

    let mut part = |name: &str| {
        let id = harness.app.scene.add_entity(name, 0.0, 0.0).id;
        let part = harness.app.scene.entity_mut(id).expect("part");
        part.components.push(Component::core("MeshRenderer3D"));
        id
    };
    let (first, second) = (part("First"), part("Second"));
    harness.app.select_only(second);
    // A material goes on what was selected when its download started.
    std::fs::write(harness.app.project_root.join("oak.neomaterial"), "{}").expect("a material");
    harness.app.use_file("oak.neomaterial", Some(&[first, 99_999]));
    let json = |harness: &Harness, id| serde_json::to_string(harness.app.scene.entity(id).expect("part")).expect("json");
    assert!(json(&harness, first).contains("oak.neomaterial"));
    assert!(!json(&harness, second).contains("oak.neomaterial"));
    assert_eq!(harness.app.selection_ids_ordered(), [second]);
    let texture = "assets/textures/haven/wall/wall.png";
    assert_eq!(harness.app.asset_use(texture), Some("Use as texture"));
    harness.app.use_file(texture, None);
    assert!(json(&harness, second).contains(texture));
}
