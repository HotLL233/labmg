'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const { once } = require('node:events');
const { spawn } = require('node:child_process');
const { test } = require('node:test');
const { createTestDatabase } = require('./helpers/postgres');

test('demo seed opt-out stays empty on restart and never clears existing records', {
  skip: !process.env.LABOS_TEST_DATABASE_URL && 'Requires dedicated PostgreSQL',
  timeout: 60000
}, async t => {
  const root = path.resolve(__dirname, '..');
  const database = await createTestDatabase(t);
  const cache = process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/demo-seed');
  fs.mkdirSync(cache, { recursive: true });
  const runtime = fs.mkdtempSync(path.join(cache, 'demo-seed-'));
  t.after(() => {
    assert.equal(path.dirname(runtime), path.resolve(cache));
    fs.rmSync(runtime, { recursive: true, force: true });
  });
  async function start(flag) {
    const socket = net.createServer().listen(0, '127.0.0.1');
    await once(socket, 'listening');
    const port = socket.address().port;
    await new Promise(resolve => socket.close(resolve));
    const env = { ...process.env, DATABASE_URL: database.url, PORT: String(port),
      LABOS_RUNTIME_DIR: runtime, LABOS_ADMIN_PASSWORD: '' };
    if (flag === undefined) delete env.LABOS_SEED_DEMO;
    else env.LABOS_SEED_DEMO = flag;
    const child = spawn(process.execPath, [path.join(root, 'src/server.js')], {
      cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], env
    });
    let stderr = '';
    child.stderr.on('data', chunk => { stderr += chunk; });
    const stop = async () => {
      if (child.exitCode === null && child.signalCode === null) {
        const exited = once(child, 'exit');
        child.kill();
        await exited;
      }
    };
    t.after(stop);
    const [output] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) });
    assert.match(String(output), /LabOS:/, stderr);
    return stop;
  }
  let stop = await start('0');
  const db = await database.open();
  const count = async () => Number((await db.prepare('SELECT COUNT(*) AS total FROM records').get()).total);
  assert.equal(await count(), 0);
  await stop();
  stop = await start('0');
  assert.equal(await count(), 0, 'restart must not recreate examples');
  await stop();
  await db.prepare('INSERT INTO records(module,title,code,status,category,owner,due_date,amount,quantity,data) VALUES(?,?,?,?,?,?,?,?,?,?)')
    .run('archives', 'Synthetic retained record', 'SYN-RETAIN', '', '', '', '', 0, 0, '{}');
  stop = await start('0');
  assert.equal(await count(), 1, 'opt-out must not delete any stored record');
  await stop();
  await db.prepare('DELETE FROM records WHERE code=?').run('SYN-RETAIN');
  stop = await start(undefined);
  assert.equal(await count(), 7, 'default behavior remains compatible');
  await stop();
});
