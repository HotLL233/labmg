'use strict';

const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');
const assert = require('node:assert/strict');

const root = path.resolve(__dirname, '..');
function sha(file) {
  const hash = crypto.createHash('sha256'), handle = fs.openSync(file, 'r'), buffer = Buffer.alloc(256 * 1024);
  try { let size; while ((size = fs.readSync(handle, buffer, 0, buffer.length, null))) hash.update(buffer.subarray(0, size)); }
  finally { fs.closeSync(handle); }
  return hash.digest('hex');
}
const options = {};
for (let i = 2; i < process.argv.length; i += 2) {
  assert.match(process.argv[i], /^--(build-id|out|iscc|crt-dir|mt)$/);
  assert.ok(process.argv[i + 1], 'Argument value required');
  options[process.argv[i].slice(2)] = process.argv[i + 1];
}
assert.equal(process.platform, 'win32', 'The Windows installer must be compiled on Windows');
const version = require(path.join(root, 'package.json')).version;
assert.match(version, /^\d+\.\d+\.\d+$/);
const buildId = options['build-id'] || new Date().toISOString().replaceAll(/[-:TZ.]/g, '').slice(0, 14);
assert.match(buildId, /^[a-zA-Z0-9][a-zA-Z0-9.-]{0,48}$/);
const output = path.resolve(options.out || path.join(root, 'artifacts/packages', `labos-art-windows-${version}-${buildId}`));
assert.ok(output.startsWith(path.join(root, 'artifacts') + path.sep), 'Output must be a new artifacts directory');
assert.ok(!fs.existsSync(output), 'Preserve existing packages; choose a fresh build ID or output');
const nodeCache = path.join(root, 'artifacts/cache/art-original-app-20261102');
const windowsCache = path.join(root, 'artifacts/cache/art-windows-20261113');
const nodeArchive = path.join(nodeCache, 'node-v24.18.0-win-x64.zip');
const pgArchive = path.join(windowsCache, 'postgresql-18.4-1-windows-x64-binaries.zip');
assert.equal(sha(nodeArchive), '0ae68406b42d7725661da979b1403ec9926da205c6770827f33aac9d8f26e821', 'Node archive must match official SHASUMS256');
assert.equal(sha(pgArchive), '7effe34c0bf89027b3f171447d351cbc460f4566c8d0f643daec67f140787858', 'PostgreSQL archive must match the recorded official HTTPS download');
const iscc = options.iscc || process.env.INNO_SETUP_ISCC || 'C:/Program Files (x86)/Inno Setup 6/ISCC.exe';
assert.ok(fs.existsSync(iscc), 'Set INNO_SETUP_ISCC to the Inno Setup 6 compiler');
const sdkBin = path.join(process.env['ProgramFiles(x86)'] || 'C:/Program Files (x86)', 'Windows Kits/10/bin');
const sdkTools = fs.existsSync(sdkBin) ? fs.readdirSync(sdkBin).sort((a, b) => b.localeCompare(a, undefined, { numeric: true })).map(name => path.join(sdkBin, name, 'x64/mt.exe')) : [];
const mt = options.mt || process.env.WINDOWS_SDK_MT || sdkTools.find(file => fs.existsSync(file));
assert.ok(mt && fs.existsSync(mt), 'Set WINDOWS_SDK_MT or --mt to the Microsoft SDK Manifest Tool');
const utf8Manifest = path.join(root, 'deploy/windows-art/postgres-utf8.manifest');
assert.ok(fs.existsSync(utf8Manifest), 'PostgreSQL UTF-8 process manifest is required');
const crt = options['crt-dir'] || 'C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Redist/MSVC/14.44.35112/x64/Microsoft.VC143.CRT';
const crtNames = fs.readdirSync(crt).filter(name => name.endsWith('.dll')).sort();
assert.ok(crtNames.includes('vcruntime140.dll') && crtNames.includes('msvcp140.dll'), 'Official Visual C++ x64 app-local CRT is required');
const crtCheck = `$ErrorActionPreference='Stop'; $items=Get-ChildItem -LiteralPath '${crt.replaceAll("'", "''")}' -Filter *.dll -File; @($items | ForEach-Object { $s=Get-AuthenticodeSignature -LiteralPath $_.FullName; [pscustomobject]@{name=$_.Name;valid=($s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -match 'Microsoft')} }) | ConvertTo-Json -Compress`;
const crtStatus = JSON.parse(execFileSync('pwsh', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(crtCheck, 'utf16le').toString('base64')], { encoding: 'utf8', windowsHide: true }));
assert.ok(crtStatus.length === crtNames.length && crtStatus.every(item => item.valid), 'CRT DLL signatures must validate to Microsoft');
assert.ok(fs.existsSync(path.join(root, 'frontend/dist/index.html')), 'Build frontend/dist before packaging');
assert.match(fs.readFileSync(path.join(root, 'src/server.js'), 'utf8'), /LABOS_HOST/, 'Backend must support the loopback binding configuration');
const originalLock = path.join(root, 'artifacts/cache/art-original-app-20261102/source/pnpm-lock.yaml');
const normalizedLock = file => crypto.createHash('sha256').update(fs.readFileSync(file, 'utf8').replaceAll('\r\n', '\n')).digest('hex');
assert.equal(normalizedLock(originalLock), normalizedLock(path.join(root, 'frontend/pnpm-lock.yaml')), 'Frontend notices must correspond to the same dependency lock');

fs.mkdirSync(output, { recursive: true });
const stage = path.join(output, 'build'), payload = path.join(stage, 'payload'), app = path.join(payload, 'application'), extract = path.join(stage, 'extract');
fs.mkdirSync(extract, { recursive: true });
const sources = [];
function copy(from, to, record = false) {
  const stat = fs.lstatSync(from);
  assert.ok(!stat.isSymbolicLink(), 'Refuse linked package input: ' + from);
  if (stat.isDirectory()) {
    fs.mkdirSync(to, { recursive: true });
    for (const name of fs.readdirSync(from).sort()) {
      if (path.resolve(from, name) === path.join(root, 'src/public/next')) continue;
      copy(path.join(from, name), path.join(to, name), record);
    }
  } else {
    assert.ok(stat.isFile());
    const relative = path.relative(root, from).replaceAll('\\', '/');
    assert.doesNotMatch(relative, /(^|\/)(var|runtime|uploads|data|\.git)(\/|$)|\.private\.|(^|\/)\.env$/);
    fs.mkdirSync(path.dirname(to), { recursive: true }); fs.copyFileSync(from, to);
    const copiedHash = sha(to);
    assert.equal(sha(from), copiedHash, 'Input changed during copying: ' + relative);
    if (record) sources.push({ path: relative, target: path.relative(payload, to).replaceAll('\\', '/'), sha256: copiedHash });
  }
}
for (const name of ['src', 'migrations', 'package.json', 'package-lock.json', 'scripts/migrate.js', 'docs/licenses', 'docs/THIRD_PARTY.md']) copy(path.join(root, name), path.join(app, name), true);
copy(path.join(root, 'frontend/dist'), path.join(app, 'src/public/next'), true);
for (const name of ['LICENSE', 'UPSTREAM.md', 'upstream.json', 'pnpm-lock.yaml']) copy(path.join(root, 'frontend', name), path.join(payload, 'licenses/art', name), true);
copy(path.join(root, 'artifacts/packages/art-design-pro-original-app-20261102-6b6d781/common/licenses'), path.join(payload, 'licenses/art-dependencies'));
for (const name of ['launcher.cjs', 'server-entry.cjs', 'run.vbs', 'README.zh-CN.txt']) copy(path.join(root, 'deploy/windows-art', name), path.join(payload, name), true);
execFileSync('tar.exe', ['-xf', nodeArchive, '-C', extract], { stdio: 'inherit', windowsHide: true });
execFileSync('tar.exe', ['-xf', pgArchive, '-C', extract, 'pgsql/bin', 'pgsql/lib', 'pgsql/share', 'pgsql/server_license.txt', 'pgsql/commandlinetools_3rd_party_licenses.txt'], { stdio: 'inherit', windowsHide: true });
const nodeExtract = path.join(extract, 'node-v24.18.0-win-x64');
copy(path.join(nodeExtract, 'node.exe'), path.join(payload, 'runtime/node.exe'));
copy(path.join(nodeExtract, 'LICENSE'), path.join(payload, 'licenses/NODE-LICENSE.txt'));
for (const directory of ['lib', 'share']) copy(path.join(extract, 'pgsql', directory), path.join(payload, 'runtime/postgres', directory));
for (const name of fs.readdirSync(path.join(extract, 'pgsql/bin'))) {
  if (/^wx|^stackbuilder|\.lib$/i.test(name)) continue;
  copy(path.join(extract, 'pgsql/bin', name), path.join(payload, 'runtime/postgres/bin', name));
}
for (const name of ['server_license.txt', 'commandlinetools_3rd_party_licenses.txt']) copy(path.join(extract, 'pgsql', name), path.join(payload, 'licenses/postgres', name));
copy(path.join(windowsCache, 'Microsoft-VS2022-Redistribution.md'), path.join(payload, 'licenses/Microsoft-VS2022-Redistribution.md'));
for (const name of crtNames) copy(path.join(crt, name), path.join(payload, 'runtime/postgres/bin', name));
copy(utf8Manifest, path.join(payload, 'licenses/postgres/utf8-process.manifest'), true);
const transformedExecutables = ['initdb.exe', 'postgres.exe', 'pg_ctl.exe', 'psql.exe'].map(name => {
  const file = path.join(payload, 'runtime/postgres/bin', name), originalSha256 = sha(file);
  execFileSync(mt, ['-nologo', '-manifest', utf8Manifest, '-outputresource:' + file + ';#1'], { stdio: 'inherit', windowsHide: true });
  const packagedSha256 = sha(file);
  assert.notEqual(packagedSha256, originalSha256, 'UTF-8 process manifest must be embedded: ' + name);
  return { name, originalSha256, packagedSha256 };
});
execFileSync(path.join(nodeExtract, 'node.exe'), [path.join(nodeExtract, 'node_modules/npm/bin/npm-cli.js'), 'ci', '--omit=dev', '--ignore-scripts', '--no-audit', '--no-fund'], { cwd: app, stdio: 'inherit', windowsHide: true });
const runtime = {
  node: { version: '24.18.0', source: 'https://nodejs.org/dist/v24.18.0/node-v24.18.0-win-x64.zip', archiveSha256: sha(nodeArchive), executableSha256: sha(path.join(payload, 'runtime/node.exe')), verification: 'Matches official SHASUMS256.txt retained in the source cache' },
  postgres: { version: '18.4', source: 'https://get.enterprisedb.com/postgresql/postgresql-18.4-1-windows-x64-binaries.zip', archiveSha256: sha(pgArchive), executableSha256: sha(path.join(payload, 'runtime/postgres/bin/postgres.exe')), verification: 'Direct official HTTPS archive download; computed archive SHA256 (not an independently published checksum). Four packaged executables are modified by the UTF-8 manifest transformation below; they are not upstream-original bytes.', transformation: { reason: 'UTF-8 Windows activeCodePage for non-ASCII installation and data paths', minimumWindowsBuild: 18362, manifest: 'licenses/postgres/utf8-process.manifest', manifestSha256: sha(utf8Manifest), tool: { name: 'Microsoft SDK Manifest Tool', path: mt, sha256: sha(mt) }, executables: transformedExecutables } },
  visualCpp: { source: crt, redistribution: 'https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution', files: crtNames.map(name => ({ name, sha256: sha(path.join(crt, name)), signature: 'Valid Microsoft signature' })) }
};
const buildInputs = ['scripts/package-art-windows.cjs', 'deploy/windows-art/labos-art.iss', 'deploy/windows-art/postgres-utf8.manifest', 'frontend/package.json', 'frontend/pnpm-lock.yaml'].map(name => ({ path: name, sha256: sha(path.join(root, name)) }));
const sourceSha256 = crypto.createHash('sha256').update(JSON.stringify({ sources, buildInputs })).digest('hex');
const verifySources = () => {
  for (const source of [...sources, ...buildInputs]) assert.equal(sha(path.join(root, source.path)), source.sha256, 'Source changed during packaging: ' + source.path);
};
const manifest = { product: 'labos-art-windows-test', version, buildId, builtAt: new Date().toISOString(), gitHead: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' }).trim(), sourceTree: 'Working tree snapshot; not a formal production release', sourceSha256, runtime, buildInputs, sources };
fs.writeFileSync(path.join(payload, 'package-manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
verifySources();
execFileSync(iscc, [`/DPayloadDir=${payload}`, `/DOutputDir=${output}`, `/DProductVersion=${version}`, `/DBuildId=${buildId}`, path.join(root, 'deploy/windows-art/labos-art.iss')], { stdio: 'inherit', windowsHide: true });
verifySources();
const name = `labos-art-test-${version}-${buildId}-windows-x64-setup.exe`, installer = path.join(output, name);
manifest.installer = { name, size: fs.statSync(installer).size, sha256: sha(installer), signed: false };
fs.writeFileSync(path.join(output, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
fs.writeFileSync(path.join(output, 'SHA256SUMS.txt'), `${manifest.installer.sha256}  ${name}\n`);
console.log(JSON.stringify({ installer, manifest: path.join(output, 'manifest.json'), sha256: manifest.installer.sha256 }));
