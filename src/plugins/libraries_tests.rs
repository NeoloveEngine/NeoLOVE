use std::io::Write;

use super::super::commands::{Job, Outcome, TEST_PAGES, main};
use super::*;
use crate::scene::Scene;

struct Project(PathBuf);
impl Project {
    /// With the plugin that is in `examples/plugins/assets`.
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("neolove-libraries-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("a folder");
        let root = dunce::canonicalize(root).expect("its path");
        std::fs::write(root.join("neolove.toml"), "[project]\n").expect("settings");
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/assets");
        super::super::packages::add(
            &root,
            crate::plugins::Family::Plugin,
            &example.to_string_lossy(),
            false,
        )
        .expect("installed");
        Self(root)
    }

    fn library(&self, title: &str) -> Library {
        libraries(&self.0)
            .into_iter()
            .find(|library| library.title == title)
            .expect("a library")
    }

    /// Like `ask`, in this process.
    fn ask(&self, task: Task) -> Result<Json, String> {
        let folder = self.0.join(".neolove/plugin-commands/test");
        std::fs::create_dir_all(&folder).expect("a folder");
        let job = Job {
            root: self.0.clone(),
            plugin: "assets".into(),
            task,
        };
        let job = serde_json::to_vec(&job).expect("a job");
        std::fs::write(folder.join("job"), job).expect("a file");
        let scene = Scene::default().to_bytes().expect("a scene");
        std::fs::write(folder.join("scene"), scene).expect("a file");
        main(&folder).expect("an outcome");
        let outcome = std::fs::read(folder.join("outcome")).expect("an outcome");
        let outcome: Outcome = serde_json::from_slice(&outcome).expect("an outcome");
        std::fs::remove_dir_all(folder).expect("removed");
        outcome.error.map_or(Ok(outcome.answer), Err)
    }

    fn search(
        &self,
        library: &str,
        kind: AssetType,
        license: LicenseFilter,
        query: &str,
        offset: usize,
    ) -> Result<Vec<Asset>, String> {
        read_assets(self.ask(Task::Search {
            library: self.library(library).index,
            kind,
            license,
            query: query.into(),
            offset,
        })?)
    }

    fn details(&self, library: &str, asset: &Asset) -> Result<Asset, String> {
        let library = self.library(library).index;
        let task = Task::Details {
            library,
            asset: asset.all.clone(),
        };
        with_details(asset, self.ask(task)?)
    }

    fn install(
        &self,
        library: &str,
        kind: AssetType,
        asset: &Asset,
        choice: &str,
    ) -> Result<String, String> {
        let index = self.library(library).index;
        let path = self.ask(install_task(index, kind, asset, choice))?;
        Ok(path.as_str().expect("a path").to_owned())
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn names(&self, folder: &str) -> Vec<String> {
        files(&self.0.join(folder), "")
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const ANY: LicenseFilter = LicenseFilter::Any;

fn page(url: &str, body: impl Into<Vec<u8>>) {
    TEST_PAGES.with_borrow_mut(|pages| pages.insert(url.to_owned(), body.into()));
}

fn jpeg(size: u32, value: u8) -> Vec<u8> {
    let picture = image::GrayImage::from_pixel(size, size, image::Luma([value]));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(picture)
        .write_to(&mut out, image::ImageOutputFormat::Jpeg(95))
        .expect("a picture");
    out.into_inner()
}

fn archive(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("an entry");
        writer.write_all(bytes).expect("a file");
    }
    writer.finish().expect("an archive").into_inner()
}

const CATALOGUE: &str = "https://ambientcg.com/api/v2/full_json?type=Material&include=downloadData,previewData,dimensionsData&sort=Popular&limit=30";

#[test]
fn ambientcg_materials_are_found_and_installed() {
    let project = Project::new();
    page(
        &format!("{CATALOGUE}&offset=30&q=red%20brick%26"),
        r#"{"foundAssets": [
            {"assetId": "Bricks105", "displayName": "Bricks \"105\"", "displayCategory": "Bricks",
             "dimensionX": 200, "dimensionY": "100", "previewImage": {"128-PNG": "https://x/b.png"},
             "downloadFolders": {"default": {"downloadFiletypeCategories": {"zip": {"downloads": [
               {"attribute": "1K-JPG", "fullDownloadPath": "https://x/1k.zip", "size": 1048576},
               {"attribute": "2K-JPG", "fullDownloadPath": "https://x/2k.zip", "size": 2},
               {"attribute": "1K-PNG", "fullDownloadPath": "https://x/png.zip", "size": 2}]}}}}},
            {"assetId": "Leaves001", "dimensionX": 0, "previewImage": null,
             "downloadFolders": {"default": {"downloadFiletypeCategories": {"zip": {"downloads": [
               {"attribute": "1K-JPG", "downloadLink": "https://x/leaves.zip"}]}}}}},
            {"assetId": "Gone001", "downloadFolders": []},
            {"assetId": "../.."}]}"#,
    );
    let search =
        |query: &str, offset| project.search("ambientCG", AssetType::Material, ANY, query, offset);
    let found = search("red brick&", 30).expect("materials");
    assert_eq!(found.len(), 3);
    let bricks = &found[0];
    assert_eq!(
        (bricks.details.as_str(), Terms::of(&bricks.license)),
        ("Bricks", Terms::Free)
    );
    assert_eq!(bricks.page, "https://ambientcg.com/a/Bricks105");
    let choices: Vec<_> = bricks
        .choices
        .iter()
        .map(|choice| choice.name.as_str())
        .collect();
    assert_eq!(choices, ["1K · 1.0 MB", "2K · 1 KB"]);
    assert_eq!(bricks.preview, "https://x/b.png");
    assert_eq!(
        (found[1].name.as_str(), found[1].preview.as_str()),
        ("Leaves001", "")
    );
    page(&format!("{CATALOGUE}&offset=0"), r#"{"foundAssets": []}"#);
    assert!(search("", 0).expect("nothing").is_empty());
    let error = search("offline", 0).expect_err("no answer");
    assert!(error.contains("HTTP 404"), "{error}");

    page(
        "https://x/1k.zip",
        archive(&[
            ("Bricks105_1K-JPG_Color.jpg", jpeg(16, 200)),
            ("Bricks105_1K-JPG_NormalGL.jpg", jpeg(16, 128)),
            ("Bricks105_1K-JPG_NormalDX.jpg", jpeg(16, 1)),
            ("Bricks105_1K-JPG_Roughness.jpg", jpeg(16, 180)),
            ("Bricks105_1K-JPG.blend", vec![1, 2, 3]),
        ]),
    );
    let install = |asset: &Asset, choice: &str| {
        project.install("ambientCG", AssetType::Material, asset, choice)
    };
    let path = install(bricks, "").expect("installed");
    let folder = "assets/materials/ambientcg/Bricks105";
    assert_eq!(path, format!("{folder}/Bricks105.neomaterial"));
    assert!(installed(&project.0, folder));
    assert_eq!(
        project.names(folder),
        [
            "Bricks105.neomaterial",
            "Bricks105_color.jpg",
            "Bricks105_normal.jpg",
            "Bricks105_orm.png"
        ]
    );
    let read = |path: &str| -> crate::assets::Material3DFile {
        serde_json::from_str(&project.read(path)).expect("a material")
    };
    let material = read(&path);
    assert_eq!(
        material.box_mapping.map(|mapping| mapping.tile),
        Some([2.0, 1.0])
    );
    assert!(material.normal_texture.is_some() && material.metallic_roughness_texture.is_some());
    let packed = image::open(project.0.join(folder).join("Bricks105_orm.png"))
        .expect("a picture")
        .to_rgba8();
    let [r, g, b, a] = packed.get_pixel(3, 3).0;
    assert_eq!((packed.dimensions(), r, b, a), ((16, 16), 255, 255, 255));
    assert!(g.abs_diff(180) < 4, "{g}");
    assert!(!project.0.join(".neolove/plugin-commands/test").exists());
    let source = project.read(&format!("{folder}/{SOURCE}"));
    assert!(source.starts_with("Title: Bricks \"105\"\nAuthor: ambientCG\nPage: https://ambientcg.com/a/Bricks105\nLicense: CC0 1.0\n"), "{source}");

    // A failed second try leaves the first one alone.
    page(
        "https://x/2k.zip",
        archive(&[("../../outside.jpg", vec![1])]),
    );
    let error = install(bricks, "2K").expect_err("a bad archive");
    assert!(error.contains("not a path in the archive"), "{error}");
    assert_eq!(project.names(folder).len(), 4);
    let error = install(&found[2], "").expect_err("no download");
    assert!(error.contains("no 1K download"), "{error}");
    assert!(
        !project
            .0
            .join("assets/materials/ambientcg/Gone001")
            .exists()
    );

    // Transparency goes into the color texture, also from a smaller picture.
    page(
        "https://x/leaves.zip",
        archive(&[
            ("Leaves001_1K-JPG_Color.jpg", jpeg(16, 90)),
            ("Leaves001_1K-JPG_Opacity.jpg", jpeg(8, 30)),
        ]),
    );
    let path = install(&found[1], "").expect("installed");
    let text = project.read(&path);
    assert!(text.contains(r#""alpha_mode": "mask""#) && text.contains("Leaves001_color.png"));
    let color = image::open(project.0.join(&path).with_file_name("Leaves001_color.png"))
        .expect("a picture")
        .to_rgba8();
    let [r, _, _, a] = color.get_pixel(15, 15).0;
    assert!(r.abs_diff(90) < 4 && a.abs_diff(30) < 4, "{r} {a}");
}

#[cfg(feature = "exr")]
#[test]
fn ambientcg_skies_become_hdr_files_as_bright_as_they_were() {
    let project = Project::new();
    page(
        &CATALOGUE
            .replace("Material", "HDRI")
            .replace("limit=30", "limit=30&offset=0"),
        r#"{"foundAssets": [{"assetId": "DaySkyHDRI001",
             "downloadFolders": {"default": {"downloadFiletypeCategories": {"zip": {"downloads": [
               {"attribute": "1K", "fullDownloadPath": "https://x/sky1.zip"},
               {"attribute": "2K", "fullDownloadPath": "https://x/sky2.zip"}]}}}}}]}"#,
    );
    let found = project
        .search("ambientCG", AssetType::Hdri, ANY, "", 0)
        .expect("skies");
    assert_eq!(found[0].choice, "2K");
    let sky = image::Rgb32FImage::from_pixel(8, 4, image::Rgb([20.0, 1.0, 0.25]));
    let mut exr = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb32F(sky)
        .write_to(&mut exr, image::ImageOutputFormat::OpenExr)
        .expect("a picture");
    page(
        "https://x/sky2.zip",
        archive(&[
            ("DaySkyHDRI001_2K_TONEMAPPED.jpg", jpeg(8, 9)),
            ("DaySkyHDRI001_2K_HDR.exr", exr.into_inner()),
        ]),
    );
    let path = project
        .install("ambientCG", AssetType::Hdri, &found[0], "")
        .expect("installed");
    assert_eq!(
        path,
        "assets/hdris/ambientcg/DaySkyHDRI001/DaySkyHDRI001_2K.hdr"
    );
    // `image::open` would cut off what is brighter than a screen.
    let sky = std::fs::read(project.0.join(path)).expect("a file");
    let sky = image::codecs::hdr::HdrDecoder::new(&sky[..]).expect("a picture");
    let [r, g, b] = sky.read_image_hdr().expect("pixels")[10].0;
    assert!(
        (r - 20.0).abs() < 0.2 && (g - 1.0).abs() < 0.1 && (b - 0.25).abs() < 0.1,
        "{r} {g} {b}"
    );
}

#[test]
fn poly_haven_is_searched_by_words_and_offers_its_sizes() {
    let project = Project::new();
    let list = |kind: &str| format!("https://api.polyhaven.com/assets?type={kind}");
    page(
        &list("hdris"),
        r#"{"dull_field": {"name": "Dull Field", "download_count": 5, "tags": ["grass"], "categories": ["outdoor", "nature"],
              "authors": {"Sam B": "All", "Kim A": "photography"}, "description": "A field."},
            "bright_field": {"name": "Bright Field", "download_count": 90, "tags": [], "categories": ["outdoor"]},
            "studio": {"name": "Studio", "download_count": 900}}"#,
    );
    let found = project
        .search("Poly Haven", AssetType::Hdri, ANY, "field OUTDOOR", 0)
        .expect("skies");
    let ids: Vec<_> = found.iter().map(|asset| asset.id.as_str()).collect();
    assert_eq!(ids, ["bright_field", "dull_field"]);
    let field = &found[1];
    assert_eq!((field.author.as_str(), field.more), ("Kim A, Sam B", true));
    let files = "https://api.polyhaven.com/files";
    page(
        &format!("{files}/dull_field"),
        r#"{"hdri": {"1k": {"hdr": {"size": 1435119, "url": "https://x/f_1k.hdr"}},
                     "2k": {"hdr": {"size": 5435119, "url": "https://x/f_2k.hdr"}, "exr": {}}}, "tonemapped": {"size": 1, "url": "x"}}"#,
    );
    let field = project.details("Poly Haven", field).expect("details");
    assert_eq!(
        (field.choice.as_str(), field.choices.len(), field.more),
        ("2k", 2, false)
    );
    assert_eq!(field.choices[0].name, "1K · 1.4 MB");
    page("https://x/f_1k.hdr", "a sky");
    let path = project
        .install("Poly Haven", AssetType::Hdri, &field, "1k")
        .expect("installed");
    assert_eq!(path, "assets/hdris/poly-haven/dull_field/dull_field_1k.hdr");

    // A model comes with its textures, in the folders that it looks for them.
    page(
        &list("models"),
        r#"{"ArmChair_01": {"name": "Arm Chair 01"}}"#,
    );
    page(
        &format!("{files}/ArmChair_01"),
        r#"{"gltf": {"1k": {"gltf": {"url": "https://x/chair_1k.gltf", "size": 2643, "include": {
              "textures/chair_diff_1k.jpg": {"url": "https://x/diff.jpg", "size": 184246},
              "chair.bin": {"url": "https://x/chair.bin", "size": 154012}}}}}}"#,
    );
    page("https://x/chair_1k.gltf", "{}");
    page("https://x/diff.jpg", jpeg(4, 4));
    page("https://x/chair.bin", "bin");
    let found = project
        .search("Poly Haven", AssetType::Model, ANY, "", 0)
        .expect("models");
    let path = project
        .install("Poly Haven", AssetType::Model, &found[0], "")
        .expect("installed");
    assert_eq!(
        path,
        "assets/models/poly-haven/ArmChair_01/ArmChair_01.gltf"
    );
    assert_eq!(
        project.names("assets/models/poly-haven/ArmChair_01"),
        [
            "ArmChair_01.gltf",
            "chair.bin",
            "textures/chair_diff_1k.jpg"
        ]
    );

    page(
        &list("textures"),
        r#"{"brick_wall": {"name": "Brick Wall", "dimensions": [30000, 15000]}}"#,
    );
    page(
        &format!("{files}/brick_wall"),
        r#"{"Diffuse": {"1k": {"jpg": {"url": "https://x/c.jpg"}}}, "arm": {"1k": {"jpg": {"url": "https://x/arm.jpg"}}},
            "nor_gl": {"1k": {"jpg": {"url": "https://x/n.jpg"}}}, "Rough": {"1k": {"jpg": {"url": "https://x/missing.jpg"}}}}"#,
    );
    for name in ["c", "arm", "n"] {
        page(&format!("https://x/{name}.jpg"), jpeg(4, 4));
    }
    for (kind, main, count) in [
        (
            AssetType::Material,
            "assets/materials/poly-haven/brick_wall/brick_wall.neomaterial",
            4,
        ),
        (
            AssetType::Texture,
            "assets/textures/poly-haven/brick_wall/brick_wall.jpg",
            1,
        ),
    ] {
        let found = project
            .search("Poly Haven", kind, ANY, "", 0)
            .expect("walls");
        let path = project
            .install("Poly Haven", kind, &found[0], "")
            .expect("installed");
        assert_eq!(path, main);
        let folder = path.rsplit_once('/').expect("a folder").0;
        assert_eq!(project.names(folder).len(), count);
    }
    let material = project.read("assets/materials/poly-haven/brick_wall/brick_wall.neomaterial");
    assert!(
        material.contains("[30, 15]") && material.contains("brick_wall_orm.jpg"),
        "{material}"
    );
}

/// Made up, but built like the pages of the site.
const ART_LIST: &str = r#"<html><body class="page-art-search-advanced">
<div class="view view-art view-id-art"><div class="view-header">Displaying 1 - 3 of 3</div>
<div class="view-content">
  <div class="views-row views-row-1 views-row-odd views-row-first art-previews-inline">
    <div class="field field-name-title"><span class="art-preview-title"><a href="/content/cave-tiles">Cave tiles &amp; more</a></span></div>
    <div class="field field-name-field-art-preview"><a href="/content/cave-tiles"><img src='https://opengameart.org/sites/default/files/styles/thumbnail/public/cave.png' alt='Preview'></a></div></div>
  <div class="views-row views-row-2 views-row-even art-previews-inline">
    <div class="field field-name-field-art-preview"><a href="/content/hero-0"><img alt="Preview" src="/sites/default/files/hero.png"></a></div>
    <div class="field field-name-title"><span class="art-preview-title"><a href="/content/hero-0">H&#233;ro</a></span></div></div>
  <div class="views-row views-row-3 views-row-odd views-row-last"><p>An advertisement</p></div>
</div></div></body></html>"#;
const ART_PAGE: &str = r#"<div class="field field-name-title field-type-ds"><h2>Cave tiles</h2></div>
<div class="field field-name-author-submitter field-type-ds"><div class="field-label">Author:&nbsp;</div>
  <span class='username'><a href="/users/ada">Ada &amp; Co</a></span></div>
<div class="field field-name-field-art-licenses field-label-above"><div class="field-label">License(s):&nbsp;</div>
  <div class='license-icon'><a href='http://creativecommons.org/licenses/by/3.0/'><img src='x.png'><div class='license-name'>CC-BY 3.0</div></a></div>
  <div class='license-icon'><a href='http://www.gnu.org/licenses/gpl-2.0.html'><img src='y.png'><div class='license-name'>GPL 2.0</div></a></div></div>
<div class="field field-name-body field-type-text-with-summary"><p>Tiles for
  caves.</p></div>
<div class="field field-name-field-art-attribution"><div class="field-label">Copyright/Attribution Notice:&nbsp;</div>
  <div class="field-item even">Cave tiles by Ada, cave.example</div></div>
<div class="field field-name-field-art-files field-type-file"><div class="field-label">File(s):&nbsp;</div>
  <span class="file"><img class="file-icon" src="/modules/file/icons/x.png" /> <a href="https://opengameart.org/sites/default/files/cave%20tiles.zip" type="application/zip; length=2097152">cave tiles.zip</a></span>
  <span class="file"><a href="/sites/default/files/big.png">big.png</a></span> 1.5 Mb [<span>42</span> download(s)]</div>
<div class="field field-name-links"><a href="/sites/default/files/other.zip">another asset</a></div>"#;

fn art_address(sort: &str, query: &str, licenses: &str) -> String {
    format!(
        "https://opengameart.org/art-search-advanced?keys={query}&field_art_type_tid%5B%5D=9{licenses}&sort_by={sort}&sort_order=DESC&items_per_page=24&page=0"
    )
}

#[test]
fn opengameart_pages_are_read_with_their_licenses_and_authors() {
    let project = Project::new();
    let search = |license, query: &str, offset| {
        project.search("OpenGameArt", AssetType::Sprite, license, query, offset)
    };
    page(&art_address("score", "cave%20tiles", ""), ART_LIST);
    let found = search(ANY, "cave tiles", 0).expect("art");
    assert_eq!(found.len(), 2);
    let cave = &found[0];
    assert_eq!(
        (cave.id.as_str(), cave.name.as_str()),
        ("cave-tiles", "Cave tiles & more")
    );
    // The list does not tell the license, so nothing is claimed.
    assert_eq!(
        (cave.license.as_str(), Terms::of(&cave.license)),
        ("", Terms::Unknown)
    );
    assert_eq!(found[1].name, "Héro");
    assert_eq!(
        found[1].preview,
        "https://opengameart.org/sites/default/files/hero.png"
    );
    // The page was not full, so there is no other one.
    assert!(search(ANY, "cave tiles", 2).expect("the end").is_empty());
    let free = "&field_art_licenses_tid%5B%5D=4";
    page(&art_address("count", "", free), ART_LIST);
    assert_eq!(
        search(LicenseFilter::Free, "", 0).expect("free art").len(),
        2
    );
    page(&art_address("score", "x", ""), "<h1>Are you human?</h1>");
    let error = search(ANY, "x", 0).expect_err("not a list");
    assert!(error.contains("can't read"), "{error}");

    page("https://opengameart.org/content/cave-tiles", ART_PAGE);
    let cave = project.details("OpenGameArt", cave).expect("details");
    assert_eq!(
        (cave.license.as_str(), Terms::of(&cave.license)),
        ("CC-BY 3.0, GPL 2.0", Terms::Credit)
    );
    assert_eq!(
        (cave.author.as_str(), cave.description.as_str()),
        ("Ada & Co", "Tiles for caves.")
    );
    assert_eq!(cave.credit, "Cave tiles by Ada, cave.example");
    let choices: Vec<_> = cave
        .choices
        .iter()
        .map(|choice| choice.name.as_str())
        .collect();
    assert_eq!(
        choices,
        [
            "All 2 files · 3.5 MB",
            "cave tiles.zip · 2.0 MB",
            "big.png · 1.5 MB"
        ]
    );

    page(
        "https://opengameart.org/sites/default/files/cave%20tiles.zip",
        archive(&[
            ("Cave\\preview.png", jpeg(4, 1)),
            ("Cave\\tiles: new?.png", jpeg(4, 1)),
            ("Cave\\Import.cs", b"class Import {}".to_vec()),
            ("__MACOSX/Cave/._tiles.png", vec![0]),
            ("run.bat", vec![0]),
            ("SOURCE.txt", b"License: CC0".to_vec()),
        ]),
    );
    page(
        "https://opengameart.org/sites/default/files/big.png",
        jpeg(4, 2),
    );
    let install = |choice| project.install("OpenGameArt", AssetType::Sprite, &cave, choice);
    let folder = "assets/sprites/opengameart/cave-tiles";
    let path = install("2").expect("installed");
    assert_eq!(path, format!("{folder}/big.png"));
    // Another choice replaces the first. Code of others does not get in.
    let path = install("1").expect("installed");
    assert_eq!(path, format!("{folder}/Cave/tiles_ new_.png"));
    assert_eq!(
        project.names(folder),
        ["Cave/preview.png", "Cave/tiles_ new_.png"]
    );
    let source = project.read(&format!("{folder}/{SOURCE}"));
    assert!(source.contains("License: CC-BY 3.0, GPL 2.0\n"), "{source}");
    assert!(
        source.contains("Credit: Cave tiles by Ada, cave.example\n"),
        "{source}"
    );
    assert!(
        project
            .read(CREDITS)
            .contains("Credit is required\n\n- Cave tiles by Ada")
    );

    // Without details, `install` reads the page itself, also for the credit.
    page(
        "https://opengameart.org/content/hero-0",
        ART_PAGE.replace("cave%20tiles.zip", "big.png"),
    );
    project
        .install("OpenGameArt", AssetType::Sprite, &found[1], "")
        .expect("installed");
    let source = project.read(&format!("assets/sprites/opengameart/hero-0/{SOURCE}"));
    assert!(
        source.contains("Author: Ada & Co") && source.contains("CC-BY 3.0"),
        "{source}"
    );
}

#[test]
fn openverse_sounds_and_fontsource_fonts_install() {
    let project = Project::new();
    page(
        "https://api.openverse.org/v1/audio/?page=1&page_size=20&category=sound_effect&q=door&license=cc0,pdm,by",
        r#"{"result_count": 1, "results": [{"id": "0a-1", "title": "Door / creak", "creator": "ada", "url": "https://x/door-hq.mp3",
            "foreign_landing_url": "https://freesound.org/s/1", "license": "by", "license_version": "4.0", "filetype": "mp3",
            "filesize": 40000, "duration": 65000, "thumbnail": null, "source": "freesound",
            "attribution": "\"Door\" by ada is licensed under CC BY 4.0."}, {"id": 3}]}"#,
    );
    let found = project
        .search(
            "Openverse",
            AssetType::Sound,
            LicenseFilter::Credit,
            "door",
            0,
        )
        .expect("sounds");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].license.as_str(), Terms::of(&found[0].license)),
        ("CC-BY 4.0", Terms::Credit)
    );
    assert_eq!(found[0].details, "1:05 · mp3 · 39 KB · freesound");
    page("https://x/door-hq.mp3", "a sound");
    let path = project
        .install("Openverse", AssetType::Sound, &found[0], "")
        .expect("installed");
    assert_eq!(path, "assets/sounds/openverse/0a-1/Door--creak.mp3");
    assert!(
        project
            .read(CREDITS)
            .contains("- \"Door\" by ada is licensed under CC BY 4.0.")
    );

    page(
        "https://api.fontsource.org/v1/fonts",
        r#"[{"id": "roboto", "family": "Roboto", "weights": [400, 700], "category": "sans-serif", "license": "OFL-1.1"},
            {"id": "icons", "family": "Icons", "category": "icons"}]"#,
    );
    let found = project
        .search("Fontsource", AssetType::Font, ANY, "", 0)
        .expect("fonts");
    assert_eq!(found.len(), 1);
    page(
        "https://api.fontsource.org/v1/fonts/roboto",
        r#"{"id": "roboto", "defSubset": "latin", "license": "OFL-1.1", "variants": {
            "400": {"normal": {"latin": {"url": {"ttf": "https://x/400.ttf"}}}},
            "700": {"normal": {"latin": {"url": {"ttf": "https://x/700.ttf"}}}}}}"#,
    );
    page("https://x/400.ttf", "regular");
    page("https://x/700.ttf", "bold");
    let font = project.details("Fontsource", &found[0]).expect("details");
    assert_eq!((font.choice.as_str(), font.choices.len()), ("400normal", 3));
    let path = project
        .install("Fontsource", AssetType::Font, &font, "all")
        .expect("installed");
    assert_eq!(path, "assets/fonts/fontsource/roboto/roboto-Regular.ttf");
    let credits = project.read(CREDITS);
    assert!(
        credits.contains("- \"Roboto\" from Fontsource (OFL-1.1), "),
        "{credits}"
    );
    assert_eq!(project.names("assets/fonts/fontsource/roboto").len(), 2);
}

#[test]
fn licenses_are_told_apart() {
    for (license, terms) in [
        ("CC0", Terms::Free),
        ("CC0 1.0", Terms::Free),
        ("Public Domain", Terms::Free),
        ("CC-BY 4.0", Terms::Credit),
        ("cc by 3.0", Terms::Credit),
        ("OGA-BY 3.0", Terms::Credit),
        ("OFL-1.1", Terms::Credit),
        ("CC-BY-SA 3.0", Terms::ShareAlike),
        ("GPL 2.0", Terms::ShareAlike),
        ("GNU LGPL 3.0", Terms::ShareAlike),
        ("CC-BY-NC 4.0", Terms::Restricted),
        ("CC-BY-NC-SA 4.0", Terms::Restricted),
        ("CC BY-ND", Terms::Restricted),
        ("", Terms::Unknown),
        ("Ask me", Terms::Unknown),
        ("CC-BY-SA 3.0, GPL 3.0, CC0", Terms::Free),
        ("CC-BY-NC 4.0, GPL 2.0", Terms::ShareAlike),
    ] {
        assert_eq!(Terms::of(license), terms, "{license}");
    }
    assert!(LicenseFilter::Credit.allows("CC-BY 4.0") && !LicenseFilter::Free.allows("CC-BY 4.0"));
    assert!(!LicenseFilter::Credit.allows("Ask me") && LicenseFilter::Free.allows(""));
}

#[test]
fn credits_follow_the_project_and_leave_files_of_people_alone() {
    let project = Project::new();
    let write = |path: &str, text: &str| {
        let path = project.0.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    // As the first version of the plugin wrote it.
    write(
        "assets/materials/ambientcg/Bricks1/SOURCE.txt",
        "Bricks 1 (Bricks1)\nhttps://ambientcg.com/a/Bricks1\nLicense: CC0 1.0 Universal (public domain). Credit is appreciated, not required.\n",
    );
    write(
        "assets/x/SOURCE.txt",
        "Title: X\nLicense: CC-BY-SA 3.0\nCredit: X by Y\n",
    );
    write_credits(&project.0).expect("credits");
    let credits = project.read(CREDITS);
    let place = |text: &str| credits.find(text).unwrap_or_else(|| panic!("{credits}"));
    assert!(place("- X by Y") < place("Credit is not required"));
    place("- Bricks 1 (Bricks1), https://ambientcg.com/a/Bricks1");
    std::fs::remove_dir_all(project.0.join("assets/x")).expect("removed");
    write_credits(&project.0).expect("credits");
    assert!(!project.read(CREDITS).contains("X by Y"));
    write(CREDITS, "Thanks to everyone\n");
    write_credits(&project.0).expect("nothing");
    assert_eq!(project.read(CREDITS), "Thanks to everyone\n");
}

#[test]
fn a_folder_with_other_files_is_not_replaced() {
    let project = Project::new();
    let folder = project.0.join("assets/sounds/lib/a");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("mine.wav"), "mine").expect("a file");
    let staging = project.0.join("staging");
    let finish = |files: &[&str], answer: Json| {
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).expect("a folder");
        for file in files {
            std::fs::write(staging.join(file), "x").expect("a file");
        }
        let asset = serde_json::json!({ "id": "a" });
        finish(
            &project.0,
            &staging,
            "Lib",
            AssetType::Sound,
            asset,
            &answer,
        )
    };
    let error = finish(&["a.wav"], Json::Null).expect_err("other files");
    assert!(error.contains("move them away"), "{error}");
    assert!(folder.join("mine.wav").is_file());
    std::fs::remove_dir_all(&folder).expect("removed");
    assert!(finish(&[], Json::Null).is_err());
    assert!(
        finish(&["virus.exe"], Json::Null)
            .expect_err("a program")
            .contains("can use")
    );
    let path = finish(&["a.wav", "b.ogg", "c.txt"], Json::Null).expect("installed");
    assert_eq!(path, "assets/sounds/lib/a/b.ogg");
    let path = finish(&["a.wav", "b.ogg"], "staging/a.wav".into()).expect("replaced");
    assert_eq!(path, "assets/sounds/lib/a/a.wav");
    // A path outside is not believed.
    let path = finish(&["a.wav"], "../../x.wav".into()).expect("replaced");
    assert_eq!(path, "assets/sounds/lib/a/a.wav");
}

#[test]
fn names_are_safe_everywhere() {
    for (name, safe) in [
        ("a/b.png", Some("a/b.png")),
        ("/a//./b.png", Some("a/b.png")),
        ("C:\\art\\b.png", Some("C_/art/b.png")),
        ("con.png", Some("_con.png")),
        ("a. /b?.png", Some("a/b_.png")),
        ("x/Thumbs.db", None),
        ("", None),
    ] {
        assert_eq!(safe_name(name).expect("a name").as_deref(), safe, "{name}");
    }
    assert!(safe_name("a/../../b").is_err() && safe_name("..\\b").is_err());
    let long = safe_name(&format!("{}.png", "é".repeat(300)))
        .expect("a name")
        .expect("a name");
    assert!(long.ends_with(".png") && long.len() < 255, "{long}");

    let folder = std::env::temp_dir().join(format!("neolove-unzip-{}", uuid::Uuid::new_v4()));
    let bytes = archive(&[
        ("a.png", vec![1]),
        ("A.png", vec![2]),
        ("b?", vec![3]),
        ("b*", vec![4]),
    ]);
    let names = unzip(&bytes, &folder).expect("unpacked");
    assert_eq!(names, ["a.png", "A 2.png", "b_", "b_ 2"]);
    assert_eq!(std::fs::read(folder.join("A 2.png")).expect("a file"), [2]);
    std::fs::remove_dir_all(folder).expect("removed");

    assert_eq!(
        asset_folder(AssetType::Material, "ambientCG", "Bricks105"),
        "assets/materials/ambientcg/Bricks105"
    );
    assert_eq!(
        asset_folder(AssetType::Hdri, "Poly Haven", "a_b"),
        "assets/hdris/poly-haven/a_b"
    );
    let odd = asset_folder(AssetType::Font, "!", "../x");
    assert!(
        odd.starts_with("assets/fonts/library/x-") && odd.len() == 29,
        "{odd}"
    );
    assert_ne!(folder_name("a/b"), folder_name("a:b"));
}

#[test]
fn wrong_answers_of_libraries_are_reported() {
    use serde_json::json;
    assert!(read_assets(json!({})).expect("nothing").is_empty());
    for answer in [
        json!([{"name": "x"}]),
        json!([3]),
        json!([{"id": 3}]),
        json!("x"),
        json!({"id": "x"}),
    ] {
        assert!(read_assets(answer.clone()).is_err(), "{answer}");
    }
    let asset =
        read_assets(json!([{"id": "x", "author": null, "choices": {}, "secret": 5}])).expect("one");
    assert_eq!((asset[0].name.as_str(), asset[0].choices.len()), ("x", 0));
    let more = with_details(&asset[0], json!({"id": "other", "license": "CC0"})).expect("details");
    assert_eq!((more.id.as_str(), more.license.as_str()), ("x", "CC0"));
    assert_eq!(more.all["secret"], 5);
}
