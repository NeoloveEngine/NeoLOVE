use std::{
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::packages::{self, Listing, TEST_SERVER};
use super::*;

pub(super) struct Project(pub(super) PathBuf);
impl Project {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!("neolove-plugins-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("a folder");
        let root = dunce::canonicalize(root).expect("its path");
        std::fs::write(root.join("neolove.toml"), "[project]\n").expect("settings");
        Self(root)
    }
    pub(super) fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    pub(super) fn plugin(&self, name: &str, version: &str, more: &str) -> PathBuf {
        self.write(
            &format!("plugins/{name}/plugin.json"),
            &format!(r#"{{"name": "{name}", "version": "{version}"{more}}}"#),
        );
        self.0.join("plugins").join(name)
    }
    pub(super) fn package(&self, name: &str, version: &str, more: &str) -> Vec<u8> {
        packages::pack(&self.plugin(name, version, more), Family::Plugin).expect("a package")
    }
    pub(super) fn found(&self, name: &str) -> Plugin {
        let (plugins, errors) = find(&self.0);
        assert!(errors.is_empty(), "{errors:?}");
        plugins
            .into_iter()
            .find(|plugin| plugin.manifest.name == name)
            .expect("the plugin")
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Answers like GitHub does, for the packages it was given.
pub(super) struct GitHub {
    address: String,
    pages: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}
impl GitHub {
    pub(super) fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", listener.local_addr().expect("an address"));
        let pages: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let served = pages.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                    match stream.read(&mut buffer) {
                        Ok(size @ 1..) => request.extend_from_slice(&buffer[..size]),
                        _ => break,
                    }
                }
                let request = String::from_utf8_lossy(&request).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                let body = served.lock().expect("pages").get(&path).cloned();
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.unwrap_or_default();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream
                    .write_all(head.as_bytes())
                    .and_then(|()| stream.write_all(&body));
            }
        });
        TEST_SERVER.set(Some(address.clone()));
        Self { address, pages }
    }
    pub(super) fn page(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.pages
            .lock()
            .expect("pages")
            .insert(path.to_owned(), body.into());
    }
    pub(super) fn read(&self, path: &str) -> String {
        let pages = self.pages.lock().expect("pages");
        String::from_utf8_lossy(&pages[path]).into_owned()
    }
    pub(super) fn release(&self, repository: &str, version: &str, package: &[u8], checksum: &str) {
        let file = format!("/files/{repository}/{version}");
        self.page(&file, package);
        let release = serde_json::json!({
            "tag_name": format!("v{version}"),
            "assets": [
                {"name": "notes.txt"},
                {"name": "it.neoplugin", "browser_download_url": format!("{}{file}", self.address), "digest": checksum},
            ],
        });
        self.page(
            &format!("/repos/{repository}/releases/latest"),
            release.to_string(),
        );
        self.page(
            &format!("/repos/{repository}/releases/tags/v{version}"),
            release.to_string(),
        );
    }
}

pub(super) fn digest(package: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, package);
    "sha256:".to_owned()
        + &digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
}

#[test]
fn manifests_say_what_is_wrong_with_them() {
    let parse = |more: &str| {
        Manifest::parse(
            &format!(r#"{{"name": "a-b2", "version": "1.2.3"{more}}}"#),
            Family::Plugin,
        )
    };
    assert_eq!(parse("").expect("a manifest").title(), "a-b2");
    for (more, reason) in [
        (r#", "man": "x.luau""#, "unknown field"),
        (r#", "main": "../x.luau""#, "in the plugin's folder"),
        (r#", "main": "/x.luau""#, "in the plugin's folder"),
        (r#", "main": "x.txt""#, "must be a script"),
        (r#", "commands": [{"script": "x.luau"}]"#, "needs a title"),
        (
            r#", "libraries": [{"script": "x.luau", "types": ["font"]}]"#,
            "needs a title",
        ),
        (
            r#", "libraries": [{"title": "X", "types": ["font"], "script": "../x.luau"}]"#,
            "in the plugin's folder",
        ),
        (r#", "requires": {"../x": "a/b"}"#, "not a plugin's name"),
        (r#", "neolove": "soon""#, "three numbers"),
    ] {
        let error = parse(more).expect_err(more);
        assert!(error.contains(reason), "{more}: {error}");
    }
    assert!(
        parse(r#", "neolove": "999.0.0""#)
            .expect("a manifest")
            .unsupported()
            .is_some()
    );
    for name in ["", "-a", "a-", "a--b", "A", "a_b", "a/b", "..", "1a"] {
        assert!(!valid_name(name), "{name}");
    }
    assert!(parse_version("1.10.0") > parse_version("1.9.9"));
    for version in ["1.0", "1.0.0.0", "v1.0.0", "1.0.x", "+1.0.0", ""] {
        assert_eq!(parse_version(version), None, "{version}");
    }
}

#[test]
fn plugins_start_before_the_game_and_can_use_each_other() {
    let project = Project::new();
    project.plugin("first", "1.0.0", r#", "main": "main.luau""#);
    project.write(
        "plugins/first/main.luau",
        "order = (order or '') .. 'first '\nreturn { double = require('./part').double, other = plugins.require('second').name }",
    );
    project.write(
        "plugins/first/part.luau",
        "return { double = function(n) return n * 2 end }",
    );
    project.plugin("second", "2.0.0", r#", "main": "main.luau""#);
    project.write(
        "plugins/second/main.luau",
        "order = (order or '') .. 'second '\nreturn { name = 'second' }",
    );
    project.plugin("silent", "1.0.0", "");
    project.write(
        "main.luau",
        r#"
        assert(order == "first second ", order)
        assert(#plugins.list() == 3 and plugins.list()[2].version == "2.0.0")
        assert(plugins.has("silent") and not plugins.has("other"))
        assert(plugins.require("silent") == nil)
        local first = plugins.require("first")
        assert(first.double(4) == 8 and first.other == "second")
        assert(first == plugins.require("first") and first == require("./plugins/first/main"))
        local ok, problem = pcall(plugins.require, "other")
        assert(not ok and tostring(problem):find("no plugin named"), problem)
        "#,
    );
    crate::window::Runtime::new(project.0.clone())
        .start()
        .expect("the game");

    project.write(
        "plugins/second/main.luau",
        "return plugins.require('first')",
    );
    let error = crate::window::Runtime::new(project.0.clone())
        .start()
        .expect_err("a circle")
        .to_string();
    assert!(
        error.contains("plugin first: ") && error.contains("wait for each other"),
        "{error}"
    );
}

#[test]
fn luau_plugins_work_in_projects_without_luau() {
    let project = Project::new();
    project.write("neolove.toml", "[project]\nlanguage = \"c\"\n");
    project.plugin("part", "1.0.0", r#", "main": "main.luau""#);
    project.write("plugins/part/main.luau", "return require('./more/other')");
    project.write("plugins/part/more/other.luau", "return 5");
    project.plugin("folder", "1.0.0", r#", "main": "init.luau""#);
    project.write("plugins/folder/init.luau", "return { 6 }");
    let lua = mlua::Lua::new();
    let plugins = Plugins::install(&lua, &project.0, Family::Plugin).expect("plugins");
    plugins.start(&lua).expect("started");
    assert_eq!(
        plugins.get(&lua, "part").expect("its value").as_i64(),
        Some(5)
    );
    let folder = plugins.get(&lua, "folder").expect("its value");
    assert_eq!(
        folder.as_table().expect("a table").get::<i64>(1).ok(),
        Some(6)
    );
}

#[test]
fn packages_hold_the_plugin_and_unpack_only_into_it() {
    let author = Project::new();
    let folder = author.plugin("tool", "1.0.0", "");
    author.write("plugins/tool/part/x.luau", "return 1");
    author.write("plugins/tool/.env", "private");
    author.write("plugins/tool/native/sdk/neolove.h", "made on each computer");
    author.write("plugins/tool/native/lib/linux-x86_64.so", "library");
    let package = packages::pack(&folder, Family::Plugin).expect("a package");
    assert_eq!(
        package,
        packages::pack(&folder, Family::Plugin).expect("the same package")
    );
    let file = author.0.join("tool.neoplugin");
    std::fs::write(&file, &package).expect("a file");

    let project = Project::new();
    let source = file.to_string_lossy().into_owned();
    packages::add(&project.0, Family::Plugin, &source, false).expect("installed");
    let installed = project.0.join("plugins/tool");
    assert!(
        installed.join("part/x.luau").is_file()
            && installed.join("native/lib/linux-x86_64.so").is_file()
    );
    assert!(!installed.join(".env").exists() && !installed.join("native/sdk").exists());

    // Changes are not lost by accident.
    assert!(!packages::changed(&project.found("tool")));
    project.write("plugins/tool/native/lib/windows-x86_64.dll", "built here");
    packages::add(&project.0, Family::Plugin, &source, false).expect("installed again");
    project.write("plugins/tool/part/x.luau", "return 2");
    for error in [
        packages::add(&project.0, Family::Plugin, &source, false)
            .map(|_| ())
            .expect_err("changed"),
        packages::remove(&project.0, Family::Plugin, "tool", false).expect_err("changed"),
    ] {
        assert!(error.contains("were changed"), "{error}");
    }
    packages::add(&project.0, Family::Plugin, &source, true).expect("forced");
    assert_eq!(
        std::fs::read_to_string(installed.join("part/x.luau")).expect("a file"),
        "return 1"
    );
    packages::remove(&project.0, Family::Plugin, "tool", false).expect("removed");
    assert!(
        !installed.exists()
            && records(&project.0, Family::Plugin)
                .expect("records")
                .is_empty()
    );

    // Nor is a plugin that is being written.
    project.plugin("tool", "1.0.0", "");
    let error =
        packages::add(&project.0, Family::Plugin, &source, true).expect_err("the project's own");
    assert!(error.contains("written in this project"), "{error}");
    assert!(
        packages::remove(&project.0, Family::Plugin, "tool", true).is_err() && installed.exists()
    );

    for name in [
        "../outside.txt",
        "/outside.txt",
        "a/../../outside.txt",
        "..\\outside.txt",
        "C:/outside.txt",
    ] {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        archive
            .start_file("plugin.json", options)
            .expect("an entry");
        archive
            .write_all(br#"{"name": "bad", "version": "1.0.0"}"#)
            .expect("a manifest");
        archive.start_file(name, options).expect("an entry");
        archive.write_all(b"x").expect("a file");
        std::fs::write(&file, archive.finish().expect("an archive").into_inner()).expect("a file");
        let error = packages::add(&project.0, Family::Plugin, &source, false).expect_err(name);
        assert!(
            error.contains("not a path in the archive"),
            "{name}: {error}"
        );
    }
    let left: Vec<_> = std::fs::read_dir(project.0.join("plugins"))
        .expect("plugins")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert!(
        !project.0.join("plugins/bad").exists() && left.len() == 2,
        "{left:?}"
    );
}

#[test]
fn published_plugins_are_found_installed_and_updated() {
    let github = GitHub::new();
    let author = Project::new();
    let base = author.package("base", "1.0.0", "");
    let old = author.package("shake", "1.0.0", r#", "requires": {"base": "ann/base"}"#);
    github.release("ann/base", "1.0.0", &base, &digest(&base));
    github.release("ann/shake", "1.0.0", &old, &digest(&old));
    let item = |name: &str, archived: bool| serde_json::json!({"full_name": name, "description": "Shakes", "stargazers_count": 3, "pushed_at": "2025-01-31T10:00:00Z", "archived": archived});
    let search = |words: &str| {
        format!("/search/repositories?q={words}topic%3Aneolove-plugin&sort=stars&per_page=50")
    };
    let answer = |items: &[serde_json::Value]| serde_json::json!({ "items": items }).to_string();
    github.page(
        &search("shake%20"),
        answer(&[
            item("ann/shake", false),
            item("bob/shake", true),
            item("bob/shake-more", false),
        ]),
    );
    github.page(
        &search("twin%20"),
        answer(&[item("ann/twin", false), item("bob/twin", false)]),
    );

    let found = packages::search(Family::Plugin, "shake").expect("results");
    let first = Listing {
        repository: "ann/shake".into(),
        description: "Shakes".into(),
        stars: 3,
        updated: "2025-01-31".into(),
    };
    assert_eq!((found.len(), &found[0]), (2, &first));

    let project = Project::new();
    let error = packages::add(&project.0, Family::Plugin, "twin", false).expect_err("two");
    assert!(error.contains("ann/twin, bob/twin"), "{error}");
    let installed = packages::add(&project.0, Family::Plugin, "shake", false).expect("installed");
    assert_eq!(
        installed
            .iter()
            .map(|plugin| plugin.name.as_str())
            .collect::<Vec<_>>(),
        ["shake", "base"]
    );
    assert_eq!(
        project.found("shake").record.expect("a record").source,
        "ann/shake"
    );
    assert_eq!(
        packages::update(&project.0, &project.found("shake"), false),
        Ok(None)
    );

    // A plugin that was switched off stays off when it is updated.
    packages::set_enabled(&project.0, "shake", false).expect("off");
    assert!(
        switched_off(&project.0, Path::new("plugins/shake"))
            && !switched_off(&project.0, Path::new("plugins/base"))
    );
    let new = author.package("shake", "1.10.0", "");
    github.release("ann/shake", "1.10.0", &new, "sha256:00");
    let error =
        packages::update(&project.0, &project.found("shake"), false).expect_err("a wrong checksum");
    assert!(error.contains("checksum"), "{error}");
    github.release("ann/shake", "1.10.0", &new, &digest(&new));
    let updated = packages::update(&project.0, &project.found("shake"), false).expect("updated");
    assert_eq!(updated.expect("a newer one").version, "1.10.0");
    assert!(!project.found("shake").enabled());

    // The name of an installed plugin can't be taken by another author's.
    github.release("eve/shake", "9.0.0", &new, &digest(&new));
    let error =
        packages::add(&project.0, Family::Plugin, "eve/shake", false).expect_err("another author");
    assert!(
        error.contains("already installed from ann/shake"),
        "{error}"
    );
    assert!(packages::add(&project.0, Family::Plugin, "ann/shake@1.0.0", false).is_ok());
    assert_eq!(project.found("shake").manifest.version, "1.0.0");
    assert!(packages::add(&project.0, Family::Plugin, "ann/none", false).is_err());
}

#[test]
fn values_of_options_keep_their_kind() {
    use serde_json::json;
    assert_eq!(packages::option_value(&json!(5), "2.5"), Ok(json!(2.5)));
    assert_eq!(packages::option_value(&json!("5"), "2.5"), Ok(json!("2.5")));
    assert_eq!(
        packages::option_value(&json!(false), "yes"),
        Ok(json!(true))
    );
    assert!(packages::option_value(&json!(5), "many").is_err());
    assert!(packages::option_value(&json!(5), "inf").is_err());
}
