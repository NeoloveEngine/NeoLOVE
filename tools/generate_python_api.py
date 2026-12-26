#!/usr/bin/env python3
"""Generate fully typed Python stubs (`neolove.pyi`) from the canonical Luau API.

Engine objects become classes with typed attributes and methods, string-literal
unions become `Literal[...]`, optional values `X | None`, engine sequences
`EngineSequence[T]`, multiple results tuples, and callbacks `Callable`. Plain
data records (option tables) also get a `...Dict` TypedDict so dictionaries can
be passed wherever the engine accepts that record.
"""
from __future__ import annotations

import keyword
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_ir  # noqa: E402
from api_ir import Api, is_callback_slot, method_params  # noqa: E402

OUT = api_ir.ROOT / "src/project_template/neolove.pyi"
COMPONENT_QUERIES = {"getComponent", "getComponents", "getComponentInChildren", "getComponentsInChildren"}
RESERVED = set(keyword.kwlist) | {"self"}


# What the type checker sees of the operators; the engine calls `add`, `mul`, ...
OPERATORS = {
    "Vec3": [
        "    def __new__(cls, x: float = 0, y: float = 0, z: float = 0, /) -> Vec3Value: ...",
    ],
    "Vec3Value": [
        "    def __add__(self, other: Vec3 | Vec3Dict, /) -> Vec3Value: ...",
        "    def __sub__(self, other: Vec3 | Vec3Dict, /) -> Vec3Value: ...",
        "    def __mul__(self, factor: float, /) -> Vec3Value: ...",
        "    def __rmul__(self, factor: float, /) -> Vec3Value: ...",
        "    def __truediv__(self, divisor: float, /) -> Vec3Value: ...",
        "    def __neg__(self) -> Vec3Value: ...",
    ],
    "Pose": [
        "    @overload",
        "    def __mul__(self, other: Pose, /) -> Pose: ...",
        "    @overload",
        "    def __mul__(self, other: Vec3 | Vec3Dict, /) -> Vec3Value: ...",
        "    def __add__(self, movement: Vec3 | Vec3Dict, /) -> Pose: ...",
        "    def __sub__(self, movement: Vec3 | Vec3Dict, /) -> Pose: ...",
    ],
}


class PythonEmitter:
    def __init__(self, api: Api):
        self.api = api
        self.generic_scope: dict[str, str] = {}

    def is_record(self, name: str) -> bool:
        """A plain-data table type: no methods, no indexer, no bases with methods."""
        decl = self.api.types.get(name)
        if decl is None or not self.api.is_object(("ref", name, [])):
            return False
        bases, fields, indexer = self.api.members(name)
        if indexer and not fields:
            return False
        for f in self.api.all_fields(name):
            inner = f.type[1] if f.type[0] == "opt" else f.type
            if inner[0] == "func":
                return False
        return all(self.is_record(base) for base in bases)

    def function_generics(self) -> set[str]:
        found: set[str] = set()

        def walk(node):
            if isinstance(node, tuple) and node and node[0] == "func":
                found.update(node[4])
            if isinstance(node, (tuple, list)):
                for item in node:
                    if isinstance(item, (tuple, list)):
                        walk(item)
                    elif isinstance(item, api_ir.Field):
                        walk(item.type)

        for decl in self.api.types.values():
            walk(decl.type)
        for g in self.api.globals:
            walk(g.type)
        return found

    def has_indexer(self, name: str, seen: frozenset = frozenset()) -> bool:
        """Open tables (`[string]: any`) also accept plain dictionaries."""
        if name in seen or name not in self.api.types or not self.api.is_object(("ref", name, [])):
            return False
        node = self.api.types[name].type
        if node[0] == "ref":
            return self.has_indexer(node[1], seen | {name})
        bases, _, indexer = self.api.members(name)
        return indexer or any(self.has_indexer(base, seen | {name}) for base in bases)

    def ty(self, node: tuple, param: bool = False) -> str:
        kind = node[0]
        if kind == "prim":
            return {"number": "float", "string": "str", "boolean": "bool", "any": "Any", "nil": "None",
                    "buffer": "EngineBuffer | bytes | bytearray" if param else "EngineBuffer",
                    "thread": "Any", "unknown": "object", "never": "NoReturn"}[node[1]]
        if kind == "lit":
            return f"Literal[{node[1]!r}]" if isinstance(node[1], str) else f"Literal[{node[1]}]"
        if kind == "ref":
            name = node[1]
            if name in self.generic_scope:
                return self.generic_scope[name]
            if name not in self.api.types:
                return "Any"
            text = name
            if node[2] and self.api.types[name].generics:
                text += "[" + ", ".join(self.ty(arg) for arg in node[2]) + "]"
            if param and self.is_record(name):
                text += f" | {name}Dict"
            elif param and self.has_indexer(name):
                text += " | Mapping[str, Any]"
            return text
        if kind == "opt":
            return f"{self.ty(node[1], param)} | None"
        if kind == "union":
            literals = self.api.string_literals(node)
            if literals is not None and all(part[0] in ("lit", "ref") for part in node[1]) and any(part[0] == "lit" for part in node[1]):
                return "Literal[" + ", ".join(repr(v) for v in literals) + "]"
            parts: list[str] = []
            for part in node[1]:
                text = self.ty(part, param)
                if text not in parts:
                    parts.append(text)
            return " | ".join(parts)
        if kind == "inter":
            named = [part for part in node[1] if part[0] == "ref"]
            return self.ty(named[0], param) if named else "Any"
        if kind == "table":
            if node[3] is not None:
                inner = self.ty(node[3], param)
                return f"Iterable[{inner}]" if param else f"EngineSequence[{inner}]"
            if node[2] is not None and not node[1]:
                key = "int" if node[2][0] == ("prim", "number") else "str"
                value = self.ty(node[2][1], param)
                return f"Mapping[{key}, {value}]" if param else f"EngineTable[{key}, {value}]"
            return "Mapping[str, Any]" if param else "Any"
        if kind == "func":
            params, _ = method_params(node)
            if node[2] is not None:
                args = "..."
            else:
                args = "[" + ", ".join(self.ty(t) for _, t in params) + "]"
            # The engine ignores what a callback without results returns.
            return f"Callable[{args}, {self.returns(node[3], callback=True) if node[3] else 'object'}]"
        if kind == "pack":
            return "Any"
        return "Any"

    def returns(self, returns, callback: bool = False) -> str:
        if isinstance(returns, tuple):  # ("pack", T)
            return "Any"
        if not returns:
            return "None"
        if len(returns) == 1:
            return self.ty(returns[0])
        return "tuple[" + ", ".join(self.ty(r) for r in returns) + "]"

    def signature(self, node: tuple, owner_self: bool) -> str:
        params, _ = method_params(node)
        previous = dict(self.generic_scope)
        self.generic_scope.update({g: f"_G{g}" for g in node[4]})
        out = ["self"] if owner_self else []
        # Trailing optional parameters may be omitted.
        optional_from = len(params)
        for index in range(len(params) - 1, -1, -1):
            if params[index][1][0] != "opt":
                break
            optional_from = index
        for index, (name, typ) in enumerate(params):
            pname = name or f"arg{index}"
            if pname in RESERVED:
                pname += "_"
            default = " = ..." if index >= optional_from else ""
            out.append(f"{pname}: {self.ty(typ, param=True)}{default}")
        if params:
            out.append("/")
        if node[2] is not None:
            out.append(f"*args: {self.ty(node[2], param=True) if node[2][0] != 'pack' else 'Any'}")
        result = f"({', '.join(out)}) -> {self.returns(node[3])}"
        self.generic_scope = previous
        return result

    def doc(self, text: str, indent: str) -> list[str]:
        if not text:
            return []
        text = text.replace("\\", "\\\\").replace('"', "'")
        lines = text.splitlines()
        if len(lines) == 1:
            return [f'{indent}"""{lines[0]}"""']
        return [f'{indent}"""{lines[0]}'] + [f"{indent}{line}" for line in lines[1:]] + [f'{indent}"""']

    def object_class(self, name: str) -> list[str]:
        decl = self.api.types[name]
        bases, fields, indexer = self.api.members(name)
        self.generic_scope = {g: f"_T{g}" for g in decl.generics}
        base_list = list(bases)
        if decl.generics:
            base_list.append("Generic[" + ", ".join(f"_T{g}" for g in decl.generics) + "]")
        if name == "Vec3Value":
            base_list.append("Vec3")
        lines = [f"class {name}({', '.join(base_list)}):" if base_list else f"class {name}:"]
        lines += self.doc(decl.doc, "    ")
        body: list[str] = []
        inherited = {f.name: f.type for base in bases for f in self.api.all_fields(base)}
        for f in fields:
            if not f.name.isidentifier() or f.name in RESERVED:
                continue
            node = f.type
            # Specialised components narrow inherited fields (name: string? ->
            # string). Stubs describe the engine, so allow the narrowing.
            ignore = "  # type: ignore[override]" if f.name in inherited and inherited[f.name] != node else ""
            inner = node[1] if node[0] == "opt" else node
            if inner[0] == "func" and not is_callback_slot(f.name, node):
                if name == "Entity" and f.name in ("addComponent", "AddComponent"):
                    # Engine components return their own type; a @component
                    # class or a behaviour table returns its live state.
                    body.append("    @overload")
                    body.append("    def " + f.name + "(self, component: _C, /) -> _C: ...")
                    body.append("    @overload")
                    body.append("    def " + f.name + "(self, component: type | Mapping[str, Any], /) -> ComponentInstance: ...")
                    body.append("    def " + f.name + "(self, component: Any, /) -> Any:")
                    body += self.doc(f.doc or "Attach a component and return its live instance.", "        ")
                    body.append("        ...")
                    continue
                query = f.name[0].lower() + f.name[1:]
                if name == "Entity" and query in COMPONENT_QUERIES:
                    # Looking up an engine component returns its own type.
                    many = query.startswith("getComponents")
                    found = "EngineSequence[{}]" if many else "{} | None"
                    default = " | None = None" if many else ""
                    general = "Component | Mapping[str, Any] | type | str"
                    body.append("    @overload")
                    body.append(f"    def {f.name}(self, component: _C, /) -> {found.format('_C')}: ...")
                    body.append("    @overload")
                    body.append(f"    def {f.name}(self, component: {general}{default}, /) -> {found.format('ComponentInstance')}: ...")
                    body.append(f"    def {f.name}(self, component: Any{' = None' if many else ''}, /) -> Any:")
                    body += self.doc(f.doc, "        ")
                    body.append("        ...")
                    continue
                body.append(f"    def {f.name}{self.signature(inner, owner_self=True)}:{ignore}")
                body += self.doc(f.doc, "        ")
                body.append("        ...")
            else:
                body.append(f"    {f.name}: {self.ty(node)}{ignore}")
                body += self.doc(f.doc, "    ")
        body += OPERATORS.get(name, [])
        if name == "Pose":
            for f in self.api.members("PoseModule")[1]:
                if f.type[0] == "func":
                    body += ["    @staticmethod", f"    def {f.name}{self.signature(f.type, owner_self=False)}:"]
                    body += self.doc(f.doc, "        ") + ["        ..."]
                else:
                    body.append(f"    {f.name}: ClassVar[{self.ty(f.type)}]")
                    body += self.doc(f.doc, "    ")
        if indexer:
            body.append("    def __getattr__(self, name: str) -> Any: ...")
            body.append("    def __setattr__(self, name: str, value: Any) -> None: ...")
        if not body and not decl.doc:
            body.append("    ...")
        self.generic_scope = {}
        return lines + body

    def record_dict(self, name: str) -> list[str]:
        entries = []
        for f in self.api.all_fields(name):
            node = f.type[1] if f.type[0] == "opt" else f.type
            entries.append(f"    {f.name!r}: {self.ty(node, param=True)},")
        return [f"{name}Dict = TypedDict({name + 'Dict'!r}, {{"] + entries + ["}, total=False)"]

    def emit(self) -> str:
        api = self.api
        out = [
            '"""NeoLOVE engine API for Python. See docs/programming-languages.md.',
            "",
            "Generated by tools/generate_python_api.py from the canonical Luau declarations.",
            "Every engine object is typed; editors and type checkers (Pylance, pyright, mypy)",
            "complete members and check arguments. Engine sequences keep one-based indices.",
            '"""',
            "from typing import Any, Callable, ClassVar, Generic, Iterable, Iterator, Literal, Mapping, NoReturn, Protocol, Sequence, TypeAlias, TypedDict, TypeVar, overload",
            "",
            '_T = TypeVar("_T")',
            '_T_co = TypeVar("_T_co", covariant=True)',
            '_K = TypeVar("_K")',
            '_K_contra = TypeVar("_K_contra", contravariant=True)',
            '_V = TypeVar("_V")',
            '_C = TypeVar("_C", bound="ComponentInstance")',
            '_Cls = TypeVar("_Cls", bound=type)',
        ]
        generics = sorted({g for decl in api.types.values() for g in decl.generics})
        out += [f'_T{g} = TypeVar("_T{g}")' for g in generics]
        out += [f'_G{g} = TypeVar("_G{g}")' for g in sorted(self.function_generics())]
        out += [
            "",
            "class EngineSequence(Protocol[_T_co]):",
            '    """A live engine list. Iterate it, or index from 1 like the engine does."""',
            "    def __iter__(self) -> Iterator[_T_co]: ...",
            "    def __len__(self) -> int: ...",
            "    def __getitem__(self, index: int, /) -> _T_co: ...",
            "",
            "class EngineTable(Protocol[_K_contra, _V]):",
            '    """A live engine table keyed by strings or numbers."""',
            "    def __getitem__(self, key: _K_contra, /) -> _V: ...",
            "    def __setitem__(self, key: _K_contra, value: _V, /) -> None: ...",
            "    def __iter__(self) -> Iterator[_V]: ...",
            "    def __len__(self) -> int: ...",
            "",
            "class EngineBuffer(Protocol):",
            '    """An engine buffer; `bytes(buffer)` copies its contents."""',
            "    def __bytes__(self) -> bytes: ...",
            "    def __len__(self) -> int: ...",
            "",
            "def component(cls: _Cls) -> _Cls:",
            '    """Register a class as a component behaviour (fields become inspector defaults)."""',
            "    ...",
            "def read_fields(objects: Iterable[Any], fields: Iterable[str]) -> list[list[Any]]: ...",
            "def write_fields(objects: Iterable[Any], fields: Iterable[str], rows: Iterable[Sequence[Any]]) -> None: ...",
            "def call_many(function: Callable[..., Any], rows: Iterable[Sequence[Any]]) -> None: ...",
            "def invoke_many(receiver: Any, name: str, rows: Iterable[Sequence[Any]]) -> None: ...",
            "def requirePython(path: str) -> Any: ...",
            "",
        ]
        for name, decl in api.types.items():
            node = decl.type
            self.generic_scope = {g: f"_T{g}" for g in decl.generics}
            if name == "PoseModule":
                continue
            if api.is_object(("ref", name, [])) and not (node[0] == "ref"):
                out += self.object_class(name)
                if self.is_record(name):
                    out += self.record_dict(name)
            elif node[0] == "ref" and api.is_object(node):
                target = node[1]
                out.append(f"class {name}({target}):")
                out += self.doc(decl.doc, "    ") or ["    ..."]
                if self.is_record(target):
                    out.append(f"{name}Dict = {target}Dict")
            else:
                out.append(f"{name}: TypeAlias = {self.ty(node)}")
                out += self.doc(decl.doc, "")
            out.append("")
        self.generic_scope = {}
        for g in api.globals:
            node = g.type
            name = "async_" if g.name == "async" else g.name
            if name in ("Vec3", "Pose"):  # Their classes say how to make them.
                continue
            if node[0] == "func":
                out.append(f"def {name}{self.signature(node, owner_self=False)}:")
                out += self.doc(g.doc, "    ")
                out.append("    ...")
            elif node[0] == "inter" or node[0] == "table":
                cls = f"_{api_ir.pascal(name)}Global"
                synthetic = api_ir.TypeDecl(cls, [], node, g.doc)
                api.types[cls] = synthetic
                out += self.object_class(cls)
                out.append(f"{name}: {cls}")
            elif name == "IComponent":
                # Any, so `controller: CharacterController3D = Inspector(IComponent)`
                # type-checks: the editor fills in whichever component was picked.
                out.append(f"{name}: Any")
                out += self.doc(g.doc, "")
            else:
                out.append(f"{name}: {self.ty(node)}")
                out += self.doc(g.doc, "")
        out += [
            "",
            "# Desktop worker additions and restricted server-script globals.",
            "server: Any",
            "https: HttpModule",
            "cli: CommandsModule",
            "buffer: Any",
            "",
        ]
        return "\n".join(out)


def generate() -> str:
    text = PythonEmitter(api_ir.load()).emit()
    # Only mouse events pass a position, and Python insists on the right number of arguments.
    handler = "event: FormsEvent, callback: Callable[[str, float, float], object], /) -> None:"
    if handler not in text:
        raise ValueError("forms.on changed; update its callback here")
    text = text.replace(handler, handler.replace("Callable[[str, float, float], object]",
                                                 "Callable[[str], object] | Callable[[str, float, float], object]"))
    OUT.write_text(text, encoding="utf-8", newline="\n")
    return text


if __name__ == "__main__":
    generate()
