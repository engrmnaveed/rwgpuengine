#!/usr/bin/env node
// E3 done_when script: given ONLY the repository's address (`--repo owner/name`,
// with optional `--api-base` for testing against a local fake release server),
// finds the newest release, downloads `rwgpu` for this system, verifies its
// SHA-256 checksum, extracts and verifies `rwgpu version --json`, and reads
// which issues (`fixes`), limits lifted, and migrations that version brings.
//
// Usage:
//   node scripts/fetch-release.mjs --repo engrmnaveed/rwgpuengine --out ./tmp-rwgpu [--json]
//   node scripts/fetch-release.mjs --repo engrmnaveed/rwgpuengine --api-base http://127.0.0.1:PORT --out DIR [--platform macos-aarch64] [--json]
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const argv = process.argv.slice(2);
const opt = (name, dflt) => { const i = argv.indexOf(name); return i >= 0 ? argv.splice(i, 2)[1] : dflt; };
const has = (name) => { const i = argv.indexOf(name); if (i >= 0) argv.splice(i, 1); return i >= 0; };

const repo = opt('--repo', 'engrmnaveed/rwgpuengine');
const apiBase = opt('--api-base', 'https://api.github.com').replace(/\/+$/, '');
const outDir = resolve(opt('--out', 'target/fetched-release'));
const jsonOut = has('--json');
const skipRun = has('--skip-run');

function detectPlatform() {
  const osMap = { darwin: 'macos', linux: 'linux', win32: 'windows' };
  const archMap = { arm64: 'aarch64', x64: 'x86_64' };
  const os = osMap[process.platform];
  const arch = archMap[process.arch];
  if (!os || !arch) throw new Error(`unsupported host platform: ${process.platform}/${process.arch}`);
  return `${os}-${arch}`;
}

const platform = opt('--platform', detectPlatform());

async function fetchBuffer(url) {
  const res = await fetch(url, {
    headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'rwgpuengine-fetch-release' },
    redirect: 'follow',
  });
  if (!res.ok) throw new Error(`GET ${url} failed with HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

async function fetchJson(url) {
  const buf = await fetchBuffer(url);
  return JSON.parse(buf.toString('utf8'));
}

function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

function parseSha256Sums(text) {
  const map = new Map();
  for (const line of text.split(/\r?\n/)) {
    const m = line.trim().match(/^([0-9a-f]{64})\s+\*?(.+)$/i);
    if (m) map.set(m[2].trim(), m[1].toLowerCase());
  }
  return map;
}

const release = await fetchJson(`${apiBase}/repos/${repo}/releases/latest`);
const tag = release.tag_name;
if (!tag) throw new Error('latest release JSON missing tag_name');
const version = tag.startsWith('v') ? tag.slice(1) : tag;
const assets = Array.isArray(release.assets) ? release.assets : [];

const findAsset = (name) => {
  const a = assets.find((x) => x.name === name);
  if (!a || !a.browser_download_url) {
    throw new Error(`release ${tag} is missing asset \`${name}\` (available: ${assets.map((x) => x.name).join(', ')})`);
  }
  return a;
};

const notesAsset = findAsset('release-notes.json');
const sumsAsset = findAsset('SHA256SUMS.txt');
const ext = platform.startsWith('windows-') ? 'zip' : 'tar.gz';
const archiveName = `rwgpu-${version}-${platform}.${ext}`;
const archiveAsset = findAsset(archiveName);

const sumsText = (await fetchBuffer(sumsAsset.browser_download_url)).toString('utf8');
const sums = parseSha256Sums(sumsText);

const notesBuf = await fetchBuffer(notesAsset.browser_download_url);
const expectedNotesSha = sums.get('release-notes.json');
if (!expectedNotesSha) throw new Error('SHA256SUMS.txt missing release-notes.json');
const actualNotesSha = sha256(notesBuf);
if (actualNotesSha !== expectedNotesSha) {
  throw new Error(`release-notes.json sha256 mismatch: expected ${expectedNotesSha}, got ${actualNotesSha}`);
}
const notes = JSON.parse(notesBuf.toString('utf8'));
if (notes.version !== version || notes.tag !== tag) {
  throw new Error(`release-notes.json version/tag mismatch: expected ${version} (${tag}), got ${notes.version} (${notes.tag})`);
}

const archiveBuf = await fetchBuffer(archiveAsset.browser_download_url);
const expectedArchiveSha = sums.get(archiveName);
if (!expectedArchiveSha) throw new Error(`SHA256SUMS.txt missing ${archiveName}`);
const actualArchiveSha = sha256(archiveBuf);
if (actualArchiveSha !== expectedArchiveSha) {
  throw new Error(`${archiveName} sha256 mismatch: expected ${expectedArchiveSha}, got ${actualArchiveSha}`);
}

mkdirSync(outDir, { recursive: true });
const archivePath = join(outDir, archiveName);
writeFileSync(archivePath, archiveBuf);
writeFileSync(join(outDir, 'release-notes.json'), notesBuf);

execFileSync('tar', ['-xf', archivePath, '-C', outDir], { stdio: 'pipe' });
const exe = platform.startsWith('windows-') ? 'rwgpu.exe' : 'rwgpu';
const rwgpuPath = join(outDir, `rwgpu-${version}-${platform}`, exe);
if (!existsSync(rwgpuPath)) {
  throw new Error(`extracted archive did not contain ${rwgpuPath}`);
}

let binaryVersion = null;
if (!skipRun) {
  const out = execFileSync(rwgpuPath, ['version', '--json'], { encoding: 'utf8' });
  binaryVersion = JSON.parse(out);
  if (!binaryVersion.ok) throw new Error(`downloaded rwgpu version --json returned ok=false`);
  if (binaryVersion.version !== version || binaryVersion.tag !== tag || binaryVersion.platform !== platform) {
    throw new Error(`downloaded rwgpu mismatch: expected ${version} (${tag}, ${platform}), got ${binaryVersion.version} (${binaryVersion.tag}, ${binaryVersion.platform})`);
  }
}

const report = {
  ok: true,
  repository: repo,
  version: notes.version,
  tag: notes.tag,
  date: notes.date,
  platform,
  archive: archiveName,
  sha256: actualArchiveSha,
  rwgpu_path: rwgpuPath,
  binary_version: binaryVersion ? binaryVersion.version : null,
  templates: binaryVersion?.templates ?? null,
  players: binaryVersion?.players ?? null,
  fixes: notes.fixes,
  limits_lifted: notes.limits_lifted,
  adds: notes.adds,
  changes_state_hashes: notes.changes_state_hashes,
  migrations: notes.migrations,
};

if (jsonOut) {
  console.log(JSON.stringify(report, null, 2));
} else {
  console.log(`rwgpu ${report.version} (${report.tag}, ${report.date}) for ${report.platform}`);
  console.log(`downloaded: ${report.rwgpu_path} (sha256 ${report.sha256})`);
  console.log(`fixes: ${report.fixes.length ? report.fixes.map((n) => `#${n}`).join(', ') : 'none'}`);
  console.log(`limits lifted: ${report.limits_lifted.length}`);
  console.log(`migrations: ${report.migrations.length}`);
}
