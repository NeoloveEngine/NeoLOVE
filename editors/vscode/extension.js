'use strict';
const vscode = require('vscode');
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { Client } = require('./client');

const FILES = '**/*.{luau,lua,py,cs,js,mjs,cjs,ts,mts,cts,rs,c,h,cc,cpp,cxx,hpp,hh}';
const SELECTOR = [
  { scheme: 'file', pattern: FILES },
  { scheme: 'file', pattern: '**/neolove.toml' },
];

/** What `neolove vscode` wrote into the extension: its path and which version of the extension this is. */
function installed() {
  try {
    return JSON.parse(fs.readFileSync(path.join(__dirname, 'neolove.json'), 'utf8'));
  } catch {
    return {};
  }
}

function findProgram() {
  const chosen = vscode.workspace.getConfiguration('neolove').get('path');
  if (chosen) return chosen.replace(/^~(?=[/\\])/, os.homedir());
  const { path: own } = installed();
  return own && fs.existsSync(own) ? own : 'neolove';
}

/** VS Code from Flatpak runs in a sandbox, where NeoLOVE lacks its libraries. */
function command(...args) {
  const program = findProgram();
  return process.env.FLATPAK_ID ? ['flatpak-spawn', ['--host', program, ...args]] : [program, args];
}

// ---- Between the protocol and VS Code -------------------------------------------

const position = at => new vscode.Position(at.line, at.character);
const range = one => new vscode.Range(position(one.start), position(one.end));
const location = one => new vscode.Location(vscode.Uri.parse(one.uri), range(one.range));
const locations = found => [found ?? []].flat().map(location);
const markdown = content => new vscode.MarkdownString(content.value);
const at = (document, where) => ({ textDocument: { uri: document.uri.toString() }, position: where });

function diagnostic(problem) {
  const result = new vscode.Diagnostic(range(problem.range), problem.message, problem.severity - 1);
  result.source = problem.source;
  result.data = problem.data;
  return result;
}

class NeoLove {
  constructor(context) {
    this.context = context;
    this.output = vscode.window.createOutputChannel('NeoLOVE');
    this.problems = vscode.languages.createDiagnosticCollection('neolove');
    this.changed = new vscode.EventEmitter();
    this.projects = [];
    context.subscriptions.push(this.output, this.problems, this.changed);
  }

  // ---- The server ------------------------------------------------------------

  async start() {
    this.failed = undefined;
    const client = new Client(...command('lsp'), {
      log: text => this.output.appendLine(text),
      notified: (method, params) => this.notified(method, params),
      stopped: reason => this.stopped(client, reason),
    });
    this.client = client;
    const folders = (vscode.workspace.workspaceFolders ?? []).map(({ uri, name }) => ({ uri: uri.toString(), name }));
    try {
      const { neolove } = await client.request('initialize', {
        processId: process.pid,
        rootUri: folders[0]?.uri ?? null,
        workspaceFolders: folders,
        capabilities: {},
        initializationOptions: {
          setUpProjects: vscode.workspace.getConfiguration('neolove').get('setUpProjects'),
        },
      });
      client.notify('initialized', {});
      vscode.workspace.textDocuments.forEach(document => this.opened(document));
      await this.load();
      this.offerUpdate(neolove?.extension);
    } catch (error) {
      if (client === this.client) this.output.appendLine(String(error));
    }
  }

  stopped(client, reason) {
    if (client !== this.client) return;
    this.output.appendLine(`The language server stopped: ${reason}`);
    this.problems.clear();
    vscode.window
      .showErrorMessage(`NeoLOVE could not be started (${reason}).`, 'Choose neolove…', 'Try Again')
      .then(async answer => {
        if (answer === 'Try Again') return this.restart();
        if (!answer) return;
        const [file] = (await vscode.window.showOpenDialog({ title: 'Where is the neolove program?' })) ?? [];
        if (file) await vscode.workspace.getConfiguration('neolove').update('path', file.fsPath, true);
      });
  }

  async restart() {
    const old = this.client;
    this.client = undefined;
    await old?.close();
    this.problems.clear();
    await this.start();
  }

  notified(method, params) {
    if (method === 'textDocument/publishDiagnostics') {
      this.problems.set(vscode.Uri.parse(params.uri), params.diagnostics.map(diagnostic));
    } else if (method === 'window/logMessage') {
      this.output.appendLine(params.message);
    } else if (method === 'neolove/projectChanged') {
      this.load();
    }
  }

  async load() {
    this.projects = await this.ask('neolove/project', null, []);
    vscode.commands.executeCommand('setContext', 'neolove.hasProject', this.projects.length > 0);
    this.changed.fire();
  }

  /** An answer that is missing, because the server just stopped, is no reason for an error message. */
  async ask(method, params, otherwise) {
    try {
      return (await this.client?.request(method, params)) ?? otherwise;
    } catch {
      return otherwise;
    }
  }

  /** The engine updates itself, and this extension came with it. */
  async offerUpdate(newest) {
    const { build } = installed();
    if (!build || !newest || build === newest) return;
    const update = 'Update';
    const answer = await vscode.window.showInformationMessage(
      'NeoLOVE has a newer version of its VS Code extension.',
      update,
    );
    if (answer === update) this.run('Update extension', ['vscode'], undefined);
  }

  // ---- Files -----------------------------------------------------------------

  opened(document) {
    if (!vscode.languages.match(SELECTOR, document)) return;
    this.client?.notify('textDocument/didOpen', {
      textDocument: {
        uri: document.uri.toString(),
        languageId: document.languageId,
        version: document.version,
        text: document.getText(),
      },
    });
  }

  watch() {
    const { workspace } = vscode;
    const textDocument = document => ({ uri: document.uri.toString(), version: document.version });
    const known = document => vscode.languages.match(SELECTOR, document);
    // Copying a folder of assets changes many files at once.
    let timer;
    const touched = uri => {
      if (/[\\/](\.git|\.neolove|node_modules|target)[\\/]/.test(uri.fsPath)) return;
      clearTimeout(timer);
      timer = setTimeout(() => this.client?.notify('workspace/didChangeWatchedFiles', { changes: [] }), 200);
    };
    const watcher = workspace.createFileSystemWatcher('**/*');
    this.context.subscriptions.push(
      watcher,
      watcher.onDidChange(touched),
      watcher.onDidCreate(touched),
      watcher.onDidDelete(touched),
      workspace.onDidOpenTextDocument(document => this.opened(document)),
      workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
        if (contentChanges.length && known(document)) {
          this.client?.notify('textDocument/didChange', {
            textDocument: textDocument(document),
            contentChanges: [{ text: document.getText() }],
          });
        }
      }),
      workspace.onDidCloseTextDocument(document => {
        if (known(document)) this.client?.notify('textDocument/didClose', { textDocument: textDocument(document) });
      }),
      workspace.onDidChangeWorkspaceFolders(({ added, removed }) => {
        const folders = list => list.map(({ uri, name }) => ({ uri: uri.toString(), name }));
        this.client?.notify('workspace/didChangeWorkspaceFolders', {
          event: { added: folders(added), removed: folders(removed) },
        });
      }),
      workspace.onDidChangeConfiguration(event => {
        if (event.affectsConfiguration('neolove')) this.restart();
      }),
    );
  }

  // ---- Names in strings ------------------------------------------------------

  provide() {
    const { languages } = vscode;
    this.context.subscriptions.push(
      languages.registerCompletionItemProvider(
        SELECTOR,
        {
          provideCompletionItems: async (document, where) => {
            const { items } = await this.ask('textDocument/completion', at(document, where), { items: [] });
            return items.map(item => {
              // The protocol counts the kinds from one, VS Code from zero.
              const result = new vscode.CompletionItem(item.label, item.kind - 1);
              result.detail = item.detail;
              result.filterText = item.filterText;
              result.insertText = item.textEdit.newText;
              result.range = range(item.textEdit.range);
              // Above the words that VS Code collects from the file.
              result.sortText = item.sortText ?? ` ${item.label}`;
              if (item.documentation) result.documentation = markdown(item.documentation);
              return result;
            });
          },
        },
        '"',
        "'",
        '`',
        '/',
        '.',
        ':',
      ),
      languages.registerHoverProvider(SELECTOR, {
        provideHover: async (document, where) => {
          const hover = await this.ask('textDocument/hover', at(document, where));
          return hover && new vscode.Hover(markdown(hover.contents), range(hover.range));
        },
      }),
      languages.registerDefinitionProvider(SELECTOR, {
        provideDefinition: async (document, where) =>
          locations(await this.ask('textDocument/definition', at(document, where))),
      }),
      languages.registerReferenceProvider(SELECTOR, {
        provideReferences: async (document, where) =>
          locations(await this.ask('textDocument/references', at(document, where))),
      }),
      languages.registerWorkspaceSymbolProvider({
        provideWorkspaceSymbols: async query =>
          (await this.ask('workspace/symbol', { query }, [])).map(
            one => new vscode.SymbolInformation(one.name, one.kind - 1, one.containerName, location(one.location)),
          ),
      }),
      languages.registerCodeActionsProvider(
        SELECTOR,
        {
          provideCodeActions: (document, _range, { diagnostics }) =>
            diagnostics
              .filter(problem => problem.source === 'NeoLOVE' && problem.data?.meant)
              .map(problem => {
                const { meant } = problem.data;
                const action = new vscode.CodeAction(`Change to "${meant}"`, vscode.CodeActionKind.QuickFix);
                action.isPreferred = true;
                action.diagnostics = [problem];
                action.edit = new vscode.WorkspaceEdit();
                action.edit.replace(document.uri, problem.range, meant);
                return action;
              }),
        },
        { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] },
      ),
    );
  }

  // ---- Scenes and prefabs ----------------------------------------------------

  showScenes() {
    const { None, Collapsed, Expanded } = vscode.TreeItemCollapsibleState;
    const icon = name => new vscode.ThemeIcon(name);
    const provider = {
      onDidChangeTreeData: this.changed.event,
      getChildren: node => {
        if (!node) {
          return this.projects.length === 1
            ? documents(this.projects[0])
            : this.projects.map(project => ({ id: project.root, project, children: () => documents(project) }));
        }
        return node.children();
      },
      getTreeItem: node => {
        const { project, document, entity, component } = node;
        const children = node.children().length > 0;
        const item = new vscode.TreeItem('', children ? Collapsed : None);
        item.id = node.id;
        if (component) {
          item.label = component.name;
          item.iconPath = icon(component.script ? 'code' : 'symbol-property');
          if (component.script) {
            const script = vscode.Uri.parse(component.script);
            item.command = { command: 'vscode.open', title: 'Open Script', arguments: [script] };
          }
        } else if (entity) {
          item.label = entity.name;
          item.description = entity.enabled ? undefined : 'disabled';
          item.iconPath = icon(entity.prefab ? 'package' : 'symbol-object');
        } else if (document) {
          item.resourceUri = vscode.Uri.parse(document.uri);
          item.label = document.path;
          item.iconPath = icon(document.kind === 'scene' ? 'symbol-misc' : 'package');
          item.tooltip = document.error ?? undefined;
          item.command = { command: 'vscode.open', title: 'Open', arguments: [item.resourceUri] };
        } else {
          item.label = project.name;
          item.collapsibleState = Expanded;
          item.iconPath = icon('game');
        }
        return item;
      },
    };
    const documents = project =>
      project.documents.map(document => ({
        id: document.uri,
        document,
        children: () => entities(document, entity => !document.entities.some(({ id }) => id === entity.parent)),
      }));
    const entities = (document, wanted) =>
      document.entities.filter(wanted).map(entity => ({
        id: `${document.uri}#${entity.id}`,
        entity,
        children: () => [
          ...entity.components.map((component, index) => ({
            id: `${document.uri}#${entity.id}#${index}`,
            component,
            children: () => [],
          })),
          ...entities(document, ({ parent }) => parent === entity.id),
        ],
      }));
    this.context.subscriptions.push(
      vscode.window.registerTreeDataProvider('neolove.scenes', provider),
      vscode.window.registerCustomEditorProvider('neolove.document', {
        openCustomDocument: uri => ({ uri, dispose() {} }),
        resolveCustomEditor: ({ uri }, panel) => this.showDocument(uri, panel.webview, panel),
      }),
    );
  }

  /** What is in a scene. It is changed in NeoLOVE's own editor. */
  showDocument(uri, webview, panel) {
    webview.options = { enableScripts: true, localResourceRoots: [] };
    const show = () => {
      const documents = this.projects.flatMap(project => project.documents);
      const wanted = uri.fsPath;
      const document = documents.find(one => vscode.Uri.parse(one.uri).fsPath === wanted);
      webview.html = page(document);
    };
    const changes = this.changed.event(show);
    panel.onDidDispose(() => changes.dispose());
    webview.onDidReceiveMessage(message => {
      if (message.edit) this.openEditor(uri);
      // Only files that this page was given a link to.
      const scripts = this.projects.flatMap(project =>
        project.documents.flatMap(one => one.entities.flatMap(entity => entity.components.map(({ script }) => script))),
      );
      if (message.open && scripts.includes(message.open)) {
        vscode.commands.executeCommand('vscode.open', vscode.Uri.parse(message.open));
      }
    });
    show();
  }

  // ---- Commands --------------------------------------------------------------

  /** The project of `uri` or of the file in front, or the one that is chosen. */
  async root(uri = vscode.window.activeTextEditor?.document.uri) {
    const inside = root => {
      const way = path.relative(root, uri.fsPath);
      return !way.startsWith('..') && !path.isAbsolute(way);
    };
    const roots = this.projects.map(project => project.root);
    const found = uri?.scheme === 'file' && roots.filter(inside).sort((a, b) => b.length - a.length)[0];
    if (found || roots.length < 2) return found || roots[0];
    return vscode.window.showQuickPick(roots, { placeHolder: 'Which project?' });
  }

  run(name, args, cwd) {
    const [program, all] = command(...args);
    const task = new vscode.Task(
      { type: 'neolove', task: name },
      vscode.TaskScope.Workspace,
      name,
      'NeoLOVE',
      new vscode.ProcessExecution(program, all, { cwd }),
    );
    task.presentationOptions = { clear: true, panel: vscode.TaskPanelKind.Dedicated };
    return vscode.tasks.executeTask(task);
  }

  async play() {
    const root = await this.root();
    if (!root) return;
    await vscode.workspace.saveAll(false);
    await this.run('Play', ['run', root], root);
  }

  async openEditor(uri) {
    const root = await this.root(uri instanceof vscode.Uri ? uri : undefined);
    if (root) await this.run('Editor', ['editor', root], root);
  }
}

function page(document) {
  const text = value => String(value).replace(/[&<>"']/g, letter => `&#${letter.charCodeAt(0)};`);
  const nonce = require('crypto').randomBytes(16).toString('hex');
  const known = new Set(document?.entities.map(({ id }) => id));
  const list = wanted => {
    const items = document.entities.filter(wanted).map(entity => {
      const components = entity.components.map(({ name, script }) =>
        script ? `<a href="#" data-open="${text(script)}">${text(name)}</a>` : `<span>${text(name)}</span>`,
      );
      const state = entity.enabled ? '' : ' <small>disabled</small>';
      const children = list(({ parent }) => parent === entity.id);
      return `<li><b>${text(entity.name)}</b>${state} ${components.join(' ')}${children}</li>`;
    });
    return items.length ? `<ul>${items.join('')}</ul>` : '';
  };
  let content = '<p>This file is not in an open NeoLOVE project.</p>';
  if (document?.error) content = `<p>${text(document.error)}</p>`;
  else if (document) {
    content = list(({ parent }) => !known.has(parent)) || '<p>It has no entities.</p>';
  }
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'">
<style nonce="${nonce}">
body { font: var(--vscode-font-size) var(--vscode-font-family); padding: 8px 20px 20px; }
header { display: flex; align-items: center; gap: 16px; }
h1 { font-size: 1.4em; font-weight: 600; }
button { background: var(--vscode-button-background); color: var(--vscode-button-foreground); border: 0; border-radius: 2px; padding: 5px 12px; cursor: pointer; }
button:hover { background: var(--vscode-button-hoverBackground); }
ul { list-style: none; margin: 0; padding-left: 18px; }
body > ul { padding: 0; }
li { padding: 3px 0; line-height: 1.6; }
li > a, li > span { background: var(--vscode-badge-background); color: var(--vscode-badge-foreground); border-radius: 3px; padding: 1px 6px; margin-left: 4px; font-size: .9em; white-space: nowrap; }
</style>
</head>
<body>
<header><h1>${text(document?.path ?? 'NeoLOVE')}</h1><button>Open in NeoLOVE</button></header>
${content}
<script nonce="${nonce}">
const vscode = acquireVsCodeApi();
document.querySelector('button').addEventListener('click', () => vscode.postMessage({ edit: true }));
document.addEventListener('click', event => {
  const open = event.target.dataset.open;
  if (open) vscode.postMessage({ open });
});
</script>
</body>
</html>`;
}

/** Lets the other extensions and the terminal find what NeoLOVE downloaded: Python, Node.js, .NET, Rust and Zig. */
function useDownloadedTools(context) {
  const terminal = context.environmentVariableCollection;
  terminal.clear();
  if (process.env.FLATPAK_ID) return;
  let tools;
  try {
    const [program, args] = command('vscode', '--environment');
    tools = JSON.parse(execFileSync(program, args, { timeout: 5000, windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] }));
  } catch {
    return; // Starting the language server says what is wrong.
  }
  const has = (process.env.PATH ?? '').split(path.delimiter);
  const folders = tools.path.filter(folder => !has.includes(folder));
  if (folders.length) {
    const added = folders.join(path.delimiter) + path.delimiter;
    process.env.PATH = added + (process.env.PATH ?? '');
    terminal.prepend('PATH', added);
  }
  for (const [name, value] of Object.entries(tools.variables)) {
    if (process.env[name]) continue;
    process.env[name] = value;
    terminal.replace(name, value);
  }
}

let neolove;

function activate(context) {
  useDownloadedTools(context);
  neolove = new NeoLove(context);
  neolove.watch();
  neolove.provide();
  neolove.showScenes();
  const { registerCommand } = vscode.commands;
  context.subscriptions.push(
    registerCommand('neolove.play', () => neolove.play()),
    registerCommand('neolove.openEditor', uri => neolove.openEditor(uri)),
    registerCommand('neolove.refresh', () => neolove.restart()),
  );
  neolove.start();
}

async function deactivate() {
  await neolove?.client?.close();
}

module.exports = { activate, deactivate };
