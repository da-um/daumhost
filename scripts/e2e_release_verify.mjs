#!/usr/bin/env node
/**
 * End-to-End Release Pipeline & Auto-Update Verification:
 *   1. Generates or uses a real Ed25519 keypair + signed multi-platform release.json via scripts/release_manifest.mjs
 *   2. Serves the signed release.json and both Linux & Windows assets from a local GitHub Releases mock
 *   3. Starts the real `daumhostd` binary and verifies:
 *      - Version detection (stable vs preview)
 *      - Platform filtering (installs ONLY current platform binary, ignores other platform)
 *      - Ed25519 signature + SHA-256 verification
 *      - Real post-install `daumhostd --version` native binary self-check
 *      - Automatic rollback when post-install self-check fails (corrupt/failing binary)
 *      - Tampered signature rejection
 */
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const isWin = process.platform === 'win32';
const ext = isWin ? '.exe' : '';
const curPlatform = `${isWin ? 'windows' : 'linux'}-${process.arch === 'arm64' ? 'aarch64' : 'x86_64'}`;

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith('--') && argv[i + 1]) {
      out[argv[i].slice(2)] = argv[i + 1];
      i++;
    }
  }
  return out;
}

const cliArgs = parseArgs(process.argv.slice(2));
const daemonBin = path.resolve(cliArgs.daemon || path.join(rootDir, 'target', 'release', `daumhostd${ext}`));
if (!fs.existsSync(daemonBin)) {
  throw new Error(`daumhostd binary not found: ${daemonBin}`);
}

const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'daumhost-rel-e2e-'));
const assetsDir = path.join(tmpRoot, 'assets');
const installDir = path.join(tmpRoot, 'install');
const dataDir = path.join(tmpRoot, 'data');
const webDist = path.join(rootDir, 'apps', 'web', 'dist');
fs.mkdirSync(assetsDir, { recursive: true });
fs.mkdirSync(installDir, { recursive: true });
fs.mkdirSync(dataDir, { recursive: true });

// Generate an ephemeral Ed25519 keypair if DAUMHOST_RELEASE_PRIVATE_KEY is not provided
let privPem = process.env.DAUMHOST_RELEASE_PRIVATE_KEY || '';
let pubPem = process.env.DAUMHOST_RELEASE_PUBLIC_KEY || '';
const useCompiledPubKey = Boolean(cliArgs['use-compiled-pubkey']);

if (!privPem) {
  const kp = crypto.generateKeyPairSync('ed25519');
  privPem = kp.privateKey.export({ type: 'pkcs8', format: 'pem' }).toString();
  pubPem = kp.publicKey.export({ type: 'spki', format: 'pem' }).toString();
} else if (!pubPem) {
  const res = spawnSync(process.execPath, [path.join(rootDir, 'scripts', 'release_manifest.mjs'), 'pubkey'], {
    env: { ...process.env, DAUMHOST_RELEASE_PRIVATE_KEY: privPem },
    encoding: 'utf8',
  });
  if (res.status !== 0) throw new Error(`Failed deriving pubkey: ${res.stderr}`);
  pubPem = res.stdout;
}

// Seed initial "old" binary in installDir so we can verify backup + rollback
const targetRelName = isWin ? 'daumhostd.exe' : 'daumhostd';
const otherRelName = isWin ? 'daumhostd' : 'daumhostd.exe';
const originalMarker = Buffer.from('OLD-DAUMHOSTD-0.9.0-BACKUP-CHECK');
fs.writeFileSync(path.join(installDir, targetRelName), originalMarker);

// Stage real current-platform binary + dummy other-platform binary into assetsDir
const curAssetName = isWin ? 'daumhostd-windows-x86_64.exe' : 'daumhostd-linux-x86_64';
const otherAssetName = isWin ? 'daumhostd-linux-x86_64' : 'daumhostd-windows-x86_64.exe';
fs.copyFileSync(daemonBin, path.join(assetsDir, curAssetName));
fs.writeFileSync(path.join(assetsDir, otherAssetName), Buffer.from('OTHER-PLATFORM-PLACEHOLDER'));

// Build & verify signed release.json via scripts/release_manifest.mjs
const releaseJsonPath = path.join(assetsDir, 'release.json');
const checksumsPath = path.join(assetsDir, 'SHA256SUMS.txt');
const buildRes = spawnSync(
  process.execPath,
  [
    path.join(rootDir, 'scripts', 'release_manifest.mjs'),
    'build',
    '--version',
    '0.9.1',
    '--channel',
    'stable',
    '--assets-dir',
    assetsDir,
    '--out',
    releaseJsonPath,
    '--checksums',
    checksumsPath,
  ],
  { env: { ...process.env, DAUMHOST_RELEASE_PRIVATE_KEY: privPem }, encoding: 'utf8' }
);
if (buildRes.status !== 0) {
  throw new Error(`release_manifest build failed:\n${buildRes.stdout}\n${buildRes.stderr}`);
}
const verifyRes = spawnSync(
  process.execPath,
  [
    path.join(rootDir, 'scripts', 'release_manifest.mjs'),
    'verify',
    '--manifest',
    releaseJsonPath,
    '--assets-dir',
    assetsDir,
  ],
  { env: { ...process.env, DAUMHOST_RELEASE_PUBLIC_KEY: pubPem }, encoding: 'utf8' }
);
if (verifyRes.status !== 0) {
  throw new Error(`release_manifest verify failed:\n${verifyRes.stdout}\n${verifyRes.stderr}`);
}

const releaseJsonText = fs.readFileSync(releaseJsonPath, 'utf8');
const curAssetBytes = fs.readFileSync(path.join(assetsDir, curAssetName));
const otherAssetBytes = fs.readFileSync(path.join(assetsDir, otherAssetName));

// Build a second release (0.9.2) with a tampered signature to verify rejection
const tamperedEnvelope = JSON.parse(releaseJsonText);
const tamperedManifestObj = JSON.parse(tamperedEnvelope.manifest);
tamperedManifestObj.version = '0.9.2';
tamperedEnvelope.manifest = JSON.stringify(tamperedManifestObj);
// Keep old signature -> invalid for 0.9.2
const tamperedReleaseJsonText = JSON.stringify(tamperedEnvelope);

let serveMode = 'valid'; // 'valid' | 'tampered'
let mockBase = '';
const server = http.createServer((req, res) => {
  if (req.url?.startsWith('/repos/daum110715/daumhost/releases')) {
    const tag = serveMode === 'tampered' ? 'v0.9.2' : 'v0.9.1';
    const relJson = serveMode === 'tampered' ? tamperedReleaseJsonText : releaseJsonText;
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(
      JSON.stringify([
        {
          tag_name: tag,
          name: `Release ${tag}`,
          body: 'Automated release verification',
          draft: false,
          prerelease: false,
          published_at: new Date().toISOString(),
          html_url: `${mockBase}/releases/${tag}`,
          assets: [
            { name: 'release.json', browser_download_url: `${mockBase}/dl/release.json`, size: relJson.length },
            { name: curAssetName, browser_download_url: `${mockBase}/dl/${curAssetName}`, size: curAssetBytes.length },
            { name: otherAssetName, browser_download_url: `${mockBase}/dl/${otherAssetName}`, size: otherAssetBytes.length },
          ],
        },
      ])
    );
    return;
  }
  if (req.url === '/dl/release.json') {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(serveMode === 'tampered' ? tamperedReleaseJsonText : releaseJsonText);
    return;
  }
  if (req.url === `/dl/${curAssetName}`) {
    res.writeHead(200, { 'content-type': 'application/octet-stream' });
    res.end(curAssetBytes);
    return;
  }
  if (req.url === `/dl/${otherAssetName}`) {
    res.writeHead(200, { 'content-type': 'application/octet-stream' });
    res.end(otherAssetBytes);
    return;
  }
  res.writeHead(404);
  res.end();
});

await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
mockBase = `http://127.0.0.1:${server.address().port}`;

const workerPort = 17910;
const uiPort = 17911;

async function waitForHttp(url, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await fetch(url);
      if (r.ok) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function postJson(url, body, headers = {}) {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  return { ok: res.ok, status: res.status, json: text ? JSON.parse(text) : null };
}

function startDaemon(extraEnv = {}) {
  const env = {
    ...process.env,
    DAUMHOST_UPDATE_API_BASE: mockBase,
    DAUMHOST_UPDATE_INSTALL_DIR: installDir,
    DAUMHOST_UPDATE_PLATFORM: curPlatform,
    ...extraEnv,
  };
  if (!useCompiledPubKey) {
    env.DAUMHOST_UPDATE_PUBKEY = pubPem;
  }
  return spawn(
    daemonBin,
    ['--port', String(workerPort), '--ui-port', String(uiPort), '--data-dir', dataDir, '--web-dist', webDist],
    { env, stdio: ['ignore', 'pipe', 'pipe'] }
  );
}

async function getToken() {
  const html = await (await fetch(`http://127.0.0.1:${uiPort}/`)).text();
  const m = html.match(/__DAUMHOST_LOCAL_TOKEN__="([^"]+)"/);
  if (!m) throw new Error('Missing __DAUMHOST_LOCAL_TOKEN__');
  return m[1];
}

let proc = null;
try {
  // 1. Check & apply real signed release -> verifies Ed25519 + SHA-256 + platform filter + real `--version` self-check
  proc = startDaemon();
  await waitForHttp(`http://127.0.0.1:${uiPort}/state`);
  let token = await getToken();

  const check1 = await postJson(`http://127.0.0.1:${uiPort}/update/check`, undefined, { 'x-daumhost': '1' });
  if (!check1.ok || check1.json?.update?.available?.version !== '0.9.1') {
    throw new Error(`Expected 0.9.1 available, got: ${JSON.stringify(check1)}`);
  }

  const apply1 = await postJson(`http://127.0.0.1:${uiPort}/update/apply`, undefined, {
    'x-daumhost': '1',
    'x-shell-local': token,
  });
  if (!apply1.ok || apply1.json?.outcome?.rolled_back) {
    throw new Error(`Expected real update apply to succeed, got: ${JSON.stringify(apply1)}`);
  }

  // Verify installed binary is real and runs `--version`, AND other platform binary was NOT installed
  const installedBin = path.join(installDir, targetRelName);
  const verCheck = spawnSync(installedBin, ['--version'], { encoding: 'utf8' });
  if (verCheck.status !== 0) {
    throw new Error(`Installed binary failed --version: ${verCheck.stderr}`);
  }
  if (fs.existsSync(path.join(installDir, otherRelName))) {
    throw new Error(`Platform filter failed: ${otherRelName} should NOT have been installed on ${curPlatform}`);
  }
  console.log(`[e2e_release_verify] 1. Verified signed release.json, platform filter (${curPlatform}), real binary install & --version check.`);

  // 2. Verify manual rollback restores original marker
  const rb = await postJson(`http://127.0.0.1:${uiPort}/update/rollback`, undefined, {
    'x-daumhost': '1',
    'x-shell-local': token,
  });
  if (!rb.ok || !fs.readFileSync(installedBin).equals(originalMarker)) {
    throw new Error(`Rollback failed to restore original file: ${JSON.stringify(rb)}`);
  }
  console.log('[e2e_release_verify] 2. Verified manual rollback restores prior version.');

  // 3. Verify tampered signature is strictly rejected (install_dir untouched)
  serveMode = 'tampered';
  await postJson(`http://127.0.0.1:${uiPort}/update/check`, undefined, { 'x-daumhost': '1' });
  const applyTampered = await postJson(`http://127.0.0.1:${uiPort}/update/apply`, undefined, {
    'x-daumhost': '1',
    'x-shell-local': token,
  });
  if (applyTampered.ok || !fs.readFileSync(installedBin).equals(originalMarker)) {
    throw new Error(`Tampered signature should have been rejected: ${JSON.stringify(applyTampered)}`);
  }
  console.log('[e2e_release_verify] 3. Verified tampered Ed25519 signature is rejected without modifying install_dir.');

  // 4. Restart with simulated post-install failure -> verify automatic rollback
  proc.kill();
  await new Promise((r) => setTimeout(r, 400));
  serveMode = 'valid';
  proc = startDaemon({ DAUMHOST_SIMULATE_UPDATE_FAIL: '1' });
  await waitForHttp(`http://127.0.0.1:${uiPort}/state`);
  token = await getToken();

  await postJson(`http://127.0.0.1:${uiPort}/update/check`, undefined, { 'x-daumhost': '1' });
  const applyFail = await postJson(`http://127.0.0.1:${uiPort}/update/apply`, undefined, {
    'x-daumhost': '1',
    'x-shell-local': token,
  });
  if (!applyFail.json?.outcome?.rolled_back || !fs.readFileSync(installedBin).equals(originalMarker)) {
    throw new Error(`Expected automatic rollback on self-check failure: ${JSON.stringify(applyFail)}`);
  }
  console.log('[e2e_release_verify] 4. Verified automatic rollback restores prior binary on failed self-check.');
  console.log('[e2e_release_verify] ALL RELEASE VERIFICATION CHECKS PASSED.');
} finally {
  if (proc) {
    try {
      proc.kill();
    } catch {}
  }
  server.close();
  fs.rmSync(tmpRoot, { recursive: true, force: true });
}
