use crate::scene::*;
use std::path::Path;
fn set(component: &mut Component, name: &str, value: PropValue) {
    let Component::Core { props, .. } = component else { panic!() };
    let prop = props.iter_mut().find(|p| p.name == name).unwrap_or_else(|| panic!("{name}"));
    prop.value = value;
}
fn script(path: &str, vars: &[(&str, VarValue)]) -> Component {
    Component::Script { path: path.into(), enabled: true, variables: vars.iter().map(|(n, v)| ScriptVar { name: (*n).into(), value: v.clone(), control: VarControl::Field }).collect() }
}
#[test]
fn gen_tmp() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/packages/collectibles/prefabs");
    for (name, worth, bob) in [("coin", 1.0, 1.6), ("gem", 5.0, 2.2), ("heart", 1.0, 1.2)] {
        let mut e = Entity::new(1, { let mut n = name.to_owned(); n[..1].make_ascii_uppercase(); n }, 0.0, 0.0);
        e.size_x = 48.0; e.size_y = 48.0;
        let mut s = Component::core("Sprite2D");
        set(&mut s, "image", PropValue::Image(format!("packages/collectibles/images/{name}.png")));
        e.components = vec![s,
            script("packages/collectibles/components/Collectible.luau", &[("kind", VarValue::Text(name.into())), ("worth", VarValue::Number(worth)), ("collector", VarValue::Text("Player".into())), ("radius", VarValue::Number(48.0)), ("sound", VarValue::Audio(format!("packages/collectibles/sounds/{name}.wav")))]),
            script("packages/toolbox/components/Bob.luau", &[("height", VarValue::Number(6.0)), ("seconds", VarValue::Number(bob))])];
        std::fs::write(out.join(format!("{name}.neoprefab")), prefab_to_json(&[e]).unwrap() + "\n").unwrap();
    }
    let mut root = Entity::new(1, "Coin", 0.0, 0.0);
    root.components = vec![
        script("packages/collectibles/components/Collectible.luau", &[("kind", VarValue::Text("coin".into())), ("worth", VarValue::Number(1.0)), ("collector", VarValue::Text("Player".into())), ("radius", VarValue::Number(1.2)), ("sound", VarValue::Audio("packages/collectibles/sounds/coin.wav".into()))]),
        script("packages/toolbox/components/Spin.luau", &[("speed", VarValue::Number(120.0))])];
    let mut child = Entity::new(2, "Model", 0.0, 0.0);
    child.parent = Some(1);
    child.rotation_x = 90.0; child.scale_x = 0.8; child.scale_y = 0.1; child.scale_z = 0.8;
    let mut m = Component::core("MeshRenderer3D");
    set(&mut m, "primitive", PropValue::Enum { value: "cylinder".into(), options: core_component_props("MeshRenderer3D").into_iter().find_map(|p| match p.value { PropValue::Enum { options, .. } if p.name == "primitive" => Some(options), _ => None }).unwrap() });
    set(&mut m, "material", PropValue::Material("packages/collectibles/materials/gold.neomaterial".into()));
    child.components = vec![m];
    std::fs::write(out.join("coin-3d.neoprefab"), prefab_to_json(&[root, child]).unwrap() + "\n").unwrap();
}
