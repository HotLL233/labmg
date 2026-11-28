"""Check initial stock from a blank installation through the real HTTP API."""
from base64 import b64encode
from datetime import date
from io import BytesIO
import json
import os
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4
from xml.etree import ElementTree as ET
from zipfile import ZipFile


def xlsx_rows(template, rows, headers=None):
    """Fill the exact downloaded template (or replace its header to exercise legacy layouts)."""
    sheet = 'xl/worksheets/sheet1.xml'
    namespace = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
    output = BytesIO()
    with ZipFile(BytesIO(template)) as source, ZipFile(output, 'w') as target:
        root = ET.fromstring(source.read(sheet))
        data = root.find(namespace + 'sheetData')
        if headers:
            data.clear()
            rows = [headers, *rows]
        first = 1 if headers else 2
        dim = root.find(namespace + 'dimension')
        if dim is not None:
            dim.set('ref', f'A1:G{len(rows) + first - 1}')
        for number, values in enumerate(rows, first):
            if not values:
                continue
            row = ET.SubElement(data, namespace + 'row', {'r': str(number)})
            for col, value in enumerate(values):
                if value is None or value == '':
                    continue
                cell = ET.SubElement(row, namespace + 'c', {'r': f'{chr(65+col)}{number}'})
                if isinstance(value, str):
                    cell.set('t', 'inlineStr')
                    ET.SubElement(ET.SubElement(cell, namespace + 'is'), namespace + 't').text = value
                else:
                    ET.SubElement(cell, namespace + 'v').text = str(value)
        for name in source.namelist():
            target.writestr(name, ET.tostring(root, encoding='utf-8') if name == sheet else source.read(name))
    return output.getvalue()


def check_opening_import(base, admin, sql, scratch):
    def call(path, body=None, *, code=200, method=None, token=None, blob=False):
        req = Request(base + '/api/lab' + path, method=method,
                      headers={'Content-Type': 'application/json', 'Authorization': 'Bearer ' + (token or manager)},
                      data=None if body is None else json.dumps(body).encode())
        try:
            with urlopen(req, timeout=30) as response:
                raw = response.read()
        except HTTPError as error:
            raw = error.read()
        if blob:
            assert raw[:2] == b'PK', raw[:100]
            return raw
        result = json.loads(raw)
        assert result['code'] == code, (path, result)
        return result.get('data', result) if code == 200 else result

    call('/users', {'username': 'opening_qa', 'display_name': '期初隔离物资管理员', 'roles': ['MATERIAL'],
                    'password': 'T-' + (password := uuid4().hex) + '-aA1'}, token=admin)
    auth = Request(base + '/api/login', headers={'Content-Type': 'application/json'},
                   data=json.dumps({'username': 'opening_qa', 'password': 'T-' + password + '-aA1'}).encode())
    with urlopen(auth, timeout=30) as response:
        manager = json.load(response)['token']

    prefix = '/materials/openings'
    counts = 'SELECT concat((SELECT count(*) FROM lab_material), (SELECT count(*) FROM lab_material_region), (SELECT count(*) FROM lab_storage_place), (SELECT count(*) FROM lab_stock))'
    assert sql(counts) == '0000'
    template = call(prefix + '/template.xlsx', blob=True)
    (scratch/'期初盘库模板.xlsx').write_bytes(template)
    document = call(prefix, {'title': '首次期初盘库', 'date': date.today().isoformat()})
    path = prefix+'/'+str(document['id'])
    version = document['version']

    def payload(rows, headers=None):
        return {'version': version, 'name': '实盘清单.xlsx', 'content': b64encode(xlsx_rows(template, rows, headers)).decode()}

    first = ['滤纸', '90 mm', '盒', 2.5, '甲厂', '前处理室', '试剂柜 A／第二层']
    bad = call(path+'/import', payload([first, [], ['手套', '', '盒', 2, '', '前处理室', '试剂柜 A//第三层']]), code=400)
    assert bad['errors'][0]['row'] == 4, bad
    assert not call(path)['items'] and sql(counts) == '0000'

    valid = payload([first, ['滤纸', '90 mm', '盒', 1, '乙厂', '前处理室', '试剂柜 a/第二层'],
                     ['标签纸', None, '包', 3, None, None, None]])
    assert call(path+'/import', valid)['created'] == 3
    doc = call(path)
    valid['version'] = doc['version']
    assert call(path+'/import', valid)['skipped'] is True
    assert len(doc['items']) == 3 and all(row['catalogId'] is None and row['amountPending'] for row in doc['items'])
    assert doc['items'][0]['location'] == '试剂柜 A / 第二层' and doc['items'][2]['regionName'] == '默认区域'
    doc = call(path+'/items', {'version': doc['version'], 'name': '移液器', 'unit': '支', 'quantity': '2',
                              'trackingMode': 'unit', 'regionName': '前处理室', 'location': '仪器柜 / 上层'})
    assert sql(counts) == '0000'
    draft = call('/materials/backup', token=admin)
    assert draft['platformFormat'] == 'ruoyi-pg-v21'
    assert any(line['draft_region'] == '前处理室' and line['catalog_id'] is None for line in draft['data']['lab_opening_item'])

    # A conflicting physical location detected at posting must roll back all rows, catalogs and dictionaries.
    doc = call(path+'/items', {'version': doc['version'], 'name': '滤纸', 'spec': '90 mm', 'unit': '盒', 'quantity': '1',
                              'regionName': '前处理室', 'location': '另一柜'})
    post = call(path+'/post', {'version': doc['version'], 'requestIdempotencyKey': str(uuid4())}, code=409)
    assert '第5条' in post['msg'] and '不同批号' in post['msg'] and sql(counts) == '0000', post
    line = doc['items'][-1]
    doc = call(path+'/items/'+str(line['id']), {'version': doc['version'], 'itemVersion': line['version'],
               'reason': '删除隔离测试的冲突行'}, method='DELETE')
    post_body = {'version': doc['version'], 'requestIdempotencyKey': str(uuid4())}
    result = call(path+'/post', post_body)['opening']
    assert call(path+'/post', post_body)['opening']['id'] == result['id']
    assert result['status'] == 'posted' and result['unitCount'] == 2 and sql(counts) == '3244'
    stock = call(f'/materials/stock/batches?openingId={result["id"]}&detail=1')['items']
    filters = sorted((s['manufacturer'], s['qtyM'], s['regionName'], s['location']) for s in stock if s['name'] == '滤纸')
    assert filters == [('乙厂', 1000, '前处理室', '试剂柜 A / 第二层'), ('甲厂', 2500, '前处理室', '试剂柜 A / 第二层')], filters
    assert {s['warehouse'] for s in stock} == {'MAIN'} and all(s['amountPending'] for s in stock)
    units = call(f'/materials/stock/units?openingId={result["id"]}')['items']
    assert len({u['code'] for u in units}) == 2 and all(u['location'] == '仪器柜 / 上层' for u in units)

    legacy = call(prefix, {'title': '旧期初模板验证', 'date': date.today().isoformat()})
    version = legacy['version']
    primary = next(row for row in result['items'] if row['manufacturer'] == '甲厂')
    legacy_path = prefix+'/'+str(legacy['id'])
    assert call(legacy_path+'/import', payload([[primary['code'], 1, '前处理室', 10]], ['物资编码','数量','区域','总金额（元）']))['created'] == 1
    assert call(legacy_path)['items'][0]['catalogId'] == primary['catalogId']

    quick = call(prefix+'/quick', {'newCatalog': {'name': '刻度尺', 'unit': '把'}, 'quantity': '1', 'regionName': '测量室',
                                   'location': '抽屉 1', 'requestIdempotencyKey': str(uuid4())})
    assert quick['amountPending'] and quick['categoryId'] is None
    quick_stock = call(f'/materials/stock/batches?openingId={quick["openingId"]}&detail=1')['items']
    assert [(s['regionName'], s['location']) for s in quick_stock] == [('测量室', '抽屉 1')]
    print('PASS first-use opening import as materials manager: row errors, drafts, rollback, default region and pending prices, place creation, same-item manufacturer batches, unit labels, legacy Excel and quick entry', flush=True)

    if os.environ.get('LABOS_WZ_OPENING_UI') == '1':
        import subprocess
        (scratch/'界面盘库清单.xlsx').write_bytes(xlsx_rows(template, [['界面试剂', '500 mL', '瓶', 4, '界面厂家', '界面区域', '界面试剂柜／第一层']]))
        env = {**os.environ, 'LABOS_UI_URL': base, 'LABOS_UI_TOKEN': manager, 'LABOS_OPENING_UPLOAD': str(scratch/'界面盘库清单.xlsx')}
        browser = subprocess.run(['node', str(Path(__file__).with_name('materials-opening-import-ui.cjs'))],
                                 env=env, capture_output=True, text=True, encoding='utf-8',
                                 timeout=120, creationflags=subprocess.CREATE_NO_WINDOW)
        assert browser.returncode == 0, browser.stdout + browser.stderr
        print(browser.stdout.strip(), flush=True)
