"""Rehearse an opening-state, opening-price, or measured-remainder upgrade in a disposable directory; no installed instance is touched."""
import gzip, hashlib, json, os, pathlib, secrets, shutil, socket, subprocess, tempfile, time, urllib.error, urllib.request

stage=pathlib.Path(os.environ.get('LABOS_OLD_STAGE') or pathlib.Path(__file__).resolve().parents[1]/'build'/'stage').resolve()
priceUpgrade=os.environ.get('LABOS_OPENING_PRICE_UPGRADE')=='1'
remainderUpgrade=os.environ.get('LABOS_REMAINDER_UPGRADE')=='1'
assert not (priceUpgrade and remainderUpgrade)
oldCount,newCount,oldVersion,newVersion,migrations=(62,64,'0.3.23','0.3.24',('063-open-bottle-returns.sql','064-measured-remainders.sql')) if remainderUpgrade else (61,62,'0.3.22','0.3.23',('062-opening-price.sql',)) if priceUpgrade else (60,61,'0.3.21','0.3.22',('061-opening-reopen.sql',))
assert (stage/'LabOS.exe').is_file() and (stage/'files.sha256.json').is_file() and len(list((stage/'sql').glob('*.sql')))==oldCount and all(not (stage/'sql'/name).exists() for name in migrations), 'Incorrect old stage'
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-package-smoke-')).resolve()
app=root/'程序 中文'; data=root/'数据 中文'; shutil.copytree(stage,app); data.mkdir()
assert app.is_relative_to(root) and data.is_relative_to(root) and app!=data
(app/'install.json').write_text(json.dumps({'dataDirectory':str(data)},ensure_ascii=False),encoding='utf-8')
# Simulate the old 0.2.0 sidecar left behind during an in-place upgrade.
stale=app/'web/index.html.gz';assert not stale.exists();stale.write_bytes(gzip.compress(b'<html><script src="/static/js/obsolete.js"></script></html>'))
reserved={8080,8088,18080,55432,56379,5432,6379}
ports=[]; held=[]
while len(ports)<4:
    sock=socket.socket();sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
    if port in reserved or port in ports: sock.close();continue
    held.append(sock);ports.append(port)
web,db,cache,api=ports
(data/'settings.json').write_text(json.dumps({'WebPort':web,'DbPort':db,'CachePort':cache,'ApiPort':api,'HeapMb':512,'AllowLan':False,'OpenBrowser':False}),encoding='utf-8')
password='T-'+secrets.token_hex(16)+'-aA1';proc=None; base=f'http://127.0.0.1:{web}'
def digest(file):
    h=hashlib.sha256()
    with file.open('rb') as stream:
        for chunk in iter(lambda:stream.read(1024*1024),b''):h.update(chunk)
    return h.digest()

def stop():
    global proc
    if proc is not None and proc.poll() is None:
        run=subprocess.run([str(app/'LabOS.exe'),'--stop'],creationflags=subprocess.CREATE_NO_WINDOW,timeout=75,capture_output=True)
        assert run.returncode==0, f'isolated launcher stop failed: {run.returncode}'
        proc.wait(timeout=75)
    proc=None

def start(first=False):
    global proc
    env=os.environ.copy()
    if first: env['LABOS_SETUP_ADMIN_PASSWORD']=password
    proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],env=env,creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(300):
        time.sleep(1)
        if proc.poll() is not None: raise AssertionError('isolated launcher exited; see '+str(data/'logs'))
        try:
            status=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            if status.get('pid')==proc.pid and status.get('running'): return
            if status.get('pid')==proc.pid and status.get('status','').startswith('启动失败'): raise AssertionError(status['status'])
        except FileNotFoundError: pass
    raise AssertionError('isolated launcher startup timeout; see '+str(data/'logs'))

def sql(query):
    secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))
    env=os.environ.copy();env['PGPASSWORD']=secret['OwnerPassword'];env['PGCLIENTENCODING']='UTF8'
    p=subprocess.run([str(app/'runtime/postgresql/bin/psql.exe'),'-w','-X','-q','-A','-t','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',str(db),'-U','labos_owner','-d','labos'],input=(query+'\n').encode(),env=env,capture_output=True,timeout=30,creationflags=subprocess.CREATE_NO_WINDOW)
    assert p.returncode==0,p.stderr.decode('utf-8','replace');return p.stdout.decode('utf-8').strip()

def captcha_answer(uuid):
    secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))
    def wire(parts):
        encoded=[str(part).encode('utf-8') for part in parts]
        return b'*'+str(len(encoded)).encode()+b'\r\n'+b''.join(b'$'+str(len(value)).encode()+b'\r\n'+value+b'\r\n' for value in encoded)
    with socket.create_connection(('127.0.0.1',cache),timeout=8) as conn:
        conn.sendall(wire(['AUTH',secret['CachePassword']])+wire(['GET','captcha_codes:'+uuid]));f=conn.makefile('rb');assert f.readline()==b'+OK\r\n';header=f.readline();assert header.startswith(b'$') and int(header[1:-2])>=1
        size=int(header[1:-2]);value=f.read(size);assert f.read(2)==b'\r\n'
    try:return str(json.loads(value))
    except (ValueError,UnicodeDecodeError):return value.decode('utf-8')

def request(path,body=None,token=None):
    headers={'Content-Type':'application/json'}
    if token:headers['Authorization']='Bearer '+token
    req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode('utf-8'),headers=headers)
    try:
        with urllib.request.urlopen(req,timeout=20) as res:return res.status,res.read()
    except urllib.error.HTTPError as e:return e.code,e.read()

# Upgrade rehearsal: old staged application first, then overlay candidate in the same disposable app only.
def login():
    status,raw=request('/api/captchaImage');challenge=json.loads(raw);assert status==200 and challenge.get('captchaEnabled')
    answer=captcha_answer(challenge['uuid']);status,raw=request('/api/login',{'username':'admin','password':password,'code':answer,'uuid':challenge['uuid']})
    result=json.loads(raw);assert status==200 and result.get('code')==200,(status,result.get('msg'));return result['token']
def ok(path,body=None,bearer=None):
    status,raw=request(path,body,bearer);result=json.loads(raw);assert status==200 and result.get('code')==200,(path,status,result.get('msg'));return result.get('data')
try:
    for sock in held:sock.close()
    held.clear();start(True);oldToken=login()
    cat=ok('/api/lab/materials/categories',{'name':'升级测试分类'},oldToken)['id']
    reg=ok('/api/lab/materials/regions',{'name':'升级测试区域'},oldToken)['id']
    material=ok('/api/lab/materials/catalog',{'name':'升级测试物资','spec':'500ml','unit':'瓶','categoryId':cat,'trackingMode':'quantity'},oldToken)['id']
    import uuid
    before=ok('/api/lab/materials/openings/quick',{'catalogId':material,'regionId':reg,'warehouse':'MAIN','batch':'UPGRADE','quantity':'2','amount':'12.34','requestIdempotencyKey':str(uuid.uuid4())},oldToken)
    stockId=before['stockId']
    issueRoute='/api/lab/materials/issues'
    adjRoute='/api/lab/materials/stock/adjustments'
    stockIdentity={'catalogId':material,'regionId':reg,'warehouse':'MAIN','batch':'UPGRADE','stockId':stockId}
    def dispatch(quantity,bearer):
        issue=ok(issueRoute,{**stockIdentity,'quantity':quantity,'purpose':'升级余量验证','requestIdempotencyKey':str(uuid.uuid4())},bearer)['issue']
        return ok(f"{issueRoute}/{issue['id']}/dispatch",{'version':issue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer)['issue']
    def returnStock(issue,bearer,**fields):
        return ok(adjRoute,{**stockIdentity,'issueId':issue['id'],'adjustKind':'return','direction':'increase','reason':'升级测试退库','date':'2026-11-23','requestIdempotencyKey':str(uuid.uuid4()),**fields},bearer)
    if remainderUpgrade:
        legacyReturn=returnStock(dispatch('0.5',oldToken),oldToken,quantity='0.5',amount='3.09')
    ok('/api/lab/materials/stock/opening/close',{'reason':'升级前关闭'},oldToken)
    assert sql('SELECT closed FROM lab_opening_state WHERE id=1')=='t'
    assert sql("SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id="+str(before['stockId']))=='2000:1234'
    assert sql('SELECT count(*) FROM labos_schema_migrations')==str(oldCount)
    stop()
    candidate=pathlib.Path(os.environ['LABOS_TEST_STAGE']).resolve();assert candidate.is_relative_to((pathlib.Path(__file__).resolve().parents[1]/'build').resolve()) and all((candidate/'sql'/name).is_file() for name in migrations)
    shutil.copytree(candidate,app,dirs_exist_ok=True)
    start();token=login()
    assert sql('SELECT count(*) FROM labos_schema_migrations')==str(newCount)
    assert sql('SELECT closed FROM lab_opening_state WHERE id=1')=='t'
    assert sql("SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id="+str(before['stockId']))=='2000:1234'
    assert ok('/api/lab/materials/stock/opening/reopen',{'reason':'升级后继续期初'},token)['openingClosed'] is False
    after=ok('/api/lab/materials/openings/quick',{'catalogId':material,'regionId':reg,'warehouse':'MAIN','batch':'UPGRADE','quantity':'1','amount':'5','requestIdempotencyKey':str(uuid.uuid4())},token)
    assert after['kind']=='opening' and after['stockId']==before['stockId']
    assert sql("SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id="+str(before['stockId']))=='3000:1734'
    assert sql("SELECT count(*) FROM lab_audit_event WHERE action='OPENING_REOPEN' AND detail='升级后继续期初'")=='1'
    if priceUpgrade:
        pending=ok('/api/lab/materials/openings/quick',{'catalogId':material,'regionId':reg,'warehouse':'MAIN','batch':'UPGRADE','quantity':'1','amountPending':True,'requestIdempotencyKey':str(uuid.uuid4())},token)
        assert pending['amountPending'] and pending['stockId']==before['stockId']
        assert sql("SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id="+str(before['stockId']))=='4000:1734'
        path=f"/api/lab/materials/opening-items/{pending['itemId']}/price"
        price=ok(path,bearer=token);assert price['state']=='pending' and price['amountCents'] is None
        confirmed=ok(path,{'stockId':price['stockId'],'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'6','reason':'升级后期初补价','requestIdempotencyKey':str(uuid.uuid4())},token)
        assert confirmed['amountCents']==600 and not confirmed['stockAmountPending']
        assert sql("SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id="+str(before['stockId']))=='4000:2334'
    if remainderUpgrade:
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE id={legacyReturn['id']} AND bottle_opened_on IS NULL AND measured_remainder IS NULL")=='1'
        returned=returnStock(dispatch('1',token),token,bottleOpenedOn='2026-11-23',measureUnit='mL',packageCapacity='500',measuredRemainder='300')
        rows=ok(f'/api/lab/materials/stock/batches?catalogId={material}&detail=1',bearer=token)['items']
        assert rows[0]['qtyM']==2600 and rows[0]['amountCents']==1503
        assert rows[0]['openedBottles']==[{'id':returned['id'],'stockId':stockId,'openedDate':'2026-11-23','remainingQtyM':600,'measureUnit':'mL','measuredRemainder':'300'}]
        assert ok('/api/lab/materials/backup',bearer=token)['platformFormat']=='ruoyi-pg-v20'
        print('PASS preserved prior return, measured 300 mL, quantity, cost and v20 backup after upgrade',flush=True)
    stop();start();assert sql('SELECT count(*) FROM labos_schema_migrations')==str(newCount) and sql('SELECT closed FROM lab_opening_state WHERE id=1')=='f'
    print(f'PASS {oldVersion} closed opening upgraded to {newVersion}: migration, old stock, authorized reopen, new opening and restart'+(', including pending pricing' if priceUpgrade else ''),flush=True)
finally:
    for sock in held:sock.close()
    if proc is not None:stop()
print('SCRATCH='+str(root),flush=True)

