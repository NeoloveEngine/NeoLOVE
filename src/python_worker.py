"""NeoLOVE's private CPython worker. Engine operations stay in the Rust runtime."""
import ast
import base64
import builtins
import json
import math
import os
import runpy
import select
import importlib.util
import importlib
import sys
import threading
import traceback
import types

_original_print = builtins.print
_wire_in = sys.stdin
_wire_out = os.dup(sys.stdout.fileno())
os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
sys.stdin, sys.stdout = open(os.devnull), sys.stderr
_callbacks, _modules, _released, _shapes = {}, {}, [], {}
_to_json = json.JSONEncoder(allow_nan=False, separators=(",", ":")).encode
try:
    # json.dumps builds this encoder anew for every message. Building it once
    # makes small messages much cheaper. It is not a public API, so check it.
    _chunks = json.encoder.c_make_encoder(
        None, json.JSONEncoder().default, json.encoder.encode_basestring_ascii,
        None, ":", ",", False, False, False)
    _sample = ["call", 1, None, [1.5, True, "a\n\u00e9", {"ref": 2}]]
    if "".join(_chunks(_sample, 0)) == _to_json(_sample):
        _to_json = lambda message: "".join(_chunks(message, 0))
except Exception:
    pass
_from_json = json.JSONDecoder().raw_decode
_PLAIN = frozenset((int, str, bool, type(None)))
# Whether a message is waiting. None where that can't be asked cheaply, or where
# asking would keep the engine from running.
_poll = select.poll() if hasattr(select, "poll") and (os.cpu_count() or 1) > 1 else None
_input = _wire_in.fileno()
if _poll:
    _poll.register(_input, select.POLLIN)
_next_callback = 1
_engine_thread = threading.get_ident()


def real_path(path):
    """The one name of a file: Windows also has short (`RUNNER~1`) and `\\\\?\\` names."""
    path = os.path.realpath(path)
    if os.name == "nt" and path.startswith("\\\\?\\"):
        path = "\\\\" + path[8:] if path[4:8].upper() == "UNC\\" else path[4:]
    return path


def is_module(part):
    # The folders of plugins and packages can have dashes in their names.
    return part.replace("-", "_").isidentifier()


def is_inside(root, path):
    try:
        return os.path.commonpath([root, path]) == root
    except ValueError:  # Another drive.
        return False


_root = real_path(os.getcwd())


def encode(value):
    global _next_callback
    if type(value) in _PLAIN:
        return value
    if isinstance(value, EngineValue):
        return {"ref": value._id}
    if value is None or isinstance(value, (bool, int, str)):
        return value
    if isinstance(value, float):
        return value if math.isfinite(value) else {"float": str(value)}
    if isinstance(value, (bytes, bytearray)):
        return {"bytes": base64.b64encode(value).decode("ascii")}
    if isinstance(value, BoundMethod):
        # Passing a method as a value is rare, so it pays for the lookup the
        # calling fast path skips rather than crossing back as a Python callback.
        return encode(value._resolve())
    if callable(value):
        key = _next_callback
        _next_callback += 1
        _callbacks[key] = value
        return {"callback": key}
    if isinstance(value, (list, tuple)):
        return [encode(item) for item in value]
    if isinstance(value, dict):
        return {"dict": [[encode(key), encode(item)] for key, item in value.items()]}
    raise TypeError(f"Cannot pass {type(value).__name__} to NeoLOVE; use a dict, list, function, or engine object")


def decode(value):
    if not isinstance(value, dict):
        return value
    if "ref" in value:
        return EngineValue(value["ref"], value["kind"], value.get("shape"))
    if "bytes" in value:
        raw = value["bytes"]
        return base64.b64decode(raw) if isinstance(raw, str) else bytes(raw)
    if "float" in value:
        return float(value["float"])
    if "results" in value:
        values = tuple(decode(item) for item in value["results"])
        return None if not values else values[0] if len(values) == 1 else values
    if "items" in value:
        return [decode(item) for item in value["items"]]
    raise RuntimeError("Invalid engine response")


def send(message):
    if isinstance(message, dict) and message.get("op") == "result":
        message = ["result", message.get("value"), message.get("error")]
    if _released:
        if isinstance(message, list):
            slot = 3 if message[0] == "result" else 4
            message.extend([None] * (slot + 1 - len(message)))
            message[slot] = _released[:]
        else:
            message["release"] = _released[:]
        _released.clear()
    _write((_to_json(message) + "\n").encode("utf-8"))


def _write(data):
    written = os.write(_wire_out, data)
    while written < len(data):
        data = data[written:]
        written = os.write(_wire_out, data)


_received = b""


def read():
    global _received
    if b"\n" in _received:
        data, _, _received = _received.partition(b"\n")
        return _from_json(data.decode("utf-8"))[0]
    # The engine usually answers within microseconds. Watching for that briefly
    # (about 50 us) is much faster than being put to sleep and woken again.
    if _poll:
        for _ in range(100):
            if _poll.poll(0):
                break
    # Nearly always one whole message. A large one arrives in pieces.
    data = os.read(_input, 65536)
    if _received or data.find(b"\n") != len(data) - 1 or not data:
        pieces = [_received]
        while data and b"\n" not in data:
            pieces.append(data)
            data = os.read(_input, 1048576)
        if not data:
            raise EOFError("NeoLOVE engine stopped")
        end = data.index(b"\n") + 1
        pieces.append(data[:end])
        _received = data[end:]
        data = b"".join(pieces)
    return _from_json(data.decode("utf-8"))[0]


def request(op, **args):
    return exchange(dict(op=op, **args))


def exchange(message):
    """Send an operation and answer the engine's callbacks until its result."""
    if threading.get_ident() != _engine_thread:
        raise RuntimeError("NeoLOVE engine calls must run on the gameplay callback thread")
    send(message)
    while True:
        message = read()
        if isinstance(message, list) and message[0] == "result":
            if len(message) > 2 and message[2] is not None:
                raise RuntimeError(message[2])
            return decode(message[1])
        if isinstance(message, dict) and message["op"] == "result":
            if "error" in message:
                raise RuntimeError(message["error"])
            return decode(message.get("value"))
        respond(message)


def _methods_for(shape):
    """Names the engine reports as bound methods for one object shape.

    Objects that share a shape (every entity, every component) share one
    cached set, so this costs a single request per distinct shape.
    """
    names = _shapes.get(shape)
    if names is None:
        names = _shapes[shape] = frozenset(request("shape", shape=shape))
    return names


class BoundMethod:
    """A method reached through `obj.name`, called in one engine round trip.

    Resolving `obj.name` and then calling it used to cost two round trips and a
    temporary handle. The engine reports which names are methods, so the lookup
    is folded into the call itself.
    """
    __slots__ = ("_owner", "_key")

    def __init__(self, owner, key):
        self._owner, self._key = owner, key

    def __call__(self, *args):
        return exchange(["invoke", self._owner._id, self._key, [encode(arg) for arg in args]])

    def _resolve(self):
        return exchange(["member", self._owner._id, self._key, None])

    def __repr__(self):
        return f"<NeoLOVE method {self._key} of {self._owner!r}>"


class EngineValue:
    """Live engine table, constructor, function or asset handle.

    Table indices retain the shared API's one-based indexing. Attribute access
    keeps engine field names. Entity and userdata methods bind their receiver.
    """
    __slots__ = ("_id", "_kind", "_shape")

    def __init__(self, key, kind, shape=None):
        object.__setattr__(self, "_id", key)
        object.__setattr__(self, "_kind", kind)
        object.__setattr__(self, "_shape", shape)

    def __del__(self):
        _released.append(self._id)

    def __getattr__(self, key):
        shape = self._shape
        if shape is not None and key in _methods_for(shape):
            return BoundMethod(self, key)
        return exchange(["member", self._id, encode(key), None])

    def __setattr__(self, key, value):
        self[key] = value

    def __getitem__(self, key):
        return exchange(["get", self._id, encode(key), None])

    def __setitem__(self, key, value):
        exchange(["set", self._id, encode(key), encode(value)])

    def __call__(self, *args):
        return exchange(["call", self._id, None, [encode(arg) for arg in args]])

    def __bytes__(self):
        return request("bytes", id=self._id)

    def __len__(self):
        return request("len", id=self._id)

    def __iter__(self):
        # One request for the whole sequence; reading element by element cost a
        # round trip per item. Engine tables keep their one-based indices, which
        # the engine preserves when it builds the list.
        return iter(request("values", id=self._id))

    def __dir__(self):
        return [key for key in request("keys", id=self._id) if isinstance(key, str)]

    def __bool__(self):
        return True

    def __eq__(self, other):
        return request("equal", id=self._id, other=encode(other))

    # Vec3 and Pose calculate; other engine values have no such method.
    def _calculate(self, name, other):
        method = getattr(self, name)
        return NotImplemented if method is None else method(other)

    def __add__(self, other):
        return self._calculate("add", other)

    def __sub__(self, other):
        return self._calculate("sub", other)

    def __mul__(self, other):
        return self._calculate("mul", other)

    def __rmul__(self, other):
        return self._calculate("mul", other)

    def __truediv__(self, other):
        return self._calculate("div", other)

    def __neg__(self):
        return self._calculate("mul", -1)

    def __repr__(self):
        return f"<NeoLOVE {self._kind} #{self._id}>"


def _argument_rows(rows):
    if threading.get_ident() != _engine_thread:
        raise RuntimeError("NeoLOVE engine calls must run on the gameplay callback thread")
    rows = list(rows)
    if any(not isinstance(row, (list, tuple)) for row in rows):
        raise TypeError("Each bulk argument row must be a list or tuple")
    return [[encode(value) for value in row] for row in rows]


def call_many(function, rows):
    """Call an engine function for each argument row, in order; discard returns."""
    if isinstance(function, BoundMethod):
        return invoke_many(function._owner, function._key, rows)
    if not isinstance(function, EngineValue):
        raise TypeError("call_many requires an engine function")
    return request("call_many", id=function._id, rows=_argument_rows(rows))


def invoke_many(receiver, name, rows):
    """Invoke a live engine member per row. Stop at the first error; no rollback."""
    if not isinstance(receiver, EngineValue) or not isinstance(name, str):
        raise TypeError("invoke_many requires an engine receiver and member name")
    return request("invoke_many", id=receiver._id, key=name, rows=_argument_rows(rows))


def _field_targets(objects, fields):
    if threading.get_ident() != _engine_thread:
        raise RuntimeError("NeoLOVE engine calls must run on the gameplay callback thread")
    objects, fields = list(objects), list(fields)
    if any(not isinstance(obj, EngineValue) for obj in objects):
        raise TypeError("Field batches require engine objects")
    if any(not isinstance(field, str) for field in fields):
        raise TypeError("Field names must be strings")
    return objects, fields


def read_fields(objects, fields):
    """Read a local row per engine object, with columns in field-name order."""
    objects, fields = _field_targets(objects, fields)
    return request("read_fields", objects=[obj._id for obj in objects], fields=fields)


def write_fields(objects, fields, rows):
    """Write rows in order, using live setters. Stop on error; no rollback."""
    objects, fields = _field_targets(objects, fields)
    rows = list(rows)
    if len(rows) != len(objects) or any(not isinstance(row, (list, tuple)) or len(row) != len(fields) for row in rows):
        raise ValueError("Field write dimensions must match objects and field names")
    return request("write_fields", objects=[obj._id for obj in objects], fields=fields,
                   rows=_argument_rows(rows))


def engine_print(*args, sep=" ", end="\n", file=None, flush=False):
    if file is not None and file is not sys.stdout and file is not sys.stderr:
        return _original_print(*args, sep=sep, end=end, file=file, flush=flush)
    request("global", key="print")(sep.join(str(arg) for arg in args) + end.rstrip("\n"))


class EngineOutput:
    encoding = "utf-8"

    def __init__(self):
        self.pending = ""

    def write(self, text):
        if threading.get_ident() != _engine_thread:
            return sys.__stderr__.write(text)
        self.pending += text
        while "\n" in self.pending:
            line, self.pending = self.pending.split("\n", 1)
            request("global", key="print")(line)
        return len(text)

    def flush(self):
        if threading.get_ident() != _engine_thread:
            return sys.__stderr__.flush()
        if self.pending:
            line, self.pending = self.pending, ""
            request("global", key="print")(line)

    def isatty(self):
        return False


def dispatch(message):
    if isinstance(message, list):
        if message[0] != "callback":
            raise RuntimeError("Invalid compact engine message")
        for key in message[3]:
            _callbacks.pop(key, None)
        return _callbacks[message[1]](*[decode(value) for value in message[2]])
    for key in message.get("release_callbacks", []):
        _callbacks.pop(key, None)
    op = message["op"]
    if op == "init":
        if sys.version_info < (3, 10):
            raise RuntimeError("NeoLOVE requires Python 3.10 or newer")
        # Logging and warnings go to stderr, and belong in the console too.
        sys.stdout = sys.stderr = EngineOutput()
        module = types.ModuleType("neolove")
        # Standard Python libraries keep their normal meaning. Every engine
        # global remains available explicitly as neolove.<name>.
        names = request("globals")
        standard = {"string", "table", "math", "coroutine", "os", "bit32", "utf8", "buffer", "debug", "vector", "print", "require", "softrequire", "getfenv", "setfenv", "collectgarbage", "gcinfo", "pairs", "ipairs", "next", "type", "typeof", "tostring", "tonumber", "assert", "error", "pcall", "xpcall", "select", "unpack", "newproxy", "rawget", "rawset", "rawequal", "rawlen", "getmetatable", "setmetatable", "loadstring"}
        module.__all__ = [name for name in names if name not in standard and name.isidentifier() and name != "async"] + ["async_"]
        def engine_global(name):
            value = request("global", key="async" if name == "async_" else name)
            # Namespace tables are the engine's own API tables, captured before
            # project code runs and never replaced. Binding one onto the module
            # keeps later `neolove.ecs` reads local to Python.
            if isinstance(value, EngineValue) and value._kind == "namespace":
                setattr(module, name, value)
            return value

        module.__getattr__ = engine_global
        module.component = component
        module.__all__.append("component")
        module.read_fields = read_fields
        module.write_fields = write_fields
        module.__all__.extend(["read_fields", "write_fields"])
        module.call_many = call_many
        module.invoke_many = invoke_many
        module.__all__.extend(["call_many", "invoke_many"])
        module.IComponentPicker = lambda behaviour: None
        if "IComponentPicker" not in module.__all__: module.__all__.append("IComponentPicker")
        sys.modules["neolove"] = module
        builtins.print = engine_print
        sys.path.insert(0, _root)
        return None
    if op in ("run", "module"):
        path = real_path(os.path.join(_root, message["path"]))
        if not is_inside(_root, path):
            raise ValueError("Python script must be inside the project")
        if op == "module" and path in _modules:
            return _modules[path]
        if op == "run":
            runpy.run_path(path, init_globals={"print": engine_print}, run_name="__main__")
            return None
        parts = os.path.relpath(path, _root)[:-3].split(os.sep)
        if all(is_module(part) for part in parts):
            module = importlib.import_module(".".join(parts))
        else:
            name = "__neolove_" + path
            module = sys.modules.get(name)
            if module is None:
                spec = importlib.util.spec_from_file_location(name, path)
                module = importlib.util.module_from_spec(spec)
                sys.modules[name] = module
                try:
                    spec.loader.exec_module(module)
                except BaseException:
                    sys.modules.pop(name, None)
                    raise
        namespace = vars(module)
        result = component_of(namespace, path)
        _modules[path] = result
        return result
    if op == "callback":
        return _callbacks[message["id"]](*[decode(value) for value in message["args"]])
    raise RuntimeError(f"Unknown engine command: {op}")


def respond(message):
    try:
        value = dispatch(message)
        sys.stdout.flush()
        op = message[0] if isinstance(message, list) else message["op"]
        value = {"returns": [encode(item) for item in value]} if op == "callback" and isinstance(value, tuple) else encode(value)
        send({"op": "result", "value": value})
    except BaseException:
        send({"op": "result", "error": traceback.format_exc()})


def inspect_source(source):
    """Read declarations without importing or executing project code."""
    tree = ast.parse(source)
    def name_of(node):
        """`Inspector`, also when it is written as `neolove.Inspector`."""
        if isinstance(node, ast.Name): return node.id
        if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name): return node.attr
        return None
    def is_call(node, name):
        return isinstance(node, ast.Call) and name_of(node.func) == name
    def literal(node):
        if isinstance(node, ast.Constant):
            if node.value is None: return "nil"
            if node.value is True: return "true"
            if node.value is False: return "false"
            if isinstance(node.value, str):
                chars = []
                for char in node.value:
                    if char in ('"', "\\"): chars.append("\\" + char)
                    elif ord(char) < 32 or ord(char) == 127: chars.append(f"\\{ord(char):03d}")
                    else: chars.append(char)
                return '"' + "".join(chars) + '"'
            if isinstance(node.value, (int, float)): return json.dumps(node.value)
        if name_of(node) in {"IEntity", "IComponent", "IImage", "IAudio", "IShader", "IAnimation"}:
            return name_of(node)
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
            return "-" + literal(node.operand)
        if isinstance(node, (ast.List, ast.Tuple)):
            return "{" + ",".join(literal(item) for item in node.elts) + "}"
        if isinstance(node, ast.Dict):
            return "{" + ",".join("[" + literal(key) + "]=" + literal(value) for key, value in zip(node.keys, node.values)) + "}"
        if isinstance(node, ast.Call) and name_of(node.func) in {"Inspector", "Color4", "IEntity", "IComponent", "IImage", "IAudio", "IFont"}:
            if node.keywords: raise ValueError("Inspector declarations use positional arguments")
            return name_of(node.func) + "(" + ",".join(literal(arg) for arg in node.args) + ")"
        raise ValueError("Python Inspector defaults must be literals or supported engine constructors")
    fields = []
    picker = any(is_call(call, "IComponentPicker") for node in tree.body
                 if isinstance(node, (ast.Expr, ast.If)) for call in ast.walk(node))
    classes = [node for node in tree.body if isinstance(node, ast.ClassDef)]
    behaviours = [node for node in classes if node.name == "Behaviour"]
    components = [node for node in classes
                  if any(name_of(decorator) == "component" for decorator in node.decorator_list)]
    if not behaviours and len(components) == 1: behaviours = components
    for node in tree.body:
        if node in behaviours:
            for member in node.body:
                if not isinstance(member, (ast.Assign, ast.AnnAssign)):
                    continue
                value = member.value
                if not is_call(value, "Inspector"):
                    continue
                targets = member.targets if isinstance(member, ast.Assign) else [member.target]
                for target in targets:
                    if isinstance(target, ast.Name) and not target.id.startswith("_"):
                        fields.append("[" + json.dumps(target.id, ensure_ascii=False) + "]=" + literal(value))
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name) and target.id == "Behaviour" and isinstance(node.value, ast.Dict):
                    for key, value in zip(node.value.keys, node.value.values):
                        if is_call(value, "Inspector"):
                            fields.append("[" + literal(key) + "]=" + literal(value))
    return "local Behaviour = {" + ",".join(fields) + "}\n" + ("IComponentPicker(Behaviour)\n" if picker else "") + "return Behaviour"


if len(sys.argv) > 1 and sys.argv[1] == "--inspect":
    try:
        _write(inspect_source(_wire_in.buffer.read().decode("utf-8")).encode("utf-8"))
    except Exception as error:
        sys.stderr.reconfigure(encoding="utf-8")
        sys.stderr.write(str(error))
        sys.exit(1)
else:
    try:
        while True:
            respond(read())
    except EOFError:
        pass
