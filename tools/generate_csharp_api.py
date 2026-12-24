#!/usr/bin/env python3
"""Generate the typed C# engine API (`Engine.cs`) from the canonical Luau declarations.

* Live engine objects (entities, components, modules, asset handles) become
  `EngineObject` subclasses with PascalCase properties and methods.
* Plain data records (Color4Value, Vec3, option tables, hit results) become
  plain C# classes implementing `IEngineRecord`: construct them with `new`,
  they are copied to and from the engine like Unity's value types.
* String-literal unions become `static class` constant sets.
* Union-typed parameters become overloads; callbacks become `Action`/`Func`.
* The previous lowercase `dynamic` members on `GameContext`/`Engine` remain
  for existing scripts; the typed members use PascalCase (`game.Ecs`).
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_ir  # noqa: E402
from api_ir import Api, Field, TypeDecl, is_callback_slot, method_params, pascal  # noqa: E402

OUT = api_ir.ROOT / "src/project_template/Engine.cs"

KEYWORDS = set("""abstract as base bool break byte case catch char checked class const continue decimal
default delegate do double else enum event explicit extern false finally fixed float for foreach goto if
implicit in int interface internal is lock long namespace new null object operator out override params
private protected public readonly ref return sbyte sealed short sizeof stackalloc static string struct
switch this throw true try typeof uint ulong unchecked unsafe ushort using virtual void volatile while""".split())

# Luau type names that clash with hand-written C# types.
RENAMES = {"Component": "ComponentType", "System": "GameSystem", "Connection": "Connection"}
# Hand-written in Bridge.cs; never generated.
SKIP_TYPES = {"System"}
# Members of EngineObject / object that generated members must not hide.
RESERVED_MEMBERS = {"Handle", "Get", "Set", "Invoke", "Call", "CallVoid", "Equals", "GetHashCode",
                    "ToString", "GetType", "MemberwiseClone", "Finalize", "Item"}
# Members written by hand (see Bridge.cs) for the given type.
MANUAL_MEMBERS = {"Entity": {"addComponent", "AddComponent"}}
EXTRA_DYNAMIC = ["buffer", "server", "https", "cli", "requireCSharp", "print"]


def xml(text: str) -> str:
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def ident(name: str) -> str:
    name = re.sub(r"\W", "_", name)
    if name[:1].isdigit():
        name = "_" + name
    return "@" + name if name in KEYWORDS else name


VEC3 = """    /// <summary>How long it is.</summary>
    public double Magnitude => Math.Sqrt(X * X + Y * Y + Z * Z);
    /// <summary>The same direction with length 1.</summary>
    public Vec3 Unit { get { double length = Magnitude; return length == 0 ? new Vec3() : this / length; } }
    public static Vec3 operator +(Vec3 a, Vec3 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);
    public static Vec3 operator -(Vec3 a, Vec3 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
    public static Vec3 operator -(Vec3 a) => new(-a.X, -a.Y, -a.Z);
    public static Vec3 operator *(Vec3 a, double factor) => new(a.X * factor, a.Y * factor, a.Z * factor);
    public static Vec3 operator *(double factor, Vec3 a) => a * factor;
    public static Vec3 operator /(Vec3 a, double divisor) => new(a.X / divisor, a.Y / divisor, a.Z / divisor);
    /// <summary>1 for unit vectors that point the same way, 0 at a right angle, -1 for opposites.</summary>
    public double Dot(Vec3 other) => X * other.X + Y * other.Y + Z * other.Z;
    /// <summary>A direction at a right angle to both.</summary>
    public Vec3 Cross(Vec3 other) => new(Y * other.Z - Z * other.Y, Z * other.X - X * other.Z, X * other.Y - Y * other.X);
    /// <summary>From here (0) to the goal (1).</summary>
    public Vec3 Lerp(Vec3 goal, double alpha) => this + (goal - this) * alpha;
    public double DistanceTo(Vec3 other) => (this - other).Magnitude;
    /// <summary>In degrees.</summary>
    public double AngleTo(Vec3 other) => Math.Atan2(Cross(other).Magnitude, Dot(other)) * 180 / Math.PI;
    public override string ToString() => FormattableString.Invariant($"{X:g6}, {Y:g6}, {Z:g6}");"""

POSE = """    static PoseModule Module => Engine.ReadGlobal<PoseModule>("Pose");
    /// <summary>At the origin, not turned.</summary>
    public static Pose Identity => Module.Identity;
    public static Pose New(double x = 0, double y = 0, double z = 0) => Module.New(x, y, z);
    /// <summary>A place, and a rotation in degrees.</summary>
    public static Pose At(Vec3 position, Vec3 rotation = null) => Module.At(position, rotation);
    /// <summary>Degrees, like an entity's rotation_x, rotation_y and rotation_z.</summary>
    public static Pose FromRotation(double x, double y, double z) => Module.FromRotation(x, y, z);
    public static Pose FromAxisAngle(Vec3 axis, double degrees) => Module.FromAxisAngle(axis, degrees);
    /// <summary>At one place, facing another.</summary>
    public static Pose LookAt(Vec3 from, Vec3 target, Vec3 up = null) => Module.LookAt(from, target, up);
    /// <summary>At a place, facing a direction.</summary>
    public static Pose LookAlong(Vec3 from, Vec3 direction, Vec3 up = null) => Module.LookAlong(from, direction, up);
    public static Pose operator *(Pose a, Pose b) => a.Mul(b);
    public static Vec3 operator *(Pose pose, Vec3 point) => pose.PointToWorld(point);
    public static Pose operator +(Pose pose, Vec3 movement) => pose.MoveBy(movement);
    public static Pose operator -(Pose pose, Vec3 movement) => pose.MoveBy(-movement);"""


class CSharpEmitter(api_ir.Model):
    def __init__(self, api: Api):
        super().__init__(api)
        self.generic_scope: dict[str, str] = {}

    def class_name(self, name: str) -> str:
        return RENAMES.get(name, name)

    # ---- types ---------------------------------------------------------------------
    def cs(self, node: tuple, mode: str, owner: str = "", field: str = "") -> str:
        """mode: 'ret' (results/properties), 'param', 'cb' (callback parameter)."""
        kind = node[0]
        if kind == "prim":
            name = node[1]
            if name == "number":
                return "double"
            if name == "string":
                return "string"
            if name == "boolean":
                return "bool"
            if name == "nil":
                return "void" if mode == "ret" else "object"
            if name == "buffer":
                return "byte[]"
            return "object" if mode == "param" else "dynamic"
        if kind == "lit":
            return "string" if isinstance(node[1], str) else "bool"
        if kind == "pack":
            return "object" if mode == "param" else "dynamic"
        if kind == "ref":
            name = node[1]
            if name in self.generic_scope:
                return self.generic_scope[name]
            decl = self.decl(name)
            if decl is None:
                return "object" if mode == "param" else "dynamic"
            if name == "System":
                return "GameSystem"
            if self.is_object_ref(name):
                cls = self.class_name(name)
                if decl.generics:
                    args = [self.cs(a, "ret", owner, field) for a in node[2]]
                    args += ["object"] * (len(decl.generics) - len(args))
                    cls += "<" + ", ".join("object" if a == "dynamic" else a for a in args) + ">"
                return cls
            saved = self.generic_scope
            self.generic_scope = {}
            result = self.cs(decl.type, mode, name, "")
            self.generic_scope = saved
            return result
        if kind == "opt":
            inner = self.cs(node[1], mode, owner, field)
            if inner in ("double", "bool", "long", "int"):
                return inner + "?"
            return inner
        if kind == "union":
            if self.api.string_literals(node) is not None:
                return "string"
            types = {self.cs(part, mode, owner, field) for part in node[1]}
            if len(types) == 1:
                return types.pop()
            return "object" if mode == "param" else "dynamic"
        if kind == "inter":
            for part in node[1]:
                if part[0] == "ref":
                    return self.cs(part, mode, owner, field)
            return "object" if mode == "param" else "dynamic"
        if kind == "table":
            if node[3] is not None:
                inner = self.cs(node[3], "ret", owner, field)
                return (inner if inner != "dynamic" else "object") + "[]"
            if node[2] is not None and not node[1]:
                return "object" if mode == "param" else "EngineValue"
            if not node[1]:
                return "object" if mode == "param" else "EngineValue"
            return self.synth(owner or "Anonymous", field or "Table", node)
        if kind == "func":
            if mode in ("param", "cb"):
                return self.delegate(node)
            return "EngineValue"
        return "dynamic"

    def delegate(self, node: tuple) -> str:
        params = node[1]
        if node[2] is not None or len(params) > 15:
            return "Delegate"
        saved = dict(self.generic_scope)
        self.generic_scope.update({g: "object" for g in node[4]})
        args = [self.cs(t, "cb") for _, t in params]
        args = ["dynamic" if a == "object" else a for a in args]
        returns = node[3]
        if isinstance(returns, tuple):
            ret = "object"
        elif not returns:
            ret = None
        elif len(returns) == 1:
            ret = self.cs(returns[0], "ret")
            ret = None if ret == "void" else ret
        else:
            ret = "(" + ", ".join(self.cs(r, "ret") for r in returns) + ")"
        self.generic_scope = saved
        if ret is None:
            return "Action" + (f"<{', '.join(args)}>" if args else "")
        return f"Func<{', '.join(args + [ret])}>"

    def returns(self, returns) -> str:
        if isinstance(returns, tuple):
            return "dynamic"
        if not returns:
            return "void"
        if len(returns) == 1:
            return self.cs(returns[0], "ret")
        items = [self.cs(r, "ret") for r in returns]
        return "(" + ", ".join("object" if i == "dynamic" else i for i in items) + ")"

    # ---- emission helpers ------------------------------------------------------------
    def summary(self, doc: str, indent: str) -> list[str]:
        if not doc:
            return []
        lines = [xml(line) for line in doc.splitlines()]
        if len(lines) == 1:
            return [f"{indent}/// <summary>{lines[0]}</summary>"]
        return [f"{indent}/// <summary>"] + [f"{indent}/// {line}" for line in lines] + [f"{indent}/// </summary>"]

    def parameter_sets(self, params: list[tuple]) -> list[list[tuple[str, str, bool]]]:
        """C# parameter lists (name, type, optional) with non-optional unions expanded."""
        optional_from = len(params)
        for index in range(len(params) - 1, -1, -1):
            if params[index][1][0] != "opt":
                break
            optional_from = index
        sets: list[list[tuple[str, str, bool]]] = [[]]
        used: set[str] = set()
        for index, (name, typ) in enumerate(params):
            pname = ident(name or f"arg{index}")
            while pname in used:
                pname += "_"
            used.add(pname)
            optional = index >= optional_from
            choices = [self.cs(typ, "param")]
            if typ[0] == "union" and self.api.string_literals(typ) is None and not optional:
                expanded: list[str] = []
                for part in typ[1]:
                    t = self.cs(part, "param")
                    if t not in expanded:
                        expanded.append(t)
                if 1 < len(expanded) <= 4 and "object" not in expanded and len(sets) * len(expanded) <= 4:
                    choices = expanded
            if optional:
                choices = [c + "?" if c in ("double", "bool") else c for c in choices]
            sets = [s + [(pname, c, optional)] for s in sets for c in choices]
        return sets

    def method(self, engine_name: str, cs_name: str, node: tuple, doc: str, static: bool, modifiers: str = "") -> list[str]:
        params, _ = method_params(node)
        saved = dict(self.generic_scope)
        generics = [g for g in node[4] if g not in self.generic_scope]
        self.generic_scope.update({g: g for g in generics})
        ret = self.returns(node[3])
        generic_text = f"<{', '.join(generics)}>" if generics else ""
        out: list[str] = []
        seen: set[str] = set()
        for pset in self.parameter_sets(params):
            signature = [f"{t} {n}" + (" = null" if opt else "") for n, t, opt in pset]
            variadic = node[2] is not None
            if variadic:
                signature.append("params object[] rest")
            key = ",".join(t for _, t, _ in pset)
            if key in seen:
                continue
            seen.add(key)
            args = [n for n, _, _ in pset]
            call_args = ", ".join([f'"{engine_name}"'] + args)
            if variadic:
                call_args = f'"{engine_name}", Engine.Concat(new object[] {{ {", ".join(args)} }}, rest)'
            target = "Global" if static else "Call"
            if static:
                body = (f'Engine.CallGlobal<{ret}>({call_args})' if ret != "void" else f'Engine.CallGlobalVoid({call_args})')
            else:
                body = (f"Call<{ret}>({call_args})" if ret != "void" else f"CallVoid({call_args})")
            del target
            out += self.summary(doc, "    ")
            out.append(f"    public {modifiers}{ret} {cs_name}{generic_text}({', '.join(signature)}) => {body};")
        self.generic_scope = saved
        return out

    # ---- classes ----------------------------------------------------------------------
    def emitted_members(self, name: str, seen: frozenset = frozenset()) -> dict[str, str]:
        """PascalCase member name -> signature key for a live class and its bases."""
        if name in seen or self.decl(name) is None:
            return {}
        result: dict[str, str] = {}
        bases, _, _ = self.members(name)
        for base in bases:
            if not self.is_record(base):
                result.update(self.emitted_members(base, seen | {name}))
        result.update(self.own_member_keys(name))
        return result

    def own_member_keys(self, name: str) -> dict[str, str]:
        keys: dict[str, str] = {}
        for cs_name, key, _ in self.plan_members(name):
            keys.setdefault(cs_name, key)
        return keys

    def plan_members(self, name: str) -> list[tuple[str, str, Field]]:
        """(C# name, kind:type key, field) for the own members of a live class."""
        bases, fields, _ = self.members(name)
        # Record bases cannot be inherited by live objects: flatten their fields.
        flat: list[Field] = []
        for base in bases:
            if self.is_record(base):
                flat += self.all_fields(base)
        cls = self.class_name(name).split("<")[0]
        manual = MANUAL_MEMBERS.get(name, set())
        planned: list[tuple[str, str, Field]] = []
        used: set[str] = set()
        for f in flat + fields:
            if f.name in manual:
                continue
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            if inner[0] == "func" and is_callback_slot(f.name, node):
                kind = "slot"
            elif inner[0] == "func":
                kind = "method"
            else:
                kind = "prop"
            cs_name = pascal(f.name)
            if cs_name == cls or cs_name in RESERVED_MEMBERS:
                cs_name += "Value" if kind == "prop" else "Method"
            if not re.match(r"^[A-Za-z_]\w*$", cs_name):
                cs_name = ident(cs_name)
            if cs_name in used:
                continue
            used.add(cs_name)
            planned.append((cs_name, f"{kind}:{node!r}", f))
        return planned

    def live_class(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.class_name(name)
        generics = decl.generics
        self.generic_scope = {g: g for g in generics}
        target = self.alias_target(name)
        bases = [target] if target else [b for b in self.members(name)[0] if not self.is_record(b)]
        base = self.class_name(bases[0]) if bases else "EngineObject"
        extra_bases = bases[1:]
        generic_text = f"<{', '.join(generics)}>" if generics else ""
        out = self.summary(decl.doc, "")
        out.append(f"public partial class {cls}{generic_text} : {base}")
        out.append("{")
        out.append(f"    public {cls}(EngineValue handle) : base(handle) {{ }}")
        inherited: dict[str, str] = {}
        for b in bases[:1]:
            inherited.update(self.emitted_members(b))
        planned = [] if target else self.plan_members(name)
        # Members of further intersected live types are flattened in.
        seen_names = {p[0] for p in planned}
        for extra in extra_bases:
            for cs_name, key, f in self.plan_members(extra):
                if cs_name not in seen_names and cs_name not in inherited:
                    planned.append((cs_name, key, f))
                    seen_names.add(cs_name)
        for cs_name, key, f in planned:
            if inherited.get(cs_name) == key:
                continue  # identical to the inherited member
            modifier = "new " if cs_name in inherited else ""
            node = f.type
            inner = node[1] if node[0] == "opt" else node
            kind = key.split(":", 1)[0]
            if kind == "method":
                out += self.method(f.name, cs_name, inner, f.doc, static=False, modifiers=modifier)
            elif kind == "slot":
                out += self.summary(f.doc, "    ")
                out.append(f'    public {modifier}{self.delegate(inner)} {cs_name} {{ set => Set("{f.name}", value); }}')
            else:
                typ = self.cs(node, "ret", cls, f.name)
                if typ == "void":
                    continue
                out += self.summary(f.doc, "    ")
                if name in api_ir.READ_ONLY:
                    out.append(f'    public {modifier}{typ} {cs_name} => Get<{typ}>("{f.name}");')
                    continue
                out.append(f'    public {modifier}{typ} {cs_name} {{ get => Get<{typ}>("{f.name}"); set => Set<{typ}>("{f.name}", value); }}')
        if cls == "Pose":
            out += POSE.splitlines()
        out.append("}")
        self.generic_scope = {}
        return out

    def record_class(self, name: str) -> list[str]:
        decl = self.decl(name)
        cls = self.class_name(name)
        self.generic_scope = {g: g for g in decl.generics}
        generic_text = f"<{', '.join(decl.generics)}>" if decl.generics else ""
        target = self.alias_target(name)
        if target:
            out = self.summary(decl.doc, "")
            out.append(f"public partial class {cls}{generic_text} : {self.class_name(target)} {{ }}")
            self.generic_scope = {}
            return out
        bases = [b for b in self.members(name)[0] if self.is_record(b)]
        base = self.class_name(bases[0]) if bases else None
        inherited = {f.name for b in bases for f in self.all_fields(b)}
        own = [f for f in self.all_fields(name) if f.name not in inherited or not bases]
        if bases:
            own = [f for f in self.members(name)[1] if f.name not in inherited]
            for extra in bases[1:]:
                own = [f for f in self.all_fields(extra) if f.name not in {g.name for g in self.all_fields(bases[0])}] + own
        out = self.summary(decl.doc, "")
        out.append(f"public partial class {cls}{generic_text} : {base or 'IEngineRecord'}")
        out.append("{")
        out.append(f"    public {cls}() {{ }}")
        props: list[tuple[str, str, Field]] = []
        used: set[str] = set()
        for f in own:
            cs_name = pascal(f.name)
            if cs_name == cls:
                cs_name += "Value"
            if not re.match(r"^[A-Za-z_]\w*$", cs_name):
                cs_name = ident(cs_name)
            if cs_name in used:
                continue
            used.add(cs_name)
            typ = self.cs(f.type, "ret", cls, f.name)
            if typ == "void":
                continue
            if f.type[0] == "opt" and typ in ("double", "bool"):
                typ += "?"
            props.append((cs_name, typ, f))
        required = [p for p in props if p[2].type[0] != "opt"]
        if not bases and 0 < len(props) <= 4 and len(required) == len(props):
            params = ", ".join(f"{t} {ident(f.name)}" for _, t, f in props)
            assigns = " ".join(f"{n} = {ident(f.name)};" for n, _, f in props)
            out.append(f"    public {cls}({params}) {{ {assigns} }}")
        if cls == "Vec3":
            out += VEC3.splitlines()
        for cs_name, typ, f in props:
            out += self.summary(f.doc, "    ")
            out.append(f'    [EngineField("{f.name}")] public {typ} {cs_name} {{ get; set; }}')
        out.append("}")
        self.generic_scope = {}
        return out

    def literal_set(self, name: str, values: list[str], doc: str) -> list[str]:
        out = self.summary(doc or f"Accepted values for {name} (pass them as strings).", "")
        out.append(f"public static class {name}")
        out.append("{")
        used: set[str] = set()
        for value in values:
            member = pascal(re.sub(r"[^A-Za-z0-9_]", "_", value)) or "Empty"
            member = ident(member)
            if member in used or member == name:
                continue
            used.add(member)
            out.append(f'    public const string {member} = "{value}";')
        out.append("}")
        return out

    # ---- globals ---------------------------------------------------------------------
    def global_members(self, static: bool) -> list[str]:
        out: list[str] = []
        mod = "static " if static else ""
        used: set[str] = set()
        typed_types: set[str] = set()
        names = [g.name for g in self.api.globals] + EXTRA_DYNAMIC
        typed: dict[str, list[str]] = {}
        for g in self.api.globals:
            if g.name == "Pose":  # Its functions are static members of the class.
                names.remove(g.name)
                continue
            node = g.type
            cs_name = pascal(g.name)
            if node[0] == "func":
                if g.name[:1].islower():
                    cs_name = pascal(g.name)
                typed[g.name] = self.method(g.name, cs_name, node, g.doc, static=True, modifiers=mod)
                used.add(cs_name)
                continue
            if node[0] in ("table", "inter"):
                type_name = self.synth("", pascal(g.name) + "Api", node) if node[0] == "table" or any(p[0] == "table" for p in node[1]) else None
                if type_name is None:
                    type_name = next(p[1] for p in node[1] if p[0] == "ref")
                typ = self.class_name(type_name)
            else:
                typ = self.cs(node, "ret", "", g.name)
            if cs_name in used or (typ in typed_types and g.name[:1].islower() and typ not in ("Vec2",)):
                continue
            if cs_name == g.name:
                # An existing dynamic member already has this exact name (Rng,
                # IEntity, ...): keep it for compatibility. The typed view is
                # available through game.Global<T>(name).
                continue
            used.add(cs_name)
            typed_types.add(typ)
            lines = self.summary(g.doc, "    ")
            if typ.endswith("]") or typ in ("dynamic", "EngineValue", "object") or self.is_record_type(typ):
                lines.append(f'    public {mod}{typ} {cs_name} => Engine.ReadGlobal<{typ}>("{g.name}");')
            elif static:
                lines.append(f'    public static {typ} {cs_name} => Engine.ReadGlobal<{typ}>("{g.name}");')
            else:
                field = "_" + g.name.lower()
                lines.append(f"    private {typ} {field};")
                lines.append(f'    public {typ} {cs_name} => {field} ??= Engine.ReadGlobal<{typ}>("{g.name}");')
            typed[g.name] = lines
        for name in names:
            cs_typed = pascal(name)
            if name in typed and self._is_func_global(name) and name[:1].isupper():
                continue  # the typed member replaces the dynamic one (same name)
            out.append(f'    public {mod}dynamic @{name} => Global("{name}");')
        for name, lines in typed.items():
            out += lines
        out.append(f'    public {mod}void Print(params object[] values) => Engine.CallGlobalVoid("print", values);')
        return out

    def _is_func_global(self, name: str) -> bool:
        return any(g.name == name and g.type[0] == "func" for g in self.api.globals)

    def is_record_type(self, cs_type: str) -> bool:
        for name in list(self.api.types) + list(self.synthetic):
            if self.class_name(name) == cs_type:
                return self.is_record(name)
        return False

    # ---- main -------------------------------------------------------------------------
    def emit(self) -> str:
        body: list[str] = []
        statics = self.global_members(static=True)
        instance = self.global_members(static=False)
        done: set[str] = set()
        pending = list(self.api.types)
        while pending or any(n not in done for n in self.synthetic):
            if not pending:
                pending = [n for n in self.synthetic if n not in done]
            name = pending.pop(0)
            if name in done or name in SKIP_TYPES:
                done.add(name)
                continue
            done.add(name)
            decl = self.decl(name)
            if self.is_object_ref(name):
                body += self.record_class(name) if self.is_record(name) else self.live_class(name)
                body.append("")
                continue
            literals = self.api.string_literals(decl.type)
            if literals is not None and decl.type[0] in ("union", "lit"):
                body += self.literal_set(name, literals, decl.doc)
                body.append("")
        header = [
            "// Generated by tools/generate_csharp_api.py from the canonical Luau declarations.",
            "// Do not edit: run `python3 tools/generate_csharp_api.py` after changing the API.",
            "#nullable disable",
            "#pragma warning disable CS0108, CS0114, CS1591",
            "using System;",
            "namespace NeoLOVE;",
            "",
            "public static partial class Engine",
            "{",
        ]
        middle = ["}", "", "public sealed partial class GameContext", "{"]
        return "\n".join(header + statics + middle + [l.replace("Engine.ReadGlobal", "Engine.ReadGlobal") for l in instance] + ["}", ""] + body) + "\n"


def generate() -> str:
    text = CSharpEmitter(api_ir.load_plain()).emit()
    OUT.write_text(text, encoding="utf-8", newline="\n")
    return text


if __name__ == "__main__":
    generate()
