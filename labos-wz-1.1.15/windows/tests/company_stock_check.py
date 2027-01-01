"""Real company workbook and its request-to-receipt flow, called by staged-smoke.py."""
import hashlib
import io
import json
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import date
from pathlib import Path


def check_company_catalog(base, token, sql):
    def call(method, path, body=None, bearer=token, file=None):
        headers = {'Authorization': 'Bearer ' + bearer} if bearer else {}
        if file is not None:
            boundary = uuid.uuid4().hex
            headers['Content-Type'] = 'multipart/form-data; boundary=' + boundary
            body = (f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="stock.xls"\r\n'
                    'Content-Type: application/vnd.ms-excel\r\n\r\n').encode() + file + f'\r\n--{boundary}--\r\n'.encode()
        elif body is not None:
            headers['Content-Type'] = 'application/json'
            body = json.dumps(body, ensure_ascii=False).encode()
        request = urllib.request.Request(base + '/api/lab/' + path, data=body, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=90) as response:
                return response.status, response.read()
        except urllib.error.HTTPError as error:
            return error.code, error.read()

    def check(method, path, body=None, bearer=token, expected=200, file=None):
        status, raw = call(method, path, body, bearer, file)
        result = json.loads(raw)
        assert (status, result['code']) == (expected, expected), (method, path, status, result.get('msg'))
        return result.get('data')

    def material(path, body=None, **options):
        return check('GET' if body is None and 'file' not in options else 'POST', 'materials/' + path, body, **options)

    def user(name, role):
        password = 'T-' + uuid.uuid4().hex + 'aA1'
        check('POST', 'users', {'username': name, 'display_name': '存货档案隔离验收', 'roles': [role], 'password': password})
        body = json.dumps({'username': name, 'password': password}).encode()
        req = urllib.request.Request(base + '/api/login', data=body, headers={'Content-Type': 'application/json'})
        with urllib.request.urlopen(req, timeout=20) as response:
            data = json.load(response)
        assert data['code'] == 200, data.get('msg')
        return data['token']

    def lookup(code, bearer=token):
        return material('purchase-catalog?' + urllib.parse.urlencode({'q': code}), bearer=bearer)['items'][0]

    def counts():
        return sql('SELECT (SELECT count(*) FROM lab_material), (SELECT count(*) FROM lab_stock), (SELECT count(*) FROM lab_movement)')

    def new_key():
        return {'requestIdempotencyKey': str(uuid.uuid4())}

    source = Path(__file__).resolve().parents[2] / 'reference/存货档案11_23.XLS'
    workbook = source.read_bytes()
    assert hashlib.sha256(workbook).hexdigest().upper() == 'AE17EDFFA1BDA91B94D3F304A6C27EB63F7C5A639298B79FC792A65D518CA023'
    staff, keeper = user('catalog_staff', 'common'), user('catalog_keeper', 'MATERIAL')
    before = counts()
    assert material('purchase-catalog')['total'] == 0
    material('purchase-catalog/import', bearer=staff, file=workbook, expected=403)
    assert material('purchase-catalog/import', bearer=keeper, file=workbook) == {'imported': 10789}
    assert material('purchase-catalog', bearer=staff)['total'] == 10789
    assert lookup('17010101008', staff)['code'] == '17010101008'
    totals = sql("SELECT count(DISTINCT category_name),count(*) FILTER (WHERE specification=''),count(*) FILTER (WHERE NOT purchasable) FROM lab_purchase_catalog")
    assert totals == '170|1992|1', totals
    material('purchase-catalog/import', file=b'invalid xls bytes', expected=400)
    assert material('purchase-catalog')['total'] == 10789 and counts() == before
    print('PASS company XLS: 10789 rows, 170 categories, blank spec, lookup by code, failed import preserves records, role grants, no stock change', flush=True)

    pair = sql("""SELECT string_agg(code,',' ORDER BY code) FROM lab_purchase_catalog
              WHERE purchasable AND specification<>'' AND length(unit)<=20
              GROUP BY name,specification,unit HAVING count(*)=2 ORDER BY min(code) LIMIT 1""").split(',')
    assert len(pair) == 2
    matched = lookup(pair[0])
    rows = lambda predicate, offset=0: lookup(sql(f'SELECT code FROM lab_purchase_catalog WHERE {predicate} ORDER BY code LIMIT 1 OFFSET {offset}'))
    missing = rows("purchasable AND specification='' AND length(unit)<=20")
    fresh = rows("purchasable AND specification<>'' AND length(unit)<=20 AND name<>'" + matched['name'].replace("'", "''") + "'")
    refused = rows('NOT purchasable')
    category = material('categories', {'name': '存货档案验证分类'})['id']
    region = material('regions', {'name': '存货档案验证区域'})['id']
    identity = lambda row: {field: row[field] for field in ('name', 'spec', 'unit')}
    master = material('catalog', {**identity(matched), 'categoryId': category, 'trackingMode': 'quantity'})['id']
    counts_before_requests = counts()
    common = {'categoryId': category, 'regionId': region, 'warehouse': 'MAIN', 'quantity': '2'}

    def batch(*items, expected=200):
        return material('requests/batch-draft', {'title': '存货档案申报验收', 'items': list(items), **new_key()}, bearer=staff, expected=expected)

    batch({**common, 'purchaseCode': refused['code']}, expected=400)
    batch({**common, 'purchaseCode': missing['code']}, expected=400)
    order = batch({**common, 'purchaseCode': pair[0]}, {**common, 'catalogId': master, 'purchaseCode': pair[1]},
                  {**common, 'purchaseCode': missing['code'], 'spec': '档案缺规格实测确认'}, {**common, 'purchaseCode': fresh['code']})
    ids = {line['purchaseCode']: line for line in order['items']}
    assert ids[pair[0]]['catalogId'] == ids[pair[1]]['catalogId'] == master
    assert ids[missing['code']]['catalogId'] is None and ids[missing['code']]['spec'] == '档案缺规格实测确认'
    assert ids[fresh['code']]['catalogId'] is None and counts() == counts_before_requests
    order_path = f"requests/{order['id']}"
    line = ids[missing['code']]
    link_path = f"{order_path}/items/{line['id']}/catalog"
    build = {'requestVersion': order['version'], 'version': line['version'], 'name': line['name'], 'spec': line['spec'],
             'unit': line['unit'], 'categoryId': category, 'trackingMode': 'quantity', 'reason': '隔离建档', **new_key()}
    material(link_path, build, bearer=staff, expected=403)
    linked = material(link_path, build, bearer=keeper)
    assert material(link_path, build, bearer=keeper)['version'] == linked['version']
    ids = {item['purchaseCode']: item for item in linked['items']}
    assert ids[missing['code']]['catalogId'] and ids[fresh['code']]['catalogId'] is None
    assert counts().split('|')[1:] == counts_before_requests.split('|')[1:]
    print('PASS declarations reuse existing IDs, require missing spec, reject blocked codes, and allow authorized transactional create-and-link', flush=True)

    submitted = material(order_path + '/submit', {'requestVersion': linked['version']}, bearer=keeper)
    import openpyxl
    expected_codes = {pair[0], pair[1], missing['code'], fresh['code']}
    for suffix, sheet in [('summary.xlsx', '汇总报送'), ('snapshot/export.xlsx?revision=1', '申报明细')]:
        status, raw = call('GET', 'materials/' + order_path + '/' + suffix, bearer=keeper)
        assert status == 200 and raw.startswith(b'PK'), (suffix, status, raw[:240].decode('utf-8', 'replace'))
        book = openpyxl.load_workbook(io.BytesIO(raw), read_only=True)
        try:
            table = list(book[sheet].values)
            column = table[0].index('公司存货编码')
            assert {row[column] for row in table[1:]} == expected_codes and len(table) == 5
        finally:
            book.close()
    assert counts().split('|')[1:] == counts_before_requests.split('|')[1:]
    line = next(item for item in submitted['items'] if item['purchaseCode'] == fresh['code'])
    receipt = material(order_path + '/receipts/confirm', {'version': submitted['version'], **new_key(), 'items': [{
        'itemId': line['id'], 'itemVersion': line['version'], 'quantity': '2', 'amountPending': True,
        'date': date.today().isoformat(), 'manufacturerStatus': 'known', 'batch': 'PURCHASE-CATALOG-SMOKE',
        'newCatalog': {**identity(fresh), 'categoryId': category, 'trackingMode': 'quantity'},
    }]}, bearer=keeper)
    assert receipt['status'] == 'approved', receipt
    detail = material(order_path)
    line = next(item for item in detail['items'] if item['purchaseCode'] == fresh['code'])
    assert line['catalogId'] and line['acceptedQtyM'] == 2000
    found = material(f"stock/batches?catalogId={line['catalogId']}&detail=1")['items']
    assert len(found) == 1 and found[0]['qtyM'] == 2000 and found[0]['amountPending']
    assert sql(f"SELECT snapshot::jsonb->>'purchaseCode' FROM lab_receipt WHERE line_id={int(line['id'])}") == fresh['code']
    print('PASS both XLSX exports preserve distinct company codes; approved receipt alone posts 2 units and retains code/price-pending state', flush=True)
