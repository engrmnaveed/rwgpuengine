#!/usr/bin/env node
// Tests scripts/fetch-release.mjs (E3 done_when) against a fake release folder
// served by a local mock of GitHub's `/repos/<owner>/<name>/releases/latest`
// API. Proves:
//   1. Knowing only the repository address, fetch-release.mjs discovers the
//      newest version, downloads the platform archive, verifies SHA-256,
//      extracts and executes `rwgpu version --json`, and reads back `fixes`,
//      `limits_lifted`, `changes_state_hashes`, and `migrations`.
//   2. The installed CLI finds every CPU player; the modules report the same
//      version. A new city-builder game pins the release without a checkout.
//   3. A tampered archive fails SHA-256 verification with a non-zero exit code.
//
// Usage:
//   node scripts/test-fetch-release.mjs --rwgpu target/release/rwgpu
//   node scripts/test-fetch-release.mjs --bundle-dir target/release-assembled
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { promisify } from 'node:util';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';

const execFileAsync = promisify(execFile);

const argv = process.argv.slice(2);
const opt = (name, dflt) => { const i = argv.indexOf(name); return i >= 0 ? argv.splice(i, 2)[1] : dflt; };

function detectPlatform() {
  const osMap = { darwin: 'macos', linux: 'linux', win32: 'windows' };
  const archMap = { arm64: 'aarch64', x64: 'x86_64' };
  return `${osMap[process.platform]}-${archMap[process.arch]}`;
}

function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

// The first release series shipped before city-builder. A preview built
// against that series can contain the template but cannot pin it by tag.
function shipsCity(version) {
  const [major, minor] = version.split('.').map(Number);
  return major > 0 || minor >= 3;
}

function cpuPlayers(version, templates) {
  const players = [
    ['grid-builder', 'cpu_web', 'rwgpuengine_web.wasm'],
    ['open-world', 'cpu_web_open_world', 'rwgpuengine_web_open_world.wasm'],
  ];
  if (shipsCity(version) || templates.includes('city-builder')) {
    players.push(['city-builder', 'cpu_web_city_builder', 'rwgpuengine_web_city_builder.wasm']);
  }
  return players;
}

function checkInstallation(report) {
  const modules = cpuPlayers(expectedVersion, report.templates);
  const templates = modules.map(([name]) => name);
  assert.deepEqual([...report.templates].sort(), [...templates].sort(), 'installed templates');
  for (const [name, key, file] of modules) {
    assert.equal(report.players[key], true, `${name} CPU player was not found`);
    // Exercise the file beside the downloaded command, independent of any
    // successful lookup in the developer's own build tree.
    const wasm = new WebAssembly.Module(readFileSync(join(dirname(report.rwgpu_path), file)));
    const w = new WebAssembly.Instance(wasm, {}).exports;
    w.rwgpu_version();
    const version = Buffer.from(w.memory.buffer, w.rwgpu_out_ptr(), w.rwgpu_out_len()).toString('utf8');
    assert.equal(version, expectedVersion, `${file} version`);
  }
  // A previously released 0.3.0 package predates checkpoints. Source
  // builds of that series opt in via their command registry.
  const [major, minor] = expectedVersion.split('.').map(Number);
  const supportsSaves = execFileSync(report.rwgpu_path, ['help', 'run'], { encoding: 'utf8' }).includes('--save');
  if (major > 0 || minor >= 4) assert.ok(supportsSaves, 'release must support saves');
  if (supportsSaves) {
    const game = join(work, 'resume');
    const file = join(work, 'checkpoint.rwsave');
    execFileSync(report.rwgpu_path, ['new', game], { cwd: work });
    const run = (...args) => JSON.parse(execFileSync(report.rwgpu_path, ['run', game, ...args, '--json'],
      { cwd: work, encoding: 'utf8' }));
    const saved = run('--frames', '30', '--save', file);
    const direct = run('--frames', '60');
    const resumed = run('--load', file, '--frames', '60');
    assert.equal(saved.frame, 30);
    assert.equal(resumed.frame, 60);
    assert.match(direct.state_hash, /^[0-9a-f]{16}$/);
    assert.equal(resumed.state_hash, direct.state_hash, 'installed CLI continuation');
    console.log('installed checkpoint at 30, resumed at 60', resumed.state_hash);
  }
  if (shipsCity(expectedVersion)) {
    const city = join(work, 'city');
    execFileSync(report.rwgpu_path, ['new', city, '--template', 'city-builder', '--code'], { cwd: work });
    const dep = readFileSync(join(city, 'Cargo.toml'), 'utf8').match(/^rwgpuengine\s*=.*$/m)?.[0];
    assert.ok(dep?.includes(`git = "https://github.com/${repo}"`), 'expected the public engine repository');
    assert.ok(dep.includes(`tag = "v${expectedVersion}"`), 'city-builder must pin the downloaded tag');
    assert.ok(dep.includes('features = ["city-builder"]'), 'missing city-builder feature');
    assert.ok(readFileSync(join(city, 'rwgpu.toml'), 'utf8').includes(`engine = "${expectedVersion}"`),
      'city-builder project must pin the downloaded engine');
  }
}

const platform = detectPlatform();
const ext = platform.startsWith('windows-') ? 'zip' : 'tar.gz';
const exe = platform.startsWith('windows-') ? 'rwgpu.exe' : 'rwgpu';
const repo = 'engrmnaveed/rwgpuengine';
const script = resolve('scripts/fetch-release.mjs');
const work = mkdtempSync(join(tmpdir(), 'rwgpu-fake-release-'));

let releaseDir;
let expectedVersion;
let expectedFixes;
let expectedLimits;
let expectedMigrations;
let expectedHashChanges;

const bundleDirArg = opt('--bundle-dir');
if (bundleDirArg) {
  releaseDir = resolve(bundleDirArg);
  const notes = JSON.parse(readFileSync(join(releaseDir, 'release-notes.json'), 'utf8'));
  expectedVersion = notes.version;
  expectedFixes = notes.fixes;
  expectedLimits = notes.limits_lifted;
  expectedMigrations = notes.migrations;
  expectedHashChanges = notes.changes_state_hashes;
} else {
  const rwgpuBin = resolve(opt('--rwgpu', join('target/release', exe)));
  if (!existsSync(rwgpuBin)) {
    throw new Error(`missing rwgpu binary at ${rwgpuBin} (pass --rwgpu PATH or --bundle-dir DIR)`);
  }
  const manifest = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8');
  expectedVersion = manifest.match(/^version = "(\d+\.\d+\.\d+)"/m)?.[1];
  assert.ok(expectedVersion, 'missing workspace version');
  expectedFixes = [101, 204];
  expectedLimits = ['Fake release test: lifted limit'];
  expectedMigrations = [{ from: '0.1', to: expectedVersion, summary: 'Update engine key', steps: [`Set engine = "${expectedVersion}"`] }];
  expectedHashChanges = false;

  releaseDir = join(work, 'release');
  mkdirSync(releaseDir, { recursive: true });
  const stem = `rwgpu-${expectedVersion}-${platform}`;
  const stage = join(work, 'stage', stem);
  mkdirSync(stage, { recursive: true });
  copyFileSync(rwgpuBin, join(stage, exe));
  const local = JSON.parse(execFileSync(rwgpuBin, ['version', '--json'], { encoding: 'utf8' }));
  assert.equal(local.version, expectedVersion, 'local CLI must match the workspace version');
  for (const [, , file] of cpuPlayers(expectedVersion, local.templates)) {
    copyFileSync(join(dirname(rwgpuBin), file), join(stage, file));
  }

  const archiveName = `${stem}.${ext}`;
  const archivePath = join(releaseDir, archiveName);
  if (ext === 'zip') {
    execFileSync('tar', ['-a', '-cf', archivePath, '-C', join(work, 'stage'), stem]);
  } else {
    execFileSync('tar', ['-czf', archivePath, '-C', join(work, 'stage'), stem], {
      env: { ...process.env, COPYFILE_DISABLE: '1' },
    });
  }
  const archiveBuf = readFileSync(archivePath);
  const archiveSha = sha256(archiveBuf);

  const notes = {
    format: 1,
    repository: repo,
    version: expectedVersion,
    tag: `v${expectedVersion}`,
    date: 'unreleased',
    summary: 'Synthetic release for testing fetch-release.mjs.',
    fixes: expectedFixes,
    limits_lifted: expectedLimits,
    adds: ['Synthetic test addition'],
    changes_state_hashes: expectedHashChanges,
    hash_changes: [],
    migrations: expectedMigrations,
    assets: [{ name: archiveName, platform, kind: 'agent', bytes: archiveBuf.length, sha256: archiveSha }],
  };
  const notesJson = JSON.stringify(notes, null, 2) + '\n';
  writeFileSync(join(releaseDir, 'release-notes.json'), notesJson);
  const notesSha = sha256(Buffer.from(notesJson, 'utf8'));
  writeFileSync(
    join(releaseDir, 'SHA256SUMS.txt'),
    `${archiveSha}  ${archiveName}\n${notesSha}  release-notes.json\n`,
  );
}

let tamperArchive = false;
const files = readdirSync(releaseDir).filter((f) => !f.startsWith('.')).sort();
const server = createServer((req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  if (url.pathname === `/repos/${repo}/releases/latest`) {
    const origin = `http://127.0.0.1:${server.address().port}`;
    const body = JSON.stringify({
      tag_name: `v${expectedVersion}`,
      name: `rwgpuengine ${expectedVersion}`,
      assets: files.map((name) => ({
        name,
        browser_download_url: `${origin}/download/${encodeURIComponent(name)}`,
      })),
    });
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(body);
    return;
  }
  if (url.pathname.startsWith('/download/')) {
    const name = decodeURIComponent(url.pathname.slice('/download/'.length));
    const full = join(releaseDir, basename(name));
    if (existsSync(full)) {
      let buf = readFileSync(full);
      if (tamperArchive && (name.endsWith('.tar.gz') || name.endsWith('.zip'))) {
        buf = Buffer.from(buf);
        buf[buf.length - 1] ^= 0xff;
      }
      res.writeHead(200, { 'content-type': 'application/octet-stream' });
      res.end(buf);
      return;
    }
  }
  res.writeHead(404);
  res.end('not found');
});

await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
const apiBase = `http://127.0.0.1:${server.address().port}`;

try {
  // 1. Happy path: discover, download, verify SHA-256, run downloaded rwgpu, read fixes/limits/migrations.
  const outOk = join(work, 'out-ok');
  const { stdout: raw } = await execFileAsync(
    process.execPath,
    [script, '--repo', repo, '--api-base', apiBase, '--out', outOk, '--json'],
    { encoding: 'utf8' },
  );
  const res = JSON.parse(raw);
  if (!res.ok) throw new Error(`expected ok=true, got ${raw}`);
  if (res.version !== expectedVersion) throw new Error(`version mismatch: ${res.version} != ${expectedVersion}`);
  if (res.platform !== platform) throw new Error(`platform mismatch: ${res.platform} != ${platform}`);
  if (JSON.stringify(res.fixes) !== JSON.stringify(expectedFixes)) {
    throw new Error(`fixes mismatch: ${JSON.stringify(res.fixes)} != ${JSON.stringify(expectedFixes)}`);
  }
  if (JSON.stringify(res.limits_lifted) !== JSON.stringify(expectedLimits)) {
    throw new Error(`limits_lifted mismatch`);
  }
  if (JSON.stringify(res.migrations) !== JSON.stringify(expectedMigrations)) {
    throw new Error(`migrations mismatch`);
  }
  assert.equal(res.binary_version, expectedVersion, 'downloaded command version');
  assert.equal(res.changes_state_hashes, expectedHashChanges, 'state hash change flag');
  checkInstallation(res);

  // 3. Tamper path: corrupt archive must fail checksum verification.
  tamperArchive = true;
  const outBad = join(work, 'out-bad');
  let failedAsExpected = false;
  try {
    await execFileAsync(
      process.execPath,
      [script, '--repo', repo, '--api-base', apiBase, '--out', outBad, '--json'],
      { encoding: 'utf8' },
    );
  } catch (e) {
    const stderr = String(e.stderr || '');
    if (stderr.includes('sha256 mismatch')) failedAsExpected = true;
  }
  if (!failedAsExpected) throw new Error('expected tampered archive to fail SHA-256 verification');
  assert.ok(!existsSync(outBad), 'corrupt archive was written to disk');

  console.log(
    `ok: fetch-release.mjs discovered ${res.version} (${res.platform}), verified SHA-256, ran ${res.binary_version}, `
    + `checked ${res.templates.length} templates and CPU players, read fixes=${JSON.stringify(res.fixes)}, and rejected a tampered archive`,
  );
} finally {
  server.closeAllConnections?.();
  await new Promise((ok) => server.close(ok));
  rmSync(work, { recursive: true, force: true });
}
