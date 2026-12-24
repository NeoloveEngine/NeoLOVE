// This assembly contains no game code. Only game assemblies enter collectible
// contexts, so module initializers execute once per game instance.
using System.Collections.Concurrent;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text;

namespace NeoLOVE;

public static unsafe class NativeHost
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Session { public ulong Id; public nint Dispatch; public nint Error; }
    sealed class GameLoadContext : AssemblyLoadContext
    {
        readonly AssemblyDependencyResolver resolver;
        public GameLoadContext(string path) : base(isCollectible: true) { resolver = new(path); }
        protected override Assembly Load(AssemblyName name) {
            // The C# dynamic binder caches calling-context types. A shared
            // binder would keep collectible Game types alive across reloads.
            if (name.Name == "Microsoft.CSharp")
                return LoadFromAssemblyPath(Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "Microsoft.CSharp.dll"));
            string path = resolver.ResolveAssemblyToPath(name);
            return path == null ? null : LoadFromAssemblyPath(path);
        }
        protected override nint LoadUnmanagedDll(string name) {
            string path = resolver.ResolveUnmanagedDllToPath(name);
            return path == null ? 0 : LoadUnmanagedDllFromPath(path);
        }
    }
    sealed record Instance(GameLoadContext Context, Assembly Assembly, Action Cleanup, Action<string> Print, Func<uint, ulong, nint, nint, int> Dispatch);
    static readonly ConcurrentDictionary<ulong, Instance> Instances = new();
    sealed record UnloadedContext(ulong Id, WeakReference Reference);
    static readonly List<UnloadedContext> Unloaded = new();
    static long next;
    /// The game whose code runs on this thread.
    [ThreadStatic] static Instance current;

    /// Console output of games shows in the engine's log. Output of other
    /// threads, which can't call the engine, goes to the terminal.
    sealed class EngineOutput : TextWriter
    {
        [ThreadStatic] static StringBuilder line;
        readonly TextWriter terminal;
        public EngineOutput(TextWriter terminal) { this.terminal = terminal; }
        public override Encoding Encoding => Encoding.UTF8;
        public override void Write(char value) => Write(value.ToString());
        public override void Write(string value) {
            if (current is not { } game) { terminal.Write(value); return; }
            line ??= new();
            foreach (char letter in value ?? "") {
                if (letter == '\n') { string text = line.ToString().TrimEnd('\r'); line.Clear(); game.Print(text); }
                else line.Append(letter);
            }
        }
        public override void Flush() => terminal.Flush();
    }
    static NativeHost() {
        Console.SetOut(new EngineOutput(Console.Out));
        Console.SetError(new EngineOutput(Console.Error));
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void Open(byte* path, ulong engine, nint callback, Session* result) {
        *result = default;
        GameLoadContext context = null;
        try {
            string assemblyPath = Marshal.PtrToStringUTF8((nint)path);
            context = new(assemblyPath);
            using var image = new MemoryStream(File.ReadAllBytes(assemblyPath));
            string pdbPath = Path.ChangeExtension(assemblyPath, ".pdb");
            using var symbols = File.Exists(pdbPath) ? new MemoryStream(File.ReadAllBytes(pdbPath)) : null;
            var assembly = context.LoadFromStream(image, symbols);
            var exports = assembly.GetType("NeoLOVE.NativeExports", throwOnError: true);
            // Keep both directions of the native transition in this permanent
            // assembly. Game assemblies only use managed primitive delegates.
            Func<ulong,uint,ulong,nint,nint,nint,int> engineCall = (ctx, op, target, key, input, output) =>
                ((delegate* unmanaged[Cdecl]<ulong,uint,ulong,nint,nint,nint,int>)callback)(ctx,op,target,key,input,output);
            var dispatch = (Func<uint, ulong, nint, nint, int>)exports.GetMethod("Open").Invoke(null, new object[] { engine, engineCall });
            var cleanup = (Action)exports.GetMethod("Close").CreateDelegate(typeof(Action));
            var print = (Action<string>)exports.GetMethod("Print").CreateDelegate(typeof(Action<string>));
            ulong id = (ulong)Interlocked.Increment(ref next);
            Instances[id] = new(context, assembly, cleanup, print, dispatch);
            *result = new Session { Id = id, Dispatch = (nint)(delegate* unmanaged[Cdecl]<ulong, uint, ulong, nint, nint, int>)&Dispatch };
        } catch (Exception error) {
            try { context?.Unload(); } catch (Exception) { }
            while (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
            string message;
            try { message = error.ToString(); } catch (Exception) { message = "C# host failed to open the game assembly"; }
            result->Error = Marshal.StringToCoTaskMemUTF8(message);
        }
    }
    // Keep the unmanaged entry point outside collectible assemblies. Game
    // delegates use only primitive signature types across the host boundary.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    static int Dispatch(ulong session, uint operation, ulong id, nint input, nint output) {
        var previous = current;
        try { current = Instances[session]; return current.Dispatch(operation, id, input, output); }
        catch (Exception) { return -1; }
        finally { current = previous; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void Close(ulong id, nint error) {
        // No managed exception may cross the native shutdown boundary, even if
        // game code attached a throwing AssemblyLoadContext.Unloading handler.
        try {
            if (error != 0) Marshal.FreeCoTaskMem(error);
            if (Instances.TryRemove(id, out var instance)) {
                lock (Unloaded) {
                    Unloaded.RemoveAll(entry => !entry.Reference.IsAlive);
                    Unloaded.Add(new UnloadedContext(id, new WeakReference(instance.Context, trackResurrection: true)));
                }
                try { instance.Cleanup(); }
                finally { instance.Context.Unload(); }
            }
        } catch (Exception) { }
    }
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static ulong Collect() => CollectClosed(0);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static ulong CollectSession(ulong id) => CollectClosed(id);
    static ulong CollectClosed(ulong id) {
        for (int i = 0; i < 10; i++) { GC.Collect(); GC.WaitForPendingFinalizers(); }
        lock (Unloaded) {
            Unloaded.RemoveAll(entry => !entry.Reference.IsAlive);
            if (id == 0) return (ulong)Unloaded.Count;
            if (Instances.ContainsKey(id)) return 1;
            return (ulong)Unloaded.Count(entry => entry.Id == id);
        }
    }
}
