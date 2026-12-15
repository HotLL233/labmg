import base64
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def check_assets_permissions(base, admin, password, sql):
    def call(path, method='GET', body=None, token=admin, status=200):
        req = Request(base+'/api'+path, method=method, headers={
            'Authorization': 'Bearer '+token, 'Content-Type': 'application/json'},
            data=None if body is None else json.dumps(body).encode())
        try:
            response = urlopen(req, timeout=20)
        except HTTPError as error:
            response = error
        with response:
            assert response.status == status, (method, path, response.status, response.read())
            raw = response.read()
            if 'json' not in response.headers.get('Content-Type', ''):
                return raw
            result = json.loads(raw)
            assert result['code'] == status, (method, path, result)
            return result.get('data', result)

    def login(name, role):
        call('/lab/users', 'POST', {'username': name, 'role': role, 'password': password})
        return call('/login', 'POST', {'username': name, 'password': password})['token']

    common = login('asset_smoke_common', 'common')
    director = login('asset_smoke_director', 'LAB_MANAGER')
    roles = '/lab/permissions/roles/'
    current = next(row for row in call('/lab/permissions')['roles'] if row['role'] == 'common')
    records = '/lab/records'
    read, write, delete = ['records.assets.'+action for action in ('read', 'write', 'delete')]

    def save(grants, version, role='common', **kwargs):
        return call(roles+role, 'PUT', {'permissions': grants, 'version': version}, **kwargs)

    call(records, token=common, status=403)
    save([read], current['version'], token=director, status=403)
    save([read], current['version'], role='admin', status=403)
    save(['materials.read', 'materials.request.review'], current['version'], status=403)
    save([write], current['version'], status=400)
    save(['system.role.edit'], current['version'], status=400)
    today = datetime.now(timezone(timedelta(hours=8))).date()
    day = lambda offset: (today + timedelta(days=offset)).isoformat()
    asset = call(records, 'POST', {'module': 'assets', 'title': 'Smoke equipment', 'code': 'QA-OLD-NUMBER',
                                  'data': {'asset_stage': 'filing', 'asset_no': 'QA-ASSET-2026', 'calibration_due': day(-1)}}, director)
    path = records+'/'+str(asset['id'])
    timeline = path+'/service-history'
    payload = {'version': asset['version'], 'data': {'asset_stage': 'calibration', 'event_note': 'Calibration completed'}}
    call(path, 'PUT', payload, director)
    assert [event['stage'] for event in call(path+'/history', token=director)] == ['filing', 'calibration']
    call(path, 'PUT', payload, director, status=409)
    file = b'%PDF-1.7\nsmoke attachment'
    attachment = call('/lab/files', 'POST', {'record_id': asset['id'], 'name': 'smoke.pdf', 'content': base64.b64encode(file).decode()}, director)
    download = f"/lab/files/{attachment['id']}/download"
    call(download, token=common, status=403)
    updated = save([read], current['version'])
    assert call(path, token=common)['id'] == asset['id']
    assert call(download, token=common) == file
    def summary(record_path, status, offset=None, source='history', token=director):
        expected = {'status': status, 'date': '' if offset is None else day(offset), 'source': source}
        assert call(record_path, token=token)['calibration'] == expected
    summary(path, 'overdue', -1, 'legacy')
    for key in ('QA-ASSET-2026', 'QA-OLD-NUMBER'):
        listing = call(records + f'?module=assets&q={key}&from=2000-01-01&to={day(1)}', token=director)
        assert [row['id'] for row in listing] == [asset['id']]
        assert listing[0]['calibration']['status'] == 'overdue'

    def calibration(occurred, due, outcome='pass'):
        return {'kind': 'calibration', 'occurred_on': day(occurred), 'organization': '校准示例机构', 'outcome': outcome,
                'reference_no': f'QA-CAL-{occurred}', 'next_due_on': '' if due is None else day(due)}

    def register(record_path, draft, current=False, **kwargs):
        version = call(record_path, token=director)['version']
        return call(record_path+'/service-history', 'POST', {**draft, 'current': current, 'asset_version': version}, **kwargs)

    def file_payload(name, content, **fields):
        return {'name': name, 'content': base64.b64encode(content).decode(), **fields}

    prior, newest = calibration(-2, 31), calibration(0, 30)
    first = register(path, prior, True, token=director)['id']
    summary(path, 'scheduled', 31)
    version = call(path, token=director)['version']
    recent = register(path, newest, True, token=director)['id']
    summary(path, 'upcoming', 30)
    call(timeline, 'POST', {**newest, 'current': True, 'asset_version': version}, director, status=409)
    register(path, prior, True, token=director, status=409)
    repair = {'kind': 'maintenance', 'occurred_on': day(-1), 'fault': '光源不稳定', 'work_done': '更换电源模块', 'outcome': 'repaired'}
    repaired = register(path, repair, token=director)['id']
    summary(path, 'upcoming', 30)
    items = call(timeline, token=common)['items']
    assert [row['id'] for row in items] == [recent, repaired, first]
    assert not any(row['files'] for row in items)
    file1, file2 = b'%PDF-1.7\nfirst certificate', b'%PDF-1.7\nsecond certificate'
    first_files, recent_files = f'{timeline}/{first}/files', f'{timeline}/{recent}/files'
    cert1 = call(first_files, 'POST', file_payload('初次校准证书.pdf', file1), director)['id']
    cert2 = call(recent_files, 'POST', file_payload('复校证书.pdf', file2), director)['id']
    fetch1, fetch2 = f'{first_files}/{cert1}/download', f'{recent_files}/{cert2}/download'
    assert call(fetch1, token=common) == file1 and call(fetch2, token=common) == file2
    call(recent_files, 'POST', file_payload('复校证书.pdf', b'not a PDF'), director, status=400)
    call(recent_files, 'POST', file_payload('超限.pdf', file2.ljust(5*1024*1024+1, b'x')), director, status=413)
    call(first_files, 'POST', file_payload('错归属.pdf', file2, replaces_id=cert2), director, status=404)
    call(f'{first_files}/{cert2}/download', token=director, status=404)
    register(path, newest, token=common, status=403)
    call(recent_files, 'POST', file_payload('禁止写入.pdf', file2), common, status=403)
    call(f'{timeline}/{recent}/end', 'POST', {'reason': '无写权限'}, common, status=403)

    other = call(records, 'POST', {'module': 'assets', 'title': '设备归属与日期测试', 'due_date': day(10),
                                   'data': {'asset_stage': 'filing'}}, director)
    other_path = records+'/'+str(other['id'])
    summary(other_path, 'missing', source='none')
    current_other = register(other_path, calibration(0, 0), True, token=director)['id']
    summary(other_path, 'upcoming', 0)
    call(f'{other_path}/service-history/{recent}/files/{cert2}/download', token=director, status=404)
    call(f'{other_path}/service-history/{recent}/files', 'POST', file_payload('错设备.pdf', file2), director, status=404)
    assert call(other_path+'/service-history?focus='+str(recent), token=common)['items'][0]['id'] == current_other

    def scope(section):
        return int(sql(f"""WITH permission AS (
            INSERT INTO sys_menu(menu_id,menu_name,menu_type,perms,status)
            SELECT max(menu_id)+1,'QA asset section','F','records:assets:{section}:read','0' FROM sys_menu RETURNING menu_id
            ) INSERT INTO sys_role_menu(role_id,menu_id)
            SELECT role_id,menu_id FROM sys_role CROSS JOIN permission WHERE role_key='common' RETURNING menu_id;"""))

    for section in ('calibration', 'filing'):
        scoped = scope(section)
        try:
            if section == 'calibration':
                assert [row['kind'] for row in call(timeline, token=common)['items']] == ['calibration']*2
                assert call(timeline+'?kind=maintenance', token=common)['items'] == []
                call(other_path+'/service-history', token=common, status=403)
            else:
                summary(other_path, 'hidden', source='none', token=common)
                assert call(other_path+'/service-history', token=common)['total'] == 0
        finally:
            sql(f'DELETE FROM sys_role_menu WHERE menu_id={scoped}; DELETE FROM sys_menu WHERE menu_id={scoped};')

    replacement = call(recent_files, 'POST', file_payload('复校证书修订.pdf', b'%PDF-1.7\nupdated certificate', replaces_id=cert2), director)['id']
    fetch_replacement = f'{recent_files}/{replacement}/download'
    assert call(fetch2, token=director) == file2
    assert call(fetch_replacement, token=director) == b'%PDF-1.7\nupdated certificate'
    call(recent_files, 'POST', file_payload('重复替换.pdf', file2, replaces_id=cert2), director, status=409)
    version = call(path, token=director)['version']
    call(path, 'PUT', {'version': version, 'data': {'calibration_due': day(21)}}, director, status=400)
    end = f'{timeline}/{recent}/end'
    corrected = call(end, 'POST', {'asset_version': version, 'reason': '补充结论', 'replacement': calibration(0, 30, 'pending')}, director)['id']
    items = call(timeline+'?kind=calibration&focus='+str(corrected), token=director)['items']
    assert [row['id'] for row in items] == [corrected, recent, first]
    assert items[0]['replaces_id'] == recent and items[1]['replaced_by'] == corrected
    assert items[1]['ended_at'] and items[1]['end_reason'] == '补充结论' and items[1]['ended_actor']
    assert items[1]['files'][-1]['replaces_id'] == cert2
    assert call(fetch2, token=director) == file2
    call(recent_files, 'POST', file_payload('已结束.pdf', file2), director, status=409)
    summary(path, 'attention')
    failed = register(path, calibration(0, 30, 'fail'), True, token=director)['id']
    summary(path, 'attention')
    version = call(path, token=director)['version']
    call(f'{timeline}/{failed}/end', 'POST', {'asset_version': version,'reason': '原始结论作废'}, director)
    summary(path, 'attention')
    register(other_path, calibration(0, None), True, token=director)
    summary(other_path, 'missing')
    version = call(other_path, token=director)['version']
    call(other_path, 'PUT', {'version': version, 'data': {'asset_stage': 'retired'}}, director)
    summary(other_path, 'retired')
    call(path, 'PUT', payload, common, status=403)
    call(records+'?module=finance', token=common, status=403)
    save([], current['version'], status=409)

    if os.environ.get('LABOS_WZ_ASSETS_UI') == '1':
        subprocess.run(['node', str(Path(__file__).with_name('assets-permissions-ui.cjs'))], check=True, timeout=90,
                       env={**os.environ, 'LABOS_UI_URL': base, 'LABOS_UI_TOKEN': admin, 'LABOS_COMMON_TOKEN': common,
                            'LABOS_ASSET_ID': str(asset['id'])})

    updated = save([read, write, delete, 'trash.read', 'trash.write'], updated['version'])
    call(path, 'DELETE', token=common)
    call(path, token=common, status=404)
    call(timeline, token=director, status=404)
    call(fetch2, token=director, status=404)
    trash = '/lab/trash'
    assert any(row['id'] == asset['id'] for row in call(trash, token=common))
    call(f"{trash}/{asset['id']}", 'DELETE', token=common, status=403)
    call(f"{trash}/{asset['id']}", 'DELETE', status=409)
    call(f"{trash}/{asset['id']}/restore", 'POST', token=common)
    assert call(download, token=common) == file
    assert call(fetch1, token=common) == file1 and call(fetch2, token=common) == file2
    save([], updated['version'])
    call(path, token=common, status=403)
    call(download, token=common, status=403)
    assert 'materials:basic' in call('/getInfo', token=common)['permissions']
    assert len(call('/lab/audit?entity=role_permissions&page=1')['items']) >= 3
    print('PASS two calibrations and repair, separate certificates and revisions, due boundaries, read and section scope, trash and old history', flush=True)
    return {url: call(url) for url in (timeline, path+'/history', download, fetch1, fetch2, fetch_replacement)}
