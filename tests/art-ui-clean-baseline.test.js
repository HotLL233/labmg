'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { test } = require('node:test');
const { stripTypeScriptTypes } = require('node:module');

const root = path.resolve(__dirname, '../frontend');
const read = name => fs.readFileSync(path.join(root, name), 'utf8');
const moduleUrl = source => 'data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source)).toString('base64');

test('Art development baseline contains no template business data or demo routes', () => {
  for (const name of ['src/mock', 'src/views/system',
    'src/views/article', 'src/views/examples', 'src/views/widgets',
    'src/components/business/comment-widget', 'src/components/core/layouts/art-chat-window',
    'src/components/core/layouts/art-notification']) {
    const directory = path.join(root, name);
    const files = fs.existsSync(directory)
      ? fs.readdirSync(directory, { recursive: true, withFileTypes: true }).filter(entry => entry.isFile())
      : [];
    assert.equal(files.length, 0, name);
  }
  assert.deepEqual(fs.readdirSync(path.join(root, 'src/router/modules')), ['index.ts']);
  assert.deepEqual(fs.readdirSync(path.join(root, 'src/views/dashboard')), ['index.vue']);
  const dashboard = read('src/views/dashboard/index.vue');
  assert.match(dashboard, /getDashboard\(\).*getDashboardItems\(\)/);
  assert.match(dashboard, /canOpenModule\(item\.target, user\.info\.buttons/);
  assert.match(dashboard, /item\.visible !== 0 && item\.visible !== false/);
  assert.doesNotMatch(dashboard, /Math\.random|mock|apifox|<iframe|ecommerce|console\/index/i);
  assert.match(read('src/api/native-admin.ts'), /getDashboard = \(\) => request<DashboardData>\('\/api\/dashboard'\)/);
  assert.match(read('src/api/native-admin.ts'), /getDashboardItems = \(\) => request<DashboardItem\[\]>\('\/api\/ui-config\/dashboard'\)/);
  assert.doesNotMatch(read('src/config/modules/fastEnter.ts'),
    /Analysis|Fireworks|Chat|ChangeLog|Pricing|ArticleComment/);
  assert.doesNotMatch(read('src/api/system-manage.ts'), /\/api\/v3\/|\/api\/user\/list|\/api\/role\/list/);
});

test('Art exposes only the native route set and applies real module permissions to its menus', async () => {
  const routeUrl = moduleUrl(read('src/router/modules/index.ts'));
  const navigationUrl = moduleUrl(read('src/api/native-navigation.ts'));
  const { routeModules } = await import(routeUrl);
  assert.deepEqual(routeModules.map(route => route.path), ['/dashboard', '/materials', '/records/:module', '/datahub', '/management', '/audit', '/trash']);
  assert.deepEqual(routeModules.find(route => route.path === '/management').children.map(route => route.path), ['accounts', 'roles', 'navigation', 'dashboard']);
  const permittedComponents = new Set(['/dashboard/index', '/index/index', '/materials/workbench', '/materials/request-original', '/materials/tools', '/materials/list', '/materials/workflow', '/materials/detail', '/records/index', '/datahub/index', '/management/index', '/audit/index', '/trash/index']);
  const flatten = routes => routes.flatMap(route => [route, ...flatten(route.children || [])]);
  assert.ok(flatten(routeModules).every(route => permittedComponents.has(route.component)));
  let source = read('src/api/system-manage.ts').replace("'@/router/modules'", JSON.stringify(routeUrl)).replace("'./native-navigation'", JSON.stringify(navigationUrl));
  source = source.replace("import { useUserStore } from '@/store/modules/user'", 'let permissions = []; export const setPermissions = value => { permissions = value; }; const useUserStore = () => ({ info: { buttons: permissions } });');
  const menus = await import(moduleUrl(source));
  menus.setPermissions(['*']);
  assert.deepEqual((await menus.fetchGetMenuList()).map(route => route.path), routeModules.map(route => route.path));
  menus.setPermissions([]);
  assert.deepEqual((await menus.fetchGetMenuList()).map(route => route.path), ['/materials']);
  menus.setPermissions(['archives.read', 'backup.read', 'audit.read']);
  assert.deepEqual((await menus.fetchGetMenuList()).map(route => route.path), ['/materials', '/records/:module', '/datahub', '/audit']);
  menus.setPermissions(['permissions.write']);
  assert.deepEqual((await menus.fetchGetMenuList()).map(route => route.path), ['/materials']);
});

test('Art baseline records the verified official revision and keeps the same-origin API', () => {
  const upstream = JSON.parse(read('upstream.json'));
  assert.equal(upstream.repository, 'https://github.com/Daymychen/art-design-pro');
  assert.equal(upstream.commit, 'f3aaf58eec1a0e988f162352c33862327a484f95');
  assert.equal(upstream.latestRelease, 'v3.0.2');
  assert.ok(read('LICENSE').includes('MIT License'));
  assert.doesNotMatch(read('vite.config.ts'), /apifox|apifoxmock/);
  assert.match(read('src/components/core/layouts/art-menus/art-sidebar-menu/index.vue'),
    /isDualMenuCollapsed/);
  assert.doesNotMatch(read('package.json'), /"clean:dev"/);
});
