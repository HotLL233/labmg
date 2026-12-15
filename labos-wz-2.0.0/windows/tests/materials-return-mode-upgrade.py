"""Backfill existing adjustment modes in a disposable pre-052 installation."""
import gzip, hashlib, json, os, pathlib, secrets, shutil, socket, subprocess, tempfile, time, urllib.error, urllib.request
stage=(pathlib.Path(__file__).resolve().parents[1]/'build'/'stage').resolve()
assert (stage/'LabOS.exe').is_file() and not (stage/'sql/052-return-cost-mode.sql').exists()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-package-smoke-')).resolve()
app=root/'程序 中文'; data=root/'数据 中文'; shutil.copytree(stage,app); data.mkdir()
assert app.is_relative_to(root) and data.is_relative_to(root) and app!=data
(app/'install.json').write_text(json.dumps({'dataDirectory':str(data)},ensure_ascii=False),encoding='utf-8')
# Simulate the old 0.2.0 sidecar left behind during an in-place upgrade.
stale=app/'web/index.html.gz';stale.write_bytes(gzip.compress(b'<html><script src="/static/js/obsolete.js"></script></html>'))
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

# Only the disposable copy is started or modified.
def login():
    status,raw=request('/api/captchaImage');challenge=json.loads(raw);assert status==200 and challenge.get('captchaEnabled')
    answer=captcha_answer(challenge['uuid']);status,raw=request('/api/login',{'username':'admin','password':password,'code':answer,'uuid':challenge['uuid']})
    result=json.loads(raw);assert status==200 and result.get('code')==200,(status,result.get('msg'));return result['token']
def ok(path,body=None,bearer=None):
    status,raw=request(path,body,bearer);result=json.loads(raw);assert status==200 and result.get('code')==200,(path,status,result.get('msg'));return result.get('data')
try:
    jar=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_JAR']).resolve();webdir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_WEB']).resolve();sqlDir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_SQL']).resolve()
    # Keep the staged old backend until after the old database is populated.
    shutil.copytree(webdir,app/'web',dirs_exist_ok=True)
    for migration in sqlDir.glob('*.sql'):
        if migration.name[:3].isdigit() and int(migration.name[:3])>=52:continue
        target=app/'sql'/migration.name
        if target.exists():assert target.read_bytes()==migration.read_bytes(),'published migration changed: '+migration.name
        else:shutil.copy2(migration,target)
    for sock in held:sock.close()
    held.clear();start(True);auth=login()
    cat=ok('/api/lab/materials/categories',{'name':'旧调整分类'},auth)['id'];region=ok('/api/lab/materials/regions',{'name':'旧调整区域'},auth)['id']
    material=ok('/api/lab/materials/catalog',{'name':'旧调整物资','spec':'件','unit':'件','categoryId':cat,'trackingMode':'quantity'},auth)['id']
    opening=ok('/api/lab/materials/openings',{'title':'旧调整期初','date':'2026-11-20'},auth)
    opening=ok(f"/api/lab/materials/openings/{opening['id']}/items",{'version':opening['version'],'catalogId':material,'regionId':region,'warehouse':'MAIN','batch':'OLDMODE','quantity':'2','amount':'2'},auth)
    ok(f"/api/lab/materials/openings/{opening['id']}/post",{'version':opening['version'],'requestIdempotencyKey':str(__import__('uuid').uuid4())},auth)
    stock=int(ok(f'/api/lab/materials/stock/batches?catalogId={material}&detail=1',bearer=auth)['items'][0]['id'])
    sql(f"DO $$ DECLARE a bigint; m bigint; BEGIN INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,reason,event_date,actor_id) VALUES({stock},'inventory','increase',1000,100,'旧版手工调整',CURRENT_DATE,1) RETURNING id INTO a; INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,1000,100,'adjustment:'||a,1,location FROM lab_stock WHERE id={stock} RETURNING id INTO m; UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a; UPDATE lab_stock SET qty_m=qty_m+1000,amount_cents=amount_cents+100,version=version+1 WHERE id={stock}; END $$;")
    assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={stock}")=='3000:300'
    stop();time.sleep(2);shutil.copy2(jar,app/'app/labos.jar')
    for migration in sqlDir.glob('*.sql'):
        if migration.name[:3].isdigit() and int(migration.name[:3])>=52:shutil.copy2(migration,app/'sql'/migration.name)
    start();auth=login()
    assert sql(f"SELECT return_cost_mode FROM lab_stock_adjustment WHERE stock_id={stock}")=='fixed'
    assert sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={stock}")=='3000:300'
    assert ok('/api/lab/materials/backup',bearer=auth)['platformFormat']=='ruoyi-pg-v20'
    task=ok('/api/lab/materials/inventory-counts',{'title':'升级后盘点','stockIds':[stock],'requestIdempotencyKey':str(__import__('uuid').uuid4())},auth);assert task['status']=='draft' and task['lines'][0]['bookQtyM']==3000
    assert len(ok('/api/lab/materials/backup',bearer=auth)['data']['lab_inventory_count'])==1
    print('PASS isolated pre-052 upgrade through count migration preserves stock, legacy fixed adjustment and enables count backup',flush=True)
finally:
    for sock in held:sock.close()
    if proc is not None:
        try:stop()
        except Exception:
            if proc and proc.poll() is None:proc.terminate();proc.wait(timeout=30)
            raise
for port in ports:
    with socket.socket() as sock:assert sock.connect_ex(('127.0.0.1',port))!=0
print('PASS isolated services stopped; installed instance untouched',flush=True)
print('SCRATCH='+str(root),flush=True)
