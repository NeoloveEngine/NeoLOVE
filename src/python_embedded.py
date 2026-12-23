"""Project import and output scope for the direct CPython adapter.

Project modules have private registry names so runtimes do not replace each
other's sys.modules entries. Engine operations use native objects supplied by
Rust; there is no wire codec or worker loop here.
"""
import builtins
import collections
import importlib
import importlib.util
import importlib.machinery
import os
import sys
import threading
import types


_STANDARD = frozenset("string table math coroutine os bit32 utf8 buffer debug vector print require softrequire getfenv setfenv collectgarbage gcinfo pairs ipairs next type typeof tostring tonumber assert error pcall xpcall select unpack newproxy rawget rawset rawequal rawlen getmetatable setmetatable loadstring".split())


class EngineModule(types.ModuleType):
    def __init__(self, neo, api):
        super().__init__("neolove")
        self._neo, self._api = neo, api
        self.__all__ = [name for name in api.global_names()
                        if name not in _STANDARD and name.isidentifier() and name != "async"] + ["async_"]
        self.component = component
        self.__all__.append("component")
        self.read_fields = api.read_fields
        self.write_fields = api.write_fields
        self.call_many = api.call_many
        self.invoke_many = api.invoke_many
        self.IComponentPicker = lambda behaviour: None
        self.__all__.extend(["read_fields", "write_fields", "call_many", "invoke_many"])
        if "IComponentPicker" not in self.__all__:
            self.__all__.append("IComponentPicker")
        if "requirePython" not in self.__all__:
            self.__all__.append("requirePython")

    def __getattr__(self, name):
        value, namespace = self._api.global_value("async" if name == "async_" else name)
        if namespace:
            setattr(self, name, value)
        return value


class EngineOutput:
    encoding = "utf-8"

    def __init__(self, neo):
        self.neo, self.thread, self.pending = neo, threading.get_ident(), ""

    def write(self, text):
        if threading.get_ident() != self.thread:
            return sys.stderr.write(text)
        self.pending += text
        while "\n" in self.pending:
            line, self.pending = self.pending.split("\n", 1)
            self.neo.print(line)
        return len(text)

    def flush(self):
        if threading.get_ident() != self.thread:
            return sys.stderr.flush()
        if self.pending:
            line, self.pending = self.pending, ""
            self.neo.print(line)

    def isatty(self):
        return False


def real_path(path):
    """The one name of a file: Windows also has short (`RUNNER~1`) and `\\\\?\\` names."""
    path = os.path.realpath(path)
    if os.name == "nt" and path.startswith("\\\\?\\"):
        path = "\\\\" + path[8:] if path[4:8].upper() == "UNC\\" else path[4:]
    return path


def is_inside(root, path):
    try:
        return os.path.commonpath([root, path]) == root
    except ValueError:  # Another drive.
        return False


class Environment:
    def __init__(self, neo, api, identity, root):
        self.root = real_path(root) if root is not None else None
        self.prefix = "_neolove_project_" + str(identity)
        self.modules, self.files, self.registered = {}, {}, {}
        self.output = EngineOutput(neo)
        self.builtins = dict(vars(builtins), __import__=self.import_hook, print=self.print)
        self.globals = {"__builtins__": self.builtins, "__name__": "__main__", "__package__": "", "neo": neo}
        self.modules["neolove"] = EngineModule(neo, api)
        project_sys = types.ModuleType("sys")
        project_sys.__dict__.update(vars(sys))
        project_sys.stdout = self.output
        project_sys.path = ([self.root] if self.root else []) + list(sys.path)
        project_sys.modules = collections.ChainMap(self.modules, sys.modules)
        self.modules["sys"] = project_sys
        project_builtins = types.ModuleType("builtins")
        project_builtins.__dict__.update(self.builtins)
        self.modules["builtins"] = project_builtins
        project_importlib = types.ModuleType("importlib")
        project_importlib.__dict__.update(vars(importlib))
        project_importlib.import_module = self.import_module
        self.modules["importlib"] = project_importlib
        package = types.ModuleType(self.prefix)
        package.__path__ = [self.root] if self.root else []
        package.__package__ = self.prefix
        package.__spec__ = importlib.machinery.ModuleSpec(self.prefix, loader=None, is_package=True)
        self._register(self.prefix, package)

    def print(self, *args, sep=" ", end="\n", file=None, flush=False):
        if file is not None and file is not self.output:
            return builtins.print(*args, sep=sep, end=end, file=file, flush=flush)
        # Let Python's own print implement separator, type, and file semantics.
        builtins.print(*args, sep=sep, end=end, file=self.output, flush=flush)

    def _register(self, name, module):
        sys.modules[name] = module
        self.registered[name] = module

    def _logical(self, name):
        if name == self.prefix:
            return ""
        return name[len(self.prefix) + 1:] if name.startswith(self.prefix + ".") else name

    def _find(self, name):
        if not self.root or not name or any(not part.isidentifier() for part in name.split(".")):
            return None
        base = os.path.join(self.root, *name.split("."))
        if os.path.isfile(os.path.join(base, "__init__.py")):
            return os.path.join(base, "__init__.py"), True
        if os.path.isfile(base + ".py"):
            return base + ".py", False
        if os.path.isdir(base):
            return base, True
        return None

    def _load(self, name):
        if name in self.modules:
            return self.modules[name]
        found = self._find(name)
        if found is None:
            return None
        parent_name, _, child = name.rpartition(".")
        parent = self._load(parent_name) if parent_name else sys.modules[self.prefix]
        if parent is None or not hasattr(parent, "__path__"):
            raise ModuleNotFoundError(f"No module named {name!r}; {parent_name!r} is not a package")
        path, package = found
        return self._load_path(name, path, package, parent, child)

    def _load_path(self, name, path, package=False, parent=None, child=None):
        unique = self.prefix + "." + name
        if package and os.path.isdir(path):
            module = types.ModuleType(unique)
            module.__path__ = [path]
            module.__package__ = unique
            module.__spec__ = importlib.machinery.ModuleSpec(unique, loader=None, is_package=True)
        else:
            spec = importlib.util.spec_from_file_location(unique, path,
                submodule_search_locations=[os.path.dirname(path)] if package else None)
            module = importlib.util.module_from_spec(spec)
        module.__dict__["__builtins__"] = self.builtins
        self.modules[name] = module
        self._register(unique, module)
        file = real_path(path)
        self.files[file] = module
        try:
            if os.path.isfile(path):
                with open(path, "rb") as source:
                    exec(compile(source.read(), path, "exec"), vars(module))
        except BaseException:
            self.modules.pop(name, None)
            self.files.pop(file, None)
            self.registered.pop(unique, None)
            if sys.modules.get(unique) is module:
                del sys.modules[unique]
            raise
        if parent is not None:
            setattr(parent, child, module)
        return module

    def import_hook(self, name, globals=None, locals=None, fromlist=(), level=0):
        original = name
        if level:
            package = (globals or {}).get("__package__", "")
            if package != self.prefix and not package.startswith(self.prefix + "."):
                return builtins.__import__(original, globals, locals, fromlist, level)
            name = importlib.util.resolve_name("." * level + name, self._logical(package))
        name = self._logical(name)
        module = self._load(name)
        if module is None:
            result = builtins.__import__(original, globals, locals, fromlist, level)
            # Submodule imports still return our scoped importlib view.
            # Keep newly imported standard submodules visible on that view.
            if not fromlist and name.startswith("importlib."):
                first = name.split(".")[1]
                setattr(self.modules["importlib"], first, getattr(result, first))
                return self.modules["importlib"]
            return result
        if fromlist:
            for child in fromlist:
                if child != "*" and not hasattr(module, child) and hasattr(module, "__path__"):
                    self._load(name + "." + child)
            return module
        return self.modules[name.split(".", 1)[0]]

    def import_module(self, name, package=None):
        if name.startswith("."):
            name = importlib.util.resolve_name(name, self._logical(package) if package else package)
        name = self._logical(name)
        module = self._load(name)
        return module if module is not None else importlib.import_module(name)

    def _project_path(self, path):
        if self.root is None:
            raise RuntimeError("Python runtime has no project root")
        path = real_path(os.path.join(self.root, path))
        if not is_inside(self.root, path):
            raise ValueError("Python script must be inside the project")
        return path

    def run(self, path):
        path = self._project_path(path)
        self.globals["__file__"] = path
        with open(path, "rb") as source:
            exec(compile(source.read(), path, "exec"), self.globals)

    def require(self, path):
        path = self._project_path(path)
        module = self.files.get(path)
        if module is None:
            name = os.path.relpath(path, self.root)[:-3].replace(os.sep, ".")
            if all(part.isidentifier() for part in name.split(".")):
                module = self._load(name)
            else:
                module = self._load_path("_file_" + str(len(self.files)), path)
        if module is None:
            raise ModuleNotFoundError(path)
        behaviour = getattr(module, "Behaviour", None)
        if not isinstance(behaviour, dict):
            raise TypeError(f"{path}: Python component modules must define @component class Behaviour or a Behaviour dictionary")
        return behaviour

    def flush(self):
        self.output.flush()

    def close(self):
        for name, module in self.registered.items():
            if sys.modules.get(name) is module:
                del sys.modules[name]
        self.registered.clear()
        self.modules.clear()
        self.files.clear()
