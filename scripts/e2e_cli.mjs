import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const rootDir = process.cwd();
const isWin = process.platform === 'win32';
const exe = (name) => (isWin ? `${name}.exe` : name);

function findBin(envKey, candidates) {
  if (process.env[envKey] && fs.existsSync(process.env[envKey])) {
    return path.resolve(process.env[envKey]);
  }
  for (const rel of candidates) {
    const full = path.resolve(rootDir, rel);
    if (fs.existsSync(full)) return full;
  }
  throw new Error(`Binary not found for ${envKey}: checked ${candidates.join(', ')}`);
}

const daemonBin = findBin('DAUMHOSTD_BIN', [
  `target/release/${exe('daumhostd')}`,
  `target/debug/${exe('daumhostd')}`,
]);
const cliBin = findBin('DAUMHOST_CLI_BIN', [`bin/${exe('daumhost')}`]);
const webDist = path.resolve(rootDir, process.env.DAUMHOST_WEB_DIST || 'apps/web/dist');

const artifactsDir = path.resolve(rootDir, process.env.CI_ARTIFACTS_DIR || 'ci-artifacts');
const logsDir = path.join(artifactsDir, 'logs');
fs.mkdirSync(logsDir, { recursive: true });

const logLines = [];
function log(msg) {
  const line = `[${new Date().toISOString()}] ${msg}`;
  console.log(line);
  logLines.push(line);
}

const workerPort = Number(process.env.E2E_WORKER_PORT || 17700);
const uiPort = Number(process.env.E2E_UI_PORT || 17799);
const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'daumhost-e2e-cli-'));
const dataDir = path.join(tmpRoot, 'data');
const wsDir = path.join(tmpRoot, 'ws');
const srcDir = path.join(tmpRoot, 'src');
const outDir = path.join(tmpRoot, 'out');
fs.mkdirSync(dataDir, { recursive: true });
fs.mkdirSync(wsDir, { recursive: true });
fs.mkdirSync(srcDir, { recursive: true });
fs.mkdirSync(outDir, { recursive: true });

// Cross-platform preset using Node so Linux & Windows run identically
const presetScript = [
  "const fs=require('fs'),path=require('path');",
  "const job=process.argv[1];",
  "fs.mkdirSync(path.join(job,'out'),{recursive:true});",
  "const data=fs.readFileSync(path.join(job,'input.txt'),'utf8');",
  "fs.writeFileSync(path.join(job,'out','result.txt'),data);",
  "console.log('PRESET_RAN_OK');"
].join('');

fs.writeFileSync(
  path.join(wsDir, 'daumhost.json'),
  JSON.stringify(
    {
      presets: {
        echo_copy: {
          description: 'Cross-platform E2E regression preset',
          command: [process.execPath, '-e', presetScript, '{job}'],
          upload: ['input.txt'],
          collect: '{job}/out',
        },
      },
    },
    null,
    2
  )
);
fs.writeFileSync(path.join(srcDir, 'input.txt'), 'hello-from-cli-e2e\n');

const daemonLogPath = path.join(logsDir, 'daemon-cli.log');
const daemonLogStream = fs.createWriteStream(daemonLogPath);

log(`Starting daumhostd: ${daemonBin}`);
const daemon = spawn(
  daemonBin,
  [
    '--port',
    String(workerPort),
    '--ui-port',
    String(uiPort),
    '--data-dir',
    dataDir,
    '--web-dist',
    webDist,
  ],
  { stdio: ['ignore', 'pipe', 'pipe'] }
);
daemon.stdout.pipe(daemonLogStream);
daemon.stderr.pipe(daemonLogStream);

async function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForUi() {
  for (let i = 0; i < 60; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${uiPort}/state`);
      if (res.ok) return;
    } catch {
      // retry
    }
    await sleep(200);
  }
  throw new Error('Timed out waiting for daumhostd UI server');
}

function runCli(args) {
  log(`CLI: daumhost ${args.join(' ')}`);
  const res = spawnSync(cliBin, args, {
    env: { ...process.env, DAUMHOST_PORT: String(workerPort) },
    encoding: 'utf8',
    timeout: 60_000,
  });
  if (res.stdout) log(`  stdout: ${res.stdout.trim()}`);
  if (res.stderr) log(`  stderr: ${res.stderr.trim()}`);
  if (res.status !== 0) {
    throw new Error(`CLI failed (exit ${res.status}): daumhost ${args.join(' ')}`);
  }
  return res.stdout;
}

async function postUi(pathname, token, body) {
  const res = await fetch(`http://127.0.0.1:${uiPort}${pathname}`, {
    method: 'POST',
    headers: {
      'x-daumhost': '1',
      'x-shell-local': token,
      'content-type': 'application/json',
    },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    throw new Error(`POST ${pathname} failed: ${res.status} ${await res.text()}`);
  }
  return res.json();
}

try {
  await waitForUi();
  log('daumhostd UI server is ready.');

  const html = await (await fetch(`http://127.0.0.1:${uiPort}/`)).text();
  const match = html.match(/__DAUMHOST_LOCAL_TOKEN__="([^"]+)"/);
  if (!match) throw new Error('Missing __DAUMHOST_LOCAL_TOKEN__ in UI HTML');
  const token = match[1];
  log('Verified UI HTML and local token injection.');

  await postUi('/manage', token, { mode: 'allow' });
  await postUi('/shell/enabled', token, { on: true });
  log('Enabled workspace management and shell via UI API.');

  const statusJson = JSON.parse(runCli(['status', '--json']));
  if (!statusJson.online) throw new Error('Expected status.online === true');

  const addJson = JSON.parse(runCli(['ws', 'add', 'demo', wsDir, '--json']));
  if (!addJson.ok) throw new Error('ws add failed');

  const presetsJson = JSON.parse(runCli(['presets', '--json']));
  if (!presetsJson.presets?.some((p) => p.name === 'echo_copy')) {
    throw new Error('echo_copy preset not found');
  }

  const lsJson = JSON.parse(runCli(['ls', wsDir, '--json']));
  if (!lsJson.entries?.some((e) => e.name === 'daumhost.json')) {
    throw new Error('daumhost.json not listed by ls');
  }

  runCli(['run', '--src', srcDir, '--out', outDir, 'demo/echo_copy']);
  const collected = fs.readFileSync(path.join(outDir, 'result.txt'), 'utf8');
  if (!collected.includes('hello-from-cli-e2e')) {
    throw new Error(`Unexpected collected file content: ${collected}`);
  }
  log('Verified preset execution and output collection.');

  const stateAfterRun = await (await fetch(`http://127.0.0.1:${uiPort}/state`)).json();
  const hasShelfFile = (stateAfterRun.shelf || []).some((g) =>
    (g.files || []).some((f) => (f.name || '').includes('result.txt'))
  );
  if (!hasShelfFile) throw new Error('Expected result.txt in gallery shelf');
  log('Verified gallery shelf archival.');

  // Shell approval flow
  const shellProc = spawn(cliBin, ['shell', '--workspace', 'demo', 'echo hello-shell-approved'], {
    env: { ...process.env, DAUMHOST_PORT: String(workerPort) },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let shellOut = '';
  shellProc.stdout.on('data', (d) => (shellOut += d.toString()));
  shellProc.stderr.on('data', (d) => (shellOut += d.toString()));

  let pendingId = '';
  for (let i = 0; i < 40; i++) {
    const st = await (await fetch(`http://127.0.0.1:${uiPort}/state`)).json();
    if (st.shell?.pending?.id) {
      pendingId = st.shell.pending.id;
      break;
    }
    await sleep(150);
  }
  if (!pendingId) throw new Error('Timed out waiting for shell pending approval');
  await postUi('/shell/decide', token, { id: pendingId, action: 'once' });

  const shellExit = await new Promise((resolve) => shellProc.on('close', resolve));
  log(`Shell output: ${shellOut.trim()}`);
  if (shellExit !== 0 || !shellOut.includes('hello-shell-approved')) {
    throw new Error(`Shell approval execution failed (exit=${shellExit})`);
  }
  log('Verified shell approval and execution.');

  const rmJson = JSON.parse(runCli(['ws', 'remove', 'demo', '--json']));
  if (!rmJson.ok) throw new Error('ws remove failed');

  log('ALL_E2E_CLI_CHECKS_PASSED');
} finally {
  daemon.kill();
  daemonLogStream.end();
  fs.writeFileSync(path.join(logsDir, 'e2e-cli.log'), logLines.join('\n') + '\n');
  fs.rmSync(tmpRoot, { recursive: true, force: true });
}
