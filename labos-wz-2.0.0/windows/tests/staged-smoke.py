"""Smoke the exact staged package in a disposable user-data directory, without installing or touching HKCU.
All four loopback ports are dynamically chosen and explicitly exclude production defaults.
"""
import base64, gzip, hashlib, json, os, pathlib, secrets, shutil, socket, subprocess, tempfile, time, urllib.error, urllib.request

def historical_return(sql, issue_id, stock_id, qty, cents, mode='fixed'):
    """Reconstruct an immutable return from a version that predates cumulative pricing."""
    result = sql(f"""
        DO $$ DECLARE a bigint; m bigint; BEGIN
            INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,actor_id,return_cost_mode)
            VALUES({stock_id},'return','increase',{qty},{cents},{issue_id},'升级前退库',CURRENT_DATE,1,'{mode}') RETURNING id INTO a;
            INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot)
            SELECT id,{qty},{cents},'adjustment:'||a,1,location FROM lab_stock WHERE id={stock_id} RETURNING id INTO m;
            UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a;
            UPDATE lab_stock SET qty_m=qty_m+{qty},amount_cents=amount_cents+{cents},version=version+1 WHERE id={stock_id};
        END $$;
        SELECT id,movement_id FROM lab_stock_adjustment WHERE stock_id={stock_id} AND issue_id={issue_id} ORDER BY id DESC LIMIT 1;
    """)
    adjustment_id, movement_id = map(int, result.split('|'))
    return {'id':adjustment_id,'movementId':movement_id}

stage=pathlib.Path(os.environ.get('LABOS_TEST_STAGE',str(pathlib.Path(__file__).resolve().parents[1]/'build/stage'))).resolve()
assert stage.is_relative_to((pathlib.Path(__file__).resolve().parents[1]/'build').resolve()), 'stage outside build workspace'
assert (stage/'LabOS.exe').is_file() and (stage/'files.sha256.json').is_file(), 'Package staging incomplete'
old_stage=None
if os.environ.get('LABOS_OLD_STAGE'):
    old_stage=pathlib.Path(os.environ['LABOS_OLD_STAGE']).resolve()
    assert old_stage.is_relative_to(stage.parent) and old_stage!=stage
    assert (old_stage/'files.sha256.json').is_file() and not (old_stage/'sql/072-cumulative-return-cost.sql').exists()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-package-smoke-')).resolve()
app=root/'程序 中文'; data=root/'数据 中文'; shutil.copytree(old_stage or stage,app); data.mkdir()
# Optional development candidate is copied only into the disposable app, never the installed instance.
candidate=os.environ.get('LABOS_TEST_CANDIDATE_JAR')
if candidate:
    candidate=pathlib.Path(candidate).resolve(); assert candidate.is_file()
    shutil.copy2(candidate,app/'app/labos.jar')
candidateWeb=os.environ.get('LABOS_TEST_CANDIDATE_WEB')
if candidateWeb:
    candidateWeb=pathlib.Path(candidateWeb).resolve(); assert (candidateWeb/'index.html').is_file()
    shutil.copytree(candidateWeb,app/'web',dirs_exist_ok=True)
candidateSql=os.environ.get('LABOS_TEST_CANDIDATE_SQL')
if candidateSql:
    candidateSql=pathlib.Path(candidateSql).resolve(); assert candidateSql.is_dir()
    for source in candidateSql.glob('*.sql'):
        target=app/'sql'/source.name
        if target.exists(): assert target.read_bytes()==source.read_bytes(), 'published migration changed: '+source.name
        else: shutil.copy2(source,target)
assert app.is_relative_to(root) and data.is_relative_to(root) and app!=data
(app/'install.json').write_text(json.dumps({'dataDirectory':str(data)},ensure_ascii=False),encoding='utf-8')
# Simulate the old 0.2.0 sidecar left behind during an in-place upgrade.
stale=app/'web/index.html.gz';assert not stale.exists();stale.write_bytes(gzip.compress(b'<html><script src="/static/js/obsolete.js"></script></html>'))
reserved={8080,8088,8188,8443,8543,18080,18180,55432,55433,56379,56380,5432,6379}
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
    started=time.monotonic()
    proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],env=env,creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(300):
        time.sleep(1)
        if proc.poll() is not None: raise AssertionError('isolated launcher exited; see '+str(data/'logs'))
        try:
            status=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            if status.get('pid')==proc.pid and status.get('running'): return time.monotonic()-started
            if status.get('pid')==proc.pid and status.get('status','').startswith('启动失败'): raise AssertionError(status['status'])
        except FileNotFoundError: pass
    raise AssertionError('isolated launcher startup timeout; see '+str(data/'logs'))

def sql(query):
    secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))
    env=os.environ.copy();env['PGPASSWORD']=secret['OwnerPassword'];env['PGCLIENTENCODING']='UTF8'
    p=subprocess.run([str(app/'runtime/postgresql/bin/psql.exe'),'-w','-X','-q','-A','-t','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',str(db),'-U','labos_owner','-d','labos'],input=(query+'\n').encode(),env=env,capture_output=True,timeout=30,creationflags=subprocess.CREATE_NO_WINDOW)
    assert p.returncode==0,p.stderr.decode('utf-8','replace');return p.stdout.decode('utf-8').strip()

def redisCommand(*parts):
    secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))
    def wire(parts):
        encoded=[part if isinstance(part,bytes) else str(part).encode('utf-8') for part in parts]
        return b'*'+str(len(encoded)).encode()+b'\r\n'+b''.join(b'$'+str(len(value)).encode()+b'\r\n'+value+b'\r\n' for value in encoded)
    with socket.create_connection(('127.0.0.1',cache),timeout=8) as conn:
        conn.sendall(wire(['AUTH',secret['CachePassword']])+wire(parts));f=conn.makefile('rb');assert f.readline()==b'+OK\r\n';header=f.readline()
        if header.startswith(b':'):return int(header[1:-2])
        if header.startswith(b'+'):return header
        assert header.startswith(b'$'),header
        size=int(header[1:-2]);
        if size < 0:return None
        value=f.read(size);assert f.read(2)==b'\r\n';return value

def captcha_answer(uuid):
    value=redisCommand('GET','captcha_codes:'+uuid);assert value
    try:return str(json.loads(value))
    except (ValueError,UnicodeDecodeError):return value.decode('utf-8')

def request(path,body=None,token=None,*,method=None,integration_token=None):
    headers={'Content-Type':'application/json'}
    if token:headers['Authorization']='Bearer '+token
    if integration_token:headers['X-LabOS-Integration-Token']=integration_token
    req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode('utf-8'),headers=headers,method=method)
    try:
        with urllib.request.urlopen(req,timeout=20) as res:return res.status,res.read()
    except urllib.error.HTTPError as e:return e.code,e.read()

def check_return_upgrade():
    from datetime import date, timedelta
    from uuid import uuid4

    def login():
        status,raw=request('/api/captchaImage');assert status==200
        challenge=json.loads(raw)
        fields={'code':captcha_answer(challenge['uuid']),'uuid':challenge['uuid']} if challenge.get('captchaEnabled') else {}
        status,raw=request('/api/login',{'username':'admin','password':password,**fields})
        result=json.loads(raw);assert status==200 and result['code']==200
        return result['token']

    def mat(path,body=None):
        status,raw=request('/api/lab/materials'+path,body,auth)
        result=json.loads(raw);assert status==200 and result['code']==200,(path,status,result.get('msg'))
        return result['data']

    def key(): return {'requestIdempotencyKey':str(uuid4())}

    auth=login()
    category=mat('/categories',{'name':'归还升级隔离分类'})['id']
    region=mat('/regions',{'name':'归还升级隔离区域'})['id']
    material=mat('/catalog',{'name':'归还升级隔离物资','spec':'一件','unit':'件','categoryId':category,'trackingMode':'quantity'})['id']
    today=date.today().isoformat(); outstanding=[]
    for batch,borrow in [('UPGRADE-FIXED',False),('UPGRADE-PROPORTIONAL',True)]:
        identity={'catalogId':material,'regionId':region,'warehouse':'MAIN','batch':batch}
        doc=mat('/openings',{'title':batch,'date':today});opening_path=f"/openings/{doc['id']}"
        doc=mat(opening_path+'/items',{'version':doc['version'],**identity,'quantity':'3','amount':'100.01'})
        mat(opening_path+'/post',{'version':doc['version'],**key()})
        stock=mat(f'/stock/batches?catalogId={material}&batch={batch}&detail=1')['items'][0]
        order=mat('/issues',{**identity,'stockId':stock['id'],'quantity':'3','purpose':'旧版归还升级验证','borrow':borrow,'expectedReturnDate':(date.today()+timedelta(days=7)).isoformat(),**key()})['issue']
        path=f"/issues/{order['id']}"
        order=mat(path+'/dispatch',{'version':order['version'],**key()})['issue']
        if borrow:
            legacy_body={'version':order['version'],'quantity':'1',**key()}
            mat(path+'/return-borrow',legacy_body)
        else:
            mat('/stock/adjustments',{**identity,'stockId':stock['id'],'issueId':order['id'],'date':today,'adjustKind':'return','direction':'increase','reason':'旧版固定金额', 'quantity':'1','amount':'80',**key()})
        outstanding.append((path,stock['id'],borrow))
    ledger_query="SELECT a.return_cost_mode,a.qty_m,a.amount_cents,m.qty_m,m.amount_cents,s.qty_m,s.amount_cents FROM lab_stock_adjustment a JOIN lab_movement m ON m.id=a.movement_id JOIN lab_stock s ON s.id=a.stock_id ORDER BY a.id"
    before=sql(ledger_query)
    assert before.splitlines()==['fixed|1000|8000|1000|8000|1000|8000','proportional|1000|3334|1000|3334|1000|3334']
    for migration in (old_stage/'sql').glob('*.sql'):
        assert digest(migration)==digest(stage/'sql'/migration.name),migration.name
    stop()
    shutil.copytree(stage,app,dirs_exist_ok=True)
    start()
    assert sql('SELECT count(*) FROM labos_schema_migrations')==str(len(list((stage/'sql').glob('*.sql'))))
    assert sql(ledger_query)==before
    auth=login()
    assert mat(outstanding[1][0]+'/return-borrow',legacy_body)['issue']['borrowedQtyM']==2000
    assert sql(ledger_query)==before
    for path,stock_id,borrow in outstanding:
        for expected in (3333 if borrow else 0, 3334 if borrow else 2001):
            order=mat(path)['issue'];lot=order['returnLots'][0]
            posted=mat(path+'/return',{'version':order['version'],'stockId':stock_id,'stockVersion':lot['stockVersion'],'quantity':'1',**key()})
            assert sql(f"SELECT amount_cents FROM lab_movement WHERE id={posted['return']['movementId']}")==str(expected)
        assert sql(f"SELECT qty_m,amount_cents FROM lab_stock WHERE id={stock_id}")=='3000|10001'
    print('PASS 0.1.12 database upgrade: old fixed and proportional entries unchanged, legacy UUID replay and balance settlement',flush=True)

try:
    manifest=json.loads((stage/'files.sha256.json').read_text(encoding='utf-8-sig'));assert isinstance(manifest,list) and len(manifest)>100
    for item in manifest:
        file=stage/pathlib.Path(item['path']);assert file.is_file(),item['path']
        assert digest(file).hex().upper()==item['sha256'].upper(),item['path']
        assert not any(part.lower() in {'pgdata','secrets.json','install.json'} for part in pathlib.Path(item['path']).parts),item['path']
    assert (stage/'sql/041-legacy-default-roles.sql').is_file()
    assert digest(stage/'app/labos.jar' if old_stage else app/'app/labos.jar')==digest(candidate or stage.parents[2]/'backend/ruoyi-admin/target/ruoyi-admin.jar')
    print('PASS stage manifest and isolated candidate jar and migrations, no user data; file count',len(manifest),flush=True)
    for sock in held:sock.close()
    held.clear();start(True)
    if old_stage:
        check_return_upgrade()
        raise SystemExit(0)
    migration_count=sql('SELECT count(*) FROM labos_schema_migrations;');assert migration_count==str(len(list((app/'sql').glob('*.sql')))),migration_count
    assert sql("SELECT rolsuper::text FROM pg_roles WHERE rolname='labos_app';")=='false'
    assert set(sql("SELECT role_key FROM sys_role WHERE status='0' AND del_flag='0'").splitlines())=={'admin','LAB_MANAGER','MATERIAL','common','INVENTORY_VIEWER'}
    print('PASS five active fixed roles seeded by the standalone migrations',flush=True)
    def login_result(**fields):
        status,body=request('/api/login',{'username':'admin','password':password,**fields})
        assert status==200,(status,body[:200])
        return json.loads(body)
    assert request('/api/lab/materials/meta')[0]==401
    remembered=login_result(rememberSession=True);assert remembered['code']==200
    rememberedToken=remembered['token'];payload=rememberedToken.split('.')[1]
    loginKey='login_tokens:'+json.loads(base64.urlsafe_b64decode(payload+'='*((-len(payload))%4)))['login_user_key']
    assert 604700<=redisCommand('TTL',loginKey)<=604800
    assert json.loads(request('/api/logout',{},rememberedToken)[1])['code']==200
    assert redisCommand('GET',loginKey) is None
    failed=login_result(password=password+'-wrong')
    assert failed['code']==400 and failed.get('captchaRequired') is True,failed.get('msg')
    assert login_result()['code']==400
    status,raw=request('/api/captchaImage');challenge=json.loads(raw);assert status==200 and challenge.get('captchaEnabled') is True and challenge.get('uuid') and challenge.get('img')
    answer=captcha_answer(challenge['uuid']);assert len(answer)==4 and answer.isascii() and answer.isdecimal(),answer
    auth_admin=login_result(code=answer,uuid=challenge['uuid']);assert auth_admin['code']==200
    assert login_result(code=answer,uuid=challenge['uuid'])['code']==400
    print('PASS first login without captcha, four-digit challenge after failure, challenge reuse rejected, 7-day TTL and logout revocation',flush=True)
    auth_name='remembered_roles'
    auth_pass='T-'+secrets.token_hex(12)+'aA1'
    auth_roles=['LAB_MANAGER','MATERIAL']
    status,raw=request('/api/lab/users',{'username':auth_name,'roles':auth_roles,'password':auth_pass},auth_admin['token'])
    auth_user=json.loads(raw);assert status==200 and auth_user['code']==200,auth_user.get('msg')
    auth_login=login_result(username=auth_name,password=auth_pass,rememberSession=True);assert auth_login['code']==200
    auth_token=auth_login['token']
    status,raw=request('/api/getInfo',token=auth_token)
    assert status==200 and set(json.loads(raw)['roles'])==set(auth_roles)
    if os.environ.get('LABOS_TEST_AUTH_UI')=='1':
        env={**os.environ,'LABOS_UI_URL':base,'LABOS_AUTH_USERNAME':auth_name,'LABOS_AUTH_PASSWORD':auth_pass,'LABOS_AUTH_PROFILE':str(root/'browser-auth')}
        subprocess.run(['node',str(pathlib.Path(__file__).with_name('auth-session-ui.cjs'))],env=env,check=True,timeout=90)
    status,raw=request('/api/lab/users/'+str(auth_user['data']['id']),{'username':auth_name,'roles':['MATERIAL']},auth_admin['token'],method='PUT')
    assert status==200 and json.loads(raw)['code']==200
    assert request('/api/getInfo',token=auth_token)[0]==401
    print('PASS remembered multi-role login grants both roles; role change still revokes the session',flush=True)
    if os.environ.get('LABOS_TEST_AUTH_ONLY')=='1':
        raise SystemExit(0)
    sql("UPDATE sys_config SET config_value='false' WHERE config_key='sys.account.captchaEnabled';")
    stop();start()
    status,raw=request('/api/login',{'username':'admin','password':password});login=json.loads(raw);assert status==200 and login.get('code')==200,(status,login.get('msg'));token=login['token']
    assert request('/api/getInfo',token=token)[0]==200
    feed='/api/lab/integration/v1/material-expenses'; connections='/api/lab/integration/v1/connections'
    connection_input={'name':'隔离接入测试','enabled':True}
    guarded=[('GET',connections,None),('POST',connections,connection_input),('PATCH',connections+'/1?version=1',{'enabled':False}),
             ('POST',connections+'/1/rotate?version=1',None),('DELETE',connections+'/1?version=1',None)]
    for method,path,body in guarded:
        assert request(path,body,method=method)[0]==401
    ordinary_pass='T-'+secrets.token_hex(12)+'aA1'
    status,raw=request('/api/lab/users',{'username':'feed_reader','display_name':'接入权限验证','role':'common','password':ordinary_pass},token)
    assert status==200 and json.loads(raw)['code']==200
    ordinary_token=login_result(username='feed_reader',password=ordinary_pass)['token']
    for method,path,body in guarded:
        assert request(path,body,token=ordinary_token,method=method)[0]==403
    status,raw=request(connections,token=token)
    settings=json.loads(raw)['data'];assert status==200 and 'token' not in settings
    status,raw=request(settings['manifestPath']);assert status==200 and json.loads(raw)['data']['datasets']==['material-expenses','material-outbound']
    assert request(feed,token=token)[0]==401
    status,raw=request(connections,connection_input,token,method='POST');assert status==200
    new_connection=json.loads(raw)['data'];issued=new_connection['token'];record=new_connection['connection'];assert len(issued)==43
    status,raw=request(connections,{'name':'独立接入','enabled':True},token,method='POST');assert status==200
    other=json.loads(raw)['data'];assert other['token']!=issued
    status,raw=request(feed+'?afterId=0&limit=3',integration_token=issued)
    assert status==200 and json.loads(raw)['data']['totalAmountCents']=='0'
    path=f"{connections}/{record['id']}"
    status,raw=request(f"{path}?version={record['version']}",{'enabled':False},token,method='PATCH');assert status==200
    record=json.loads(raw)['data'];assert not record['enabled']
    assert request(feed,integration_token=issued)[0]==401 and request(feed,integration_token=other['token'])[0]==200
    status,raw=request(f"{path}?version={record['version']}",{'enabled':True},token,method='PATCH');assert status==200
    record=json.loads(raw)['data'];assert request(feed,integration_token=issued)[0]==200
    status,raw=request(f"{path}/rotate?version={record['version']}",token=token,method='POST');assert status==200
    rotation=json.loads(raw)['data'];rotated=rotation['token']
    assert request(feed,integration_token=issued)[0]==401 and request(feed,integration_token=rotated)[0]==200
    assert request(f"{path}?version={rotation['connection']['version']}",token=token,method='DELETE')[0]==200
    assert request(feed,integration_token=rotated)[0]==401 and request(feed,integration_token=other['token'])[0]==200
    print('PASS company integration discovery, admin-only management, independent enablement, rotation and deletion',flush=True)
    prefix='/api/lab/integration/v1'
    manifest=json.loads(request(prefix+'/manifest')[1])['data']
    datasets=manifest['businessDatasets']
    assert 'inventory' in datasets and 'equipment-service' in datasets
    category_path=prefix+'/datasets/material-categories'
    assert request(category_path,token=token)[0]==401
    assert request(category_path,integration_token=other['token'])[0]==403
    status,raw=request(connections,{'name':'HengXi','enabled':True,'businessData':True},token,method='POST');assert status==200
    hengxi=json.loads(raw)['data'];hengxi_token=hengxi['token'];record=hengxi['connection']
    assert record['businessData'] is True
    sql("INSERT INTO lab_material_category(name,created_by) VALUES ('隔离数据类别一',1),('隔离数据类别二',1);")
    for dataset in datasets:
        status,raw=request(prefix+'/datasets/'+dataset+'?limit=1',integration_token=hengxi_token)
        assert status==200 and json.loads(raw).get('code')==200,(dataset,status,raw[:240])
    status,raw=request(category_path+'?limit=1',integration_token=hengxi_token)
    assert status==200
    page=json.loads(raw)['data'];assert page['hasMore'] is True and len(page['items'])==1
    status,raw=request(category_path+f"?limit=1&afterId={page['nextAfterId']}",integration_token=hengxi_token)
    assert status==200 and json.loads(raw)['data']['items'][0]['id']>page['items'][0]['id']
    assert request(prefix+'/datasets/unknown',integration_token=hengxi_token)[0]==404
    assert request(category_path+'?limit=201',integration_token=hengxi_token)[0]==400
    if os.environ.get('LABOS_TEST_HENGXI_ROOT'):
        env={**os.environ,'LAB_ANALYSIS_HOME':str(root/'hengxi'),'LAB_ANALYSIS_API_ORIGINS':base}
        subprocess.run([os.sys.executable,'-c',"""
import json, sys
from fastapi.testclient import TestClient
from app.main import create_app, STATE_DIR

url, token = json.load(sys.stdin)
with TestClient(create_app(STATE_DIR/'analysis.sqlite3', run_scheduler=False)) as client:
    setup=client.post('/api/auth/setup',json={'username':'audit_owner','password':'temporary-test-admin','display_name':'管理员'})
    assert setup.status_code==200, setup.status_code
    connection=client.post('/api/sources/api',json={'name':'LabOS','url':url,'token':token,'datasets':['material-expenses']})
    assert connection.status_code==200, connection.status_code
    path='/api/sources/'+connection.json()['ids'][0]+'/business-datasets'
    offered=client.get(path).json()
    assert {'material-expenses','material-outbound','inventory','equipment-service'} <= {item['id'] for item in offered}
    for item in offered:
        response=client.get(path+'/'+item['id'],params={'limit':1})
        assert response.status_code==200,(item['id'],response.text[:160])
    response=client.get(path+'/material-categories',params={'limit':1}).json()
    assert response['has_more']
    following=client.get(path+'/material-categories',params={'limit':1,'after_id':response['next_after_id']}).json()
    assert int(following['items'][0]['id'])>int(response['items'][0]['id'])
    print(f'PASS HengXi authenticated connection and live read of all {len(offered)} published datasets',flush=True)
"""],cwd=os.environ['LABOS_TEST_HENGXI_ROOT'],env=env,input=json.dumps([base,hengxi_token]).encode(),check=True,timeout=90)
    path=f"{connections}/{record['id']}"
    status,raw=request(f"{path}?version={record['version']}",{'businessData':False},token,method='PATCH');assert status==200
    record=json.loads(raw)['data'];assert request(category_path,integration_token=hengxi_token)[0]==403
    status,raw=request(f"{path}?version={record['version']}",{'enabled':False,'businessData':True},token,method='PATCH');assert status==200
    record=json.loads(raw)['data'];assert request(category_path,integration_token=hengxi_token)[0]==401
    status,raw=request(f"{path}?version={record['version']}",{'enabled':True},token,method='PATCH');assert status==200
    record=json.loads(raw)['data'];assert request(category_path,integration_token=hengxi_token)[0]==200
    status,raw=request(f"{path}/rotate?version={record['version']}",token=token,method='POST');assert status==200
    rotation=json.loads(raw)['data']
    assert request(category_path,integration_token=hengxi_token)[0]==401
    assert request(category_path,integration_token=rotation['token'])[0]==200
    assert request(f"{path}?version={rotation['connection']['version']}",token=token,method='DELETE')[0]==200
    assert request(category_path,integration_token=rotation['token'])[0]==401
    print(f'PASS {len(datasets)} business datasets, pagination and per-key read-only authorization',flush=True)
    if os.environ.get('LABOS_TEST_INTEGRATION_ONLY')=='1':
        sql("""
            INSERT INTO lab_material_region(id,name,created_by) VALUES (901,'隔离区域甲',1),(902,'隔离区域乙',1);
            INSERT INTO lab_material(id,code,name,specification,unit,created_by) VALUES
                (901,'FIX-STOCK-A','隔离同规格','A-01','盒',1),(902,'FIX-STOCK-B','隔离同规格','A-01','盒',1),(903,'FIX-STOCK-C','隔离同规格','A-01','件',1);
            INSERT INTO lab_stock(id,material_id,region_id,warehouse,batch,location,qty_m,amount_cents) VALUES
                (901,901,901,'MAIN','A','1 层',1000,300),(902,902,901,'REAGENT','B','2 层',2000,400),
                (903,903,902,'MAIN','C','3 层',2000,400),(904,902,902,'MAIN','D','4 层',1000,300);
            INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,created_at)
                VALUES (901,1000,300,'integration-test:901',1,'2026-11-15 08:00:00+08');
        """)
        stock='/api/lab/materials/stock'
        def get_inventory(path,bearer):
            status,raw=request(stock+path,token=bearer)
            assert status==200 and json.loads(raw).get('code')==200,(path,status,raw[:240])
            return json.loads(raw)['data']['items']
        groups=get_inventory('/specifications',token)
        assert {(row['unit'],row['batchCount'],row['qtyM']) for row in groups}=={('盒',3,4000),('件',1,2000)},groups
        assert {row['id'] for row in get_inventory('/batches?specificationId=901&detail=1',token)}=={901,902,904}
        reader_pass='T-'+secrets.token_hex(12)+'aA1'
        status,raw=request('/api/lab/users',{'username':'inventory_reader','roles':['INVENTORY_VIEWER'],'password':reader_pass},token,method='POST')
        assert status==200 and json.loads(raw).get('code')==200,(status,raw[:240])
        reader=login_result(username='inventory_reader',password=reader_pass)['token']
        assert get_inventory('/specifications',reader)==[]
        status,raw=request('/api/lab/permissions/roles',token=token);assert status==200
        role=next(row for row in json.loads(raw)['data'] if row['role']=='INVENTORY_VIEWER')
        scope={'mode':'selected','regionIds':[901],'warehouses':['MAIN']}
        status,raw=request('/api/lab/permissions/roles/INVENTORY_VIEWER',{'version':role['version'],'inventoryScope':scope},token,method='PUT')
        assert status==200 and json.loads(raw).get('code')==200,(status,raw[:240])
        rows=get_inventory('/batches?specificationId=901&detail=1',reader)
        assert len(rows)==1 and rows[0]['id']==901 and rows[0]['location']=='1 层' and rows[0]['firstInboundAt']
        assert not {'amountCents','amountPending','stockQtyM','qrPayload'} & rows[0].keys()
        assert get_inventory('/batches?stockId=904&detail=1',reader)==[]
        assert request(stock+'/batches?receiptId=1',token=reader)[0]==403
        for path in ('/api/lab/materials/requests','/api/lab/materials/issues'):
            assert request(path,{},token=reader,method='POST')[0]==403
        assert request('/api/lab/materials/inbound?stockId=901',token=reader)[0]==403
        print('PASS cross-catalog specification grouping, batch dates and intersection-scoped inventory reader',flush=True)
        if os.environ.get('LABOS_TEST_WATCH')=='1':
            def expect_code(expected,path,body=None,bearer=token,method='GET'):
                status,raw=request(path,body,bearer,method=method)
                result=json.loads(raw)
                assert result.get('code',status)==expected,(path,status,result.get('code'),result.get('msg'))
            def call_ok(method,path,body=None,bearer=token):
                status,raw=request(path,body,bearer,method=method)
                response=json.loads(raw)
                assert status==200 and response.get('code')==200,(path,status,response.get('msg'))
                return response.get('data')
            watch='/api/lab/materials/watch'; notices='/api/lab/notifications'
            from datetime import datetime, timedelta, timezone
            from uuid import uuid4
            local=datetime.now(timezone(timedelta(hours=8)))
            expect_code(403,watch,bearer=reader)
            expect_code(403,notices,bearer=ordinary_token)
            initial=call_ok('GET',watch+'/settings')
            assert not initial['pushEnabled'] and not initial['robotConfigured']
            cfg=call_ok('PUT',watch+'/settings',{'version':initial['version'],'idleDays':90,'nearDays':7,'pushEnabled':False,'pushDay':1,'pushTime':'00:00'})
            expect_code(403,notices+'/channel',bearer=ordinary_token)
            expect_code(400,notices+'/channel',{'version':cfg['version'],'enabled':True,'webhook':'http://localhost/'},method='PUT')
            test_token=secrets.token_hex(24);test_secret='SEC'+secrets.token_hex(24)
            cfg=call_ok('PUT',notices+'/channel',{'version':cfg['version'],'enabled':False,'webhook':'https://oapi.dingtalk.com/robot/send?access_token='+test_token,'secret':test_secret})
            assert cfg['robotConfigured'] and not cfg['robotEnabled'] and test_token not in json.dumps(cfg) and test_secret not in json.dumps(cfg)
            stored=sql('SELECT robot_token,robot_secret FROM lab_material_watch_settings WHERE id=1')
            assert test_token not in stored and test_secret not in stored
            cfg=call_ok('PUT',notices+'/channel',{'version':cfg['version'],'enabled':False,'clear':True})
            assert not cfg['robotConfigured']
            price=call_ok('GET',watch+'/reference-price/901',bearer=ordinary_token)
            assert price=={'qtyM':4000,'state':'priced','price':'2.5000'},price
            sql("""
                UPDATE lab_material SET category_id=(SELECT min(id) FROM lab_material_category) WHERE id=901;
                UPDATE lab_stock SET expiry_date=CURRENT_DATE-1 WHERE id=902;
                WITH new_opening AS (
                    INSERT INTO lab_opening(id,no,title,event_date,kind,status,created_by) VALUES(901,'QC-WATCH-901','预警测试期初',CURRENT_DATE-100,'opening','posted',1) RETURNING id
                )
                INSERT INTO lab_opening_item(opening_id,catalog_id,region_id,warehouse,batch,qty_m,amount_cents,movement_id)
                SELECT new_opening.id,901,901,'MAIN','A',1000,300,m.id FROM new_opening CROSS JOIN lab_movement m WHERE m.stock_id=901;
                UPDATE lab_movement SET source='opening:901:1' WHERE stock_id=901;
            """)
            warnings=call_ok('GET',watch)['items'];idle=next(item for item in warnings if item['kind']=='idle');expiry=next(item for item in warnings if item['stockId']==902)
            assert idle['qtyM']==1000 and expiry['expired']
            next_date=(local.date()+timedelta(days=10)).isoformat()
            expect_code(400,f"{watch}/{expiry['id']}/actions",{'action':'usable','note':'验收测试'},method='POST')
            call_ok('POST',f"{watch}/{idle['id']}/actions",{'action':'defer','reminderOn':next_date,'note':'下旬检查'})
            assert not any(item['id']==idle['id'] for item in call_ok('GET',watch)['items'])
            assert any(item['reminderOn']==next_date for item in call_ok('GET',watch+'/deferred'))
            call_ok('POST',f"{watch}/{idle['id']}/actions",{'action':'review','note':'确认需要补充'})
            assert any(row['event']=='review' for row in call_ok('GET',watch+'/history/901')['items'])
            draft={'title':'预警申报测试','items':[{'catalogId':901,'categoryId':idle['categoryId'],'regionId':901,'name':'隔离同规格','spec':'A-01','unit':'盒','quantity':'2','warningId':idle['id']}],'requestIdempotencyKey':str(uuid4())}
            created=call_ok('POST','/api/lab/materials/requests/batch-draft',draft,bearer=ordinary_token)
            assert created['items'][0]['warningId']==idle['id'] and created['items'][0]['referencePrice']=='3.0000',created['items'][0]
            draft['requestIdempotencyKey']=str(uuid4())
            expect_code(409,'/api/lab/materials/requests/batch-draft',draft,ordinary_token,method='POST')
            keeper_pass='T-'+secrets.token_hex(12)+'aA1'
            call_ok('POST','/api/lab/users',{'username':'watch_keeper','roles':['MATERIAL'],'password':keeper_pass})
            keeper=login_result(username='watch_keeper',password=keeper_pass)['token']
            submitted=call_ok('POST',f"/api/lab/materials/requests/{created['id']}/submit",{'requestVersion':created['version']},keeper)
            assert submitted['items'][0]['referencePrice']=='3.0000'
            sql('UPDATE lab_stock SET amount_cents=900 WHERE id=901')
            assert call_ok('GET',watch+'/reference-price/901')['price']=='6.0000'
            assert call_ok('GET',f"/api/lab/materials/requests/{created['id']}")['items'][0]['referencePrice']=='3.0000'
            call_ok('POST',f"{watch}/{idle['id']}/actions",{'action':'defer','reminderOn':next_date,'note':'列入本月提醒'})
            cfg=call_ok('PUT',watch+'/settings',{'version':cfg['version'],'idleDays':90,'nearDays':14,'pushEnabled':True,'pushDay':1,'pushTime':'00:00'})
            for _ in range(80):
                inbox=call_ok('GET',notices)
                if inbox:break
                time.sleep(1)
            assert len(inbox)==1 and not inbox[0]['read'] and inbox[0]['total']>=2,inbox
            assert any(row['id']==idle['id'] and row['reminderOn']==next_date for row in inbox[0]['items'])
            call_ok('POST',f"{notices}/{inbox[0]['month']}/read")
            assert call_ok('GET',notices)[0]['read']
            assert not call_ok('GET',notices,bearer=keeper)[0]['read']
            assert sql('SELECT count(*) FROM lab_material_watch_notice')=='1'
            print('PASS monthly inventory notification, robot credential controls, weighted reference price, warning actions and linked draft',flush=True)
        raise SystemExit(0)
    if os.environ.get('LABOS_UI_LAYOUT'):
        screenshots=pathlib.Path(os.environ['LABOS_UI_LAYOUT_OUTPUT']).resolve()
        screenshots.mkdir(parents=True,exist_ok=True)
        ui_scripts = ('workspace-layout-ui.cjs', 'scanner-timing-ui.cjs')
        if os.environ.get('LABOS_UI_TIMING_ONLY')=='1': ui_scripts = ui_scripts[1:]
        ui_env={**os.environ,'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token}
        if 'workspace-layout-ui.cjs' in ui_scripts:
            keeper_pass='T-'+secrets.token_hex(12)+'aA1'
            status,raw=request('/api/lab/users',{'username':'layout_keeper','display_name':'布局测试物资管理员','role':'MATERIAL','password':keeper_pass},token)
            assert status==200 and json.loads(raw)['code']==200
            ui_env['LABOS_LAYOUT_KEEPER_TOKEN']=login_result(username='layout_keeper',password=keeper_pass)['token']
        for script in ui_scripts:
            subprocess.run(['node',str(pathlib.Path(__file__).with_name(script))],
                           env=ui_env,check=True,timeout=300)
    assets_snapshot = None
    if os.environ.get('LABOS_WZ_ASSETS_SMOKE')=='1':
        from assets_permissions_check import check_assets_permissions
        assets_snapshot = check_assets_permissions(base, token, password, sql)
    if os.environ.get('LABOS_WZ_OPENING_SMOKE')=='1':
        from opening_import_check import check_opening_import
        check_opening_import(base, token, sql, root)
    if os.environ.get('LABOS_WZ_CATALOG_SMOKE')=='1':
        from company_stock_check import check_company_catalog
        check_company_catalog(base, token, sql)
    if os.environ.get('LABOS_SCAN_WORKFLOW_SMOKE')=='1':
        import io, uuid, openpyxl
        from concurrent.futures import ThreadPoolExecutor
        from datetime import date,timedelta
        def mat(path,body=None,bearer=token):
            status,raw=request('/api/lab/materials'+path,body,bearer);result=json.loads(raw)
            assert status==200 and result.get('code')==200,(path,status,result.get('msg'))
            return result.get('data')
        def key(): return {'requestIdempotencyKey':str(uuid.uuid4())}
        category=mat('/categories',{'name':'扫码验收测试'})['id']; region=mat('/regions',{'name':'扫码验收区域'})['id']
        material=mat('/catalog',{'name':'扫码测试夹具','spec':'一件','unit':'件','categoryId':category,'trackingMode':'unit'})['id']
        def opening(catalog,batch,quantity,manufacturer='',amount='10.00'):
            doc=mat('/openings',{'title':batch,'date':date.today().isoformat()});path=f"/openings/{doc['id']}"
            price={'amountPending':True} if amount is None else {'amount':amount,'zeroAmountReason':'隔离零价样例' if amount=='0' else ''}
            doc=mat(path+'/items',{'version':doc['version'],'catalogId':catalog,'regionId':region,'warehouse':'MAIN','batch':batch,'manufacturer':manufacturer,'quantity':quantity,**price})
            return mat(path+'/post',{'version':doc['version'],**key()})['opening']['items'][0]
        def issue_path(issue_id): return f'/issues/{issue_id}'
        def return_body(issue_id,stock_id,**physical):
            current_issue=mat(issue_path(issue_id))['issue']
            lot=next(row for row in current_issue['returnLots'] if row['stockId']==stock_id)
            return {'version':current_issue['version'],'stockId':stock_id,'stockVersion':lot['stockVersion'],**physical,**key()}
        def ledger(issue_id):
            return sql(f"""SELECT a.qty_m,m.qty_m,a.amount_cents,m.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_cost_correction c WHERE c.movement_id=m.id),0),a.return_cost_mode
                FROM lab_stock_adjustment a JOIN lab_movement m ON m.id=a.movement_id AND m.stock_id=a.stock_id
                WHERE a.issue_id={issue_id} AND a.kind='return' ORDER BY m.id""").splitlines()
        opening(material,'SCAN-ONE','2',amount='20');opening(material,'SCAN-WRONG','1')
        stock=mat(f'/stock/batches?catalogId={material}&batch=SCAN-ONE&detail=1')['items'][0]
        units=mat(f'/stock/units?catalogId={material}&batch=SCAN-ONE')['items'];assert len(units)==2,units
        other=mat(f'/stock/units?catalogId={material}&batch=SCAN-WRONG')['items'][0]['code']
        label=mat('/guest-borrows/labels/prepare',{'kind':'unit','id':units[0]['id']})['code']
        labelpath=f'/scan/labels/unit/{label}'
        assert request('/api/lab/materials'+labelpath)[0]==401
        rawPublic=json.loads(request(f'/api/lab/public-borrow/items/unit/{label}')[1])['data'];assert rawPublic['available'] and 'returnOptions' not in rawPublic
        def check(status,ids):
            expected=mat(labelpath)
            direct=mat('/scan/resolve',{'code':units[0]['code']})
            assert expected['unit']['status']==direct['unit']['status']==status
            assert [row['issueId'] for row in expected['returnOptions']]==ids
            assert expected['returnOptions']==direct['returnOptions']
        def issue(quantity,borrow=False):
            return mat('/issues',{'catalogId':material,'regionId':region,'warehouse':'MAIN','batch':'SCAN-ONE','stockId':stock['id'],'quantity':quantity,'purpose':'扫码测试','borrow':borrow,'expectedReturnDate':(date.today()+timedelta(days=7)).isoformat(),**key()})['issue']
        check('in_stock',[])
        requestIssue=issue('2'); issueId=requestIssue['id']
        browser=os.environ.get('LABOS_SCAN_UI')=='1'
        def ui(mode,issue_id,label_code=label):
            env={**os.environ,'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token,'LABOS_SCAN_UI_MODE':mode,'LABOS_SCAN_LABEL':label_code,'LABOS_SCAN_ISSUE':str(issue_id),'LABOS_SCAN_CODE1':units[0]['code'],'LABOS_SCAN_CODE2':units[1]['code'],'LABOS_SCAN_WRONG_CODE':other,'LABOS_SCAN_DATE':date.today().isoformat(),'LABOS_SCAN_SCREENSHOT':str(root/(mode+'.png'))}
            subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-scan-workflow-ui.cjs'))],env=env,check=True,timeout=120)
        if browser: ui('dispatch',issueId)
        else:
            dispatch_body={'version':requestIssue['version'],'unitCodes':[u['code'] for u in units],**key()}
            if os.environ.get('LABOS_TEST_WATCH')=='1':
                sql('UPDATE lab_material_watch_settings SET idle_days=1 WHERE id=1')
                warning=next(row for row in mat('/watch')['items'] if row['stockId']==stock['id'] and row['kind']=='idle')
                action_path=f"/watch/{warning['id']}/actions"
                mat(action_path,{'action':'hold','note':'回归：暂停该批次发放'})
                denied,raw=request(f'/api/lab/materials/issues/{issueId}/dispatch',dispatch_body,token)
                assert denied==409 and '待处置' in json.loads(raw).get('msg',''),(denied,raw[:300])
                mat(action_path,{'action':'usable','note':'回归：恢复发放'})
            mat(f'/issues/{issueId}/dispatch',dispatch_body)
        check('issued',[issueId]);assert not mat(labelpath)['returnOptions'][0]['borrow']
        userpass='T-'+secrets.token_hex(8)+'aA1'
        assert json.loads(request('/api/lab/users',{'username':'scan_reader','display_name':'扫码普通账号','roles':['common'],'password':userpass},token)[1])['code']==200
        reader=login_result(username='scan_reader',password=userpass,rememberSession=True)['token']
        assert mat(labelpath,bearer=reader)['unit']['status']=='issued' and not mat(labelpath,bearer=reader)['returnOptions']
        def stock_row(stock_id): return mat(f'/stock/batches?stockId={stock_id}&detail=1')['items'][0]
        current=lambda:stock_row(stock['id'])
        assert current()['qtyM']==0
        path=issue_path(issueId)+'/return'
        body=return_body(issueId,stock['id'],quantity='1',unitCodes=[units[0]['code']])
        assert request('/api/lab/materials'+path,body)[0]==401
        assert request('/api/lab/materials'+path,body,reader)[0]==403
        assert request('/api/lab/materials'+path,{**body,'amount':'0'},token)[0]==400
        assert request('/api/lab/materials'+path,{**body,'unitCodes':[other]},token)[0] in (404,409)
        assert not ledger(issueId)
        if browser: ui('ordinary',issueId)
        else:
            sent_on=date.today()-timedelta(days=1)
            if os.environ.get('LABOS_TEST_WATCH')=='1':
                sql(f"UPDATE lab_issue SET processed_at='{sent_on} 08:00:00+08' WHERE id={issueId}")
                sql(f"UPDATE lab_stock_unit SET opened_date='{sent_on-timedelta(days=2)}' WHERE id={units[0]['id']}")
            first=mat(path,body)
            assert mat(path,body)['return']==first['return']
            tested_return=os.environ.get('LABOS_TEST_WATCH')=='1'
            mat(path,return_body(issueId,stock['id'],quantity='1',unitCodes=[units[1]['code']],**({'unopened':True} if tested_return else {})))
            if tested_return:
                assert sql(f"SELECT coalesce(opened_date::text,'-') FROM lab_stock_unit WHERE id IN ({units[0]['id']},{units[1]['id']}) ORDER BY CASE WHEN id={units[0]['id']} THEN 0 ELSE 1 END").splitlines()==[str(sent_on-timedelta(days=2)),'-']
                history=mat(f"/watch/history/{stock['id']}")['items']
                assert [event['opened'] for event in history if event['event']=='return']==[None,str(sent_on)],history
        check('in_stock',[]);assert current()['qtyM']==2000
        assert ledger(issueId)==['1000|1000|1000|1000|cumulative']*2
        loan=issue('1',True);issueId=loan['id'];mat(f'/issues/{issueId}/dispatch',{'version':loan['version'],'unitCodes':[units[0]['code']],**key()})
        check('issued',[issueId]);assert mat(labelpath)['returnOptions'][0]['borrow']
        def report(kind):
            status, content=request(f'/api/lab/materials/export.xlsx?type={kind}',token=token)
            assert status==200
            return openpyxl.load_workbook(io.BytesIO(content),data_only=True)
        inventory_report=report('stock')
        batch_headers,*batch_rows=inventory_report['批次库存'].values
        summary_headers=next(inventory_report['库存'].values)
        for headers in [batch_headers,summary_headers]:
            assert {'借出未还','在库＋借出','资产在册'}.isdisjoint(headers)
        batch_row=next(row for row in batch_rows if row[batch_headers.index('批号')]=='SCAN-ONE')
        assert batch_row[batch_headers.index('数量')]==1 and batch_row[batch_headers.index('批次金额（元）')]==10
        issue_headers,*issue_rows=report('issues')['领用记录'].values
        assert {'业务类型','预计归还','尚未归还'}.isdisjoint(issue_headers)
        issue_row=next(row for row in issue_rows if row[issue_headers.index('领用ID')]==issueId)
        assert issue_row[issue_headers.index('状态')]=='已发放' and issue_row[issue_headers.index('用途')]=='扫码测试'
        if browser: ui('borrow',issueId)
        else: mat(issue_path(issueId)+'/return',return_body(issueId,stock['id'],quantity='1',unitCodes=[units[0]['code']]))
        check('in_stock',[]);assert current()['qtyM']==2000
        assert ledger(issueId)==['1000|1000|1000|1000|cumulative']
        if browser: ui('available',issueId)
        guest_label=mat('/guest-borrows/labels/prepare',{'kind':'unit','id':units[0]['id'],'allowGuest':True})['code']
        claim=str(uuid.uuid4())
        def guest_post(path, body):
            req=urllib.request.Request(base+'/api/lab/public-borrow'+path,json.dumps(body).encode(),headers={'Origin':base,'Content-Type':'application/json'})
            with urllib.request.urlopen(req,timeout=20) as response: result=json.load(response)
            assert result['code']==200,result
            return result['data']
        application={'claim':claim,'borrowerName':'无账号扫码测试','contact':'测试组','purpose':'扫码领用','quantity':'1'}
        assert guest_post(f'/items/unit/{guest_label}/requests',application)['status']=='pending'
        guest=next(row for row in mat('/guest-borrows')['items'] if row['borrowerName']==application['borrowerName'])
        guest_order=mat(f"/guest-borrows/{guest['id']}/approve",{'version':guest['version'],**key()})
        guest_issue=mat(issue_path(guest_order['issueId']))['issue']
        assert guest_issue.get('expectedReturnDate') is None and not guest_issue['overdue']
        assert guest_post('/return',{'claim':claim,'quantity':'1'})['quantityM']==1000
        mat(issue_path(guest_issue['id'])+'/return',return_body(guest_issue['id'],stock['id'],quantity='1',unitCodes=[units[0]['code']]))
        assert guest_post('/claim',{'claim':claim})['status']=='returned'
        mat('/backup')
        print('PASS inventory and issue reports omit old borrowing columns; guest issue, return and backup work without a due date',flush=True)
        reagent=mat('/catalog',{'name':'扫码余量试剂','spec':'500 mL','unit':'瓶','categoryId':category,'trackingMode':'quantity'})['id']
        opening(reagent,'SCAN-QTY','4','甲厂',amount='40')
        batch=mat(f'/stock/batches?catalogId={reagent}&batch=SCAN-QTY&detail=1')['items'][0]
        assert batch['arrivalDate'] is None
        public=mat('/guest-borrows/labels/prepare',{'kind':'stock','id':batch['id']})['code']
        identity={'catalogId':reagent,'regionId':region,'warehouse':'MAIN','batch':'SCAN-QTY','stockId':batch['id'],'manufacturer':'甲厂'}
        def dispatch(identity,quantity,borrow=False):
            order=mat('/issues',{**identity,'quantity':quantity,'purpose':'归还隔离验证','borrow':borrow,'expectedReturnDate':(date.today()+timedelta(days=7)).isoformat(),**key()})['issue']
            return mat(issue_path(order['id'])+'/dispatch',{'version':order['version'],**key()})['issue']
        iid, other_id=[dispatch(identity,quantity)['id'] for quantity in ['1','2']]
        lot=mat(f'/scan/labels/stock/{public}');assert lot['batch']['qtyM']==1000 and {r['issueId'] for r in lot['returnOptions']}=={iid,other_id}
        old={'code':batch['qrPayload']}
        assert mat('/scan/resolve',old)['returnOptions']==lot['returnOptions']
        if browser: ui('legacy-batch',other_id,old['code'])
        opening(reagent,'SCAN-QTY','1','乙厂')
        ambiguous=mat('/scan/resolve',old);assert ambiguous['ambiguousStock'] and not ambiguous.get('returnOptions')
        lot=mat(f'/scan/labels/stock/{public}');assert lot['batch']['manufacturer']=='甲厂' and {r['issueId'] for r in lot['returnOptions']}=={iid,other_id}
        if browser: ui('batch',iid,public)
        else:
            mat(issue_path(iid)+'/return',return_body(iid,batch['id'],bottleOpenedOn=date.today().isoformat(),measureUnit='mL',packageCapacity='500',measuredRemainder='300'))
        lot=mat(f'/scan/labels/stock/{public}')['batch'];assert lot['qtyM']==(2600 if browser else 1600) and lot['openedBottles'][0]['measuredRemainder']=='300',lot['openedBottles']
        assert ledger(iid)==['600|600|600|600|cumulative']
        assert ledger(other_id)==(['1000|1000|1000|1000|cumulative'] if browser else [])

        def cost_fixture(batch_code,amount,quantity='3',borrow=False):
            item=opening(reagent,batch_code,quantity,amount=amount)
            stock_id=mat(f'/stock/batches?catalogId={reagent}&batch={batch_code}&detail=1')['items'][0]['id']
            order=dispatch({'catalogId':reagent,'regionId':region,'warehouse':'MAIN','batch':batch_code,'stockId':stock_id},quantity,borrow)
            return order['id'],stock_id,item['id']
        first_id,first_stock,_=cost_fixture('RETURN-LOT-A','5','1')
        second_id,second_stock,_=cost_fixture('RETURN-LOT-B','7','1')
        # Older issued orders could contain several lines. Preserve the actual dispatches and combine the parents.
        sql(f"""BEGIN;
            UPDATE lab_movement SET source='issue:{first_id}:{second_stock}' WHERE id=(SELECT movement_id FROM lab_issue_item WHERE issue_id={second_id});
            UPDATE lab_issue_item SET issue_id={first_id} WHERE issue_id={second_id};
            UPDATE lab_issue SET qty_m=2000 WHERE id={first_id};
            DELETE FROM lab_issue WHERE id={second_id};
        COMMIT;""")
        assert {row['stockId'] for row in mat(issue_path(first_id))['issue']['returnLots']}=={first_stock,second_stock}
        if browser: ui('multi-batch',first_id)
        else: mat(issue_path(first_id)+'/return',return_body(first_id,second_stock,quantity='1'))
        mat(issue_path(first_id)+'/return',return_body(first_id,first_stock,quantity='1'))
        assert ledger(first_id)==['1000|1000|700|700|cumulative','1000|1000|500|500|cumulative']
        print('PASS P0 unified entry: ordinary and borrow, original order selection, multi-batch, unit identity, 300/500 mL and return permissions',flush=True)

        for batch_code,parts,expected in [
            ('RETURN-SPLIT',['1','1'],['1000|1000|3334|3334|cumulative','1000|1000|3333|3333|cumulative']),
            ('RETURN-TOGETHER',['2'],['2000|2000|6667|6667|cumulative'])
        ]:
            order_id,stock_id,_=cost_fixture(batch_code,'100.01')
            for quantity in parts: mat(issue_path(order_id)+'/return',return_body(order_id,stock_id,quantity=quantity))
            assert ledger(order_id)==expected and stock_row(stock_id)['amountCents']==6667
            mat(issue_path(order_id)+'/return',return_body(order_id,stock_id,quantity='1'))
            assert ledger(order_id)==expected+['1000|1000|3334|3334|cumulative']
            assert (stock_row(stock_id)['qtyM'],stock_row(stock_id)['amountCents'])==(3000,10001)
        pending_id,pending_stock,pending_item=cost_fixture('RETURN-PENDING',None)
        pending_body=return_body(pending_id,pending_stock,quantity='1')
        assert mat(issue_path(pending_id)+'/return',pending_body)['return']['amountPending']
        assert mat(issue_path(pending_id)+'/return',return_body(pending_id,pending_stock,quantity='1'))['return']['amountPending']
        assert ledger(pending_id)==['1000|1000|0|0|cumulative']*2
        assert stock_row(pending_stock)['amountPending'] and 'amountCents' not in stock_row(pending_stock)
        movements_path='/stock/movements?batch=RETURN-PENDING&type=adjustment'
        returns=mat(movements_path)['items'];assert len(returns)==2 and all(row['amountPending'] and 'amountCents' not in row for row in returns)
        price_path=f'/opening-items/{pending_item}/price'
        price=mat(price_path)
        price_body={'stockId':pending_stock,'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'100.01','reason':'隔离补价核验',**key()}
        assert request('/api/lab/materials'+price_path,price_body,reader)[0]==403
        assert mat(price_path+'/preview',price_body)['stockChangeCents']==6667
        assert mat(price_path,price_body)['amountCents']==10001
        assert ledger(pending_id)==['1000|1000|0|3334|cumulative','1000|1000|0|3333|cumulative']
        assert [row['amountCents'] for row in mat(movements_path)['items']]==[3333,3334]
        assert not mat(issue_path(pending_id)+'/return',pending_body)['return']['amountPending']
        mat(issue_path(pending_id)+'/return',return_body(pending_id,pending_stock,quantity='1'))
        assert stock_row(pending_stock)['amountCents']==10001
        zero_id,zero_stock,_=cost_fixture('RETURN-ZERO','0','1')
        assert not mat(issue_path(zero_id)+'/return',return_body(zero_id,zero_stock,quantity='1'))['return']['amountPending']
        assert ledger(zero_id)==['1000|1000|0|0|cumulative'] and stock_row(zero_stock)['amountCents']==0
        mixed_id,mixed_stock,_=cost_fixture('RETURN-HISTORY','100.00')
        historical_return(sql,mixed_id,mixed_stock,1000,3334)
        historical_return(sql,mixed_id,mixed_stock,1000,3333,'proportional')
        mat(issue_path(mixed_id)+'/return',return_body(mixed_id,mixed_stock,quantity='1'))
        assert ledger(mixed_id)==['1000|1000|3334|3334|fixed','1000|1000|3333|3333|proportional','1000|1000|3333|3333|cumulative']
        assert stock_row(mixed_stock)['amountCents']==10000
        print('PASS P0 cumulative pricing: 33.34 + 33.33 = 66.67, full 100.01; pending replay, known zero and historical returns',flush=True)

        if browser:
            loan_id,loan_stock,_=cost_fixture('RETURN-LOAN-RETRY','90',borrow=True)
            ui('borrow-retry',loan_id)
            assert ledger(loan_id)==['1000|1000|3000|3000|cumulative']*2
            assert stock_row(loan_stock)['qtyM']==2000
        race_id,race_stock,_=cost_fixture('RETURN-RACE','100.01')
        race_path='/api/lab/materials'+issue_path(race_id)+'/return'
        race_body=return_body(race_id,race_stock,quantity='2')
        with ThreadPoolExecutor(max_workers=2) as workers:
            replies=list(workers.map(lambda body:request(race_path,body,token),[race_body,{**race_body,**key()}]))
        assert sorted(status for status,_ in replies)==[200,409],replies
        assert ledger(race_id)==['2000|2000|6667|6667|cumulative']
        assert request(race_path,return_body(race_id,race_stock,quantity='2'),token)[0]==409
        final_body=return_body(race_id,race_stock,quantity='1')
        assert request(race_path,{**final_body,'stockVersion':race_body['stockVersion']},token)[0]==409
        mat(issue_path(race_id)+'/return',final_body)
        assert stock_row(race_stock)['amountCents']==10001
        print('PASS P0 transactional return: stale concurrent request and excess quantity rejected, remaining return posts once',flush=True)
    if os.environ.get('LABOS_PHASE0_SMOKE')=='1':
        import copy, io, uuid, openpyxl
        def call(method,path,body=None,bearer=token):
            headers={'Content-Type':'application/json'}
            if bearer: headers['Authorization']='Bearer '+bearer
            req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode(),headers=headers,method=method)
            try:
                with urllib.request.urlopen(req,timeout=30) as response: return response.status,response.read()
            except urllib.error.HTTPError as error: return error.code,error.read()
        def ok(method,path,body=None,bearer=token):
            status,raw=call(method,path,body,bearer); response=json.loads(raw)
            assert status==200 and response.get('code')==200,(method,path,status,response.get('msg'))
            return response.get('data')
        name='phase0_'+secrets.token_hex(4); userpass='T-'+secrets.token_hex(8)+'aA1'
        new=ok('POST','/api/lab/users',{'username':name,'display_name':'隔离账号','roles':['common'],'password':userpass});uid=new['id']
        loginUser=json.loads(request('/api/login',{'username':name,'password':userpass})[1]);assert loginUser.get('code')==200
        userToken=loginUser['token'];assert call('GET','/api/lab/audit/operations',bearer=userToken)[0]==403
        assert call('GET','/api/lab/materials/export.xlsx?type=stock',bearer=userToken)[0]==403
        payload=userToken.split('.')[1];claims=json.loads(base64.urlsafe_b64decode(payload+'='*((-len(payload))%4)));cacheKey='login_tokens:'+claims['login_user_key']
        cached=redisCommand('GET',cacheKey);assert cached
        ok('PUT','/api/lab/users/'+str(uid),{'username':name,'active':False})
        # Reintroduce an old cache entry to simulate a stale token after a cache fault.
        redisCommand('SET',cacheKey,cached)

        disabled=call('GET','/api/getInfo',bearer=userToken);assert disabled[0]==401 or json.loads(disabled[1]).get('code')==401
        assert not next(x for x in ok('GET','/api/lab/users') if x['id']==uid)['active']
        ok('PUT','/api/lab/users/'+str(uid),{'username':name,'active':True})
        assert redisCommand('GET',cacheKey) is None
        old=call('GET','/api/getInfo',bearer=userToken);assert old[0]==401 or json.loads(old[1]).get('code')==401
        again=json.loads(request('/api/login',{'username':name,'password':userpass})[1]);assert again.get('code')==200
        # Login and disable race: every token issued before disable completes must be rejected.
        import threading
        from concurrent.futures import ThreadPoolExecutor
        for _ in range(3):
            barrier=threading.Barrier(2)
            def raceLogin():
                barrier.wait();return json.loads(request('/api/login',{'username':name,'password':userpass})[1])
            def raceDisable():
                barrier.wait();return ok('PUT','/api/lab/users/'+str(uid),{'username':name,'active':False})
            with ThreadPoolExecutor(max_workers=2) as pool:
                pendingLogin=pool.submit(raceLogin);pendingDisable=pool.submit(raceDisable)
                raced=pendingLogin.result();pendingDisable.result()
            if raced.get('code')==200 and raced.get('token'):
                denied=call('GET','/api/getInfo',bearer=raced['token']);assert denied[0]==401 or json.loads(denied[1]).get('code')==401
            ok('PUT','/api/lab/users/'+str(uid),{'username':name,'active':True})
        again=json.loads(request('/api/login',{'username':name,'password':userpass})[1]);assert again.get('code')==200
        assert call('DELETE','/api/lab/users/1',{},token)[0]==403
        ok('DELETE','/api/lab/users/'+str(uid),{'username':name})
        deleted=call('GET','/api/getInfo',bearer=again['token']);assert deleted[0]==401 or json.loads(deleted[1]).get('code')==401
        assert sql("SELECT del_flag FROM sys_user WHERE user_id="+str(uid))=='2'
        assert not any(x['id']==uid for x in ok('GET','/api/lab/users'))
        print('PASS account create, disable/login races, stale-token rejection, re-enable revocation, soft delete, admin protection and audit permission',flush=True)
        cat=ok('POST','/api/lab/materials/categories',{'name':'测试分类'+name})['id']
        reg=ok('POST','/api/lab/materials/regions',{'name':'测试区域'+name})['id']
        item=ok('POST','/api/lab/materials/catalog',{'name':'测试物资'+name,'spec':'500ml','unit':'瓶','categoryId':cat,'trackingMode':'quantity'})
        mid=item.get('id') or item.get('catalog',{}).get('id');assert mid,item
        # One-page draft creation must be atomic and safe to replay; it does not submit or touch inventory.
        from concurrent.futures import ThreadPoolExecutor
        line={'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2','purpose':'隔离测试'}
        second={'name':'未关联测试'+name,'spec':'25ml','unit':'瓶','categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'1'}
        batch={'title':'批量申报'+name,'description':'隔离测试','items':[line,second],'requestIdempotencyKey':str(uuid.uuid4())}
        beforeRequests=int(sql('SELECT count(*) FROM lab_request'));beforeStock=sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')
        with ThreadPoolExecutor(max_workers=3) as pool: responses=list(pool.map(lambda _: ok('POST','/api/lab/materials/requests/batch-draft',batch),range(3)))
        assert len({r['id'] for r in responses})==1 and all(r['status']=='draft' and len(r['items'])==2 for r in responses)
        assert int(sql('SELECT count(*) FROM lab_request'))==beforeRequests+1 and sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')==beforeStock
        changed={**batch,'title':'不同正文'};status,raw=call('POST','/api/lab/materials/requests/batch-draft',changed);assert status==409 or json.loads(raw).get('code')==409
        invalid={**batch,'title':'应回滚','items':[line,{**second,'regionId':0}],'requestIdempotencyKey':str(uuid.uuid4())}
        status,raw=call('POST','/api/lab/materials/requests/batch-draft',invalid);assert status>=400 or json.loads(raw).get('code')!=200
        assert int(sql('SELECT count(*) FROM lab_request'))==beforeRequests+1 and sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')==beforeStock
        sameMaterial={**batch,'title':'同物资不同仓库','items':[line,{**line,'warehouse':'REAGENT'}],'requestIdempotencyKey':str(uuid.uuid4())}
        sameResult=ok('POST','/api/lab/materials/requests/batch-draft',sameMaterial)
        assert len(sameResult['items'])==2 and {r['warehouse'] for r in sameResult['items']}=={'MAIN','REAGENT'}
        assert call('POST','/api/lab/materials/requests/batch-draft',batch,bearer=None)[0]==401
        print('PASS atomic multi-line draft, same-key concurrency, changed-body rejection, rollback, authorization, same material in different warehouses and unchanged inventory',flush=True)
        reviewName='review_'+secrets.token_hex(4);reviewPass='T-'+secrets.token_hex(8)+'aA1'
        reviewerUser=ok('POST','/api/lab/users',{'username':reviewName,'display_name':'隔离申报人','roles':['common'],'password':reviewPass})
        userLogin=json.loads(request('/api/login',{'username':reviewName,'password':reviewPass})[1]);assert userLogin.get('code')==200;reviewToken=userLogin['token']
        def business_user(prefix, role):
            username=prefix+'_'+secrets.token_hex(4)
            user=ok('POST','/api/lab/users',{'username':username,'display_name':prefix,'roles':[role],'password':reviewPass})
            logged=login_result(username=username,password=reviewPass)
            assert logged['code']==200, logged.get('msg')
            return user,logged['token']
        director,directorToken=business_user('director','LAB_MANAGER')
        keeper,keeperToken=business_user('keeper','MATERIAL')
        assert call('POST','/api/lab/permissions/roles',{'role':'CUSTOM'})[0]==403
        # Department collaboration: only same-department users with apply permission, author-owned lines, server deadline.
        from datetime import datetime,timezone,timedelta
        peerName='peer_'+secrets.token_hex(4);peer=ok('POST','/api/lab/users',{'username':peerName,'display_name':'同部门填报人','roles':['common'],'password':reviewPass})
        peerLogin=json.loads(request('/api/login',{'username':peerName,'password':reviewPass})[1]);assert peerLogin.get('code')==200;peerToken=peerLogin['token']
        outsiderName='outside_'+secrets.token_hex(4);outsider=ok('POST','/api/lab/users',{'username':outsiderName,'display_name':'其他部门填报人','roles':['common'],'password':reviewPass})
        dep=sql("INSERT INTO sys_dept(dept_name,status,del_flag) VALUES ('隔离其他部门','0','0') RETURNING dept_id")
        sql('UPDATE sys_user SET dept_id='+str(int(dep))+' WHERE user_id='+str(outsider['id']))
        outsiderLogin=json.loads(request('/api/login',{'username':outsiderName,'password':reviewPass})[1]);assert outsiderLogin.get('code')==200;outsiderToken=outsiderLogin['token']
        until=(datetime.now(timezone.utc)+timedelta(days=2)).isoformat().replace('+00:00','Z')
        collab=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'部门共同填报'+name,'items':[line],'collaborativeDeadline':until,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)
        cid=collab['id'];assert collab['collaborativeDeadline'] and collab['collaborativeOpen'] and collab['collaborativeDepartmentName']=='实验室' and not collab['canRequestReview']
        viewed=ok('GET',f'/api/lab/materials/requests/{cid}',bearer=peerToken);assert viewed['canAddItem'] and not viewed['items'][0]['canEdit']
        private=call('GET',f"/api/lab/materials/requests/{responses[0]['id']}",bearer=peerToken)
        assert private[0]==403 or json.loads(private[1]).get('code')==403
        assert any(x['id']==cid for x in ok('GET','/api/lab/materials/requests',bearer=peerToken)['items'])
        outside=call('GET',f'/api/lab/materials/requests/{cid}',bearer=outsiderToken);assert outside[0]==403 or json.loads(outside[1]).get('code')==403
        assert not any(x['id']==cid for x in ok('GET','/api/lab/materials/requests',bearer=outsiderToken)['items'])
        invalid=call('PATCH',f'/api/lab/materials/requests/{cid}/items/{viewed["items"][0]["id"]}',{'requestVersion':viewed['version'],'version':viewed['items'][0]['version'],'quantity':'3'},bearer=peerToken)
        assert invalid[0]==403 or json.loads(invalid[1]).get('code')==403
        added=ok('POST',f'/api/lab/materials/requests/{cid}/items',{**line,'requestVersion':viewed['version']},bearer=peerToken)
        assert len(added['items'])==2 and added['items'][1]['authorId']==peer['id']
        # A creator transferring departments must not move the shared order or leak it to the new department.
        originalDept=sql('SELECT dept_id FROM sys_user WHERE user_id='+str(reviewerUser['id']))
        sql(f"UPDATE sys_user SET dept_id={int(dep)} WHERE user_id={reviewerUser['id']}")
        assert ok('GET',f'/api/lab/materials/requests/{cid}',bearer=peerToken)['id']==cid
        assert call('GET',f'/api/lab/materials/requests/{cid}',bearer=outsiderToken)[0]==403
        assert call('GET',f'/api/lab/materials/requests/{cid}',bearer=reviewToken)[0]==403
        assert any(x['id']==cid for x in ok('GET','/api/lab/materials/requests',bearer=peerToken)['items'])
        assert not any(x['id']==cid for x in ok('GET','/api/lab/materials/requests',bearer=outsiderToken)['items'])
        sql(f"UPDATE sys_user SET dept_id={int(originalDept)} WHERE user_id={reviewerUser['id']}")
        sx,raw=call('GET',f'/api/lab/materials/requests/{cid}/summary.xlsx');assert sx==200 and raw[:2]==b'PK'
        summaryBook=openpyxl.load_workbook(io.BytesIO(raw),read_only=True,data_only=True)
        assert summaryBook.sheetnames==['汇总报送','原始填报明细']
        summaryRows=list(summaryBook['汇总报送'].iter_rows(values_only=True));detailRows=list(summaryBook['原始填报明细'].iter_rows(values_only=True))
        assert len(summaryRows)==2 and float(summaryRows[1][3])==4 and len(detailRows)==3
        deniedSummary=call('GET',f'/api/lab/materials/requests/{cid}/summary.xlsx',bearer=outsiderToken)
        assert deniedSummary[0]==403 or (deniedSummary[1][:2]!=b'PK' and json.loads(deniedSummary[1]).get('code')==403)

        stale=call('POST',f'/api/lab/materials/requests/{cid}/items',{**line,'requestVersion':viewed['version']},bearer=reviewToken)
        assert stale[0]==409 or json.loads(stale[1]).get('code')==409
        early=call('POST',f'/api/lab/materials/requests/{cid}/submit',{'requestVersion':added['version']},bearer=keeperToken)
        assert early[0]==409 or json.loads(early[1]).get('code')==409
        sql(f"UPDATE lab_request SET collaborative_deadline=clock_timestamp()-interval '1 minute' WHERE id={cid}")
        expired=ok('GET',f'/api/lab/materials/requests/{cid}',bearer=peerToken);assert not expired['canAddItem']
        late=call('POST',f'/api/lab/materials/requests/{cid}/items',{**line,'requestVersion':expired['version']},bearer=peerToken)
        assert late[0]==409 or json.loads(late[1]).get('code')==409
        reopened=ok('POST',f'/api/lab/materials/requests/{cid}/reopen',{'requestVersion':expired['version'],'collaborativeDeadline':until},bearer=keeperToken)
        assert reopened['collaborativeOpen'] and reopened['canReopenShared']
        assert ok('GET',f'/api/lab/materials/requests/{cid}',bearer=peerToken)['canAddItem']
        sql(f"UPDATE lab_request SET collaborative_deadline=clock_timestamp()-interval '1 minute' WHERE id={cid}")
        submittedShared=ok('POST',f'/api/lab/materials/requests/{cid}/submit',{'requestVersion':reopened['version']},bearer=keeperToken)
        assert submittedShared['status']=='submitted' and len(submittedShared['items'])==2
        assert sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')==beforeStock
        print('PASS collaborative department visibility, owner-only edits, deadline, reopen and manager submit',flush=True)
        payload={'title':'待复核测试'+name,'items':[line,second],'requestReview':True,'requestIdempotencyKey':str(uuid.uuid4())}
        waiting=ok('POST','/api/lab/materials/requests/batch-draft',payload,bearer=reviewToken);wid=waiting['id']
        assert waiting['status']=='draft' and waiting['reviewState']=='pending_review' and waiting['canWithdrawReview'] and not waiting['canAddItem']
        assert not waiting['canApproveReview'] and not waiting['canSubmit']
        assert sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')==beforeStock
        visible=ok('GET','/api/lab/materials/requests?status=pending_review');assert any(r['id']==wid for r in visible['items'])
        reportStatus,reportBytes=call('GET','/api/lab/materials/export.xlsx?type=requests&status=pending_review')
        assert reportStatus==200 and reportBytes[:2]==b'PK'
        report=openpyxl.load_workbook(io.BytesIO(reportBytes),read_only=True,data_only=True)
        matching=[row for row in report['申报单信息'].iter_rows(values_only=True) if row[1]=='待复核测试'+name]
        assert len(matching)==1 and matching[0][3]=='待复核',matching
        path=f'/api/lab/materials/requests/{wid}'
        def review_body(order, **fields):
            return {'requestVersion':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),**fields}
        assert ok('GET',path,bearer=directorToken)['canApproveReview']
        for unauthorized in (token, keeperToken, reviewToken):
            assert call('POST',path+'/review/approve',review_body(waiting),bearer=unauthorized)[0]==403
        assert call('POST',path+'/submit',review_body(waiting),bearer=keeperToken)[0]==409
        badReturn=call('POST',f'/api/lab/materials/requests/{wid}/review/return',{'requestVersion':waiting['version'],'reason':'无权限','requestIdempotencyKey':str(uuid.uuid4())},reviewToken)
        assert badReturn[0]==403 or json.loads(badReturn[1]).get('code')==403
        blocked=call('PUT',f'/api/lab/materials/requests/{wid}',{'requestVersion':waiting['version'],'title':'不允许修改'},reviewToken)
        assert blocked[0] in (403,409) or json.loads(blocked[1]).get('code') in (403,409)
        returned=ok('POST',f'/api/lab/materials/requests/{wid}/review/return',{'requestVersion':waiting['version'],'reason':'请补充用途','requestIdempotencyKey':str(uuid.uuid4())},bearer=directorToken)
        assert returned['reviewState']=='returned' and returned['reviewReturnReason']=='请补充用途'
        assert any(r['id']==wid for r in ok('GET','/api/lab/materials/requests?status=returned')['items'])
        assert call('POST',path+'/submit',review_body(returned),bearer=keeperToken)[0]==409
        key=str(uuid.uuid4());body={'requestVersion':returned['version'],'requestIdempotencyKey':key}
        waiting=ok('POST',f'/api/lab/materials/requests/{wid}/review/request',body,bearer=reviewToken)
        replay=ok('POST',f'/api/lab/materials/requests/{wid}/review/request',body,bearer=reviewToken)
        assert waiting['reviewState']=='pending_review' and replay['version']==waiting['version']
        assert sql("SELECT count(*) FROM lab_audit_event WHERE entity='material_request' AND entity_id='"+str(wid)+"' AND action='REQUEST_REVIEW'")=='2'
        withdrawn=ok('POST',f'/api/lab/materials/requests/{wid}/review/withdraw',{'requestVersion':waiting['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)
        assert withdrawn['reviewState']=='draft' and withdrawn['reviewRequired'] and withdrawn['canAddItem']
        assert call('POST',path+'/submit',review_body(withdrawn),bearer=keeperToken)[0]==409
        waiting=ok('POST',f'/api/lab/materials/requests/{wid}/review/request',{'requestVersion':withdrawn['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)
        assert call('POST',path+'/review/approve',review_body(withdrawn),bearer=directorToken)[0]==409
        approveBody=review_body(waiting)
        approved=ok('POST',path+'/review/approve',approveBody,bearer=directorToken)
        assert approved['status']=='draft' and approved['reviewState']=='review_approved' and approved['reviewApprovedBy']==director['id']
        assert not approved['canSubmit'] and not approved['canApproveReview'] and not approved['canAddItem']
        assert ok('POST',path+'/review/approve',approveBody,bearer=directorToken)['version']==approved['version']
        assert any(r['id']==wid for r in ok('GET','/api/lab/materials/requests?status=review_approved',bearer=keeperToken)['items'])
        assert ok('GET',path,bearer=keeperToken)['canSubmit']
        for unauthorized in (directorToken, token, reviewToken):
            assert call('POST',path+'/submit',review_body(approved),bearer=unauthorized)[0]==403
        assert call('PATCH',path,review_body(approved,title='锁定后修改'),bearer=keeperToken)[0] in (403,409)
        reportStatus,reportBytes=call('GET','/api/lab/materials/export.xlsx?type=requests&status=review_approved',bearer=keeperToken)
        assert reportStatus==200
        with io.BytesIO(reportBytes) as stream:
            report=openpyxl.load_workbook(stream,read_only=True,data_only=True)
            assert any(row[1]=='待复核测试'+name and row[3]=='审核通过 · 待提交' for row in report['申报单信息'].iter_rows(values_only=True))
            report.close()
        backup=ok('GET','/api/lab/materials/backup');assert backup['platformFormat']=='ruoyi-pg-v21'
        backed=next(row for row in backup['data']['lab_request'] if row['id']==wid)
        assert backed['review_requested_by']==reviewerUser['id'] and backed['review_requested_at']
        assert backed['review_approved_by']==director['id'] and backed['review_approved_at']
        if os.environ.get('LABOS_WZ_REVIEW_UI')=='1':
            script=pathlib.Path(__file__).with_name('materials-request-review-ui.cjs')
            uiEnv={**os.environ,'LABOS_UI_URL':base,'LABOS_REQUEST_ID':str(wid),'LABOS_KEEPER_TOKEN':keeperToken,
                   'LABOS_DIRECTOR_TOKEN':directorToken,'LABOS_UI_TOKEN':token}
            subprocess.run(['node',str(script)],env=uiEnv,check=True,timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            submitted=ok('GET',path,bearer=keeperToken)
        else:
            submitted=ok('POST',path+'/submit',review_body(approved),bearer=keeperToken)
        assert submitted['status']=='submitted' and submitted['revision']==1 and not submitted.get('reviewRequestedAt')
        assert submitted['reviewApprovedBy']==director['id'] and submitted['submittedBy']==keeper['id']
        assert sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock')==beforeStock
        print('PASS director approves or returns; only keeper submits; stale and unauthorized actions blocked; audit and backup retain the approver',flush=True)
        manifest=ok('GET','/api/lab/integration/v1/manifest',bearer=None)
        assert manifest['appId']=='labos-wz' and manifest['apiVersion']==1
        inventory=manifest['inventoryPath']
        assert call('GET',inventory,bearer=None)[0]==401
        assert call('GET',inventory+'?limit=201',bearer=reviewToken)[0]==400
        firstPage=ok('GET',inventory+'?limit=1',bearer=reviewToken)
        sample=firstPage['items'][0]; assert firstPage['nextAfterId']==sample['id'] and 'onHand' in sample and 'amountCents' not in sample
        page2=ok('GET',inventory+f"?limit=1&afterId={sample['id']}",bearer=reviewToken)
        assert all(row['id']>sample['id'] for row in page2['items'])
        writeStatus,writeBody=call('POST',inventory,{},bearer=reviewToken)
        assert writeStatus in (403,405) or json.loads(writeBody).get('code')!=200
        print('PASS integration manifest, authentication, cursor pagination and read-only inventory without costs',flush=True)
        req=ok('POST','/api/lab/materials/requests',{'title':'报表测试'+name,'description':'隔离测试'});rid=req['id']
        ok('POST','/api/lab/materials/requests/'+str(rid)+'/items',{'requestVersion':req['version'],'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2','purpose':'隔离测试'})
        opening=ok('POST','/api/lab/materials/openings',{'title':'测试期初'+name,'date':'2026-11-20','description':'隔离测试'})
        opening=ok('POST','/api/lab/materials/openings/'+str(opening['id'])+'/items',{'version':opening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'TEST-BATCH','quantity':'5','amount':'25'})
        ok('POST','/api/lab/materials/openings/'+str(opening['id'])+'/post',{'version':opening['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'TEST-BATCH','quantity':'1','purpose':'测试领用'+name,'requestIdempotencyKey':str(uuid.uuid4())})
        # Same identity except manufacturer must never dispatch another manufacturer's stock.
        opening2=ok('POST','/api/lab/materials/openings',{'title':'隔离厂家补录'+name,'date':'2026-11-20','description':'隔离测试'})
        opening2=ok('POST',f"/api/lab/materials/openings/{opening2['id']}/items",{'version':opening2['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'TEST-BATCH','manufacturer':'隔离厂家乙','quantity':'2','amount':'20'})
        ok('POST',f"/api/lab/materials/openings/{opening2['id']}/post",{'version':opening2['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        ident={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'TEST-BATCH','expiryDate':''}
        choices=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=TEST-BATCH&expiryDate=&detail=1')['items']
        assert len(choices)==2,choices
        sourceA=next(x for x in choices if not x['manufacturer']);sourceB=next(x for x in choices if x['manufacturer']=='隔离厂家乙')
        # Every active account has only the dedicated baseline flow, not broad material or monetary grants.
        financeName='basic_'+secrets.token_hex(4)
        finance=ok('POST','/api/lab/users',{'username':financeName,'display_name':'普通角色','roles':['common'],'password':reviewPass})
        financeLogin=json.loads(request('/api/login',{'username':financeName,'password':reviewPass})[1]);assert financeLogin.get('code')==200;financeToken=financeLogin['token']
        info=json.loads(request('/api/getInfo',token=financeToken)[1]);grants=info['permissions']
        assert 'materials:basic' in grants and 'materials:read' not in grants and 'materials:apply' not in grants and 'materials:amount:read' not in grants,grants
        basicMeta=ok('GET','/api/lab/materials/meta',bearer=financeToken)['capabilities'];assert basicMeta['createRequest'] and basicMeta['createIssue'] and not basicMeta['advancedRead'] and not basicMeta['viewAmount']
        for url in ['/api/lab/materials/catalog?pageSize=20','/api/lab/materials/categories','/api/lab/materials/regions','/api/lab/materials/stock/batches?detail=1','/api/lab/materials/inventory/families']:
            ok('GET',url,bearer=financeToken)
        basicStocks=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&detail=1',bearer=financeToken)['items']
        assert basicStocks and all('amountCents' not in x for x in basicStocks)
        resolved=ok('POST','/api/lab/materials/scan/resolve',{'code':sourceA['qrPayload']},bearer=financeToken);assert resolved['kind']=='stock' and 'amountCents' not in resolved['batch']
        for url in ['/api/lab/materials/suppliers','/api/lab/materials/stock/movements','/api/lab/materials/legacy-archives','/api/lab/materials/backup','/api/lab/materials/export.xlsx?type=stock']:
            denied=call('GET',url,bearer=financeToken);assert denied[0]==403,(url,denied[0],denied[1][:200])
        financeDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'基础权限申报'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())},bearer=financeToken)
        sharedBasic=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'基础角色共同填报'+name,'items':[line],'collaborativeDeadline':until,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)
        sharedView=ok('GET',f"/api/lab/materials/requests/{sharedBasic['id']}",bearer=financeToken)
        financeAdd=ok('POST',f"/api/lab/materials/requests/{sharedBasic['id']}/items",{**line,'requestVersion':sharedView['version']},bearer=financeToken)
        assert financeAdd['items'][-1]['authorId']==finance['id']
        cross=call('GET',f"/api/lab/materials/requests/{financeDraft['id']}",bearer=peerToken);assert cross[0]==403
        dispatchDenied=call('POST','/api/lab/materials/issues/1/dispatch',{'version':1,'requestIdempotencyKey':str(uuid.uuid4())},bearer=financeToken);assert dispatchDenied[0]==403
        basicIssue=ok('POST','/api/lab/materials/issues',{**ident,'stockId':sourceA['id'],'quantity':'1','purpose':'基础权限借用','borrow':True,'expectedReturnDate':(datetime.now(timezone.utc)+timedelta(days=2)).date().isoformat(),'requestIdempotencyKey':str(uuid.uuid4())},bearer=financeToken)['issue']
        assert basicIssue['status']=='pending' and basicIssue['borrow'] and 'amountCents' not in basicIssue
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            uiEnv=os.environ.copy();uiEnv.update({'LABOS_UI_URL':base,'LABOS_BASIC_TOKEN':financeToken,'LABOS_BASIC_SCREENSHOT':str(root/'basic-inventory.png')})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-basic-ui.cjs'))],env=uiEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
        print('PASS ordinary account has scoped request and borrow access without broad, monetary or management grants',flush=True)
        noRoleName='norole_'+secrets.token_hex(4)
        noRole=ok('POST','/api/lab/users',{'username':noRoleName,'display_name':'无角色账号','roles':['common'],'password':reviewPass})
        sql('DELETE FROM sys_user_role WHERE user_id='+str(noRole['id']))
        noRoleLogin=json.loads(request('/api/login',{'username':noRoleName,'password':reviewPass})[1]);assert noRoleLogin.get('code')==200,noRoleLogin
        noRoleToken=noRoleLogin['token'];noRoleInfo=json.loads(request('/api/getInfo',token=noRoleToken)[1]);assert 'materials:basic' in noRoleInfo['permissions']
        noRoleDraft=ok('POST','/api/lab/materials/requests',{'title':'无角色基础申请'},bearer=noRoleToken);assert noRoleDraft['createdBy']==noRole['id']
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            uiEnv=os.environ.copy();uiEnv.update({'LABOS_UI_URL':base,'LABOS_BASIC_TOKEN':noRoleToken})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-basic-ui.cjs'))],env=uiEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert ui.returncode==0,(ui.stdout,ui.stderr)
        print('PASS active account with no role still has only the baseline application path and UI',flush=True)
        noId=call('POST','/api/lab/materials/issues',{**ident,'quantity':'1','purpose':'测试','requestIdempotencyKey':str(uuid.uuid4())})
        assert noId[0]==409 or json.loads(noId[1]).get('code')==409
        exact=ok('POST','/api/lab/materials/issues',{**ident,'stockId':sourceB['id'],'quantity':'1','purpose':'实际厂家','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert exact['stockId']==sourceB['id'] and exact['manufacturer']=='隔离厂家乙'
        beforeA=int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"));beforeB=int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceB['id']}"))
        dispatch={'version':exact['version'],'requestIdempotencyKey':str(uuid.uuid4())}
        unauth=call('POST',f"/api/lab/materials/issues/{exact['id']}/dispatch",dispatch,bearer=reviewToken)
        assert unauth[0]==403 or json.loads(unauth[1]).get('code')==403
        delivered=ok('POST',f"/api/lab/materials/issues/{exact['id']}/dispatch",dispatch)['issue']
        assert delivered['status']=='issued' and ok('POST',f"/api/lab/materials/issues/{exact['id']}/dispatch",dispatch)['issue']['status']=='issued'
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==beforeA and int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceB['id']}"))==beforeB-1000
        assert sql(f"SELECT count(*) FROM lab_issue_item WHERE issue_id={exact['id']} AND stock_id={sourceB['id']}")=='1'
        dup=call('POST',f"/api/lab/materials/issues/{exact['id']}/dispatch",{'version':exact['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        assert dup[0]==409 or json.loads(dup[1]).get('code')==409
        oldIssue=ok('POST','/api/lab/materials/issues',{**ident,'stockId':sourceA['id'],'quantity':'1','purpose':'旧单模拟','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        sql(f"UPDATE lab_issue SET snapshot=(snapshot::jsonb-'stockSelection')::text WHERE id={oldIssue['id']}")
        legacyDispatch=call('POST',f"/api/lab/materials/issues/{oldIssue['id']}/dispatch",{'version':oldIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        assert legacyDispatch[0]==409 or json.loads(legacyDispatch[1]).get('code')==409
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==beforeA
        print('PASS exact manufacturer selection, single-step dispatch, authorization, replay, legacy ambiguity protection',flush=True)
        def book(path):
            status,raw=call('GET',path);assert status==200 and raw[:2]==b'PK',(path,status,raw[:100]);return openpyxl.load_workbook(io.BytesIO(raw),read_only=True,data_only=True)
        template=book('/api/lab/materials/catalog/template');export=book('/api/lab/materials/catalog/export.xlsx?active=all');filtered=book('/api/lab/materials/catalog/export.xlsx?active=all&q=never-match-943729')
        assert template['物资信息'].max_row==1 and export['物资信息'].max_row>=2 and filtered['物资信息'].max_row==1
        assert any('测试物资'+name in str(cell.value) for row in export['物资信息'].iter_rows() for cell in row)
        for kind,expected in [('stock','批次库存'),('issues','领用记录'),('requests','申报单信息')]:
            workbook=book('/api/lab/materials/export.xlsx?type='+kind);assert expected in workbook.sheetnames,(kind,workbook.sheetnames)
            expectedText = '报表测试'+name if kind=='requests' else '测试物资'+name
            assert any(expectedText in str(cell.value) for row in workbook[expected].iter_rows() for cell in row),(kind,expectedText)
        assert '期初补录明细' in book('/api/lab/materials/openings/template.xlsx').sheetnames
        emptyStock=book('/api/lab/materials/export.xlsx?type=stock&q=never-match-943729')
        assert emptyStock['批次库存'].max_row==1
        assert call('GET','/api/lab/materials/export.xlsx?type=stock',bearer=reviewToken)[0]==403
        print('PASS workbook template, nonempty and filtered catalog, three distinct nonempty report types, empty stock and restricted ordinary export',flush=True)
        receiptName='receipt_'+secrets.token_hex(4)
        receiptUser=ok('POST','/api/lab/users',{'username':receiptName,'display_name':'隔离物资管理员','roles':['MATERIAL'],'password':userpass})
        receiptLogin=json.loads(request('/api/login',{'username':receiptName,'password':userpass})[1]);assert receiptLogin.get('code')==200
        receiptToken=receiptLogin['token']
        if os.environ.get('LABOS_QUICK_OPENING_SMOKE')=='1':
            quickName='快速初始'+name;quick={'newCatalog':{'name':quickName,'spec':'500ml','unit':'瓶','categoryId':cat,'trackingMode':'quantity'},'regionId':reg,'warehouse':'MAIN','quantity':'2','amount':'12.34','manufacturer':'厂家甲','batch':'QUICK-INIT','expiryDate':'','note':'隔离测试','requestIdempotencyKey':str(uuid.uuid4())}
            from concurrent.futures import ThreadPoolExecutor
            with ThreadPoolExecutor(max_workers=3) as pool:responses=list(pool.map(lambda _:ok('POST','/api/lab/materials/openings/quick',quick,bearer=receiptToken),range(3)))
            assert len({r['openingId'] for r in responses})==1 and len({r['movementId'] for r in responses})==1
            quickSaved=responses[0];assert quickSaved['units']==[] and sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={quickSaved['stockId']}")=='2000:1234'
            assert sql(f"SELECT count(*) FROM lab_opening_item WHERE opening_id={quickSaved['openingId']}")=='1'
            assert sql(f"SELECT count(*) FROM lab_audit_event WHERE action='QUICK_OPENING' AND entity_id='{quickSaved['openingId']}'")=='1'
            row=ok('GET',f"/api/lab/materials/stock/batches?catalogId={quickSaved['catalogId']}&batch=QUICK-INIT&detail=1",bearer=receiptToken)['items'][0];assert row['id']==quickSaved['stockId'] and row['qrPayload'].startswith('LABOS-STOCK:1:')
            status,_=call('POST','/api/lab/materials/openings/quick',{**quick,'quantity':'3'},bearer=receiptToken);assert status==409
            existing={k:v for k,v in quick.items() if k!='newCatalog'};existing.update({'catalogId':quickSaved['catalogId'],'quantity':'1','amount':'5','requestIdempotencyKey':str(uuid.uuid4())})
            again=ok('POST','/api/lab/materials/openings/quick',existing,bearer=receiptToken);assert again['catalogId']==quickSaved['catalogId'] and again['stockId']==quickSaved['stockId'] and again['openingId']!=quickSaved['openingId']
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={quickSaved['stockId']}")=='3000:1734'
            otherBrand=ok('POST','/api/lab/materials/openings/quick',{**existing,'manufacturer':'厂家乙','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert otherBrand['stockId']!=quickSaved['stockId']
            for result,manufacturer in [(quickSaved,'厂家甲'),(otherBrand,'厂家乙')]:
                payload='LABOS-STOCK:2:'+json.dumps({'stockId':result['stockId'],'catalogId':result['catalogId'],'catalogCode':row['code']},ensure_ascii=False,separators=(',',':'))
                scanned=ok('POST','/api/lab/materials/scan/resolve',{'code':payload},bearer=receiptToken);assert scanned['kind']=='stock' and scanned['exactStock'] and scanned['batch']['id']==result['stockId'] and scanned['batch']['manufacturer']==manufacturer,scanned
            wrong='LABOS-STOCK:2:'+json.dumps({'stockId':quickSaved['stockId'],'catalogId':quickSaved['catalogId'],'catalogCode':'WRONG'},separators=(',',':'))
            status,_=call('POST','/api/lab/materials/scan/resolve',{'code':wrong},bearer=receiptToken);assert status==404
            print('PASS new exact quick labels distinguish manufacturers and reject mismatched identity',flush=True)
            invalid={**quick,'newCatalog':{**quick['newCatalog'],'name':'无金额回滚'+name},'amount':'','amountPending':False,'requestIdempotencyKey':str(uuid.uuid4())};status,_=call('POST','/api/lab/materials/openings/quick',invalid,bearer=receiptToken);assert status==400
            assert sql("SELECT count(*) FROM lab_material WHERE name='无金额回滚"+name+"'")=='0'
            invalid={**quick,'newCatalog':{**quick['newCatalog'],'name':'零金额回滚'+name},'amount':'0','requestIdempotencyKey':str(uuid.uuid4())};status,_=call('POST','/api/lab/materials/openings/quick',invalid,bearer=receiptToken);assert status==400
            assert sql("SELECT count(*) FROM lab_material WHERE name='零金额回滚"+name+"'")=='0'
            unit={**quick,'newCatalog':{'name':'快速单件'+name,'spec':'一套','unit':'套','categoryId':cat,'trackingMode':'unit'},'quantity':'2','amount':'20','batch':'QUICK-UNIT','requestIdempotencyKey':str(uuid.uuid4())}
            unitSaved=ok('POST','/api/lab/materials/openings/quick',unit,bearer=receiptToken);assert len(unitSaved['units'])==2 and len({x['code'] for x in unitSaved['units']})==2
            status,_=call('POST','/api/lab/materials/openings/quick',{**quick,'requestIdempotencyKey':str(uuid.uuid4())},bearer=noRoleToken);assert status==403
            assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
            print('PASS manager quick opening creates/reuses catalog, posts once under concurrency, generates exact units, rejects invalid/unauthorized requests and rolls back',flush=True)
            inlineCat='快速分类'+name;inlineRegion='快速区域'+name
            inline={**quick,'newCatalog':{'name':'无预设建档'+name,'spec':'一件','unit':'件','trackingMode':'quantity'},'newCategoryName':inlineCat,'newRegionName':inlineRegion,'quantity':'1','amount':'8','batch':'INLINE-NEW','requestIdempotencyKey':str(uuid.uuid4())};inline.pop('regionId',None)
            inlineSaved=ok('POST','/api/lab/materials/openings/quick',inline,bearer=receiptToken)
            assert inlineSaved['regionId'] and inlineSaved['categoryId'] and sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={inlineSaved['stockId']}")=='1000:800'
            assert sql("SELECT count(*) FROM lab_material_category WHERE name='"+inlineCat+"'")=='1' and sql("SELECT count(*) FROM lab_material_region WHERE name='"+inlineRegion+"'")=='1'
            inlineAgain={**inline,'newCatalog':{**inline['newCatalog'],'name':'同类第二件'+name},'requestIdempotencyKey':str(uuid.uuid4())};inlineSecond=ok('POST','/api/lab/materials/openings/quick',inlineAgain,bearer=receiptToken)
            assert inlineSecond['categoryId']==inlineSaved['categoryId'] and inlineSecond['regionId']==inlineSaved['regionId']
            rollback={**inline,'newCatalog':{**inline['newCatalog'],'name':'新字典回滚'+name},'newCategoryName':'回滚分类'+name,'newRegionName':'回滚区域'+name,'amount':'','amountPending':False,'requestIdempotencyKey':str(uuid.uuid4())}
            status,_=call('POST','/api/lab/materials/openings/quick',rollback,bearer=receiptToken);assert status==400
            assert sql("SELECT count(*) FROM lab_material_category WHERE name='回滚分类"+name+"'")=='0' and sql("SELECT count(*) FROM lab_material_region WHERE name='回滚区域"+name+"'")=='0' and sql("SELECT count(*) FROM lab_material WHERE name='新字典回滚"+name+"'")=='0'
            print('PASS quick opening creates or reuses explicitly named category and region atomically and rolls all back on failure',flush=True)
            if os.environ.get('LABOS_QUICK_OPENING_UI')=='1':
                envUi=os.environ.copy();envUi.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_QUICK_SUFFIX':name})
                ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-quick-opening-ui.cjs'))],env=envUi,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
                assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            assert candidateWeb is not None, 'UI candidate build is required'
            before=int(sql('SELECT count(*) FROM lab_request'))
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token,'LABOS_UI_SUFFIX':name,'LABOS_UI_CATALOG_ID':str(mid),'LABOS_UI_REVIEW_TOKEN':reviewToken,'LABOS_UI_MATERIAL_TOKEN':receiptToken,'LABOS_UI_STOCK_ID':str(sourceB['id']),'LABOS_UI_BORROW_STOCK_ID':str(sourceA['id']),'LABOS_UI_REGION_ID':str(reg),'LABOS_UI_SCREENSHOT':str(root/'batch-ui.png')})
            script=pathlib.Path(__file__).with_name('materials-batch-ui.cjs')
            result=subprocess.run(['node',str(script)],env=env,capture_output=True,text=True,encoding='utf-8',errors='replace',creationflags=subprocess.CREATE_NO_WINDOW,timeout=120)
            assert result.returncode==0,result.stderr[-4000:]
            assert int(sql('SELECT count(*) FROM lab_request'))==before+3
            print(result.stdout.strip(),flush=True)
        # No separately configured receipt posts: the current material administrator receives,
        # other authorized users may review; only a material administrator may review their own receipt.
        sql("INSERT INTO sys_role_menu(role_id,menu_id) SELECT r.role_id,m.menu_id FROM sys_role r CROSS JOIN sys_menu m WHERE r.role_key='LAB_MANAGER' AND r.del_flag='0' AND m.perms IN ('materials:receive','materials:receipt:review') AND NOT EXISTS(SELECT 1 FROM sys_role_menu rm WHERE rm.role_id=r.role_id AND rm.menu_id=m.menu_id)")
        managerName='labmanager_'+secrets.token_hex(4)
        manager=ok('POST','/api/lab/users',{'username':managerName,'display_name':'隔离实验室管理员','roles':['LAB_MANAGER'],'password':userpass})
        managerLogin=json.loads(request('/api/login',{'username':managerName,'password':userpass})[1]);assert managerLogin.get('code')==200
        managerToken=managerLogin['token']
        assert sql("SELECT count(*) FROM sys_config WHERE config_key LIKE 'lab.material.receipt.post.%' AND config_value<>''")=='0'
        current=ok('GET',f'/api/lab/materials/requests/{wid}')
        receiptItem=next(row for row in current['items'] if row.get('catalogId')==mid)
        body={'version':current['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':receiptItem['id'],'itemVersion':receiptItem['version'],'quantity':'1','amount':'10','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'隔离厂家','batch':'','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        beforeReceipt=int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))
        denied=call('POST',f'/api/lab/materials/requests/{wid}/receipts/batch',body,bearer=reviewToken)
        assert denied[0]==403 or json.loads(denied[1]).get('code')==403
        invalidRecipient=call('POST',f'/api/lab/materials/requests/{wid}/receipts/batch',{**body,'recipientId':receiptUser['id']})
        assert invalidRecipient[0]>=400 or json.loads(invalidRecipient[1]).get('code')!=200
        pendingReceipt=ok('POST',f'/api/lab/materials/requests/{wid}/receipts/batch',body,bearer=managerToken)
        assert ok('POST',f'/api/lab/materials/requests/{wid}/receipts/batch',body,bearer=managerToken)==pendingReceipt
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==beforeReceipt
        aid=pendingReceipt['arrivalId'];reviewBody={'version':1,'requestIdempotencyKey':str(uuid.uuid4())}
        same=call('POST',f'/api/lab/materials/arrivals/{aid}/approve',reviewBody,bearer=managerToken)
        assert same[0]==403 or json.loads(same[1]).get('code')==403
        denied=call('POST',f'/api/lab/materials/arrivals/{aid}/approve',reviewBody,bearer=reviewToken)
        assert denied[0]==403 or json.loads(denied[1]).get('code')==403
        assert ok('POST',f'/api/lab/materials/arrivals/{aid}/approve',reviewBody,bearer=receiptToken)['status']=='approved'
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==beforeReceipt+1000
        assert sql(f"SELECT count(*) FROM lab_arrival WHERE id={aid} AND operator_id=recipient_id AND operator_post IS NULL AND recipient_post IS NULL AND reviewer_id<>operator_id AND operator_id={manager['id']}")=='1'
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        materialDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'物资管理员验收'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        materialOrder=ok('POST',f"/api/lab/materials/requests/{materialDraft['id']}/submit",{'requestVersion':materialDraft['version']},bearer=keeperToken)
        mitem=materialOrder['items'][0]
        materialBody={**body,'version':materialOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{**body['items'][0],'itemId':mitem['id'],'itemVersion':mitem['version']}]}
        materialReceipt=ok('POST',f"/api/lab/materials/requests/{materialOrder['id']}/receipts/batch",materialBody,bearer=receiptToken)
        aid2=materialReceipt['arrivalId'];approve2={'version':1,'requestIdempotencyKey':str(uuid.uuid4())}
        selfBefore=int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))
        approvedSelf=ok('POST',f'/api/lab/materials/arrivals/{aid2}/approve',approve2,bearer=receiptToken)
        assert approvedSelf['status']=='approved'
        assert ok('POST',f'/api/lab/materials/arrivals/{aid2}/approve',approve2,bearer=receiptToken)==approvedSelf
        duplicate=call('POST',f'/api/lab/materials/arrivals/{aid2}/approve',{'version':1,'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert duplicate[0]==409 or json.loads(duplicate[1]).get('code')==409
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==selfBefore+1000
        assert sql(f"SELECT count(*) FROM lab_arrival WHERE id={aid2} AND operator_id={receiptUser['id']} AND recipient_id=operator_id AND reviewer_id=operator_id")=='1'
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        print('PASS material-admin self-review, non-material self-review denied, other-person review, idempotency, single stock posting and backup',flush=True)
        directDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'确认入库测试'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        directOrder=ok('POST',f"/api/lab/materials/requests/{directDraft['id']}/submit",{'requestVersion':directDraft['version']},bearer=keeperToken)
        directLine=directOrder['items'][0]
        directBody={'version':directOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':directLine['id'],'itemVersion':directLine['version'],'quantity':'1','amount':'10','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        directBefore=int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))
        unsupportedPending={**directBody,'requestIdempotencyKey':str(uuid.uuid4()),'items':[{**directBody['items'][0],'amountPending':True}]}
        status,raw=call('POST',f"/api/lab/materials/requests/{directOrder['id']}/receipts/confirm",unsupportedPending)
        assert status==400 and '金额待补' in json.loads(raw).get('msg','')
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==directBefore
        noDirect=call('POST',f"/api/lab/materials/requests/{directOrder['id']}/receipts/confirm",directBody,bearer=reviewToken)
        assert noDirect[0]==403 or json.loads(noDirect[1]).get('code')==403
        badBody={**directBody,'requestIdempotencyKey':str(uuid.uuid4()),'items':[{**directBody['items'][0],'quantity':'999999'}]}
        rejectedDirect=call('POST',f"/api/lab/materials/requests/{directOrder['id']}/receipts/confirm",badBody)
        assert rejectedDirect[0]>=400 or json.loads(rejectedDirect[1]).get('code')!=200
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==directBefore
        directResult=ok('POST',f"/api/lab/materials/requests/{directOrder['id']}/receipts/confirm",directBody)
        assert directResult['status']=='approved' and ok('POST',f"/api/lab/materials/requests/{directOrder['id']}/receipts/confirm",directBody)==directResult
        assert int(sql('SELECT coalesce(sum(qty_m),0) FROM lab_stock'))==directBefore+1000
        assert sql(f"SELECT count(*) FROM lab_arrival WHERE id={directResult['arrivalId']} AND status='approved' AND operator_id=reviewer_id")=='1'
        paper=ok('GET',f"/api/lab/materials/requests/{directOrder['id']}/paper?revision={directOrder['revision']}&kind=acceptance&source=summary")
        assert paper['source']=='summary' and '存放位置' in paper['columns'] and len(paper['rows'])==1 and paper['rows'][0][4]==1
        print('PASS direct receipt atomicity, optional manufacturer, authorization and idempotency',flush=True)
        guardCatalog=ok('POST','/api/lab/materials/catalog',{'name':'结案撤销专用物资','spec':'500ml','unit':'瓶','categoryId':cat,'trackingMode':'quantity'})['id']
        guardRequestLine={**line,'catalogId':guardCatalog}
        guardDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'差缺结案撤销保护','items':[guardRequestLine,{**guardRequestLine,'warehouse':'REAGENT'}],'requestIdempotencyKey':str(uuid.uuid4())})
        guardPath=f"/api/lab/materials/requests/{guardDraft['id']}"
        guardOrder=ok('POST',guardPath+'/submit',{'requestVersion':guardDraft['version']},bearer=keeperToken)
        guardLine=guardOrder['items'][0]
        guardRow={**directBody['items'][0],'itemId':guardLine['id'],'itemVersion':guardLine['version'],'batch':'UNDO-AFTER-CLOSE'}
        ok('POST',guardPath+'/receipts/confirm',{'version':guardOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[guardRow]})
        guardCurrent=ok('GET',guardPath)
        guardLine=guardCurrent['items'][0]
        assert guardLine['acceptedQtyM']==guardLine['remainingQtyM']==1000
        ok('POST',f"{guardPath}/items/{guardLine['id']}/close",{'requestVersion':guardCurrent['version'],'version':guardLine['version'],'reason':'剩余数量不再到货','requestIdempotencyKey':str(uuid.uuid4())})
        guardClosed=ok('GET',guardPath)
        guardLine=guardClosed['items'][0]
        assert guardLine['receiptStatus']=='closed' and guardLine['remainingQtyM']==0 and guardLine['closedQtyM']==1000
        guardEventsPath=f"/api/lab/materials/receipts?requestId={guardDraft['id']}&itemId={guardLine['id']}"
        guardEvents=ok('GET',guardEventsPath)['items']
        guardReceipt=next(event['id'] for event in guardEvents if event['type']=='acceptance')
        guardStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={guardCatalog}&batch=UNDO-AFTER-CLOSE&detail=1')['items'][0]['id']
        guardLedger=f"SELECT qty_m||':'||amount_cents||':'||(SELECT count(*) FROM lab_movement WHERE stock_id={guardStock}) FROM lab_stock WHERE id={guardStock}"
        for action in ('reverse','withdraw'):
            status,raw=call('POST',f'/api/lab/materials/receipts/{guardReceipt}/{action}',{'requestVersion':guardClosed['version'],'version':guardLine['version'],'reason':'隔离回退验收','requestIdempotencyKey':str(uuid.uuid4())})
            assert status==409 and '已差缺结案' in json.loads(raw).get('msg',''),(action,status,raw)
        assert sql(guardLedger)=='1000:1000:1' and ok('GET',guardEventsPath)['items']==guardEvents
        guardCurrent=ok('GET',guardPath)
        assert guardCurrent['version']==guardClosed['version'] and guardCurrent['items']==guardClosed['items']
        for action in ('reverse','withdraw'):
            openLine=guardCurrent['items'][1]
            openRow={**guardRow,'itemId':openLine['id'],'itemVersion':openLine['version'],'batch':'UNDO-STILL-OPEN'}
            ok('POST',guardPath+'/receipts/confirm',{'version':guardCurrent['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[openRow]})
            guardCurrent=ok('GET',guardPath)
            openReceipt=ok('GET',f"/api/lab/materials/receipts?requestId={guardDraft['id']}&itemId={openLine['id']}")['items'][0]
            undone=ok('POST',f"/api/lab/materials/receipts/{openReceipt['id']}/{action}",{'requestVersion':guardCurrent['version'],'version':guardCurrent['items'][1]['version'],'reason':'隔离回退未结案验收','requestIdempotencyKey':str(uuid.uuid4())})
            assert undone['originalReceiptId']==openReceipt['id']
            guardCurrent=ok('GET',guardPath)
            assert guardCurrent['items'][0]['version']==guardLine['version'] and guardCurrent['items'][1]['remainingQtyM']==2000
        print('PASS closed line blocks receipt reversal and withdrawal without ledger changes; open sibling line still supports both',flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            countDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'隔离盘点'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            countOrder=ok('POST',f"/api/lab/materials/requests/{countDraft['id']}/submit",{'requestVersion':countDraft['version']},bearer=keeperToken);countLine=countOrder['items'][0]
            countBody={'version':countOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':countLine['id'],'itemVersion':countLine['version'],'quantity':'2','amount':'20','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'COUNT-UI','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
            ok('POST',f"/api/lab/materials/requests/{countOrder['id']}/receipts/confirm",countBody,bearer=receiptToken)
            countRow=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=COUNT-UI&detail=1')['items'][0];countStock=countRow['id']
            physical={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'COUNT-UI','expiryDate':'','manufacturer':'','stockId':countStock,'stockVersion':countRow['version'],'date':'2026-11-20','adjustKind':'inventory','direction':'decrease','quantity':'1','countedQuantity':'0.5','amount':'0','reason':'隔离验证','physicalCount':True,'requestIdempotencyKey':str(uuid.uuid4())}
            wrongCount=call('POST','/api/lab/materials/stock/adjustments',physical,bearer=receiptToken);assert wrongCount[0]==409,(wrongCount[0],wrongCount[1])
            noVersion={**physical,'countedQuantity':'1','requestIdempotencyKey':str(uuid.uuid4())};del noVersion['stockVersion']
            noVersionResult=call('POST','/api/lab/materials/stock/adjustments',noVersion,bearer=receiptToken);assert noVersionResult[0]==400,(noVersionResult[0],noVersionResult[1])
            assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE stock_id={countStock}")=='0'
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_COUNT_CATALOG':str(mid),'LABOS_UI_COUNT_REGION':str(reg),'LABOS_UI_COUNT_STOCK':str(countStock)})
            browser=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-inventory-count-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert browser.returncode==0,(browser.stdout,browser.stderr)
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countStock}")=='2000:2000'
            assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE stock_id={countStock} AND kind='inventory'")=='3'
            assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE stock_id={countStock} AND note LIKE '盘点账面=%' AND note LIKE '%实盘=%'")=='2'
            print(browser.stdout.strip(),flush=True)
        # A later pending receipt cannot affect an earlier issue; a later issue remains unknown.
        def orderedReceipt(pending):
            draft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'入库先后影响'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            order=ok('POST',f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},bearer=keeperToken); item=order['items'][0]
            row={'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-ORDER','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}
            row.update({'amountPending':True} if pending else {'amount':'20'})
            ok('POST',f"/api/lab/materials/requests/{order['id']}/receipts/confirm",{'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[row]},bearer=receiptToken)
        orderedReceipt(False)
        orderStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-ORDER&detail=1')['items'][0]['id']
        def orderedIssue(purpose):
            issue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-ORDER','expiryDate':'','stockId':orderStock,'quantity':'1','purpose':purpose,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)['issue']
            return ok('POST',f"/api/lab/materials/issues/{issue['id']}/dispatch",{'version':issue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        priorIssue=orderedIssue('顺序核对前单'+name);assert priorIssue['amountCents']==1000 and not priorIssue['amountPending']
        orderedReceipt(True)
        priorCurrent=ok('GET',f"/api/lab/materials/issues/{priorIssue['id']}")['issue']
        assert priorCurrent['amountCents']==1000 and not priorCurrent['amountPending']
        redacted=ok('GET',f"/api/lab/materials/issues/{priorIssue['id']}",bearer=reviewToken)['issue'];assert 'amountCents' not in redacted and 'amountPending' not in redacted
        # Isolated corruption fixture: absent source must never be presented as a known amount.
        sourceName=sql(f"SELECT source FROM lab_movement WHERE stock_id={orderStock} AND source IN (SELECT concat('receipt:',receipt_id) FROM lab_receipt_price WHERE stock_id={orderStock} AND state='pending')")
        assert sourceName.startswith('receipt:')
        sql(f"UPDATE lab_movement SET source='temporary-missing-source' WHERE source='{sourceName}'")
        try:
            uncertain=ok('GET',f"/api/lab/materials/issues/{priorIssue['id']}")['issue'];assert uncertain['amountPending'] and 'amountCents' not in uncertain
        finally:sql(f"UPDATE lab_movement SET source='{sourceName}' WHERE source='temporary-missing-source'")
        priorList=ok('GET','/api/lab/materials/issues?q='+name)['items'];assert any(x['id']==priorIssue['id'] and x['amountCents']==1000 and not x['amountPending'] for x in priorList)
        afterIssue=orderedIssue('顺序核对后单'+name);assert afterIssue['amountPending'] and 'amountCents' not in afterIssue
        orderedReport=book('/api/lab/materials/export.xlsx?type=issues&q='+name)
        reportRows=list(orderedReport['领用记录'].iter_rows(values_only=True));head=reportRows[0];moneyColumn=head.index('发放金额（元）')
        values={int(r[0]):r[moneyColumn] for r in reportRows[1:]};assert values[priorIssue['id']]==10 and values[afterIssue['id']]=='待补'
        print('PASS issue cost remains known before later pending receipt; subsequent issue remains pending in detail, list and export',flush=True)
        # Multi-batch count: drafts, no-difference evidence, stock-version conflict and all-or-nothing confirmation.
        def taskReceipt(batch):
            draft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'盘点任务'+batch,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            order=ok('POST',f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},bearer=keeperToken);item=order['items'][0]
            row={'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','amount':'20','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':batch,'expiryDate':'','location':'','note':'','rejectedQuantity':'0'}
            ok('POST',f"/api/lab/materials/requests/{order['id']}/receipts/confirm",{'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[row]},bearer=receiptToken)
            return ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch={batch}&detail=1')['items'][0]
        # Compatibility: an old fixed-value borrow return already in the database remains readable and can be completed.
        oldBorrowStock=taskReceipt('LEGACY-BORROW-RETURN');oldDue=(datetime.now(timezone.utc)+timedelta(days=3)).date().isoformat()
        oldBorrow=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'LEGACY-BORROW-RETURN','expiryDate':'','stockId':oldBorrowStock['id'],'quantity':'2','purpose':'旧借用归还兼容','borrow':True,'expectedReturnDate':oldDue,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
        oldIssued=ok('POST',f"/api/lab/materials/issues/{oldBorrow['id']}/dispatch",{'version':oldBorrow['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        sql(f"DO $$ DECLARE a bigint; m bigint; BEGIN INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode) VALUES({oldBorrowStock['id']},'return','increase',1000,1000,{oldBorrow['id']},'旧借用手工退库',CURRENT_DATE,'升级前记录',1,'fixed') RETURNING id INTO a; UPDATE lab_stock SET qty_m=qty_m+1000,amount_cents=amount_cents+1000,version=version+1 WHERE id={oldBorrowStock['id']}; INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,1000,1000,'adjustment:'||a,1,location FROM lab_stock WHERE id={oldBorrowStock['id']} RETURNING id INTO m; UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a; END $$;")
        legacyCurrent=ok('GET',f"/api/lab/materials/issues/{oldBorrow['id']}",bearer=receiptToken)['issue'];assert legacyCurrent['borrowedQtyM']==1000 and legacyCurrent['version']==oldIssued['version']
        legacyDone=ok('POST',f"/api/lab/materials/issues/{oldBorrow['id']}/return-borrow",{'version':legacyCurrent['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        assert legacyDone['borrowedQtyM']==0 and sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={oldBorrowStock['id']}")=='2000:2000'
        print('PASS pre-existing fixed borrow return remains readable and can be completed via the borrow workflow',flush=True)
        countA,countB,countC=taskReceipt('COUNT-TASK-A'),taskReceipt('COUNT-TASK-B'),taskReceipt('COUNT-TASK-C')
        taskBody={'title':'跨批库存盘点'+name,'stockIds':[countA['id'],countB['id']],'requestIdempotencyKey':str(uuid.uuid4())}
        forbidden=call('POST','/api/lab/materials/inventory-counts',taskBody,bearer=reviewToken);assert forbidden[0]==403 or json.loads(forbidden[1]).get('code')==403,(forbidden[0],forbidden[1])
        task=ok('POST','/api/lab/materials/inventory-counts',taskBody,bearer=receiptToken);assert len(task['lines'])==2 and task['status']=='draft'
        assert ok('POST','/api/lab/materials/inventory-counts',taskBody,bearer=receiptToken)['id']==task['id']
        taskId=task['id'];taskLines={x['stockId']:x for x in task['lines']};la,lb=taskLines[countA['id']],taskLines[countB['id']]
        incomplete=call('POST',f'/api/lab/materials/inventory-counts/{taskId}/submit',{'version':task['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert incomplete[0]==409
        firstSave={'version':task['version'],'countedQuantity':'2','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        task=ok('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{la['id']}",firstSave,bearer=receiptToken)
        assert ok('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{la['id']}",firstSave,bearer=receiptToken)['version']==task['version']
        staleAdd=call('POST',f'/api/lab/materials/inventory-counts/{taskId}/lines',{'version':task['version']-1,'stockIds':[countC['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert staleAdd[0]==409
        addBody={'version':task['version'],'stockIds':[countC['id']],'requestIdempotencyKey':str(uuid.uuid4())}
        task=ok('POST',f'/api/lab/materials/inventory-counts/{taskId}/lines',addBody,bearer=receiptToken);assert len(task['lines'])==3
        assert ok('POST',f'/api/lab/materials/inventory-counts/{taskId}/lines',addBody,bearer=receiptToken)['version']==task['version']
        duplicate=call('POST',f'/api/lab/materials/inventory-counts/{taskId}/lines',{'version':task['version'],'stockIds':[countC['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert duplicate[0]==409
        lc=next(x for x in task['lines'] if x['stockId']==countC['id']);saveC={'version':task['version'],'countedQuantity':'2','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        task=ok('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lc['id']}",saveC,bearer=receiptToken)
        removeC={'version':task['version'],'requestIdempotencyKey':str(uuid.uuid4())};task=ok('POST',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lc['id']}/remove",removeC,bearer=receiptToken);assert len(task['lines'])==2
        assert ok('POST',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lc['id']}/remove",removeC,bearer=receiptToken)['version']==task['version']
        staleLine=call('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lc['id']}",saveC,bearer=receiptToken);assert staleLine[0]==409
        staleReplay=call('POST',f'/api/lab/materials/inventory-counts/{taskId}/lines',addBody,bearer=receiptToken);assert staleReplay[0]==409
        assert next(x for x in task['lines'] if x['id']==la['id'])['countedQtyM']==2000
        assert sql(f"SELECT count(*) FROM lab_audit_event WHERE entity='inventory_count' AND entity_id='{taskId}' AND action IN ('ADD','REMOVE')")=='2'
        task=ok('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lb['id']}",{'version':task['version'],'countedQuantity':'1','amount':'10','reason':'盘点差异','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        ok('POST','/api/lab/materials/stock/adjustments',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'COUNT-TASK-B','expiryDate':'','manufacturer':'','stockId':countB['id'],'stockVersion':countB['version'],'date':'2026-11-20','adjustKind':'adjustment','direction':'increase','quantity':'1','amount':'10','reason':'盘点期间到货','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        staleCount=call('POST',f'/api/lab/materials/inventory-counts/{taskId}/submit',{'version':task['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert staleCount[0]==409,(staleCount[0],staleCount[1])
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE stock_id IN ({countA['id']},{countB['id']}) AND kind='inventory'")=='0'
        task=ok('POST',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lb['id']}/refresh",{'version':task['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        refreshed=next(x for x in task['lines'] if x['id']==lb['id']);assert refreshed['bookQtyM']==3000 and refreshed['countedQtyM'] is None
        task=ok('PUT',f"/api/lab/materials/inventory-counts/{taskId}/lines/{lb['id']}",{'version':task['version'],'countedQuantity':'2','amount':'10','reason':'重新盘点差异','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        submitCount={'version':task['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())}
        doneCount=ok('POST',f'/api/lab/materials/inventory-counts/{taskId}/submit',submitCount,bearer=receiptToken);assert doneCount['status']=='completed'
        assert ok('POST',f'/api/lab/materials/inventory-counts/{taskId}/submit',submitCount,bearer=receiptToken)['id']==taskId
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countA['id']}")=='2000:2000'
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countB['id']}")=='2000:2000'
        taskLines={x['stockId']:x for x in doneCount['lines']};assert taskLines[countA['id']]['adjustmentId'] is None and taskLines[countB['id']]['adjustmentId']
        taskBackup=ok('GET','/api/lab/materials/backup');assert taskBackup['platformFormat']=='ruoyi-pg-v21' and any(x['id']==taskId for x in taskBackup['data']['lab_inventory_count'])
        unsafeIncident=copy.deepcopy(taskBackup);unsafeIncident['data']['lab_borrow_tracking'].append({'issue_id':oldBorrow['id'],'stock_id':oldBorrowStock['id'],'baseline_cutoff_movement_id':int(sql(f"SELECT max(id) FROM lab_movement WHERE stock_id={oldBorrowStock['id']}")),'baseline_return_qty_m':1000})
        blockedIncident=call('POST','/api/lab/materials/backup/preflight',unsafeIncident);assert blockedIncident[0] in (400,409) and '借用异常' in json.loads(blockedIncident[1]).get('msg',''),(blockedIncident[0],blockedIncident[1])
        # Invalid persisted incident data must not pass the backup journal validator.
        try:
            sql(f"INSERT INTO lab_borrow_tracking(issue_id,stock_id,baseline_cutoff_movement_id,baseline_return_qty_m) SELECT {oldBorrow['id']},{oldBorrowStock['id']},max(id),2000 FROM lab_movement WHERE stock_id={oldBorrowStock['id']}")
            sql(f"INSERT INTO lab_borrow_event(issue_id,sequence,kind,qty_m,reason,actor_id) VALUES({oldBorrow['id']},1,'damage',1000,'隔离异常记录',1)")
            closed=call('GET','/api/lab/materials/backup');assert closed[0] in (400,409) and '借用异常' in json.loads(closed[1]).get('msg',''),(closed[0],closed[1])
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_borrow_event(issue_id,sequence,kind,qty_m,reason,actor_id) VALUES({oldBorrow['id']},2,'repair',1000,'无来源',1); RAISE EXCEPTION '缺少处理来源竟然通过'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
        finally:
            sql(f"DELETE FROM lab_borrow_event WHERE issue_id={oldBorrow['id']}; DELETE FROM lab_borrow_tracking WHERE issue_id={oldBorrow['id']}")
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        badCount=copy.deepcopy(taskBackup);next(x for x in badCount['data']['lab_inventory_count_line'] if x['id']==lb['id'])['book_qty_m']+=1000
        badPreflight=call('POST','/api/lab/materials/backup/preflight',badCount);assert badPreflight[0] in (400,409) and '盘点' in json.loads(badPreflight[1]).get('msg',''),(badPreflight[0],badPreflight[1])
        shiftedCount=copy.deepcopy(taskBackup);shiftedLine=next(x for x in shiftedCount['data']['lab_inventory_count_line'] if x['id']==lb['id']);shiftedLine['book_qty_m']+=1000;shiftedLine['counted_qty_m']+=1000
        shiftedPreflight=call('POST','/api/lab/materials/backup/preflight',shiftedCount);assert shiftedPreflight[0] in (400,409) and '盘点' in json.loads(shiftedPreflight[1]).get('msg',''),(shiftedPreflight[0],shiftedPreflight[1])
        shiftedNoDiff=copy.deepcopy(taskBackup);zeroLine=next(x for x in shiftedNoDiff['data']['lab_inventory_count_line'] if x['id']==la['id']);zeroLine['book_qty_m']+=1000;zeroLine['counted_qty_m']+=1000
        noDiffPreflight=call('POST','/api/lab/materials/backup/preflight',shiftedNoDiff);assert noDiffPreflight[0] in (400,409) and '盘点' in json.loads(noDiffPreflight[1]).get('msg',''),(noDiffPreflight[0],noDiffPreflight[1])
        # Failure during the second posting must roll back the first posting and sheet status.
        rollbackTask=ok('POST','/api/lab/materials/inventory-counts',{'title':'整单回滚','stockIds':[countA['id'],countB['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        rollbackLines={x['stockId']:x for x in rollbackTask['lines']}
        for stock,amt in [(countA['id'],'10'),(countB['id'],'999')]:
            rollbackTask=ok('PUT',f"/api/lab/materials/inventory-counts/{rollbackTask['id']}/lines/{rollbackLines[stock]['id']}",{'version':rollbackTask['version'],'countedQuantity':'1','amount':amt,'reason':'回滚验证','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        rejected=call('POST',f"/api/lab/materials/inventory-counts/{rollbackTask['id']}/submit",{'version':rollbackTask['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert rejected[0]==409,(rejected[0],rejected[1])
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countA['id']}")=='2000:2000'
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countB['id']}")=='2000:2000'
        unchanged=ok('GET',f"/api/lab/materials/inventory-counts/{rollbackTask['id']}",bearer=receiptToken);assert unchanged['status']=='draft' and all(x['adjustmentId'] is None for x in unchanged['lines'])
        rollbackTask=ok('PUT',f"/api/lab/materials/inventory-counts/{rollbackTask['id']}/lines/{rollbackLines[countB['id']]['id']}",{'version':unchanged['version'],'countedQuantity':'1','amount':'10','reason':'回滚验证','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        rollbackDone=ok('POST',f"/api/lab/materials/inventory-counts/{rollbackTask['id']}/submit",{'version':rollbackTask['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert rollbackDone['status']=='completed'
        concurrentTask=ok('POST','/api/lab/materials/inventory-counts',{'title':'并发确认盘点','stockIds':[countA['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        concurrentTask=ok('PUT',f"/api/lab/materials/inventory-counts/{concurrentTask['id']}/lines/{concurrentTask['lines'][0]['id']}",{'version':concurrentTask['version'],'countedQuantity':'1','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        def concurrentCount(_):return call('POST',f"/api/lab/materials/inventory-counts/{concurrentTask['id']}/submit",{'version':concurrentTask['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        with ThreadPoolExecutor(max_workers=2) as pool:countResults=list(pool.map(concurrentCount,range(2)))
        assert sorted(x[0] for x in countResults)==[200,409],countResults
        assert sql(f"SELECT count(*) FROM lab_audit_event WHERE entity='inventory_count' AND entity_id='{concurrentTask['id']}' AND action='COMPLETE'")=='1'
        cancelled=ok('POST','/api/lab/materials/inventory-counts',{'title':'取消盘点','stockIds':[countA['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        lastLine=cancelled['lines'][0]['id'];removeLast=call('POST',f"/api/lab/materials/inventory-counts/{cancelled['id']}/lines/{lastLine}/remove",{'version':cancelled['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert removeLast[0]==409
        cancelled=ok('POST',f"/api/lab/materials/inventory-counts/{cancelled['id']}/cancel",{'version':cancelled['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert cancelled['status']=='cancelled'
        print('PASS multi-batch count drafts, append/remove, stale replay, zero-difference evidence, version conflict, atomic confirmation, idempotency and backup validation',flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_TASK_NAME':name,'LABOS_UI_TASK_SCREENSHOT':str(root/'inventory-task.png')})
            browser=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-inventory-task-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert browser.returncode==0,(browser.stdout,browser.stderr)
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={countB['id']}")=='0:0'
            print(browser.stdout.strip(),flush=True)
        # Public manager API: damage, another ordinary return and repair are one consistent journal.
        incidentStock=taskReceipt('INCIDENT-API');incidentDue=(datetime.now(timezone.utc)+timedelta(days=5)).date().isoformat()
        incidentLoan=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-API','expiryDate':'','stockId':incidentStock['id'],'quantity':'2','purpose':'异常接口验证','borrow':True,'expectedReturnDate':incidentDue,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)['issue']
        incidentLoan=ok('POST',f"/api/lab/materials/issues/{incidentLoan['id']}/dispatch",{'version':incidentLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        incidentBody={'version':incidentLoan['version'],'kind':'damage','quantity':'1','reason':'设备损坏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        noIncident=call('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",incidentBody,bearer=reviewToken);assert noIncident[0]==403
        reported=ok('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",incidentBody,bearer=receiptToken);assert reported['borrowedQtyM']==1000 and reported['damagedQtyM']==1000
        assert ok('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",incidentBody,bearer=receiptToken)['eventId']==reported['eventId']
        incidentGrant=sql("SELECT rm.menu_id FROM sys_role_menu rm JOIN sys_role r ON r.role_id=rm.role_id JOIN sys_menu m ON m.menu_id=rm.menu_id WHERE r.role_key='MATERIAL' AND r.del_flag='0' AND m.perms='materials:stock:adjust'");assert incidentGrant.isdigit()
        sql(f"DELETE FROM sys_role_menu WHERE role_id=(SELECT role_id FROM sys_role WHERE role_key='MATERIAL' AND del_flag='0') AND menu_id={int(incidentGrant)}")
        try:
            staleIncident=call('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",incidentBody,bearer=receiptToken);assert staleIncident[0]==403,(staleIncident[0],staleIncident[1])
            staleIncidentList=call('GET','/api/lab/materials/incidents?state=all',bearer=receiptToken);assert staleIncidentList[0]==403,(staleIncidentList[0],staleIncidentList[1])
        finally:sql(f"INSERT INTO sys_role_menu(role_id,menu_id) SELECT role_id,{int(incidentGrant)} FROM sys_role WHERE role_key='MATERIAL' AND del_flag='0' ON CONFLICT DO NOTHING")
        assert ok('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",incidentBody,bearer=receiptToken)['eventId']==reported['eventId']
        incidentView=ok('GET',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}",bearer=receiptToken);assert incidentView['issue']['damagedQtyM']==1000 and next(x for x in incidentView['events'] if x['id']==reported['eventId'])['openQtyM']==1000
        assert any(x['id']==reported['eventId'] and x['openQtyM']==1000 for x in ok('GET','/api/lab/materials/incidents?state=open',bearer=receiptToken)['items'])
        issueVersion=incidentView['issue']['version'];incidentLoan=ok('POST',f"/api/lab/materials/issues/{incidentLoan['id']}/return-borrow",{'version':issueVersion,'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert incidentLoan['borrowedQtyM']==0 and incidentLoan['damagedQtyM']==1000
        repairBody={'version':incidentLoan['version'],'kind':'repair','quantity':'1','reason':'维修完成','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        repaired=ok('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/reports/{reported['eventId']}/resolve",repairBody,bearer=receiptToken);assert repaired['returnedQtyM']==2000 and repaired['damagedQtyM']==0
        assert ok('POST',f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/reports/{reported['eventId']}/resolve",repairBody,bearer=receiptToken)['eventId']==repaired['eventId']
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={incidentStock['id']}")=='2000:2000'
        assert not any(x['id']==reported['eventId'] for x in ok('GET','/api/lab/materials/incidents?state=open',bearer=receiptToken)['items'])
        stockLoss=taskReceipt('INCIDENT-STOCK-API');stockLossBody={'stockId':stockLoss['id'],'stockVersion':stockLoss['version'],'kind':'loss','quantity':'1','reason':'库内丢失','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        lost=ok('POST','/api/lab/materials/incidents/stock/report',stockLossBody,bearer=receiptToken);assert lost['borrowedQtyM']==0 and lost['lostQtyM']==1000
        assert ok('POST','/api/lab/materials/incidents/stock/report',stockLossBody,bearer=receiptToken)['eventId']==lost['eventId']
        lossView=ok('GET',f"/api/lab/materials/incidents/issues/{lost['issueId']}",bearer=receiptToken)['issue'];assert lossView['stockIncident'] and lossView['lostQtyM']==1000
        foundBody={'version':lossView['version'],'kind':'found','quantity':'1','reason':'物品已找回','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
        found=ok('POST',f"/api/lab/materials/incidents/issues/{lost['issueId']}/reports/{lost['eventId']}/resolve",foundBody,bearer=receiptToken);assert found['lostQtyM']==0 and found['returnedQtyM']==1000
        assert ok('POST',f"/api/lab/materials/incidents/issues/{lost['issueId']}/reports/{lost['eventId']}/resolve",foundBody,bearer=receiptToken)['eventId']==found['eventId'];assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={stockLoss['id']}")=='2000:2000'
        foundCurrent=ok('GET',f"/api/lab/materials/incidents/issues/{lost['issueId']}",bearer=receiptToken)['issue'];duplicateFound=call('POST',f"/api/lab/materials/incidents/issues/{lost['issueId']}/reports/{lost['eventId']}/resolve",{**foundBody,'version':foundCurrent['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert duplicateFound[0]==409
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={stockLoss['id']}")=='2000:2000'
        partialStock=taskReceipt('INCIDENT-PARTIAL');partialIncident=ok('POST','/api/lab/materials/incidents/stock/report',{'stockId':partialStock['id'],'stockVersion':partialStock['version'],'kind':'damage','quantity':'2','reason':'两件损坏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        partialView=ok('GET',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}",bearer=receiptToken)
        ok('POST',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}/reports/{partialIncident['eventId']}/resolve",{'version':partialView['issue']['version'],'kind':'repair','quantity':'1','reason':'一件修复','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        partialView=ok('GET',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}",bearer=receiptToken);assert next(x for x in partialView['events'] if x['id']==partialIncident['eventId'])['openQtyM']==1000
        partialDone=ok('POST',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}/reports/{partialIncident['eventId']}/resolve",{'version':partialView['issue']['version'],'kind':'writeoff','quantity':'1','reason':'一件报废','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert partialDone['returnedQtyM']==1000 and partialDone['lostQtyM']==1000 and partialDone['damagedQtyM']==0;assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={partialStock['id']}")=='1000:1000'
        partialVersion=ok('GET',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}",bearer=receiptToken)['issue']['version'];wrongLot=call('POST',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}/reports/{partialIncident['eventId']}/resolve",{'version':partialVersion,'kind':'found','quantity':'1','reason':'错误来源核验','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert wrongLot[0]==409
        assert any(x['id']==partialDone['eventId'] and x['kind']=='writeoff' and x['openQtyM']==1000 for x in ok('GET','/api/lab/materials/incidents?state=open',bearer=receiptToken)['items'])
        partialView=ok('GET',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}",bearer=receiptToken)
        foundWritten=ok('POST',f"/api/lab/materials/incidents/issues/{partialIncident['issueId']}/reports/{partialDone['eventId']}/resolve",{'version':partialView['issue']['version'],'kind':'found','quantity':'1','reason':'报废物资核实找回','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert foundWritten['lostQtyM']==0 and foundWritten['returnedQtyM']==2000;assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={partialStock['id']}")=='2000:2000'
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        print('PASS manager incident API handles damage, partial repair/writeoff, loss recovery, stale-grant rejection, idempotency and valid backup',flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            incidentUI=taskReceipt('INCIDENT-UI');env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_INCIDENT_STOCK':str(incidentUI['id']),'LABOS_UI_INCIDENT_SCREENSHOT':str(root/'incident-dialog.png')})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-incident-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW);assert ui.returncode==0,(ui.stdout,ui.stderr)
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={incidentUI['id']}")=='2000:2000';print(ui.stdout.strip(),flush=True)
            borrowedUIStock=taskReceipt('INCIDENT-BORROW-UI')
            borrowedUI=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-BORROW-UI','expiryDate':'','stockId':borrowedUIStock['id'],'quantity':'2','purpose':'借用界面异常','borrow':True,'expectedReturnDate':incidentDue,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)['issue']
            borrowedUI=ok('POST',f"/api/lab/materials/issues/{borrowedUI['id']}/dispatch",{'version':borrowedUI['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_INCIDENT_ISSUE':str(borrowedUI['id'])})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-incident-borrow-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW);assert ui.returncode==0,(ui.stdout,ui.stderr)
            borrowedUI=ok('GET',f"/api/lab/materials/issues/{borrowedUI['id']}",bearer=receiptToken)['issue'];assert borrowedUI['borrowedQtyM']==1000 and borrowedUI['returnedQtyM']==1000
            borrowedUI=ok('POST',f"/api/lab/materials/issues/{borrowedUI['id']}/return-borrow",{'version':borrowedUI['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert borrowedUI['borrowedQtyM']==0
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={borrowedUIStock['id']}")=='2000:2000';print(ui.stdout.strip(),flush=True)
        # Authenticated borrowing reuses exact-stock issue/return movements; application itself does not reserve.
        due=(datetime.now(timezone.utc)+timedelta(days=5)).date().isoformat()
        # The public in-stock incident flow must not turn an unknown purchase price into zero.
        pendingIncidentDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'待补异常接口','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        pendingIncidentOrder=ok('POST',f"/api/lab/materials/requests/{pendingIncidentDraft['id']}/submit",{'requestVersion':pendingIncidentDraft['version']},bearer=keeperToken);pendingIncidentLine=pendingIncidentOrder['items'][0]
        pendingIncidentBody={'version':pendingIncidentOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':pendingIncidentLine['id'],'itemVersion':pendingIncidentLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'INCIDENT-API-PENDING','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        ok('POST',f"/api/lab/materials/requests/{pendingIncidentOrder['id']}/receipts/confirm",pendingIncidentBody,bearer=receiptToken)
        pendingIncidentStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-API-PENDING&detail=1')['items'][0];assert pendingIncidentStock['amountPending'] and 'amountCents' not in pendingIncidentStock
        pendingIncident=ok('POST','/api/lab/materials/incidents/stock/report',{'stockId':pendingIncidentStock['id'],'stockVersion':pendingIncidentStock['version'],'kind':'damage','quantity':'1','reason':'待补物品损坏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        pendingIncidentView=ok('GET',f"/api/lab/materials/incidents/issues/{pendingIncident['issueId']}",bearer=receiptToken);assert pendingIncidentView['issue']['amountPending'] and 'amountCents' not in pendingIncidentView['issue']
        ok('POST',f"/api/lab/materials/incidents/issues/{pendingIncident['issueId']}/reports/{pendingIncident['eventId']}/resolve",{'version':pendingIncidentView['issue']['version'],'kind':'repair','quantity':'1','reason':'待补物品修复','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        stillUnknown=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-API-PENDING&detail=1')['items'][0];assert stillUnknown['qtyM']==2000 and stillUnknown['amountPending'] and 'amountCents' not in stillUnknown
        pendingLoss=ok('POST','/api/lab/materials/incidents/stock/report',{'stockId':stillUnknown['id'],'stockVersion':stillUnknown['version'],'kind':'loss','quantity':'1','reason':'待补物品丢失','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        pendingLossView=ok('GET',f"/api/lab/materials/incidents/issues/{pendingLoss['issueId']}",bearer=receiptToken)['issue']
        pendingFound=ok('POST',f"/api/lab/materials/incidents/issues/{pendingLoss['issueId']}/reports/{pendingLoss['eventId']}/resolve",{'version':pendingLossView['version'],'kind':'found','quantity':'1','reason':'待补物品找回','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert pendingFound['lostQtyM']==0 and pendingFound['returnedQtyM']==1000
        stillUnknown=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-API-PENDING&detail=1')['items'][0];assert stillUnknown['qtyM']==2000 and stillUnknown['amountPending'] and 'amountCents' not in stillUnknown
        pendingIncidentReceipt=ok('GET',f"/api/lab/materials/receipts?requestId={pendingIncidentOrder['id']}")['items'][0]
        pendingIncidentPrice=ok('GET',f"/api/lab/materials/receipts/{pendingIncidentReceipt['id']}/price",bearer=receiptToken)
        ok('POST',f"/api/lab/materials/receipts/{pendingIncidentReceipt['id']}/price",{'stockId':pendingIncidentPrice['stockId'],'stockVersion':pendingIncidentPrice['stockVersion'],'priceVersion':pendingIncidentPrice['priceVersion'],'amount':'20','reason':'采购金额确认','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={pendingIncidentStock['id']}")=='2000:2000';assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        # An override referencing a return after the price cutoff must fail backup validation.
        fixedOld=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-API-PENDING','expiryDate':'','stockId':pendingIncidentStock['id'],'quantity':'1','purpose':'纠偏结构验证','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        ok('POST',f"/api/lab/materials/issues/{fixedOld['id']}/dispatch",{'version':fixedOld['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        fixedOldReturn=historical_return(sql,fixedOld['id'],pendingIncidentStock['id'],500,500)
        oldReprice=int(sql(f"SELECT id FROM lab_cost_repricing WHERE receipt_id={pendingIncidentReceipt['id']} ORDER BY id LIMIT 1"));oldMove=int(fixedOldReturn['movementId']);oldAdjustment=int(fixedOldReturn['id'])
        try:
            sql(f"INSERT INTO lab_cost_return_override(repricing_id,stock_id,adjustment_id,movement_id,previous_cents,corrected_cents) VALUES({oldReprice},{pendingIncidentStock['id']},{oldAdjustment},{oldMove},500,600)")
            blocked=call('GET','/api/lab/materials/backup');assert blocked[0] in (400,409) and '补价' in json.loads(blocked[1]).get('msg',''),(blocked[0],blocked[1])
            sql(f"DO $$ BEGIN BEGIN UPDATE lab_cost_return_override SET corrected_cents=previous_cents WHERE repricing_id={oldReprice} AND adjustment_id={oldAdjustment}; RAISE EXCEPTION '无变化纠偏竟然通过'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
        finally:sql(f"DELETE FROM lab_cost_return_override WHERE repricing_id={oldReprice} AND adjustment_id={oldAdjustment}")
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21';print('PASS invalid fixed-return correction cannot be backed up and original ledger remains valid',flush=True)
        print('PASS public pending-price damage, repair, loss recovery and later repricing preserve quantity and cost',flush=True)
        # End-to-end pending receipt -> loan -> price -> correction -> return.
        pendingDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'金额待补全流程'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        pendingOrder=ok('POST',f"/api/lab/materials/requests/{pendingDraft['id']}/submit",{'requestVersion':pendingDraft['version']},bearer=keeperToken)
        pendingLine=pendingOrder['items'][0]
        pendingBody={'version':pendingOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':pendingLine['id'],'itemVersion':pendingLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'REAL-PENDING','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        firstReceipt=ok('POST',f"/api/lab/materials/requests/{pendingOrder['id']}/receipts/confirm",pendingBody,bearer=receiptToken)
        assert firstReceipt['status']=='approved' and ok('POST',f"/api/lab/materials/requests/{pendingOrder['id']}/receipts/confirm",pendingBody,bearer=receiptToken)==firstReceipt
        pendingEvent=ok('GET',f"/api/lab/materials/receipts?requestId={pendingOrder['id']}")['items'][0]
        assert pendingEvent['amountPending'] and 'amountCents' not in pendingEvent
        assert sql(f"SELECT count(*) FROM lab_audit_event WHERE action='PRICE_PENDING' AND entity='material_receipt' AND entity_id='{pendingEvent['id']}'")=='1'
        pendingRows=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=REAL-PENDING&detail=1')['items'];assert len(pendingRows)==1
        pendingStock=pendingRows[0]['id'];assert pendingRows[0]['amountPending'] and 'amountCents' not in pendingRows[0]
        secondDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'同批次第二笔待补'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        secondOrder=ok('POST',f"/api/lab/materials/requests/{secondDraft['id']}/submit",{'requestVersion':secondDraft['version']},bearer=keeperToken);secondLine=secondOrder['items'][0]
        secondBody={'version':secondOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':secondLine['id'],'itemVersion':secondLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'REAL-PENDING','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        ok('POST',f"/api/lab/materials/requests/{secondOrder['id']}/receipts/confirm",secondBody,bearer=receiptToken)
        secondEvent=ok('GET',f"/api/lab/materials/receipts?requestId={secondOrder['id']}")['items'][0];assert secondEvent['amountPending']
        assert any(x['receiptId']==pendingEvent['id'] for x in ok('GET','/api/lab/materials/prices',bearer=receiptToken)['items'])
        deniedPrice=call('GET',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",bearer=reviewToken);assert deniedPrice[0]==403
        nonMaterial=ok('POST','/api/lab/users',{'username':'price_nomaterial_'+secrets.token_hex(4),'display_name':'无物资角色','roles':['LAB_MANAGER'],'password':reviewPass})
        nonMaterialLogin=json.loads(request('/api/login',{'username':nonMaterial['username'],'password':reviewPass})[1]);assert nonMaterialLogin.get('code')==200
        deniedRole=call('GET',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",bearer=nonMaterialLogin['token']);assert deniedRole[0]==403
        pendingLoanBody={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'REAL-PENDING','expiryDate':'','stockId':pendingStock,'quantity':'1','purpose':'待补金额借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())}
        pendingLoan=ok('POST','/api/lab/materials/issues',pendingLoanBody,bearer=reviewToken)['issue']
        dispatchBody={'version':pendingLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())}
        issuedPending=ok('POST',f"/api/lab/materials/issues/{pendingLoan['id']}/dispatch",dispatchBody,bearer=receiptToken)['issue'];assert issuedPending['amountPending'] and 'amountCents' not in issuedPending
        manualPendingBorrow={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'REAL-PENDING','stockId':pendingStock,'stockVersion':issuedPending['returnLots'][0]['stockVersion'],'expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'return','direction':'increase','issueId':pendingLoan['id'],'reason':'错误入口验证','quantity':'0.5','amount':'0','requestIdempotencyKey':str(uuid.uuid4())}
        deniedPendingBorrow=call('POST','/api/lab/materials/stock/adjustments',manualPendingBorrow,bearer=receiptToken);assert deniedPendingBorrow[0]==409 and '原借用单' in json.loads(deniedPendingBorrow[1]).get('msg',''),(deniedPendingBorrow[0],deniedPendingBorrow[1])
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE issue_id={pendingLoan['id']}")=='0'
        part=ok('POST',f"/api/lab/materials/issues/{pendingLoan['id']}/return-borrow",{'version':issuedPending['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert part['borrowedQtyM']==500
        price=ok('GET',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",bearer=receiptToken)
        priceBody={'stockId':price['stockId'],'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'20','reason':'公司采购金额已确认','requestIdempotencyKey':str(uuid.uuid4())}
        deniedWrite=call('POST',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",priceBody,bearer=nonMaterialLogin['token']);assert deniedWrite[0]==403
        priced=ok('POST',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",priceBody,bearer=receiptToken);assert priced['state']=='confirmed' and priced['amountCents']==2000
        assert int(sql(f"SELECT amount_cents FROM lab_stock WHERE id={pendingStock}"))==1750 and priced['stockAmountPending']
        repricedBody={'stockId':priced['stockId'],'stockVersion':priced['stockVersion'],'priceVersion':priced['priceVersion'],'amount':'25','reason':'采购金额更正','requestIdempotencyKey':str(uuid.uuid4())}
        repriced=ok('POST',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",repricedBody,bearer=receiptToken);assert repriced['amountCents']==2500
        replayPrice=ok('POST',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",priceBody,bearer=receiptToken);assert replayPrice['amountCents']==2500
        roleGrant=sql("SELECT rm.menu_id FROM sys_role_menu rm JOIN sys_role r ON r.role_id=rm.role_id JOIN sys_menu m ON m.menu_id=rm.menu_id WHERE r.role_key='MATERIAL' AND r.del_flag='0' AND m.perms='materials:amount:read'")
        assert roleGrant.isdigit();sql(f"DELETE FROM sys_role_menu WHERE role_id=(SELECT role_id FROM sys_role WHERE role_key='MATERIAL' AND del_flag='0') AND menu_id={int(roleGrant)}")
        try:
            staleRole=call('POST',f"/api/lab/materials/receipts/{pendingEvent['id']}/price",priceBody,bearer=receiptToken);assert staleRole[0]==403
        finally:sql(f"INSERT INTO sys_role_menu(role_id,menu_id) SELECT role_id,{int(roleGrant)} FROM sys_role WHERE role_key='MATERIAL' AND del_flag='0' ON CONFLICT DO NOTHING")
        stillPending=ok('POST',f"/api/lab/materials/issues/{pendingLoan['id']}/dispatch",dispatchBody,bearer=receiptToken)['issue'];assert stillPending['amountPending'] and 'amountCents' not in stillPending
        secondPrice=ok('GET',f"/api/lab/materials/receipts/{secondEvent['id']}/price",bearer=receiptToken)
        zeroBody={'stockId':secondPrice['stockId'],'stockVersion':secondPrice['stockVersion'],'priceVersion':secondPrice['priceVersion'],'amount':'0','reason':'公司确认无偿赠送','requestIdempotencyKey':str(uuid.uuid4())}
        zeroPrice=ok('POST',f"/api/lab/materials/receipts/{secondEvent['id']}/price",zeroBody,bearer=receiptToken);assert zeroPrice['amountCents']==0 and not zeroPrice['stockAmountPending']
        refreshedIssue=ok('POST',f"/api/lab/materials/issues/{pendingLoan['id']}/dispatch",dispatchBody,bearer=receiptToken)['issue'];assert refreshedIssue['amountCents']==625 and not refreshedIssue['amountPending']
        currentLoan=ok('GET',f"/api/lab/materials/issues/{pendingLoan['id']}",bearer=receiptToken)['issue']
        doneLoan=ok('POST',f"/api/lab/materials/issues/{pendingLoan['id']}/return-borrow",{'version':currentLoan['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert doneLoan['borrowedQtyM']==0
        assert int(sql(f"SELECT amount_cents FROM lab_stock_adjustment WHERE issue_id={pendingLoan['id']} ORDER BY id DESC LIMIT 1"))==312
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={pendingStock}")=='4000:2500'
        assert len([x for x in ok('GET','/api/lab/materials/backup')['data']['lab_cost_repricing'] if x['receipt_id']==pendingEvent['id']])==2
        print('PASS real pending receipt, role-gated pricing/correction, fresh idempotent replay and effective loan return',flush=True)
        fullDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'待补全量借出'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        fullOrder=ok('POST',f"/api/lab/materials/requests/{fullDraft['id']}/submit",{'requestVersion':fullDraft['version']},bearer=keeperToken);fullLine=fullOrder['items'][0]
        fullBody={'version':fullOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':fullLine['id'],'itemVersion':fullLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-FULL','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        ok('POST',f"/api/lab/materials/requests/{fullOrder['id']}/receipts/confirm",fullBody,bearer=receiptToken)
        fullEvent=ok('GET',f"/api/lab/materials/receipts?requestId={fullOrder['id']}")['items'][0]
        fullStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-FULL&detail=1')['items'][0]['id']
        fullLoan=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-FULL','expiryDate':'','stockId':fullStock,'quantity':'2','purpose':'待补全量借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
        fullIssued=ok('POST',f"/api/lab/materials/issues/{fullLoan['id']}/dispatch",{'version':fullLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        assert fullIssued['amountPending'] and sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fullStock}")=='0:0'
        fullLatest=ok('GET',f"/api/lab/materials/requests/{fullOrder['id']}")
        blockedUndo=call('POST',f"/api/lab/materials/receipts/{fullEvent['id']}/reverse",{'requestVersion':fullLatest['version'],'version':fullLatest['items'][0]['version'],'reason':'隔离待补冲正','requestIdempotencyKey':str(uuid.uuid4())})
        assert blockedUndo[0]==409 and '金额待补' in json.loads(blockedUndo[1]).get('msg','')
        fullPrice=ok('GET',f"/api/lab/materials/receipts/{fullEvent['id']}/price",bearer=receiptToken)
        ok('POST',f"/api/lab/materials/receipts/{fullEvent['id']}/price",{'stockId':fullPrice['stockId'],'stockVersion':fullPrice['stockVersion'],'priceVersion':fullPrice['priceVersion'],'amount':'20','reason':'隔离全量补价','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        fullCurrent=ok('GET',f"/api/lab/materials/issues/{fullLoan['id']}",bearer=receiptToken)['issue'];assert fullCurrent['amountCents']==2000
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fullStock}")=='0:0'
        ok('POST',f"/api/lab/materials/issues/{fullLoan['id']}/return-borrow",{'version':fullCurrent['version'],'quantity':'2','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fullStock}")=='2000:2000'
        print('PASS fully borrowed pending receipt reprices with zero stock and returns correct value',flush=True)
        # The existing adjustment endpoint accepts a traceable ordinary return with a versioned batch.
        blockedDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'待补人工退库冲突'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
        blockedOrder=ok('POST',f"/api/lab/materials/requests/{blockedDraft['id']}/submit",{'requestVersion':blockedDraft['version']},bearer=keeperToken);blockedLine=blockedOrder['items'][0]
        blockedBody={'version':blockedOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':blockedLine['id'],'itemVersion':blockedLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-FIXED-RETURN','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        ok('POST',f"/api/lab/materials/requests/{blockedOrder['id']}/receipts/confirm",blockedBody,bearer=receiptToken)
        blockedEvent=ok('GET',f"/api/lab/materials/receipts?requestId={blockedOrder['id']}")['items'][0]
        blockedStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-FIXED-RETURN&detail=1')['items'][0]['id']
        fixedIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-FIXED-RETURN','expiryDate':'','stockId':blockedStock,'quantity':'1','purpose':'隔离手工退库','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        fixedIssue=ok('POST',f"/api/lab/materials/issues/{fixedIssue['id']}/dispatch",{'version':fixedIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
        pendingReturn={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-FIXED-RETURN','stockId':blockedStock,'stockVersion':fixedIssue['returnLots'][0]['stockVersion'],'expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'return','direction':'increase','issueId':fixedIssue['id'],'reason':'隔离退库','quantity':'1','amount':'99','requestIdempotencyKey':str(uuid.uuid4())}
        clearPending={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-FIXED-RETURN','expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'inventory','direction':'decrease','reason':'隔离清零','quantity':'1','amount':'0','requestIdempotencyKey':str(uuid.uuid4())}
        status,raw=call('POST','/api/lab/materials/stock/adjustments',clearPending,bearer=receiptToken);assert status==409 and '清零' in json.loads(raw).get('msg',''), (status, raw)
        assert sql(f"SELECT qty_m FROM lab_stock WHERE id={blockedStock}")=='1000'
        result=ok('POST','/api/lab/materials/stock/adjustments',pendingReturn,bearer=receiptToken)
        assert ok('POST','/api/lab/materials/stock/adjustments',pendingReturn,bearer=receiptToken)==result
        assert sql(f"SELECT amount_cents||':'||return_cost_mode FROM lab_stock_adjustment WHERE id={result['id']}")=='0:cumulative'
        blockedPrice=ok('GET',f"/api/lab/materials/receipts/{blockedEvent['id']}/price",bearer=receiptToken)
        ok('POST',f"/api/lab/materials/receipts/{blockedEvent['id']}/price",{'stockId':blockedPrice['stockId'],'stockVersion':blockedPrice['stockVersion'],'priceVersion':blockedPrice['priceVersion'],'amount':'20','reason':'隔离先补价','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={blockedStock}")=='2000:2000'
        print('PASS legacy ordinary return endpoint prices on the server, preserves pending status and reprices after confirmation',flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            uiDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'浏览器待补验收'+name,'items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            uiOrder=ok('POST',f"/api/lab/materials/requests/{uiDraft['id']}/submit",{'requestVersion':uiDraft['version']},bearer=keeperToken)
            envUi=os.environ.copy();envUi.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_PENDING_ORDER':str(uiOrder['id']),'LABOS_UI_PENDING_NAME':'测试物资'+name,'LABOS_UI_PENDING_CATALOG':str(mid),'LABOS_UI_PENDING_REGION':str(reg),'LABOS_PENDING_FLOW_SCREENSHOT':str(root/'pending-flow.png')})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-pending-flow.cjs'))],env=envUi,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
        borrowBody={**ident,'stockId':sourceA['id'],'quantity':'2','purpose':'隔离借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())}
        balanceBefore=int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"));moneyBefore=int(sql(f"SELECT amount_cents FROM lab_stock WHERE id={sourceA['id']}"))
        def sourceBalance(bearer=token):
            rows=ok('GET',f"/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=TEST-BATCH&expiryDate=&detail=1",bearer=bearer)['items']
            return next(x for x in rows if x['id']==sourceA['id'])
        initialStock=sourceBalance();initialLoan=initialStock['borrowedQtyM'];assert initialStock['qtyM']==balanceBefore and initialStock['ownedQtyM']==balanceBefore+initialLoan
        basicStock=sourceBalance(financeToken);assert basicStock['borrowedQtyM']==initialLoan and 'amountCents' not in basicStock
        borrowing=ok('POST','/api/lab/materials/issues',borrowBody,bearer=reviewToken)['issue']
        assert borrowing['borrow'] and borrowing['expectedReturnDate']==due and borrowing['status']=='pending'
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==balanceBefore
        denied=call('POST',f"/api/lab/materials/issues/{borrowing['id']}/dispatch",{'version':borrowing['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)
        assert denied[0]==403 or json.loads(denied[1]).get('code')==403
        issuedBorrow=ok('POST',f"/api/lab/materials/issues/{borrowing['id']}/dispatch",{'version':borrowing['version'],'requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert issuedBorrow['borrowedQtyM']==2000 and issuedBorrow['canReturnBorrow']
        manualBorrow={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'TEST-BATCH','stockId':sourceA['id'],'stockVersion':issuedBorrow['returnLots'][0]['stockVersion'],'expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'return','direction':'increase','issueId':borrowing['id'],'reason':'错误入口验证','quantity':'1','amount':'5','requestIdempotencyKey':str(uuid.uuid4())}
        deniedManualBorrow=call('POST','/api/lab/materials/stock/adjustments',manualBorrow,bearer=receiptToken);assert deniedManualBorrow[0]==409 and '原借用单' in json.loads(deniedManualBorrow[1]).get('msg',''),(deniedManualBorrow[0],deniedManualBorrow[1])
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE issue_id={borrowing['id']}")=='0'
        assert ok('GET',f"/api/lab/materials/issues/{borrowing['id']}",bearer=receiptToken)['issue']['version']==issuedBorrow['version']
        # Isolated clock fixture: due today is not overdue, yesterday is; owner visibility still applies.
        sql(f"UPDATE lab_issue SET snapshot=jsonb_set(snapshot::jsonb,'{{expectedReturnDate}}',to_jsonb(((now() AT TIME ZONE 'Asia/Shanghai')::date)::text))::text WHERE id={borrowing['id']}")
        assert borrowing['id'] not in [x['id'] for x in ok('GET','/api/lab/materials/issues?status=overdue')['items']]
        sql(f"UPDATE lab_issue SET snapshot=jsonb_set(snapshot::jsonb,'{{expectedReturnDate}}',to_jsonb(((now() AT TIME ZONE 'Asia/Shanghai')::date-1)::text))::text WHERE id={borrowing['id']}")
        assert borrowing['id'] in [x['id'] for x in ok('GET','/api/lab/materials/issues?status=overdue',bearer=reviewToken)['items']]
        assert borrowing['id'] not in [x['id'] for x in ok('GET','/api/lab/materials/issues?status=overdue',bearer=financeToken)['items']]
        overdueBook=book('/api/lab/materials/export.xlsx?type=issues&status=overdue')
        assert borrowing['id'] in [int(row[0]) for row in list(overdueBook['领用记录'].iter_rows(values_only=True))[1:]]
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':reviewToken,'LABOS_UI_OVERDUE_ID':str(borrowing['id'])})
            browser=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-overdue-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=90,creationflags=subprocess.CREATE_NO_WINDOW)
            assert browser.returncode==0,(browser.stdout,browser.stderr)
            print(browser.stdout.strip(),flush=True)
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==balanceBefore-2000
        during=sourceBalance();assert during['qtyM']==balanceBefore-2000 and during['borrowedQtyM']==initialLoan+2000 and during['ownedQtyM']==initialStock['ownedQtyM']
        detailRows=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=TEST-BATCH&expiryDate=&detail=1')['items']
        mergedRows=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=TEST-BATCH&expiryDate=')['items']
        assert len(mergedRows)==1 and mergedRows[0]['borrowedQtyM']==sum(x['borrowedQtyM'] for x in detailRows) and mergedRows[0]['ownedQtyM']==sum(x['ownedQtyM'] for x in detailRows)
        other=next(x for x in detailRows if x['id']==sourceB['id']);assert other['borrowedQtyM']==0
        duringBook=book('/api/lab/materials/export.xlsx?type=stock')
        sheet=list(duringBook['批次库存'].iter_rows(values_only=True));header=sheet[0]
        exported=next(r for r in sheet[1:] if r[header.index('物资名称')]=='测试物资'+name and r[header.index('批号')]=='TEST-BATCH' and not r[header.index('厂家')])
        removedStockColumns={'借出未还','在库＋借出','资产在册'}
        assert removedStockColumns.isdisjoint(header) and removedStockColumns.isdisjoint(next(duringBook['库存'].values))
        assert float(exported[header.index('数量')])==during['qtyM']/1000
        assert float(exported[header.index('批次金额（元）')])==during['amountCents']/100
        return1={'version':issuedBorrow['version'],'quantity':'1','note':'部分归还','requestIdempotencyKey':str(uuid.uuid4())}
        denied=call('POST',f"/api/lab/materials/issues/{borrowing['id']}/return-borrow",return1,bearer=reviewToken)
        assert denied[0]==403 or json.loads(denied[1]).get('code')==403
        one=ok('POST',f"/api/lab/materials/issues/{borrowing['id']}/return-borrow",return1)['issue']
        assert one['returnedQtyM']==1000 and one['borrowedQtyM']==1000 and one['canReturnBorrow']
        assert borrowing['id'] in [x['id'] for x in ok('GET','/api/lab/materials/issues?status=overdue')['items']]
        assert ok('POST',f"/api/lab/materials/issues/{borrowing['id']}/return-borrow",return1)['issue']['version']==one['version']
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==balanceBefore-1000
        partialStock=sourceBalance();assert partialStock['borrowedQtyM']==initialLoan+1000 and partialStock['ownedQtyM']==initialStock['ownedQtyM']
        over=call('POST',f"/api/lab/materials/issues/{borrowing['id']}/return-borrow",{'version':one['version'],'quantity':'2','requestIdempotencyKey':str(uuid.uuid4())})
        assert over[0]==409 or json.loads(over[1]).get('code')==409
        done=ok('POST',f"/api/lab/materials/issues/{borrowing['id']}/return-borrow",{'version':one['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert done['borrowedQtyM']==0 and done['returnedQtyM']==2000 and not done['canReturnBorrow']
        assert borrowing['id'] not in [x['id'] for x in ok('GET','/api/lab/materials/issues?status=overdue')['items']]
        print('PASS overdue filter handles due-today, partial/full return, scoped visibility and matching export',flush=True)
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==balanceBefore and int(sql(f"SELECT amount_cents FROM lab_stock WHERE id={sourceA['id']}"))==moneyBefore
        finalStock=sourceBalance();assert finalStock['borrowedQtyM']==initialLoan and finalStock['ownedQtyM']==initialStock['ownedQtyM']
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE issue_id={borrowing['id']} AND kind='return'")=='2'
        assert sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE issue_id={borrowing['id']} AND kind='return' AND return_cost_mode='cumulative'")=='2'
        borrowReport=book('/api/lab/materials/export.xlsx?type=issues')
        reportRows=list(borrowReport['领用记录'].iter_rows(values_only=True));header=reportRows[0];lineBorrow=next(row for row in reportRows[1:] if int(row[0])==borrowing['id'])
        assert {'业务类型','预计归还','尚未归还'}.isdisjoint(header) and lineBorrow[header.index('状态')]=='已归还'
        assert float(lineBorrow[header.index('申请数量')])==2 and lineBorrow[header.index('用途')]==borrowing['purpose']
        returnHistory=ok('GET',f"/api/lab/materials/issues/{borrowing['id']}")['issue']['returnHistory']
        assert [entry['qtyM'] for entry in returnHistory]==[1000,1000]
        ok('GET','/api/lab/materials/backup')
        print('PASS authenticated quantity borrow, generic-return bypass rejected, stock/report totals, partial return, authorization, ledger, replay and backup',flush=True)
        # Individually tracked tools: each returned unit must belong to this exact loan movement.
        tool=ok('POST','/api/lab/materials/catalog',{'name':'逐件借用工具'+name,'spec':'一件','unit':'件','categoryId':cat,'trackingMode':'unit'})['id']
        toolOpening=ok('POST','/api/lab/materials/openings',{'title':'工具期初'+name,'date':'2026-11-20'})
        toolOpening=ok('POST',f"/api/lab/materials/openings/{toolOpening['id']}/items",{'version':toolOpening['version'],'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'TOOL','quantity':'2','amount':'20'})
        ok('POST',f"/api/lab/materials/openings/{toolOpening['id']}/post",{'version':toolOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        toolStocks=ok('GET',f'/api/lab/materials/stock/batches?catalogId={tool}&regionId={reg}&warehouse=MAIN&batch=TOOL&expiryDate=&detail=1')['items'];assert len(toolStocks)==1
        def toolBalance(): return ok('GET',f'/api/lab/materials/stock/batches?catalogId={tool}&regionId={reg}&warehouse=MAIN&batch=TOOL&expiryDate=&detail=1')['items'][0]
        assert toolBalance()['ownedQtyM']==2000 and toolBalance()['borrowedQtyM']==0
        toolStock=toolStocks[0]['id'];toolUnits=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&regionId={reg}&warehouse=MAIN&batch=TOOL&expiryDate=')['items'];assert len(toolUnits)==2
        blockedUnitCount={'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'TOOL','expiryDate':'','manufacturer':'','stockId':toolStock,'stockVersion':toolStocks[0]['version'],'date':'2026-11-20','adjustKind':'inventory','direction':'increase','quantity':'1','countedQuantity':'3','amount':'10','reason':'隔离逐件盘盈','physicalCount':True,'requestIdempotencyKey':str(uuid.uuid4())}
        blockedUnit=call('POST','/api/lab/materials/stock/adjustments',blockedUnitCount,bearer=receiptToken);assert blockedUnit[0]==409 and '逐件盘盈' in json.loads(blockedUnit[1]).get('msg',''),(blockedUnit[0],blockedUnit[1])
        assert int(sql(f"SELECT count(*) FROM lab_stock_unit WHERE stock_id={toolStock}"))==2
        unitCountOpening=ok('POST','/api/lab/materials/openings',{'title':'盘点逐件工具','date':'2026-11-20'})
        unitCountOpening=ok('POST',f"/api/lab/materials/openings/{unitCountOpening['id']}/items",{'version':unitCountOpening['version'],'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'COUNT-UNIT','quantity':'2','amount':'20'})
        ok('POST',f"/api/lab/materials/openings/{unitCountOpening['id']}/post",{'version':unitCountOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())})
        unitCountStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={tool}&batch=COUNT-UNIT&detail=1')['items'][0]
        unitCountCodes=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&batch=COUNT-UNIT')['items'];assert len(unitCountCodes)==2
        unitTask=ok('POST','/api/lab/materials/inventory-counts',{'title':'逐件盘点','stockIds':[unitCountStock['id']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        uidLine=unitTask['lines'][0]['id'];unitSave={'version':unitTask['version'],'countedQuantity':'1','amount':'10','reason':'缺失物品','unitCodes':['NOT-A-UNIT'],'requestIdempotencyKey':str(uuid.uuid4())}
        wrongUnit=call('PUT',f"/api/lab/materials/inventory-counts/{unitTask['id']}/lines/{uidLine}",unitSave,bearer=receiptToken);assert wrongUnit[0]==409,(wrongUnit[0],wrongUnit[1])
        unitSave['unitCodes']=[unitCountCodes[0]['code']];unitSave['requestIdempotencyKey']=str(uuid.uuid4())
        unitTask=ok('PUT',f"/api/lab/materials/inventory-counts/{unitTask['id']}/lines/{uidLine}",unitSave,bearer=receiptToken)
        unitTask=ok('POST',f"/api/lab/materials/inventory-counts/{unitTask['id']}/submit",{'version':unitTask['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
        assert unitTask['status']=='completed' and sql(f"SELECT count(*) FROM lab_stock_unit WHERE stock_id={unitCountStock['id']} AND state='in_stock'")=='1'
        assert any(x['id']==unitTask['id'] for x in ok('GET','/api/lab/materials/backup')['data']['lab_inventory_count'])
        print('PASS individually tracked count validates exact unit and preserves ledger/backup',flush=True)
        # Public stock-incident endpoint preserves the selected unit identity on damage and repair.
        incidentUnitRow=ok('GET',f'/api/lab/materials/stock/batches?catalogId={tool}&batch=COUNT-UNIT&detail=1')['items'][0]
        availableUnit=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&batch=COUNT-UNIT&status=in_stock')['items'][0]
        unitIncidentBody={'stockId':incidentUnitRow['id'],'stockVersion':incidentUnitRow['version'],'kind':'damage','quantity':'1','reason':'单件损坏','unitCodes':[availableUnit['code']],'requestIdempotencyKey':str(uuid.uuid4())}
        unitIncident=ok('POST','/api/lab/materials/incidents/stock/report',unitIncidentBody,bearer=receiptToken)
        assert ok('GET',f"/api/lab/materials/stock/units?unitId={availableUnit['id']}&status=damaged")['total']==1
        unitDetails=ok('GET',f"/api/lab/materials/incidents/issues/{unitIncident['issueId']}",bearer=receiptToken);unitReport=next(x for x in unitDetails['events'] if x['id']==unitIncident['eventId']);assert unitReport['openUnitCodes']==[availableUnit['code']]
        unitResolved=ok('POST',f"/api/lab/materials/incidents/issues/{unitIncident['issueId']}/reports/{unitIncident['eventId']}/resolve",{'version':unitDetails['issue']['version'],'kind':'repair','quantity':'1','reason':'单件修复','date':'2026-11-20','unitCodes':[availableUnit['code']],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert unitResolved['damagedQtyM']==0
        assert ok('GET',f"/api/lab/materials/stock/units?unitId={availableUnit['id']}&status=in_stock")['total']==1
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        print('PASS manager API preserves exact in-stock unit through damage and repair',flush=True)
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            unitUIOpening=ok('POST','/api/lab/materials/openings',{'title':'界面逐件异常','date':'2026-11-20'})
            unitUIOpening=ok('POST',f"/api/lab/materials/openings/{unitUIOpening['id']}/items",{'version':unitUIOpening['version'],'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-UI-UNIT','quantity':'2','amount':'20'})
            ok('POST',f"/api/lab/materials/openings/{unitUIOpening['id']}/post",{'version':unitUIOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())})
            unitUIStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={tool}&batch=INCIDENT-UI-UNIT&detail=1')['items'][0]
            unitUIItem=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&batch=INCIDENT-UI-UNIT')['items'][0]
            env=os.environ.copy();env.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_UI_INCIDENT_STOCK':str(unitUIStock['id']),'LABOS_UI_INCIDENT_UNIT':unitUIItem['code'],'LABOS_UI_FOUND_SCREENSHOT':str(root/'incident-found.png')})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-incident-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW);assert ui.returncode==0,(ui.stdout,ui.stderr)
            assert ok('GET',f"/api/lab/materials/stock/units?unitId={unitUIItem['id']}&status=in_stock")['total']==1;assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={unitUIStock['id']}")=='2000:2000';print(ui.stdout.strip(),flush=True)
        codes=[x['code'] for x in toolUnits]
        toolReq=ok('POST','/api/lab/materials/issues',{'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'TOOL','expiryDate':'','stockId':toolStock,'quantity':'2','purpose':'逐件工具测试','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())},bearer=reviewToken)['issue']
        toolIssued=ok('POST',f"/api/lab/materials/issues/{toolReq['id']}/dispatch",{'version':toolReq['version'],'unitCodes':codes,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert toolIssued['borrowedQtyM']==2000 and sql(f"SELECT count(*) FROM lab_stock_unit WHERE stock_id={toolStock} AND state='issued'")=='2'
        assert toolBalance()['qtyM']==0 and toolBalance()['borrowedQtyM']==2000 and toolBalance()['ownedQtyM']==2000
        badUnit=call('POST',f"/api/lab/materials/issues/{toolReq['id']}/return-borrow",{'version':toolIssued['version'],'quantity':'1','unitCodes':['NOT-A-UNIT'],'requestIdempotencyKey':str(uuid.uuid4())})
        assert badUnit[0]>=400 or json.loads(badUnit[1]).get('code')!=200
        partialUnit=ok('POST',f"/api/lab/materials/issues/{toolReq['id']}/return-borrow",{'version':toolIssued['version'],'quantity':'1','unitCodes':[codes[0]],'requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert partialUnit['borrowedQtyM']==1000 and sql(f"SELECT count(*) FROM lab_stock_unit WHERE stock_id={toolStock} AND state='in_stock'")=='1'
        assert toolBalance()['qtyM']==1000 and toolBalance()['borrowedQtyM']==1000 and toolBalance()['ownedQtyM']==2000
        dupUnit=call('POST',f"/api/lab/materials/issues/{toolReq['id']}/return-borrow",{'version':partialUnit['version'],'quantity':'1','unitCodes':[codes[0]],'requestIdempotencyKey':str(uuid.uuid4())})
        assert dupUnit[0]>=400 or json.loads(dupUnit[1]).get('code')!=200
        def concurrentReturn(_):
            return call('POST',f"/api/lab/materials/issues/{toolReq['id']}/return-borrow",{'version':partialUnit['version'],'quantity':'1','unitCodes':[codes[1]],'requestIdempotencyKey':str(uuid.uuid4())})
        with ThreadPoolExecutor(max_workers=2) as pool: returnedRace=list(pool.map(concurrentReturn,range(2)))
        raceCodes=sorted(json.loads(raw).get('code',status) for status,raw in returnedRace);assert raceCodes==[200,409],raceCodes
        finishedUnit=ok('GET',f"/api/lab/materials/issues/{toolReq['id']}")['issue']
        assert finishedUnit['borrowedQtyM']==0 and sql(f"SELECT count(*) FROM lab_stock_unit WHERE stock_id={toolStock} AND state='in_stock'")=='2'
        assert sql(f"SELECT qty_m FROM lab_stock WHERE id={toolStock}")=='2000'
        assert toolBalance()['borrowedQtyM']==0 and toolBalance()['ownedQtyM']==2000
        ok('GET','/api/lab/materials/backup')
        print('PASS individually tracked tool borrowing, partial and concurrent returns, duplicate rejection and stock-unit ledger',flush=True)
        # Anonymous QR flow: opaque labels locate items, secret claim in JSON, no public posting authority.
        def public(method,path,body=None,origin=base,bearer=None,contentType='application/json'):
            headers={'Content-Type':contentType}
            if origin is not None:headers['Origin']=origin
            if bearer:headers['Authorization']='Bearer '+bearer
            requestObj=urllib.request.Request(base+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode(),headers=headers,method=method)
            try:
                with urllib.request.urlopen(requestObj,timeout=30) as response:return response.status,response.read()
            except urllib.error.HTTPError as error:return error.code,error.read()
        def publicOk(path,body):
            status,raw=public('POST',path,body);res=json.loads(raw);assert status==200 and res.get('code')==200,(path,status,res.get('msg'));return res['data']
        prepare=ok('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':sourceA['id'],'allowGuest':True});code=prepare['code']
        if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
            uiEnv=os.environ.copy();uiEnv.update({'LABOS_UI_URL':base,'LABOS_BASIC_TOKEN':financeToken,'LABOS_BASIC_LABEL_CODE':code})
            ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-basic-ui.cjs'))],env=uiEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert ui.returncode==0,(ui.stdout,ui.stderr)
            print('PASS basic account QR opens authenticated borrow workbench',flush=True)
        deniedLabel=call('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':sourceA['id']},bearer=reviewToken)
        assert deniedLabel[0]==403 or json.loads(deniedLabel[1]).get('code')==403
        itemStatus,itemRaw=public('GET',f'/api/lab/public-borrow/items/stock/{code}');item=json.loads(itemRaw)['data']
        assert itemStatus==200 and item['stockId']==sourceA['id'] and 'amountCents' not in item and 'contact' not in item
        secret=str(uuid.uuid4());guestBody={'claim':secret,'borrowerName':'隔离游客','contact':'部门甲','purpose':'扫码领用工具','quantity':'2'}
        noOrigin=public('POST',f'/api/lab/public-borrow/items/stock/{code}/requests',guestBody,origin=None);assert noOrigin[0]==403,(noOrigin[0],noOrigin[1][:200])
        cross=public('POST',f'/api/lab/public-borrow/items/stock/{code}/requests',guestBody,origin='https://attacker.invalid');assert cross[0]==403,(cross[0],cross[1][:200])
        wrongType=public('POST',f'/api/lab/public-borrow/items/stock/{code}/requests',guestBody,contentType='text/plain');assert wrongType[0]==415,(wrongType[0],wrongType[1][:200])
        publicBefore=int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))
        applied=publicOk(f'/api/lab/public-borrow/items/stock/{code}/requests',guestBody);assert applied['status']=='pending'
        assert publicOk(f'/api/lab/public-borrow/items/stock/{code}/requests',guestBody)['status']=='pending'
        changed=public('POST',f'/api/lab/public-borrow/items/stock/{code}/requests',{**guestBody,'quantity':'1'});assert changed[0]==409 or json.loads(changed[1]).get('code')==409
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==publicBefore
        claimData=publicOk('/api/lab/public-borrow/claim',{'claim':secret});assert claimData['status']=='pending' and 'contact' not in claimData and 'borrowerName' not in claimData
        wrongClaim=public('POST','/api/lab/public-borrow/claim',{'claim':str(uuid.uuid4())});assert wrongClaim[0]==404 or json.loads(wrongClaim[1]).get('code')==404
        listed=ok('GET','/api/lab/materials/guest-borrows')['items'];guest=next(x for x in listed if x['borrowerName']=='隔离游客');assert guest['contact']=='部门甲'
        invisible=call('GET','/api/lab/materials/guest-borrows',bearer=reviewToken);assert invisible[0]==403 or json.loads(invisible[1]).get('code')==403
        anonymousList=call('GET','/api/lab/materials/guest-borrows',bearer=None);assert anonymousList[0]==401 or json.loads(anonymousList[1]).get('code')==401
        approval={'version':guest['version'],'requestIdempotencyKey':str(uuid.uuid4())}
        invalidApproval=call('POST',f"/api/lab/materials/guest-borrows/{guest['id']}/approve",approval,bearer=reviewToken);assert invalidApproval[0]==403 or json.loads(invalidApproval[1]).get('code')==403
        guestApproved=ok('POST',f"/api/lab/materials/guest-borrows/{guest['id']}/approve",approval)
        assert guestApproved['status']=='issued' and ok('POST',f"/api/lab/materials/guest-borrows/{guest['id']}/approve",approval)==guestApproved
        guestIssue=ok('GET',f"/api/lab/materials/issues/{guestApproved['issueId']}")['issue']
        assert guestIssue['borrow'] and guestIssue['guestBorrow'] and guestIssue['creatorName']=='隔离游客' and guestIssue['recipientName']=='隔离游客'
        assert guestIssue.get('expectedReturnDate') is None and not guestIssue['overdue']
        from urllib.parse import quote
        guestQuery='/api/lab/materials/issues?q='+quote('隔离游客')
        assert guestIssue['id'] in [x['id'] for x in ok('GET',guestQuery)['items']]
        assert guestIssue['id'] not in [x['id'] for x in ok('GET',guestQuery,bearer=financeToken)['items']]
        guestReport=book('/api/lab/materials/export.xlsx?type=issues&q='+quote('隔离游客'))
        assert guestIssue['id'] in [int(row[0]) for row in list(guestReport['领用记录'].iter_rows(values_only=True))[1:]]
        assert sql(f"SELECT count(*) FROM lab_issue WHERE id={guestApproved['issueId']} AND recipient_id IS NULL AND recipient_name='隔离游客'")=='1'
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==publicBefore-2000
        assert sourceBalance()['borrowedQtyM']==initialLoan+2000 and sourceBalance()['ownedQtyM']==initialStock['ownedQtyM']
        assert publicOk('/api/lab/public-borrow/claim',{'claim':secret})['borrowedQtyM']==2000
        assert publicOk('/api/lab/public-borrow/return',{'claim':secret,'quantity':'2'})['quantityM']==2000
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==publicBefore-2000
        guestIssue=ok('GET',f"/api/lab/materials/issues/{guestApproved['issueId']}")['issue'];assert guestIssue['guestReturnRequestedQtyM']==2000
        part=ok('POST',f"/api/lab/materials/issues/{guestIssue['id']}/return-borrow",{'version':guestIssue['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert part['borrowedQtyM']==1000 and publicOk('/api/lab/public-borrow/claim',{'claim':secret})['returnRequestedM']==1000
        doneGuest=ok('POST',f"/api/lab/materials/issues/{guestIssue['id']}/return-borrow",{'version':part['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())})['issue']
        assert doneGuest['borrowedQtyM']==0 and publicOk('/api/lab/public-borrow/claim',{'claim':secret})['status']=='returned'
        assert int(sql(f"SELECT qty_m FROM lab_stock WHERE id={sourceA['id']}"))==publicBefore
        ok('POST','/api/lab/materials/guest-borrows/labels/revoke',{'kind':'stock','id':sourceA['id']})
        revoked=public('GET',f'/api/lab/public-borrow/items/stock/{code}');assert revoked[0]==404 or json.loads(revoked[1]).get('code')==404
        assert publicOk('/api/lab/public-borrow/claim',{'claim':secret})['status']=='returned'
        newLabel=ok('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':sourceA['id'],'allowGuest':False});assert newLabel['code']!=code
        scanOnlyStatus,scanOnlyRaw=public('GET',f"/api/lab/public-borrow/items/stock/{newLabel['code']}");assert scanOnlyStatus==200 and not json.loads(scanOnlyRaw)['data']['guestBorrowEnabled']
        guestDisabled=public('POST',f"/api/lab/public-borrow/items/stock/{newLabel['code']}/requests",{**guestBody,'claim':str(uuid.uuid4())})
        assert guestDisabled[0]==403 or json.loads(guestDisabled[1]).get('code')==403
        enabledAgain=ok('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':sourceA['id'],'allowGuest':True});assert enabledAgain['code']==newLabel['code']
        assert int(sql("SELECT count(*) FROM lab_audit_event WHERE entity='guest_borrow_label' AND action IN ('ENABLE','REVOKE')"))>=3
        assert sql("SELECT count(*) FROM sys_oper_log WHERE coalesce(oper_param,'') LIKE '%"+secret+"%' OR coalesce(json_result,'') LIKE '%"+secret+"%'")=='0'
        loggedGuest=public('POST',f"/api/lab/public-borrow/items/stock/{newLabel['code']}/requests",{**guestBody,'claim':str(uuid.uuid4())},bearer=reviewToken)
        assert loggedGuest[0]==409 or json.loads(loggedGuest[1]).get('code')==409
        huge=public('POST',f"/api/lab/public-borrow/items/stock/{newLabel['code']}/requests",{**guestBody,'contact':'X'*9000});assert huge[0]==413
        # Unit QR has one physical tool identity; an approved guest issue cannot leak to a demoted processor.
        labelUnit=ok('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'unit','id':toolUnits[0]['id'],'allowGuest':True})
        unitClaim=str(uuid.uuid4());unitBody={'claim':unitClaim,'borrowerName':'隔离单件游客','contact':'部门乙','purpose':'单件工具','quantity':'1','expectedReturnDate':due}
        assert publicOk(f"/api/lab/public-borrow/items/unit/{labelUnit['code']}/requests",unitBody)['status']=='pending'
        unitGuest=next(x for x in ok('GET','/api/lab/materials/guest-borrows')['items'] if x['borrowerName']=='隔离单件游客')
        processorName='guestproc_'+secrets.token_hex(4);processor=ok('POST','/api/lab/users',{'username':processorName,'display_name':'隔离借用管理员','roles':['MATERIAL'],'password':reviewPass})
        procLogin=json.loads(request('/api/login',{'username':processorName,'password':reviewPass})[1]);assert procLogin.get('code')==200
        unitApproved=ok('POST',f"/api/lab/materials/guest-borrows/{unitGuest['id']}/approve",{'version':unitGuest['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=procLogin['token'])
        assert sql(f"SELECT count(*) FROM lab_stock_unit WHERE id={toolUnits[0]['id']} AND state='issued'")=='1'
        ok('PUT',f"/api/lab/users/{processor['id']}",{'username':processorName,'roles':['common']})
        demoted=json.loads(request('/api/login',{'username':processorName,'password':reviewPass})[1]);assert demoted.get('code')==200
        privateIssue=call('GET',f"/api/lab/materials/issues/{unitApproved['issueId']}",bearer=demoted['token']);assert privateIssue[0]==403 or json.loads(privateIssue[1]).get('code')==403
        assert not any(x['id']==unitApproved['issueId'] for x in ok('GET','/api/lab/materials/issues',bearer=demoted['token'])['items'])
        assert publicOk('/api/lab/public-borrow/return',{'claim':unitClaim,'quantity':'1'})['quantityM']==1000
        unitIssue=ok('GET',f"/api/lab/materials/issues/{unitApproved['issueId']}")['issue'];assert unitIssue['guestUnitCode']==toolUnits[0]['code']
        assert ok('POST',f"/api/lab/materials/issues/{unitApproved['issueId']}/return-borrow",{'version':unitIssue['version'],'quantity':'1','unitCodes':[toolUnits[0]['code']],'requestIdempotencyKey':str(uuid.uuid4())})['issue']['borrowedQtyM']==0
        assert publicOk('/api/lab/public-borrow/claim',{'claim':unitClaim})['status']=='returned'
        ok('GET','/api/lab/materials/backup')
        print('PASS anonymous stock label, same-origin guard, guest privacy, idempotent request/approval, partial return, unit return, demotion and revoke',flush=True)
        # Explicit family grouping changes display membership only, never stock identity or ledger.
        famName='同类汇总'+name;familyBody={'name':famName,'requestIdempotencyKey':str(uuid.uuid4())}
        forbiddenFamily=call('POST','/api/lab/materials/families',familyBody,bearer=reviewToken);assert forbiddenFamily[0]==403 or json.loads(forbiddenFamily[1]).get('code')==403
        family=ok('POST','/api/lab/materials/families',familyBody);assert ok('POST','/api/lab/materials/families',familyBody)==family
        duplicateFamily=call('POST','/api/lab/materials/families',{'name':famName,'requestIdempotencyKey':str(uuid.uuid4())});assert duplicateFamily[0]==409 or json.loads(duplicateFamily[1]).get('code')==409
        variants=[]
        for idx,(spec,unit,qty) in enumerate([('大规格','瓶','2'),('盒装','盒','3')]):
            material=ok('POST','/api/lab/materials/catalog',{'name':'汇总物资'+name,'spec':spec,'unit':unit,'categoryId':cat,'trackingMode':'quantity'})['id']
            doc=ok('POST','/api/lab/materials/openings',{'title':'汇总期初'+str(idx)+name,'date':'2026-11-20'})
            doc=ok('POST',f"/api/lab/materials/openings/{doc['id']}/items",{'version':doc['version'],'catalogId':material,'regionId':reg,'warehouse':'MAIN','batch':'FAMILY','quantity':qty,'amount':'10'})
            ok('POST',f"/api/lab/materials/openings/{doc['id']}/post",{'version':doc['version'],'requestIdempotencyKey':str(uuid.uuid4())})
            variants.append(material)
        familyBefore=sql('SELECT coalesce(sum(qty_m),0),coalesce(sum(amount_cents),0),count(*) FROM lab_stock')
        for material in variants:
            bodyFamily={'catalogId':material,'expectedFamilyId':None,'familyId':family['id'],'reason':'人工核对同类','requestIdempotencyKey':str(uuid.uuid4())}
            assert ok('POST','/api/lab/materials/families/membership',bodyFamily)['familyId']==family['id']
        staleFamily=call('POST','/api/lab/materials/families/membership',{'catalogId':variants[0],'expectedFamilyId':None,'familyId':None,'reason':'测试','requestIdempotencyKey':str(uuid.uuid4())});assert staleFamily[0]==409 or json.loads(staleFamily[1]).get('code')==409
        import urllib.parse
        groupPage=ok('GET','/api/lab/materials/inventory/families?q='+urllib.parse.quote(famName))
        group=next(x for x in groupPage['items'] if x.get('familyId')==family['id'])
        assert group['variantCount']==2 and {x['unit']:x['qtyM'] for x in group['quantities']}=={'瓶':2000,'盒':3000}
        groupBySpec=ok('GET','/api/lab/materials/inventory/families?q='+urllib.parse.quote('大规格')+f'&regionId={reg}&warehouse=MAIN')
        bySpec=next(x for x in groupBySpec['items'] if x.get('familyId')==family['id'])
        assert {x['unit']:x['qtyM'] for x in bySpec['quantities']}=={'瓶':2000,'盒':3000}
        noWarehouse=ok('GET','/api/lab/materials/inventory/families?q='+urllib.parse.quote(famName)+f'&regionId={reg}&warehouse=REAGENT')
        assert not any(x.get('familyId')==family['id'] for x in noWarehouse['items'])
        familyDetails=ok('GET',f"/api/lab/materials/stock/batches?familyId={family['id']}&detail=1")['items'];assert {x['catalogId'] for x in familyDetails}==set(variants)
        assert sql('SELECT coalesce(sum(qty_m),0),coalesce(sum(amount_cents),0),count(*) FROM lab_stock')==familyBefore
        assert any(x['id']==family['id'] for x in ok('GET','/api/lab/materials/families',bearer=reviewToken)['items'])
        assert ok('GET',f"/api/lab/materials/catalog/{variants[0]}")['catalog']['familyId']==family['id']
        assert ok('POST','/api/lab/materials/families/membership',{'catalogId':variants[1],'expectedFamilyId':family['id'],'familyId':None,'reason':'核对拆分','requestIdempotencyKey':str(uuid.uuid4())})['familyId'] is None
        again=ok('GET','/api/lab/materials/inventory/families?q='+urllib.parse.quote(famName));assert next(x for x in again['items'] if x.get('familyId')==family['id'])['variantCount']==1
        assert ok('POST','/api/lab/materials/families/membership',{'catalogId':variants[1],'expectedFamilyId':None,'familyId':family['id'],'reason':'重新核对','requestIdempotencyKey':str(uuid.uuid4())})['familyId']==family['id']
        assert sql('SELECT coalesce(sum(qty_m),0),coalesce(sum(amount_cents),0),count(*) FROM lab_stock')==familyBefore
        assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
        print('PASS explicit family grouping, separate units, permissions, stale mapping and unchanged inventory ledger',flush=True)
        if os.environ.get('LABOS_COST_HISTORY_SMOKE')=='1':
            # Actual receipt, explicitly priced stock adjustments and a separately reversed receipt.
            def receivedFixture(batch,amount='20',catalogId=mid):
                draft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'成本重放'+batch,'items':[{**line,'catalogId':catalogId}],'requestIdempotencyKey':str(uuid.uuid4())})
                order=ok('POST',f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},bearer=keeperToken)
                item=order['items'][0]
                body={'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','amount':amount,'zeroAmountReason':'隔离零价验证' if amount=='0' else '', 'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':batch,'expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
                ok('POST',f"/api/lab/materials/requests/{order['id']}/receipts/confirm",body)
                result=ok('GET',f"/api/lab/materials/stock/batches?catalogId={catalogId}&regionId={reg}&warehouse=MAIN&batch={batch}&expiryDate=&detail=1")['items'];assert len(result)==1
                event=ok('GET',f"/api/lab/materials/receipts?requestId={order['id']}")['items'][0]
                return order['id'],result[0]['id'],event['id']
            _,adjustStock,_=receivedFixture('HISTORY-ADJUST')
            adjust={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-ADJUST','expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'inventory','reason':'隔离重放核对'}
            ok('POST','/api/lab/materials/stock/adjustments',{**adjust,'direction':'decrease','quantity':'1','amount':'4','requestIdempotencyKey':str(uuid.uuid4())})
            ok('POST','/api/lab/materials/stock/adjustments',{**adjust,'direction':'increase','quantity':'1','amount':'7','requestIdempotencyKey':str(uuid.uuid4())})
            reverseOrder,reverseStock,reverseEvent=receivedFixture('HISTORY-REVERSE')
            current=ok('GET',f'/api/lab/materials/requests/{reverseOrder}')
            ok('POST',f'/api/lab/materials/receipts/{reverseEvent}/reverse',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'隔离冲正','requestIdempotencyKey':str(uuid.uuid4())})
            # An explicitly priced return stays fixed even when it differs from proportional costing.
            _,manualReturnStock,_=receivedFixture('HISTORY-MANUALRETURN')
            manualIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-MANUALRETURN','expiryDate':'','stockId':manualReturnStock,'quantity':'1','purpose':'手工退库重放核对','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{manualIssue['id']}/dispatch",{'version':manualIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})
            historical_return(sql,manualIssue['id'],manualReturnStock,500,400)
            assert sql(f"SELECT return_cost_mode FROM lab_stock_adjustment WHERE issue_id={manualIssue['id']}")=='fixed'
            _,pendingStock,_=receivedFixture('HISTORY-PENDING')
            pendingIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PENDING','expiryDate':'','stockId':pendingStock,'quantity':'1','purpose':'成本重放借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            pendingIssued=ok('POST',f"/api/lab/materials/issues/{pendingIssue['id']}/dispatch",{'version':pendingIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{pendingIssue['id']}/return-borrow",{'version':pendingIssued['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())})
            _,raceStock,raceReceipt=receivedFixture('HISTORY-PRICE-RACE','0')
            _,priceReturnStock,priceReturnReceipt=receivedFixture('HISTORY-PRICE-RETURN-FIRST','0')
            priceReturnIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PRICE-RETURN-FIRST','expiryDate':'','stockId':priceReturnStock,'quantity':'1','purpose':'先补价再归还','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{priceReturnIssue['id']}/dispatch",{'version':priceReturnIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})
            _,returnPriceStock,returnPriceReceipt=receivedFixture('HISTORY-RETURN-PRICE-FIRST','0')
            returnPriceIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-RETURN-PRICE-FIRST','expiryDate':'','stockId':returnPriceStock,'quantity':'1','purpose':'先归还再补价','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{returnPriceIssue['id']}/dispatch",{'version':returnPriceIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})
            _,priorStock,priorReceipt=receivedFixture('HISTORY-PRICE-PRIOR-FIRST','0')
            priorIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PRICE-PRIOR-FIRST','expiryDate':'','stockId':priorStock,'quantity':'1','purpose':'先补价并发边界','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            _,firstStock,firstReceipt=receivedFixture('HISTORY-PRICE-DISPATCH-FIRST','0')
            firstIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PRICE-DISPATCH-FIRST','expiryDate':'','stockId':firstStock,'quantity':'1','purpose':'先发放并发边界','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            _,flowStock,flowReceipt=receivedFixture('HISTORY-PRICE-ISSUE-RACE','0')
            flowIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PRICE-ISSUE-RACE','expiryDate':'','stockId':flowStock,'quantity':'1','purpose':'补价发放并发核对','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            _,undoStock,undoReceipt=receivedFixture('HISTORY-EFFECTIVE-UNDO','0')
            _,unitPriceStock,unitPriceReceipt=receivedFixture('HISTORY-UNIT-PRICE','0',tool)
            unitPriceRows=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&regionId={reg}&warehouse=MAIN&batch=HISTORY-UNIT-PRICE&expiryDate=')['items'];assert len(unitPriceRows)==2
            _,traceStock,traceReceipt=receivedFixture('HISTORY-PENDING-TRACE','0')
            _,traceStock2,traceReceipt2=receivedFixture('HISTORY-PENDING-TRACE','0');assert traceStock2==traceStock
            traceIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PENDING-TRACE','expiryDate':'','stockId':traceStock,'quantity':'1','purpose':'隔离价格重放借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            traceIssued=ok('POST',f"/api/lab/materials/issues/{traceIssue['id']}/dispatch",{'version':traceIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{traceIssue['id']}/return-borrow",{'version':traceIssued['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())})
            baselineDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'异常历史待补基线','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            baselineOrder=ok('POST',f"/api/lab/materials/requests/{baselineDraft['id']}/submit",{'requestVersion':baselineDraft['version']},bearer=keeperToken);baselineLine=baselineOrder['items'][0]
            baselineBody={'version':baselineOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':baselineLine['id'],'itemVersion':baselineLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'INCIDENT-UNPRICED','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
            ok('POST',f"/api/lab/materials/requests/{baselineOrder['id']}/receipts/confirm",baselineBody,bearer=receiptToken)
            baselineStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-UNPRICED&detail=1')['items'][0]['id']
            baselineLoan=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-UNPRICED','expiryDate':'','stockId':baselineStock,'quantity':'2','purpose':'待补基线借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            baselineLoan=ok('POST',f"/api/lab/materials/issues/{baselineLoan['id']}/dispatch",{'version':baselineLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
            baselineLoan=ok('POST',f"/api/lab/materials/issues/{baselineLoan['id']}/return-borrow",{'version':baselineLoan['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert baselineLoan['borrowedQtyM']==1000 and baselineLoan['amountPending']
            _,incidentUnitStock,_=receivedFixture('INCIDENT-UNIT','20',tool)
            incidentUnits=ok('GET',f'/api/lab/materials/stock/units?catalogId={tool}&batch=INCIDENT-UNIT')['items'];assert len(incidentUnits)==2
            incidentUnitLoan=ok('POST','/api/lab/materials/issues',{'catalogId':tool,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-UNIT','expiryDate':'','stockId':incidentUnitStock,'quantity':'2','purpose':'逐件异常隔离','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            incidentUnitLoan=ok('POST',f"/api/lab/materials/issues/{incidentUnitLoan['id']}/dispatch",{'version':incidentUnitLoan['version'],'unitCodes':[x['code'] for x in incidentUnits],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
            _,stockIncidentUnit,_=receivedFixture('INCIDENT-STOCK-UNIT','20',tool)
            fixedLegacyDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'历史固定退库纠偏隔离','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
            fixedLegacyOrder=ok('POST',f"/api/lab/materials/requests/{fixedLegacyDraft['id']}/submit",{'requestVersion':fixedLegacyDraft['version']},bearer=keeperToken);fixedLegacyLine=fixedLegacyOrder['items'][0]
            fixedLegacyBody={'version':fixedLegacyOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':fixedLegacyLine['id'],'itemVersion':fixedLegacyLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'FIXED-RETURN-LEGACY','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
            ok('POST',f"/api/lab/materials/requests/{fixedLegacyOrder['id']}/receipts/confirm",fixedLegacyBody,bearer=receiptToken)
            fixedLegacyStock=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=FIXED-RETURN-LEGACY&detail=1')['items'][0]['id'];fixedLegacyReceipt=ok('GET',f"/api/lab/materials/receipts?requestId={fixedLegacyOrder['id']}")['items'][0]['id']
            fixedLegacyIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'FIXED-RETURN-LEGACY','expiryDate':'','stockId':fixedLegacyStock,'quantity':'1','purpose':'历史固定退库模拟','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            ok('POST',f"/api/lab/materials/issues/{fixedLegacyIssue['id']}/dispatch",{'version':fixedLegacyIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
            sql(f"DO $$ DECLARE a bigint; m bigint; BEGIN INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode) VALUES({fixedLegacyStock},'return','increase',1000,0,{fixedLegacyIssue['id']},'历史固定零额退库',CURRENT_DATE,'旧版隔离样例',1,'fixed') RETURNING id INTO a; UPDATE lab_stock SET qty_m=qty_m+1000,version=version+1 WHERE id={fixedLegacyStock}; INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,1000,0,'adjustment:'||a,1,location FROM lab_stock WHERE id={fixedLegacyStock} RETURNING id INTO m; UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a; END $$;")
            fixedLegacyAdjustment=int(sql(f"SELECT id FROM lab_stock_adjustment WHERE issue_id={fixedLegacyIssue['id']} AND kind='return'"))
            fixedPrice=ok('GET',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price',bearer=receiptToken)
            fixedReturns=ok('GET',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/returns',bearer=receiptToken)
            assert len(fixedReturns['items'])==1 and fixedReturns['items'][0]['adjustmentId']==fixedLegacyAdjustment and fixedReturns['items'][0]['amountCents']==0
            previewBody={'stockId':fixedLegacyStock,'stockVersion':fixedPrice['stockVersion'],'priceVersion':fixedPrice['priceVersion'],'amount':'20','returnOverrides':[{'adjustmentId':fixedLegacyAdjustment,'amount':'10'}]}
            impact=ok('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/preview',previewBody,bearer=receiptToken)
            assert impact['stockChangeCents']==2000 and impact['returnChanges']==1 and impact['returnOverrides'][0]['previousCents']==0 and impact['returnOverrides'][0]['correctedCents']==1000
            status,_=call('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/preview',{**previewBody,'returnOverrides':[]},bearer=receiptToken);assert status in (400,409)
            status,_=call('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/preview',{**previewBody,'returnOverrides':previewBody['returnOverrides']*2},bearer=receiptToken);assert status==400
            status,_=call('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/preview',{**previewBody,'stockVersion':fixedPrice['stockVersion']+1},bearer=receiptToken);assert status==409
            status,_=call('GET',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price/returns',bearer=noRoleToken);assert status==403
            status,_=call('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price',{**previewBody,'reason':'隔离核对','requestIdempotencyKey':str(uuid.uuid4())},bearer=noRoleToken);assert status==403
            assert sql(f'SELECT count(*) FROM lab_cost_return_override WHERE stock_id={fixedLegacyStock}')=='0'
            print('PASS manager fixed-return candidates and read-only preview, rejected invalid input, stale version and unauthorized access',flush=True)
            _,guestIncidentStock,_=receivedFixture('INCIDENT-GUEST','20')
            guestIncidentLabel=ok('POST','/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':guestIncidentStock,'allowGuest':True},bearer=receiptToken)['code'];guestIncidentClaim=str(uuid.uuid4())
            publicOk(f'/api/lab/public-borrow/items/stock/{guestIncidentLabel}/requests',{'claim':guestIncidentClaim,'borrowerName':'异常隔离游客','contact':'隔离部门','purpose':'异常测试','quantity':'2','expectedReturnDate':due})
            guestIncident=next(x for x in ok('GET','/api/lab/materials/guest-borrows',bearer=receiptToken)['items'] if x['borrowerName']=='异常隔离游客')
            guestIncident=ok('POST',f"/api/lab/materials/guest-borrows/{guestIncident['id']}/approve",{'version':guestIncident['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
            publicOk('/api/lab/public-borrow/return',{'claim':guestIncidentClaim,'quantity':'2'})
            _,incidentRaceStock,_=receivedFixture('INCIDENT-RACE','20')
            incidentRace=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-RACE','expiryDate':'','stockId':incidentRaceStock,'quantity':'1','purpose':'异常并发隔离','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            incidentRace=ok('POST',f"/api/lab/materials/issues/{incidentRace['id']}/dispatch",{'version':incidentRace['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
            _,foundRaceStock,_=receivedFixture('INCIDENT-FOUND-RACE','20')
            foundRaceRow=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-FOUND-RACE&detail=1')['items'][0]
            foundRace=ok('POST','/api/lab/materials/incidents/stock/report',{'stockId':foundRaceStock,'stockVersion':foundRaceRow['version'],'kind':'loss','quantity':'1','reason':'找回并发隔离','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
            secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))
            env=os.environ.copy();env.update({'LABOS_COST_REPLAY_ISOLATED':'1','LABOS_COST_REPLAY_JDBC':f'jdbc:postgresql://127.0.0.1:{db}/labos',
                'LABOS_COST_REPLAY_OWNER_PASSWORD':secret['OwnerPassword'],'LABOS_EFFECTIVE_UNDO_STOCK_ID':str(undoStock),'LABOS_EFFECTIVE_UNDO_RECEIPT_ID':str(undoReceipt),'LABOS_EFFECTIVE_UNIT_STOCK_ID':str(unitPriceStock),'LABOS_EFFECTIVE_UNIT_RECEIPT_ID':str(unitPriceReceipt),'LABOS_EFFECTIVE_UNIT_ID':str(unitPriceRows[0]['id']),'LABOS_EFFECTIVE_UNIT_CODE':unitPriceRows[0]['code'],'LABOS_PRICE_FLOW_BASE':base,'LABOS_PRICE_FLOW_TOKEN':token,'LABOS_PRICE_RETURN_FIRST_STOCK_ID':str(priceReturnStock),'LABOS_PRICE_RETURN_FIRST_RECEIPT_ID':str(priceReturnReceipt),'LABOS_PRICE_RETURN_FIRST_ISSUE_ID':str(priceReturnIssue['id']),'LABOS_RETURN_PRICE_FIRST_STOCK_ID':str(returnPriceStock),'LABOS_RETURN_PRICE_FIRST_RECEIPT_ID':str(returnPriceReceipt),'LABOS_RETURN_PRICE_FIRST_ISSUE_ID':str(returnPriceIssue['id']),'LABOS_PRICE_PRIOR_STOCK_ID':str(priorStock),'LABOS_PRICE_PRIOR_RECEIPT_ID':str(priorReceipt),'LABOS_PRICE_PRIOR_ISSUE_ID':str(priorIssue['id']),'LABOS_PRICE_FIRST_STOCK_ID':str(firstStock),'LABOS_PRICE_FIRST_RECEIPT_ID':str(firstReceipt),'LABOS_PRICE_FIRST_ISSUE_ID':str(firstIssue['id']),'LABOS_PRICE_FLOW_STOCK_ID':str(flowStock),'LABOS_PRICE_FLOW_RECEIPT_ID':str(flowReceipt),'LABOS_PRICE_FLOW_ISSUE_ID':str(flowIssue['id']),'LABOS_PRICE_RACE_STOCK_ID':str(raceStock),'LABOS_PRICE_RACE_RECEIPT_ID':str(raceReceipt),'LABOS_PENDING_TRACE_STOCK_ID':str(traceStock),'LABOS_PENDING_TRACE_RECEIPT_ID':str(traceReceipt),'LABOS_PENDING_TRACE_OTHER_RECEIPT_ID':str(traceReceipt2),'LABOS_PENDING_TRACE_ISSUE_ID':str(traceIssue['id']),
                'LABOS_FIXED_RETURN_STOCK_ID':str(fixedLegacyStock),'LABOS_FIXED_RETURN_RECEIPT_ID':str(fixedLegacyReceipt),'LABOS_FIXED_RETURN_ADJUSTMENT_ID':str(fixedLegacyAdjustment),'LABOS_FOUND_RACE_ISSUE':str(foundRace['issueId']),'LABOS_FOUND_RACE_EVENT':str(foundRace['eventId']),'LABOS_INCIDENT_RACE_ISSUE':str(incidentRace['id']),'LABOS_GUEST_INCIDENT_ISSUE':str(guestIncident['issueId']),'LABOS_GUEST_INCIDENT_CLAIM':guestIncidentClaim,'LABOS_STOCK_INCIDENT_IDS':str(stockIncidentUnit)+','+str(baselineStock),'LABOS_INCIDENT_BASELINE_IDS':str(oldBorrow['id'])+','+str(toolReq['id'])+','+str(baselineLoan['id'])+','+str(incidentUnitLoan['id']),'LABOS_COST_REPLAY_PASSWORD':secret['DbPassword'],'LABOS_COST_REPLAY_PREVIEW_STOCK_ID':str(pendingStock),'LABOS_COST_REPLAY_FIXED_STOCK_ID':str(manualReturnStock),'LABOS_COST_REPLAY_IDS':','.join(str(x) for x in [sourceA['id'],sourceB['id'],toolStock,adjustStock,reverseStock,pendingStock,manualReturnStock])})
            result=subprocess.run(['mvn.cmd','-B','-ntp','-f',str(pathlib.Path(__file__).resolve().parents[2]/'backend/pom.xml'),'-pl','ruoyi-admin','-am','-Dtest=FixedReturnHistoryIntegrationTest,BorrowFoundRaceIntegrationTest,BorrowIncidentRaceIntegrationTest,BorrowGuestIncidentIntegrationTest,BorrowStockIncidentIntegrationTest,BorrowIncidentBaselineIntegrationTest,MaterialCostHistoryIntegrationTest,MaterialPendingLedgerIntegrationTest,MaterialPriceRaceIntegrationTest,MaterialPriceIssueRaceIntegrationTest,MaterialPriceIssueFirstIntegrationTest,MaterialPriceFirstIntegrationTest,MaterialPriceReturnOrderIntegrationTest','-Dsurefire.failIfNoSpecifiedTests=false','test'],
                env=env,cwd=pathlib.Path(__file__).resolve().parents[3],capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=180,creationflags=subprocess.CREATE_NO_WINDOW)
            assert result.returncode==0,(result.stdout[-6000:],result.stderr[-2000:])
            assert 'Tests run: 14, Failures: 0, Errors: 0, Skipped: 0' in result.stdout,result.stdout[-4000:]
            flowMarkers=[line.strip() for line in result.stdout.splitlines() if 'PRICE_FLOW:' in line or 'PRICE_RETURN:' in line];assert flowMarkers,result.stdout[-4000:]
            assert 'Running com.ruoyi.lab.service.BorrowIncidentBaselineIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated borrow incident report, repair, writeoff, pending repricing and exact-unit validation roll back safely',flush=True)
            assert 'Running com.ruoyi.lab.service.BorrowStockIncidentIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated stock incident loss and pending repair preserve quantity, unit identity and repriced cost',flush=True)
            assert 'Running com.ruoyi.lab.service.BorrowGuestIncidentIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated guest incidents clamp requests, preserve normal return, repair and writeoff status',flush=True)
            assert 'Running com.ruoyi.lab.service.BorrowIncidentRaceIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated concurrent return versus loss serializes and only one outcome commits',flush=True)
            assert 'Running com.ruoyi.lab.service.BorrowFoundRaceIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated concurrent found requests post exactly one recovery movement',flush=True)
            assert 'Running com.ruoyi.lab.service.FixedReturnHistoryIntegrationTest' in result.stdout,result.stdout[-4000:]
            print('PASS isolated fixed-return correction history validates price, movement deltas and tamper rollback',flush=True)
            print(' '.join(flowMarkers),flush=True)
            print('PASS isolated history replay, transactional price corrections, price/dispatch concurrency, idempotency and rollback; explicit manual return stays fixed',flush=True)
            if os.environ.get('LABOS_FIXED_RETURN_UI_SMOKE')=='1':
                envUi=os.environ.copy();envUi.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':receiptToken,'LABOS_FIXED_RECEIPT':str(fixedLegacyReceipt),'LABOS_FIXED_ADJUSTMENT':str(fixedLegacyAdjustment),'LABOS_FIXED_OPEN':'1'})
                ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-fixed-return-preview-ui.cjs'))],env=envUi,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
                assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
            else:
                fixedPost={**previewBody,'reason':'隔离核对','requestIdempotencyKey':str(uuid.uuid4())}
                assert ok('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price',fixedPost,bearer=receiptToken)['amountCents']==2000
                assert ok('POST',f'/api/lab/materials/receipts/{fixedLegacyReceipt}/price',fixedPost,bearer=receiptToken)['amountCents']==2000
            assert sql(f'SELECT count(*) FROM lab_cost_return_override WHERE stock_id={fixedLegacyStock}')=='1'
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fixedLegacyStock}")=='2000:2000'
            assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
            print('PASS explicit fixed-return correction posts once and valid ledger remains backupable',flush=True)
            if os.environ.get('LABOS_PENDING_REVERSED_SMOKE')=='1':
                _,revStock,_=receivedFixture('PENDING-REVERSED-KNOWN','20')
                revDraft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'待补后冲正范围','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
                revOrder=ok('POST',f"/api/lab/materials/requests/{revDraft['id']}/submit",{'requestVersion':revDraft['version']},bearer=keeperToken);revLine=revOrder['items'][0]
                revBody={'version':revOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':revLine['id'],'itemVersion':revLine['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-REVERSED-KNOWN','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
                ok('POST',f"/api/lab/materials/requests/{revOrder['id']}/receipts/confirm",revBody,bearer=receiptToken)
                revReceipt=ok('GET',f"/api/lab/materials/receipts?requestId={revOrder['id']}")['items'][0]['id']
                before=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-REVERSED-KNOWN&detail=1')['items'][0];assert before['id']==revStock and before['amountPending']
                current=ok('GET',f"/api/lab/materials/requests/{revOrder['id']}");ok('POST',f'/api/lab/materials/receipts/{revReceipt}/reverse',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'隔离待补冲正','requestIdempotencyKey':str(uuid.uuid4())})
                after=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-REVERSED-KNOWN&detail=1')['items'][0]
                assert after['qtyM']==2000 and not after['amountPending'] and after['amountCents']==2000,after
                reversedMove=int(sql(f"SELECT m.id FROM lab_receipt r JOIN lab_movement m ON m.stock_id=r.stock_id AND m.source=concat(r.type,':',r.id) WHERE r.original_id={revReceipt}"))
                try:
                    sql(f'UPDATE lab_movement SET amount_cents=-1 WHERE id={reversedMove}')
                    uncertain=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-REVERSED-KNOWN&detail=1')['items'][0]
                    assert uncertain['amountPending'] and 'amountCents' not in uncertain,uncertain
                finally:sql(f'UPDATE lab_movement SET amount_cents=0 WHERE id={reversedMove}')
                assert sql("SELECT count(*) FROM pg_indexes WHERE schemaname=current_schema() AND indexname='lab_movement_stock_source_id'")=='1'
                pr=ok('GET',f'/api/lab/materials/receipts/{revReceipt}/price',bearer=receiptToken);assert pr['state']=='pending' and not pr['stockAmountPending']
                historical=ok('GET',f"/api/lab/materials/receipts?requestId={revOrder['id']}")['items'];assert len(historical)==2 and all(item['amountPending'] and 'amountCents' not in item for item in historical)
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                revIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-REVERSED-KNOWN','expiryDate':'','stockId':revStock,'quantity':'1','purpose':'冲正后发放','requestIdempotencyKey':str(uuid.uuid4())})['issue']
                revIssue=ok('POST',f"/api/lab/materials/issues/{revIssue['id']}/dispatch",{'version':revIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue']
                assert not revIssue['amountPending'] and revIssue['amountCents']==1000,revIssue
                revAdjustment={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-REVERSED-KNOWN','expiryDate':'','manufacturer':'','date':'2026-11-20'}
                ok('POST',f"/api/lab/materials/issues/{revIssue['id']}/return",{'version':revIssue['version'],'stockId':revStock,'stockVersion':revIssue['returnLots'][0]['stockVersion'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
                ok('POST','/api/lab/materials/stock/adjustments',{**revAdjustment,'adjustKind':'inventory','direction':'decrease','quantity':'1.5','amount':'15','reason':'冲正后核对清零','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
                currentPrice=ok('GET',f'/api/lab/materials/receipts/{revReceipt}/price',bearer=receiptToken)
                ok('POST',f'/api/lab/materials/receipts/{revReceipt}/price',{'stockId':revStock,'stockVersion':currentPrice['stockVersion'],'priceVersion':currentPrice['priceVersion'],'amount':'30','reason':'冲正后补充历史金额','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
                assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={revStock}")=='0:0'
                revIssue=ok('GET',f"/api/lab/materials/issues/{revIssue['id']}")['issue'];assert not revIssue['amountPending'] and revIssue['amountCents']==1000
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                print('PASS fully reversed pending receipt leaves later stock and issue amounts known; later pricing is neutral',flush=True)
                _,withdrawStock,_=receivedFixture('PENDING-WITHDRAW','20')
                def createWithdrawPending():
                    draft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'待补撤销影响','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
                    order=ok('POST',f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},bearer=keeperToken);item=order['items'][0]
                    body={'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-WITHDRAW','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
                    ok('POST',f"/api/lab/materials/requests/{order['id']}/receipts/confirm",body,bearer=receiptToken)
                    return order['id'],ok('GET',f"/api/lab/materials/receipts?requestId={order['id']}")['items'][0]['id']
                withdrawalOrder,withdrawalReceipt=createWithdrawPending();current=ok('GET',f'/api/lab/materials/requests/{withdrawalOrder}')
                ok('POST',f'/api/lab/materials/receipts/{withdrawalReceipt}/withdraw',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'隔离撤销','requestIdempotencyKey':str(uuid.uuid4())})
                row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-WITHDRAW&detail=1')['items'][0];assert not row['amountPending'] and row['amountCents']==2000
                _,otherPendingReceipt=createWithdrawPending();row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-WITHDRAW&detail=1')['items'][0];assert row['amountPending'] and 'amountCents' not in row
                assert ok('GET',f'/api/lab/materials/receipts/{withdrawalReceipt}/price',bearer=receiptToken)['stockAmountPending']
                issue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-WITHDRAW','expiryDate':'','stockId':withdrawStock,'quantity':'1','purpose':'另有待补来源','requestIdempotencyKey':str(uuid.uuid4())})['issue']
                issue=ok('POST',f"/api/lab/materials/issues/{issue['id']}/dispatch",{'version':issue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert issue['amountPending'] and 'amountCents' not in issue
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                print('PASS withdrawn unknown source is neutral but another live pending source still hides stock and issue amounts',flush=True)
                _,multiStock,_=receivedFixture('PENDING-MULTI-UNDO','20')
                def multiPending(batch='PENDING-MULTI-UNDO'):
                    draft=ok('POST','/api/lab/materials/requests/batch-draft',{'title':'同批多笔待补冲正','items':[line],'requestIdempotencyKey':str(uuid.uuid4())})
                    order=ok('POST',f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},bearer=keeperToken);item=order['items'][0]
                    body={'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':batch,'expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
                    ok('POST',f"/api/lab/materials/requests/{order['id']}/receipts/confirm",body,bearer=receiptToken)
                    return order['id'],ok('GET',f"/api/lab/materials/receipts?requestId={order['id']}")['items'][0]['id']
                firstOrder,firstReceipt=multiPending();secondOrder,secondReceipt=multiPending()
                for orderId,receiptId in [(firstOrder,firstReceipt),(secondOrder,secondReceipt)]:
                    current=ok('GET',f'/api/lab/materials/requests/{orderId}')
                    ok('POST',f'/api/lab/materials/receipts/{receiptId}/reverse',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'多笔待补分别冲正','requestIdempotencyKey':str(uuid.uuid4())})
                row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-MULTI-UNDO&detail=1')['items'][0];assert not row['amountPending'] and row['amountCents']==2000 and row['qtyM']==2000,row
                firstUndoMove=int(sql(f"SELECT m.id FROM lab_receipt r JOIN lab_movement m ON m.stock_id=r.stock_id AND m.source=concat(r.type,':',r.id) WHERE r.original_id={firstReceipt}"))
                try:
                    sql(f'UPDATE lab_movement SET amount_cents=-1 WHERE id={firstUndoMove}')
                    uncertain=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-MULTI-UNDO&detail=1')['items'][0];assert uncertain['amountPending'] and 'amountCents' not in uncertain
                finally:sql(f'UPDATE lab_movement SET amount_cents=0 WHERE id={firstUndoMove}')
                multiIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-MULTI-UNDO','expiryDate':'','stockId':multiStock,'quantity':'1','purpose':'多笔冲正后发放','requestIdempotencyKey':str(uuid.uuid4())})['issue']
                multiIssue=ok('POST',f"/api/lab/materials/issues/{multiIssue['id']}/dispatch",{'version':multiIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert not multiIssue['amountPending'] and multiIssue['amountCents']==1000,multiIssue
                for receiptId,amount in [(firstReceipt,'30'),(secondReceipt,'40')]:
                    price=ok('GET',f'/api/lab/materials/receipts/{receiptId}/price',bearer=receiptToken);assert not price['stockAmountPending']
                    ok('POST',f'/api/lab/materials/receipts/{receiptId}/price',{'stockId':multiStock,'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':amount,'reason':'冲正来源核对','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
                    stockRow=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-MULTI-UNDO&detail=1')['items'][0];assert not stockRow['amountPending'] and stockRow['amountCents']==1000
                assert ok('GET',f"/api/lab/materials/issues/{multiIssue['id']}")['issue']['amountCents']==1000
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                print('PASS multiple pending receipts reverse independently and later pricing does not taint known stock or issue',flush=True)
                # A separately confirmed receipt is also a neutral reversal, even when it was pending originally.
                _,confirmedStock,_=receivedFixture('PENDING-CONFIRMED-UNDO','20')
                confirmedOrder,confirmedReceipt=multiPending('PENDING-CONFIRMED-UNDO');liveOrder,liveReceipt=multiPending('PENDING-CONFIRMED-UNDO')
                price=ok('GET',f'/api/lab/materials/receipts/{confirmedReceipt}/price',bearer=receiptToken)
                ok('POST',f'/api/lab/materials/receipts/{confirmedReceipt}/price',{'stockId':confirmedStock,'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'30','reason':'其他待补同时存在','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
                for orderId,receiptId in [(confirmedOrder,confirmedReceipt),(liveOrder,liveReceipt)]:
                    current=ok('GET',f'/api/lab/materials/requests/{orderId}')
                    ok('POST',f'/api/lab/materials/receipts/{receiptId}/reverse',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'已确认与待补分别冲正','requestIdempotencyKey':str(uuid.uuid4())})
                row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-CONFIRMED-UNDO&detail=1')['items'][0]
                assert row['qtyM']==2000 and not row['amountPending'] and row['amountCents']==2000,row
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                print('PASS confirmed receipt reversal does not obstruct neutral reversal of another pending receipt',flush=True)
                _,raceUndoStock,_=receivedFixture('PENDING-RACE-UNDO','20')
                raceOrderA,raceReceiptA=multiPending('PENDING-RACE-UNDO');raceOrderB,raceReceiptB=multiPending('PENDING-RACE-UNDO')
                raceOrders=[(orderId,receiptId,ok('GET',f'/api/lab/materials/requests/{orderId}')) for orderId,receiptId in [(raceOrderA,raceReceiptA),(raceOrderB,raceReceiptB)]]
                def reversePending(entry):
                    orderId,receiptId,current=entry
                    status,raw=call('POST',f'/api/lab/materials/receipts/{receiptId}/reverse',{'requestVersion':current['version'],'version':current['items'][0]['version'],'reason':'并发待补冲正','requestIdempotencyKey':str(uuid.uuid4())})
                    return status,json.loads(raw)
                from concurrent.futures import ThreadPoolExecutor
                with ThreadPoolExecutor(max_workers=2) as executor:raceResults=list(executor.map(reversePending,raceOrders))
                assert all(status==200 and result.get('code')==200 for status,result in raceResults),raceResults
                row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-RACE-UNDO&detail=1')['items'][0]
                assert row['id']==raceUndoStock and row['qtyM']==2000 and not row['amountPending'] and row['amountCents']==2000,row
                assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
                print('PASS concurrent independent pending receipt reversals serialize and leave one correct stock ledger',flush=True)
            # A temporary pending marker must never appear as a confirmed zero in API, reports or UI.
            uiOrder,uiStock,uiReceipt=receivedFixture('HISTORY-PENDING-UI','0')
            sql(f"INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES({uiReceipt},{uiStock},'pending')")
            try:
                uiIssue=ok('POST','/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'HISTORY-PENDING-UI','expiryDate':'','stockId':uiStock,'quantity':'1','purpose':'屏幕待补核对','requestIdempotencyKey':str(uuid.uuid4())})['issue']
                issued=ok('POST',f"/api/lab/materials/issues/{uiIssue['id']}/dispatch",{'version':uiIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())})['issue']
                assert issued['amountPending'] and 'amountCents' not in issued
                uiRow=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=HISTORY-PENDING-UI&detail=1')['items'][0]
                assert uiRow['amountPending'] and 'amountCents' not in uiRow
                noAmount=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mid}&batch=HISTORY-PENDING-UI&detail=1',bearer=financeToken)['items'][0]
                assert 'amountPending' not in noAmount and 'amountCents' not in noAmount
                receiptRow=ok('GET',f'/api/lab/materials/receipts?requestId={uiOrder}')['items'][0]
                assert receiptRow['amountPending'] and 'amountCents' not in receiptRow
                pendingBook=book('/api/lab/materials/export.xlsx?type=stock&batch=HISTORY-PENDING-UI')
                assert pendingBook['批次库存'].cell(2,pendingBook['批次库存'].max_column).value=='待补'
                assert pendingBook['库存导入明细'].max_row==1
                issueBook=book('/api/lab/materials/export.xlsx?type=issues&q='+__import__('urllib.parse',fromlist=['quote']).quote('屏幕待补核对'))
                issueRows=list(issueBook['领用记录'].iter_rows(values_only=True));assert issueRows[1][issueRows[0].index('发放金额（元）')]=='待补'
                requestBook=book('/api/lab/materials/export.xlsx?type=requests&requestId='+str(uiOrder))
                requestRows=list(requestBook['验收流水'].iter_rows(values_only=True));assert requestRows[1][requestRows[0].index('合格总金额（元）')]=='待补'
                if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
                    envUi=os.environ.copy();envUi.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token,'LABOS_PENDING_UI_CATALOG':str(mid),'LABOS_PENDING_UI_REGION':str(reg),'LABOS_PENDING_UI_ORDER':str(uiOrder),'LABOS_PENDING_UI_ISSUE':str(uiIssue['id']),'LABOS_PENDING_UI_SCREENSHOT':str(root/'pending-amount.png')})
                    ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-pending-display.cjs'))],env=envUi,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
                    assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
            finally:sql(f"DELETE FROM lab_receipt_price WHERE receipt_id={uiReceipt}")
            print('PASS pending prices hidden from unauthorized users and shown explicitly in API/reports',flush=True)
            # Verify explicit pending/zero state and price-ledger backup replay in this disposable DB.
            _,schemaStock,schemaReceipt=receivedFixture('HISTORY-PRICE','0')
            schemaMove=int(sql(f"SELECT id FROM lab_movement WHERE source='receipt:{schemaReceipt}' AND stock_id={schemaStock}"))
            sql(f"INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES({schemaReceipt},{schemaStock},'pending')")
            pendingBackup=ok('GET','/api/lab/materials/backup');assert any(x['receipt_id']==schemaReceipt and x['state']=='pending' for x in pendingBackup['data']['lab_receipt_price'])
            status,raw=call('POST','/api/lab/materials/backup/preflight',pendingBackup);assert status==409 and '空' in json.loads(raw).get('msg',''),(status,json.loads(raw).get('msg'))
            assert sql(f"SELECT state||':'||coalesce(amount_cents::text,'NULL') FROM lab_receipt_price WHERE receipt_id={schemaReceipt}")=='pending:NULL'
            sql(f"DO $$ BEGIN BEGIN UPDATE lab_receipt_price SET amount_cents=0 WHERE receipt_id={schemaReceipt}; RAISE EXCEPTION 'pending zero accepted'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
            sql(f"UPDATE lab_receipt_price SET state='confirmed',amount_cents=0,version=2,actor_id=1 WHERE receipt_id={schemaReceipt}")
            event=int(sql(f"INSERT INTO lab_cost_repricing(receipt_id,stock_id,version,previous_cents,amount_cents,reason,actor_id,through_movement_id) VALUES({schemaReceipt},{schemaStock},2,NULL,0,'隔离约束验证',1,{schemaMove}) RETURNING id"))
            assert sql(f"SELECT state||':'||amount_cents::text FROM lab_receipt_price WHERE receipt_id={schemaReceipt}")=='confirmed:0'
            zeroBackup=ok('GET','/api/lab/materials/backup');assert any(x['receipt_id']==schemaReceipt and x['state']=='confirmed' and x['amount_cents']==0 for x in zeroBackup['data']['lab_receipt_price'])
            # Re-running the future-boundary migration over nonempty old-format events must stop at its guard and preserve rows.
            migrationEnv=os.environ.copy();migrationEnv['PGPASSWORD']=secret['OwnerPassword'];migrationEnv['PGCLIENTENCODING']='UTF8'
            guard=subprocess.run([str(app/'runtime/postgresql/bin/psql.exe'),'-w','-X','-q','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',str(db),'-U','labos_owner','-d','labos'],
                input=(app/'sql/053-repricing-cutoff.sql').read_bytes(),env=migrationEnv,capture_output=True,timeout=30,creationflags=subprocess.CREATE_NO_WINDOW)
            assert guard.returncode!=0 and '补价事件缺少流水边界' in guard.stderr.decode('utf-8','replace'),guard.stderr.decode('utf-8','replace')
            assert sql(f"SELECT count(*) FROM lab_cost_repricing WHERE id={event}")=='1'
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_cost_repricing(receipt_id,stock_id,version,previous_cents,amount_cents,reason,actor_id,through_movement_id) VALUES({schemaReceipt},{schemaStock},3,NULL,1,'missing previous',1,{schemaMove}); RAISE EXCEPTION 'missing prior price accepted'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_cost_repricing(receipt_id,stock_id,version,amount_cents,reason,actor_id,through_movement_id) VALUES({schemaReceipt},{schemaStock},2,1,'duplicate',1,{schemaMove}); RAISE EXCEPTION 'duplicate accepted'; EXCEPTION WHEN unique_violation THEN NULL; END; END $$;")
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_cost_correction(repricing_id,stock_id,movement_id,delta_cents) VALUES({event},{schemaStock},{schemaMove},0); RAISE EXCEPTION 'zero correction accepted'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
            otherMove=int(sql(f"SELECT id FROM lab_movement WHERE stock_id={sourceA['id']} ORDER BY id LIMIT 1"))
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_cost_correction(repricing_id,stock_id,movement_id,delta_cents) VALUES({event},{schemaStock},{otherMove},1); RAISE EXCEPTION 'cross-stock accepted'; EXCEPTION WHEN foreign_key_violation THEN NULL; END; END $$;")
            sql(f"BEGIN; INSERT INTO lab_cost_correction(repricing_id,stock_id,movement_id,delta_cents) VALUES({event},{schemaStock},{schemaMove},1); UPDATE lab_stock SET amount_cents=amount_cents+1 WHERE id={schemaStock}; COMMIT;")
            sql(f"DO $$ BEGIN BEGIN INSERT INTO lab_cost_correction(repricing_id,stock_id,movement_id,delta_cents) VALUES({event},{schemaStock},{schemaMove},2); RAISE EXCEPTION 'duplicate correction accepted'; EXCEPTION WHEN unique_violation THEN NULL; END; END $$;")
            status,raw=call('GET','/api/lab/materials/backup');assert status>=400 and '补价' in json.loads(raw).get('msg','')
            sql(f"BEGIN; DELETE FROM lab_cost_correction WHERE repricing_id={event}; DELETE FROM lab_cost_repricing WHERE id={event}; DELETE FROM lab_receipt_price WHERE receipt_id={schemaReceipt}; UPDATE lab_stock SET amount_cents=amount_cents-1 WHERE id={schemaStock}; COMMIT;")
            assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
            print('PASS pricing ledger pending versus confirmed-zero, duplicate/cross-stock guards, valid backup and corrupt-ledger rejection',flush=True)
        if os.environ.get('LABOS_QUICK_OPENING_SMOKE')=='1':
            ok('POST','/api/lab/materials/stock/opening/close',{'reason':'隔离期初关闭'},bearer=receiptToken)
            status,_=call('POST','/api/lab/materials/openings/quick',{**existing,'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert status==400
            supplement={**existing,'reason':'盘点补录','requestIdempotencyKey':str(uuid.uuid4())}
            added=ok('POST','/api/lab/materials/openings/quick',supplement,bearer=receiptToken);assert added['kind']=='supplement'
            assert ok('POST','/api/lab/materials/openings/quick',supplement,bearer=receiptToken)==added
            assert sql(f"SELECT kind||':'||reason FROM lab_opening WHERE id={added['openingId']}")=='supplement:盘点补录'
            replay=ok('POST','/api/lab/materials/openings/quick',quick,bearer=receiptToken);assert replay['openingId']==quickSaved['openingId']
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={quickSaved['stockId']}")=='4000:2234'
            print('PASS closed opening records audited quick supplement once and permits safe replay',flush=True)
            quickUnknown={**supplement,'batch':'OPENING-PENDING','quantity':'2','amountPending':True,'requestIdempotencyKey':str(uuid.uuid4())};quickUnknown.pop('amount')
            unknown=ok('POST','/api/lab/materials/openings/quick',quickUnknown,bearer=receiptToken)
            assert unknown['amountPending'] and unknown['kind']=='supplement' and ok('POST','/api/lab/materials/openings/quick',quickUnknown,bearer=receiptToken)==unknown
            openingPricePath=f"/api/lab/materials/opening-items/{unknown['itemId']}/price"
            detailPath=f"/api/lab/materials/openings/{unknown['openingId']}"
            details=ok('GET',detailPath,bearer=receiptToken)['items'][0];assert details['amountPending'] and details.get('amountCents') is None
            amountRow=ok('GET',f"/api/lab/materials/stock/batches?catalogId={unknown['catalogId']}&batch=OPENING-PENDING&detail=1",bearer=receiptToken)['items'][0]
            assert amountRow['amountPending'] and 'amountCents' not in amountRow and amountRow['qtyM']==2000
            assert any(x.get('openingItemId')==unknown['itemId'] for x in ok('GET','/api/lab/materials/prices',bearer=receiptToken)['items'])
            exportStatus,exportBody=call('GET',detailPath+'/export.xlsx',bearer=receiptToken)
            assert exportStatus==200
            openingReport=openpyxl.load_workbook(io.BytesIO(exportBody),read_only=True)
            headers, exported=openingReport['期初补录明细'].values
            assert exported[headers.index('总金额（元）')]=='待补'
            openingReport.close()
            assert any(x['receipt_id']==-unknown['itemId'] and x['amount_cents'] is None for x in ok('GET','/api/lab/materials/backup')['data']['lab_receipt_price'])
            loan=ok('POST','/api/lab/materials/issues',{'catalogId':unknown['catalogId'],'regionId':reg,'warehouse':'MAIN','batch':'OPENING-PENDING','expiryDate':'','stockId':unknown['stockId'],'quantity':'1','purpose':'待补期初借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            issued=ok('POST',f"/api/lab/materials/issues/{loan['id']}/dispatch",{'version':loan['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert issued['amountPending'] and 'amountCents' not in issued
            returned=ok('POST',f"/api/lab/materials/issues/{loan['id']}/return-borrow",{'version':issued['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert returned['amountPending'] and returned['borrowedQtyM']==500
            price=ok('GET',openingPricePath,bearer=receiptToken);assert price['openingItemId']==unknown['itemId'] and price['state']=='pending'
            priceBody={'stockId':price['stockId'],'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'18','reason':'期初发票核实','requestIdempotencyKey':str(uuid.uuid4())}
            assert call('POST',openingPricePath,priceBody,bearer=reviewToken)[0]==403
            assert ok('POST',openingPricePath+'/preview',priceBody,bearer=receiptToken)['stockChangeCents']==1350
            confirmed=ok('POST',openingPricePath,priceBody,bearer=receiptToken);assert confirmed['amountCents']==1800 and not confirmed['stockAmountPending']
            assert ok('POST',openingPricePath,priceBody,bearer=receiptToken)==confirmed
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={unknown['stockId']}")=='1500:1350'
            assert ok('GET',f"/api/lab/materials/issues/{loan['id']}",bearer=receiptToken)['issue']['amountCents']==900
            assert ok('GET',detailPath,bearer=receiptToken)['items'][0]['amountCents']==1800
            assert any(x['receipt_id']==-unknown['itemId'] for x in ok('GET','/api/lab/materials/backup')['data']['lab_cost_repricing'])
            print('PASS pending quick supplement posted once, no zero exposure, partial loan return, audited repricing and backup',flush=True)

            assert ok('GET','/api/lab/materials/meta',bearer=receiptToken)['capabilities']['reopenOpening']
            assert ok('GET','/api/lab/materials/meta',bearer=managerToken)['capabilities']['reopenOpening']
            status,raw=call('POST','/api/lab/materials/stock/opening/reopen',{'reason':'越权'},bearer=reviewToken);assert status==403 or json.loads(raw).get('code')==403,(status,raw)
            status,raw=call('POST','/api/lab/materials/stock/opening/reopen',{'reason':''},bearer=managerToken);assert status==400 or json.loads(raw).get('code')==400,(status,raw)
            managerRole=sql("SELECT role_id FROM sys_role WHERE role_key='LAB_MANAGER' AND del_flag='0'")
            sql(f"DELETE FROM sys_user_role WHERE user_id={manager['id']} AND role_id={managerRole}")
            status,raw=call('POST','/api/lab/materials/stock/opening/reopen',{'reason':'已撤销角色'},bearer=managerToken);assert status==401 or json.loads(raw).get('code')==401,(status,raw)
            sql(f"INSERT INTO sys_user_role(user_id,role_id) VALUES({manager['id']},{managerRole})")
            sql("DO $$ BEGIN BEGIN UPDATE lab_opening_state SET closed=false WHERE id=1; RAISE EXCEPTION 'unguarded reopening allowed'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
            assert sql('SELECT closed FROM lab_opening_state WHERE id=1')=='t'
            assert ok('POST','/api/lab/materials/stock/opening/reopen',{'reason':'负责人核对后继续盘点'},bearer=managerToken)['openingClosed'] is False
            assert sql("SELECT count(*) FROM lab_audit_event WHERE action='OPENING_REOPEN' AND detail='负责人核对后继续盘点' AND user_id="+str(manager['id']))=='1'
            reopened=ok('POST','/api/lab/materials/openings/quick',{**existing,'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert reopened['kind']=='opening'
            assert sql(f"SELECT kind FROM lab_opening WHERE id={reopened['openingId']}")=='opening'
            assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={quickSaved['stockId']}")=='5000:2734'
            status,raw=call('POST','/api/lab/materials/stock/opening/reopen',{'reason':'重复'},bearer=managerToken);assert status==409 or json.loads(raw).get('code')==409,(status,raw)
            ok('POST','/api/lab/materials/stock/opening/close',{'reason':'再次关闭'},bearer=receiptToken)
            if os.environ.get('LABOS_QUICK_OPENING_UI')=='1':
                envUi=os.environ.copy();envUi.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token,'LABOS_MATERIAL_TOKEN':receiptToken})
                ui=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-opening-reopen-ui.cjs'))],env=envUi,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
                assert ui.returncode==0,(ui.stdout,ui.stderr);print(ui.stdout.strip(),flush=True)
            else: assert ok('POST','/api/lab/materials/stock/opening/reopen',{'reason':'物资管理员验证'},bearer=receiptToken)['openingClosed'] is False
            assert sql("SELECT count(*) FROM lab_audit_event WHERE action='OPENING_REOPEN'")=='2'
            assert sql("SELECT count(*) FROM lab_audit_event WHERE action='OPENING_CLOSE'")=='2'
            assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
            print('PASS reopening available to active material keeper, director or administrator, reason audited, database guard and new opening posting',flush=True)
        if os.environ.get('LABOS_BOTTLE_SMOKE')=='1':
            quick={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'OPEN-BOTTLE','quantity':'2','amountPending':True,'requestIdempotencyKey':str(uuid.uuid4())}
            initial=ok('POST','/api/lab/materials/openings/quick',quick,bearer=receiptToken)
            stockId=initial['stockId'];route='/api/lab/materials/issues'
            def bottleIssue(quantity):
                return ok('POST',route,{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'OPEN-BOTTLE','expiryDate':'','stockId':stockId,'quantity':quantity,'purpose':'瓶装余量测试','requestIdempotencyKey':str(uuid.uuid4())})['issue']
            def dispatchBottle(issue,**extra):
                return ok('POST',f"{route}/{issue['id']}/dispatch",{'version':issue['version'],'requestIdempotencyKey':str(uuid.uuid4()),**extra},bearer=receiptToken)['issue']
            original=dispatchBottle(bottleIssue('1'))
            assert original['amountPending']
            reserve={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'OPEN-BOTTLE','stockId':stockId,'stockVersion':original['returnLots'][0]['stockVersion'],'measureUnit':'mL','packageCapacity':'500','measuredRemainder':'300','adjustKind':'return','direction':'increase','issueId':original['id'],'reason':'实际余量核对','date':'2026-11-23','bottleOpenedOn':'2026-11-21','requestIdempotencyKey':str(uuid.uuid4())}
            adj='/api/lab/materials/stock/adjustments'
            ret=ok('POST',adj,reserve,bearer=receiptToken);assert ret==ok('POST',adj,reserve,bearer=receiptToken)
            status,_=call('POST',adj,{**reserve,'measuredRemainder':'501','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert status==400
            stockPath=f'/api/lab/materials/stock/batches?catalogId={mid}&batch=OPEN-BOTTLE&detail=1'
            row=ok('GET',stockPath)['items'][0];assert row['qtyM']==1600 and row['amountPending'] and row['openedBottles']==[{'id':ret['id'],'stockId':stockId,'openedDate':'2026-11-21','remainingQtyM':600,'measureUnit':'mL','measuredRemainder':'300'}],row
            priceRoute=f"/api/lab/materials/opening-items/{initial['itemId']}/price"
            price=ok('GET',priceRoute,bearer=receiptToken)
            ok('POST',priceRoute,{'stockId':stockId,'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'20','reason':'隔离补价','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
            assert ok('GET',stockPath)['items'][0]['amountCents']==1600
            dispatchBottle(bottleIssue('1'))  # Ordinary stock does not silently consume the tagged remainder.
            assert len(ok('GET',stockPath)['items'][0]['openedBottles'])==1
            finalIssue=bottleIssue('0.6');path=f"{route}/{finalIssue['id']}/dispatch"
            denied=call('POST',path,{'version':finalIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken);assert denied[0]==409,denied
            expected=ok('GET',f"{route}/{finalIssue['id']}",bearer=receiptToken)['issue'];assert expected['openedBottles'][0]['id']==ret['id']
            dispatchBottle(finalIssue,openedBottleId=ret['id'])
            row=ok('GET',stockPath)['items'][0];assert row['qtyM']==0 and row['openedBottles']==[]
            backup=ok('GET','/api/lab/materials/backup');assert backup['platformFormat']=='ruoyi-pg-v21' and any(a['id']==ret['id'] and a['bottle_exit_movement_id'] for a in backup['data']['lab_stock_adjustment'])
            mass=ok('POST','/api/lab/materials/catalog',{'name':'质量余量'+name,'spec':'250 g','unit':'袋','categoryId':cat,'trackingMode':'quantity'})['id']
            pack=ok('POST','/api/lab/materials/openings/quick',{'catalogId':mass,'regionId':reg,'warehouse':'MAIN','batch':'MASS-RETURN','quantity':'1','amount':'25','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)
            loan=ok('POST',route,{'catalogId':mass,'regionId':reg,'warehouse':'MAIN','batch':'MASS-RETURN','stockId':pack['stockId'],'quantity':'1','purpose':'质量余量借还','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())})['issue']
            loan=dispatchBottle(loan)
            returned=ok('POST',f"{route}/{loan['id']}/return-borrow",{'version':loan['version'],'bottleOpenedOn':'2026-11-21','measureUnit':'g','packageCapacity':'250','measuredRemainder':'60','requestIdempotencyKey':str(uuid.uuid4())},bearer=receiptToken)['issue'];assert returned['returnedQtyM']==240
            row=ok('GET',f'/api/lab/materials/stock/batches?catalogId={mass}&detail=1')['items'][0]
            assert row['qtyM']==240 and row['amountCents']==600 and row['openedBottles'][0]['measuredRemainder']=='60' and row['openedBottles'][0]['measureUnit']=='g'
            assert ok('GET','/api/lab/materials/backup')['platformFormat']=='ruoyi-pg-v21'
            print('PASS per-bottle return, pending repricing, held bottle, exact dispatch, and backup',flush=True)
        # Public writes fail closed under global rate limiting, including invalid claims.
        limited=False
        # The prior window can expire during this burst; two full windows' worth still exercises the fixed-window limit.
        for _ in range(70):
            status,raw=public('POST','/api/lab/public-borrow/return',{'claim':str(uuid.uuid4()),'quantity':'1'})
            try: limited=limited or '频繁' in str(json.loads(raw).get('msg',''))
            except ValueError: pass
            if limited:break
        assert limited,'anonymous write rate limit was not enforced'
        print('PASS anonymous write global rate limit',flush=True)
        expectedTitles={'新增人员账号','删除人员账号','批量保存申报草稿','期初或补录整单入库','创建领用申请','下载物资档案工作簿','导出物资业务报表'}
        for attempt in range(30):
            firstPage=ok('GET','/api/lab/audit/operations?page=1&pageSize=100')
            operations=list(firstPage['items'])
            for auditPage in range(2,min(11,(firstPage['total']+99)//100+1)):
                operations.extend(ok('GET',f'/api/lab/audit/operations?page={auditPage}&pageSize=100')['items'])
            if expectedTitles.issubset({row['title'] for row in operations}):break
            time.sleep(.5)
        assert expectedTitles.issubset({row['title'] for row in operations}), expectedTitles-{row['title'] for row in operations}
        assert all('oper_param' not in row and 'json_result' not in row and 'error_msg' not in row for row in operations)
        assert sql("SELECT count(*) FROM sys_oper_log WHERE oper_url LIKE '/api/lab/users%' AND (coalesce(oper_param,'')<>'' OR coalesce(json_result,'')<>'')")=='0'
        assert isinstance(ok('GET','/api/lab/audit/logins?page=1&pageSize=20')['items'],list)
        assert int(sql("SELECT count(*) FROM lab_audit_event WHERE entity='users' AND entity_id='"+str(uid)+"'"))>=3
        sql("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT 'TEST','phase0-pagination',n::text,1,'隔离测试','分页' FROM generate_series(1,521) n")
        paged=ok('GET','/api/lab/audit?entity=phase0-pagination&page=27&pageSize=20');assert paged['total']==521 and len(paged['items'])==1
        legacy=ok('GET','/api/lab/audit?entity=phase0-pagination');assert isinstance(legacy,list) and len(legacy)==500
        print('PASS business audit, redacted operation log, login log, server pagination over 500 and legacy API',flush=True)
    status,raw=request('/api/lab/materials/meta',token=token);meta=json.loads(raw);assert status==200 and meta.get('code')==200,(status,meta.get('msg'))
    status,raw=request('/api/lab/materials/categories',{'name':'安装包隔离验证'},token);assert status==200 and json.loads(raw).get('code')==200,(status,raw[:300])
    status,raw=request('/api/lab/materials/categories',token=token);assert status==200 and '安装包隔离验证' in raw.decode('utf-8')
    status,html=request('/');assert status==200 and b'<html' in html.lower()
    expected=(app/'web/index.html').read_bytes();req=urllib.request.Request(base+'/',headers={'Accept-Encoding':'gzip','Cache-Control':'no-cache'})
    with urllib.request.urlopen(req,timeout=20) as response:
        body=response.read();body=gzip.decompress(body) if response.headers.get('Content-Encoding')=='gzip' else body
        assert body==expected and b'obsolete.js' not in body,'server returned old precompressed upgrade sidecar'
    print('PASS stale gzip sidecar cannot override upgraded HTML with gzip-enabled browser',flush=True)
    config=(data/'runtime/Caddyfile').read_text(encoding='utf-8');assert 'handle /api/lab/*' in config and 'handle_path /api/*' in config and 'precompressed gzip' not in config
    print('PASS isolated staged launcher:',migration_count,'migrations, restricted db role, auth, business API and static UI; ports',ports,flush=True)
    stop();start()
    status,raw=request('/api/login',{'username':'admin','password':password});assert status==200 and json.loads(raw).get('code')==200
    print('PASS restart preserves data and migration checksums',flush=True)
    stop()
    # Run an intentionally failing two-block migration through the actual staged launcher.
    # The test file and database exist only in this unique TEMP copy.
    bad=app/'sql/043-package-rollback-test.sql'
    assert not bad.exists()
    bad.write_text('BEGIN;\nCREATE TABLE package_atomicity_probe(id int);\nCOMMIT;\nBEGIN;\nSELECT 1/0;\nCOMMIT;\n',encoding='utf-8')
    proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],env=os.environ.copy(),creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    failed=False
    for _ in range(150):
        time.sleep(1)
        if proc.poll() is not None: raise AssertionError('launcher exited before reporting isolated migration failure')
        try:
            state=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            if state.get('pid')==proc.pid and state.get('status','').startswith('启动失败'):failed=True;break
        except FileNotFoundError:pass
    assert failed,'expected isolated migration failure';time.sleep(1);stop()
    # The failed launcher has stopped its PostgreSQL; restart only that temp cluster to inspect it.
    import ctypes
    buf=ctypes.create_unicode_buffer(32768);count=ctypes.windll.kernel32.GetShortPathNameW(str(data/'pgdata'),buf,len(buf));assert count and count<len(buf)
    pgctl=app/'runtime/postgresql/bin/pg_ctl.exe';env=os.environ.copy();env['PGPASSWORD']=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))['OwnerPassword']
    cmd=[str(pgctl),'start','-D',buf.value,'-l',str(root/'rollback-pg.log'),'-o',f'-p {db} -h 127.0.0.1','-w','-t','60']
    pg=subprocess.run(cmd,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW,timeout=90);assert pg.returncode==0,'isolated PostgreSQL restart failed'
    try:
        assert sql("SELECT to_regclass('public.package_atomicity_probe') IS NOT NULL;")=='f'
        assert sql("SELECT count(*) FROM labos_schema_migrations WHERE version='043-package-rollback-test.sql';")=='0'
    finally:
        pg=subprocess.run([str(pgctl),'stop','-D',buf.value,'-m','fast','-w','-t','60'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW,timeout=90);assert pg.returncode==0,'isolated PostgreSQL stop failed'
    bad.rename(root/'043-package-rollback-test.sql')
    start();status,raw=request('/api/login',{'username':'admin','password':password});assert status==200 and json.loads(raw).get('code')==200
    print('PASS actual launcher: failed multi-block migration rolled back entirely; clean restart works',flush=True)
    if assets_snapshot:
        stop()
        restored = root/'停机备份恢复'
        assert data.is_relative_to(root) and not restored.exists()
        shutil.copytree(data, restored)
        data = restored
        (app/'install.json').write_text(json.dumps({'dataDirectory': str(data)}, ensure_ascii=False), encoding='utf-8')
        start()
        token = login_result()['token']
        for path, expected in assets_snapshot.items():
            status, raw = request('/api'+path, token=token)
            assert status == 200, (path, status)
            if isinstance(expected, bytes):
                assert hashlib.sha256(raw).digest() == hashlib.sha256(expected).digest(), path
            else:
                assert json.loads(raw)['data'] == expected, path
        print('PASS offline directory restore reproduces stage history, service records and certificate SHA-256', flush=True)
finally:
    for sock in held:sock.close()
    if proc is not None:
        try:stop()
        except Exception:
            if proc and proc.poll() is None:proc.terminate();proc.wait(timeout=30)
            raise
for number in ports:
    with socket.socket() as sock: assert sock.connect_ex(('127.0.0.1',number))!=0, f'isolated port still open: {number}'
print('PASS isolated processes stopped; production install and default DB/cache ports untouched',flush=True)
print('SCRATCH='+str(root),flush=True)
