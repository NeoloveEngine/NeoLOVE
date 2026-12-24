// Keep worker implementation names out of the game module global scope.
(() => {
// Use the same proxy, module and callback semantics for native and worker V8.
const native = globalThis.__neoloveNative;
if (native) delete globalThis.__neoloveNative;
// V8 via Node.js. Synchronous reentrant RPC keeps engine callbacks ordered.
// Redirect the public stream before Node initializes its stdout pipe handle.
// Initializing that stream makes fd 1 nonblocking on Unix, which can interrupt
// a synchronous protocol write halfway through a large UTF-8 message.
Object.defineProperty(process, 'stdout', {configurable: true, enumerable: true, get: () => process.stderr});
const fs = require('node:fs');
const path = require('node:path');
const util = require('node:util');
// The native version also resolves Windows' short (`RUNNER~1`) names, but does
// not support every kind of drive.
function realPath(file) {
    try { return fs.realpathSync.native(file); } catch { return fs.realpathSync(file); }
}
const projectRoot = realPath(native?.root || process.cwd());
const projectRequire = require('node:module').createRequire(path.join(projectRoot, '__neolove.cjs'));
const callbacks = new Map();
const refs = new WeakMap();
const boundMethods = new WeakMap();
const released = [];
const objects = new Map();
const shapes = new Map();
const namespaces = new WeakSet();
const globalCache = new Map();
const finalizer = new FinalizationRegistry(({id, identity}) => {
    released.push(id);
    if (native) shapes.delete(identity);
    if (!native && !objects.get(identity)?.deref()) objects.delete(identity);
});
let nextCallback = 1;
let retryPause;
function waitForPipe(error) {
    if (error.code === 'EINTR') return;
    if (error.code !== 'EAGAIN' && error.code !== 'EWOULDBLOCK') throw error;
    // A preload or another library can still mark a descriptor nonblocking.
    // Retain the partial-message offset instead of writing an error envelope
    // into the middle of it. The engine keeps draining its end of the pipe.
    retryPause ??= new Int32Array(new SharedArrayBuffer(4));
    Atomics.wait(retryPause, 0, 0, 1);
}
// The engine usually answers within microseconds. Trying a few nonblocking reads
// (about 50 us) is much faster than being put to sleep and woken again. Opening
// the pipe anew leaves descriptor 0 itself blocking.
let eagerInput = null;
if (!native && process.platform === 'linux' && require('node:os').availableParallelism() > 1) {
    try { eagerInput = fs.openSync('/proc/self/fd/0', fs.constants.O_RDONLY | fs.constants.O_NONBLOCK); }
    catch { /* Blocking reads work too. */ }
}
function readEagerly() {
    if (eagerInput === null) return -1;
    const limit = Error.stackTraceLimit;
    Error.stackTraceLimit = 0;
    try {
        for (let attempt = 0; attempt < 25; attempt++) {
            try { return fs.readSync(eagerInput, pending, pendingEnd, pending.length - pendingEnd); }
            catch (error) {
                if (error.code !== 'EAGAIN') { eagerInput = null; return -1; }
            }
        }
        return -1;
    } finally { Error.stackTraceLimit = limit; }
}
let pending = Buffer.allocUnsafe(65536);
let pendingStart = 0, pendingEnd = 0, scanStart = 0;
function read() {
    while (true) {
        // Scan only new bytes. Repeatedly concatenating and rescanning the
        // entire prefix made fragmented large replies quadratic in their size.
        const newline = pending.subarray(scanStart, pendingEnd).indexOf(10);
        if (newline >= 0) {
            const end = scanStart + newline;
            const line = pending.toString('utf8', pendingStart, end);
            pendingStart = scanStart = end + 1;
            if (pendingStart === pendingEnd) {
                // Keep capacity for repeated large transfers, but release it
                // once traffic returns to small messages.
                if (pending.length > 1048576 && pendingEnd < 65536) pending = Buffer.allocUnsafe(65536);
                pendingStart = pendingEnd = scanStart = 0;
            }
            return JSON.parse(line);
        }
        scanStart = pendingEnd;
        if (pendingEnd === pending.length) {
            if (pendingStart) {
                pending.copyWithin(0, pendingStart, pendingEnd);
                pendingEnd -= pendingStart;
                scanStart -= pendingStart;
                pendingStart = 0;
            } else {
                const grown = Buffer.allocUnsafe(pending.length * 2);
                pending.copy(grown, 0, 0, pendingEnd);
                pending = grown;
            }
        }
        let count = readEagerly();
        if (count < 0) try { count = fs.readSync(0, pending, pendingEnd, pending.length - pendingEnd); }
        catch (error) { waitForPipe(error); continue; }
        if (!count) throw new Error('NeoLOVE engine stopped');
        pendingEnd += count;
    }
}
function send(message) {
    if (message.op === 'result') message = ['result', message.value ?? null, message.error ?? null];
    if (released.length) {
        if (Array.isArray(message)) message[message[0] === 'result' ? 3 : 4] = released.splice(0);
        else message.release = released.splice(0);
    }
    const bytes = Buffer.from(JSON.stringify(message) + '\n');
    let offset = 0;
    while (offset < bytes.length) {
        try { offset += fs.writeSync(1, bytes, offset); }
        catch (error) { waitForPipe(error); }
    }
}
function encode(value, seen) {
    const firstCallback = nextCallback;
    try { return encodeValue(value, seen); }
    catch (error) {
        for (let id = firstCallback; id < nextCallback; id++) callbacks.delete(id);
        throw error;
    }
}
function encodeArguments(values) {
    const firstCallback = nextCallback;
    try { return values.map(value => encode(value)); }
    catch (error) {
        for (let id = firstCallback; id < nextCallback; id++) callbacks.delete(id);
        throw error;
    }
}
function encodeValue(value, seen) {
    if (value == null) return null;
    if (refs.has(value)) return {ref: refs.get(value)};
    if (typeof value === 'function') {
        const id = nextCallback++;
        callbacks.set(id, value);
        return {callback: id};
    }
    if (typeof value === 'number') return native || Number.isFinite(value) ? value : {float: Number.isNaN(value) ? 'NaN' : value > 0 ? 'inf' : '-inf'};
    if (typeof value === 'string' || typeof value === 'boolean') return value;
    if (value instanceof Uint8Array) return native ? value : {bytes: Buffer.from(value).toString('base64')};
    if (typeof value !== 'object') throw new TypeError('Unsupported engine value: ' + typeof value);
    if (typeof value.then === 'function') throw new TypeError('Engine callbacks must be synchronous; Promises are not supported');
    if (!seen) seen = new Set();
    if (seen.has(value)) throw new TypeError('Cyclic engine argument');
    seen.add(value);
    const result = Array.isArray(value) ? value.map(item => encode(item, seen)) :
        {dict: Object.entries(value).map(([key, item]) => [key, encode(item, seen)])};
    seen.delete(value);
    return result;
}
const nativeOperations = {global: 1, get: 2, member: 3, set: 4, call: 5, invoke: 6,
    len: 7, bytes: 8, values: 9, keys: 10, equal: 11, call_many: 12, invoke_many: 13,
    read_fields: 14, write_fields: 15, shape: 17, globals: 18};
// The native codec returns complete JS values, including references and nested
// arrays. Hot operations can bypass worker envelopes and descriptor decoding.
function nativeRequest(operation, id, key, argument) {
    if (released.length >= 128) native.request(16, 0, null, released.splice(0));
    return native.request(operation, id, key, argument);
}
function engineKey(key) {
    const first = key.charCodeAt(0);
    return first >= 48 && first <= 57 && /^(0|[1-9][0-9]*)$/.test(key) ? Number(key) : key;
}
function request(op, fields = {}) {
    if (native) {
        let id = fields.id || 0, key = fields.key ?? null;
        let argument = fields.args ?? fields.value ?? fields.other ?? fields.rows ?? null;
        if (op === 'shape') id = fields.shape;
        if (op === 'read_fields') { key = fields.fields; argument = fields.objects; }
        if (op === 'write_fields') { key = fields.fields; argument = [fields.objects, fields.rows]; }
        return nativeRequest(nativeOperations[op], id, key, argument);
    }
    if (op === 'get' || op === 'member' || op === 'set' || op === 'call' || op === 'invoke') {
        send([op, fields.id, fields.key ?? null, op === 'set' ? fields.value : (fields.args ?? null)]);
    } else send({op, ...fields});
    while (true) {
        const message = read();
        if (Array.isArray(message) && message[0] === 'result') {
            if (message[2] != null) throw new Error(message[2]);
            return decode(message[1]);
        }
        if (message.op === 'result') {
            if (message.error) throw new Error(message.error);
            return decode(message.value);
        }
        respond(message);
    }
}
// Names the engine reports as bound methods for one object shape. Objects
// that share a shape - every entity, every component - share one cached set.
function methodsFor(shape) {
    let names = shapes.get(shape);
    if (!names) shapes.set(shape, names = new Set(request('shape', {shape})));
    return names;
}
function proxy(id, kind, identity, shape) {
    if (!native) {
        const cached = objects.get(identity)?.deref();
        if (cached) {
            released.push(id);
            return cached;
        }
    }
    const methods = new Map();
    let methodNames;
    const call = native ? (...args) => nativeRequest(5, id, null, encodeArguments(args))
        : (...args) => request('call', {id, args: encodeArguments(args)});
    const value = new Proxy(call, {
        get(target, key) {
            if (key === 'then') return undefined;
            if (key === Symbol.toPrimitive) return () => `<NeoLOVE ${kind} #${id}>`;
            if (key === Symbol.iterator) return function* () {
                if (kind === 'buffer') { yield* (native ? nativeRequest(8, id, null, null) : request('bytes', {id})); return; }
                // One request for the whole sequence; reading element by element
                // cost a round trip per item.
                yield* (native ? nativeRequest(9, id, null, null) : request('values', {id}));
            };
            if (typeof key === 'symbol') return undefined;
            const index = engineKey(key);
            // Resolving a method and then calling it cost two round trips and a
            // temporary handle. The engine reports which names are methods, so
            // the lookup folds into the call.
            if (shape !== undefined && (methodNames ??= methodsFor(shape)).has(key)) {
                let bound = methods.get(key);
                if (!bound) {
                    bound = native ? (...args) => nativeRequest(6, id, key, encodeArguments(args))
                        : (...args) => request('invoke', {id, key, args: encodeArguments(args)});
                    methods.set(key, bound);
                    boundMethods.set(bound, {receiver: value, key});
                }
                return bound;
            }
            return native ? nativeRequest(3, id, index, null) : request('member', {id, key: index});
        },
        set(target, key, value) {
            const index = engineKey(key);
            if (native) nativeRequest(4, id, index, encode(value));
            else request('set', {id, key: index, value: encode(value)});
            return true;
        }
    });
    if (kind === 'namespace') namespaces.add(value);
    refs.set(value, id);
    if (!native) objects.set(identity, new WeakRef(value));
    finalizer.register(value, {id, identity});
    return value;
}
// Reading a global used to cost a round trip on every access. Namespace
// tables are the engine's own API tables, captured before project code runs
// and never replaced, so one is bound for the rest of the session.
function engineGlobal(key) {
    if (globalCache.has(key)) return globalCache.get(key);
    const value = native ? nativeRequest(1, 0, key, null) : request('global', {key});
    if (namespaces.has(value)) globalCache.set(key, value);
    return value;
}
function decode(value) {
    if (!value || typeof value !== 'object') return value;
    if (native && value instanceof Uint8Array) return value;
    if (Array.isArray(value)) return value.map(decode);
    if ('ref' in value) return proxy(value.ref, value.kind, value.identity, value.shape);
    if ('bytes' in value) return typeof value.bytes === 'string' ? new Uint8Array(Buffer.from(value.bytes, 'base64')) : Uint8Array.from(value.bytes);
    if ('float' in value) return value.float === 'inf' ? Infinity : value.float === '-inf' ? -Infinity : NaN;
    if ('results' in value) return value.results.length < 2 ? decode(value.results[0]) : value.results.map(decode);
    if ('items' in value) return value.items.map(decode);
    throw new Error('Invalid engine response');
}
function argumentRows(rows) {
    rows = Array.from(rows);
    if (rows.some(row => !Array.isArray(row))) throw new TypeError('Each bulk argument row must be an array');
    const firstCallback = nextCallback;
    try { return rows.map(encodeArguments); }
    catch (error) {
        for (let id = firstCallback; id < nextCallback; id++) callbacks.delete(id);
        throw error;
    }
}
function invokeMany(receiver, name, rows) {
    if (!refs.has(receiver) || typeof name !== 'string') throw new TypeError('invokeMany requires an engine receiver and member name');
    return request('invoke_many', {id: refs.get(receiver), key: name, rows: argumentRows(rows)});
}
function callMany(fn, rows) {
    const bound = boundMethods.get(fn);
    if (bound) return invokeMany(bound.receiver, bound.key, rows);
    if (!refs.has(fn)) throw new TypeError('callMany requires an engine function');
    return request('call_many', {id: refs.get(fn), rows: argumentRows(rows)});
}
function fieldTargets(objects, fields) {
    objects = Array.from(objects);
    fields = Array.from(fields);
    if (objects.some(object => !refs.has(object))) throw new TypeError('Field batches require engine objects');
    if (fields.some(field => typeof field !== 'string')) throw new TypeError('Field names must be strings');
    return {objects, fields};
}
function readFields(objects, fields) {
    ({objects, fields} = fieldTargets(objects, fields));
    return request('read_fields', {objects: objects.map(object => refs.get(object)), fields});
}
function writeFields(objects, fields, rows) {
    ({objects, fields} = fieldTargets(objects, fields));
    rows = Array.from(rows);
    if (rows.length !== objects.length || rows.some(row => !Array.isArray(row) || row.length !== fields.length)) {
        throw new TypeError('Field write dimensions must match objects and field names');
    }
    return request('write_fields', {objects: objects.map(object => refs.get(object)), fields, rows: argumentRows(rows)});
}
// Keep ordinary object exports compatible. Only opt-in lifecycle methods
// bind the per-attachment state, never the shared module definition.
function component(definition) {
    if (!definition || typeof definition.update !== 'function')
        throw new TypeError('neolove.component expects an update(dt) method');
    const result = {...definition};
    const {awake, update, destroy} = definition;
    result.update = (_entity, state, dt) => update.call(state, dt);
    if (typeof awake === 'function') result.awake = (_entity, state) => awake.call(state);
    if (typeof destroy === 'function') result.destroy = (_entity, state) => destroy.call(state);
    return result;
}

function dispatch(message) {
    if (Array.isArray(message)) {
        if (message[0] !== 'callback') throw new Error('Invalid compact engine message');
        for (const id of message[3]) callbacks.delete(id);
        return callbacks.get(message[1])(...message[2].map(decode));
    }
    for (const id of message.release_callbacks || []) callbacks.delete(id);
    switch (message.op) {
        case 'init': {
            const [major, minor] = process.versions.node.split('.').map(Number);
            if (major < 22 || (major === 22 && minor < 18)) throw new Error('NeoLOVE requires Node.js 22.18+ (V8)');
            globalThis.neolove = new Proxy({}, {get: (_, key) => {
                if (key === 'component') return component;
                if (key === 'readFields') return readFields;
                if (key === 'writeFields') return writeFields;
                if (key === 'callMany') return callMany;
                if (key === 'invokeMany') return invokeMany;
                if (key === 'truth') return value => value != null && value !== false;
                if (key === 'length') return value => refs.has(value) ? request('len', {id: refs.get(value)}) : value.length;
                return engineGlobal(key);
            }});
            const standard = new Set(['string', 'table', 'math', 'coroutine', 'os', 'bit32', 'utf8', 'debug', 'vector', 'require', 'softrequire']);
            for (const key of request('globals')) {
                if (!standard.has(key)) Object.defineProperty(globalThis, key, {configurable: true, get: () => engineGlobal(key)});
            }
            globalThis.IComponentPicker = () => {};
            // Inspector reference sentinels are editor-only markers; at runtime
            // they are nil in every language, so `Inspector(IEntity)` is null.
            for (const key of ['IEntity', 'IComponent', 'IImage', 'IAudio', 'IShader', 'IAnimation', 'IFont']) {
                if (!(key in globalThis)) globalThis[key] = null;
            }
            // Keep stdout exclusively for the wire protocol, including project logs.
            console.log = console.info = console.debug = console.warn = console.error = (...args) => engineGlobal('print')(util.format(...args));
            return null;
        }
        case 'run':
        case 'module': {
            const filename = realPath(path.resolve(projectRoot, message.path));
            const relative = path.relative(projectRoot, filename);
            if (relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative)) throw new Error('Script must be inside the project');
            const loaded = projectRequire(filename);
            return message.op === 'run' ? null : (loaded.default || loaded.Behaviour || loaded);
        }
        case 'callback': return callbacks.get(message.id)(...message.args.map(decode));
        default: throw new Error('Unknown engine command: ' + message.op);
    }
}
function respond(message) {
    try { send({op: 'result', value: encode(dispatch(message))}); }
    catch (error) { send({op: 'result', error: error.stack || String(error)}); }
}
function tick() {
    let message;
    try { message = read(); } catch (error) { if (error.message === 'NeoLOVE engine stopped') return; throw error; }
    respond(message);
    setImmediate(tick);
}
if (native) {
    native.callback_function = id => callbacks.get(id);
    native.encode = encode;
    native.reference = (id, flags) => proxy(id,
        flags === 1 ? 'namespace' : flags === 2 ? 'function' : flags === 3 ? 'userdata' : flags === 4 ? 'buffer' : 'table',
        id, flags === 0 || flags === 1 || flags === 3 ? id : undefined);
    globalThis.__neoloveDispatch = (operation, id, value) => {
        if (operation === 4) { for (const id of value) callbacks.delete(id); return null; }
        if (operation === 5) {
            if (released.length) native.request(16, 0, null, released.splice(0));
            return null;
        }
        // The native codec has already converted references and buffers. Keep
        // hot callbacks out of the worker message/descriptor decoder.
        if (operation === 3) return encode(callbacks.get(id)(...value));
        const message = operation === 1 ? {op: 'run', path: value} :
            operation === 2 ? {op: 'module', path: value} : null;
        if (!message) throw new Error('Unknown native Node operation');
        return encode(dispatch(message));
    };
    dispatch({op: 'init'});
} else tick();

})();
