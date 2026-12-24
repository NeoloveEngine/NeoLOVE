using System.Collections;
using System.Collections.Concurrent;
using System.Dynamic;
using System.Globalization;
using System.Linq.Expressions;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;

namespace NeoLOVE;

// All public engine names are generated from the canonical API declaration file.
public static partial class Engine
{
    public static bool Truth(object value) => value != null && !(value is bool boolean && !boolean);
    public static long Length(object value) {
        try { return value is EngineObject wrapper ? Length(wrapper.Handle) : value is EngineValue engine
            ? Convert.ToInt64(Bridge.Request("len", ("id", engine.Id)))
            : value is ICollection collection ? collection.Count : value is string text ? text.Length : throw new ArgumentException("Expected a sequence");
        } finally { GC.KeepAlive(value); }
    }
    public static dynamic Table(params (string key, object value)[] fields) {
        IDictionary<string, object> table = new ExpandoObject();
        foreach (var (key, value) in fields) table[key] = value;
        return table;
    }
    public static dynamic Invoke(EngineValue receiver, string name, params object[] args) => Bridge.Call(receiver, name ?? throw new ArgumentNullException(nameof(name)), args);
    /// Execute argument rows in order, discard returns, and stop at the first error.
    public static void CallMany(EngineValue function, IEnumerable<object[]> rows) {
        Bridge.CheckThread();
        var arguments = rows.ToArray();
        try { Bridge.Request("call_many", ("id", function.Id), ("rows", EncodeRows(arguments))); }
        finally { GC.KeepAlive(function); GC.KeepAlive(arguments); }
    }
    public static void InvokeMany(EngineValue receiver, string name, IEnumerable<object[]> rows) {
        Bridge.CheckThread();
        var arguments = rows.ToArray();
        try { Bridge.Request("invoke_many", ("id", receiver.Id), ("key", name ?? throw new ArgumentNullException(nameof(name))), ("rows", EncodeRows(arguments))); }
        finally { GC.KeepAlive(receiver); GC.KeepAlive(arguments); }
    }
    public static void InvokeMany(EngineObject receiver, string name, IEnumerable<object[]> rows) => InvokeMany(receiver.Handle, name, rows);
    private static object[] EncodeRows(object[][] arguments) {
        Bridge.CheckThread();
        if (arguments.Any(row => row == null)) throw new ArgumentException("Each bulk argument row must be an array");
        return (object[])Bridge.Encode(arguments);
    }
    /// Return local rows of selected fields; referenced engine objects remain live handles.
    public static object[][] ReadFields(IEnumerable<EngineValue> objects, IEnumerable<string> fields) {
        var (targets, names) = FieldTargets(objects, fields);
        try { return ((object[])Bridge.Request("read_fields", ("objects", targets.Select(obj => obj.Id).ToArray()), ("fields", names)))
            .Cast<object[]>().ToArray(); }
        finally { GC.KeepAlive(targets); }
    }
    public static object[][] ReadFields(IEnumerable<EngineObject> objects, IEnumerable<string> fields) => ReadFields(objects.Select(obj => obj.Handle), fields);
    public static void WriteFields(IEnumerable<EngineObject> objects, IEnumerable<string> fields, IEnumerable<object[]> rows) => WriteFields(objects.Select(obj => obj.Handle), fields, rows);
    public static void WriteFields(IEnumerable<EngineValue> objects, IEnumerable<string> fields, IEnumerable<object[]> rows) {
        var (targets, names) = FieldTargets(objects, fields);
        var values = rows.ToArray();
        if (values.Length != targets.Length || values.Any(row => row == null || row.Length != names.Length))
            throw new ArgumentException("Field write dimensions must match objects and field names");
        try { Bridge.Request("write_fields", ("objects", targets.Select(obj => obj.Id).ToArray()), ("fields", names), ("rows", EncodeRows(values))); }
        finally { GC.KeepAlive(targets); GC.KeepAlive(values); }
    }
    private static (EngineValue[], string[]) FieldTargets(IEnumerable<EngineValue> objects, IEnumerable<string> fields) {
        Bridge.CheckThread();
        var targets = objects.ToArray();
        var names = fields.ToArray();
        if (targets.Any(obj => ReferenceEquals(obj, null)) || names.Any(name => name == null))
            throw new ArgumentException("Field batches require engine objects and field names");
        return (targets, names);
    }
    public static dynamic Global(string name) => Bridge.Global(name);
    /// A typed view of any engine global: Engine.Global<RngModule>("Rng").
    public static T Global<T>(string name) => ReadGlobal<T>(name);

    // Helpers used by the generated typed API (Engine.cs).
    internal static T ReadGlobal<T>(string name) => (T)Bridge.ConvertValue(Bridge.Global(name), typeof(T));
    internal static T CallGlobal<T>(string name, params object[] args) {
        var function = Bridge.Global(name) as EngineValue ?? throw new InvalidOperationException($"Engine global {name} is not available");
        return (T)Bridge.ConvertValue(Bridge.Call(function, null, EngineObject.TrimArguments(args)), typeof(T));
    }
    internal static void CallGlobalVoid(string name, params object[] args) {
        var function = Bridge.Global(name) as EngineValue ?? throw new InvalidOperationException($"Engine global {name} is not available");
        Bridge.Call(function, null, EngineObject.TrimArguments(args));
    }
    internal static object[] Concat(object[] head, object[] rest) => rest == null || rest.Length == 0 ? head : head.Concat(rest).ToArray();
}

/// A plain data record copied to and from engine tables (Color4Value, Vec3,
/// option tables, hit results). Properties map to engine fields through
/// <see cref="EngineFieldAttribute"/>; null properties are omitted.
public interface IEngineRecord { }

[AttributeUsage(AttributeTargets.Property)]
public sealed class EngineFieldAttribute : Attribute
{
    public string Name { get; }
    public EngineFieldAttribute(string name) { Name = name; }
}

/// Instance entry point. NeoLOVE creates one game and context per runtime instance.
public interface IGame
{
    void Start(GameContext game);
}

/// The shared engine API, supplied to games and their dependencies.
public sealed partial class GameContext
{
    internal GameContext() { }
    public dynamic Global(string name) => Bridge.Global(name);
    /// A typed view of any engine global: game.Global<RngModule>("Rng").
    public T Global<T>(string name) => Engine.ReadGlobal<T>(name);
    /// Resolve a live callable once, then call it without the dynamic binder.
    public EngineValue Function(string name) => Bridge.Global(name) is EngineValue function && function.Kind == "function"
        ? function : throw new ArgumentException($"Engine global {name} is not a function", nameof(name));
    public EngineFunction<TArgument, TResult> Function<TArgument, TResult>(string name) => Function(name).AsFunction<TArgument, TResult>();
}

/// Optional base for components. Keep dependencies in private/protected fields;
/// public fields are serialized to engine state and callbacks receive that state.
public abstract class Component
{
    protected GameContext Game { get; }
    protected Component(GameContext game) { Game = game; }
    public virtual void Awake(Entity entity, ComponentState self) { }
    public virtual void Update(Entity entity, ComponentState self, double dt) { }
    public virtual void Destroy(Entity entity, ComponentState self) { }
    // Preserve existing dynamic scripts. The bridge exports only these engine
    // names and routes them to the typed hooks when they are overridden.
    public virtual void awake(dynamic entity, dynamic self) => Awake(new Entity((EngineValue)(object)entity), new ComponentState((EngineValue)(object)self));
    public virtual void update(dynamic entity, dynamic self, double dt) => Update(new Entity((EngineValue)(object)entity), new ComponentState((EngineValue)(object)self), dt);
    public virtual void destroy(dynamic entity, dynamic self) => Destroy(new Entity((EngineValue)(object)entity), new ComponentState((EngineValue)(object)self));
}

/// Script hooks run with the live attachment in scope. Save the previous
/// binding so synchronous events and nested component calls are safe.
public abstract class ScriptComponent : Component
{
    protected ScriptComponent(GameContext game) : base(game) { }
    protected Entity Entity { get; private set; }
    protected ComponentState State { get; private set; }
    protected T Field<T>(T initial, [CallerMemberName] string name = "") =>
        State is null ? initial : State.Get<T>(name);
    protected virtual void OnAwake() { }
    protected abstract void OnUpdate(double dt);
    protected virtual void OnDestroy() { }

    public sealed override void Awake(Entity entity, ComponentState state) {
        var previous = (Entity, State);
        (Entity, State) = (entity, state);
        try { OnAwake(); } finally { (Entity, State) = previous; }
    }
    public sealed override void Update(Entity entity, ComponentState state, double dt) {
        var previous = (Entity, State);
        (Entity, State) = (entity, state);
        try { OnUpdate(dt); } finally { (Entity, State) = previous; }
    }
    public sealed override void Destroy(Entity entity, ComponentState state) {
        var previous = (Entity, State);
        (Entity, State) = (entity, state);
        try { OnDestroy(); } finally { (Entity, State) = previous; }
    }
}

public abstract class GameSystem
{
    protected GameContext Game { get; }
    protected GameSystem(GameContext game) { Game = game; }
    public virtual void Awake(SystemState self) { }
    public virtual void Update(SystemState self, double dt) { }
    public virtual void awake(dynamic system) => Awake(new SystemState((EngineValue)(object)system));
    public virtual void update(dynamic system, double dt) => Update(new SystemState((EngineValue)(object)system), dt);
}

/// A typed view of a live engine handle. Get/Set always use the engine's getters
/// and setters; Handle provides the complete dynamic API when needed.
public abstract class EngineObject : IEquatable<EngineObject>
{
    public EngineValue Handle { get; }
    protected EngineObject(EngineValue handle) { Handle = handle ?? throw new ArgumentNullException(nameof(handle)); }
    private object Read(string field) => Bridge.Read(Handle, field);
    public T Get<T>(string field) {
        Bridge.CheckThread();
        return Native.Enabled ? Native.ReadField<T>(Handle, field) : (T)Bridge.ConvertValue(Read(field), typeof(T));
    }
    public T Get<T>(string field, T fallback) {
        object value = Read(field);
        return value == null ? fallback : (T)Bridge.ConvertValue(value, typeof(T));
    }
    public void Set(string field, object value) => Bridge.Write(Handle, field, value);
    public void Set<T>(string field, T value) {
        Bridge.CheckThread();
        if (Native.Enabled) Native.WriteField(Handle, field, value);
        else Bridge.Write(Handle, field, value);
    }
    public dynamic Invoke(string member, params object[] args) => Engine.Invoke(Handle, member, args);
    public T Invoke<T>(string member, params object[] args) => (T)Bridge.ConvertValue(Bridge.Call(Handle, member ?? throw new ArgumentNullException(nameof(member)), args), typeof(T));
    /// Field access by engine name for members the typed API does not cover.
    public dynamic this[string field] { get => Bridge.Read(Handle, field); set => Bridge.Write(Handle, field, value); }
    // Generated members call through these. Omitted optional arguments are
    // trimmed so the engine sees the same argument count as Luau callers.
    protected T Call<T>(string member, params object[] args) => (T)Bridge.ConvertValue(Bridge.Call(Handle, member, TrimArguments(args)), typeof(T));
    protected void CallVoid(string member, params object[] args) => Bridge.Call(Handle, member, TrimArguments(args));
    internal static object[] TrimArguments(object[] args) {
        int count = args.Length;
        while (count > 0 && args[count - 1] == null) count--;
        return count == args.Length ? args : args[..count];
    }
    public bool Equals(EngineObject other) => other is not null && Handle.Equals(other.Handle);
    public override bool Equals(object other) => other is EngineObject wrapper && Equals(wrapper);
    public override int GetHashCode() => Handle.GetHashCode();
    public static bool operator ==(EngineObject left, EngineObject right) => ReferenceEquals(left, null) ? ReferenceEquals(right, null) : left.Equals(right);
    public static bool operator !=(EngineObject left, EngineObject right) => !(left == right);
}

/// A live entity. Typed properties and methods are generated in Engine.cs from
/// the shared API; attachment helpers that accept C# components live here.
public sealed partial class Entity
{
    /// Attach an engine component (game.Core.MeshRenderer3D, ...) and return its typed live instance.
    public T AddComponent<T>(T component) where T : ComponentInstance => Call<T>("AddComponent", component);
    /// Attach an engine component descriptor and return its live instance.
    public ComponentState AddComponent(ComponentType component) => Call<ComponentState>("AddComponent", component);
    /// Attach a C# component instance; returns its live engine state.
    public ComponentState AddComponent(Component component) => Call<ComponentState>("AddComponent", component);
    /// Attach a new C# component per call: entity.AddComponent(() => new Movement(game)).
    public ComponentState AddComponent(Func<Component> create) => AddComponent(create());
    /// Attach any other component value (a Luau/Python/native module table).
    /// Attach a component looked up at run time: entity.AddComponent(game.core.Rect2D).
    public ComponentState AddComponent(EngineValue component) => AddComponent((object)component);
    public ComponentState AddComponent(object component) => Call<ComponentState>("AddComponent", component);
    /// The entity's first component of this kind, such as game.Core.Rect2D, or null.
    public T GetComponent<T>(T component) where T : ComponentInstance => Call<T>("getComponent", component);
    /// The first one on the entity or anything below it, or null.
    public T GetComponentInChildren<T>(T component) where T : ComponentInstance => Call<T>("getComponentInChildren", component);
    /// All of the entity's components of this kind.
    public T[] GetComponents<T>(T component) where T : ComponentInstance => Call<T[]>("getComponents", component);
    /// All of them on the entity and everything below it.
    public T[] GetComponentsInChildren<T>(T component) where T : ComponentInstance => Call<T[]>("getComponentsInChildren", component);
}

/// The live state of an attached component (the `self` of lifecycle callbacks).
public sealed class ComponentState : ComponentInstance
{
    public ComponentState(EngineValue handle) : base(handle) { }
}

public sealed class SystemState : EngineObject
{
    public SystemState(EngineValue handle) : base(handle) { }
}

/// A cached live function handle with one typed argument and a typed result.
/// Primitive native calls avoid object arrays and boxing. Other values use the
/// same conversions, callbacks, errors and lifetime rules as EngineValue.Call.
public sealed class EngineFunction<TArgument, TResult> : EngineObject
{
    internal EngineFunction(EngineValue handle) : base(handle) {
        if (handle.Kind != "function") throw new ArgumentException("Expected an engine function", nameof(handle));
    }
    public TResult Invoke(TArgument argument) {
        Bridge.CheckThread();
        return Native.Enabled ? Native.CallFunction<TArgument, TResult>(Handle, argument) : Handle.Call<TResult>(argument);
    }
}

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class InspectorAttribute : Attribute {
    public InspectorAttribute() { }
    /// A slider. It has steps of 1 for int and long fields.
    public InspectorAttribute(double min, double max) { }
}
[AttributeUsage(AttributeTargets.Class)]
public sealed class ComponentPickerAttribute : Attribute { }

public sealed class EngineValue : DynamicObject, IEnumerable<object>
{
    internal readonly long Id;
    internal readonly string Kind;
    internal EngineValue(long id, string kind) { Id = id; Kind = kind; }
    ~EngineValue() { Bridge.Released.Enqueue(Id); }
    private object Get(object key) => Bridge.Read(this, key);
    private void Set(object key, object value) => Bridge.Write(this, key, value);
    public object Call(params object[] args) => Bridge.Call(this, null, args);
    public T Call<T>(params object[] args) => (T)Bridge.ConvertValue(Call(args), typeof(T));
    public EngineFunction<TArgument, TResult> AsFunction<TArgument, TResult>() => new(this);
    public override bool TryGetMember(GetMemberBinder binder, out object result) { result = Bridge.Read(this, binder.Name, member: true); return true; }
    public override bool TrySetMember(SetMemberBinder binder, object value) { Set(binder.Name, value); return true; }
    public override bool TryGetIndex(GetIndexBinder binder, object[] indexes, out object result) { result = Get(indexes.Single()); return true; }
    public override bool TrySetIndex(SetIndexBinder binder, object[] indexes, object value) { Set(indexes.Single(), value); return true; }
    public override bool TryInvoke(InvokeBinder binder, object[] args, out object result) { result = Call(args); return true; }
    public override bool TryInvokeMember(InvokeMemberBinder binder, object[] args, out object result)
    {
        result = Bridge.Call(this, binder.Name, args);
        return true;
    }
    public static bool operator ==(EngineValue left, EngineValue right) {
        if (ReferenceEquals(left, null)) return ReferenceEquals(right, null);
        if (ReferenceEquals(right, null)) return false;
        try { return (bool)Bridge.Request("equal", ("id", left.Id), ("other", Bridge.Encode(right))); }
        finally { GC.KeepAlive(left); GC.KeepAlive(right); }
    }
    public static bool operator !=(EngineValue left, EngineValue right) => !(left == right);
    public override bool Equals(object other) => other is EngineValue value && this == value;
    // Distinct proxy leases can refer to the same engine value. A constant hash
    // preserves the equality contract without exposing lease IDs as identity.
    public override int GetHashCode() => 0;
    public override bool TryBinaryOperation(BinaryOperationBinder binder, object arg, out object result)
    {
        if (binder.Operation is ExpressionType.Equal or ExpressionType.NotEqual) {
            try {
                bool equal = (bool)Bridge.Request("equal", ("id", Id), ("other", Bridge.Encode(arg)));
                result = binder.Operation == ExpressionType.Equal ? equal : !equal; return true;
            } finally { GC.KeepAlive(this); GC.KeepAlive(arg); }
        }
        result = null; return false;
    }
    public override bool TryConvert(ConvertBinder binder, out object result)
    {
        if (binder.Type == typeof(byte[])) { try { result = Bridge.Request("bytes", ("id", Id)); return true; } finally { GC.KeepAlive(this); } }
        result = null; return false;
    }
    public IEnumerator<object> GetEnumerator()
    {
        // One request for the whole sequence; reading element by element cost a
        // round trip per item.
        try { return ((IEnumerable<object>)Bridge.Request("values", ("id", Id))).GetEnumerator(); }
        finally { GC.KeepAlive(this); }
    }
    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    public override string ToString() => $"<NeoLOVE {Kind} #{Id}>";
}

internal static class Bridge
{
    internal static readonly ConcurrentQueue<long> Released = new();
    static readonly Dictionary<long, Func<object[], object>> Callbacks = new();
    static readonly Dictionary<string, object> Modules = new();
    static readonly Dictionary<string, EngineValue> Namespaces = new();
    static long nextCallback = 1;
    static TextReader input;
    static TextWriter output;
    static int thread;
    static readonly GameContext Context = new();
    static IGame activeGame;
    // Each root conversion owns only the callbacks it registers. Reentrant
    // engine calls may successfully send their own callbacks during a getter.
    static List<long> encodingCallbacks;
    static readonly Dictionary<MethodInfo, Func<object, object[], object>> Invokers = new();
    internal static object Global(string name) {
        CheckThread();
        if (Namespaces.TryGetValue(name, out var cached)) return cached;
        object value = Native.Enabled ? Native.Operation(1, key: name) : Request("global", ("key", name));
        // Namespace handles stay live. Cache the handle, never its fields or
        // functions, so edits and method replacements remain visible.
        if (value is EngineValue handle && handle.Kind == "namespace") Namespaces[name] = handle;
        return value;
    }
    internal static object Read(EngineValue receiver, object key, bool member = false) {
        try {
            object encoded = Encode(key);
            return Native.Enabled ? Native.Operation(member ? 3u : 2u, receiver.Id, encoded)
                : Request(member ? "member" : "get", ("id", receiver.Id), ("key", encoded));
        } finally { GC.KeepAlive(receiver); GC.KeepAlive(key); }
    }
    internal static void Write(EngineValue receiver, object key, object value) {
        try {
            object encodedKey = Encode(key), encodedValue = Encode(value);
            if (Native.Enabled) Native.Operation(4, receiver.Id, encodedKey, encodedValue);
            else Request("set", ("id", receiver.Id), ("key", encodedKey), ("value", encodedValue));
        } finally { GC.KeepAlive(receiver); GC.KeepAlive(key); GC.KeepAlive(value); }
    }
    internal static object Call(EngineValue receiver, string member, object[] args) {
        try {
            object[] encoded = EncodeArguments(args);
            if (Native.Enabled) return Native.Operation(member == null ? 5u : 6u, receiver.Id, member, encoded);
            return member == null ? Request("call", ("id", receiver.Id), ("args", encoded))
                : Request("invoke", ("id", receiver.Id), ("key", member), ("args", encoded));
        } finally { GC.KeepAlive(receiver); GC.KeepAlive(args); }
    }
    static object PackCallback(Func<object[], object> callback) {
        long id = nextCallback++; Callbacks[id] = callback;
        (encodingCallbacks ??= new List<long>()).Add(id);
        return Native.Enabled ? (object)new NativeCallback(id) : new Dictionary<string, object> { ["callback"] = id };
    }
    internal static object ConvertValue(object value, Type type) {
        if (value == null) {
            if (!type.IsValueType || Nullable.GetUnderlyingType(type) != null) return null;
            throw new InvalidCastException($"Missing engine value cannot be converted to {type.Name}");
        }
        if (type.IsInstanceOfType(value)) return value;
        type = Nullable.GetUnderlyingType(type) ?? type;
        if (value is EngineObject wrapper && type == typeof(EngineValue)) return wrapper.Handle;
        if (value is EngineObject other && typeof(EngineObject).IsAssignableFrom(type)) value = other.Handle;
        if (value is EngineValue handle) {
            if (typeof(EngineObject).IsAssignableFrom(type) && !type.IsAbstract) return WrapperFactory(type)(handle);
            if (typeof(IEngineRecord).IsAssignableFrom(type)) return ReadRecord(handle, type);
            if (type == typeof(byte[])) { try { return Request("bytes", ("id", handle.Id)); } finally { GC.KeepAlive(handle); } }
            if (type.IsArray) return ConvertSequence(handle.ToArray(), type.GetElementType());
        }
        if (value is object[] items) {
            if (type.IsArray) return ConvertSequence(items, type.GetElementType());
            if (typeof(ITuple).IsAssignableFrom(type) && type.IsGenericType) {
                var parts = type.GetGenericArguments();
                var converted = new object[parts.Length];
                for (int i = 0; i < parts.Length; i++) converted[i] = ConvertValue(i < items.Length ? items[i] : null, parts[i]);
                return Activator.CreateInstance(type, converted);
            }
        }
        if (type.IsEnum) return value is string name ? Enum.Parse(type, name) : Enum.ToObject(type, Convert.ChangeType(value, Enum.GetUnderlyingType(type), CultureInfo.InvariantCulture));
        return Convert.ChangeType(value, type, CultureInfo.InvariantCulture);
    }
    static readonly ConcurrentDictionary<Type, Func<EngineValue, object>> WrapperFactories = new();
    static Func<EngineValue, object> WrapperFactory(Type type) => WrapperFactories.GetOrAdd(type, t => {
        var constructor = t.GetConstructor(new[] { typeof(EngineValue) })
            ?? throw new InvalidCastException($"{t.Name} has no EngineValue constructor");
        var handle = Expression.Parameter(typeof(EngineValue), "handle");
        return Expression.Lambda<Func<EngineValue, object>>(Expression.Convert(Expression.New(constructor, handle), typeof(object)), handle).Compile();
    });
    static object ConvertSequence(object[] items, Type element) {
        var array = Array.CreateInstance(element, items.Length);
        for (int i = 0; i < items.Length; i++) array.SetValue(ConvertValue(items[i], element), i);
        return array;
    }
    internal sealed record RecordField(PropertyInfo Property, string Name);
    static readonly ConcurrentDictionary<Type, RecordField[]> RecordFields = new();
    internal static RecordField[] FieldsOf(Type type) => RecordFields.GetOrAdd(type, t => t
        .GetProperties(BindingFlags.Public | BindingFlags.Instance)
        .Select(p => (p, attribute: p.GetCustomAttribute<EngineFieldAttribute>()))
        .Where(pair => pair.attribute != null && pair.p.CanRead && pair.p.CanWrite)
        .Select(pair => new RecordField(pair.p, pair.attribute.Name)).ToArray());
    /// Copy an engine table into a record with one bulk field read.
    static object ReadRecord(EngineValue handle, Type type) {
        var fields = FieldsOf(type);
        var record = Activator.CreateInstance(type);
        if (fields.Length == 0) return record;
        object[] row;
        try {
            row = ((object[])Request("read_fields", ("objects", new[] { handle.Id }), ("fields", fields.Select(f => f.Name).ToArray())))
                .Cast<object[]>().First();
        } finally { GC.KeepAlive(handle); }
        for (int i = 0; i < fields.Length; i++) {
            if (row[i] == null) continue; // keep the record default for missing fields
            fields[i].Property.SetValue(record, ConvertValue(row[i], fields[i].Property.PropertyType));
        }
        return record;
    }
    static object Argument(object[] args, int index, Type type, bool optional, object fallback) {
        if (index < args.Length) return ConvertValue(args[index], type);
        if (optional) return fallback;
        throw new ArgumentException($"Engine callback is missing required argument {index}");
    }
    static void ValidateCallback(MethodInfo method) {
        if (method.ContainsGenericParameters || method.ReturnType.IsByRef || method.GetParameters().Any(p => p.ParameterType.IsByRef))
            throw new ArgumentException($"Engine callback {method.Name} cannot use open generics or ref/out parameters");
        if (method.GetCustomAttribute<AsyncStateMachineAttribute>() != null || typeof(Task).IsAssignableFrom(method.ReturnType)
            || method.ReturnType == typeof(ValueTask) || method.ReturnType.IsGenericType && method.ReturnType.GetGenericTypeDefinition() == typeof(ValueTask<>))
            throw new ArgumentException($"Engine callback {method.Name} must be synchronous; use dt timers instead of async/await");
    }
    static Func<object, object[], object> Invoker(MethodInfo method) {
        if (Invokers.TryGetValue(method, out var cached)) return cached;
        ValidateCallback(method);
        var target = Expression.Parameter(typeof(object), "target");
        var args = Expression.Parameter(typeof(object[]), "args");
        var argument = typeof(Bridge).GetMethod(nameof(Argument), BindingFlags.Static | BindingFlags.NonPublic);
        var converted = method.GetParameters().Select((p, i) => Expression.Convert(
            Expression.Call(argument, args, Expression.Constant(i), Expression.Constant(p.ParameterType),
                Expression.Constant(p.HasDefaultValue), Expression.Constant(p.HasDefaultValue ? p.DefaultValue : null, typeof(object))), p.ParameterType));
        var call = Expression.Call(method.IsStatic ? null : Expression.Convert(target, method.DeclaringType), method, converted);
        Expression body = method.ReturnType == typeof(void) ? Expression.Block(call, Expression.Constant(null, typeof(object))) : Expression.Convert(call, typeof(object));
        return Invokers[method] = Expression.Lambda<Func<object, object[], object>>(body, target, args).Compile();
    }
    static object PackDelegate(Delegate callback) {
        foreach (var entry in callback.GetInvocationList()) ValidateCallback(entry.Method);
        // Invoke the delegate itself, preserving multicast lists and open delegates.
        var invoke = Invoker(callback.GetType().GetMethod("Invoke"));
        return PackCallback(args => invoke(callback, args));
    }
    static bool IsTypedHook(MethodInfo method) => method.GetBaseDefinition().DeclaringType is Type owner
        && (owner == typeof(Component) || owner == typeof(GameSystem)) && char.IsUpper(method.Name[0]);
    static bool IsEmptyHook(Type type, MethodInfo method) {
        if (method.DeclaringType != typeof(Component) && method.DeclaringType != typeof(GameSystem)) return false;
        string typedName = char.ToUpperInvariant(method.Name[0]) + method.Name.Substring(1);
        var signature = method.DeclaringType.GetMethod(typedName).GetParameters().Select(p => p.ParameterType).ToArray();
        var hook = type.GetMethod(typedName, signature);
        return hook != null && hook.DeclaringType == method.DeclaringType;
    }
    internal static object Encode(object value)
    {
        CheckThread();
        if (Native.Enabled && Native.IsScalar(value)) return value;
        var parent = encodingCallbacks;
        encodingCallbacks = null;
        try { return Encode(value, null); }
        catch {
            // Partially encoded arguments were never sent to the host.
            if (encodingCallbacks != null) foreach (long id in encodingCallbacks) Callbacks.Remove(id);
            throw;
        }
        finally { encodingCallbacks = parent; }
    }
    internal static object[] EncodeArguments(IEnumerable<object> args) {
        CheckThread();
        // Ordinary numeric/property calls contain no callbacks or recursive
        // containers. Borrow their argument array for the synchronous call.
        if (Native.Enabled && args is object[] array) {
            int i = 0;
            while (i < array.Length && Native.IsScalar(array[i])) i++;
            if (i == array.Length) return array;
        }
        var parent = encodingCallbacks;
        encodingCallbacks = null;
        try { return args.Select(value => Encode(value, null)).ToArray(); }
        catch {
            if (encodingCallbacks != null) foreach (long id in encodingCallbacks) Callbacks.Remove(id);
            throw;
        }
        finally { encodingCallbacks = parent; }
    }
    static object Encode(object value, HashSet<object> seen)
    {
        if (value == null || value is string || value is bool) return value;
        if (value is EngineObject wrapper) value = wrapper.Handle;
        if (value is EngineValue engine) return Native.Enabled ? engine : new WireReference(engine);
        if (value is byte[] bytes) return Native.Enabled ? bytes : new Dictionary<string, object> { ["bytes"] = Convert.ToBase64String(bytes) };
        if (value is Delegate callback) return PackDelegate(callback);
        if (!Native.Enabled && value is double d && !double.IsFinite(d)) return new Dictionary<string, object> { ["float"] = double.IsNaN(d) ? "NaN" : d > 0 ? "inf" : "-inf" };
        if (!Native.Enabled && value is float f && !float.IsFinite(f)) return new Dictionary<string, object> { ["float"] = float.IsNaN(f) ? "NaN" : f > 0 ? "inf" : "-inf" };
        if (value.GetType().IsEnum) return Convert.ChangeType(value, Enum.GetUnderlyingType(value.GetType()), CultureInfo.InvariantCulture);
        if (value is IConvertible && value.GetType().IsPrimitive || value is decimal) return value;
        seen ??= new HashSet<object>(ReferenceEqualityComparer.Instance);
        if (!seen.Add(value)) throw new ArgumentException("Cyclic engine argument");
        try {
            if (value is IEngineRecord) {
                var pairs = new List<object>();
                foreach (var recordField in FieldsOf(value.GetType())) {
                    object item = recordField.Property.GetValue(value);
                    if (item != null) pairs.Add(new object[] { recordField.Name, Encode(item, seen) });
                }
                return Record(pairs.ToArray());
            }
            // ExpandoObject implements the generic dictionary interface only.
            if (value is IDictionary<string, object> record) {
                return Record(record.Select(pair =>
                    (object)new object[] { Encode(pair.Key, seen), Encode(pair.Value, seen) }).ToArray());
            }
            if (value is IDictionary dictionary) {
                var pairs = new List<object>();
                foreach (DictionaryEntry entry in dictionary) pairs.Add(new object[] { Encode(entry.Key, seen), Encode(entry.Value, seen) });
                return Record(pairs.ToArray());
            }
            if (value is ITuple tuple) return Enumerable.Range(0, tuple.Length).Select(i => Encode(tuple[i], seen)).ToArray();
            if (value is IEnumerable sequence) return sequence.Cast<object>().Select(item => Encode(item, seen)).ToArray();
            // Plain C# component instances expose their fields and lifecycle methods.
            var fields = new Dictionary<string, object>();
            // Lets entity.GetComponent("Health") find a class by its name.
            if (value is Component) fields["__neolove_class"] = value.GetType().Name;
            foreach (var field in value.GetType().GetFields(BindingFlags.Public | BindingFlags.Instance)) fields[field.Name] = field.GetValue(value);
            foreach (var property in value.GetType().GetProperties(BindingFlags.Public | BindingFlags.Instance))
                if (property.CanRead && property.GetIndexParameters().Length == 0) fields[property.Name] = property.GetValue(value);
            var pairsOut = fields.Select(pair => (object)new object[] { Encode(pair.Key, seen), Encode(pair.Value, seen) }).ToList();
            var publicMethods = value.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance);
            foreach (var hook in publicMethods.Where(IsTypedHook)) ValidateCallback(hook);
            var methods = publicMethods.Where(method => !method.IsSpecialName && method.DeclaringType != typeof(object) && !IsTypedHook(method)).ToArray();
            foreach (var group in methods.GroupBy(method => method.Name)) {
                if (group.Count() != 1) throw new ArgumentException($"Engine member {group.Key} has overloaded methods; expose a delegate with an explicit signature");
                var method = group.Single();
                if (IsEmptyHook(value.GetType(), method)) {
                    // Components require an update function. A host-local no-op
                    // avoids a worker round trip for every inactive component.
                    if (method.Name == "update") pairsOut.Add(new object[] { "update", Native.Enabled ? (object)new NativeNoop() : new Dictionary<string, object> { ["noop"] = true } });
                    continue;
                }
                var invoke = Invoker(method);
                pairsOut.Add(new object[] { method.Name, PackCallback(args => invoke(value, args)) });
            }
            return Record(pairsOut.ToArray());
        } finally { seen.Remove(value); }
    }
    sealed class WireReference {
        readonly EngineValue owner;
        public WireReference(EngineValue owner) { this.owner = owner; }
        public long @ref => owner.Id;
    }
    static object Record(object[] pairs) => Native.Enabled ? new NativeRecord(pairs) : new Dictionary<string, object> { ["dict"] = pairs };
    static object Decode(JsonElement value)
    {
        switch (value.ValueKind) {
            case JsonValueKind.Null: return null;
            case JsonValueKind.True: return true;
            case JsonValueKind.False: return false;
            case JsonValueKind.String: return value.GetString();
            case JsonValueKind.Number: return value.TryGetInt64(out long n) ? (object)n : value.GetDouble();
            case JsonValueKind.Array: return value.EnumerateArray().Select(Decode).ToArray();
            case JsonValueKind.Object:
                if (value.TryGetProperty("ref", out var id)) return new EngineValue(id.GetInt64(), value.GetProperty("kind").GetString());
                if (value.TryGetProperty("bytes", out var bytes))
                    return bytes.ValueKind == JsonValueKind.String ? Convert.FromBase64String(bytes.GetString()) : bytes.EnumerateArray().Select(b => b.GetByte()).ToArray();
                if (value.TryGetProperty("float", out var f)) return f.GetString() switch { "inf" => double.PositiveInfinity, "-inf" => double.NegativeInfinity, _ => double.NaN };
                if (value.TryGetProperty("results", out var results)) {
                    var items = results.EnumerateArray().Select(Decode).ToArray();
                    return items.Length == 0 ? null : items.Length == 1 ? items[0] : items;
                }
                if (value.TryGetProperty("items", out var entries)) return entries.EnumerateArray().Select(Decode).ToArray();
                break;
        }
        throw new InvalidDataException("Invalid engine response");
    }
    static void Send(object message) {
        if (Released.TryDequeue(out long first)) {
            var released = new List<long> {first};
            while (Released.TryDequeue(out var id)) released.Add(id);
            if (message is object[] packet) {
                int slot = (string)packet[0] == "result" ? 3 : 4;
                Array.Resize(ref packet, slot + 1);
                packet[slot] = released;
                message = packet;
            } else ((Dictionary<string, object>)message)["release"] = released;
        }
        output.WriteLine(JsonSerializer.Serialize(message)); output.Flush();
    }
    static JsonElement Read() => JsonSerializer.Deserialize<JsonElement>(input.ReadLine() ?? throw new EndOfStreamException());
    internal static void CheckThread() {
        if (Native.Closed) throw new InvalidOperationException("C# runtime has stopped");
        if (Environment.CurrentManagedThreadId != thread) throw new InvalidOperationException("NeoLOVE engine calls must run on the gameplay callback thread");
    }
    internal static bool OnEngineThread => !Native.Closed && Environment.CurrentManagedThreadId == thread;
    internal static void Print(string line) => Call((EngineValue)Global("print"), null, new object[] { line });
    internal static object Request(string operation, params (string key, object value)[] fields)
    {
        try {
            CheckThread();
            if (Native.Enabled) return Native.Request(operation, fields);
            if (operation is "get" or "member" or "set" or "call" or "invoke") {
                var packet = new object[] {operation, null, null, null};
                foreach (var (key, value) in fields) packet[key switch {"id" => 1, "key" => 2, "args" or "value" => 3, _ => throw new InvalidDataException("Invalid compact field")}] = value;
                Send(packet);
            } else {
                var message = fields.ToDictionary(field => field.key, field => field.value);
                message["op"] = operation; Send(message);
            }
            while (true) {
                var reply = Read();
                if (reply.ValueKind == JsonValueKind.Array && reply[0].GetString() == "result") {
                    if (reply.GetArrayLength() > 2 && reply[2].ValueKind != JsonValueKind.Null) throw new InvalidOperationException(reply[2].GetString());
                    return Decode(reply[1]);
                }
                if (reply.ValueKind == JsonValueKind.Object && reply.GetProperty("op").GetString() == "result") {
                    if (reply.TryGetProperty("error", out var error)) throw new InvalidOperationException(error.GetString());
                    return Decode(reply.GetProperty("value"));
                }
                Respond(reply);
            }

        } finally { GC.KeepAlive(fields); }
    }

    internal static void InitializeNative() { thread = Environment.CurrentManagedThreadId; }
    internal static void CloseNative() { Callbacks.Clear(); Modules.Clear(); Namespaces.Clear(); Invokers.Clear(); activeGame = null; }
    internal static object CallNativeCallback(long id, object[] args) => Callbacks[id](args);
    internal static object ReleaseNativeCallbacks(object[] ids) { foreach (object id in ids) Callbacks.Remove(Convert.ToInt64(id)); return null; }
    internal static object RunGame() {
                var entries = Assembly.GetExecutingAssembly().GetTypes()
                    .Where(type => typeof(IGame).IsAssignableFrom(type) && !type.IsAbstract && !type.IsInterface).ToArray();
                if (entries.Length > 1) throw new InvalidOperationException("Define exactly one concrete IGame implementation");
                if (entries.Length == 1) {
                    activeGame = (IGame)Activator.CreateInstance(entries[0]);
                    activeGame.Start(Context);
                    return null;
                }
                // Compatibility with existing projects; new projects use IGame.
                var game = Assembly.GetExecutingAssembly().GetType("Game") ?? throw new InvalidOperationException("main.cs must define an IGame implementation with Start(GameContext), or a legacy static Game.Start()");
                var start = game.GetMethod("Start", BindingFlags.Public | BindingFlags.Static) ?? throw new MissingMethodException("Game.Start");
                return start.Invoke(null, null);
    }
    internal static object LoadModule(string path) {
                if (Modules.TryGetValue(path, out var cached)) return cached;
                var name = Path.GetFileNameWithoutExtension(path);
                var matches = Assembly.GetExecutingAssembly().GetTypes().Where(type => type.Name.Equals(name, StringComparison.OrdinalIgnoreCase)).ToArray();
                if (matches.Length != 1) throw new InvalidOperationException($"{path}: expected one component class named {name}");
                var type = matches[0];
                // Class-based scene components need a fresh instance per attachment.
                // Caching instances would share private fields between entities.
                var legacy = type.GetField("Behaviour", BindingFlags.Public | BindingFlags.Static);
                if (legacy != null) {
                    object prototype = legacy.GetValue(null);
                    Modules[path] = prototype;
                    return prototype;
                }
                var constructor = type.GetConstructor(new[] { typeof(GameContext) });
                return constructor != null ? constructor.Invoke(new object[] { Context }) : Activator.CreateInstance(type);
    }
    static object Dispatch(JsonElement message) {
        if (message.ValueKind == JsonValueKind.Array) {
            if (message[0].GetString() != "callback") throw new InvalidDataException("Invalid compact engine message");
            foreach (var id in message[3].EnumerateArray()) Callbacks.Remove(id.GetInt64());
            return Callbacks[message[1].GetInt64()](message[2].EnumerateArray().Select(Decode).ToArray());
        }
        if (message.TryGetProperty("release_callbacks", out var released)) foreach (var id in released.EnumerateArray()) Callbacks.Remove(id.GetInt64());
        switch (message.GetProperty("op").GetString()) {
            case "init":
                return null;
            case "run": return RunGame();
            case "module": return LoadModule(message.GetProperty("path").GetString());
            case "callback": return Callbacks[message.GetProperty("id").GetInt64()](message.GetProperty("args").EnumerateArray().Select(Decode).ToArray());
            default: throw new InvalidDataException("Unknown C# bridge operation");
        }
    }
    static void Respond(JsonElement message) {
        try {
            object value = Dispatch(message);
            bool callback = message.ValueKind == JsonValueKind.Array ? message[0].GetString() == "callback" : message.GetProperty("op").GetString() == "callback";
            object encoded = callback && value is ITuple tuple ?
                new Dictionary<string, object> { ["returns"] = EncodeArguments(Enumerable.Range(0, tuple.Length).Select(i => tuple[i])) } : Encode(value);
            Send(new object[] {"result", encoded});
        } catch (Exception error) {
            while (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
            Send(new object[] {"result", null, error.ToString()});
        }
    }
    public static void Main() {
        thread = Environment.CurrentManagedThreadId;
        // Console.In would decode with the console's code page on Windows.
        input = new StreamReader(Console.OpenStandardInput(), bufferSize: 65536); output = new StreamWriter(Console.OpenStandardOutput());
        // Stdout carries the messages to the engine.
        var log = new EngineOutput(Console.Error);
        Console.SetOut(log); Console.SetError(log); Console.SetIn(TextReader.Null);
        try { while (true) Respond(Read()); } catch (EndOfStreamException) { }
    }
}

/// Prints finished lines through the engine, so that they show in the editor.
/// Other threads can't call the engine, and write to the terminal.
internal sealed class EngineOutput : TextWriter
{
    readonly TextWriter terminal;
    readonly StringBuilder line = new();
    internal EngineOutput(TextWriter terminal) { this.terminal = terminal; }
    public override Encoding Encoding => Encoding.UTF8;
    public override void Write(char value) => Write(value.ToString());
    public override void Write(string value) {
        if (!Bridge.OnEngineThread) { terminal.Write(value); return; }
        foreach (char letter in value ?? "") {
            if (letter == '\n') { string text = line.ToString().TrimEnd('\r'); line.Clear(); Bridge.Print(text); }
            else line.Append(letter);
        }
    }
    public override void Flush() => terminal.Flush();
}
