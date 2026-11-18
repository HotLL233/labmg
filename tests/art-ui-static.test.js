'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const { once } = require('node:events');
const { spawn, execFileSync } = require('node:child_process');
const { test } = require('node:test');
const { stripTypeScriptTypes } = require('node:module');
const vm = require('node:vm');
const { createTestDatabase } = require('./helpers/postgres');

test('root entry selection requires a real Art build and never enables an SPA fallback', () => {
  const source = fs.readFileSync(path.join(__dirname, '../src/server.js'), 'utf8');
  const expression = /const name=(url\.pathname[^\n]+?),vendor=vendorFiles/.exec(source)?.[1];
  assert.ok(expression);
  const select = (pathname, exists, isFile = true) => vm.runInNewContext(expression, { url: { pathname }, artEntry: 'synthetic/next/index.html', fs: { existsSync: () => exists, statSync: () => ({ isFile: () => isFile }) } });
  assert.equal(select('/', true), 'next/index.html');
  assert.equal(select('/', false), 'index.html');
  assert.equal(select('/', true, false), 'index.html');
  assert.equal(select('/next/', false), 'next/index.html');
  assert.equal(select('/missing-route', true), 'missing-route');
});

test('fixed original hash is converted only to its exact native id and revision', async () => {
  const source = fs.readFileSync(path.join(__dirname, '../frontend/src/api/labos-client.ts'), 'utf8');
  const client = await import('data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source)).toString('base64'));
  assert.equal(client.nativeOriginalPath('#material-original=12&revision=3'), '/materials/original/12?revision=3');
  for (const hash of ['#material-original=12', '#material-original=12&revision=0', '#material-original=9007199254740992&revision=3', '#material-original=12&revision=3&redirect=https://example.invalid']) assert.equal(client.nativeOriginalPath(hash), null);
  const main = fs.readFileSync(path.join(__dirname, '../frontend/src/main.ts'), 'utf8');
  assert.match(main, /nativeOriginalPath\(location\.hash\)/);
  assert.match(main, /location\.pathname \+ location\.search \+ '#' \+ original/);
});

test('production static server prefers built native Art at root without changing API or file paths', {
  skip: !process.env.LABOS_TEST_DATABASE_URL && 'Requires dedicated PostgreSQL',
  timeout: 60000
}, async t => {
  const root = path.resolve(__dirname, '..');
  const cache = path.resolve(process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/art-static'));
  fs.mkdirSync(cache, { recursive: true });
  const directory = fs.mkdtempSync(path.join(cache, 'art-static-'));
  for (const name of ['src', 'migrations', 'package.json']) {
    fs.cpSync(path.join(root, name), path.join(directory, name), { recursive: true });
  }
  fs.symlinkSync(path.join(root, 'node_modules'), path.join(directory, 'node_modules'), 'junction');
  const next = path.join(directory, 'src/public/next');
  fs.mkdirSync(next, { recursive: true });
  const html = '<!doctype html><title>Synthetic Art production entrypoint</title>';
  fs.writeFileSync(path.join(next, 'index.html'), html);
  fs.writeFileSync(path.join(next, 'bundle.js'), 'window.syntheticArt = true;');
  const database = await createTestDatabase(t);
  const socket = net.createServer().listen(0, '127.0.0.1');
  await once(socket, 'listening');
  const port = socket.address().port;
  await new Promise(resolve => socket.close(resolve));
  const child = spawn(process.execPath, [path.join(directory, 'src/server.js')], {
    cwd: directory, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, DATABASE_URL: database.url, PORT: String(port),
      LABOS_RUNTIME_DIR: path.join(directory, 'runtime'), LABOS_ADMIN_PASSWORD: '', LABOS_SEED_DEMO: '0',
      LABOS_HOST: '127.0.0.1' }
  });
  let stderr = '';
  child.stderr.on('data', chunk => { stderr += chunk; });
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) {
      const stopped = once(child, 'exit'); child.kill(); await stopped;
    }
    assert.equal(path.dirname(directory), cache);
    fs.rmSync(directory, { recursive: true, force: true });
  });
  const [output] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) });
  assert.match(String(output), /LabOS:/, stderr);
  if (process.platform === 'win32') {
    const sockets = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'], { encoding: 'utf8', windowsHide: true });
    const owned = sockets.split(/\r?\n/).filter(line => new RegExp(`\\s${child.pid}\\s*$`).test(line));
    assert.ok(owned.some(line => line.includes(`127.0.0.1:${port}`)), 'configured server binds to loopback');
    assert.ok(!owned.some(line => line.includes(`0.0.0.0:${port}`) || line.includes(`[::]:${port}`)), 'local test server is not exposed to other machines');
  }
  const origin = `http://127.0.0.1:${port}`;
  for (const entry of ['/next', '/next/', '/next/?test=1', '/next/index.html']) {
    const response = await fetch(origin + entry);
    assert.equal(response.status, 200, entry);
    assert.match(response.headers.get('content-type'), /^text\/html/);
    assert.equal(await response.text(), html);
  }
  const asset = await fetch(origin + '/next/bundle.js');
  assert.match(asset.headers.get('content-type'), /javascript/);
  assert.equal(await asset.text(), 'window.syntheticArt = true;');
  const native = await fetch(origin + '/');
  assert.equal(native.status, 200);
  assert.equal(await native.text(), html);
  const fixedOriginal = await fetch(origin + '/#material-original=12&revision=3');
  assert.equal(fixedOriginal.status, 200);
  assert.equal(fixedOriginal.redirected, false);
  assert.equal(await fixedOriginal.text(), html);
  const session = await (await fetch(origin + '/api/auth/me')).json();
  assert.equal(session.setupRequired, true);
  assert.equal(session.user, null);
  for (const entry of ['/next/missing.js', '/next-not-an-entry', '/next/not-an-entry', '/next/%2e%2e/package.json', '/package.json']) {
    assert.equal((await fetch(origin + entry)).status, 404, entry);
  }
  fs.unlinkSync(path.join(next, 'index.html'));
  const sourceOnly = await fetch(origin + '/');
  assert.equal(sourceOnly.status, 200);
  assert.equal(await sourceOnly.text(), fs.readFileSync(path.join(directory, 'src/public/index.html'), 'utf8'));
  assert.equal((await fetch(origin + '/next/')).status, 404);
});
