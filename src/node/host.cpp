// Node/V8 hosting only. Engine values are borrowed tagged data, never pointers
// into the Lua heap. All user-code exceptions are caught before crossing C ABI.
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <node.h>
#include <stdexcept>
#include <string>
#include <thread>
#include <unordered_map>
#include <uv.h>
#include <vector>
using namespace v8;
struct alignas(8) NativeValue {
  uint32_t tag = 0, flags = 0;
  int64_t integer = 0;
  double number = 0;
  const void *data = nullptr;
  size_t length = 0;
  uintptr_t owner = 0;
};
static_assert(sizeof(NativeValue) == (sizeof(void *) == 8 ? 48 : 40));
using Engine = int (*)(uint64_t, uint32_t, uint64_t, const NativeValue *,
                       const NativeValue *, NativeValue *);
using Dispatch = int (*)(uint64_t, uint32_t, uint64_t, const NativeValue *,
                         NativeValue *);
struct Session {
  uint64_t id = 0;
  uintptr_t dispatch = 0;
  char *error = nullptr;
};
struct JsThrown {};
struct Arena {
  std::vector<std::unique_ptr<char[]>> bytes;
  std::vector<std::unique_ptr<NativeValue[]>> arrays;
  NativeValue text(const char *data, size_t size, uint32_t tag = 4) {
    auto storage = std::make_unique<char[]>(size);
    if (size)
      std::memcpy(storage.get(), data, size);
    NativeValue result;
    result.tag = tag;
    result.data = storage.get();
    result.length = size;
    bytes.push_back(std::move(storage));
    return result;
  }
  NativeValue array(size_t count, uint32_t tag = 6) {
    auto storage = std::make_unique<NativeValue[]>(count);
    NativeValue result;
    result.tag = tag;
    result.data = storage.get();
    result.length = count;
    arrays.push_back(std::move(storage));
    return result;
  }
  static NativeValue finish(Arena &&arena, NativeValue value) {
    // Primitive results own no storage. Move only populated arenas to the
    // heap; moving their vectors preserves all encoded buffer addresses.
    if (!arena.bytes.empty() || !arena.arrays.empty())
      value.owner = reinterpret_cast<uintptr_t>(new Arena(std::move(arena)));
    return value;
  }
};
struct Instance;
struct Reference {
  Instance *instance;
  uint64_t id;
  Global<Value> value;
};
struct Instance {
  uint64_t context;
  Engine engine;
  bool stopped = false;
  std::thread::id thread = std::this_thread::get_id();
  std::unique_ptr<node::CommonEnvironmentSetup> setup;
  Global<Function> dispatch;
  Global<Function> reference;
  Global<Function> callback_function;
  Global<Function> encode;
  std::unordered_map<uint64_t, Global<Function>> callbacks;
  std::unordered_map<uint64_t, std::unique_ptr<Reference>> references;
  std::vector<uint64_t> redundant_references;
};
static node::MultiIsolatePlatform *platform = nullptr;
static std::mutex sessions_mutex;
static std::unordered_map<uint64_t, std::shared_ptr<Instance>> sessions;
static uint64_t next_session = 1;
static Local<String> str(Isolate *iso, const char *text, size_t size) {
  if (size > static_cast<size_t>(INT32_MAX))
    throw std::runtime_error("Node string exceeds maximum size");
  Local<String> result;
  if (!String::NewFromUtf8(iso, text ? text : "", NewStringType::kNormal,
                           static_cast<int>(size))
           .ToLocal(&result))
    throw JsThrown{};
  return result;
}
static Local<String> str(Isolate *iso, const char *text) {
  return str(iso, text, std::strlen(text));
}
static Local<Value> get(Local<Context> ctx, Local<Object> value,
                        const char *key) {
  Local<Value> result;
  if (!value->Get(ctx, str(ctx->GetIsolate(), key)).ToLocal(&result))
    throw JsThrown{};
  return result;
}
static Local<Value> item(Local<Context> ctx, Local<Object> value,
                         uint32_t index) {
  Local<Value> result;
  if (!value->Get(ctx, index).ToLocal(&result))
    throw JsThrown{};
  return result;
}
static void put(Local<Context> ctx, Local<Object> obj, const char *name,
                Local<Value> value) {
  if (!obj->CreateDataProperty(ctx, str(ctx->GetIsolate(), name), value)
           .FromMaybe(false))
    throw JsThrown{};
}
static std::string utf8(Isolate *iso, Local<Value> value) {
  String::Utf8Value text(iso, value);
  if (!*text)
    throw JsThrown{};
  return std::string(*text, text.length());
}
static NativeValue from_js(Local<Context> ctx, Local<Value> value, Arena &arena,
                           unsigned depth = 0) {
  if (depth > 256)
    throw std::runtime_error("Native argument nesting exceeds 256 levels");
  auto iso = ctx->GetIsolate();
  NativeValue result;
  if (value->IsNullOrUndefined())
    return result;
  if (value->IsBoolean()) {
    result.tag = 1;
    result.integer = value->BooleanValue(iso);
    return result;
  }
  if (value->IsInt32()) {
    result.tag = 2;
    result.integer = value.As<Int32>()->Value();
    return result;
  }
  if (value->IsNumber()) {
    auto number = value.As<Number>()->Value();
    if (std::isfinite(number) && std::trunc(number) == number &&
        std::abs(number) <= 9007199254740991.0 &&
        !(number == 0 && std::signbit(number))) {
      result.tag = 2;
      result.integer = static_cast<int64_t>(number);
    } else {
      result.tag = 3;
      result.number = number;
    }
    return result;
  }
  if (value->IsString()) {
    auto text = utf8(iso, value);
    return arena.text(text.data(), text.size());
  }
  if (value->IsUint8Array()) {
    auto view = value.As<Uint8Array>();
    auto backing = view->Buffer()->GetBackingStore();
    return arena.text(view->ByteLength()
                          ? static_cast<const char *>(backing->Data()) +
                                view->ByteOffset()
                          : "",
                      view->ByteLength(), 7);
  }
  if (value->IsArray()) {
    auto array = value.As<Array>();
    result = arena.array(array->Length());
    auto data = const_cast<NativeValue *>(
        static_cast<const NativeValue *>(result.data));
    for (uint32_t i = 0; i < array->Length(); ++i)
      data[i] = from_js(ctx, item(ctx, array, i), arena, depth + 1);
    return result;
  }
  if (!value->IsObject())
    throw std::runtime_error("Unsupported native Node argument");
  auto object = value.As<Object>();
  auto ref = get(ctx, object, "ref");
  if (!ref->IsUndefined()) {
    result.tag = 5;
    result.integer = static_cast<int64_t>(ref->IntegerValue(ctx).FromMaybe(0));
    return result;
  }
  auto callback = get(ctx, object, "callback");
  if (!callback->IsUndefined()) {
    result.tag = 9;
    result.integer = callback->IntegerValue(ctx).FromMaybe(0);
    return result;
  }
  auto dict = get(ctx, object, "dict");
  if (dict->IsArray()) {
    auto pairs = dict.As<Array>();
    result = arena.array(static_cast<size_t>(pairs->Length()) * 2, 8);
    auto data = const_cast<NativeValue *>(
        static_cast<const NativeValue *>(result.data));
    for (uint32_t i = 0; i < pairs->Length(); ++i) {
      auto pair = item(ctx, pairs, i);
      if (!pair->IsArray() || pair.As<Array>()->Length() != 2)
        throw std::runtime_error("Invalid native Node record");
      data[i * 2] =
          from_js(ctx, item(ctx, pair.As<Array>(), 0), arena, depth + 1);
      data[i * 2 + 1] =
          from_js(ctx, item(ctx, pair.As<Array>(), 1), arena, depth + 1);
    }
    return result;
  }
  throw std::runtime_error("Invalid native Node descriptor");
}
// The weak handle belongs to this isolate; removing it must not enter Lua/JS
// from V8's GC callback. The JS finalizer releases the proxy's base lease later.
static void collected_reference(const WeakCallbackInfo<Reference> &info) {
  auto reference = info.GetParameter();
  auto instance = reference->instance;
  auto id = reference->id;
  reference->value.Reset();
  instance->references.erase(id);
}
static Local<Value> to_js(Local<Context> ctx, const NativeValue &value,
                          Instance *instance) {
  auto iso = ctx->GetIsolate();
  switch (value.tag) {
  case 0:
    return Null(iso);
  case 1:
    return Boolean::New(iso, value.integer != 0);
  case 2:
    return Number::New(iso, static_cast<double>(value.integer));
  case 3:
    return Number::New(iso, value.number);
  case 4:
    return str(iso, static_cast<const char *>(value.data), value.length);
  case 5: {
    const auto id = static_cast<uint64_t>(value.integer);
    auto cached = instance->references.find(id);
    if (cached != instance->references.end()) {
      auto result = cached->second->value.Get(iso);
      instance->redundant_references.push_back(id);
      return result;
    }
    Local<Value> args[] = {Number::New(iso, static_cast<double>(value.integer)),
                           Integer::NewFromUnsigned(iso, value.flags)};
    Local<Value> result;
    if (!instance->reference.Get(iso)
             ->Call(ctx, Undefined(iso), 2, args)
             .ToLocal(&result))
      throw JsThrown{};
    auto reference = std::make_unique<Reference>();
    reference->instance = instance;
    reference->id = id;
    reference->value.Reset(iso, result);
    auto pointer = reference.get();
    instance->references.emplace(id, std::move(reference));
    pointer->value.SetWeak(pointer, collected_reference, WeakCallbackType::kParameter);
    return result;
  }
  case 6: {
    if (value.length > INT32_MAX)
      throw std::runtime_error("Native Node array exceeds maximum size");
    auto array = Array::New(iso, static_cast<int>(value.length));
    auto data = static_cast<const NativeValue *>(value.data);
    for (size_t i = 0; i < value.length; ++i)
      if (!array
               ->CreateDataProperty(ctx, static_cast<uint32_t>(i),
                                    to_js(ctx, data[i], instance))
               .FromMaybe(false))
        throw JsThrown{};
    return array;
  }
  case 7: {
    auto buffer = ArrayBuffer::New(iso, value.length);
    if (value.length)
      std::memcpy(buffer->GetBackingStore()->Data(), value.data, value.length);
    return Uint8Array::New(buffer, 0, value.length);
  }
  default:
    throw std::runtime_error("Invalid native engine result tag");
  }
}
struct RustResult {
  Instance *instance;
  NativeValue value;
  ~RustResult() {
    if (value.owner) {
      NativeValue ignored;
      instance->engine(instance->context, 0, 0, nullptr, &value, &ignored);
    }
  }
};
// Swap the batch out before entering Rust: dropping a released Lua value can
// reenter Node and append a new batch. Keep all borrowed input storage stable.
static void flush_references(Instance *instance) {
  if (instance->redundant_references.empty()) return;
  std::vector<uint64_t> pending;
  pending.swap(instance->redundant_references);
  std::vector<NativeValue> values(pending.size());
  for (size_t i = 0; i < pending.size(); ++i) {
    values[i].tag = 2;
    values[i].integer = static_cast<int64_t>(pending[i]);
  }
  NativeValue input;
  input.tag = 6;
  input.data = values.data();
  input.length = values.size();
  RustResult result{instance, {}};
  const int status = instance->engine(instance->context, 16, 0, nullptr, &input,
                                      &result.value);
  if (instance->redundant_references.empty() &&
      instance->redundant_references.capacity() < pending.capacity()) {
    pending.clear();
    pending.swap(instance->redundant_references);
  }
  if (status) {
    if (result.value.tag == 4)
      throw std::runtime_error(std::string(static_cast<const char *>(result.value.data),
                                            result.value.length));
    throw std::runtime_error("Native reference release failed");
  }
}
static void engine_request(const FunctionCallbackInfo<Value> &args) {
  auto iso = args.GetIsolate();
  auto ctx = iso->GetCurrentContext();
  auto instance = static_cast<Instance *>(args.Data().As<External>()->Value());
  try {
    if (instance->thread != std::this_thread::get_id())
      throw std::runtime_error("Engine calls must run on the gameplay thread");
    if (args.Length() != 4)
      throw std::runtime_error("Invalid native engine request");
    if (instance->redundant_references.size() >= 128) flush_references(instance);
    Arena arena;
    NativeValue key;
    char key_bytes[256];
    // Keys are borrowed only for the synchronous engine call. Preserve UTF-8
    // replacement and embedded-NUL semantics without an arena allocation.
    if (args[2]->IsString()) {
      auto text = args[2].As<String>();
#if V8_MAJOR_VERSION >= 13
      const size_t length = text->Utf8LengthV2(iso);
#else
      const size_t length = static_cast<size_t>(text->Utf8Length(iso));
#endif
      if (length <= sizeof(key_bytes)) {
#if V8_MAJOR_VERSION >= 13
        text->WriteUtf8V2(iso, key_bytes, sizeof(key_bytes),
                          String::WriteFlags::kReplaceInvalidUtf8);
#else
        text->WriteUtf8(iso, key_bytes, sizeof(key_bytes), nullptr,
                        String::NO_NULL_TERMINATION | String::REPLACE_INVALID_UTF8);
#endif
        key.tag = 4;
        key.data = key_bytes;
        key.length = length;
      } else key = from_js(ctx, args[2], arena);
    } else key = from_js(ctx, args[2], arena);
    NativeValue input;
    NativeValue small_args[8];
    if (args[3]->IsArray() && args[3].As<Array>()->Length() <= 8) {
      auto array = args[3].As<Array>();
      for (uint32_t i = 0; i < array->Length(); ++i)
        small_args[i] = from_js(ctx, item(ctx, array, i), arena);
      input.tag = 6;
      input.data = small_args;
      input.length = array->Length();
    } else input = from_js(ctx, args[3], arena);
    RustResult result{instance, {}};
    auto code = args[0]->Uint32Value(ctx).FromMaybe(0);
    auto id = args[1]->IntegerValue(ctx).FromMaybe(0);
    int status =
        instance->engine(instance->context, code, static_cast<uint64_t>(id),
                         &key, &input, &result.value);
    auto returned = to_js(ctx, result.value, instance);
    if (status)
      iso->ThrowException(Exception::Error(returned.As<String>()));
    else
      args.GetReturnValue().Set(returned);
  } catch (const JsThrown &) {
  } catch (const std::exception &error) {
    iso->ThrowException(Exception::Error(str(iso, error.what())));
  }
}
static std::string exception(Local<Context> ctx, TryCatch &caught) {
  if (caught.HasTerminated())
    return "Node runtime stopped";
  Local<Value> stack;
  if (caught.StackTrace(ctx).ToLocal(&stack) && stack->IsString())
    return utf8(ctx->GetIsolate(), stack);
  if (!caught.Exception().IsEmpty())
    return utf8(ctx->GetIsolate(), caught.Exception());
  return "Node callback failed";
}
static int dispatch(uint64_t session, uint32_t operation, uint64_t id,
                    const NativeValue *input, NativeValue *output) {
  *output = {};
  if (operation == 0) {
    if (input && input->owner)
      delete reinterpret_cast<Arena *>(input->owner);
    return 0;
  }
  std::shared_ptr<Instance> instance;
  {
    std::lock_guard<std::mutex> lock(sessions_mutex);
    auto it = sessions.find(session);
    if (it == sessions.end())
      return -1;
    instance = it->second;
  }
  if (instance->thread != std::this_thread::get_id() || instance->stopped)
    return -1;
  auto iso = instance->setup->isolate();
  Locker locker(iso);
  Isolate::Scope scope(iso);
  HandleScope handles(iso);
  auto ctx = instance->setup->context();
  Context::Scope context(ctx);
  // Catch synchronous game errors inside Node's callback scope so they return
  // to the engine rather than becoming uncaught process-level exceptions.
  node::CallbackScope callbacks(instance->setup->env(), ctx->Global(), {0, 0});
  TryCatch caught(iso);
  Arena arena;
  try {
    if (operation == 5) {
      flush_references(instance.get());
      uv_run(instance->setup->event_loop(), UV_RUN_NOWAIT);
      platform->DrainTasks(iso);
      if (caught.HasCaught() || instance->stopped)
        throw JsThrown{};
    }
    Local<Value> value;
    if (operation == 3 && input && input->tag == 6) {
      // Resolve each stable callback registration once. The JS registry and
      // this strong handle are released together by operation 4.
      auto found = instance->callbacks.find(id);
      if (found == instance->callbacks.end()) {
        Local<Value> key = Number::New(iso, static_cast<double>(id));
        Local<Value> callback;
        if (!instance->callback_function.Get(iso)->Call(ctx, Undefined(iso), 1, &key).ToLocal(&callback))
          throw JsThrown{};
        if (!callback->IsFunction()) throw std::runtime_error("Native Node callback expired");
        found = instance->callbacks.emplace(id, Global<Function>(iso, callback.As<Function>())).first;
      }
      if (input->length > INT32_MAX) throw std::runtime_error("Native callback argument list exceeds maximum size");
      Local<Value> small[8];
      std::vector<Local<Value>> large;
      Local<Value> *argv = small;
      if (input->length > 8) { large.resize(input->length); argv = large.data(); }
      auto values = static_cast<const NativeValue *>(input->data);
      for (size_t i = 0; i < input->length; ++i)
        argv[i] = to_js(ctx, values[i], instance.get());
      if (!found->second.Get(iso)->Call(ctx, Undefined(iso), static_cast<int>(input->length), argv).ToLocal(&value))
        throw JsThrown{};
      // Scalar lifecycle results need no JS descriptor encoding. Complex
      // results keep the shared encoder's identity, cycle and Promise checks.
      if (!(value->IsNullOrUndefined() || value->IsBoolean() || value->IsNumber() ||
            value->IsString() || value->IsUint8Array())) {
        Local<Value> argument = value;
        if (!instance->encode.Get(iso)->Call(ctx, Undefined(iso), 1, &argument).ToLocal(&value))
          throw JsThrown{};
      }
    } else {
      if (operation == 4 && input && input->tag == 6) {
        auto ids = static_cast<const NativeValue *>(input->data);
        for (size_t i = 0; i < input->length; ++i)
          instance->callbacks.erase(static_cast<uint64_t>(ids[i].integer));
      }
      Local<Value> argv[] = {Integer::NewFromUnsigned(iso, operation),
                             Number::New(iso, static_cast<double>(id)),
                             input ? to_js(ctx, *input, instance.get())
                                   : Null(iso).As<Value>()};
      if (!instance->dispatch.Get(iso)
               ->Call(ctx, ctx->Global(), 3, argv)
               .ToLocal(&value))
        throw JsThrown{};
    }
    auto encoded = from_js(ctx, value, arena);
    *output = Arena::finish(std::move(arena), encoded);
    return 0;
  } catch (const JsThrown &) {
    auto message = exception(ctx, caught);
    auto value = arena.text(message.data(), message.size());
    *output = Arena::finish(std::move(arena), value);
    return 1;
  } catch (const std::exception &error) {
    auto value = arena.text(error.what(), std::strlen(error.what()));
    *output = Arena::finish(std::move(arena), value);
    return 1;
  }
}
extern "C" int neolove_node_initialize(char **error) {
  try {
    auto initialized = node::InitializeOncePerProcess(
        {"neolove"},
        {node::ProcessInitializationFlags::kNoInitializeV8,
         node::ProcessInitializationFlags::kNoInitializeNodeV8Platform,
         node::ProcessInitializationFlags::kNoStdioInitialization,
         node::ProcessInitializationFlags::kNoDefaultSignalHandling,
         node::ProcessInitializationFlags::kDisableNodeOptionsEnv,
         node::ProcessInitializationFlags::kNoAdjustResourceLimits,
         node::ProcessInitializationFlags::kNoParseGlobalDebugVariables});
    if (initialized->early_return() || !initialized->errors().empty())
      throw std::runtime_error(initialized->errors().empty()
                                   ? "Node initialization failed"
                                   : initialized->errors().front());
    platform = node::MultiIsolatePlatform::Create(4).release();
    V8::InitializePlatform(platform);
    V8::Initialize();
    return 0;
  } catch (const std::exception &failure) {
    *error = strdup(failure.what());
    return 1;
  }
}
extern "C" void neolove_node_open(const char *root, const char *bootstrap,
                                  uint64_t context, uintptr_t callback,
                                  Session *output) {
  *output = {};
  auto instance = std::make_shared<Instance>();
  instance->context = context;
  instance->engine = reinterpret_cast<Engine>(callback);
  try {
    std::vector<std::string> errors;
    auto flags = static_cast<node::EnvironmentFlags::Flags>(
        node::EnvironmentFlags::kTrackUnmanagedFds |
        node::EnvironmentFlags::kNoCreateInspector |
        node::EnvironmentFlags::kNoStartDebugSignalHandler);
    instance->setup = node::CommonEnvironmentSetup::Create(
        platform, &errors, std::vector<std::string>{"neolove"},
        std::vector<std::string>{}, flags);
    if (!instance->setup)
      throw std::runtime_error(
          errors.empty() ? "Node environment creation failed" : errors.front());
    auto iso = instance->setup->isolate();
    {
      Locker locker(iso);
      Isolate::Scope scope(iso);
      HandleScope handles(iso);
      auto ctx = instance->setup->context();
      Context::Scope context_scope(ctx);
      TryCatch caught(iso);
      node::SetProcessExitHandler(instance->setup->env(),
                                  [weak = std::weak_ptr<Instance>(instance)](
                                      node::Environment *env, int) {
                                    if (auto instance = weak.lock())
                                      instance->stopped = true;
                                    node::Stop(env);
                                  });
      auto native = Object::New(iso);
      put(ctx, native, "request",
          Function::New(ctx, engine_request, External::New(iso, instance.get()))
              .ToLocalChecked());
      put(ctx, native, "root", str(iso, root));
      put(ctx, ctx->Global(), "__neoloveNative", native);
      if (node::LoadEnvironment(instance->setup->env(), bootstrap).IsEmpty())
        throw std::runtime_error(exception(ctx, caught));
      auto fn = get(ctx, ctx->Global(), "__neoloveDispatch");
      if (!fn->IsFunction())
        throw std::runtime_error("Node bootstrap dispatch missing");
      instance->dispatch.Reset(iso, fn.As<Function>());
      auto reference = get(ctx, native, "reference");
      if (!reference->IsFunction())
        throw std::runtime_error("Node bootstrap reference codec missing");
      instance->reference.Reset(iso, reference.As<Function>());
      auto callback = get(ctx, native, "callback_function");
      auto encode = get(ctx, native, "encode");
      if (!callback->IsFunction() || !encode->IsFunction())
        throw std::runtime_error("Node bootstrap callback codec missing");
      instance->callback_function.Reset(iso, callback.As<Function>());
      instance->encode.Reset(iso, encode.As<Function>());
      ctx->Global()
          ->Delete(ctx, str(iso, "__neoloveDispatch"))
          .FromMaybe(false);
    }
    std::lock_guard<std::mutex> lock(sessions_mutex);
    output->id = next_session++;
    output->dispatch = reinterpret_cast<uintptr_t>(&dispatch);
    sessions.emplace(output->id, instance);
  } catch (const std::exception &error) {
    output->error = strdup(error.what());
    if (instance->setup)
      node::Stop(instance->setup->env());
  } catch (...) {
    output->error = strdup("Node bootstrap failed");
    if (instance->setup)
      node::Stop(instance->setup->env());
  }
}
extern "C" void neolove_node_close(uint64_t session) {
  std::shared_ptr<Instance> instance;
  {
    std::lock_guard<std::mutex> lock(sessions_mutex);
    auto it = sessions.find(session);
    if (it == sessions.end())
      return;
    instance = it->second;
    sessions.erase(it);
  }
  auto iso = instance->setup->isolate();
  {
    Locker locker(iso);
    Isolate::Scope scope(iso);
    instance->dispatch.Reset();
    instance->reference.Reset();
    instance->callback_function.Reset();
    instance->encode.Reset();
    instance->callbacks.clear();
    instance->references.clear();
    node::Stop(instance->setup->env());
  }
}
extern "C" void neolove_node_error_free(char *error) { std::free(error); }
