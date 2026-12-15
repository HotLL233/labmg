"""Exercise the 046 shared-request department backfill in a disposable installation."""
import gzip, hashlib, json, os, pathlib, secrets, shutil, socket, subprocess, tempfile, time, urllib.error, urllib.request
from datetime import datetime,timezone,timedelta
stage=(pathlib.Path(__file__).resolve().parents[1]/'build'/'stage').resolve()
assert (stage/'sql/046-department-request.sql').exists() and not (stage/'sql/049-request-department.sql').exists()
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
    for sock in held:sock.close()
    held.clear();start(True);oldToken=login()
    until=(datetime.now(timezone.utc)+timedelta(days=2)).isoformat().replace('+00:00','Z')
    oldShared=ok('/api/lab/materials/requests',{'title':'升级前共同申报','collaborativeDeadline':until},oldToken)
    oldPersonal=ok('/api/lab/materials/requests',{'title':'升级前个人申报'},oldToken)
    expected=sql('SELECT dept_id FROM sys_user WHERE user_id=1')
    stop();time.sleep(2)
    jar=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_JAR']).resolve();webdir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_WEB']).resolve();sqlDir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_SQL']).resolve()
    shutil.copy2(jar,app/'app/labos.jar');shutil.copytree(webdir,app/'web',dirs_exist_ok=True)
    for migration in sqlDir.glob('*.sql'):
        target=app/'sql'/migration.name
        if target.exists():assert target.read_bytes()==migration.read_bytes(),'published migration changed: '+migration.name
        else:shutil.copy2(migration,target)
    start();newToken=login();restored=ok('/api/lab/materials/requests/'+str(oldShared['id']),bearer=newToken)
    assert str(restored['collaborativeDepartmentId'])==expected and restored['collaborativeDeadline'] and restored['collaborativeDepartmentName']=='实验室'
    personal=ok('/api/lab/materials/requests/'+str(oldPersonal['id']),bearer=newToken)
    assert personal['collaborativeDeadline'] is None and personal['collaborativeDepartmentId'] is None
    sql(f"DO $$ BEGIN BEGIN UPDATE lab_request SET collaborative_department_id={int(expected)} WHERE id={oldPersonal['id']}; RAISE EXCEPTION 'invalid personal department accepted'; EXCEPTION WHEN check_violation THEN NULL; END; END $$;")
    assert sql("SELECT count(*) FROM labos_schema_migrations WHERE version='049-request-department.sql'")=='1'
    stop();time.sleep(2);start();newToken=login()
    assert str(ok('/api/lab/materials/requests/'+str(oldShared['id']),bearer=newToken)['collaborativeDepartmentId'])==expected
    print('PASS isolated old 046 shared order department backfill, personal draft unchanged and restart',flush=True)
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
