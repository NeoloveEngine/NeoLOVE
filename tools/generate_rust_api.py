#!/usr/bin/env python3
"""Generate the typed Rust engine API (`native_sdk/rust/api.rs`) from the Luau declarations.

Live engine objects become `#[repr(transparent)]` newtypes over `Value` with
typed getters (`entity.x()?`), setters (`entity.set_x(1.0)?`) and methods
(`ecs().new_entity("Player", Some(&root), None, None)?`). Plain data records
become ordinary structs (`Color4Value { r, g, b, a }`) copied by value.
Callbacks take typed closures. The dynamic `Value` stays reachable through
`Deref`, so any engine member the declarations do not cover remains usable.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_ir  # noqa: E402
from api_ir import Api, Field, is_callback_slot, method_params, pascal, snake  # noqa: E402

OUT = api_ir.ROOT / "src/native_sdk/rust/api.rs"

KEYWORDS = set("""as break const continue crate else enum extern false fn for if impl in let loop match mod move
mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn abstract
become box do final macro override priv typeof unsized virtual yield try gen""".split())
NOT_RAW = {"self", "Self", "super", "crate"}
RENAMES = {"Component": "ComponentType", "System": "SystemTable"}
MANUAL_MEMBERS = {
    "Entity": {
        "addComponent", "AddComponent",
        "getComponent", "GetComponent", "getComponents", "GetComponents",
        "getComponentInChildren", "GetComponentInChildren",
        "getComponentsInChildren", "GetComponentsInChildren",
    }
}


def rident(name: str) -> str:
    name = re.sub(r"\W", "_", name)
    if name[:1].isdigit():
        name = "_" + name
    if name in NOT_RAW:
        return name + "_"
    return "r#" + name if name in KEYWORDS else name


def doc_lines(doc: str, indent: str) -> list[str]:
    return [f"{indent}/// {line}".rstrip() for line in doc.splitlines()] if doc else []


VEC3 = """
/// `vec3(1.0, 2.0, 3.0)`: a place or a direction.
pub const fn vec3(x: f64, y: f64, z: f64) -> Vec3 { Vec3 { x, y, z } }
impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }
    /// How long it is.
    pub fn magnitude(self) -> f64 { self.dot(self).sqrt() }
    /// The same direction with length 1.
    pub fn unit(self) -> Self { let length = self.magnitude(); if length == 0.0 { self } else { self / length } }
    /// 1 for unit vectors that point the same way, 0 at a right angle, -1 for opposites.
    pub fn dot(self, other: Self) -> f64 { self.x * other.x + self.y * other.y + self.z * other.z }
    /// A direction at a right angle to both.
    pub fn cross(self, other: Self) -> Self {
        vec3(self.y * other.z - self.z * other.y, self.z * other.x - self.x * other.z, self.x * other.y - self.y * other.x)
    }
    /// From here (0) to the goal (1).
    pub fn lerp(self, goal: Self, alpha: f64) -> Self { self + (goal - self) * alpha }
    pub fn distance_to(self, other: Self) -> f64 { (self - other).magnitude() }
    /// In degrees.
    pub fn angle_to(self, other: Self) -> f64 { self.cross(other).magnitude().atan2(self.dot(other)).to_degrees() }
}
impl std::ops::Add for Vec3 { type Output = Self; fn add(self, other: Self) -> Self { vec3(self.x + other.x, self.y + other.y, self.z + other.z) } }
impl std::ops::Sub for Vec3 { type Output = Self; fn sub(self, other: Self) -> Self { vec3(self.x - other.x, self.y - other.y, self.z - other.z) } }
impl std::ops::Neg for Vec3 { type Output = Self; fn neg(self) -> Self { vec3(-self.x, -self.y, -self.z) } }
impl std::ops::Mul<f64> for Vec3 { type Output = Self; fn mul(self, factor: f64) -> Self { vec3(self.x * factor, self.y * factor, self.z * factor) } }
impl std::ops::Mul<Vec3> for f64 { type Output = Vec3; fn mul(self, vector: Vec3) -> Vec3 { vector * self } }
impl std::ops::Div<f64> for Vec3 { type Output = Self; fn div(self, divisor: f64) -> Self { vec3(self.x / divisor, self.y / divisor, self.z / divisor) } }
impl std::ops::AddAssign for Vec3 { fn add_assign(&mut self, other: Self) { *self = *self + other; } }
impl std::ops::SubAssign for Vec3 { fn sub_assign(&mut self, other: Self) { *self = *self - other; } }
"""


class RustEmitter(api_ir.Model):
    skip_types: set[str] = set()

    def __init__(self, api: Api):
        super().__init__(api)
        self.generic_scope: set[str] = set()
        self.derived: dict[str, set[str]] = {}

    def type_name(self, name: str) -> str:
        return RENAMES.get(name, name)

    # ---- result / field types ----------------------------------------------------
    def owned(self, node: tuple, owner: str = "", field: str = "") -> str:
        kind = node[0]
        if kind == "prim":
            return {"number": "f64", "string": "String", "boolean": "bool", "nil": "()", "buffer": "Vec<u8>"}.get(node[1], "Value")
        if kind == "lit":
            return "String" if isinstance(node[1], str) else "bool"
        if kind == "ref":
            name = node[1]
            if name in self.generic_scope or self.decl(name) is None:
                return "Value"
            if self.is_object_ref(name):
                return self.type_name(name)
            return self.owned(self.decl(name).type, name)
        if kind == "opt":
            inner = self.owned(node[1], owner, field)
            return "Value" if inner in ("Value", "()") else f"Option<{inner}>"
        if kind == "union":
            if self.api.string_literals(node) is not None:
                return "String"
            types = {self.owned(p, owner, field) for p in node[1]}
            return types.pop() if len(types) == 1 else "Value"
        if kind == "inter":
            for part in node[1]:
                if part[0] == "ref":
                    return self.owned(part, owner, field)
            return "Value"
        if kind == "table":
            if node[3] is not None:
                return f"Vec<{self.owned(node[3], owner, field)}>"
            if not node[1]:
                return "Value"
            return self.type_name(self.synth(owner or "Anonymous", field or "Table", node))
        return "Value"

    def returns(self, returns) -> str:
        if isinstance(returns, tuple) or returns is None:
            return "Value"
        if not returns:
            return "()"
        if len(returns) == 1:
            return self.owned(returns[0])
        return "(" + ", ".join(self.owned(r) for r in returns) + ")"

    # ---- parameters --------------------------------------------------------------
    def param(self, name: str, node: tuple) -> tuple[str, str]:
        """(Rust parameter type, expression converting it to a Value)."""
        optional = node[0] == "opt"
        inner = node[1] if optional else node
        if inner[0] == "func":
            closure = self.closure_type(inner)
            if closure is None:
                return ("Value" if not optional else "Option<Value>", f"{name}.into()" if not optional else f"{name}.unwrap_or_default()")
            if optional:
                return (f"Option<Box<dyn {closure}>>", f"{name}.map(|f| {self.closure_value(inner, 'f')}).unwrap_or_default()")
            return (f"impl {closure}", self.closure_value(inner, name))
        typ, conv = self.param_inner(name, inner)
        if not optional:
            return typ, conv
        if typ.startswith("impl Into<Value>"):
            return "Option<Value>", f"{name}.unwrap_or_default()"
        elem = "v"
        inner_conv = self.param_inner(elem, inner)[1]
        return f"Option<{typ}>", f"{name}.map(|{elem}| {inner_conv}).unwrap_or_default()"

    def param_inner(self, name: str, node: tuple) -> tuple[str, str]:
        kind = node[0]
        if kind == "prim":
            if node[1] == "number":
                return "f64", f"Value::from({name})"
            if node[1] == "string":
                return "&str", f"Value::from({name})"
            if node[1] == "boolean":
                return "bool", f"Value::from({name})"
            if node[1] == "buffer":
                return "&[u8]", f"Value::Bytes({name}.to_vec())"
            return "impl Into<Value>", f"{name}.into()"
        if kind == "lit":
            return "&str", f"Value::from({name})"
        if kind == "ref":
            target = node[1]
            if target in self.generic_scope or self.decl(target) is None:
                return "impl Into<Value>", f"{name}.into()"
            if self.is_object_ref(target):
                cls = self.type_name(target)
                if self.is_record(target):
                    return f"&{cls}", f"Value::from({name})"
                if self.derived.get(target):
                    return f"&impl Is{cls}", f"{name}.as_ref().clone()"
                return f"&{cls}", f"Value::from({name})"
            return self.param_inner(name, self.decl(target).type) if self.decl(target).type[0] != "opt" else self.param(name, self.decl(target).type)
        if kind == "union":
            if self.api.string_literals(node) is not None:
                return "&str", f"Value::from({name})"
            return "impl Into<Value>", f"{name}.into()"
        if kind == "inter":
            for part in node[1]:
                if part[0] == "ref":
                    return self.param_inner(name, part)
            return "impl Into<Value>", f"{name}.into()"
        if kind == "table" and node[3] is not None:
            elem_type, elem_conv = self.param_inner("item", node[3])
            if elem_type.startswith("impl") or elem_type.startswith("&impl"):
                return "&[Value]", f"Value::Array({name}.to_vec())"
            base = elem_type[1:] if elem_type.startswith("&") and elem_type != "&str" else elem_type
            conv = elem_conv.replace("Value::from(item)", "Value::from(*item)" if base in ("f64", "bool", "&str") else "item.to_value()")
            return f"&[{base}]", f"Value::Array({name}.iter().map(|item| {conv}).collect())"
        if kind == "table" and node[1]:
            return "impl Into<Value>", f"{name}.into()"
        return "impl Into<Value>", f"{name}.into()"

    def closure_type(self, node: tuple) -> str | None:
        if node[2] is not None:
            return None
        args = [self.owned(t) for _, t in node[1]]
        ret = self.returns(node[3])
        if "(" in ret and ret != "()":
            ret = "Value"
        return f"FnMut({', '.join(args)}) -> Result<{ret}> + 'static"

    def closure_value(self, node: tuple, name: str) -> str:
        params = node[1]
        binds = []
        names = []
        for index, (_, t) in enumerate(params):
            ty = self.owned(t)
            names.append(f"a{index}")
            binds.append(f"let a{index}: {ty} = FromValue::from_value(args.get({index}).cloned().unwrap_or_default())?;")
        args_name = "args" if params else "_args"
        return (f"{{ let mut callback = {name}; crate::function(move |{args_name}: &[Value]| {{ "
                + " ".join(binds) + f" Ok(Value::from(callback({', '.join(names)})?)) }}) }}")

    # ---- methods -----------------------------------------------------------------
    def method(self, engine_name: str, rs_name: str, node: tuple, doc: str, receiver: str | None) -> list[str]:
        params, _ = method_params(node)
        saved = set(self.generic_scope)
        self.generic_scope |= set(node[4])
        sig: list[str] = ["&self"] if receiver else []
        convs: list[str] = []
        used: set[str] = set()
        for index, (name, typ) in enumerate(params):
            pname = rident(snake(name or f"arg{index}"))
            while pname in used:
                pname += "_"
            used.add(pname)
            ptype, conv = self.param(pname, typ)
            sig.append(f"{pname}: {ptype}")
            convs.append(conv)
        if node[2] is not None:
            sig.append("rest: Vec<Value>")
        ret = self.returns(node[3])
        args = f"vec![{', '.join(convs)}]"
        if node[2] is not None:
            args = f"{{ let mut a = {args}; a.extend(rest); a }}"
        call = f'{receiver}.invoke("{engine_name}", trim({args}))' if receiver else f'crate::global("{engine_name}")?.call(trim({args}))'
        body = f"FromValue::from_value({call}?)"
        out = doc_lines(doc, "    ")
        out.append(f"    pub fn {rs_name}({', '.join(sig)}) -> Result<{ret}> {{ {body} }}")
        self.generic_scope = saved
        return out

    def plan(self, name: str) -> list[tuple[str, str, Field]]:
        manual = MANUAL_MEMBERS.get(name, set())
        planned: list[tuple[str, str, Field]] = []
        used = {"value", "as_value", "into_value"}
        for f in self.all_fields(name):
            if f.name in manual:
                continue
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            if inner[0] == "func":
                kind = "slot" if is_callback_slot(f.name, node) else "method"
            else:
                kind = "prop"
            base = snake(f.name)
            rs = rident(base) if kind != "slot" else rident("set_" + base)
            if rs in used:
                continue
            if kind == "prop" and "set_" + base in used:
                continue
            used.add(rs)
            if kind == "prop":
                used.add("set_" + base)
            planned.append((rs, kind, f))
        return planned

    def live(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.type_name(name)
        self.generic_scope = set(decl.generics)
        out = [f"handle!({self.doc_attrs(decl.doc)}{cls});"]
        ancestors = self.ancestors(name)
        for ancestor in sorted(ancestors | {name}):
            if self.derived.get(ancestor):
                out.append(f"impl Is{self.type_name(ancestor)} for {cls} {{}}")
        for ancestor in sorted(ancestors):
            out.append(f"impl From<{cls}> for {self.type_name(ancestor)} {{ fn from(value: {cls}) -> Self {{ Self(value.0) }} }}")
        out.append(f"impl {cls} {{")
        for rs, kind, f in self.plan(name):
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            if kind == "method":
                out += self.method(f.name, rs, inner, f.doc, "self.0")
            elif kind == "slot":
                ptype, conv = self.param("callback", inner)
                out += doc_lines(f.doc, "    ")
                out.append(f'    pub fn {rs}(&self, callback: {ptype}) -> Result<()> {{ self.0.set("{f.name}", {conv}) }}')
            else:
                typ = self.owned(node, cls, f.name)
                if typ == "()":
                    continue
                getter = rs
                base = snake(f.name)
                ptype, conv = self.param("value", node)
                out += doc_lines(f.doc, "    ")
                out.append(f'    pub fn {getter}(&self) -> Result<{typ}> {{ FromValue::from_value(self.0.get("{f.name}")?) }}')
                if not ptype.startswith("impl Fn") and name not in api_ir.READ_ONLY:
                    out.append(f'    pub fn {rident("set_" + base)}(&self, value: {ptype}) -> Result<()> {{ self.0.set("{f.name}", {conv}) }}')
        if name == "Entity":
            out += [
                "    /// Attach an engine component (`core()?.mesh_renderer_3d()?`) and get its typed live instance back.",
                "    pub fn add_component<C: Handle>(&self, component: &C) -> Result<C> {",
                '        FromValue::from_value(self.0.invoke("AddComponent", (component.as_ref().clone(),))?)',
                "    }",
                "    /// Attach any component value (a native, Luau or Python module table).",
                "    pub fn add_component_value(&self, component: impl Into<Value>) -> Result<ComponentInstance> {",
                '        FromValue::from_value(self.0.invoke("AddComponent", (component.into(),))?)',
                "    }",
            ]
            for method in ("getComponent", "getComponentInChildren", "getComponents", "getComponentsInChildren"):
                many = method.startswith("getComponents")
                found = "Vec<{}>" if many else "Option<{}>"
                rust = snake(method)
                where = "on the entity or below it" if method.endswith("InChildren") else "on the entity"
                out += [
                    f"    /// {'Every engine component' if many else 'The first engine component'} of a kind (`core()?.rect_2d()?`) {where}, with its own type.",
                    f"    pub fn {rust}<C: Handle>(&self, component: &C) -> Result<{found.format('C')}> {{",
                    f'        FromValue::from_value(self.0.invoke("{method}", (component.as_ref().clone(),))?)',
                    "    }",
                    f"    /// `{rust}` by name, or by any component value{'; `Value::Nil` is every component' if many else ''}.",
                    f"    pub fn {rust}_value(&self, component: impl Into<Value>) -> Result<{found.format('ComponentInstance')}> {{",
                    f'        FromValue::from_value(self.0.invoke("{method}", (component.into(),))?)',
                    "    }",
                ]
        out.append("}")
        self.generic_scope = set()
        return out

    @staticmethod
    def doc_attrs(doc: str) -> str:
        return "".join(f"#[doc = {chr(34)}{line.replace(chr(92), chr(92)*2).replace(chr(34), chr(92)+chr(34))}{chr(34)}] " for line in doc.splitlines()) if doc else ""

    def is_default(self, typ: str, seen: frozenset = frozenset()) -> bool:
        if typ.startswith(("Option<", "Vec<")) or typ in ("f64", "bool", "String", "Value", "()"):
            return True
        for name in list(self.api.types) + list(self.synthetic):
            if self.type_name(name) == typ and self.is_object_ref(name) and self.is_record(name) and name not in seen:
                return all(self.is_default(self.owned(f.type, name, f.name), seen | {name}) for f in self.all_fields(name))
        return False

    def ancestors(self, name: str, seen: frozenset = frozenset()) -> set[str]:
        if name in seen or self.decl(name) is None:
            return set()
        target = self.alias_target(name)
        bases = [target] if target else self.members(name)[0]
        result: set[str] = set()
        for base in bases:
            if self.is_object_ref(base) and not self.is_record(base):
                result.add(base)
                result |= self.ancestors(base, seen | {name})
        return result

    def record(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.type_name(name)
        self.generic_scope = set(decl.generics)
        fields: list[tuple[str, str, Field]] = []
        used: set[str] = set()
        for f in self.all_fields(name):
            rs = rident(snake(f.name))
            if rs in used:
                continue
            used.add(rs)
            typ = self.owned(f.type, cls, f.name)
            if typ == "()":
                continue
            fields.append((rs, typ, f))
        out = doc_lines(decl.doc, "")
        derives = "Clone, Debug, Default" if all(self.is_default(typ) for _, typ, _ in fields) else "Clone, Debug"
        if cls == "Vec3":
            derives += ", Copy, PartialEq"
        out.append(f"#[derive({derives})]")
        out.append(f"pub struct {cls} {{")
        for rs, typ, f in fields:
            out += doc_lines(f.doc, "    ")
            out.append(f"    pub {rs}: {typ},")
        out.append("}")
        reads = " ".join(f'{rs}: FromValue::from_value(value.get("{f.name}")?)?,' for rs, typ, f in fields)
        out.append(f"impl FromValue for {cls} {{")
        out.append("    fn from_value(value: Value) -> Result<Self> {")
        out.append(f'        if value.is_nil() {{ return Err(Error("expected {name}, got nil".into())); }}')
        out.append(f"        Ok(Self {{ {reads} }})")
        out.append("    }")
        out.append("}")
        writes = " ".join(f'push(&mut fields, "{f.name}", value.{rs}.to_value());' for rs, typ, f in fields)
        out.append(f"impl From<&{cls}> for Value {{")
        out.append(f"    fn from(value: &{cls}) -> Value {{ let mut fields = Vec::new(); {writes} Value::Record(fields) }}")
        out.append("}")
        out.append(f"impl From<{cls}> for Value {{ fn from(value: {cls}) -> Value {{ Value::from(&value) }} }}")
        out.append(f"impl ToValue for {cls} {{ fn to_value(&self) -> Value {{ Value::from(self) }} }}")
        self.generic_scope = set()
        return out

    def literal_consts(self, name: str, values: list[str], doc: str) -> list[str]:
        out = doc_lines(doc or f"Accepted values for `{name}` (pass them as `&str`).", "")
        out.append("#[allow(non_upper_case_globals)]")
        out.append(f"pub mod {snake(name)} {{")
        used: set[str] = set()
        for value in values:
            const = snake(re.sub(r"[^A-Za-z0-9_]", "_", value)).upper() or "EMPTY"
            if const[:1].isdigit():
                const = "_" + const
            if const in used:
                continue
            used.add(const)
            out.append(f'    pub const {const}: &str = "{value}";')
        out.append("}")
        return out

    def compute_derived(self) -> None:
        names = list(self.api.types) + list(self.synthetic)
        for name in names:
            if self.is_object_ref(name) and not self.is_record(name):
                for ancestor in self.ancestors(name):
                    self.derived.setdefault(ancestor, set()).add(name)

    def globals(self) -> list[str]:
        out: list[str] = []
        used: set[str] = set()
        for g in self.api.globals:
            node = g.type
            rs = rident(snake(g.name))
            if rs in used:
                continue
            used.add(rs)
            if node[0] == "func":
                out += self.method(g.name, rs, node, g.doc, None).copy()
                continue
            if node[0] == "table" or (node[0] == "inter" and any(p[0] == "table" for p in node[1])):
                typ = self.type_name(self.synth("", pascal(g.name) + "Api", node))
            else:
                typ = self.owned(node, "", g.name)
            out += doc_lines(g.doc, "")
            out.append(f'pub fn {rs}() -> Result<{typ}> {{ FromValue::from_value(crate::global("{g.name}")?) }}')
        return [line[4:] if line.startswith("    ") else line for line in out]

    def emit(self) -> str:
        global_lines = self.globals()
        # Discover synthetic types reachable from fields before computing hierarchy.
        for name in list(self.api.types):
            if self.is_object_ref(name):
                for f in self.all_fields(name):
                    self.owned(f.type, name, f.name)
        self.compute_derived()
        body: list[str] = []
        done: set[str] = set()
        while True:
            pending = [n for n in list(self.api.types) + list(self.synthetic) if n not in done]
            if not pending:
                break
            for name in pending:
                done.add(name)
                decl = self.decl(name)
                if self.is_object_ref(name):
                    body += self.record(name) if self.is_record(name) else self.live(name)
                    body.append("")
                    continue
                literals = self.api.string_literals(decl.type)
                if literals is not None and decl.type[0] in ("union", "lit"):
                    body += self.literal_consts(name, literals, decl.doc)
                    body.append("")
        traits = []
        for base in sorted(self.derived):
            cls = self.type_name(base)
            traits.append(f"/// Implemented by `{cls}` and every type that extends it.")
            traits.append(f"pub trait Is{cls}: Handle {{}}")
        header = '''//! Typed NeoLOVE engine API for Rust.
//!
//! Generated by tools/generate_rust_api.py from the canonical Luau declarations;
//! `neolove api` and every native build refresh it. Do not edit.
//!
//! ```ignore
//! use neolove::api::*;
//!
//! let player = ecs()?.new_entity("Player", Some(&ecs()?.root()?), Some(100.0), Some(100.0))?;
//! let mesh = player.add_component(&core()?.mesh_renderer_3d()?)?;
//! player.set_x(150.0)?;
//! let (x, y) = player.get_world_position()?;
//! ```
//!
//! Every wrapper dereferences to [`Value`], so members the declarations do not
//! cover stay reachable with `get`/`set`/`invoke`.
#![allow(clippy::all, non_snake_case, non_camel_case_types, unused_mut, dead_code)]

use crate::{Error, FromValue, Result, ToValue, Value};

/// A typed live engine object.
pub trait Handle: FromValue + AsRef<Value> + Clone {}

fn trim(mut args: Vec<Value>) -> Vec<Value> {
    while matches!(args.last(), Some(Value::Nil)) {
        args.pop();
    }
    args
}
fn push(fields: &mut Vec<(Value, Value)>, key: &str, value: Value) {
    if !value.is_nil() {
        fields.push((Value::from(key), value));
    }
}

macro_rules! handle {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug)]
        #[repr(transparent)]
        pub struct $name(pub Value);
        impl ToValue for $name {
            fn to_value(&self) -> Value {
                self.0.clone()
            }
        }
        impl FromValue for $name {
            fn from_value(value: Value) -> Result<Self> {
                if value.is_nil() {
                    return Err(Error(concat!("expected ", stringify!($name), ", got nil").into()));
                }
                Ok(Self(value))
            }
        }
        impl Handle for $name {}
        impl AsRef<Value> for $name {
            fn as_ref(&self) -> &Value {
                &self.0
            }
        }
        impl std::ops::Deref for $name {
            type Target = Value;
            fn deref(&self) -> &Value {
                &self.0
            }
        }
        impl From<$name> for Value {
            fn from(value: $name) -> Value {
                value.0
            }
        }
        impl From<&$name> for Value {
            fn from(value: &$name) -> Value {
                value.0.clone()
            }
        }
    };
}
'''
        return header + "\n" + "\n".join(traits) + "\n\n" + "\n".join(global_lines) + "\n\n" + "\n".join(body) + "\n" + VEC3


def generate() -> str:
    text = RustEmitter(api_ir.load_plain()).emit()
    OUT.write_text(text, encoding="utf-8", newline="\n")
    return text


if __name__ == "__main__":
    generate()
