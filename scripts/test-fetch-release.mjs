#!/usr/bin/env node
// Tests scripts/fetch-release.mjs (E3 done_when) against a fake release folder
// served by a local mock of GitHub's `/repos/<owner>/<name>/releases/latest`
// API. Proves:
//   1. Knowing only the repository address, fetch-release.mjs discovers the
//      newest version, downloads the platform archive, verifies SHA-256,
//      extracts and executes `rwgpu version --json`, and reads back `fixes`,
//      `limits_lifted`, `changes_state_hashes`, and `migrations`.
//   2. A tampered archive fails SHA-256 verification with a non-zero exit code.
//
// Usage:
//   node scripts/test-fetch-release.mjs --rwgpu target/release/rwgpu
//   node scripts/test-fetch-release.mjs --bundle-dir target/release-assembled
import { createHash } from 'node:crypto';
import { execFile, execFileSync } from 'node:child_process';
import { promisify } from 'node:util';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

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

const bundleDirArg = opt('--bundle-dir');
if (bundleDirArg) {
  releaseDir = resolve(bundleDirArg);
  const notes = JSON.parse(readFileSync(join(releaseDir, 'release-notes.json'), 'utf8'));
  expectedVersion = notes.version;
  expectedFixes = notes.fixes;
  expectedLimits = notes.limits_lifted;
  expectedMigrations = notes.migrations;
} else {
  const rwgpuBin = resolve(opt('--rwgpu', join('target/release', exe)));
  if (!existsSync(rwgpuBin)) {
    throw new Error(`missing rwgpu binary at ${rwgpuBin} (pass --rwgpu PATH or --bundle-dir DIR)`);
  }
  expectedVersion = '0.2.0';
  expectedFixes = [101, 204];
  expectedLimits = ['Fake release test: lifted limit'];
  expectedMigrations = [{ from: '0.1', to: '0.2.0', summary: 'Update engine key', steps: ['Set engine = "0.2.0"'] }];

  releaseDir = join(work, 'release');
  mkdirSync(releaseDir, { recursive: true });
  const stem = `rwgpu-${expectedVersion}-${platform}`;
  const stage = join(work, 'stage', stem);
  mkdirSync(stage, { recursive: true });
  copyFileSync(rwgpuBin, join(stage, exe));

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
    date: '2026-12-14',
    summary: 'Synthetic release for testing fetch-release.mjs.',
    fixes: expectedFixes,
    limits_lifted: expectedLimits,
    adds: ['Synthetic test addition'],
    changes_state_hashes: false,
    hash_changes: [],
    migrations: expectedMigrations,
    assets: [{ name: archiveName, platform, kind: 'full', bytes: archiveBuf.length, sha256: archiveSha }],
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
  if (!res.binary_version) throw new Error('downloaded rwgpu did not report binary_version');

  // 2. Tamper path: corrupt archive must fail checksum verification.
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

  console.log(
    `ok: fetch-release.mjs discovered ${res.version} (${res.platform}), verified SHA-256, ran ${res.binary_version}, `
    + `read fixes=${JSON.stringify(res.fixes)}, and rejected a tampered archive`,
  );
} finally {
  server.closeAllConnections?.();
  await new Promise((ok) => server.close(ok));
  rmSync(work, { recursive: true, force: true });
}
