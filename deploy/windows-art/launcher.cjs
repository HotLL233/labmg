'use strict';

const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const http = require('node:http');
const net = require('node:net');
const { spawn, execFileSync } = require('node:child_process');

const PRODUCT = 'labos-art-windows-test';
const HOME = __dirname;
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const write = (file, data) => fs.writeFileSync(file, JSON.stringify(data, null, 2) + '\n', { mode: 0o600 });
const normalized = value => path.resolve(value).replaceAll('\\', '/').toLowerCase();

function parse(argv) {
  const result = { action: argv[0] || 'start', noOpen: false };
  for (let i = 1; i < argv.length; i++) {
    if (argv[i] === '--data-dir' && argv[i + 1]) result.dataDir = argv[++i];
    else if (argv[i] === '--no-open') result.noOpen = true;
    else throw new Error('Unknown launcher argument');
  }
  if (!['start', 'serve', 'stop', 'status'].includes(result.action)) throw new Error('Unknown launcher action');
  const saved = path.join(HOME, 'data-dir.txt');
  result.dataDir ||= fs.existsSync(saved) ? fs.readFileSync(saved, 'utf8').replace(/^\uFEFF/, '').trim() : path.join(process.env.LOCALAPPDATA || os.homedir(), 'LabOS Art Test');
  if (!path.isAbsolute(result.dataDir) || result.dataDir.startsWith('\\\\')) throw new Error('Data directory must be an absolute local path');
  result.dataDir = path.resolve(result.dataDir);
  if (path.parse(result.dataDir).root === result.dataDir) throw new Error('Data directory must not be a drive root');
  if (normalized(result.dataDir) === normalized(HOME) || normalized(result.dataDir).startsWith(normalized(HOME) + '/')) throw new Error('Data directory must be outside the installation');
  return result;
}

function claim(root) {
  if (fs.existsSync(root) && fs.lstatSync(root).isSymbolicLink()) throw new Error('Refusing a linked data directory');
  const marker = path.join(root, '.labos-art-test.json');
  if (fs.existsSync(marker)) {
    if (read(marker).product !== PRODUCT) throw new Error('Data directory belongs to another application');
  } else {
    if (fs.existsSync(root) && fs.readdirSync(root).length) throw new Error('Refusing a nonempty data directory without the LabOS Art Test ownership marker');
    fs.mkdirSync(root, { recursive: true });
    if (process.platform === 'win32') {
      const sid = execFileSync('whoami.exe', ['/user', '/fo', 'csv', '/nh'], { encoding: 'utf8', windowsHide: true }).match(/S-1-[\d-]+/g)?.[0];
      if (!sid) throw new Error('Cannot determine the current Windows user');
      execFileSync('icacls.exe', [root, '/inheritance:r', '/grant:r', `*${sid}:(OI)(CI)F`, '*S-1-5-18:(OI)(CI)F'], { windowsHide: true, stdio: 'pipe' });
    }
    write(marker, { product: PRODUCT });
  }
  fs.mkdirSync(path.join(root, 'logs'), { recursive: true });
}

function port() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => { const value = server.address().port; server.close(() => resolve(value)); });
  });
}

async function request(state, route = '/status') {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port: state.controlPort, path: route, method: route === '/stop' ? 'POST' : 'GET', headers: { 'x-labos-control': state.token }, timeout: 1500 }, res => {
      let value = ''; res.on('data', chunk => { value += chunk; });
      res.on('end', () => { try { if (res.statusCode !== 200) throw new Error('Controller rejected request'); resolve(JSON.parse(value)); } catch (error) { reject(error); } });
    });
    req.on('error', reject); req.on('timeout', () => req.destroy(new Error('Controller timeout'))); req.end();
  });
}

async function current(root) {
  try {
    const state = read(path.join(root, 'run.json'));
    const status = await request(state);
    if (status.product !== PRODUCT || status.pid !== state.pid || typeof status.dataDir !== 'string' || normalized(status.dataDir) !== normalized(root) || typeof status.installation !== 'string' || normalized(status.installation) !== normalized(HOME)) return null;
    return { ...state, ...status };
  } catch { return null; }
}

function runPg(name, args, root, env = {}) {
  // The server outlives pg_ctl; inherited pipes would keep execFileSync waiting.
  const output = name === 'pg_ctl' && args[0] === 'start' ? fs.openSync(path.join(root, 'logs/postgres-control.log'), 'a') : undefined;
  try {
    return execFileSync(path.join(HOME, 'runtime/postgres/bin', name + '.exe'), args, { cwd: root, env: { ...process.env, PGCLIENTENCODING: 'UTF8', ...env }, windowsHide: true, encoding: 'utf8', timeout: 60000, stdio: output === undefined ? ['ignore', 'pipe', 'pipe'] : ['ignore', output, output] });
  } finally { if (output !== undefined) fs.closeSync(output); }
}

function assertPgIdentity(root, config) {
  const identity = runPg('psql', ['-h', '127.0.0.1', '-p', String(config.pgPort), '-U', 'labos_art', '-d', 'postgres', '-A', '-t', '-c', 'SHOW data_directory; SHOW listen_addresses;'], root, { PGPASSWORD: config.password }).trim().split(/\r?\n/);
  if (normalized(identity[0]) !== normalized(path.join(root, 'postgres')) || identity[1] !== '127.0.0.1') throw new Error('Running PostgreSQL does not match this private loopback cluster');
}

function stopOrphan(root) {
  const marker = path.join(root, '.labos-art-test.json');
  if (!fs.existsSync(marker)) return;
  if (read(marker).product !== PRODUCT) throw new Error('Data directory belongs to another application');
  const lock = path.join(root, 'launcher.lock');
  if (fs.existsSync(lock)) {
    try { process.kill(read(lock).pid, 0); throw new Error('Controller is still running or starting; retry after it finishes'); }
    catch (error) { if (error.code !== 'ESRCH') throw error; }
  }
  if (!fs.existsSync(path.join(root, 'postgres/PG_VERSION'))) return;
  try { runPg('pg_ctl', ['status', '-D', path.join(root, 'postgres')], root); }
  catch (error) { if (error.status === 3) return; throw error; }
  const config = read(path.join(root, 'config.private.json'));
  assertPgIdentity(root, config);
  runPg('pg_ctl', ['stop', '-D', path.join(root, 'postgres'), '-m', 'fast', '-w'], root);
}

async function serve(options) {
  const root = options.dataDir, lock = path.join(root, 'launcher.lock');
  claim(root);
  if (fs.existsSync(lock)) {
    const previous = read(lock);
    try { process.kill(previous.pid, 0); throw new Error('A controller may still be running; stop it with its own installation'); }
    catch (error) { if (error.code !== 'ESRCH') throw error; }
    fs.unlinkSync(lock);
  }
  fs.writeFileSync(lock, JSON.stringify({ product: PRODUCT, pid: process.pid }), { flag: 'wx' });
  let app, control, config, pgOwned = false, stopping = false;
  const logFile = path.join(root, 'logs/launcher.log');
  const log = message => fs.appendFileSync(logFile, new Date().toISOString() + ' ' + message + '\n');
  const shutdown = async () => {
    if (stopping) return; stopping = true;
    if (app) { app.stdin.end(); for (let i = 0; i < 50 && app.exitCode === null; i++) await sleep(100); if (app.exitCode === null) app.kill(); }
    if (pgOwned) {
      try { runPg('pg_ctl', ['stop', '-D', path.join(root, 'postgres'), '-m', 'fast', '-w'], root); }
      catch { stopping = false; throw new Error('PostgreSQL did not stop; preserve data and inspect postgres.log.'); }
    }
    if (control) await new Promise(resolve => control.close(resolve));
    fs.rmSync(path.join(root, 'run.json'), { force: true });
    fs.rmSync(lock, { force: true });
  };
  try {
    const configPath = path.join(root, 'config.private.json'), db = path.join(root, 'postgres');
    config = fs.existsSync(configPath) ? read(configPath) : { product: PRODUCT, password: crypto.randomBytes(32).toString('hex'), pgPort: await port() };
    if (config.product !== PRODUCT || !/^[a-f0-9]{64}$/.test(config.password) || !Number.isInteger(config.pgPort) || config.pgPort < 1024 || config.pgPort > 65535) throw new Error('Invalid local database configuration');
    write(configPath, config);
    if (!fs.existsSync(path.join(db, 'PG_VERSION'))) {
      if (fs.existsSync(db) && fs.readdirSync(db).length) throw new Error('Incomplete PostgreSQL initialization; preserve the folder and inspect logs');
      const secret = path.join(root, 'init-password.private');
      fs.writeFileSync(secret, config.password + '\n', { mode: 0o600 });
      try { fs.writeFileSync(path.join(root, 'logs/initdb.log'), runPg('initdb', ['-D', db, '-U', 'labos_art', '--pwfile=' + secret, '--auth-host=scram-sha-256', '--auth-local=scram-sha-256', '--encoding=UTF8', '--locale=C'], root)); }
      finally { fs.rmSync(secret, { force: true }); }
    }
    let running = false;
    try { runPg('pg_ctl', ['status', '-D', db], root); running = true; }
    catch (error) { if (error.status !== 3) throw error; }
    if (running) {
      assertPgIdentity(root, config);
    } else {
      // Never reuse a listener: a new port is chosen before starting our own cluster.
      config.pgPort = await port(); write(configPath, config);
      runPg('pg_ctl', ['start', '-D', db, '-l', path.join(root, 'logs/postgres.log'), '-o', `-p ${config.pgPort} -h 127.0.0.1`, '-w'], root);
    }
    pgOwned = true;
    const appPort = await port(), token = crypto.randomBytes(32).toString('hex');
    const logHandle = fs.openSync(path.join(root, 'logs/application.log'), 'a');
    const env = { ...process.env, PORT: String(appPort), LABOS_HOST: '127.0.0.1', LABOS_RUNTIME_DIR: path.join(root, 'application'), LABOS_SEED_DEMO: '0', LABOS_ADMIN_USER: 'admin', DATABASE_URL: `postgresql://labos_art:${config.password}@127.0.0.1:${config.pgPort}/postgres` };
    delete env.LABOS_ADMIN_PASSWORD;
    app = spawn(path.join(HOME, 'runtime/node.exe'), [path.join(HOME, 'server-entry.cjs')], { cwd: HOME, env, windowsHide: true, stdio: ['pipe', logHandle, logHandle] });
    fs.closeSync(logHandle);
    app.on('error', error => log('Backend process failed: ' + error.code));
    const url = `http://127.0.0.1:${appPort}/next/`;
    for (let i = 0; i < 300; i++) {
      if (app.exitCode !== null) throw new Error('Backend exited; inspect application.log');
      try {
        const response = await fetch(`http://127.0.0.1:${appPort}/api/auth/me`, { signal: AbortSignal.timeout(1000) });
        const session = response.ok ? await response.json() : null;
        if (session && typeof session.setupRequired === 'boolean' && Object.hasOwn(session, 'user')) break;
      } catch {}
      if (i === 299) throw new Error('Backend startup timed out; inspect application.log');
      await sleep(200);
    }
    control = http.createServer((req, res) => {
      if (req.headers['x-labos-control'] !== token) { res.writeHead(403); res.end(); return; }
      if ((req.method !== 'GET' || req.url !== '/status') && (req.method !== 'POST' || req.url !== '/stop')) { res.writeHead(404); res.end(); return; }
      res.setHeader('Content-Type', 'application/json'); res.end(JSON.stringify({ product: PRODUCT, pid: process.pid, dataDir: root, installation: HOME, url, appPort, pgPort: config.pgPort }));
      if (req.url === '/stop') setTimeout(() => shutdown().then(() => process.exit(0)).catch(error => log(error.message)), 100);
    });
    await new Promise((resolve, reject) => { control.once('error', reject); control.listen(0, '127.0.0.1', resolve); });
    write(path.join(root, 'run.json'), { product: PRODUCT, pid: process.pid, controlPort: control.address().port, token });
    log('Started on loopback.');
    app.on('exit', () => { if (!stopping) shutdown().then(() => process.exit(1)); });
    process.on('SIGTERM', () => shutdown().then(() => process.exit(0)));
    process.on('SIGINT', () => shutdown().then(() => process.exit(0)));
  } catch (error) { log(error.message); await shutdown(); throw error; }
}

async function main(argv) {
  const options = parse(argv), root = options.dataDir;
  if (options.action === 'serve') return serve(options);
  if (options.action === 'stop' || options.action === 'status') {
    const state = await current(root);
    if (!state && options.action === 'stop') stopOrphan(root);
    if (state && options.action === 'stop') {
      await request(state, '/stop');
      for (let i = 0; i < 300 && await current(root); i++) await sleep(200);
      if (await current(root)) throw new Error('Stop timed out; data was preserved');
    }
    console.log(JSON.stringify(state ? { running: options.action !== 'stop', url: state.url, appPort: state.appPort, pgPort: state.pgPort } : { running: false }));
    return;
  }
  claim(root);
  let state = await current(root);
  if (!state) {
    const output = fs.openSync(path.join(root, 'logs/supervisor.log'), 'a');
    const child = spawn(path.join(HOME, 'runtime/node.exe'), [__filename, 'serve', '--data-dir', root], { cwd: HOME, windowsHide: true, detached: true, stdio: ['ignore', output, output] });
    fs.closeSync(output); child.unref();
    child.on('error', () => {});
    for (let i = 0; i < 400 && !state; i++) { await sleep(200); state = await current(root); if (child.exitCode !== null) break; }
    if (!state) throw new Error('Startup failed; inspect logs/supervisor.log and logs/launcher.log in ' + root);
  }
  if (!options.noOpen) spawn('rundll32.exe', ['url.dll,FileProtocolHandler', state.url], { windowsHide: true, detached: true, stdio: 'ignore' }).unref();
  console.log(JSON.stringify({ running: true, url: state.url, appPort: state.appPort, pgPort: state.pgPort }));
}

module.exports = { parse, claim, current, normalized, PRODUCT, main };
if (require.main === module) main(process.argv.slice(2)).catch(error => {
  const message = error.message + '\n';
  try { fs.writeFileSync(path.join(HOME, 'last-launch-error.txt'), message); } catch {}
  console.error(message.trim()); process.exitCode = 1;
});
