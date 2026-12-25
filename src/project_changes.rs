//! File-change detection and three-way native-document merges shared by the
//! editor and project automation. No filesystem scans run on editor frames.
use crate::scene::{Component, PropValue, Scene, VarValue};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stamp {
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64),
    /// A hash of the contents, where `modified` can't show the next change.
    recent: Option<u64>,
}
/// A file system's clock moves in steps, of up to 16 ms on Windows. A file that
/// changed this recently can change again without getting another time.
const CLOCK_STEP: Duration = Duration::from_millis(100);
fn contents_hash(path: &Path) -> Option<u64> {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hasher.write(&fs::read(path).ok()?);
    Some(hasher.finish())
}
pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata.modified().ok();
    let recent = metadata.is_file()
        && modified.is_some_and(|modified| match modified.elapsed() {
            Ok(age) => age < CLOCK_STEP,
            Err(ahead) => ahead.duration() < CLOCK_STEP,
        });
    Some(Stamp {
        modified,
        created: metadata.created().ok(),
        len: metadata.len(),
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        },
        recent: if recent { contents_hash(path) } else { None },
    })
}
/// The stamp of `path` now, and whether the file changed since `previous`.
/// Keep the new stamp also when it did not: it is cheaper to compare with.
pub(crate) fn restamp(path: &Path, previous: &Option<Stamp>) -> (Option<Stamp>, bool) {
    let current = stamp(path);
    let changed = match (previous, &current) {
        (None, None) => false,
        (Some(old), Some(new)) => {
            (Stamp { recent: None, ..old.clone() }) != (Stamp { recent: None, ..new.clone() })
                || (old.recent.is_some()
                    && old.recent != new.recent.or_else(|| contents_hash(path)))
        }
        _ => true,
    };
    (current, changed)
}
pub(crate) fn marker(root: &Path) -> Option<String> {
    use std::io::Read;
    let mut result = String::new();
    fs::File::open(root.join(".neolove/mcp/changed"))
        .ok()?
        .take(128)
        .read_to_string(&mut result)
        .ok()?;
    Some(result)
}
pub(crate) fn record_change(root: &Path, changed: &Path) {
    let mut roots = vec![root.to_path_buf()];
    let mut parent = if changed.is_dir() {
        Some(changed)
    } else {
        changed.parent()
    };
    while let Some(path) = parent {
        if !path.starts_with(root) {
            break;
        }
        if path != root && path.join("neolove.toml").is_file() {
            roots.push(path.to_path_buf());
        }
        parent = path.parent();
    }
    for root in roots {
        let directory = root.join(".neolove/mcp");
        let result = (|| -> std::io::Result<()> {
            fs::create_dir_all(&directory)?;
            let id = uuid::Uuid::new_v4().to_string();
            let temporary = directory.join(format!(".{id}.changed"));
            fs::write(&temporary, &id)?;
            if let Err(error) = fs::rename(&temporary, directory.join("changed")) {
                let _ = fs::remove_file(temporary);
                return Err(error);
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("NeoLOVE change notification: {error}");
        }
    }
}

pub(crate) struct MergedScene {
    pub scene: Scene,
    pub remapped_ids: HashMap<u64, u64>,
    pub conflicts: usize,
}
fn array_keys(values: &[Json], field: &str) -> Option<Vec<String>> {
    let mut counts = HashMap::<String, usize>::new();
    let mut keys = Vec::new();
    for value in values {
        let key = match field {
            "entities" => value.get("id")?.as_u64()?.to_string(),
            "props" | "variables" | "values" => value.get("name")?.as_str()?.to_string(),
            "components" => {
                let kind = value.get("kind")?.as_str()?;
                let label = if kind == "Core" {
                    value.get("name")?.as_str()?
                } else {
                    value.get("path")?.as_str()?
                };
                let base = format!("{kind}:{label}");
                let occurrence = counts.entry(base.clone()).or_default();
                let key = format!("{base}#{occurrence}");
                *occurrence += 1;
                key
            }
            _ => return None,
        };
        keys.push(key);
    }
    if keys.iter().collect::<HashSet<_>>().len() != keys.len() {
        return None;
    }
    Some(keys)
}
fn merge_value(
    base: Option<&Json>,
    local: Option<&Json>,
    remote: Option<&Json>,
    field: &str,
    conflicts: &mut usize,
) -> Option<Json> {
    if local == base {
        return remote.cloned();
    }
    if remote == base || local == remote {
        return local.cloned();
    }
    if let (Some(local), Some(remote)) = (
        local.and_then(Json::as_object),
        remote.and_then(Json::as_object),
    ) {
        let base = base.and_then(Json::as_object);
        let keys: BTreeSet<_> = local
            .keys()
            .chain(remote.keys())
            .chain(base.into_iter().flat_map(|b| b.keys()))
            .collect();
        let mut result = serde_json::Map::new();
        for key in keys {
            if let Some(value) = merge_value(
                base.and_then(|b| b.get(key)),
                local.get(key),
                remote.get(key),
                key,
                conflicts,
            ) {
                result.insert(key.clone(), value);
            }
        }
        return Some(Json::Object(result));
    }
    if let (Some(local), Some(remote)) = (
        local.and_then(Json::as_array),
        remote.and_then(Json::as_array),
    ) {
        let empty = Vec::new();
        let base = base.and_then(Json::as_array).unwrap_or(&empty);
        if let (Some(bk), Some(lk), Some(rk)) = (
            array_keys(base, field),
            array_keys(local, field),
            array_keys(remote, field),
        ) {
            let b: HashMap<_, _> = bk.iter().zip(base).collect();
            let l: HashMap<_, _> = lk.iter().zip(local).collect();
            let r: HashMap<_, _> = rk.iter().zip(remote).collect();
            let mut order = rk.clone();
            for key in &lk {
                if !order.contains(key) {
                    order.push(key.clone());
                }
            }
            let mut result = Vec::new();
            for key in order {
                if let Some(value) = merge_value(
                    b.get(&key).copied(),
                    l.get(&key).copied(),
                    r.get(&key).copied(),
                    "",
                    conflicts,
                ) {
                    result.push(value);
                }
            }
            return Some(Json::Array(result));
        }
    }
    *conflicts += 1;
    local.cloned()
}
fn remap_entity_refs(value: &mut Json, ids: &HashMap<u64, u64>) {
    if value.get("type").and_then(Json::as_str) == Some("Entity") {
        if let Some(id) = value
            .get("value")
            .and_then(Json::as_u64)
            .and_then(|id| ids.get(&id))
        {
            value["value"] = json!(id);
        }
    }
    if value.get("type").and_then(Json::as_str) == Some("Component") {
        if let Some(id) = value
            .get("value")
            .and_then(|v| v.get("entity"))
            .and_then(Json::as_u64)
            .and_then(|id| ids.get(&id))
        {
            value["value"]["entity"] = json!(id);
        }
    }
    match value {
        Json::Object(values) => {
            for value in values.values_mut() {
                remap_entity_refs(value, ids)
            }
        }
        Json::Array(values) => {
            for value in values {
                remap_entity_refs(value, ids)
            }
        }
        _ => (),
    }
}
fn remap_components(value: &mut Json, maps: &HashMap<(u64, usize), Option<usize>>) {
    if value.get("type").and_then(Json::as_str) == Some("Component") {
        if let Some(reference) = value.get("value").and_then(Json::as_object) {
            if let (Some(entity), Some(index)) = (
                reference.get("entity").and_then(Json::as_u64),
                reference.get("component").and_then(Json::as_u64),
            ) {
                if let Some(mapped) = maps.get(&(entity, index as usize)) {
                    if let Some(index) = mapped {
                        value["value"]["component"] = json!(index)
                    } else {
                        value["value"] = Json::Null;
                    }
                }
            }
        }
    }
    match value {
        Json::Object(values) => {
            for value in values.values_mut() {
                remap_components(value, maps)
            }
        }
        Json::Array(values) => {
            for value in values {
                remap_components(value, maps)
            }
        }
        _ => (),
    }
}
fn component_maps(source: &Json, target: &Json) -> HashMap<(u64, usize), Option<usize>> {
    let mut maps = HashMap::new();
    for entity in source["entities"].as_array().into_iter().flatten() {
        let Some(id) = entity["id"].as_u64() else {
            continue;
        };
        let Some(components) = entity["components"].as_array() else {
            continue;
        };
        let Some(keys) = array_keys(components, "components") else {
            continue;
        };
        let target = target["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|e| e["id"].as_u64() == Some(id));
        let keys_target = target
            .and_then(|e| e["components"].as_array())
            .and_then(|c| array_keys(c, "components"))
            .unwrap_or_default();
        for (index, key) in keys.iter().enumerate() {
            maps.insert((id, index), keys_target.iter().position(|k| k == key));
        }
    }
    maps
}
pub(crate) fn merge_scenes(
    base: &Scene,
    local: &Scene,
    remote: &Scene,
) -> Result<MergedScene, String> {
    let mut base = serde_json::to_value(base).map_err(|e| e.to_string())?;
    let mut local = serde_json::to_value(local).map_err(|e| e.to_string())?;
    let mut remote = serde_json::to_value(remote).map_err(|e| e.to_string())?;
    let base_ids: HashSet<_> = base["entities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["id"].as_u64())
        .collect();
    let mut next = local["entities"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(remote["entities"].as_array().into_iter().flatten())
        .filter_map(|e| e["id"].as_u64())
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("entity ID range exhausted")?;
    let mut remapped = HashMap::new();
    for entity in local["entities"].as_array().into_iter().flatten() {
        let Some(id) = entity["id"].as_u64() else {
            continue;
        };
        if !base_ids.contains(&id)
            && remote["entities"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| r["id"].as_u64() == Some(id) && r != entity)
        {
            remapped.insert(id, next);
            next = next.checked_add(1).ok_or("entity ID range exhausted")?;
        }
    }
    if !remapped.is_empty() {
        for entity in local["entities"].as_array_mut().into_iter().flatten() {
            if let Some(id) = entity["id"].as_u64().and_then(|id| remapped.get(&id)) {
                entity["id"] = json!(id);
            }
            if let Some(id) = entity["parent"].as_u64().and_then(|id| remapped.get(&id)) {
                entity["parent"] = json!(id);
            }
        }
        remap_entity_refs(&mut local, &remapped);
    }
    let mut conflicts = 0;
    let merged = merge_value(Some(&base), Some(&local), Some(&remote), "", &mut conflicts)
        .ok_or("missing merged scene")?;
    let base_map = component_maps(&base, &merged);
    let local_map = component_maps(&local, &merged);
    let remote_map = component_maps(&remote, &merged);
    remap_components(&mut base, &base_map);
    remap_components(&mut local, &local_map);
    remap_components(&mut remote, &remote_map);
    conflicts = 0;
    let merged = merge_value(Some(&base), Some(&local), Some(&remote), "", &mut conflicts)
        .ok_or("missing merged scene")?;
    // Checked as merged, since loading would repair it.
    let scene: Scene = serde_json::from_value(merged.clone()).map_err(|e| e.to_string())?;
    for entity in &scene.entities {
        let mut seen = HashSet::new();
        let mut parent = Some(entity.id);
        while let Some(id) = parent {
            if !seen.insert(id) {
                return Err(
                    "simultaneous parenting changes conflict; keeping editor changes".into(),
                );
            }
            let e = scene
                .entity(id)
                .ok_or("external merge has a missing parent")?;
            parent = e.parent;
        }
    }
    Ok(MergedScene {
        scene: Scene::from_json(&merged.to_string())?,
        remapped_ids: remapped,
        conflicts,
    })
}

pub(crate) fn asset_paths(scene: &Scene) -> HashSet<String> {
    fn collect_value(value: &VarValue, paths: &mut HashSet<String>) {
        match value {
            VarValue::Image(p)
            | VarValue::Audio(p)
            | VarValue::Shader(p)
            | VarValue::Animation(p) => {
                if !p.is_empty() {
                    paths.insert(p.clone());
                }
            }
            VarValue::List(v) => {
                for v in v {
                    collect_value(v, paths)
                }
            }
            VarValue::Dictionary(v) => {
                for v in v {
                    collect_value(&v.value, paths)
                }
            }
            _ => (),
        }
    }
    let mut paths = HashSet::new();
    for entity in &scene.entities {
        if let Some(path) = &entity.prefab_source {
            paths.insert(path.clone());
        }
        for attached in &entity.values {
            collect_value(&attached.value, &mut paths);
        }
        for component in &entity.components {
            match component {
                Component::Script { path, variables, .. } => {
                    paths.insert(path.clone());
                    for var in variables {
                        collect_value(&var.value, &mut paths);
                    }
                }
                Component::Core { props, .. } => {
                    for prop in props {
                        match &prop.value {
                            PropValue::Image(p)
                            | PropValue::Font(p)
                            | PropValue::Sound(p)
                            | PropValue::Shader(p)
                            | PropValue::Animation(p)
                            | PropValue::Mesh(p)
                            | PropValue::Material(p)
                            | PropValue::PhysicsMaterial(p) => {
                                if !p.is_empty() {
                                    paths.insert(p.clone());
                                }
                            }
                            _ => (),
                        }
                    }
                }
            }
        }
    }
    paths
}

/// Sidecar dependencies loaded by native material/glTF assets. Parse these only
/// when the dependency list changes, rather than scanning the project per frame.
pub(crate) fn asset_dependencies(path: &Path) -> Vec<std::path::PathBuf> {
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if !matches!(extension, "neomaterial" | "gltf") {
        return Vec::new();
    }
    if fs::metadata(path).map_or(true, |m| m.len() > 8 * 1024 * 1024) {
        return Vec::new();
    }
    let Some(document) = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Json>(&bytes).ok())
    else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    if extension == "neomaterial" {
        for key in [
            "base_color_texture",
            "normal_texture",
            "metallic_roughness_texture",
            "emissive_texture",
        ] {
            if let Some(source) = document[key]["source"].as_str() {
                sources.push(source);
            }
        }
    } else {
        for key in ["buffers", "images"] {
            for entry in document[key].as_array().into_iter().flatten() {
                if let Some(source) = entry["uri"].as_str() {
                    sources.push(source);
                }
            }
        }
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    sources
        .into_iter()
        .filter(|p| !p.is_empty() && p.len() <= 4096 && !p.contains(':'))
        .map(|p| parent.join(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{ComponentReference, ScriptVar, VarControl};

    #[test]
    fn changes_within_one_step_of_the_file_clock_are_noticed() {
        let path = std::env::temp_dir().join(format!("neolove_stamp_{}", uuid::Uuid::new_v4()));
        let write = |text: &str, time: SystemTime| {
            fs::write(&path, text).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(time).unwrap();
        };
        let now = SystemTime::now();
        write("1.0", now);
        let (first, changed) = restamp(&path, &None);
        assert!(changed);
        let (second, changed) = restamp(&path, &first);
        assert!(!changed);
        // The same size and time, but other contents.
        write("3.0", now);
        let (third, changed) = restamp(&path, &second);
        assert!(changed);
        assert!(!restamp(&path, &third).1);
        // An older file is compared by its time alone.
        write("3.0", now - Duration::from_secs(60));
        let (old, changed) = restamp(&path, &third);
        assert!(changed && old.as_ref().unwrap().recent.is_none());
        assert!(!restamp(&path, &old).1);
        fs::remove_file(&path).unwrap();
        assert!(restamp(&path, &old).1);
    }

    #[test]
    fn external_merge_preserves_independent_and_conflicting_unsaved_fields() {
        let base = Scene::default();
        let mut local = base.clone();
        let mut remote = base.clone();
        local.entities[0].x = 123.0;
        local.entities[0].name = "Editor name".into();
        remote.entities[0].y = 456.0;
        remote.entities[0].name = "Agent name".into();
        let merged = merge_scenes(&base, &local, &remote).unwrap();
        assert_eq!(merged.scene.entities[0].x, 123.0);
        assert_eq!(merged.scene.entities[0].y, 456.0);
        assert_eq!(merged.scene.entities[0].name, "Editor name");
        assert_eq!(merged.conflicts, 1);
    }

    #[test]
    fn external_merge_remaps_simultaneous_entity_additions_and_references() {
        let base = Scene::default();
        let mut local = base.clone();
        let mut remote = base.clone();
        let id = local.add_entity("Editor entity", 2.0, 3.0).id;
        assert_eq!(id, remote.add_entity("Agent entity", 4.0, 5.0).id);
        let child = local.add_entity("Editor child", 0.0, 0.0).id;
        local.entity_mut(child).unwrap().parent = Some(id);
        local
            .entity_mut(child)
            .unwrap()
            .components
            .push(Component::Script {
                path: "test.luau".into(),
                enabled: true,
                variables: vec![ScriptVar {
                    name: "target".into(),
                    value: VarValue::Entity(Some(id)),
                    control: VarControl::Field,
                }],
            });
        let merged = merge_scenes(&base, &local, &remote).unwrap();
        let new_id = merged.remapped_ids[&id];
        assert_eq!(merged.scene.entity(id).unwrap().name, "Agent entity");
        assert_eq!(merged.scene.entity(new_id).unwrap().name, "Editor entity");
        let child = merged.scene.entity(child).unwrap();
        assert_eq!(child.parent, Some(new_id));
        let Component::Script { variables, .. } = &child.components[0] else {
            panic!()
        };
        assert_eq!(variables[0].value, VarValue::Entity(Some(new_id)));
    }

    #[test]
    fn external_merge_tracks_component_references_when_components_are_removed() {
        let mut base = Scene::default();
        let id = base.entities[0].id;
        base.entities[0].components = vec![
            Component::core("Rect2D"),
            Component::core("Text2D"),
            Component::Script {
                path: "test.luau".into(),
                enabled: true,
                variables: vec![ScriptVar {
                    name: "target".into(),
                    value: VarValue::Component(Some(ComponentReference {
                        entity: id,
                        component: 1,
                    })),
                    control: VarControl::Field,
                }],
            },
        ];
        let mut local = base.clone();
        local.entities[0].x = 8.0;
        let mut remote = base.clone();
        remote.entities[0].components.remove(0);
        if let Component::Script { variables, .. } = &mut remote.entities[0].components[1] {
            variables[0].value = VarValue::Component(Some(ComponentReference {
                entity: id,
                component: 0,
            }));
        }
        let merged = merge_scenes(&base, &local, &remote).unwrap();
        assert_eq!(merged.scene.entities[0].x, 8.0);
        assert_eq!(merged.scene.entities[0].components.len(), 2);
        let Component::Script { variables, .. } = &merged.scene.entities[0].components[1] else {
            panic!()
        };
        assert_eq!(
            variables[0].value,
            VarValue::Component(Some(ComponentReference {
                entity: id,
                component: 0
            }))
        );
    }

    #[test]
    fn external_merge_rejects_a_cycle_created_by_independent_parent_edits() {
        let mut base = Scene::default();
        let a = base.entities[0].id;
        let b = base.add_entity("Other", 0.0, 0.0).id;
        let mut local = base.clone();
        let mut remote = base.clone();
        local.entity_mut(a).unwrap().parent = Some(b);
        remote.entity_mut(b).unwrap().parent = Some(a);
        assert!(merge_scenes(&base, &local, &remote).is_err());
    }
}
