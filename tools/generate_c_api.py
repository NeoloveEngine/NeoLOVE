#!/usr/bin/env python3
"""Generate a C11 engine API from the canonical NeoLOVE declarations.

The ABI continues to transport NeoValue internally, but named objects use
distinct handle structs, records use ordinary C structs, named string unions
use enums, and functions accept typed arguments. Only genuinely dynamic types,
generic/heterogeneous unions and variadic arguments use NeoValue directly.
"""
from __future__ import annotations

from dataclasses import dataclass
import json
import re
from pathlib import Path

import api_ir
from api_ir import method_params, snake, pascal

OUT = api_ir.ROOT / "src/native_sdk/neolove_api.h"
KEYWORDS = set("""auto break case char const continue default do double else enum extern float for
goto if inline int long register restrict return short signed sizeof static struct switch
typedef union unsigned void volatile while _Alignas _Alignof _Atomic _Bool _Complex
_Generic _Imaginary _Noreturn _Static_assert _Thread_local bool true false errno NULL""".split())


def ident(name: str) -> str:
    name = re.sub(r"[^A-Za-z0-9_]", "_", name)
    if not name or name[0].isdigit():
        name = "_" + name
    return name + "_" if name in KEYWORDS else name


def quoted(value: str) -> str:
    return json.dumps(value, ensure_ascii=True)


def comments(text: str) -> list[str]:
    return ["// " + line.replace("\n", " ") for line in text.splitlines() if line]


@dataclass(frozen=True)
class CType:
    name: str
    prefix: str
    nullable: bool = False
    raw_handle: bool = False

    def encode(self, value: str) -> str:
        return f"{self.prefix}_to_value({value})" if self.prefix else value

    def decode(self, value: str) -> str:
        return f"{self.prefix}_from_value({value})" if self.prefix else value


VALUE = CType("NeoValue", "", True)
NUMBER = CType("double", "neo_api_number")
BOOLEAN = CType("bool", "neo_api_boolean")
STRING = CType("const char *", "neo_api_string", True)
BYTES = CType("NeoApiBytes", "neo_api_bytes")
VOID = CType("void", "")


class CEmitter(api_ir.Model):
    skip_types: set[str] = set()

    def __init__(self, api: api_ir.Api):
        super().__init__(api)
        self.named: dict[str, CType] = {}
        self.handles: dict[str, CType] = {}
        self.optional: dict[CType, CType] = {}
        self.lists: dict[CType, CType] = {}
        self.tuples: dict[tuple[CType, ...], CType] = {}
        self.callbacks: dict[tuple, CType] = {}
        self.definitions: list[str] = []
        self.functions: list[str] = []
        self.function_names: set[str] = set()
        self.used_types: set[str] = set()
        self.used_prefixes: set[str] = set()
        self.visiting: set[str] = set()

    def unique_type(self, suffix: str) -> CType:
        suffix = ident(suffix)
        original = suffix
        counter = 2
        while suffix in self.used_types or snake(suffix) in self.used_prefixes:
            suffix = f"{original}{counter}"
            counter += 1
        self.used_types.add(suffix)
        self.used_prefixes.add(snake(suffix))
        return CType("NeoApi" + suffix, "neo_api_" + snake(suffix))

    def handle_definition(self, typ: CType) -> CType:
        typ = CType(typ.name, typ.prefix, True, True)
        self.definitions.append(f"typedef struct {typ.name} {{ NeoValue raw; }} {typ.name};")
        self.functions.extend([
            f"static inline {typ.name} {typ.prefix}_from_value(NeoValue value) {{",
            f"    return ({typ.name}){{value}};",
            "}",
            f"static inline NeoValue {typ.prefix}_to_value({typ.name} value) {{ return value.raw; }}",
            f"static inline {typ.name} {typ.prefix}_none(void) {{ return {typ.prefix}_from_value(neo_nil()); }}",
            f"static inline bool {typ.prefix}_is_nil({typ.name} value) {{ return neo_is_nil(value.raw) != 0; }}",
            f"static inline {typ.name} {typ.prefix}_keep({typ.name} value) {{ return {typ.prefix}_from_value(neo_keep(value.raw)); }}",
            f"static inline void {typ.prefix}_release({typ.name} value) {{ neo_release(value.raw); }}",
            "",
        ])
        return typ

    def named_type(self, name: str) -> CType:
        if name in self.named:
            return self.named[name]
        decl = self.decl(name)
        if decl is None or name in self.visiting or decl.generics:
            return VALUE
        self.visiting.add(name)
        alias = self.alias_target(name)
        literals = self.api.string_literals(decl.type)
        if alias is not None:
            typ = self.named_type(alias)
        elif literals is not None:
            typ = self.enum_type(name, literals)
        elif self.is_object_ref(name):
            typ = self.unique_type(name)
            if self.is_record(name):
                typ = self.record_type(typ, self.all_fields(name), name)
            else:
                typ = self.handle_definition(typ)
                self.handles[name] = typ
        else:
            typ = self.type_of(decl.type, name)
        self.visiting.remove(name)
        self.named[name] = typ
        return typ

    def enum_type(self, name: str, literals: list[str]) -> CType:
        typ = self.unique_type(name)
        prefix = typ.prefix.upper()
        members: list[tuple[str, str]] = []
        used = {prefix + "_UNKNOWN"}
        for literal in literals:
            base = prefix + "_" + ident(snake(literal)).upper()
            member = base
            index = 2
            while member in used:
                member = f"{base}_{index}"
                index += 1
            used.add(member)
            members.append((member, literal))
        self.definitions.extend([f"typedef enum {typ.name} {{", f"    {prefix}_UNKNOWN = 0,"])
        self.definitions.extend(f"    {member}," for member, _ in members)
        self.definitions.append(f"}} {typ.name};")
        self.functions.extend([
            f"static inline NeoValue {typ.prefix}_to_value({typ.name} value) {{",
            "    switch (value) {",
            *[f"    case {member}: return neo_string({quoted(literal)});" for member, literal in members],
            f"    default: neo_raise(\"invalid {name}\"); return neo_nil();",
            "    }",
            "}",
            f"static inline {typ.name} {typ.prefix}_from_value(NeoValue value) {{",
            "    const char *text = neo_to_string(value);",
            *[f"    if (strcmp(text, {quoted(literal)}) == 0) return {member};" for member, literal in members],
            f"    return {prefix}_UNKNOWN;",
            "}",
            "",
        ])
        return typ

    def optional_type(self, inner: CType) -> CType:
        if inner.nullable or inner == VOID:
            return inner if inner != VOID else VALUE
        if inner in self.optional:
            return self.optional[inner]
        suffix = inner.name.removeprefix("NeoApi")
        if inner == NUMBER:
            suffix = "Number"
        elif inner == BOOLEAN:
            suffix = "Boolean"
        typ = self.unique_type("Optional" + suffix)
        self.optional[inner] = typ
        self.definitions.append(f"typedef struct {typ.name} {{ bool has_value; {inner.name} value; }} {typ.name};")
        self.functions.extend([
            f"static inline {typ.name} {typ.prefix}_some({inner.name} value) {{ return ({typ.name}){{true, value}}; }}",
            f"static inline {typ.name} {typ.prefix}_none(void) {{ return ({typ.name}){{0}}; }}",
            f"static inline NeoValue {typ.prefix}_to_value({typ.name} value) {{",
            f"    return value.has_value ? {inner.encode('value.value')} : neo_nil();",
            "}",
            f"static inline {typ.name} {typ.prefix}_from_value(NeoValue value) {{",
            f"    return neo_is_nil(value) ? {typ.prefix}_none() : {typ.prefix}_some({inner.decode('value')});",
            "}",
            "",
        ])
        return typ

    def list_type(self, inner: CType) -> CType:
        if inner in self.lists:
            return self.lists[inner]
        suffix = {STRING: "String", NUMBER: "Number", BOOLEAN: "Boolean", VALUE: "Value"}.get(inner, inner.name.removeprefix("NeoApi"))
        typ = self.handle_definition(self.unique_type(suffix + "List"))
        self.lists[inner] = typ
        self.functions.extend([
            f"static inline size_t {typ.prefix}_length({typ.name} list) {{",
            "    return neo_is_nil(list.raw) ? 0 : (size_t)neo_table_len(list.raw);",
            "}",
            f"static inline {inner.name} {typ.prefix}_at({typ.name} list, size_t index) {{",
            "    NeoValue value = neo_nil();",
            "    if (index < (size_t)INT64_MAX) {",
            "        value = list.raw.tag == NEO_OBJECT ? neo_get_index(list.raw, (int64_t)index + 1) : neo_at(list.raw, index);",
            "    }",
            f"    return {inner.decode('value')};",
            "}",
            f"static inline {typ.name} {typ.prefix}_from_items(const {inner.name} *items, size_t count) {{".replace("const const ", "const "),
            "    if (count > SIZE_MAX / sizeof(NeoValue)) { neo_raise(\"list too large\"); return " + typ.prefix + "_none(); }",
            "    NeoValue *values = count ? (NeoValue *)malloc(count * sizeof(NeoValue)) : NULL;",
            f"    if (count && !values) {{ neo_raise(\"list allocation failed\"); return {typ.prefix}_none(); }}",
            f"    for (size_t i = 0; i < count; ++i) values[i] = {inner.encode('items[i]')};",
            f"    {typ.name} list = {typ.prefix}_from_value(neo_array(values, count));",
            "    free(values);",
            "    return list;",
            "}",
            "",
        ])
        return typ

    def record_type(self, typ: CType, fields: list[api_ir.Field], owner: str) -> CType:
        used: set[str] = set()
        members: list[tuple[str, CType, api_ir.Field]] = []
        for field in fields:
            name = ident(snake(field.name))
            if name in used:
                continue
            member = self.type_of(field.type, owner + pascal(field.name))
            if member == VOID:
                continue
            used.add(name)
            members.append((name, member, field))
        self.definitions.append(f"typedef struct {typ.name} {{")
        for name, member, field in members:
            self.definitions.extend("    " + comment for comment in comments(field.doc))
            if name in api_ir.STDIO_MACROS:
                self.definitions.append(f"    // {name}_ also works where <stdio.h> defines {name} as a macro (Windows).")
                self.definitions.append(f"    union {{ {member.name} {name}; {member.name} {name}_; }};")
            else:
                self.definitions.append(f"    {member.name} {name};")
        if not members:
            self.definitions.append("    unsigned char unused;")
        self.definitions.append(f"}} {typ.name};")
        self.functions.extend([
            f"static inline {typ.name} {typ.prefix}_from_value(NeoValue value) {{",
            f"    {typ.name} result = {{0}};",
            "    if (neo_is_nil(value)) return result;",
            *[f"    result.{name} = {member.decode(f'neo_get(value, {quoted(field.name)})')};" for name, member, field in members],
            "    return result;",
            "}",
            f"static inline NeoValue {typ.prefix}_to_value({typ.name} value) {{",
        ])
        if members:
            self.functions.extend([f"    NeoValue pairs[{2 * len(members)}];", "    size_t count = 0;"])
            for name, member, field in members:
                self.functions.extend([
                    f"    NeoValue {name}_value = {member.encode('value.' + name)};",
                    f"    if (!neo_is_nil({name}_value)) {{",
                    f"        pairs[count++] = neo_string({quoted(field.name)});",
                    f"        pairs[count++] = {name}_value;",
                    "    }",
                ])
            self.functions.append("    return neo_record(pairs, count / 2);")
        else:
            self.functions.extend(["    (void)value;", "    return neo_record(NULL, 0);"])
        self.functions.extend(["}", ""])
        return typ

    def tuple_type(self, members: tuple[CType, ...]) -> CType:
        if members in self.tuples:
            return self.tuples[members]
        suffix = "Result" + "".join({NUMBER: "Number", BOOLEAN: "Boolean", STRING: "String", VALUE: "Value"}.get(t, t.name.removeprefix("NeoApi")) for t in members)
        typ = self.unique_type(suffix)
        self.tuples[members] = typ
        self.definitions.append(f"typedef struct {typ.name} {{")
        self.definitions.extend(f"    {member.name} item_{index + 1};" for index, member in enumerate(members))
        self.definitions.append(f"}} {typ.name};")
        self.functions.extend([
            f"static inline {typ.name} {typ.prefix}_from_value(NeoValue value) {{",
            f"    return ({typ.name}){{",
            *[f"        {member.decode(f'neo_at(value, {index})')}," for index, member in enumerate(members)],
            "    };",
            "}",
            f"static inline NeoValue {typ.prefix}_to_value({typ.name} value) {{",
            "    NeoValue items[] = {" + ", ".join(member.encode(f"value.item_{index + 1}") for index, member in enumerate(members)) + "};",
            f"    return neo_multi(items, {len(members)});",
            "}",
            "",
        ])
        return typ

    def return_type(self, returns, owner: str) -> CType:
        if isinstance(returns, tuple):
            return VALUE
        if not returns:
            return VOID
        if len(returns) == 1:
            return self.type_of(returns[0], owner + "Result")
        members = tuple(self.type_of(node, owner + f"Result{i + 1}") for i, node in enumerate(returns))
        return self.tuple_type(members)

    def callback_type(self, node: tuple, owner: str) -> CType:
        if node[2] is not None or node[4]:
            return VALUE
        # The type IR contains lists, so use the canonical representation for
        # deduplication and keep the first descriptive name.
        key = repr(node)
        if key in self.callbacks:
            return self.callbacks[key]
        params = [self.type_of(param, owner + pascal(name or f"Argument{i}")) for i, (name, param) in enumerate(node[1])]
        ret = self.return_type(node[3], owner)
        typ = self.handle_definition(self.unique_type(owner + "Callback"))
        self.callbacks[key] = typ
        signature = ", ".join([f"{param.name} arg_{i}" for i, param in enumerate(params)] + ["void *user"])
        self.definitions.extend([
            f"typedef {ret.name} (*{typ.name}Fn)({signature});",
            f"typedef struct {typ.name}Context {{ {typ.name}Fn fn; void *user; }} {typ.name}Context;",
        ])
        required = len(params)
        while required and node[1][required - 1][1][0] == "opt":
            required -= 1
        args = [param.decode(f"(count > {i} ? args[{i}] : neo_nil())") for i, param in enumerate(params)]
        invocation = "context->fn(" + ", ".join(args + ["context->user"]) + ")"
        self.functions.extend([
            f"static inline NeoValue {typ.prefix}_dispatch(const NeoValue *args, size_t count, void *opaque) {{",
            f"    {typ.name}Context *context = ({typ.name}Context *)opaque;",
            "    (void)args; (void)count;",
        ])
        if required:
            self.functions.append(f"    if (count < {required}) {{ neo_raise(\"callback expects {required} arguments\"); return neo_nil(); }}")
        if ret == VOID:
            self.functions.extend([f"    {invocation};", "    return neo_nil();"])
        else:
            self.functions.append(f"    return {ret.encode(invocation)};")
        self.functions.extend([
            "}",
            f"static inline {typ.name} {typ.prefix}_make({typ.name}Fn fn, void *user) {{",
            f"    if (!fn) return {typ.prefix}_none();",
            f"    {typ.name}Context *context = ({typ.name}Context *)malloc(sizeof(*context));",
            f"    if (!context) {{ neo_raise(\"callback allocation failed\"); return {typ.prefix}_none(); }}",
            "    context->fn = fn; context->user = user;",
            f"    return {typ.prefix}_from_value(neo_function_ex({typ.prefix}_dispatch, context, free));",
            "}",
            "",
        ])
        return typ

    def type_of(self, node: tuple, owner: str) -> CType:
        kind = node[0]
        if kind == "prim":
            return {"number": NUMBER, "boolean": BOOLEAN, "string": STRING, "buffer": BYTES}.get(node[1], VALUE)
        if kind == "lit":
            return STRING if isinstance(node[1], str) else BOOLEAN
        if kind == "ref":
            return self.named_type(node[1])
        if kind == "opt":
            return self.optional_type(self.type_of(node[1], owner))
        if kind == "union":
            if all(
                self.api.string_literals(part) is not None
                or self.api.resolve(part) == ("prim", "string")
                for part in node[1]
            ):
                return STRING
            types = {self.type_of(member, owner) for member in node[1]}
            return next(iter(types)) if len(types) == 1 else VALUE
        if kind == "inter":
            return next((self.type_of(part, owner) for part in node[1] if part[0] == "ref"), VALUE)
        if kind == "table":
            if node[3] is not None:
                return self.list_type(self.type_of(node[3], owner + "Item"))
            if node[1] and node[2] is None:
                typ = self.unique_type(owner + "Record")
                return self.record_type(typ, node[1], owner)
            return VALUE
        if kind == "func":
            return self.callback_type(node, owner)
        return VALUE

    def method(self, prefix: str, field: str, node: tuple, receiver: CType | None, doc: str) -> None:
        function = prefix + "_" + ident(snake(field)) if receiver else prefix
        if function in self.function_names:
            return
        self.function_names.add(function)
        params, has_self = method_params(node)
        ret = self.return_type(node[3], pascal(function.removeprefix("neo_api_")))
        names: list[str] = []
        types: list[CType] = []
        for i, (name, param) in enumerate(params):
            names.append("arg_" + str(i) + "_" + ident(snake(name or "value")))
            types.append(self.type_of(param, pascal(function.removeprefix("neo_api_")) + pascal(name or f"Argument{i}")))
        declarations = [f"{receiver.name} object"] if receiver else []
        declarations += [f"{typ.name} {name}" for name, typ in zip(names, types)]
        variadic = node[2] is not None
        if variadic:
            declarations += ["const NeoValue *extra_args", "size_t extra_count"]
        self.functions += comments(doc)
        self.functions.append(f"static inline {ret.name} {function}({', '.join(declarations) or 'void'}) {{")
        if types:
            self.functions.append(f"    NeoValue fixed[] = {{ {', '.join(typ.encode(name) for typ, name in zip(types, names))} }};")
        if variadic:
            self.functions.extend([
                f"    if (extra_count > SIZE_MAX / sizeof(NeoValue) - {len(types)}) {{",
                "        neo_raise(\"too many arguments\");",
                "        return;" if ret == VOID else f"        return {ret.decode('neo_nil()')};",
                "    }",
                f"    size_t count = {len(types)} + extra_count;",
                "    NeoValue *args = count ? (NeoValue *)malloc(count * sizeof(NeoValue)) : NULL;",
                "    if (count && !args) {",
                "        neo_raise(\"argument allocation failed\");",
                "        return;" if ret == VOID else f"        return {ret.decode('neo_nil()')};",
                "    }",
            ])
            if types:
                self.functions.append(f"    memcpy(args, fixed, {len(types)} * sizeof(NeoValue));")
            self.functions.append(f"    if (extra_count) memcpy(args + {len(types)}, extra_args, extra_count * sizeof(NeoValue));")
            args, count = "args", "count"
        else:
            args, count = ("fixed", str(len(types))) if types else ("NULL", "0")
            required = len(types)
            while required and params[required - 1][1][0] == "opt":
                required -= 1
            if required != len(types):
                self.functions.extend([f"    size_t count = {len(types)};", f"    while (count > {required} && neo_is_nil(fixed[count - 1])) --count;"])
                count = "count"
        if receiver:
            call = f"neo_invoke(object.raw, {quoted(field)}, {args}, {count})" if has_self else f"neo_call(neo_get(object.raw, {quoted(field)}), {args}, {count})"
        else:
            call = f"neo_call(neo_global({quoted(field)}), {args}, {count})"
        if ret == VOID:
            self.functions.append(f"    (void){call};")
        else:
            self.functions.append(f"    NeoValue result = {call};")
        if variadic:
            self.functions.append("    free(args);")
        if ret != VOID:
            self.functions.append(f"    return {ret.decode('result')};")
        self.functions.extend(["}", ""])

    def handle_members(self, name: str, typ: CType) -> None:
        for field in self.all_fields(name):
            node = field.type
            optional = node[0] == "opt"
            inner = node[1] if optional else node
            postfix = ident(snake(field.name))
            prefix = typ.prefix
            if inner[0] == "func" and not api_ir.is_callback_slot(field.name, node):
                self.method(prefix, field.name, inner, typ, field.doc)
                continue
            result = self.type_of(node, name + pascal(field.name))
            getter = prefix + "_get_" + postfix
            setter = prefix + "_set_" + postfix
            if getter in self.function_names:
                continue
            self.function_names.update((getter, setter))
            self.functions += comments(field.doc)
            self.functions.extend([
                f"static inline {result.name} {getter}({typ.name} object) {{ return {result.decode(f'neo_get(object.raw, {quoted(field.name)})')}; }}",
                *([] if name in api_ir.READ_ONLY else [f"static inline bool {setter}({typ.name} object, {result.name} value) {{ return neo_set(object.raw, {quoted(field.name)}, {result.encode('value')}) != 0; }}"]),
                "",
            ])

    def generate(self) -> str:
        for name in self.api.types:
            self.named_type(name)
        for name, typ in list(self.handles.items()):
            if name in self.api.types:
                self.handle_members(name, typ)
        seen: set[str] = set()
        for global_decl in self.api.globals:
            prefix = "neo_api_" + ident(snake(global_decl.name))
            if prefix in seen:
                continue
            seen.add(prefix)
            if global_decl.type[0] == "func":
                self.method(prefix, global_decl.name, global_decl.type, None, global_decl.doc)
            else:
                typ = self.type_of(global_decl.type, pascal(global_decl.name))
                self.functions += comments(global_decl.doc)
                self.functions.append(f"static inline {typ.name} {prefix}(void) {{ return {typ.decode(f'neo_global({quoted(global_decl.name)})')}; }}")
        # Generic ECS attachment in C benefits from convenient component-specific
        # entry points whose return type is the actual component.
        for field in self.all_fields("CoreModule"):
            if field.type[0] != "ref":
                continue
            actual = self.named_type(field.type[1])
            if not actual.raw_handle:
                continue
            function = "neo_api_entity_add_" + ident(snake(field.name))
            if function in self.function_names:
                continue
            self.function_names.add(function)
            self.functions.extend([
                f"static inline {actual.name} {function}(NeoApiEntity entity) {{",
                f"    NeoValue args[] = {{entity.raw, neo_get(neo_global(\"core\"), {quoted(field.name)})}};",
                f"    return {actual.decode('neo_call(neo_get(neo_global("ecs"), "addComponent"), args, 2)')};",
                "}",
            ])
        return HEADER + "\n".join(self.definitions) + "\n\n" + "\n".join(self.functions) + VEC3 + FOOTER


VEC3 = """
/* Vector math. Angles are in degrees. */
static inline NeoApiVec3 neo_api_vec3(double x, double y, double z) { return (NeoApiVec3){x, y, z}; }
static inline NeoApiVec3 neo_api_vec3_add(NeoApiVec3 a, NeoApiVec3 b) { return neo_api_vec3(a.x + b.x, a.y + b.y, a.z + b.z); }
static inline NeoApiVec3 neo_api_vec3_sub(NeoApiVec3 a, NeoApiVec3 b) { return neo_api_vec3(a.x - b.x, a.y - b.y, a.z - b.z); }
static inline NeoApiVec3 neo_api_vec3_mul(NeoApiVec3 a, double factor) { return neo_api_vec3(a.x * factor, a.y * factor, a.z * factor); }
static inline double neo_api_vec3_dot(NeoApiVec3 a, NeoApiVec3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static inline NeoApiVec3 neo_api_vec3_cross(NeoApiVec3 a, NeoApiVec3 b) { return neo_api_vec3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x); }
static inline double neo_api_vec3_magnitude(NeoApiVec3 a) { return sqrt(neo_api_vec3_dot(a, a)); }
static inline NeoApiVec3 neo_api_vec3_unit(NeoApiVec3 a) { double length = neo_api_vec3_magnitude(a); return length == 0 ? a : neo_api_vec3(a.x / length, a.y / length, a.z / length); }
static inline NeoApiVec3 neo_api_vec3_lerp(NeoApiVec3 a, NeoApiVec3 goal, double alpha) { return neo_api_vec3_add(a, neo_api_vec3_mul(neo_api_vec3_sub(goal, a), alpha)); }
static inline double neo_api_vec3_distance_to(NeoApiVec3 a, NeoApiVec3 b) { return neo_api_vec3_magnitude(neo_api_vec3_sub(a, b)); }
static inline double neo_api_vec3_angle_to(NeoApiVec3 a, NeoApiVec3 b) { return atan2(neo_api_vec3_magnitude(neo_api_vec3_cross(a, b)), neo_api_vec3_dot(a, b)) * 57.29577951308232; }
"""

HEADER = """/* Generated C11 type-safe NeoLOVE engine API. Regenerate with tools/generate_apis.py.
 * Engine handles and borrowed strings follow the scope rules in neolove.h.
 * The raw ABI is reserved for genuinely dynamic values and custom extensions. */
#ifndef NEOLOVE_TYPED_C_API_H
#define NEOLOVE_TYPED_C_API_H

#include "neolove.h"
#include <math.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>

""" + api_ir.HIDE_MACROS + """

typedef struct NeoApiBytes { const uint8_t *data; size_t length; } NeoApiBytes;
static inline NeoValue neo_api_number_to_value(double value) { return neo_number(value); }
static inline double neo_api_number_from_value(NeoValue value) {
    if (value.tag != NEO_NUMBER && value.tag != NEO_INT) {
        neo_raise("expected numeric engine value");
        return 0.0;
    }
    return neo_to_number(value);
}
static inline NeoValue neo_api_boolean_to_value(bool value) { return neo_bool(value); }
static inline bool neo_api_boolean_from_value(NeoValue value) {
    if (value.tag != NEO_BOOL) {
        neo_raise("expected boolean engine value");
        return false;
    }
    return neo_to_bool(value) != 0;
}
static inline NeoValue neo_api_string_to_value(const char *value) { return value ? neo_string(value) : neo_nil(); }
static inline const char *neo_api_string_from_value(NeoValue value) { return neo_is_nil(value) ? NULL : neo_to_string(value); }
static inline NeoValue neo_api_bytes_to_value(NeoApiBytes value) { return neo_bytes(value.data, value.length); }
static inline NeoApiBytes neo_api_bytes_from_value(NeoValue value) {
    if (value.tag == NEO_OBJECT) value = neo_buffer_read(value);
    return (NeoApiBytes){neo_data(value), neo_len(value)};
}
"""

FOOTER = r"""

/* Custom script fields have no canonical schema; choose their C type explicitly. */
static inline double neo_api_component_field_number(NeoApiComponentInstance state, const char *name) {
    return neo_api_number_from_value(neo_get(state.raw, name));
}
static inline bool neo_api_component_set_field_number(NeoApiComponentInstance state, const char *name, double value) {
    return neo_set(state.raw, name, neo_number(value)) != 0;
}
static inline bool neo_api_component_field_boolean(NeoApiComponentInstance state, const char *name) {
    return neo_api_boolean_from_value(neo_get(state.raw, name));
}
static inline bool neo_api_component_set_field_boolean(NeoApiComponentInstance state, const char *name, bool value) {
    return neo_set(state.raw, name, neo_bool(value)) != 0;
}
static inline const char *neo_api_component_field_string(NeoApiComponentInstance state, const char *name) {
    return neo_api_string_from_value(neo_get(state.raw, name));
}
static inline bool neo_api_component_set_field_string(NeoApiComponentInstance state, const char *name, const char *value) {
    return neo_set(state.raw, name, neo_api_string_to_value(value)) != 0;
}
static inline void neo_api_define_number_field(const char *name, double value) {
    neo_module_field(name, neo_number(value));
}
static inline void neo_api_define_boolean_field(const char *name, bool value) {
    neo_module_field(name, neo_bool(value));
}
static inline void neo_api_define_string_field(const char *name, const char *value) {
    neo_module_field(name, neo_api_string_to_value(value));
}

/* A common typed export, callable from any NeoLOVE language. */
#define NEO_TYPED_NUMBER_BINARY(name)                                         \
    static double name##_typed(double, double);                               \
    static NeoValue name(const NeoValue *args, size_t count, void *user) {      \
        (void)user;                                                            \
        if (count < 2) { neo_raise("expected two numeric arguments"); return neo_nil(); } \
        return neo_number(name##_typed(neo_api_number_from_value(args[0]),      \
                                      neo_api_number_from_value(args[1])));    \
    }                                                                          \
    static double name##_typed(double left, double right)

/* Awake and destroy hooks have the same two typed arguments. */
#define NEO_TYPED_LIFECYCLE(name)                                             \
    static void name##_hook(NeoApiEntity, NeoApiComponentInstance);           \
    static NeoValue name(const NeoValue *args, size_t count, void *user) {     \
        (void)user;                                                           \
        if (count < 2) neo_raise("lifecycle hook expects entity and component"); \
        else name##_hook(neo_api_entity_from_value(args[0]),                   \
                        neo_api_component_instance_from_value(args[1]));      \
        return neo_nil();                                                     \
    }                                                                         \
    static void name##_hook(NeoApiEntity entity, NeoApiComponentInstance state)

/* Native component lifecycle hook with typed entity and component handles. */
#define NEO_TYPED_UPDATE(name)                                                \
    static void name##_frame(NeoApiEntity, NeoApiComponentInstance, double);  \
    static NeoValue name(const NeoValue *args, size_t count, void *user) {     \
        (void)user;                                                          \
        if (count < 3) neo_raise("update expects entity, component and dt");  \
        else name##_frame(neo_api_entity_from_value(args[0]),                 \
            neo_api_component_instance_from_value(args[1]),                   \
            neo_api_number_from_value(args[2]));                                          \
        return neo_nil();                                                     \
    }                                                                         \
    static void name##_frame(NeoApiEntity entity, NeoApiComponentInstance state, double dt)

""" + api_ir.RESTORE_MACROS + """

#endif
"""


def generate() -> None:
    OUT.write_text(CEmitter(api_ir.load_plain()).generate(), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    generate()
