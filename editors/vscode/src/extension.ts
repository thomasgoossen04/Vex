import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
} from "vscode-languageclient/node";

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel | undefined;
let vexTerminal: vscode.Terminal | undefined;

function isExecutable(filePath: string): boolean {
  try {
    if (!fs.statSync(filePath).isFile()) {
      return false;
    }
    if (process.platform !== "win32") {
      fs.accessSync(filePath, fs.constants.X_OK);
    }
    return true;
  } catch {
    return false;
  }
}

function expandHome(p: string): string {
  if (p === "~") {
    return os.homedir();
  }
  if (p.startsWith("~/") || p.startsWith("~\\")) {
    return path.join(os.homedir(), p.slice(2));
  }
  return p;
}

function resolveExecutable(configured: string): string {
  const trimmed = configured.trim();
  if (!trimmed) {
    return configured;
  }

  if (trimmed.includes("/") || trimmed.includes("\\") || trimmed.startsWith("~")) {
    return expandHome(trimmed);
  }

  const isWin = process.platform === "win32";
  const binNames = isWin && !path.extname(trimmed) ? [`${trimmed}.exe`, trimmed] : [trimmed];

  const pathEnv = process.env.PATH ?? "";
  for (const dir of pathEnv.split(path.delimiter)) {
    if (!dir) {
      continue;
    }
    for (const bin of binNames) {
      const candidate = path.join(dir, bin);
      if (isExecutable(candidate)) {
        return candidate;
      }
    }
  }

  const home = os.homedir();
  const fallbackDirs: string[] = [];
  if (process.env.VEX_HOME) {
    fallbackDirs.push(path.join(process.env.VEX_HOME, "bin"));
  }
  fallbackDirs.push(
    path.join(home, ".vex", "bin"),
    path.join(home, ".local", "bin"),
    path.join(home, ".cargo", "bin")
  );

  for (const dir of fallbackDirs) {
    for (const bin of binNames) {
      const candidate = path.join(dir, bin);
      if (isExecutable(candidate)) {
        return candidate;
      }
    }
  }

  return trimmed;
}

function getConfig() {
  const config = vscode.workspace.getConfiguration("vex");
  return {
    vexPath: resolveExecutable(config.get<string>("lsp.path", "vex")),
    vmmPath: resolveExecutable(config.get<string>("vmm.path", "vmm")),
  };
}

function getOrCreateTerminal(): vscode.Terminal {
  if (!vexTerminal || vexTerminal.exitStatus !== undefined) {
    vexTerminal = vscode.window.createTerminal("Vex");
  }
  return vexTerminal;
}

async function startClient(context: vscode.ExtensionContext): Promise<void> {
  const { vexPath } = getConfig();

  const binDir = path.dirname(vexPath);
  const currentPath = process.env.PATH ?? "";
  const env =
    binDir && binDir !== "." && !currentPath.split(path.delimiter).includes(binDir)
      ? { ...process.env, PATH: currentPath ? `${binDir}${path.delimiter}${currentPath}` : binDir }
      : process.env;

  const serverOptions: ServerOptions = {
    command: vexPath,
    args: ["lsp"],
    options: { env },
  };

  if (!outputChannel) {
    outputChannel = vscode.window.createOutputChannel("Vex Language Server");
    context.subscriptions.push(outputChannel);
  }

  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "vex" }],
    outputChannel,
    synchronize: {
      fileEvents: [
        vscode.workspace.createFileSystemWatcher("**/*.vx"),
        vscode.workspace.createFileSystemWatcher("**/vmm.toml"),
      ],
    },
  };

  client = new LanguageClient("vex-lsp", "Vex Language Server", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (err) {
    const choice = await vscode.window.showErrorMessage(
      `Failed to start Vex Language Server (\`${vexPath} lsp\`): ${String(err)}`,
      "Open Settings"
    );
    if (choice === "Open Settings") {
      await vscode.commands.executeCommand("workbench.action.openSettings", "vex.lsp.path");
    }
  }
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  await startClient(context);

  context.subscriptions.push(
    vscode.commands.registerCommand("vex.runMain", (filePath?: string) => {
      const target = filePath ?? vscode.window.activeTextEditor?.document.uri.fsPath;
      if (!target) {
        vscode.window.showWarningMessage("No active Vex file to run.");
        return;
      }
      const { vexPath } = getConfig();
      const terminal = getOrCreateTerminal();
      terminal.show();
      terminal.sendText(`${vexPath} run "${target}"`);
    }),
    vscode.commands.registerCommand("vex.runTest", (filePath: string, testName: string) => {
      const { vexPath, vmmPath } = getConfig();
      const terminal = getOrCreateTerminal();
      terminal.show();
      terminal.sendText(
        `${vmmPath} test "${testName}" || ${vexPath} test "${filePath}" --filter "${testName}"`
      );
    }),
    vscode.commands.registerCommand("vex.restartServer", async () => {
      if (client) {
        await client.stop();
        client = undefined;
      }
      await startClient(context);
      vscode.window.showInformationMessage("Vex Language Server restarted.");
    })
  );
}

export function deactivate(): Thenable<void> | undefined {
  return client ? client.stop() : undefined;
}
