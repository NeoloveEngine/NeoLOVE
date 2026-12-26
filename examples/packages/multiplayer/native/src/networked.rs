//! An entity of the scene that everyone sees move, set up in the Inspector.
use crate::game::Kind;
use crate::objects::Mode;
use neolove::{Component, Value};

pub fn component(script: &mut Component) {
    script.component_picker();
    // Names of fields that travel along, separated by commas: "health, open"
    script.field("sync", "");
    // Numbers among them that glide from value to value.
    script.field("smooth", "");
    // Only needed if the scene changes which entities have the same name.
    script.field("key", "");
    // The engine asks for one. The work is done once a frame for all entities.
    script.method("update", |_| Ok(Value::Nil));
    script.method("awake", |args| {
        let [entity, state, ..] = args else {
            return Ok(Value::Nil);
        };
        let list = |name: &str| -> neolove::Result<Vec<String>> {
            let value = state.get(name)?;
            let text = value.as_str().unwrap_or_default();
            Ok(text
                .split([',', ' '])
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect())
        };
        let mut kind = Kind::plain("shared entity");
        kind.sync = list("sync")?;
        kind.smooth = list("smooth")?;
        kind.mode = Mode::Owner;
        let key = state
            .get("key")?
            .as_str()
            .filter(|key| !key.is_empty())
            .map(str::to_owned);
        crate::world::share(entity, key, kind)?;
        Ok(Value::Nil)
    });
}
