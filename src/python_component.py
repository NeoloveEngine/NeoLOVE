"""Component adapter shared by the embedded and worker Python runtimes."""


import types


class Component(dict):
    """The fields of a component, and the module whose class they are from."""
    __slots__ = ("module",)


def component_of(namespace, path):
    """What a module gives entities: its Behaviour, or its only @component class."""
    result = namespace.get("Behaviour")
    if isinstance(result, dict):
        return result
    # Imported components belong to other scripts.
    own = {id(value): value for value in namespace.values()
           if isinstance(value, Component) and value.module == namespace.get("__name__")}
    if len(own) == 1:
        return next(iter(own.values()))
    if own:
        raise TypeError(f"{path}: name one of the @component classes Behaviour, or move the others to their own files")
    # Scripts of plugins are not components.
    if isinstance(namespace.get("exports"), dict):
        return namespace["exports"]
    # Commands have a function `run`, and windows `draw` and what they start.
    if callable(namespace.get("run")) or callable(namespace.get("draw")):
        return {name: value for name, value in namespace.items()
                if name in ("run", "draw") and callable(value)
                or isinstance(value, types.FunctionType) and not name.startswith("_")
                and value.__module__ == namespace.get("__name__")}
    raise TypeError(f"{path}: a component script needs a @component class or a Behaviour dictionary")


def component(cls):
    """Expose class defaults and lifecycle methods as a live ECS component."""
    if not isinstance(cls, type):
        raise TypeError("@component expects a class")
    if "__init__" in vars(cls):
        raise TypeError("Use awake(self) to initialize a component")
    fields = Component({name: value for name, value in vars(cls).items()
                        if not name.startswith("_")
                        and not isinstance(value, (types.FunctionType, property, classmethod, staticmethod))})
    fields.module = cls.__module__
    if "entity" in fields:
        raise TypeError("entity is supplied by NeoLOVE")

    # Bind a lightweight view for each call. A method can call other methods,
    # while all mutable fields live on the attachment, even during reentry.
    class Live(cls):
        __slots__ = ("_state", "entity")

        def __getattr__(self, key):
            return getattr(self._state, key)

        def __setattr__(self, key, value):
            setattr(self._state, key, value)

    def field(key):
        return property(lambda self: getattr(self._state, key))

    for key in fields:
        setattr(Live, key, field(key))

    def bind(method):
        def invoke(entity, state, *args):
            view = object.__new__(Live)
            object.__setattr__(view, "_state", state)
            object.__setattr__(view, "entity", entity)
            return method(view, *args)
        return invoke

    for name in ("awake", "update", "destroy"):
        method = getattr(cls, name, None)
        if method is not None:
            fields[name] = bind(method)
    if "update" not in fields:
        raise TypeError("@component requires update(self, dt)")
    # Lets entity.getComponent("Health") find a class by its name.
    fields["__neolove_class"] = cls.__name__
    return fields

