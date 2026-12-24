//! What the Inspector offers as the shader of a mesh besides the project's files:
//! the engine's own looks, and starting points for new shaders.

use crate::scene::{Prop, PropValue, SHADER_VALUE};
use crate::shader::{Parameter, ParameterKind};

pub(crate) const BLANK: &str = include_str!("shaders/blank.frag");

/// Values of `MeshRenderer3D.surface_shader`, and what the editor calls them.
const LOOKS: [(&str, &str); 4] = [
    ("pbr", "Built-in: Realistic (PBR)"),
    ("toon", "Built-in: Toon"),
    ("rim", "Built-in: Rim Light"),
    ("unlit", "Built-in: Unlit"),
];

/// The list entry, the file it creates, and what is in it.
const STARTERS: [(&str, &str, &str); 7] = [
    ("New shader: Blank", "shader", BLANK),
    ("New shader: Toon", "toon", include_str!("shaders/toon.frag")),
    ("New shader: Rim Light", "rim", include_str!("shaders/rim.frag")),
    ("New shader: Unlit", "unlit", include_str!("shaders/unlit.frag")),
    ("New shader: Hologram", "hologram", include_str!("shaders/hologram.frag")),
    ("New shader: Dissolve", "dissolve", include_str!("shaders/dissolve.frag")),
    ("New shader: Water", "water", include_str!("shaders/water.frag")),
];

pub(crate) fn looks() -> Vec<String> {
    LOOKS.iter().map(|(_, label)| (*label).to_string()).collect()
}

pub(crate) fn starters() -> Vec<String> {
    STARTERS.iter().map(|(label, ..)| (*label).to_string()).collect()
}

pub(crate) fn look(label: &str) -> Option<&'static str> {
    LOOKS.iter().find(|(_, other)| *other == label).map(|(look, _)| *look)
}

pub(crate) fn look_label(look: &str) -> &'static str {
    LOOKS.iter().find(|(other, _)| *other == look).unwrap_or(&LOOKS[0]).1
}

pub(crate) fn starter(label: &str) -> Option<(&'static str, &'static str)> {
    STARTERS.iter().find(|(other, ..)| *other == label).map(|(_, name, source)| (*name, *source))
}

/// The starting point for changing a built-in look.
pub(crate) fn starter_of_look(look: &str) -> &'static str {
    STARTERS.iter().find(|(_, name, _)| *name == look).unwrap_or(&STARTERS[0]).0
}

/// The Inspector's fields for the uniforms of a shader.
pub(crate) fn props(parameters: &[Parameter]) -> Vec<Prop> {
    let prop = |name: String, label: String, value| Prop {
        name: format!("{SHADER_VALUE}{name}"),
        label,
        value,
        advanced: false,
        optional: false,
    };
    parameters
        .iter()
        .flat_map(|parameter| {
            let name = &parameter.name;
            let label = words(name);
            match parameter.kind {
                ParameterKind::Color(value) => {
                    let color = value.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
                    vec![prop(name.clone(), label, PropValue::Color(color))]
                }
                ParameterKind::Texture => {
                    vec![prop(name.clone(), label, PropValue::Image(String::new()))]
                }
                ParameterKind::Numbers(1, value) => {
                    vec![prop(name.clone(), label, PropValue::Number(value[0]))]
                }
                ParameterKind::Numbers(count, value) => ["x", "y", "z", "w"]
                    .into_iter()
                    .zip(value)
                    .take(count)
                    .map(|(axis, value)| {
                        prop(
                            format!("{name}.{axis}"),
                            format!("{label} {}", axis.to_uppercase()),
                            PropValue::Number(value),
                        )
                    })
                    .collect(),
            }
        })
        .collect()
}

/// `RimColor` and `rim_color` as "Rim Color".
fn words(name: &str) -> String {
    let mut label = String::new();
    let mut previous = ' ';
    for character in name.chars() {
        let next = if character == '_' { ' ' } else { character };
        if next.is_uppercase() && (previous.is_lowercase() || previous.is_ascii_digit()) {
            label.push(' ');
        }
        if previous == ' ' || label.ends_with(' ') {
            label.extend(next.to_uppercase());
        } else {
            label.push(next);
        }
        previous = next;
    }
    label.trim().to_string()
}
