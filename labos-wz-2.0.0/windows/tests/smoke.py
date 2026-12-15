"""Install, upgrade and uninstall the WZ package in a fresh TEMP directory under its own AppId."""
import argparse
import base64
from datetime import date
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request
import winreg
from uuid import uuid4

APP_KEY = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\{01A20892-E31C-7F63-B8BC-E8AD0812F61A}_is1'
BASE_KEY = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\{D70ECCB5-6581-46E6-943B-8BB919B2EC91}_is1'
RUN_KEY = r'Software\Microsoft\Windows\CurrentVersion\Run'
SILENT = ['/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOCANCEL']


def registry(key, name):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
            return winreg.QueryValueEx(handle, name)[0]
    except FileNotFoundError:
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--installer', required=True, type=Path)
    parser.add_argument('--previous-installer', type=Path)
    parser.add_argument('--online-download', type=Path, help='Verified QA update downloaded by UpdateProtocol')
    args = parser.parse_args()
    installer = args.installer.resolve(strict=True)
    previous = args.previous_installer.resolve(strict=True) if args.previous_installer else installer
    online = args.online_download.resolve(strict=True) if args.online_download else None
    release = re.search(r'(?:Setup|Update)-(\d+\.\d+\.\d+)-', installer.name)[1]
    small_update = '-Update-' in installer.name
    assert not small_update or args.previous_installer, 'Supply the matching full installer for the small-update test'
    old_release = re.search(r'Setup-(\d+\.\d+\.\d+)-', previous.name)[1]
    roles_upgrade = (old_release, release) == ('0.1.1', '0.1.2')
    assets_upgrade = (old_release, release) == ('0.1.2', '0.1.3')
    history_upgrade = (old_release, release) == ('0.1.5', '0.1.6')
    ui_upgrade = history_upgrade or (old_release, release) in {('0.1.3', '0.1.4'), ('0.1.4', '0.1.5')}
    backup_format = {'0.1.1': 'ruoyi-pg-v20', **dict.fromkeys(('0.1.2', '0.1.3', '0.1.4', '0.1.5', '0.1.6'), 'ruoyi-pg-v21')}
    assert re.fullmatch(r'LabOS-WZ-(?:Setup|Update)-\d+\.\d+\.\d+-windows-x64\.exe', installer.name)
    assert re.fullmatch(r'LabOS-WZ-Setup-\d+\.\d+\.\d+-windows-x64\.exe', previous.name)
    assert registry(APP_KEY, 'InstallLocation') is None and registry(RUN_KEY, 'LabOS-WZ') is None, 'An installed WZ instance already exists'
    base_registry = registry(BASE_KEY, 'InstallLocation'), registry(RUN_KEY, 'LabOS')
    root = Path(tempfile.mkdtemp(prefix='labos-wz-installer-smoke-')).resolve()
    print(f'SCRATCH={root}', flush=True)
    app, data = root/'独立版 程序', root/'独立版 数据'
    other_app, other_data = root/'完整版 程序', root/'完整版 数据'
    other_app.mkdir(); other_data.mkdir()
    (other_app/'LabOS.exe').write_bytes(b'base executable sentinel')
    (other_data/'initialized').write_bytes(b'base data sentinel')

    def run(executable, *arguments):
        return subprocess.run([str(executable), *arguments], creationflags=subprocess.CREATE_NO_WINDOW, timeout=240).returncode

    def install(directory, storage, name, executable=installer):
        return run(executable, *SILENT, f'/DIR={directory}', f'/DATADIR={storage}', '/TASKS=', f'/LOG={root/name}')

    assert install(other_app, data, 'block-full-app.log') != 0
    assert install(app, other_data, 'block-full-data.log') != 0
    if small_update:
        assert install(app, data, 'block-small-fresh.log') != 0
    assert (other_app/'LabOS.exe').read_bytes() == b'base executable sentinel'
    assert (other_data/'initialized').read_bytes() == b'base data sentinel'
    assert not (app/'LabOS.exe').exists() and registry(APP_KEY, 'InstallLocation') is None
    print('PASS installer refuses the separate product executable and data directory', flush=True)

    reserved = {8080,8088,8188,8443,8543,18080,18180,55432,55433,56379,56380,5432,6379}
    sockets = []
    while len(sockets) < 4:
        sock = socket.socket()
        sock.bind(('127.0.0.1', 0))
        if sock.getsockname()[1] in reserved:
            sock.close()
        else:
            sockets.append(sock)
    ports = [sock.getsockname()[1] for sock in sockets]
    url = f'http://127.0.0.1:{ports[0]}'
    password = 'T-' + secrets.token_hex(16) + '-aA1'
    procs = []

    def start(first=False):
        env = {**os.environ, **({'LABOS_SETUP_ADMIN_PASSWORD': password} if first else {})}
        process = subprocess.Popen([str(app/'LabOS.exe'), '--headless'], env=env, creationflags=subprocess.CREATE_NO_WINDOW)
        procs.append(process)
        for _ in range(180):
            assert process.poll() is None, 'Launcher exited during startup'
            try:
                status = json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
                if status['pid'] == process.pid:
                    if status['running']:
                        return process
                    assert not status['status'].startswith('启动失败'), status['status']
            except FileNotFoundError:
                pass
            time.sleep(1)
        raise AssertionError('Launcher did not start')

    def api(path, body=None, token=None, method=None):
        headers = {'Content-Type': 'application/json'}
        if token:
            headers['Authorization'] = 'Bearer ' + token
        request = urllib.request.Request(url+'/api'+path, headers=headers, data=json.dumps(body).encode() if body is not None else None, method=method)
        with urllib.request.urlopen(request, timeout=20) as response:
            return json.load(response)

    def material(path, body=None, token=None):
        response = api('/lab/materials' + path, body, token)
        assert response['code'] == 200, (path, response.get('msg'))
        return response['data']

    def download(path, token):
        request = urllib.request.Request(url+'/api'+path, headers={'Authorization': 'Bearer '+token})
        with urllib.request.urlopen(request, timeout=20) as response:
            return response.read()

    def login(username='admin', secret=password):
        result = api('/login', {'username': username, 'password': secret})
        assert result['code'] == 200, result.get('msg')
        return result['token']

    def sql(query):
        secret = json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))['OwnerPassword']
        process = subprocess.run([str(app/'runtime/postgresql/bin/psql.exe'), '-w', '-X', '-qAt', '-v', 'ON_ERROR_STOP=1',
                                  '-h', '127.0.0.1', '-p', str(ports[2]), '-U', 'labos_owner', '-d', 'labos'],
                                 input=query.encode(), env={**os.environ, 'PGPASSWORD': secret, 'PGCLIENTENCODING': 'UTF8'},
                                 creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True, timeout=45, check=True)
        return process.stdout.decode().strip()

    uninstaller = app/'unins000.exe'
    try:
        assert install(app, data, 'install.log', previous) == 0
        assert Path(registry(APP_KEY, 'InstallLocation')).resolve() == app
        assert (app/'labos-wz.app').read_text() == 'LabOS-WZ'
        assert json.loads((app/'install.json').read_text(encoding='utf-8-sig'))['dataDirectory'] == str(data)
        settings = dict(zip(('WebPort', 'ApiPort', 'DbPort', 'CachePort'), ports), HeapMb=512, OpenBrowser=False)
        (data/'settings.json').write_text(json.dumps(settings), encoding='utf-8')
        for sock in sockets:
            sock.close()
        proc = start(first=True)
        token = login()
        assert api('/lab/materials/meta', token=token)['code'] == 200
        sample_total = material('/purchase-catalog', token=token)['total']
        opening = None
        if args.previous_installer:
            if roles_upgrade or assets_upgrade or ui_upgrade:
                old_migrations = {file.name: file.read_bytes() for file in (app/'sql').glob('*.sql')}
                assert len(old_migrations) == (66 if roles_upgrade else 68 if assets_upgrade else 69)
            if assets_upgrade or ui_upgrade:
                for username, role in [('cover_director','LAB_MANAGER'), ('cover_staff','common')]:
                    assert api('/lab/users', {'username': username, 'role': role, 'password': password}, token)['code'] == 200
                expected_stages = ['filing']
                if assets_upgrade:
                    device_id = sql("INSERT INTO lab_record(module,section,title,data,created_by) VALUES('assets','filing','Existing equipment','{}',1) RETURNING id;")
                else:
                    director = login('cover_director')
                    asset = api('/lab/records', {'module': 'assets', 'title': 'Existing equipment',
                                                'data': {'asset_stage': 'filing'}}, director)
                    assert asset['code'] == 200, asset.get('msg')
                    device_id = str(asset['data']['id'])
                    updated_asset = api('/lab/records/'+device_id, {'version': asset['data']['version'],
                                        'data': {'asset_stage': 'calibration', 'event_note': 'Calibration complete'}}, director, method='PUT')
                    assert updated_asset['code'] == 200, updated_asset.get('msg')
                    expected_stages.append('calibration')
                    before_stages = api('/lab/records/'+device_id+'/history', token=director)['data']
                    assert [row['stage'] for row in before_stages] == expected_stages
                    if history_upgrade:
                        old_file = b'%PDF-1.7\nlegacy equipment attachment'
                        attachment = api('/lab/files', {'record_id': int(device_id), 'name': 'legacy-equipment.pdf',
                                         'content': base64.b64encode(old_file).decode()}, director)
                        assert attachment['code'] == 200, attachment.get('msg')
                        old_download = f"/lab/files/{attachment['data']['id']}/download"
            category = material('/categories', {'name': '升级前分类'}, token)['id']
            region = material('/regions', {'name': '升级前区域'}, token)['id']
            master = material('/catalog', {'name': '升级前物资', 'spec': '100 mL', 'unit': '瓶',
                                          'categoryId': category, 'trackingMode': 'quantity'}, token)['id']
            opening = material('/openings/quick', {'catalogId': master, 'regionId': region, 'warehouse': 'MAIN',
                               'quantity': '3', 'amount': '42', 'requestIdempotencyKey': str(uuid4())}, token)
            before = material('/backup', token=token)
            assert before['platformFormat'] == backup_format.get(old_release, 'ruoyi-pg-v19')
            assert any(r['id'] == opening['itemId'] for r in before['data']['lab_opening_item'])
            if roles_upgrade:
                expected_roles = {'upgrade_keeper': 'MATERIAL', 'upgrade_director': 'LAB_MANAGER',
                                  'upgrade_staff': 'common', 'upgrade_dual': 'MATERIAL'}
                old_roles = {'upgrade_keeper': ['MATERIAL'], 'upgrade_director': ['LAB_MANAGER'],
                             'upgrade_staff': ['TESTER'], 'upgrade_dual': ['LAB_MANAGER', 'MATERIAL']}
                for username, roles in old_roles.items():
                    account = api('/lab/users', {'username': username, 'display_name': username, 'roles': roles, 'password': password}, token)
                    assert account['code'] == 200, account.get('msg')
                staff = login('upgrade_staff')
                draft = material('/requests/batch-draft', {'title': '升级前待复核申报', 'requestReview': True,
                                 'requestIdempotencyKey': str(uuid4()), 'items': [{'catalogId': master, 'categoryId': category,
                                  'regionId': region, 'warehouse': 'MAIN', 'quantity': '2'}]}, staff)
                assert draft['reviewState'] == 'pending_review'
                old_backup = material('/backup', token=token)
        print('PASS actual installer starts from a Chinese path with its own registry and data', flush=True)

        config = (app/'install.json').read_bytes()
        saved_settings = (data/'settings.json').read_bytes()
        web_index = app/'web/index.html'
        original = web_index.read_bytes()
        if small_update:
            # An upgrade must replace index.html; same-version repair restores it.
            tampered = original+b'\n<!-- small update smoke -->\n'
            web_index.write_bytes(tampered)
            notice = app/'runtime/java/NOTICE'
            preserved_notice = notice.read_bytes()
            try:
                notice.write_bytes(preserved_notice+b'\nchanged\n')
                assert install(app, data, 'block-small-runtime.log') != 0
                assert proc.poll() is None and api('/lab/materials/meta', token=token)['code'] == 200
                assert web_index.read_bytes() == tampered
            finally:
                notice.write_bytes(preserved_notice)
            print('PASS small update rejects mismatched runtime before stopping or writing program files', flush=True)
        assert install(app, data, 'cover-install.log') == 0
        assert proc.wait(timeout=75) == 0
        assert registry(APP_KEY, 'DisplayVersion') == release
        assert (app/'install.json').read_bytes() == config and (data/'settings.json').read_bytes() == saved_settings
        if ui_upgrade or old_release == release:
            assert (web_index.read_bytes() == original) == (old_release == release)
        if small_update or ui_upgrade:
            for entry in json.loads((app/'files.sha256.json').read_text(encoding='utf-8-sig')):
                assert hashlib.sha256((app/entry['path']).read_bytes()).hexdigest().upper() == entry['sha256']
            assert not (app/'reuse.sha256.json').exists()
            print('PASS application updated and merged manifest matches both reused runtime and replaced files', flush=True)
        updated = start()
        token = login()
        assert material('/purchase-catalog', token=token)['total'] == sample_total
        if opening:
            preserved = material(f'/openings/{opening["openingId"]}', token=token)
            assert preserved['status'] == 'posted' and preserved['items'][0]['catalogId'] == master
            assert preserved['items'][0]['qtyM'] == 3000 and preserved['items'][0]['amountCents'] == 4200
            stock = material(f'/stock/batches?openingId={opening["openingId"]}&detail=1', token=token)['items']
            assert len(stock) == 1 and stock[0]['id'] == opening['stockId'] and stock[0]['qtyM'] == 3000
            fresh = material('/openings', {'title': '升级后期初', 'date': date.today().isoformat()}, token)
            fresh = material(f'/openings/{fresh["id"]}/items', {'version': fresh['version'], 'name': '升级后物资',
                             'unit': '盒', 'quantity': '2', 'regionName': '新区域', 'location': '盘库柜 / 第二层'}, token)
            assert fresh['items'][0]['catalogId'] is None
            posted = material(f'/openings/{fresh["id"]}/post', {'version': fresh['version'],
                              'requestIdempotencyKey': str(uuid4())}, token)['opening']
            assert posted['items'][0]['location'] == '盘库柜 / 第二层' and posted['items'][0]['amountPending']
            assert material('/backup', token=token)['platformFormat'] == backup_format.get(release, 'ruoyi-pg-v19')
            print(f'PASS {old_release} to {release} cover install retains posted stock and supports new opening rows', flush=True)
            if assets_upgrade or ui_upgrade:
                assert len(list((app/'sql').glob('*.sql'))) == (70 if history_upgrade else 69)
                assert all((app/'sql'/name).read_bytes() == content for name, content in old_migrations.items())
                director = login('cover_director')
                assert api('/getInfo', token=director)['roles'] == ['LAB_MANAGER']
                assert api('/getInfo', token=login('cover_staff'))['roles'] == ['common']
                assert api('/lab/records/'+device_id, token=director)['data']['title'] == 'Existing equipment'
                stages = api('/lab/records/'+device_id+'/history', token=director)['data']
                assert [row['stage'] for row in stages] == expected_stages
                if history_upgrade:
                    assert download(old_download, director) == old_file
                    assert api(f'/lab/records/{device_id}/service-history', token=director)['data']['items'] == []
                print(f'PASS {len(old_migrations)} unchanged migrations and retained accounts, device record and stage history', flush=True)
            if roles_upgrade:
                assert len(list((app/'sql').glob('*.sql'))) == 68
                assert all((app/'sql'/name).read_bytes() == before for name, before in old_migrations.items())
                checksums = dict(line.split('|') for line in sql('SELECT version,sha256 FROM labos_schema_migrations').splitlines())
                assert checksums == {file.name: hashlib.sha256(file.read_bytes()).hexdigest().upper() for file in (app/'sql').glob('*.sql')}
                for username, role in expected_roles.items():
                    account = api('/getInfo', token=login(username))
                    assert account['roles'] == [role], (username, account['roles'])
                path = f"/requests/{draft['id']}"
                pending = material(path, token=login('upgrade_director'))
                assert pending['reviewState'] == 'pending_review' and pending['version'] == draft['version'] and pending['canApproveReview']
                approved = material(path + '/review/approve', {'requestVersion': pending['version'],
                                    'requestIdempotencyKey': str(uuid4())}, login('upgrade_director'))
                submitted = material(path + '/submit', {'requestVersion': approved['version']}, login('upgrade_keeper'))
                assert submitted['status'] == 'submitted' and submitted['reviewApprovedBy'] != submitted['submittedBy']
                print('PASS 66 unchanged script hashes, 68 recorded migrations, old passwords and four role assignments, in-progress review continued', flush=True)
                new_backup = material('/backup', token=token)
        else:
            print('PASS same-version cover install stops only WZ and preserves its account and catalog', flush=True)

        if release == '0.1.6':
            migrations = dict(line.split('|') for line in sql('SELECT version,sha256 FROM labos_schema_migrations').splitlines())
            assert len(migrations) == 70 and '070-asset-service-history.sql' in migrations
            assert migrations == {script.name: hashlib.sha256(script.read_bytes()).hexdigest().upper() for script in (app/'sql').glob('*.sql')}
            if not history_upgrade:
                created = api('/lab/records', {'module': 'assets', 'title': 'Fresh install equipment', 'data': {'asset_stage': 'filing'}}, token)
                assert created['code'] == 200, created.get('msg')
                device_id = str(created['data']['id'])
            asset_path = f'/lab/records/{device_id}'
            version = api(asset_path, token=token)['data']['version']
            history = asset_path+'/service-history'
            calibration = api(history, {'kind': 'calibration', 'occurred_on': date.today().isoformat(),
                             'organization': 'Installation QA', 'outcome': 'pass', 'current': True, 'asset_version': version}, token)
            assert calibration['code'] == 200, calibration.get('msg')
            files = f"{history}/{calibration['data']['id']}/files"
            content = b'%PDF-1.7\ncertificate on upgraded installation'
            certificate = api(files, {'name': 'certificate.pdf', 'content': base64.b64encode(content).decode()}, token)
            assert certificate['code'] == 200, certificate.get('msg')
            assert run(app/'LabOS.exe', '--stop') == 0 and updated.wait(timeout=75) == 0
            updated = start()
            token = login()
            assert len(api(history, token=token)['data']['items']) == 1
            assert download(f"{files}/{certificate['data']['id']}/download", token) == content
            print('PASS 70 recorded migration hashes and new device history and certificate after restart', flush=True)

        if online:
            target = re.fullmatch(r'LabOS-WZ-Update-(\d+\.\d+\.\d+)-windows-x64\.exe', online.name)[1]
            size = online.stat().st_size
            digest = hashlib.sha256(online.read_bytes()).hexdigest()

            def apply_online(expected_hash):
                pending = data/'updates'/f'pending-{uuid4().hex}'
                pending.mkdir(parents=True)
                runner = pending/'LabOSUpgradePreflight.exe'
                shutil.copy2(app/runner.name, runner)
                shutil.copy2(online, pending/'update.exe')
                return run(runner, 'apply-update', str(app), str(data), release, target, expected_hash,
                           str(size), str(updated.pid), '--headless')

            assert apply_online('0'*64) == 2
            assert updated.poll() is None and api('/lab/materials/meta', token=token)['code'] == 200
            assert registry(APP_KEY, 'DisplayVersion') == release
            assert apply_online(digest) == 0, f'See {data/"logs/online-update.log"}'
            assert updated.wait(timeout=10) == 0 and registry(APP_KEY, 'DisplayVersion') == target
            status = json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            assert status['running'] and status['pid'] != updated.pid and status['url'] == url
            token = login()
            if opening:
                assert material(f'/openings/{opening["openingId"]}', token=token)['status'] == 'posted'
            assert 'loopback health OK' in (data/'logs/online-update.log').read_text(encoding='utf-8-sig')
            print(f'PASS online helper rejects wrong hash without stopping, applies {release} to {target}, restarts and retains stock', flush=True)

        if os.environ.get('LABOS_WZ_CATALOG_UI') == '1':
            ui = Path(__file__).with_name('company-stock-ui.cjs')
            subprocess.run(['node', str(ui)], env={**os.environ, 'LABOS_WZ_TEST_URL': url, 'LABOS_WZ_TEST_TOKEN': token}, check=True, timeout=180)

        assert run(uninstaller, *SILENT, f'/LOG={root/"uninstall.log"}') == 0
        assert procs[-1].wait(timeout=75) == 0
        assert not (app/'LabOS.exe').exists() and registry(APP_KEY, 'InstallLocation') is None
        assert (data/'pgdata/PG_VERSION').read_text().strip() == '18' and (data/'labos-wz.instance').is_file()
        assert (registry(BASE_KEY, 'InstallLocation'), registry(RUN_KEY, 'LabOS')) == base_registry
        print('PASS uninstall removes WZ binaries and registration and preserves its database', flush=True)

        if roles_upgrade:
            app, data = root/'恢复验收程序', root/'恢复验收数据'
            uninstaller = app/'unins000.exe'
            assert install(app, data, 'restore-install.log') == 0
            (data/'settings.json').write_text(json.dumps(settings), encoding='utf-8')
            start(first=True)
            token = login()
            confirmed_ids = {}
            for username, role in reversed(list(expected_roles.items())):
                reply = api('/lab/users', {'username': username, 'display_name': username, 'roles': [role], 'password': password}, token)
                assert reply['code'] == 200, reply.get('msg')
                confirmed_ids[username] = reply['data']['id']
            assert confirmed_ids['upgrade_director'] != submitted['reviewApprovedBy']
            assert material('/backup/preflight', old_backup, token)['totalRows'] > 0
            assert material('/backup/preflight', new_backup, token)['totalRows'] > 0
            assert material('/restore', new_backup, token)['restored']
            restored = material(path, token=token)
            assert restored['status'] == 'submitted' and restored['reviewApprovedBy'] == confirmed_ids['upgrade_director']
            assert restored['submittedBy'] == confirmed_ids['upgrade_keeper']
            assert run(uninstaller, *SILENT, f'/LOG={root/"restore-uninstall.log"}') == 0
            assert procs[-1].wait(timeout=75) == 0
            print('PASS v20 backup preflight and v21 restore remaps reviewer and submitter in an empty isolated database', flush=True)
    finally:
        for sock in sockets:
            sock.close()
        if (app/'LabOS.exe').is_file():
            run(app/'LabOS.exe', '--stop')
        if uninstaller.is_file() and Path(registry(APP_KEY, 'InstallLocation') or '.').resolve() == app:
            run(uninstaller, *SILENT, f'/LOG={root/"cleanup.log"}')


if __name__ == '__main__':
    main()
