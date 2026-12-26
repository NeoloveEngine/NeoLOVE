use super::super::tests::Harness;
use super::*;
use crate::editor::FrameInput;

/// A project with a plugin that has two libraries. No test asks them anything:
/// searches and downloads do not start, and tests send what they would.
fn harness(kind: SceneKind, w: usize, h: usize) -> Harness {
    let harness = Harness::with_size(Scene::new_for_kind(kind), w, h);
    let plugin = harness.app.project_root.join("plugins/free");
    std::fs::create_dir_all(&plugin).expect("plugin folder");
    std::fs::write(
        plugin.join("plugin.json"),
        r#"{"name": "free", "version": "1.0.0", "libraries": [
            {"title": "Game Art", "script": "art.luau",
             "types": ["sprite", "model", "texture", "sound", "music"], "website": "https://art.example"},
            {"title": "Haven", "script": "haven.luau",
             "types": ["material", "texture", "model", "hdri", "font"], "website": "https://haven.example"}]}"#,
    )
    .expect("plugin.json");
    std::fs::write(plugin.join("art.luau"), "return {}").expect("script");
    std::fs::write(plugin.join("haven.luau"), "return {}").expect("script");
    harness
}

fn asset(id: &str, name: &str, license: &str) -> Asset {
    let json = serde_json::json!({"id": id, "name": name, "license": license, "author": "Ada",
        "page": format!("https://art.example/{id}")});
    serde_json::from_value(json).expect("an asset")
}

/// Answers the search that runs.
fn answer(harness: &mut Harness, assets: Vec<Asset>) {
    let browser = &harness.app.assets;
    let search = browser.search.clone().expect("a search");
    let event = Event::Found { search, offset: browser.given, result: Ok(assets) };
    browser.tx.send(event).expect("sent");
    harness.frame(FrameInput::default());
}

/// Puts files where the download of the opened asset would, and reports them.
fn installed(harness: &mut Harness, files: &[&str], targets: Vec<u64>) -> String {
    let opened = harness.app.assets.opened.clone().expect("an opened asset");
    let folder = opened.folder();
    let place = harness.app.project_root.join(&folder);
    std::fs::create_dir_all(&place).expect("folder");
    for file in files.iter().chain(&["SOURCE.txt"]) {
        if file.ends_with(".png") {
            image::RgbaImage::from_pixel(640, 320, image::Rgba([200, 80, 40, 255]))
                .save(place.join(file))
                .expect("picture");
        } else {
            std::fs::write(place.join(file), "{}").expect("file");
        }
    }
    let path = format!("{folder}/{}", files[0]);
    let event = Event::Installed { opened, folder, result: Ok(path.clone()), targets };
    harness.app.assets.tx.send(event).expect("sent");
    harness.frame(FrameInput::default());
    path
}

fn open(harness: &mut Harness, kind: AssetType) {
    harness.app.open_assets(Some(kind));
    harness.frame(FrameInput::default());
}

/// Opens the first asset of a new search.
fn open_first(harness: &mut Harness, kind: AssetType, asset: Asset) {
    open(harness, kind);
    answer(harness, vec![asset]);
    harness.app.open_asset(0);
    harness.frame(FrameInput::default());
}

fn component_json(harness: &Harness, name: &str) -> String {
    let found = harness.app.scene.entities.iter().flat_map(|entity| &entity.components);
    let found = found.filter(|component| component.label() == name).collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "one {name}");
    serde_json::to_string(found[0]).expect("json")
}

#[test]
fn it_searches_the_library_and_shows_more_when_scrolled() {
    let mut harness = harness(SceneKind::TwoD, 1280, 760);
    open(&mut harness, AssetType::Sprite);
    let search = harness.app.assets.search.clone().expect("it searches right away");
    assert_eq!((search.library.title.as_str(), search.query.as_str()), ("Game Art", ""));

    let page = |from: usize| (from..from + 40).map(|i| asset(&i.to_string(), "Tree", "CC0")).collect();
    answer(&mut harness, page(0));
    assert_eq!(harness.app.assets.assets.len(), 40);
    assert!(!harness.app.assets.searching, "the first page fills the window");
    for _ in 0..8 {
        harness.frame(FrameInput { mouse_x: 500.0, mouse_y: 400.0, scroll: -5.0, ..Default::default() });
    }
    assert!(harness.app.assets.searching, "the next page is wanted");
    answer(&mut harness, page(40));
    assert_eq!(harness.app.assets.assets.len(), 80);

    // An answer to an earlier search is not shown.
    let old = harness.app.assets.search.clone().expect("search");
    open(&mut harness, AssetType::Hdri);
    let sent = Event::Found { search: old, offset: 0, result: Ok(page(0)) };
    harness.app.assets.tx.send(sent).expect("sent");
    harness.frame(FrameInput::default());
    assert!(harness.app.assets.assets.is_empty());
    answer(&mut harness, Vec::new());
    assert!(harness.app.assets.exhausted);
    assert_eq!(harness.app.assets.status, "Haven has nothing like this");
    harness.frame(FrameInput::default());
    assert!(!harness.app.assets.searching, "it does not ask again");
}

#[test]
fn enter_searches_and_the_cross_starts_over() {
    let mut harness = harness(SceneKind::TwoD, 1280, 760);
    open(&mut harness, AssetType::Sprite);
    harness.app.popup = Some(Popup::Assets {
        query: "tree".into(),
        scroll: 0.0,
    });
    let query = |harness: &Harness| harness.app.assets.search.as_ref().map(|s| s.query.clone());
    harness.click(500.0, 127.0);
    assert_eq!(query(&harness).as_deref(), Some(""), "not while it is typed");
    harness.frame(FrameInput {
        enter: true,
        ..Default::default()
    });
    assert_eq!(query(&harness).as_deref(), Some("tree"));
    harness.click(957.0, 127.0);
    harness.frame(FrameInput::default());
    assert_eq!(query(&harness).as_deref(), Some(""));
}

#[test]
fn the_license_filter_hides_assets_but_not_unknown_ones() {
    let mut harness = harness(SceneKind::TwoD, 1280, 760);
    harness.app.assets.license = LicenseFilter::Credit;
    open(&mut harness, AssetType::Sprite);
    let given = ["CC0", "CC-BY 4.0", "", "CC-BY-SA 3.0", "CC-BY-NC 4.0"];
    answer(&mut harness, given.iter().map(|license| asset(license, "Tree", license)).collect());
    let shown: Vec<_> = harness.app.assets.assets.iter().map(|asset| asset.id.as_str()).collect();
    assert_eq!(shown, ["CC0", "CC-BY 4.0", ""]);
    assert_eq!(harness.app.assets.given, 5, "the next page starts after all of them");
}

#[test]
fn downloads_tell_where_files_went_and_what_failed() {
    let mut harness = harness(SceneKind::TwoD, 1280, 760);
    open_first(&mut harness, AssetType::Sprite, asset("tree", "Tree", "CC0"));
    let opened = harness.app.assets.opened.clone().expect("opened");
    harness.app.download_asset(&opened);
    harness.app.download_asset(&opened);
    assert_eq!(harness.app.assets.downloads.len(), 1, "once is enough");
    harness.frame(FrameInput::default());
    let event = Event::Installed {
        folder: opened.folder(),
        opened,
        result: Err("could not reach art.example".into()),
        targets: Vec::new(),
    };
    harness.app.assets.tx.send(event).expect("sent");
    harness.frame(FrameInput::default());
    let problem = harness.app.assets.opened.as_ref().and_then(|opened| opened.problem.clone());
    assert_eq!(problem.as_deref(), Some("could not reach art.example"));
    assert_eq!(harness.app.status, "Tree: could not reach art.example");

    installed(&mut harness, &["tree.png"], Vec::new());
    assert_eq!(harness.app.status, "Added Tree to assets/sprites/game-art/tree");
}

#[test]
fn a_picture_and_a_sound_go_in_the_middle_of_a_2d_scene() {
    let mut harness = harness(SceneKind::TwoD, 1280, 760);
    open_first(&mut harness, AssetType::Sprite, asset("tree", "Tree", "CC0"));
    let path = installed(&mut harness, &["tree.png"], Vec::new());
    assert_eq!(harness.app.asset_use(&path), Some("Add to scene"));
    harness.app.use_asset(&path);
    assert!(component_json(&harness, "Sprite2D").contains(&path));
    let entity = harness.app.scene.entities.last().expect("an entity");
    assert_eq!((entity.name.as_str(), entity.size_x, entity.size_y), ("tree", 512.0, 256.0));

    harness.app.use_asset("assets/sounds/game-art/pop/pop.wav");
    assert!(component_json(&harness, "SpatialSound2D").contains("pop.wav"));
}

#[test]
fn a_sky_a_model_and_a_material_find_their_place_in_3d() {
    let mut harness = harness(SceneKind::ThreeD, 1280, 760);
    let folder = harness.app.project_root.join("assets/hdris/haven");
    std::fs::create_dir_all(&folder).expect("a folder");
    for name in ["dawn_2k.hdr", "noon_2k.hdr"] {
        let sky = crate::hdri::tests::radiance(16, 8, |_, _| [2.0, 1.0, 0.5]);
        std::fs::write(folder.join(name), sky).expect("a sky");
    }
    harness.app.use_asset("assets/hdris/haven/dawn_2k.hdr");
    let sky = component_json(&harness, "Environment3D");
    assert!(sky.contains("dawn_2k.hdr") && sky.contains("equirectangular"), "{sky}");
    harness.app.use_asset("assets/hdris/haven/noon_2k.hdr");
    let sky = component_json(&harness, "Environment3D");
    assert!(sky.contains("noon_2k.hdr"), "the environment is used again: {sky}");

    let id = harness.app.scene.add_entity("Part", 0.0, 0.0).id;
    let part = harness.app.scene.entity_mut(id).expect("part");
    part.components.push(Component::core("MeshRenderer3D"));
    harness.app.select_only(id);
    open_first(&mut harness, AssetType::Material, asset("oak", "Oak", "CC0"));
    let path = installed(&mut harness, &["oak.neomaterial"], vec![id]);
    assert_eq!(harness.app.status, "Added Oak and applied it to 1 part");
    let part = serde_json::to_string(harness.app.scene.entity(id).expect("part")).expect("json");
    assert!(part.contains(&path), "{part}");

    let texture = "assets/textures/haven/wall/wall.png";
    assert_eq!(harness.app.asset_use(texture), Some("Use as texture"));
    harness.app.use_asset(texture);
    let part = serde_json::to_string(harness.app.scene.entity(id).expect("part")).expect("json");
    assert!(part.contains(texture), "{part}");
}

#[test]
fn it_fits_small_windows_and_helps_without_libraries() {
    for (w, h) in [(420, 320), (640, 480), (1000, 600)] {
        let mut harness = harness(SceneKind::ThreeD, w, h);
        for kind in AssetType::ALL {
            open_first(&mut harness, kind, asset("a", "A very long name for a thing", ""));
            installed(&mut harness, &["a.png", "b.txt"], Vec::new());
            assert!(harness.app.assets.opened.is_some());
        }
        harness.app.assets.choosing_license = true;
        harness.frame(FrameInput::default());
    }
    let mut harness = Harness::new(Scene::default());
    harness.app.open_assets(None);
    harness.frame(FrameInput::default());
    let (x, y) = (harness.w as f32 * 0.5 - 90.0, 40.0 + 680.0 * 0.5 - 90.0 + 134.0);
    harness.click(x, y);
    assert!(matches!(harness.app.popup, Some(Popup::Plugins { browse: true, .. })));
}
