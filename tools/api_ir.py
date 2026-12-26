"""Shared parser for the canonical Luau engine declarations.

Every typed language binding (Python stubs, C# wrappers, Rust and C++ SDK
wrappers) is generated from the same intermediate representation, so a field
added to `src/project_template/neolove_engine_api.d.luau` reaches every
language with the same name, type and documentation.

Type nodes are tuples:
    ("prim", name)                       number/string/boolean/any/nil/buffer/thread/unknown
    ("ref", name, [type args])           a named type
    ("lit", value)                       string literal (or true/false)
    ("opt", type)                        T?
    ("union", [types])
    ("inter", [types])
    ("table", fields, indexer, array)    fields = [Field]; indexer = (key, value) | None
    ("func", params, variadic, returns, generics)
                                         params = [(name | None, type)]; returns = [types]
                                         or ("pack", type) for `...T` returns
"""
from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "src/project_template/neolove_engine_api.d.luau"

# Function-typed fields that are callback slots assigned by user code rather
# than engine methods to call.
CALLBACK_SLOTS = {
    "awake", "update", "destroy", "onDestroy", "onStart", "onConnect", "onMessage",
    "onDisconnect", "lateUpdate", "fixedUpdate", "onCollision", "onTriggerEnter",
    "onTriggerExit", "onTriggerStay", "callback", "onComplete", "onUpdate",
}

# Engine globals that exist at runtime but are not part of the Luau declaration file.
EXTRA_GLOBALS = {"buffer", "server", "https", "cli"}


@dataclass
class Field:
    name: str
    type: tuple
    doc: str = ""


# Values that never change have getters only.
READ_ONLY = {"Pose", "PoseModule"}


@dataclass
class TypeDecl:
    name: str
    generics: list[str]
    type: tuple
    doc: str = ""


@dataclass
class GlobalDecl:
    name: str
    type: tuple
    doc: str = ""


@dataclass
class Api:
    types: dict[str, TypeDecl] = field(default_factory=dict)
    globals: list[GlobalDecl] = field(default_factory=list)

    def resolve(self, node: tuple, seen: frozenset = frozenset()) -> tuple:
        """Follow plain aliases (`type A = B`) to the underlying node."""
        while node[0] == "ref" and node[1] in self.types and node[1] not in seen:
            seen = seen | {node[1]}
            node = self.types[node[1]].type
        return node

    def string_literals(self, node: tuple) -> list[str] | None:
        """The members of a pure string-literal union (following aliases), else None."""
        node = self.resolve(node)
        if node[0] == "lit" and isinstance(node[1], str):
            return [node[1]]
        if node[0] == "union":
            values: list[str] = []
            for part in node[1]:
                sub = self.string_literals(part)
                if sub is None:
                    return None
                values += [v for v in sub if v not in values]
            return values
        return None

    def is_object(self, node: tuple) -> bool:
        """True for table-shaped types (engine objects / records)."""
        node = self.resolve(node)
        if node[0] == "table":
            return True
        if node[0] == "inter":
            return any(self.is_object(part) for part in node[1])
        return False

    def members(self, name: str) -> tuple[list[str], list[Field], bool]:
        """Bases (named object types) and own fields of an object type.

        Returns (bases, fields, has_indexer). Intersections of named types
        become bases; inline table parts become own fields.
        """
        node = self.types[name].type
        bases: list[str] = []
        fields: list[Field] = []
        indexer = False
        parts = node[1] if node[0] == "inter" else [node]
        for part in parts:
            if part[0] == "ref" and part[1] in self.types and self.is_object(part):
                bases.append(part[1])
            elif part[0] == "table":
                fields += part[1]
                indexer = indexer or part[2] is not None
        return bases, fields, indexer

    def all_fields(self, name: str, seen: frozenset = frozenset()) -> list[Field]:
        """Every field of an object type, bases first, later declarations winning."""
        if name in seen or name not in self.types:
            return []
        bases, own, _ = self.members(name)
        merged: dict[str, Field] = {}
        for base in bases:
            for f in self.all_fields(base, seen | {name}):
                merged[f.name] = f
        for f in own:
            merged[f.name] = f
        return list(merged.values())


# Names in the API that C and Windows headers may define as macros. The generated
# headers put these aside, and then back, so that they can declare them. On Windows
# `stdout` is an expression, so a member of that name can't be used where <stdio.h>
# is included; such members get a second name.
HEADER_MACROS = ("stdout", "stderr", "min", "max")
STDIO_MACROS = ("stdout", "stderr")
HIDE_MACROS = "\n".join(f'#pragma push_macro("{name}")\n#undef {name}' for name in HEADER_MACROS)
RESTORE_MACROS = "\n".join(f'#pragma pop_macro("{name}")' for name in reversed(HEADER_MACROS))


class Model:
    """Classification shared by the typed emitters.

    *Live* object types (entities, components, modules, handles) wrap engine
    references; *records* are plain data tables (no methods, no indexer) that
    are copied by value. Inline table types are given synthetic names.
    """
    skip_types = {"System"}

    def __init__(self, api: Api):
        self.api = api
        self.synthetic: dict[str, TypeDecl] = {}
        self.record_cache: dict[str, bool] = {}

    def decl(self, name: str) -> TypeDecl | None:
        return self.api.types.get(name) or self.synthetic.get(name)

    def members(self, name: str) -> tuple[list[str], list[Field], bool]:
        decl = self.decl(name)
        node = decl.type
        bases: list[str] = []
        fields: list[Field] = []
        indexer = False
        parts = node[1] if node[0] == "inter" else [node]
        for part in parts:
            if part[0] == "ref" and self.decl(part[1]) is not None and self.is_object_ref(part[1]):
                bases.append(part[1])
            elif part[0] == "table":
                fields += part[1]
                indexer = indexer or part[2] is not None
        return bases, fields, indexer

    def is_object_ref(self, name: str, seen: frozenset = frozenset()) -> bool:
        decl = self.decl(name)
        if decl is None or name in seen:
            return False
        node = decl.type
        if node[0] == "table":
            return node[3] is None and not (node[2] is not None and not node[1])
        if node[0] == "inter":
            return any(part[0] == "table" or (part[0] == "ref" and self.is_object_ref(part[1], seen | {name})) for part in node[1])
        if node[0] == "ref":
            return self.is_object_ref(node[1], seen | {name})
        return False

    def alias_target(self, name: str) -> str | None:
        decl = self.decl(name)
        if decl is not None and decl.type[0] == "ref" and self.is_object_ref(decl.type[1]):
            return decl.type[1]
        return None

    def all_fields(self, name: str, seen: frozenset = frozenset()) -> list[Field]:
        if name in seen or self.decl(name) is None:
            return []
        target = self.alias_target(name)
        if target:
            return self.all_fields(target, seen | {name})
        bases, own, _ = self.members(name)
        merged: dict[str, Field] = {}
        for base in bases:
            for f in self.all_fields(base, seen | {name}):
                merged[f.name] = f
        for f in own:
            merged[f.name] = f
        return list(merged.values())

    def is_record(self, name: str) -> bool:
        if name in self.record_cache:
            return self.record_cache[name]
        self.record_cache[name] = False  # recursion guard
        result = False
        if name not in self.skip_types and name not in self.module_types() and self.is_object_ref(name):
            target = self.alias_target(name)
            if target:
                result = self.is_record(target)
            else:
                bases, fields, indexer = self.members(name)
                if not indexer and (fields or bases):
                    result = all(
                        (f.type[1] if f.type[0] == "opt" else f.type)[0] != "func" for f in self.all_fields(name)
                    ) and all(self.is_record(b) for b in bases)
        self.record_cache[name] = result
        return result

    def module_types(self) -> set[str]:
        """Engine modules (types of globals, `...Module`) are live even without methods."""
        if not hasattr(self, "_module_types"):
            names = {n for n in self.api.types if n.endswith("Module")}
            for g in self.api.globals:
                node = g.type
                parts = node[1] if node[0] == "inter" else [node]
                names |= {p[1] for p in parts if p[0] == "ref"}
            self._module_types = names
        return self._module_types

    def synth(self, owner: str, field: str, node: tuple) -> str:
        base = pascal(owner.lstrip("_")) + pascal(field)
        name = base
        n = 2
        while name in self.api.types or (name in self.synthetic and self.synthetic[name].type != node):
            name = f"{base}{n}"
            n += 1
        self.synthetic[name] = TypeDecl(name, [], node, "")
        return name



TOKEN = re.compile(
    r"""(?P<comment>--[^\n]*)
      |(?P<ws>\s+)
      |(?P<string>"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')
      |(?P<number>-?\d+(?:\.\d+)?)
      |(?P<name>[A-Za-z_][A-Za-z0-9_]*)
      |(?P<punct>->|\.\.\.|[{}()\[\]<>,:?|&=.])""",
    re.X,
)


class Parser:
    def __init__(self, text: str):
        self.tokens: list[tuple[str, str, str]] = []  # (kind, value, preceding comment)
        comment: list[str] = []
        for match in TOKEN.finditer(text):
            kind = match.lastgroup
            value = match.group()
            if kind == "ws":
                if value.count("\n") > 1:
                    comment = []
                continue
            if kind == "comment":
                comment.append(value[2:].strip())
                continue
            self.tokens.append((kind, value, "\n".join(c for c in comment if c)))
            comment = []
        self.pos = 0

    def peek(self, offset: int = 0) -> str:
        index = self.pos + offset
        return self.tokens[index][1] if index < len(self.tokens) else ""

    def kind(self, offset: int = 0) -> str:
        index = self.pos + offset
        return self.tokens[index][0] if index < len(self.tokens) else ""

    def doc(self) -> str:
        return self.tokens[self.pos][2] if self.pos < len(self.tokens) else ""

    def take(self, expected: str | None = None) -> str:
        if self.pos >= len(self.tokens):
            raise SyntaxError(f"unexpected end, expected {expected}")
        value = self.tokens[self.pos][1]
        if expected is not None and value != expected:
            context = " ".join(t[1] for t in self.tokens[max(0, self.pos - 8): self.pos + 8])
            raise SyntaxError(f"expected {expected!r}, got {value!r} near: {context}")
        self.pos += 1
        return value

    def accept(self, value: str) -> bool:
        if self.peek() == value:
            self.pos += 1
            return True
        return False

    # ---- declarations ---------------------------------------------------------
    def parse(self) -> Api:
        api = Api()
        while self.pos < len(self.tokens):
            doc = self.doc()
            if self.peek() == "export" and self.peek(1) == "type":
                self.pos += 2
                name = self.take()
                generics = self.generic_names() if self.peek() == "<" else []
                self.take("=")
                api.types[name] = TypeDecl(name, generics, self.type(), doc)
            elif self.peek() == "declare":
                self.pos += 1
                if self.accept("function"):
                    name = self.take()
                    generics = self.generic_names() if self.peek() == "<" else []
                    params, variadic = self.params()
                    self.take(":")
                    returns = self.returns()
                    api.globals.append(GlobalDecl(name, ("func", params, variadic, returns, generics), doc))
                else:
                    name = self.take()
                    self.take(":")
                    api.globals.append(GlobalDecl(name, self.type(), doc))
            elif self.peek() == "return":
                self.pos += 2  # `return nil`
            else:
                raise SyntaxError(f"unexpected top-level token {self.peek()!r}")
        return api

    def generic_names(self) -> list[str]:
        self.take("<")
        names = []
        while not self.accept(">"):
            names.append(self.take())
            if self.accept("..."):
                pass
            self.accept(",")
        return names

    # ---- types ----------------------------------------------------------------
    def type(self) -> tuple:
        self.accept("|")
        parts = [self.intersection()]
        while self.accept("|"):
            parts.append(self.intersection())
        if len(parts) == 1:
            return parts[0]
        # `"a" | "b"?` means an optional union: hoist the `?` so every emitter
        # sees ("opt", ("union", ...)).
        if any(part[0] == "opt" for part in parts):
            inner = [part[1] if part[0] == "opt" else part for part in parts]
            inner = [part for part in inner if part != ("prim", "nil")]
            return ("opt", inner[0] if len(inner) == 1 else ("union", inner))
        if ("prim", "nil") in parts:
            inner = [part for part in parts if part != ("prim", "nil")]
            return ("opt", inner[0] if len(inner) == 1 else ("union", inner))
        return ("union", parts)

    def intersection(self) -> tuple:
        self.accept("&")
        parts = [self.postfix()]
        while self.accept("&"):
            parts.append(self.postfix())
        return parts[0] if len(parts) == 1 else ("inter", parts)

    def postfix(self) -> tuple:
        node = self.primary()
        while self.accept("?"):
            if node[0] != "opt":
                node = ("opt", node)
        return node

    def primary(self) -> tuple:
        token, kind = self.peek(), self.kind()
        if token == "{":
            return self.table()
        if token == "(" or token == "<":
            return self.paren_or_function()
        if kind == "string":
            self.pos += 1
            return ("lit", token[1:-1])
        if token in ("true", "false"):
            self.pos += 1
            return ("lit", token == "true")
        if token == "typeof":
            self.pos += 1
            self.take("(")
            if self.peek() == "setmetatable":
                # `typeof(setmetatable({} :: Fields, {} :: Operators))` gives the
                # fields. Emitters write the operators in their own way.
                for part in ("setmetatable", "(", "{", "}", ":", ":"):
                    self.take(part)
                fields = self.type()
                for part in (",", "{", "}", ":", ":"):
                    self.take(part)
                self.type()
                self.take(")")
                self.take(")")
                return fields
            depth = 1
            while depth:
                t = self.take()
                depth += {"(": 1, ")": -1}.get(t, 0)
            return ("prim", "any")
        if token == "...":
            self.pos += 1
            return ("pack", self.postfix())
        if kind == "name":
            self.pos += 1
            while self.accept("."):
                token = self.take()
            args: list[tuple] = []
            if self.peek() == "<":
                self.take("<")
                while not self.accept(">"):
                    args.append(self.type())
                    self.accept(",")
            if token in ("number", "string", "boolean", "any", "nil", "buffer", "thread", "unknown", "never"):
                return ("prim", token)
            return ("ref", token, args)
        raise SyntaxError(f"unexpected token {token!r} in type")

    def table(self) -> tuple:
        self.take("{")
        fields: list[Field] = []
        indexer = None
        array = None
        while not self.accept("}"):
            doc = self.doc()
            if self.peek() == "[":
                self.take("[")
                if self.kind() == "string":
                    key = self.take()[1:-1]
                    self.take("]")
                    self.take(":")
                    fields.append(Field(key, self.type(), doc))
                else:
                    key_type = self.type()
                    self.take("]")
                    self.take(":")
                    indexer = (key_type, self.type())
            elif self.kind() == "name" and self.peek(1) == ":":
                name = self.take()
                self.take(":")
                fields.append(Field(name, self.type(), doc))
            else:
                array = self.type()
            if not self.accept(","):
                self.accept(";")
        if array is not None and not fields and indexer is None:
            return ("table", [], ("number", array), array)
        return ("table", fields, indexer, None)

    def paren_or_function(self) -> tuple:
        generics = self.generic_names() if self.peek() == "<" else []
        start = self.pos
        params, variadic = self.params()
        if self.accept("->"):
            return ("func", params, variadic, self.returns(), generics)
        # Parenthesised type: re-parse as a plain type.
        self.pos = start
        self.take("(")
        node = self.type()
        self.take(")")
        return node

    def params(self) -> tuple[list[tuple], tuple | None]:
        self.take("(")
        params: list[tuple] = []
        variadic = None
        while not self.accept(")"):
            if self.accept("..."):
                variadic = self.type() if self.accept(":") else self.postfix() if self.peek() not in (")", ",") else ("prim", "any")
            elif self.kind() == "name" and self.peek(1) == ":":
                name = self.take()
                self.take(":")
                params.append((name, self.type()))
            else:
                params.append((None, self.type()))
            self.accept(",")
        return params, variadic

    def returns(self) -> list[tuple] | tuple:
        if self.peek() == "(":
            start = self.pos
            self.take("(")
            if self.accept(")"):
                if self.peek() == "->":  # `() -> X` as the return type
                    self.pos = start
                    return [self.type()]
                return []
            items = [self.type()]
            while self.accept(","):
                items.append(self.type())
            self.take(")")
            if self.peek() == "->":  # a function type returned
                self.pos = start
                return [self.type()]
            if len(items) == 1 and items[0][0] == "pack":
                return ("pack", items[0][1])
            if self.peek() in ("?", "|", "&"):
                self.pos = start
                return [self.type()]
            return items
        node = self.type()
        if node[0] == "pack":
            return ("pack", node[1])
        return [node]


def read_source(path: Path = SOURCE) -> str:
    """The declarations as the other languages see them.

    In Luau, attaching or finding a component gives back the type that was passed
    in, which takes a generic function. The generators write their language's own
    form of that, starting from the plain signature."""
    text = path.read_text(encoding="utf-8")
    # ComponentInstance repeats the fields of Component, which it inherits elsewhere.
    fields = re.search(r"export type Component = \{\n(.*?)\n\}", text, re.S)[1]
    kept = "\n".join(line for line in fields.split("\n") if "\tenabled:" not in line and "[string]" not in line)
    note = re.search(r"-- Has the fields of Component itself.*?(?=export type)", text, re.S)[0]
    flat = "export type ComponentInstance = {\n" + kept
    if flat not in text:
        raise ValueError("ComponentInstance needs the same fields as Component, in the same order")
    text = text.replace(note + flat, "export type ComponentInstance = Component & {")
    text = text.replace(
        "<T>(self: Entity, component: T) -> T & ComponentInstance,",
        "(self: Entity, component: Component) -> ComponentInstance,",
    )
    text = text.replace(
        "((self: Entity, component: string) -> ComponentInstance?)"
        " & (<T>(self: Entity, component: T) -> (T & ComponentInstance)?),",
        "(self: Entity, component: Component | string) -> ComponentInstance?,",
    )
    return text.replace(
        "((self: Entity, component: string?) -> { ComponentInstance })"
        " & (<T>(self: Entity, component: T) -> { T & ComponentInstance }),",
        "(self: Entity, component: (Component | string)?) -> { ComponentInstance },",
    )


def load(path: Path = SOURCE) -> Api:
    api = Parser(read_source(path)).parse()
    _inline_function_aliases(api)
    return api


def load_plain(path: Path = SOURCE) -> Api:
    """For languages with their own Vec3: the one that calculates is the same
    type, and its methods are written by hand for each language."""
    api = load(path)

    def plain(node):
        if isinstance(node, Field):
            return Field(node.name, plain(node.type), node.doc)
        if isinstance(node, tuple):
            if node[:2] == ("ref", "Vec3Value"):
                return ("ref", "Vec3", [])
            return tuple(plain(part) for part in node)
        if isinstance(node, list):
            return [plain(part) for part in node]
        return node

    del api.types["Vec3Value"]
    for decl in list(api.types.values()) + api.globals:
        decl.type = plain(decl.type)
    api.globals = [decl for decl in api.globals if decl.name != "Vec3"]
    return api


def _inline_function_aliases(api: Api) -> None:
    """Replace a field typed by a function alias (`onEnter: Trigger3DCallback?`)
    with the function type itself, so every generator sees a `func` node and
    can emit a typed callback instead of an untyped value."""

    def visit(node: tuple) -> None:
        if node[0] == "table":
            for item in node[1]:
                if not isinstance(item, Field):
                    continue
                optional = item.type[0] == "opt"
                inner = item.type[1] if optional else item.type
                if inner[0] == "ref":
                    target = api.resolve(inner)
                    if target[0] == "func":
                        item.type = ("opt", target) if optional else target
        elif node[0] in ("inter", "union"):
            for child in node[1]:
                visit(child)

    for decl in api.types.values():
        if decl.type[0] != "func":
            visit(decl.type)


# ---- naming helpers ---------------------------------------------------------------
def words(name: str) -> list[str]:
    """Split camelCase, PascalCase, snake_case and digits-with-letters into words."""
    name = name.replace("-", "_")
    out: list[str] = []
    for chunk in name.split("_"):
        parts = re.findall(r"[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|\d+", chunk)
        merged: list[str] = []
        for part in parts:
            # Keep "3D", "2D", "16F" together.
            if merged and merged[-1].isdigit() and len(part) == 1:
                merged[-1] += part
            else:
                merged.append(part)
        out += merged
    return [w for w in out if w]


def pascal(name: str) -> str:
    parts = words(name)
    result = "".join(p.upper() if p[:1].isdigit() else p[:1].upper() + p[1:] for p in parts) or name
    return ("_" + result) if result[:1].isdigit() else result


def snake(name: str) -> str:
    parts: list[str] = []
    for part in words(name):
        # Keep plain digit runs on the preceding word: Color4 -> color4, Vec2 -> vec2.
        if parts and part.isdigit():
            parts[-1] += part
        else:
            parts.append(part)
    result = "_".join(p.lower() for p in parts) or name.lower()
    return ("_" + result) if result[:1].isdigit() else result


def is_callback_slot(name: str, node: tuple) -> bool:
    """A function-typed field that user code assigns (an event handler) rather
    than an engine method to call. Event handlers are the names listed in
    CALLBACK_SLOTS plus every `onXxx` field that does not take `self`; an `onXxx`
    taking `self` (such as `onAny(self, callback)`) is a registration method."""
    inner = node[1] if node[0] == "opt" else node
    if inner[0] != "func":
        return False
    if name in CALLBACK_SLOTS:
        # `forms.destroy(control)` is called by user code. A lifecycle hook
        # receives the entity, never a name.
        first = inner[1][0] if inner[1] else None
        return not (name == "destroy" and first and first[0] == "control")
    if not re.fullmatch(r"on[A-Z]\w*", name):
        return False
    params = inner[1]
    return not (params and params[0][0] == "self")


def method_params(node: tuple) -> tuple[list[tuple], bool]:
    """Parameters without an explicit `self`, and whether one was present."""
    params = node[1]
    if params and params[0][0] == "self":
        return params[1:], True
    return params, False


if __name__ == "__main__":
    api = load()
    print(f"{len(api.types)} types, {len(api.globals)} globals")
