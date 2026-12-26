#!/usr/bin/env python3
"""Generate TypeScript declarations from the canonical Luau API (no dependencies)."""
from pathlib import Path
import re
import api_ir
ROOT = Path(__file__).resolve().parents[1]

# Names that a parameter can't have in TypeScript.
RESERVED = {'default', 'delete', 'new', 'function', 'class', 'in', 'var', 'with', 'enum', 'this', 'package', 'interface'}

def split(text, separator=','):
    result, start, depth, quote = [], 0, 0, None
    for i, c in enumerate(text):
        if quote:
            if c == quote and (i == 0 or text[i-1] != '\\'): quote = None
        elif c in "\"'": quote = c
        elif c in '({[': depth += 1
        elif c in ')}]': depth -= 1
        elif c == separator and depth == 0:
            result.append(text[start:i].strip()); start = i+1
    result.append(text[start:].strip())
    return [s for s in result if s]

def returns_union(t):
    """Whether `t` is one function, whose `|` belong to what it returns."""
    if not t.startswith('('): return False
    depth=0
    for i,c in enumerate(t):
        depth+=(c in '({[')-(c in ')}]')
        if depth==0: return t[i+1:].lstrip().startswith('->')
    return False

def convert(t, bind_self=False):
    t=t.strip()
    # `typeof(setmetatable({} :: Fields, {} :: Operators))`; there are no operators here.
    if t.startswith('typeof(setmetatable({} ::'):
        return convert(split(t[len('typeof(setmetatable('):-2])[0].partition('::')[2], bind_self)
    if t.startswith("<"):
        end=t.index(">")
        return t[:end+1]+convert(t[end+1:], bind_self)
    parts=split(t,'|')
    if len(parts)>1 and not returns_union(t):
        converted=[convert(v, bind_self) for v in parts]
        # Function types must be parenthesised inside unions.
        return ' | '.join('('+c+')' if ' => ' in c and not (c.startswith('(') and c.endswith(')') and ') =>' not in c) else c for c in converted)
    parts=split(t,'&')
    if len(parts)>1: return ' & '.join(convert(v, bind_self) for v in parts)
    if t.startswith('('):
        depth=0
        for i,c in enumerate(t):
            if c=='(': depth+=1
            elif c==')':
                depth-=1
                if depth==0: break
        if t[i+1:].strip().startswith('->'):
            args=[]
            for n,arg in enumerate(split(t[1:i])):
                if bind_self and arg.startswith('self:'): continue
                if arg.startswith('...'): args.append('...args: any[]'); continue
                parts=split(arg, ':')
                name,typ=(parts[0], ':'.join(parts[1:])) if len(parts)>1 else (arg, '')
                if not typ: name,typ='arg'+str(n),name
                args.append(name.strip()+('_' if name.strip() in RESERVED else '')+': '+convert(typ))
            ret=t[i+1:].strip()[2:].strip()
            if ret=='()': ret='void'
            elif ret.startswith('(') and ret.endswith(')'):
                ret='['+', '.join(convert(v) for v in split(ret[1:-1]))+']'
            else: ret=convert(ret)
            # Trailing nil-able parameters are optional in the engine API.
            for n in range(len(args)-1,-1,-1):
                if ' | null | undefined)' not in args[n]: break
                args[n]=args[n].replace(':','?:',1)
            return '('+', '.join(args)+') => '+ret
        if i==len(t)-1: return '('+convert(t[1:-1], bind_self)+')'
    if t.endswith('?'): return '('+convert(t[:-1], bind_self)+' | null | undefined)'
    if t.startswith('{') and t.endswith('}'):
        inner=t[1:-1].strip()
        if not inner: return 'Record<string, any>'
        entries=split(inner)
        if len(entries)==1 and ':' not in entries[0]: return 'EngineSequence<'+convert(inner)+'>'
        fields=[]
        for entry in entries:
            key,sep,value=entry.partition(':')
            if not sep: raise ValueError('Invalid field: '+entry)
            key=key.strip()
            if key.startswith('['):
                index=key[1:-1].strip()
                key=index if index.startswith(('"', "'")) else '[key: '+('number' if index=='number' else 'string')+']'
            optional = value.strip().endswith('?') and not key.startswith('[key:')
            if optional and value.strip().startswith('('):
                depth=0
                for i,c in enumerate(value.strip()):
                    if c=='(': depth+=1
                    elif c==')':
                        depth-=1
                        if depth==0:
                            if value.strip()[i+1:].lstrip().startswith('->'): optional=False
                            break
            fields.append(key+('?' if optional else '')+': '+convert(value, key not in {'awake', 'update', 'destroy', 'onDestroy', 'onStart', 'onConnect', 'onMessage', 'onDisconnect'}))
        return '{\n'+''.join('    '+f+';\n' for f in fields)+'}'
    return {'nil':'null | undefined','buffer':'(EngineBuffer | Uint8Array)','thread':'unknown','...any':'any','()':'void'}.get(t,t)

def generate():
    source=re.sub(r'(?m)^return nil\s*$', '', re.sub(r'--[^\n]*','', api_ir.read_source()))
    chunks=re.split(r'(?m)^(?=export type |declare )',source)
    lines=['// Generated by tools/generate_typescript_api.py. Engine sequences use one-based indices.',
           'interface EngineSequence<T> extends Iterable<T> { [index: number]: T; }',
           'interface EngineBuffer extends Iterable<number> { readonly __neoloveBuffer: unique symbol; }']
    for chunk in chunks:
        chunk=chunk.strip()
        if not chunk: continue
        if chunk.startswith('export type '):
            name,body=chunk[len('export type '):].split('=',1)
            lines.append('type '+name.strip()+' = '+convert(body)+';')
        elif chunk.startswith('declare function '):
            match=re.match(r'declare function (\w+)(<[^>]*>)?\((.*)\): (.*)',chunk,re.S)
            if not match: raise ValueError(chunk)
            name,generic,args,ret=match.groups()
            signature=convert('('+args+') -> '+ret)
            signature=signature.replace(' => ',': ',1)
            lines.append('declare function '+name+(generic or '')+signature+';')
        else:
            name,body=chunk[len('declare '):].split(':',1)
            lines.append('declare const '+name.strip()+': '+convert(body)+';')
    lines += ["""// Desktop worker additions and restricted server-script globals.
interface ServerScriptModule {
    addCallback(callback: (clientKey: string, payload: EngineBuffer) => void): void;
    send(clientKey: string, payload: EngineBuffer | Uint8Array): void;
    kick(clientKey: string, reason?: string): void;
    getClientKeys(): EngineSequence<string>;
    getClientSteamId(clientKey: string): string | null | undefined;
    getHostClientKey(): string;
    serializeTable(value: unknown): EngineBuffer;
    deserializeTable(payload: EngineBuffer | Uint8Array): any;
}
declare const server: ServerScriptModule;
declare const https: HttpModule;
declare const cli: CommandsModule;
declare const buffer: Record<string, any>;
declare function requireJavaScript(path: string): Component;
"""]
    names=re.findall(r'^declare (?:function )?(\w+)', source, re.M) + ['server', 'https', 'cli', 'buffer', 'requireJavaScript']
    lines += ['declare const neolove: {\n'+''.join('    readonly '+name+': typeof '+name+';\n' for name in names)+ '    component<T extends object>(definition: T & { awake?(): void; update(dt: number): void; destroy?(): void } & ThisType<T & ComponentInstance & { entity: Entity }>): Component;\n    readFields(objects: Iterable<object>, fields: Iterable<string>): any[][];\n    writeFields(objects: Iterable<object>, fields: Iterable<string>, rows: Iterable<readonly unknown[]>): void;\n    callMany(fn: (...args: any[]) => any, rows: Iterable<readonly unknown[]>): void;\n    invokeMany(receiver: object, name: string, rows: Iterable<readonly unknown[]>): void;\n    truth<T>(value: T): value is Exclude<T, null | undefined | false>;\n    length(value: EngineSequence<unknown> | EngineBuffer | readonly unknown[] | string): number;\n    [name: string]: any;\n};', 'declare namespace NodeJS { interface Module { exports: any; } interface Require { (id: string): any; } }', 'declare var module: NodeJS.Module;',
              'declare var require: NodeJS.Require;', 'declare function print(...values: any[]): void;',
              'interface Console { log(...values: any[]): void; info(...values: any[]): void; error(...values: any[]): void; }', 'declare var console: Console;']
    text='\n\n'.join(lines)+'\n'
    # Attaching a typed engine component returns that component's own type.
    for name in ('addComponent', 'AddComponent'):
        text=text.replace(f'    {name}: (component: Component) => ComponentInstance;',
                          f'    {name}: <C extends Component = ComponentInstance>(component: C) => C extends ComponentInstance ? C : ComponentInstance;')
    # So does looking one up; a name or a script's own component gives the general type.
    for name in ('getComponent', 'getComponentInChildren', 'getComponents', 'getComponentsInChildren'):
        many=name.startswith('getComponents')
        for name in (name, 'G'+name[1:]):
            old,found=((f'(component?: ((Component | string) | null | undefined)) => EngineSequence<ComponentInstance>', 'EngineSequence<{}>') if many else
                       (f'(component: Component | string) => (ComponentInstance | null | undefined)', '({} | null | undefined)'))
            optional='component?: C | null' if many else 'component: C'
            new=f'<C extends Component | string = ComponentInstance>({optional}) => '+found.format('(C extends ComponentInstance ? C : ComponentInstance)')
            if f'    {name}: {old};' not in text: raise ValueError(f'{name} changed; update its typed form here')
            text=text.replace(f'    {name}: {old};', f'    {name}: {new};')
    (ROOT/'src/project_template/neolove.d.ts').write_text(text, encoding='utf-8', newline='\n')
if __name__=='__main__': generate()
