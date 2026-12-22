//! `entity:getComponent(...)` and its relatives.
use mlua::{Function, Lua, Table, Value};
use std::path::Path;

/// Where the address of the table a component was made from is kept. Being a
/// plain number, it survives duplicating the entity and making a prefab of it.
const TEMPLATE_KEY: &str = "__neolove_template";
const METHODS_KEY: &str = "neolove_component_query_methods";

fn address(table: &Table) -> f64 {
    table.to_pointer() as usize as f64
}

pub(super) fn remember_template(component: &Table, template: &Table) -> mlua::Result<()> {
    component.raw_set(TEMPLATE_KEY, address(template))
}

/// Which components a script asks for.
enum Query {
    All,
    Kind {
        /// A component made from this table, or this very component.
        template: Option<Table>,
        name: Option<String>,
    },
}

impl Query {
    fn new(lua: &Lua, value: Value) -> mlua::Result<Self> {
        match value {
            Value::Table(template) => Ok(Self::Kind {
                name: template
                    .get::<Option<String>>("__neolove_component")
                    .ok()
                    .flatten(),
                template: Some(template),
            }),
            Value::String(name) => {
                let name = name.to_str()?.trim().to_string();
                if name.is_empty() {
                    return Err(mlua::Error::external("the component name is empty"));
                }
                // Some core components go by more than one name.
                let core = lua.globals().get::<Table>("core")?;
                let template = core.get::<Option<Table>>(name.as_str()).ok().flatten();
                Ok(Self::Kind {
                    template,
                    name: Some(name),
                })
            }
            other => Err(mlua::Error::external(format!(
                "expected a component such as core.Rect2D, or the name of one, got {}",
                other.type_name()
            ))),
        }
    }

    fn matches(&self, component: &Table) -> bool {
        let Self::Kind { template, name } = self else {
            return true;
        };
        if let Some(template) = template
            && (component == template
                || component.raw_get::<f64>(TEMPLATE_KEY).ok() == Some(address(template)))
        {
            return true;
        }
        let Some(name) = name else {
            return false;
        };
        ["__neolove_component", "__neolove_class", "name"]
            .iter()
            .any(|key| {
                component
                    .get::<String>(*key)
                    .is_ok_and(|found| found == *name)
            })
            || script_name(component).is_some_and(|found| found == *name)
    }
}

/// The file name, without its extension, of a component's script.
fn script_name(component: &Table) -> Option<String> {
    let path = match component.raw_get::<Option<String>>("__neolove_script") {
        Ok(Some(path)) => path,
        // Attached by a script rather than a scene.
        _ => {
            let info = component.get::<Function>("update").ok()?.info();
            if info.what != "Lua" {
                return None;
            }
            info.source?.trim_start_matches(['@', '=']).to_string()
        }
    };
    let name = Path::new(&path).file_name()?.to_str()?;
    Some(name.split('.').next().unwrap_or(name).to_string())
}

/// Hand every matching component to `visit` until it returns false.
fn search(
    entity: &Table,
    query: &Query,
    descendants: bool,
    mut visit: impl FnMut(Table) -> mlua::Result<bool>,
) -> mlua::Result<()> {
    let mut open = vec![entity.clone()];
    while let Some(entity) = open.pop() {
        if let Some(components) = entity.get::<Option<Table>>("components")? {
            for component in components.sequence_values::<Table>() {
                let component = component?;
                if query.matches(&component) && !visit(component)? {
                    return Ok(());
                }
            }
        }
        if descendants && let Some(children) = entity.get::<Option<Table>>("children")? {
            let first = open.len();
            for child in children.sequence_values::<Table>() {
                open.push(child?);
            }
            // The first child comes off the stack first.
            open[first..].reverse();
        }
    }
    Ok(())
}

fn find_first(entity: &Table, query: &Query, descendants: bool) -> mlua::Result<Option<Table>> {
    let mut found = None;
    search(entity, query, descendants, |component| {
        found = Some(component);
        Ok(false)
    })?;
    Ok(found)
}

fn find_all(lua: &Lua, entity: &Table, query: Value, descendants: bool) -> mlua::Result<Table> {
    let query = match query {
        Value::Nil => Query::All,
        query => Query::new(lua, query)?,
    };
    let found = lua.create_table()?;
    search(entity, &query, descendants, |component| {
        found.raw_push(component).map(|()| true)
    })?;
    Ok(found)
}

/// The methods every entity gets, made once and shared.
pub(super) fn methods(lua: &Lua) -> mlua::Result<Vec<(String, Function)>> {
    let methods = match lua.named_registry_value::<Option<Table>>(METHODS_KEY)? {
        Some(methods) => methods,
        None => {
            let methods = lua.create_table()?;
            let add = |camel: &str, pascal: &str, method: Function| {
                methods.set(camel, &method)?;
                methods.set(pascal, method)
            };
            for (camel, pascal, descendants) in [
                ("getComponent", "GetComponent", false),
                ("getComponentInChildren", "GetComponentInChildren", true),
            ] {
                add(
                    camel,
                    pascal,
                    lua.create_function(move |lua, (entity, query): (Table, Value)| {
                        find_first(&entity, &Query::new(lua, query)?, descendants)
                    })?,
                )?;
            }
            for (camel, pascal, descendants) in [
                ("getComponents", "GetComponents", false),
                ("getComponentsInChildren", "GetComponentsInChildren", true),
            ] {
                add(
                    camel,
                    pascal,
                    lua.create_function(move |lua, (entity, query): (Table, Value)| {
                        find_all(lua, &entity, query, descendants)
                    })?,
                )?;
            }
            add(
                "hasComponent",
                "HasComponent",
                lua.create_function(|lua, (entity, query): (Table, Value)| {
                    Ok(find_first(&entity, &Query::new(lua, query)?, false)?.is_some())
                })?,
            )?;
            lua.set_named_registry_value(METHODS_KEY, &methods)?;
            methods
        }
    };
    methods.pairs().collect()
}
