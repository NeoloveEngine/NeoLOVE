#!/usr/bin/env python3
"""Generate the typed C++17 engine API (`native_sdk/neolove_api.hpp`) from the Luau declarations.

Live engine objects become classes derived from `neo::Value`, following the
API's own inheritance (`MeshRenderer3D : ComponentInstance`), with typed
getters/setters (`entity.x()`, `entity.set_x(1)`) and methods. Plain data
records become structs (`Color4Value{r, g, b, a}`) copied by value. Optional
values are `std::optional`, lists `std::vector`, multiple results
`std::tuple`, and callbacks `std::function`.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_ir  # noqa: E402
from api_ir import Api, Field, is_callback_slot, method_params, pascal, snake  # noqa: E402

OUT = api_ir.ROOT / "src/native_sdk/neolove_api.hpp"

KEYWORDS = set("""alignas alignof and and_eq asm auto bitand bitor bool break case catch char char8_t char16_t
char32_t class compl concept const consteval constexpr constinit const_cast continue co_await co_return co_yield
decltype default delete do double dynamic_cast else enum explicit export extern false float for friend goto if
inline int long mutable namespace new noexcept not not_eq nullptr operator or or_eq private protected public
register reinterpret_cast requires return short signed sizeof static static_assert static_cast struct switch
template this thread_local throw true try typedef typeid typename union unsigned using virtual void volatile
wchar_t while xor xor_eq errno assert""".split())
# neo::Value members that generated members must not hide.
VALUE_MEMBERS = {"raw", "tag", "is_nil", "boolean", "integer", "number", "string", "c_str", "size", "get", "set",
                 "invoke", "length", "values", "keys", "buffer", "array", "record", "bytes", "multi"}
RENAMES = {"Component": "ComponentType", "System": "SystemTable"}
MANUAL_MEMBERS = {"Entity": {"addComponent", "AddComponent"}}


def cident(name: str) -> str:
    name = re.sub(r"\W", "_", name)
    if name[:1].isdigit():
        name = "_" + name
    return name + "_" if name in KEYWORDS else name


def comment(doc: str, indent: str) -> list[str]:
    return [f"{indent}/// {line}".rstrip() for line in doc.splitlines()] if doc else []


VEC3 = """    /// How long it is.
    double magnitude() const { return std::sqrt(dot(*this)); }
    /// The same direction with length 1.
    Vec3 unit() const { double length = magnitude(); return length == 0 ? Vec3{} : Vec3{x / length, y / length, z / length}; }
    /// 1 for unit vectors that point the same way, 0 at a right angle, -1 for opposites.
    double dot(const Vec3 &other) const { return x * other.x + y * other.y + z * other.z; }
    /// A direction at a right angle to both.
    Vec3 cross(const Vec3 &other) const { return {y * other.z - z * other.y, z * other.x - x * other.z, x * other.y - y * other.x}; }
    /// From here (0) to the goal (1).
    Vec3 lerp(const Vec3 &goal, double alpha) const { return {x + (goal.x - x) * alpha, y + (goal.y - y) * alpha, z + (goal.z - z) * alpha}; }
    double distance_to(const Vec3 &other) const { return Vec3{x - other.x, y - other.y, z - other.z}.magnitude(); }
    /// In degrees.
    double angle_to(const Vec3 &other) const { return std::atan2(cross(other).magnitude(), dot(other)) * 57.29577951308232; }"""

VEC3_OPERATORS = """inline Vec3 operator+(const Vec3 &a, const Vec3 &b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
inline Vec3 operator-(const Vec3 &a, const Vec3 &b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
inline Vec3 operator-(const Vec3 &a) { return {-a.x, -a.y, -a.z}; }
inline Vec3 operator*(const Vec3 &a, double factor) { return {a.x * factor, a.y * factor, a.z * factor}; }
inline Vec3 operator*(double factor, const Vec3 &a) { return a * factor; }
inline Vec3 operator/(const Vec3 &a, double divisor) { return {a.x / divisor, a.y / divisor, a.z / divisor}; }
inline Vec3 &operator+=(Vec3 &a, const Vec3 &b) { return a = a + b; }
inline Vec3 &operator-=(Vec3 &a, const Vec3 &b) { return a = a - b; }"""


class CppEmitter(api_ir.Model):
    skip_types: set[str] = set()

    def __init__(self, api: Api):
        super().__init__(api)
        self.generic_scope: set[str] = set()
        self.definitions: list[str] = []
        self.converts: list[str] = []

    def type_name(self, name: str) -> str:
        return RENAMES.get(name, name)

    def owned(self, node: tuple, owner: str = "", field: str = "") -> str:
        kind = node[0]
        if kind == "prim":
            return {"number": "double", "string": "std::string", "boolean": "bool", "nil": "void",
                    "buffer": "std::vector<uint8_t>"}.get(node[1], "Value")
        if kind == "lit":
            return "std::string" if isinstance(node[1], str) else "bool"
        if kind == "ref":
            name = node[1]
            if name in self.generic_scope or self.decl(name) is None:
                return "Value"
            if self.is_object_ref(name):
                return self.type_name(name)
            return self.owned(self.decl(name).type, name)
        if kind == "opt":
            inner = self.owned(node[1], owner, field)
            return "Value" if inner in ("Value", "void") else f"std::optional<{inner}>"
        if kind == "union":
            if self.api.string_literals(node) is not None:
                return "std::string"
            types = {self.owned(p, owner, field) for p in node[1]}
            return types.pop() if len(types) == 1 else "Value"
        if kind == "inter":
            for part in node[1]:
                if part[0] == "ref":
                    return self.owned(part, owner, field)
            return "Value"
        if kind == "table":
            if node[3] is not None:
                return f"std::vector<{self.owned(node[3], owner, field)}>"
            if not node[1]:
                return "Value"
            return self.type_name(self.synth(owner or "Anonymous", field or "Table", node))
        if kind == "func":
            return "Value"
        return "Value"

    def returns(self, returns, owner: str = "") -> str:
        if isinstance(returns, tuple):
            return "Value"
        if not returns:
            return "void"
        if len(returns) == 1:
            return self.owned(returns[0], owner)
        return "std::tuple<" + ", ".join(self.owned(r, owner, f"Item{i}") for i, r in enumerate(returns)) + ">"

    def param(self, node: tuple, owner: str = "") -> tuple[str, bool]:
        """(C++ parameter type, optional)."""
        optional = node[0] == "opt"
        inner = node[1] if optional else node
        if inner[0] == "func":
            return self.callback(inner, owner), optional
        typ = self.owned(inner, owner)
        if typ in ("double", "bool"):
            base = typ
        elif typ == "std::string":
            base = "std::string_view"
        elif typ == "Value":
            return "const Value &", optional
        else:
            base = f"const {typ} &"
        if optional:
            plain = base.replace("const ", "").replace(" &", "")
            if plain == "std::string_view":
                return "std::optional<std::string_view>", True
            return f"const std::optional<{plain}> &" if plain not in ("double", "bool") else f"std::optional<{plain}>", True
        return base, False

    def callback(self, node: tuple, owner: str = "") -> str:
        if node[2] is not None:
            return "const Value &"
        args = [self.owned(t, owner, pascal(n or f"arg{i}")) for i, (n, t) in enumerate(node[1])]
        ret = self.returns(node[3], owner + "Result")
        if ret.startswith("std::tuple"):
            ret = "Value"
        return f"std::function<{ret}({', '.join(args)})>"

    @staticmethod
    def param_owner(cls: str | None, engine_name: str, name: str | None, index: int) -> str:
        return (cls or "") + pascal(engine_name) + pascal(name or f"arg{index}")

    def conversion(self, name: str, node: tuple, owner: str = "") -> str:
        optional = node[0] == "opt"
        inner = node[1] if optional else node
        if inner[0] == "func" and inner[2] is None:
            args = [self.owned(t, owner, pascal(n or f"arg{i}")) for i, (n, t) in enumerate(inner[1])]
            ret = self.returns(inner[3], owner + "Result")
            unpack = ", ".join(f"detail::Convert<{a}>::from(args.size() > {i} ? args[{i}] : Value())" for i, a in enumerate(args))
            if ret == "void":
                body = f"{name}({unpack}); return Value();"
            elif ret.startswith("std::tuple") or ret == "Value":
                body = f"return Value({name}({unpack}));"
            else:
                body = f"return detail::Convert<{ret}>::to({name}({unpack}));"
            arg_name = "args" if args else "/*args*/"
            fn = f"neo::function([{name}](Args {arg_name}) -> Value {{ {body} }})"
            return f"({name} ? {fn} : Value())"
        typ = self.owned(inner, owner)
        if typ == "Value":
            return name
        if optional:
            if typ == "std::string":
                return f"({name} ? Value(*{name}) : Value())"
            return f"detail::Convert<std::optional<{typ}>>::to({name})"
        if typ in ("double", "bool", "std::string"):
            return f"Value({name})"
        return f"detail::Convert<{typ}>::to({name})"

    # ---- members ---------------------------------------------------------------
    def method(self, cls: str | None, engine_name: str, cpp_name: str, node: tuple, doc: str, decl_lines: list[str]) -> None:
        params, _ = method_params(node)
        saved = set(self.generic_scope)
        self.generic_scope |= set(node[4])
        ret = self.returns(node[3], (cls or "") + pascal(engine_name) + "Result")
        optional_from = len(params)
        for index in range(len(params) - 1, -1, -1):
            if params[index][1][0] != "opt":
                break
            optional_from = index
        declared: list[str] = []
        defined: list[str] = []
        convs: list[str] = []
        used: set[str] = set()
        for index, (name, typ) in enumerate(params):
            pname = cident(snake(name or f"arg{index}"))
            while pname in used:
                pname += "_"
            used.add(pname)
            owner = self.param_owner(cls, engine_name, name, index)
            ptype, optional = self.param(typ, owner)
            default = " = {}" if index >= optional_from else ""
            declared.append(f"{ptype} {pname}{default}")
            defined.append(f"{ptype} {pname}")
            convs.append(self.conversion(pname, typ, owner))
        if node[2] is not None:
            declared.append("std::vector<Value> rest = {}")
            defined.append("std::vector<Value> rest")
        args = "{" + ", ".join(convs) + "}"
        if node[2] is not None:
            args = f"detail::concat({args}, rest)"
        if cls:
            call = f'detail::invoke(*this, "{engine_name}", {args})'
        else:
            call = f'detail::call_global("{engine_name}", {args})'
        body = f"{call};" if ret == "void" else f"return detail::Convert<{ret}>::from({call});"
        decl_lines += comment(doc, "    " if cls else "")
        prefix = "    " if cls else "inline "
        suffix = " const" if cls else ""
        if cls:
            decl_lines.append(f"{prefix}{ret} {cpp_name}({', '.join(declared)}){suffix};")
            self.definitions.append(f"inline {ret} {cls}::{cpp_name}({', '.join(defined)}){suffix} {{ {body} }}")
        else:
            decl_lines.append(f"{prefix}{ret} {cpp_name}({', '.join(declared)}) {{ {body} }}")
        self.generic_scope = saved

    def plan(self, name: str) -> list[tuple[str, str, Field]]:
        manual = MANUAL_MEMBERS.get(name, set())
        target = self.alias_target(name)
        if target:
            return []
        bases, fields, _ = self.members(name)
        flat: list[Field] = []
        live_bases = [b for b in bases if not self.is_record(b)]
        for base in bases:
            if self.is_record(base) or base in live_bases[1:]:
                flat += self.all_fields(base)
        inherited = {f.name for f in self.all_fields(live_bases[0])} if live_bases else set()
        planned: list[tuple[str, str, Field]] = []
        used = set(VALUE_MEMBERS)
        for f in flat + fields:
            if f.name in manual:
                continue
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            kind = ("slot" if is_callback_slot(f.name, node) else "method") if inner[0] == "func" else "prop"
            base = snake(f.name)
            cpp = cident(base) if kind != "slot" else cident("set_" + base)
            if f.name in inherited and kind != "prop":
                continue
            if cpp in used:
                continue  # an alias (sourceY / source_y) of a member already emitted
            used.add(cpp)
            if kind == "prop":
                used.add("set_" + base)
            planned.append((cpp, kind, f))
        return planned

    def live(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.type_name(name)
        self.generic_scope = set(decl.generics)
        target = self.alias_target(name)
        live_bases = [target] if target else [b for b in self.members(name)[0] if not self.is_record(b)]
        base = self.type_name(live_bases[0]) if live_bases else "Value"
        out = comment(decl.doc, "")
        out.append(f"class {cls} : public {base} {{")
        out.append("public:")
        out.append(f"    {cls}() = default;")
        out.append(f"    explicit {cls}(const Value &value) : {base}(value) {{}}")
        for cpp, kind, f in self.plan(name):
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            if kind == "method":
                self.method(cls, f.name, cpp, inner, f.doc, out)
            elif kind == "slot":
                ptype, _ = self.param(inner)
                out += comment(f.doc, "    ")
                out.append(f"    void {cpp}({ptype} callback) const;")
                self.definitions.append(f'inline void {cls}::{cpp}({ptype} callback) const {{ Value::set("{f.name}", {self.conversion("callback", inner)}); }}')
            else:
                typ = self.owned(node, cls, f.name)
                if typ == "void":
                    continue
                ptype, _ = self.param(node, cls)
                out += comment(f.doc, "    ")
                out.append(f"    {typ} {cpp}() const;")
                self.definitions.append(f'inline {typ} {cls}::{cpp}() const {{ return detail::Convert<{typ}>::from(Value::get("{f.name}")); }}')
                if name in api_ir.READ_ONLY:
                    continue
                setter = cident("set_" + snake(f.name))
                out.append(f"    void {setter}({ptype} value) const;")
                self.definitions.append(f'inline void {cls}::{setter}({ptype} value) const {{ Value::set("{f.name}", {self.conversion("value", node)}); }}')
        if name == "Entity":
            out += [
                "    /// Face a point in the 3D world.",
                "    void look_at(const Vec3 &target, const std::optional<Vec3> &up = {}) const;",
                "    /// Attach an engine component (api::core().mesh_renderer_3d()) and get its typed live instance back.",
                "    template <typename C, typename std::enable_if<std::is_base_of<ComponentInstance, C>::value, int>::type = 0>",
                '    C add_component(const C &component) const { return C(invoke("AddComponent", static_cast<const Value &>(component))); }',
                "    /// Attach any component value (a native, Luau or Python module table).",
                "    ComponentInstance add_component_value(const Value &component) const;",
            ]
            typed = "template <typename C, typename std::enable_if<std::is_base_of<ComponentInstance, C>::value, int>::type = 0>"
            for method in ("getComponent", "getComponentInChildren", "getComponents", "getComponentsInChildren"):
                found = "std::vector<C>" if method.startswith("getComponents") else "std::optional<C>"
                out += [
                    f"    /// `{snake(method)}` with an engine component (api::core().rect_2d()) returns its own type.",
                    f"    {typed}",
                    f'    {found} {snake(method)}(const C &component) const {{ return detail::Convert<{found}>::from(invoke("{method}", static_cast<const Value &>(component))); }}',
                ]
            self.definitions.append('inline void Entity::look_at(const Vec3 &target, const std::optional<Vec3> &up) const { look_at(detail::Convert<Vec3>::to(target), up); }')
            self.definitions.append('inline ComponentInstance Entity::add_component_value(const Value &component) const { return ComponentInstance(invoke("AddComponent", component)); }')
        out.append("};")
        self.generic_scope = set()
        return out

    def record(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.type_name(name)
        self.generic_scope = set(decl.generics)
        fields: list[tuple[str, str, Field]] = []
        used: set[str] = set()
        for f in self.all_fields(name):
            cpp = cident(snake(f.name))
            if cpp in used:
                continue
            used.add(cpp)
            typ = self.owned(f.type, cls, f.name)
            if typ == "void":
                continue
            fields.append((cpp, typ, f))
        out = comment(decl.doc, "")
        out.append(f"struct {cls} {{")
        for cpp, typ, f in fields:
            out += comment(f.doc, "    ")
            init = "{}" if typ in ("double", "bool") else ""
            out.append(f"    {typ} {cpp}{init};")
            if cpp in api_ir.STDIO_MACROS:
                out.append(f"    /// `{cpp}`, also where <cstdio> defines that as a macro (Windows).")
                out.append(f"    {typ} &{cpp}_() {{ return {cpp}; }}")
                out.append(f"    const {typ} &{cpp}_() const {{ return {cpp}; }}")
        if cls == "Vec3":
            out += VEC3.splitlines()
        out.append("};")
        if cls == "Vec3":
            out += VEC3_OPERATORS.splitlines()
        reads = " ".join(f'out.{cpp} = Convert<{typ}>::from(value.get("{f.name}"));' for cpp, typ, f in fields)
        writes = ", ".join(f'{{"{f.name}", Convert<{typ}>::to(value.{cpp})}}' for cpp, typ, f in fields)
        self.converts.append(
            f"namespace detail {{ template <> struct Convert<{cls}> {{\n"
            f"    static {cls} from(const Value &value) {{ {cls} out; if (value.is_nil()) return out; {reads} return out; }}\n"
            f"    static Value to(const {cls} &value) {{ return record_of({{{writes}}}); }}\n"
            f"}}; }}"
        )
        self.generic_scope = set()
        return out

    def literal_consts(self, name: str, values: list[str], doc: str) -> list[str]:
        out = comment(doc or f"Accepted values for {name} (pass them as strings).", "")
        out.append(f"namespace {cident(snake(name))} {{")
        used: set[str] = set()
        for value in values:
            const = cident(snake(re.sub(r"[^A-Za-z0-9_]", "_", value)) or "empty")
            if const in used:
                continue
            used.add(const)
            out.append(f'inline constexpr const char *{const} = "{value}";')
        out.append("}")
        return out

    def globals(self) -> list[str]:
        out: list[str] = []
        used: set[str] = set()
        for g in self.api.globals:
            node = g.type
            cpp = cident(snake(g.name))
            if cpp in used:
                continue
            used.add(cpp)
            if node[0] == "func":
                self.method(None, g.name, cpp, node, g.doc, out)
                continue
            if node[0] == "table" or (node[0] == "inter" and any(p[0] == "table" for p in node[1])):
                typ = self.type_name(self.synth("", pascal(g.name) + "Api", node))
            else:
                typ = self.owned(node, "", g.name)
            out += comment(g.doc, "")
            out.append(f'inline {typ} {cpp}() {{ return detail::Convert<{typ}>::from(neo::global("{g.name}")); }}')
        return out

    def combined_order(self, live: list[str], records: list[str]) -> list[str]:
        """Order classes so bases, by-value record fields and records used in
        optional default arguments are complete before they are needed."""
        by_type = {self.type_name(n): n for n in live + records}
        record_set = set(records)

        def refs(typ: str) -> set[str]:
            return {by_type[t] for t in re.findall(r"\w+", typ) if t in by_type}

        deps: dict[str, set[str]] = {}
        for name in live + records:
            d: set[str] = set()
            if name in record_set:
                for f in self.all_fields(name):
                    typ = self.owned(f.type, self.type_name(name), f.name)
                    if not typ.startswith("std::vector<"):
                        d |= refs(typ)
            else:
                target = self.alias_target(name)
                bases = [target] if target else [b for b in self.members(name)[0] if not self.is_record(b)]
                d |= set(bases[:1])
                for _, kind, f in self.plan(name):
                    node = f.type[1] if f.type[0] == "opt" else f.type
                    if kind == "method":
                        params, _ = method_params(node)
                        for index, (pn, t) in enumerate(params):
                            if t[0] == "opt":
                                owner = self.param_owner(self.type_name(name), f.name, pn, index)
                                d |= {r for r in refs(self.owned(t[1], owner)) if r in record_set}
            deps[name] = d - {name}
        ordered: list[str] = []
        state: dict[str, int] = {}

        def visit(name: str) -> None:
            if state.get(name) == 2:
                return
            if state.get(name) == 1:
                return  # cycle: leave the remaining edge to forward declarations
            state[name] = 1
            for dep in sorted(deps.get(name, ())):
                visit(dep)
            state[name] = 2
            ordered.append(name)

        for name in live + records:
            visit(name)
        return ordered

    def live_order(self, names: list[str]) -> list[str]:
        ordered: list[str] = []
        visiting: set[str] = set()

        def visit(name: str) -> None:
            if name in ordered or name in visiting:
                return
            visiting.add(name)
            target = self.alias_target(name)
            bases = [target] if target else [b for b in self.members(name)[0] if not self.is_record(b)]
            for base in bases[:1]:
                visit(base)
            ordered.append(name)

        for name in names:
            visit(name)
        return ordered

    def record_order(self, names: list[str]) -> list[str]:
        ordered: list[str] = []
        visiting: set[str] = set()
        record_names = {self.type_name(n): n for n in names}

        def visit(name: str) -> None:
            if name in ordered or name in visiting:
                return
            visiting.add(name)
            for f in self.all_fields(name):
                typ = self.owned(f.type, self.type_name(name), f.name)
                for ref in re.findall(r"\w+", typ):
                    if ref in record_names and "vector<" not in typ:
                        visit(record_names[ref])
            ordered.append(name)

        for name in names:
            visit(name)
        return ordered

    def emit(self) -> str:
        # First pass discovers every synthetic (inline table) type; the second
        # emits with the complete set so forward declarations cover them all.
        self._emit_once()
        self.definitions, self.converts = [], []
        return self._emit_once()

    def _emit_once(self) -> str:
        global_lines = self.globals()
        for name in list(self.api.types):
            if self.is_object_ref(name):
                for f in self.all_fields(name):
                    self.owned(f.type, name, f.name)
        # Repeat until no new synthetic types appear.
        while True:
            before = len(self.synthetic)
            for name in list(self.synthetic):
                for f in self.all_fields(name):
                    self.owned(f.type, name, f.name)
            if len(self.synthetic) == before:
                break
        all_names = [n for n in list(self.api.types) + list(self.synthetic) if self.is_object_ref(n)]
        live = [n for n in all_names if not self.is_record(n)]
        records = [n for n in all_names if self.is_record(n)]
        body: list[str] = []
        forwards = [f"class {self.type_name(n)};" for n in live] + [f"struct {self.type_name(n)};" for n in records]
        for name in self.combined_order(live, records):
            body += self.record(name) if self.is_record(name) else self.live(name)
            body.append("")
        literals: list[str] = []
        for name, decl in self.api.types.items():
            values = self.api.string_literals(decl.type)
            if values is not None and decl.type[0] in ("union", "lit"):
                literals += self.literal_consts(name, values, decl.doc)
        header = r'''// Typed NeoLOVE engine API for C++17.
// Generated by tools/generate_cpp_api.py from the canonical Luau declarations;
// `neolove api` and every native build refresh it. Do not edit.
//
//     #include "neolove_api.hpp"
//     using namespace neo::api;
//
//     Entity player = ecs().new_entity("Player", ecs().root(), 100.0, 100.0);
//     MeshRenderer3D mesh = player.add_component(core().mesh_renderer_3d());
//     player.set_x(150);
//     auto [x, y] = player.get_world_position();
//
// Every type derives from neo::Value, so members the declarations do not cover
// stay reachable with get/set/invoke. Values follow the scope rules in neolove.h.
#ifndef NEOLOVE_API_HPP
#define NEOLOVE_API_HPP

#include "neolove.hpp"

#include <cmath>
#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

''' + api_ir.HIDE_MACROS + '''

namespace neo {
namespace api {

namespace detail {
template <typename T, typename Enable = void> struct Convert;
template <> struct Convert<Value> {
    static Value from(const Value &value) { return value; }
    static Value to(const Value &value) { return value; }
};
template <> struct Convert<double> {
    static double from(const Value &value) { return value.number(); }
    static Value to(double value) { return Value(value); }
};
template <> struct Convert<bool> {
    static bool from(const Value &value) { return value.boolean(); }
    static Value to(bool value) { return Value(value); }
};
template <> struct Convert<std::string> {
    static std::string from(const Value &value) { return value.is_nil() ? std::string() : value.string(); }
    static Value to(const std::string &value) { return Value(value); }
};
template <> struct Convert<std::vector<uint8_t>> {
    static std::vector<uint8_t> from(const Value &value) { return value.is_nil() ? std::vector<uint8_t>() : value.buffer(); }
    static Value to(const std::vector<uint8_t> &value) { return Value::bytes(value.data(), value.size()); }
};
template <typename T> struct Convert<T, typename std::enable_if<std::is_base_of<Value, T>::value && !std::is_same<Value, T>::value>::type> {
    static T from(const Value &value) { return T(value); }
    static Value to(const T &value) { return static_cast<const Value &>(value); }
};
template <typename T> struct Convert<std::optional<T>> {
    static std::optional<T> from(const Value &value) {
        if (value.is_nil()) return std::nullopt;
        return Convert<T>::from(value);
    }
    static Value to(const std::optional<T> &value) { return value ? Convert<T>::to(*value) : Value(); }
};
template <typename T> struct Convert<std::vector<T>> {
    static std::vector<T> from(const Value &value) {
        std::vector<T> out;
        if (value.is_nil()) return out;
        for (const Value &item : value.values()) out.push_back(Convert<T>::from(item));
        return out;
    }
    static Value to(const std::vector<T> &items) {
        std::vector<Value> out;
        for (const T &item : items) out.push_back(Convert<T>::to(item));
        return Value::array(out);
    }
};
template <typename... T> struct Convert<std::tuple<T...>> {
    template <size_t... I> static std::tuple<T...> unpack(const Value &value, std::index_sequence<I...>) {
        return std::tuple<T...>(Convert<T>::from(value[I])...);
    }
    static std::tuple<T...> from(const Value &value) { return unpack(value, std::index_sequence_for<T...>{}); }
};
inline Value record_of(std::initializer_list<std::pair<const char *, Value>> fields) {
    std::vector<NeoValue> raw;
    for (const auto &field : fields) {
        if (field.second.is_nil()) continue;
        raw.push_back(neo_string(field.first));
        raw.push_back(field.second.raw());
    }
    return neo_record(raw.data(), raw.size() / 2);
}
inline std::vector<Value> concat(std::vector<Value> head, const std::vector<Value> &rest) {
    head.insert(head.end(), rest.begin(), rest.end());
    return head;
}
inline void trim(std::vector<Value> &args) {
    while (!args.empty() && args.back().is_nil()) args.pop_back();
}
inline Value invoke(const Value &self, const char *member, std::vector<Value> args) {
    trim(args);
    std::vector<NeoValue> raw;
    for (const Value &arg : args) raw.push_back(arg.raw());
    Value result = neo_invoke(self.raw(), member, raw.data(), raw.size());
    neo::detail::check();
    return result;
}
inline Value call_global(const char *name, std::vector<Value> args) {
    Value function = neo::global(name);
    trim(args);
    std::vector<NeoValue> raw;
    for (const Value &arg : args) raw.push_back(arg.raw());
    Value result = neo_call(function.raw(), raw.data(), raw.size());
    neo::detail::check();
    return result;
}
} // namespace detail

'''
        footer = r'''

/// Typed component lifecycle hooks, for use inside NEO_COMPONENT.
template <typename F> void on_update(F fn) {
    neo::method("update", [fn = std::move(fn)](neo::Args args) mutable {
        if (args.size() < 3) throw neo::Error("update expects entity, state and dt");
        fn(Entity(args[0]), ComponentInstance(args[1]), args[2].number());
    });
}
template <typename F> void on_awake(F fn) {
    neo::method("awake", [fn = std::move(fn)](neo::Args args) mutable {
        if (args.size() < 2) throw neo::Error("awake expects entity and state");
        fn(Entity(args[0]), ComponentInstance(args[1]));
    });
}
template <typename F> void on_destroy(F fn) {
    neo::method("destroy", [fn = std::move(fn)](neo::Args args) mutable {
        if (args.size() < 2) throw neo::Error("destroy expects entity and state");
        fn(Entity(args[0]), ComponentInstance(args[1]));
    });
}

} // namespace api
} // namespace neo

''' + api_ir.RESTORE_MACROS + '''

#endif
'''
        return (header + "\n".join(literals) + "\n\n" + "\n".join(forwards) + "\n\n" + "\n".join(body)
                + "\n" + "\n".join(self.converts) + "\n\n" + "\n".join(self.definitions) + "\n\n" + "\n".join(global_lines) + footer)


def generate() -> str:
    text = CppEmitter(api_ir.load_plain()).emit()
    OUT.write_text(text, encoding="utf-8", newline="\n")
    return text


if __name__ == "__main__":
    generate()
