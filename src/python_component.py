"""Component adapter shared by the embedded and worker Python runtimes."""


import types


def component(cls):
    """Expose class defaults and lifecycle methods as a live ECS component."""
    if not isinstance(cls, type):
        raise TypeError("@component expects a class")
    if "__init__" in vars(cls):
        raise TypeError("Use awake(self) to initialize a component")
    fields = {name: value for name, value in vars(cls).items()
              if not name.startswith("_")
              and not isinstance(value, (types.FunctionType, property, classmethod, staticmethod))}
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

