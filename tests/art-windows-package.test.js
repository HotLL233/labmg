'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const http = require('node:http');
const { parse, claim, current, PRODUCT } = require('../deploy/windows-art/launcher.cjs');
const root = path.resolve(__dirname, '..');

test('Windows launcher validates commands and isolates its data directory', () => {
  const dataDir = path.join(os.tmpdir(), 'LabOS isolated test');
  assert.equal(parse(['start', '--data-dir', dataDir, '--no-open']).noOpen, true);
  assert.equal(parse(['status', '--data-dir', dataDir]).dataDir, dataDir);
  assert.throws(() => parse(['start', '--data-dir', 'relative-data']), /absolute local/);
  assert.throws(() => parse(['start', '--data-dir', path.join(root, 'deploy/windows-art/data')]), /outside the installation/);
  assert.throws(() => parse(['delete']), /Unknown launcher action/);
  assert.throws(() => parse(['start', '--force']), /Unknown launcher argument/);
});

test('Windows launcher refuses unowned existing data and preserves owned content', () => {
  const parent = fs.mkdtempSync(path.join(os.tmpdir(), 'labos-installer-check-'));
  try {
    const unknown = path.join(parent, 'unrelated'); fs.mkdirSync(unknown);
    fs.writeFileSync(path.join(unknown, 'keep.txt'), 'existing user data');
    assert.throws(() => claim(unknown), /nonempty data directory/);
    assert.equal(fs.readFileSync(path.join(unknown, 'keep.txt'), 'utf8'), 'existing user data');
    const owned = path.join(parent, 'owned'); fs.mkdirSync(owned);
    fs.writeFileSync(path.join(owned, '.labos-art-test.json'), JSON.stringify({ product: PRODUCT }));
    fs.writeFileSync(path.join(owned, 'keep.txt'), 'owned test data'); claim(owned);
    assert.equal(fs.readFileSync(path.join(owned, 'keep.txt'), 'utf8'), 'owned test data');
    assert.ok(fs.statSync(path.join(owned, 'logs')).isDirectory());
    const fresh = path.join(parent, 'fresh directory'); claim(fresh);
    assert.equal(JSON.parse(fs.readFileSync(path.join(fresh, '.labos-art-test.json'), 'utf8')).product, PRODUCT);
    assert.ok(fs.statSync(path.join(fresh, 'logs')).isDirectory());
  } finally { fs.rmSync(parent, { recursive: true, force: true }); }
});

test('Windows package contract keeps loopback, clean setup and safe install stop gates', () => {
  const launcher = fs.readFileSync(path.join(root, 'deploy/windows-art/launcher.cjs'), 'utf8');
  const installer = fs.readFileSync(path.join(root, 'deploy/windows-art/labos-art.iss'), 'utf8');
  const serverEntry = fs.readFileSync(path.join(root, 'deploy/windows-art/server-entry.cjs'), 'utf8');
  assert.match(launcher, /LABOS_HOST: '127\.0\.0\.1'/);
  assert.match(launcher, /LABOS_SEED_DEMO: '0'/);
  assert.match(launcher, /\/api\/auth\/me/);
  assert.match(launcher, /typeof session.setupRequired === 'boolean'/);
  assert.doesNotMatch(launcher, /taskkill|Stop-Process|killall/);
  assert.match(launcher, /SHOW data_directory; SHOW listen_addresses/);
  assert.match(launcher, /PGCLIENTENCODING: 'UTF8'/);
  assert.match(launcher, /name === 'pg_ctl' && args\[0\] === 'start'/);
  assert.match(launcher, /\['ignore', output, output\]/);
  assert.match(serverEntry, /process\.stdin\.on\('end'/);
  assert.match(installer, /PrivilegesRequired=lowest/);
  assert.match(installer, /MinVersion=10\.0\.18362/);
  assert.match(installer, /function PrepareToInstall/);
  assert.match(installer, /function InitializeUninstall/);
  assert.match(installer, /PreviousAppDir <> ''/);
  assert.match(installer, /Uninstall\\\{8DBAC65E/);
  assert.match(installer, /upgraded in its current program folder/);
  assert.match(installer, /DataLines: TArrayOfString/);
  assert.match(installer, /if not SaveStringsToUTF8File/);
  assert.doesNotMatch(installer, /SaveStringToUTF8File\(/);
  assert.match(installer, /Result := StopInstalledApplication/);
  assert.doesNotMatch(installer, /\[UninstallDelete\]|\[InstallDelete\]/);
  const packager = fs.readFileSync(path.join(root, 'scripts/package-art-windows.cjs'), 'utf8');
  const utf8Manifest = fs.readFileSync(path.join(root, 'deploy/windows-art/postgres-utf8.manifest'), 'utf8');
  assert.match(utf8Manifest, /activeCodePage[^>]*>UTF-8<\/activeCodePage>/);
  assert.match(packager, /\['initdb\.exe', 'postgres\.exe', 'pg_ctl\.exe', 'psql\.exe'\]/);
  assert.match(packager, /originalSha256, packagedSha256/);
  assert.match(packager, /WINDOWS_SDK_MT/);
  assert.match(packager, /manifestSha256: sha\(utf8Manifest\)/);
});

test('Copied run state cannot attach or stop a controller from another data directory', async () => {
  const parent = fs.mkdtempSync(path.join(os.tmpdir(), 'labos-controller-identity-'));
  const original = path.join(parent, 'original'), copied = path.join(parent, 'copied');
  fs.mkdirSync(original); fs.mkdirSync(copied);
  const server = http.createServer((req, res) => {
    assert.equal(req.url, '/status');
    res.setHeader('Content-Type', 'application/json');
    res.end(JSON.stringify({ product: PRODUCT, pid: process.pid, dataDir: original, installation: path.join(root, 'deploy/windows-art'), url: 'http://127.0.0.1:3000/next/' }));
  });
  try {
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    const state = JSON.stringify({ product: PRODUCT, pid: process.pid, controlPort: server.address().port, token: 'synthetic-token' });
    fs.writeFileSync(path.join(original, 'run.json'), state); fs.writeFileSync(path.join(copied, 'run.json'), state);
    assert.equal((await current(original)).pid, process.pid);
    assert.equal(await current(copied), null);
  } finally { await new Promise(resolve => server.close(resolve)); fs.rmSync(parent, { recursive: true, force: true }); }
});
