using System.Collections;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace NeoLOVE;

// ABI shared with csharp_embedded.rs. Each call borrows its inputs. Result Owner
// tokens are freed by the allocator that created them, including error results.
[StructLayout(LayoutKind.Sequential)]
public unsafe struct NativeValue
{
    public uint Tag, Flags;
    public long Integer;
    public double Number;
    public void* Data;
    public nuint Length;
    public nint Owner;
}
internal readonly record struct NativeCallback(long Id);
internal sealed record NativeRecord(object[] Pairs);
internal readonly record struct NativeNoop;

internal unsafe sealed class NativeArena : IDisposable
{
    static readonly Stack<NativeArena> Pool = new();
    List<nint> allocations;
    public static NativeArena Rent() => Pool.Count == 0 ? new NativeArena() : Pool.Pop();
    public void* Allocate(nuint count) {
        if (count == 0) return null;
        void* pointer = NativeMemory.Alloc(count);
        if (pointer == null) throw new OutOfMemoryException();
        (allocations ??= new()).Add((nint)pointer);
        return pointer;
    }
    public void Dispose() {
        if (allocations != null) {
            foreach (nint pointer in allocations) NativeMemory.Free((void*)pointer);
            if (allocations.Capacity > 1024) allocations = null; else allocations.Clear();
        }
        if (Pool.Count < 16) Pool.Push(this);
    }
    public NativeValue Write(object value) {
        if (value == null) return default;
        if (value is long integer) return new() { Tag = 2, Integer = integer };
        if (value is double number) return new() { Tag = 3, Number = number };
        if (value is int smallInteger) return new() { Tag = 2, Integer = smallInteger };
        if (value is bool boolean) return new() { Tag = 1, Integer = boolean ? 1 : 0 };
        if (value is EngineObject wrapper) value = wrapper.Handle;
        if (value is EngineValue engine) return new() { Tag = 5, Integer = engine.Id };
        if (value is NativeCallback callback) return new() { Tag = 9, Integer = callback.Id };
        if (value is NativeNoop) return new() { Tag = 10 };
        if (value is char character) value = character.ToString();
        if (value is string text) {
            int count = Encoding.UTF8.GetByteCount(text);
            byte* data = (byte*)Allocate((nuint)count);
            Encoding.UTF8.GetBytes(text, new Span<byte>(data, count));
            return new() { Tag = 4, Data = data, Length = (nuint)count };
        }
        if (value is byte[] bytes) {
            void* data = Allocate((nuint)bytes.Length);
            bytes.CopyTo(new Span<byte>(data, bytes.Length));
            return new() { Tag = 7, Data = data, Length = (nuint)bytes.Length };
        }
        if (value is NativeRecord record) {
            NativeValue* data = (NativeValue*)Allocate(checked((nuint)record.Pairs.Length * 2 * (nuint)sizeof(NativeValue)));
            for (int i = 0; i < record.Pairs.Length; i++) {
                var pair = (object[])record.Pairs[i]; data[i * 2] = Write(pair[0]); data[i * 2 + 1] = Write(pair[1]);
            }
            return new() { Tag = 8, Data = data, Length = checked((nuint)record.Pairs.Length * 2) };
        }
        if (value is IEnumerable sequence) {
            object[] items = value as object[] ?? sequence.Cast<object>().ToArray();
            NativeValue* data = (NativeValue*)Allocate(checked((nuint)items.Length * (nuint)sizeof(NativeValue)));
            for (int i = 0; i < items.Length; i++) data[i] = Write(items[i]);
            return new() { Tag = 6, Data = data, Length = (nuint)items.Length };
        }
        if (value is float or double or decimal || value is ulong unsigned && unsigned > long.MaxValue)
            return new() { Tag = 3, Number = Convert.ToDouble(value, CultureInfo.InvariantCulture) };
        if (value is IConvertible) return new() { Tag = 2, Integer = Convert.ToInt64(value, CultureInfo.InvariantCulture) };
        throw new ArgumentException($"Invalid native engine argument {value.GetType().Name}");
    }
    public NativeValue Result(object value) {
        NativeValue result = Write(value);
        if (allocations != null && allocations.Count != 0) result.Owner = GCHandle.ToIntPtr(GCHandle.Alloc(this));
        else Dispose();
        return result;
    }
}

internal static unsafe class Native
{
    internal static bool Enabled, Closed;
    internal static ulong Context;
    internal static Func<ulong, uint, ulong, nint, nint, nint, int> Engine;
    internal static bool IsScalar(object value) => value is null or bool or string or char
        or sbyte or byte or short or ushort or int or uint or long or ulong or float or double or decimal
        or EngineValue or EngineObject or byte[];
    static bool TryScalar<T>(T value, out NativeValue scalar) {
        scalar = default;
        if (typeof(T) == typeof(long)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, long>(ref value) };
        else if (typeof(T) == typeof(int)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, int>(ref value) };
        else if (typeof(T) == typeof(double)) scalar = new() { Tag = 3, Number = Unsafe.As<T, double>(ref value) };
        else if (typeof(T) == typeof(float)) scalar = new() { Tag = 3, Number = Unsafe.As<T, float>(ref value) };
        else if (typeof(T) == typeof(bool)) scalar = new() { Tag = 1, Integer = Unsafe.As<T, bool>(ref value) ? 1 : 0 };
        else if (typeof(T) == typeof(uint)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, uint>(ref value) };
        else if (typeof(T) == typeof(short)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, short>(ref value) };
        else if (typeof(T) == typeof(ushort)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, ushort>(ref value) };
        else if (typeof(T) == typeof(byte)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, byte>(ref value) };
        else if (typeof(T) == typeof(sbyte)) scalar = new() { Tag = 2, Integer = Unsafe.As<T, sbyte>(ref value) };
        else return false;
        return true;
    }
    static T ReadAs<T>(NativeValue value) {
        // Exact primitive conversions avoid boxing. Other conversions retain
        // ConvertValue's nullable, enum, wrapper, rounding and overflow rules.
        if (typeof(T) == typeof(long) && value.Tag == 2) {
            long result = value.Integer; return Unsafe.As<long, T>(ref result);
        }
        if (typeof(T) == typeof(int) && value.Tag == 2) {
            int result = checked((int)value.Integer); return Unsafe.As<int, T>(ref result);
        }
        if (typeof(T) == typeof(double) && value.Tag is 2 or 3) {
            double result = value.Tag == 2 ? value.Integer : value.Number; return Unsafe.As<double, T>(ref result);
        }
        if (typeof(T) == typeof(bool) && value.Tag == 1) {
            bool result = value.Integer != 0; return Unsafe.As<bool, T>(ref result);
        }
        return (T)Bridge.ConvertValue(Read(value), typeof(T));
    }
    static T TypedCall<T>(uint operation, long id, NativeValue* key, NativeValue* input) {
        Bridge.CheckThread();
        FlushReleased();
        NativeValue result = default;
        int status = Engine(Context, operation, checked((ulong)id), (nint)key, (nint)input, (nint)(&result));
        try {
            if (status != 0) throw new InvalidOperationException(Read(result)?.ToString() ?? "Native engine call failed");
            return ReadAs<T>(result);
        } finally { if (result.Owner != 0) { NativeValue ignored; Engine(Context, 0, 0, 0, (nint)(&result), (nint)(&ignored)); } }
    }
    internal static TResult CallFunction<TArgument, TResult>(EngineValue function, TArgument argument) {
        if (!TryScalar(argument, out var scalar)) return function.Call<TResult>(argument);
        NativeValue input = new() { Tag = 6, Data = &scalar, Length = 1 };
        try { return TypedCall<TResult>(5, function.Id, null, &input); }
        finally { GC.KeepAlive(function); }
    }
    internal static T ReadField<T>(EngineValue receiver, string field) {
        try {
            if (field == null) return (T)Bridge.ConvertValue(Operation(2, receiver.Id), typeof(T));
            byte[] keyBytes = Key(field);
            fixed (byte* pointer = keyBytes) {
                NativeValue key = new() { Tag = 4, Data = pointer, Length = (nuint)keyBytes.Length };
                return TypedCall<T>(2, receiver.Id, &key, null);
            }
        } finally { GC.KeepAlive(receiver); }
    }
    internal static void WriteField<T>(EngineValue receiver, string field, T value) {
        try {
            if (field == null || !TryScalar(value, out var scalar)) { Bridge.Write(receiver, field, value); return; }
            byte[] keyBytes = Key(field);
            fixed (byte* pointer = keyBytes) {
                NativeValue key = new() { Tag = 4, Data = pointer, Length = (nuint)keyBytes.Length };
                TypedCall<object>(4, receiver.Id, &key, &scalar);
            }
        } finally { GC.KeepAlive(receiver); }
    }
    internal static object Operation(uint operation, long receiver = 0, object key = null, object argument = null) {
        Bridge.CheckThread();
        FlushReleased();
        return Call(operation, checked((ulong)receiver), key, argument);
    }
    internal static object Read(NativeValue value) {
        switch (value.Tag) {
            case 0: return null;
            case 1: return value.Integer != 0;
            case 2: return value.Integer;
            case 3: return value.Number;
            case 4: return value.Length == 0 ? "" : Marshal.PtrToStringUTF8((nint)value.Data, checked((int)value.Length));
            case 5: return new EngineValue(value.Integer, value.Flags switch { 1 => "namespace", 2 => "function", 3 => "userdata", 4 => "buffer", _ => "table" });
            case 6:
                var items = new object[checked((int)value.Length)];
                for (int i = 0; i < items.Length; i++) items[i] = Read(((NativeValue*)value.Data)[i]);
                return items;
            case 7: return new ReadOnlySpan<byte>(value.Data, checked((int)value.Length)).ToArray();
            default: throw new InvalidDataException("Invalid native engine result");
        }
    }
    static readonly Dictionary<string, byte[]> Keys = new(StringComparer.Ordinal);
    static byte[] Key(string name) {
        if (Keys.TryGetValue(name, out var bytes)) return bytes;
        bytes = Encoding.UTF8.GetBytes(name);
        if (Keys.Count < 256 && name.Length <= 128) Keys[name] = bytes;
        return bytes;
    }
    static object Call(uint operation, ulong id, object key, object argument) {
        using var arena = NativeArena.Rent();
        byte[] keyBytes = null;
        if (key is string name && name.Length <= 128) {
            keyBytes = Key(name);
        }
        fixed (byte* keyPointer = keyBytes) {
            NativeValue nativeKey = keyBytes == null ? arena.Write(key) : new() { Tag = 4, Data = keyPointer, Length = (nuint)keyBytes.Length }, input;
            // Tiny calls stay on the stack; structured and large payloads use the
            // arena. Neither side allocates wire dictionaries or parses JSON.
            object[] args = argument as object[];
            NativeValue* stack = stackalloc NativeValue[16];
            if (args != null && args.Length <= 16) {
                for (int i = 0; i < args.Length; i++) stack[i] = arena.Write(args[i]);
                input = new() { Tag = 6, Data = stack, Length = (nuint)args.Length };
            } else input = arena.Write(argument);
            NativeValue result = default;
            int status = Engine(Context, operation, id, (nint)(&nativeKey), (nint)(&input), (nint)(&result));
            try {
                object value = Read(result);
                if (status != 0) throw new InvalidOperationException(value?.ToString() ?? "Native engine call failed");
                return value;
            } finally {
                if (result.Owner != 0) { NativeValue ignored; Engine(Context, 0, 0, 0, (nint)(&result), (nint)(&ignored)); }
                GC.KeepAlive(key); GC.KeepAlive(argument);
            }
        }
    }
    internal static void FlushReleased() {
        if (Bridge.Released.TryDequeue(out long first)) {
            var released = new List<long> { first };
            while (Bridge.Released.TryDequeue(out long id)) released.Add(id);
            Call(16, 0, null, released);
        }
    }
    internal static object Request(string operation, (string key, object value)[] fields) {
        FlushReleased();
        object key = null, argument = null, targets = null;
        ulong receiver = 0;
        foreach (var field in fields) {
            switch (field.key) {
                case "id": receiver = Convert.ToUInt64(field.value); break;
                case "key": key = field.value; break;
                case "args": case "value": case "other": case "rows": argument = field.value; break;
                case "fields": key = field.value; break;
                case "objects": targets = field.value; break;
                default: throw new InvalidDataException("Invalid native request field");
            }
        }
        if (operation == "global") argument = null;
        if (operation == "read_fields") argument = targets;
        if (operation == "write_fields") argument = new object[] { targets, argument };
        uint code = operation switch {
            "global" => 1, "get" => 2, "member" => 3, "set" => 4, "call" => 5, "invoke" => 6,
            "len" => 7, "bytes" => 8, "values" => 9, "keys" => 10, "equal" => 11,
            "call_many" => 12, "invoke_many" => 13, "read_fields" => 14, "write_fields" => 15,
            _ => throw new InvalidDataException($"Unknown native operation {operation}")
        };
        return Call(code, receiver, key, argument);
    }
}

public static unsafe class NativeExports
{
    public static Func<uint, ulong, nint, nint, int> Open(ulong context, Func<ulong, uint, ulong, nint, nint, nint, int> callback) {
        Bridge.InitializeNative();
        Native.Context = context;
        Native.Engine = callback;
        Native.Enabled = true; Native.Closed = false;
        return Dispatch;
    }
    /// The host sends finished Console lines here.
    public static void Print(string line) => Bridge.Print(line);
    public static void Close() { Bridge.CloseNative(); Native.Closed = true; Native.Enabled = false; Native.Engine = null; }
    static int Dispatch(uint operation, ulong id, nint argumentPointer, nint resultPointer) {
        var argument = (NativeValue*)argumentPointer;
        var result = (NativeValue*)resultPointer;
        *result = default;
        if (operation == 0) {
            if (argument->Owner != 0) { var handle = GCHandle.FromIntPtr(argument->Owner); ((NativeArena)handle.Target).Dispose(); handle.Free(); }
            return 0;
        }
        var arena = NativeArena.Rent();
        try {
            Bridge.CheckThread();
            Native.FlushReleased();
            object value = Native.Read(*argument);
            object returned = operation switch {
                1 => Bridge.RunGame(),
                2 => Bridge.LoadModule((string)value),
                3 => Bridge.CallNativeCallback((long)id, (object[])value),
                4 => Bridge.ReleaseNativeCallbacks((object[])value),
                _ => throw new InvalidDataException("Invalid managed operation")
            };
            bool multiple = operation == 3 && returned is ITuple;
            object encoded = multiple && returned is ITuple tuple
                ? Bridge.EncodeArguments(Enumerable.Range(0, tuple.Length).Select(i => tuple[i])) : Bridge.Encode(returned);
            *result = arena.Result(encoded);
            // A scalar callback result needs no array, unmanaged allocation,
            // GCHandle, or allocator-release transition. Flag only tuple arrays
            // as multiple returns; ordinary arrays remain one Lua table value.
            if (multiple) result->Flags = 1;
            return 0;
        } catch (Exception error) {
            arena.Dispose(); arena = NativeArena.Rent();
            while (error is System.Reflection.TargetInvocationException && error.InnerException != null) error = error.InnerException;
            string message;
            try { message = error.ToString(); } catch (Exception) { message = "Managed C# callback failed"; }
            *result = arena.Result(message);
            return 1;
        }
    }
}
