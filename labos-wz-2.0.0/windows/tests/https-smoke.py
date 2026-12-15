"""Exercise the actual candidate launcher and Caddy with a temporary CA and disposable data.
Use LABOS_TEST_STAGE to select a packaged stage under this project’s windows/build.
Never installs a CA, modifies the existing instance, or uses fixed production ports.
"""
import base64, datetime, hashlib, http.client, ipaddress, json, os, pathlib, secrets, shutil, socket, ssl, subprocess, tempfile, time, urllib.error, urllib.request
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID

repo=pathlib.Path(__file__).resolve().parents[2]
build=(repo/'windows/build').resolve()
stage=pathlib.Path(os.environ.get('LABOS_TEST_STAGE',str(build/'stage'))).resolve()
assert stage.is_relative_to(build) and (stage/'LabOS.exe').is_file()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-wz-https-smoke-')).resolve()
app=root/'程序 中文'; data=root/'数据 中文'; data.mkdir(); shutil.copytree(stage,app)
(app/'install.json').write_text(json.dumps({'dataDirectory':str(data)},ensure_ascii=False),encoding='utf-8')
reserved={8080,8088,8188,8443,8543,18080,18180,55432,55433,56379,56380,5432,6379}; held=[]; ports=[]
while len(ports)<5:
    sock=socket.socket(); sock.bind(('127.0.0.1',0)); p=sock.getsockname()[1]
    if p in reserved or p in ports: sock.close(); continue
    held.append(sock); ports.append(p)
web,db,cache,api,tls=ports
for s in held:s.close()
now=datetime.datetime.now(datetime.timezone.utc)
ca_key=rsa.generate_private_key(public_exponent=65537,key_size=2048)
ca_name=x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,'LabOS isolated test CA')])
ca=(x509.CertificateBuilder().subject_name(ca_name).issuer_name(ca_name).public_key(ca_key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now-datetime.timedelta(days=1)).not_valid_after(now+datetime.timedelta(days=2)).add_extension(x509.BasicConstraints(ca=True,path_length=0),critical=True).sign(ca_key,hashes.SHA256()))
key=rsa.generate_private_key(public_exponent=65537,key_size=2048)
cert=(x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,'test')])).issuer_name(ca_name).public_key(key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now-datetime.timedelta(days=1)).not_valid_after(now+datetime.timedelta(days=1)).add_extension(x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address('192.168.1.10')),x509.IPAddress(ipaddress.ip_address('127.0.0.1')),x509.DNSName('lab.example.test')]),critical=False).add_extension(x509.BasicConstraints(ca=False,path_length=None),critical=True).sign(ca_key,hashes.SHA256()))
ca_file=root/'ca.pem'; cert_file=root/'cert.pem'; key_file=root/'private.pem'
ca_file.write_bytes(ca.public_bytes(serialization.Encoding.PEM));cert_file.write_bytes(cert.public_bytes(serialization.Encoding.PEM));key_file.write_bytes(key.private_bytes(serialization.Encoding.PEM,serialization.PrivateFormat.PKCS8,serialization.NoEncryption()))
config={'WebPort':web,'DbPort':db,'CachePort':cache,'ApiPort':api,'HeapMb':512,'AllowLan':False,'OpenBrowser':False}
def write_config(): (data/'settings.json').write_text(json.dumps(config),encoding='utf-8')
write_config();proc=None;password='T-'+secrets.token_hex(16)+'-aA1'

def start(first=False):
    global proc
    env=os.environ.copy()
    if first:env['LABOS_SETUP_ADMIN_PASSWORD']=password
    proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],env=env,creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(300):
        time.sleep(1)
        if proc.poll() is not None: raise AssertionError('launcher exited: '+str(proc.returncode))
        try:
            status=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            if status.get('pid')==proc.pid and status.get('running'):return
            if status.get('pid')==proc.pid and status.get('status','').startswith('启动失败'):raise AssertionError(status)
        except FileNotFoundError: pass
    raise AssertionError('startup timeout')
def stop():
    global proc
    if proc and proc.poll() is None:
        p=subprocess.run([str(app/'LabOS.exe'),'--stop'],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=75)
        assert p.returncode==0, p.stderr
        proc.wait(timeout=75)
    proc=None

def api(path,body=None,token=None):
    headers={'Content-Type':'application/json'}
    if token:headers['Authorization']='Bearer '+token
    req=urllib.request.Request(f'http://127.0.0.1:{web}'+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode(),headers=headers)
    try:
        with urllib.request.urlopen(req,timeout=25) as response:return json.loads(response.read())
    except urllib.error.HTTPError as e:raise AssertionError((path,e.code,e.read()))
def login():
    challenge=api('/api/captchaImage');assert challenge.get('captchaEnabled')
    secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'))['CachePassword']
    def wire(parts):
        values=[str(x).encode() for x in parts];return b'*'+str(len(values)).encode()+b'\r\n'+b''.join(b'$'+str(len(x)).encode()+b'\r\n'+x+b'\r\n' for x in values)
    with socket.create_connection(('127.0.0.1',cache),timeout=8) as conn:
        conn.sendall(wire(['AUTH',secret])+wire(['GET','captcha_codes:'+challenge['uuid']]));f=conn.makefile('rb');assert f.readline()==b'+OK\r\n';header=f.readline();assert header.startswith(b'$') and int(header[1:-2])>=1;value=f.read(int(header[1:-2]));assert f.read(2)==b'\r\n'
    try:answer=str(json.loads(value))
    except (ValueError,UnicodeDecodeError):answer=value.decode('utf-8')
    result=api('/api/login',{'username':'admin','password':password,'code':answer,'uuid':challenge['uuid']});assert result.get('code')==200,result.get('msg');return result['token']
def ok(path,body=None,token=None):
    result=api(path,body,token);assert result.get('code')==200,(path,result.get('msg'));return result.get('data')

def request(url,origin=None,context=None):
    headers={'Content-Type':'application/json'}
    if origin:headers['Origin']=origin
    r=urllib.request.Request(url,data=b'{"claim":"00000000-0000-0000-0000-000000000000"}',headers=headers,method='POST')
    try:
        with urllib.request.urlopen(r,context=context,timeout=10) as response:return response.status,response.read()
    except urllib.error.HTTPError as e:return e.code,e.read()

try:
    start(True)
    with urllib.request.urlopen(f'http://127.0.0.1:{web}/',timeout=10) as r: assert r.status==200
    firstToken=login();assert ok('/api/lab/materials/meta',token=firstToken)['mobileBaseUrl']==''
    stop()
    config.update({'HttpsEnabled':True,'HttpsPort':tls,'HttpsHost':'192.168.1.10','HttpsCertificate':str(cert_file),'HttpsPrivateKey':str(key_file),'AllowLan':True});write_config();start()
    context=ssl.create_default_context(cafile=str(ca_file));base=f'https://127.0.0.1:{tls}'
    token=login();expected=f'https://192.168.1.10:{tls}'
    assert ok('/api/lab/materials/meta',token=token)['mobileBaseUrl']==expected
    category=ok('/api/lab/materials/categories',{'name':'HTTPS隔离分类'},token)['id'];region=ok('/api/lab/materials/regions',{'name':'HTTPS隔离区域'},token)['id']
    catalog=ok('/api/lab/materials/catalog',{'name':'HTTPS隔离工具','spec':'1','unit':'件','categoryId':category,'trackingMode':'quantity'},token)['id']
    opening=ok('/api/lab/materials/openings',{'title':'HTTPS隔离期初','date':'2026-11-21'},token)
    opening=ok(f"/api/lab/materials/openings/{opening['id']}/items",{'version':opening['version'],'catalogId':catalog,'regionId':region,'warehouse':'MAIN','batch':'HTTPS-LABEL','quantity':'1','amount':'10'},token)
    ok(f"/api/lab/materials/openings/{opening['id']}/post",{'version':opening['version'],'requestIdempotencyKey':str(__import__('uuid').uuid4())},token)
    with urllib.request.urlopen(base+'/',context=context,timeout=10) as r: assert r.status==200
    with urllib.request.urlopen(f'http://127.0.0.1:{web}/',timeout=10) as r: assert r.status==200
    path='/api/lab/public-borrow/claim'
    code,body=request(base+path,base,context);result=json.loads(body);assert result.get('code')==400 and '借用凭证无效' in result.get('msg',''),(code,result)
    code,body=request(base+path,'https://attacker.invalid',context);assert code==403,(code,body)
    code,body=request(base+path,None,context);assert code==403,(code,body)
    caddy=(data/'runtime/Caddyfile').read_text(encoding='utf-8-sig')
    assert f':{web} {{\n bind 127.0.0.1' in caddy and f':{tls} {{\n bind 0.0.0.0' in caddy,caddy
    try: urllib.request.urlopen(base+'/',timeout=10);raise AssertionError('untrusted CA accepted')
    except urllib.error.URLError as e: assert isinstance(e.reason,ssl.SSLCertVerificationError),repr(e)
    # Test-only SPKI pin makes the ephemeral certificate acceptable to this browser process;
    # the CA is never installed. The fake device is not a real-phone camera test.
    spki=key.public_key().public_bytes(serialization.Encoding.DER,serialization.PublicFormat.SubjectPublicKeyInfo)
    env=os.environ.copy();env.update({'LABOS_HTTPS_TEST_URL':base,'LABOS_HTTPS_TEST_SPKI':base64.b64encode(hashlib.sha256(spki).digest()).decode(),'LABOS_HTTPS_UI_TOKEN':token,'LABOS_HTTPS_UI_CATALOG':str(catalog),'LABOS_HTTPS_UI_EXPECTED':expected,'LABOS_HTTPS_UI_SCREENSHOT':str(root/'label-page.png')})
    browser=subprocess.run(['node',str(repo/'windows/tests/https-camera-ui.cjs')],env=env,capture_output=True,text=True,encoding='utf-8',timeout=60,creationflags=subprocess.CREATE_NO_WINDOW)
    assert browser.returncode==0,(browser.stdout,browser.stderr)
    print(browser.stdout.strip(),flush=True)
    if os.environ.get('LABOS_QUICK_OPENING_HTTPS')=='1':
        quickEnv=env.copy();quickEnv.update({'LABOS_UI_URL':base,'LABOS_UI_TOKEN':token,'LABOS_QUICK_SUFFIX':secrets.token_hex(4),'LABOS_QUICK_MOBILE_EXPECTED':expected,'LABOS_QUICK_HTTPS_PIN':env['LABOS_HTTPS_TEST_SPKI']})
        quick=subprocess.run(['node',str(repo/'windows/tests/materials-quick-opening-ui.cjs')],env=quickEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
        assert quick.returncode==0,(quick.stdout,quick.stderr);print('PASS quick opening prints a phone-accessible label without enabling guest borrowing: '+quick.stdout.strip(),flush=True)
        guestEnv=quickEnv.copy();guestEnv.update({'LABOS_QUICK_SUFFIX':secrets.token_hex(4),'LABOS_QUICK_ALLOW_GUEST':'1'})
        guestQuick=subprocess.run(['node',str(repo/'windows/tests/materials-quick-opening-ui.cjs')],env=guestEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
        assert guestQuick.returncode==0,(guestQuick.stdout,guestQuick.stderr);print('PASS explicitly enabled quick-opening phone label accepts a guest borrow application',flush=True)
    # A deleted or expired certificate must not prevent stop/status or editing settings.
    cert_bytes=cert_file.read_bytes();cert_file.unlink()
    render=subprocess.run([str(app/'LabOS.exe'),'--render-settings',str(root/'settings.png')],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=30)
    assert render.returncode==0 and (root/'settings.png').is_file(),(render.returncode,render.stderr)
    status=subprocess.run([str(app/'LabOS.exe'),'--status'],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=30)
    assert status.returncode==0,status.returncode
    stop()
    proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(30):
        time.sleep(1)
        assert proc.poll() is None,'launcher cannot remain available for settings'
        status=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
        if status.get('pid')==proc.pid and status.get('status','').startswith('启动失败'):break
    else:raise AssertionError('missing certificate did not prevent startup')
    assert '证书' in status['status'],status
    stop();cert_file.write_bytes(cert_bytes)
    def reject_tls(expected):
        global proc
        write_config()
        proc=subprocess.Popen([str(app/'LabOS.exe'),'--headless'],creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for _ in range(30):
            time.sleep(1)
            assert proc.poll() is None,'invalid TLS config made settings inaccessible'
            status=json.loads((data/'status.json').read_text(encoding='utf-8-sig'))
            if status.get('pid')==proc.pid and status.get('status','').startswith('启动失败'):break
        else:raise AssertionError('invalid TLS configuration was accepted')
        assert expected in status['status'],status
        stop()
    config['HttpsHost']='192.168.1.11';reject_tls('SAN')
    config['HttpsHost']='192.168.1.10'
    original_key=key_file.read_bytes();other=rsa.generate_private_key(public_exponent=65537,key_size=2048)
    key_file.write_bytes(other.private_bytes(serialization.Encoding.PEM,serialization.PrivateFormat.PKCS8,serialization.NoEncryption()))
    reject_tls('不匹配');key_file.write_bytes(original_key)
    # Verify a port conflict fails before startup, then validate standard HTTPS on the same candidate.
    with socket.socket() as busy:
        busy.setsockopt(socket.SOL_SOCKET,socket.SO_EXCLUSIVEADDRUSE,1)
        busy.bind(('127.0.0.1',tls));busy.listen()
        reject_tls('已被占用')
    with socket.socket() as standard:
        try:standard.bind(('0.0.0.0',443));standard_available=True
        except OSError:standard_available=False
    if standard_available:
        config.update({'HttpsPort':443,'HttpsHost':'lab.example.test'});write_config();start()
        with urllib.request.urlopen('https://127.0.0.1/',context=context,timeout=10) as response: assert response.status==200
        assert ok('/api/lab/materials/meta',token=login())['mobileBaseUrl']=='https://lab.example.test'
        stop();print('PASS standard port 443 listens, omits its port in scan links, and occupied custom port is rejected',flush=True)
    else:
        print('PASS occupied custom port rejected; port 443 is unavailable on this host',flush=True)
    # A separate TLS reverse proxy represents Lucky. The app's upstream stays HTTP.
    host='lab.example.test'; authority=f'{host}:{tls}'; external=f'https://{authority}'
    config.update({'ProxyPublicUrl':external+'/', 'AllowLan':False,'HttpsEnabled':False});write_config();start()
    token=login();assert ok('/api/lab/materials/meta',token=token)['mobileBaseUrl']==external
    proxyfile=root/'external.caddy'
    # Give LabOS false scheme headers to verify it uses the configured authority, never the client value.
    proxyfile.write_text(f'{{\n admin off\n auto_https off\n}}\n:{tls} {{\n bind 127.0.0.1\n tls "{cert_file.as_posix()}" "{key_file.as_posix()}"\n reverse_proxy 127.0.0.1:{web} {{\n  header_up X-Forwarded-Proto http\n }}\n}}\n',encoding='utf8')
    def through_proxy(path,origin=None,method='GET'):
        # Strict verification uses the DNS name as TLS SNI without changing machine DNS.
        conn=http.client.HTTPSConnection(host,tls,context=context,timeout=3)
        conn._create_connection=lambda address,timeout,source_address=None: socket.create_connection(('127.0.0.1',tls),timeout,source_address)
        headers={'Host':authority,'Content-Type':'application/json'}
        if origin is not None:headers['Origin']=origin
        try:
            conn.request(method,path,body=b'{"claim":"00000000-0000-0000-0000-000000000000"}' if method=='POST' else None,headers=headers)
            response=conn.getresponse();return response.status,response.read()
        finally:conn.close()
    with (root/'external-proxy.log').open('wb') as proxylog:
        proxy=subprocess.Popen([str(app/'runtime/caddy/caddy.exe'),'run','--config',str(proxyfile),'--adapter','caddyfile'],stdout=proxylog,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            for _ in range(100):
                assert proxy.poll() is None,(root/'external-proxy.log').read_text(encoding='utf8')
                try:
                    assert through_proxy('/')[0]==200;break
                except ConnectionRefusedError:time.sleep(.1)
            else:raise AssertionError('external TLS proxy not ready')
            assert json.loads(through_proxy('/api/captchaImage')[1])['code']==200
            status,body=through_proxy(path,external,'POST');assert '借用凭证无效' in json.loads(body).get('msg',''),(status,body)
            for invalid in ('https://another.example.test',f'http://{authority}',None):
                assert through_proxy(path,invalid,'POST')[0]==403,invalid
            # Raw untrusted headers on the local path must not turn it into HTTPS.
            with __import__('contextlib').closing(http.client.HTTPConnection('127.0.0.1',web,timeout=5)) as direct:
                direct.request('POST',path,body=b'{}',headers={'Origin':f'https://127.0.0.1:{web}','Content-Type':'application/json','X-Forwarded-Proto':'https'})
                response=direct.getresponse();assert response.status==403,response.read()
            quickEnv={**env,'LABOS_UI_URL':external,'LABOS_UI_TOKEN':token,'LABOS_QUICK_SUFFIX':secrets.token_hex(4),'LABOS_QUICK_MOBILE_EXPECTED':external,'LABOS_QUICK_HTTPS_PIN':env['LABOS_HTTPS_TEST_SPKI'],'LABOS_QUICK_ALLOW_GUEST':'1'}
            quick=subprocess.run(['node',str(repo/'windows/tests/materials-quick-opening-ui.cjs')],env=quickEnv,capture_output=True,text=True,encoding='utf-8',timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
            assert quick.returncode==0,(quick.stdout,quick.stderr)
            print('PASS external domain TLS, actual QR payload, browser public borrow submission, and invalid-origin / forged scheme rejection',flush=True)
        finally:
            if proxy.poll() is None:proxy.terminate();proxy.wait(timeout=15)
    print('PASS isolated old configuration upgrade, TLS trust, local HTTP fallback, LAN binding, HTTPS same-origin and cross-origin rejection, missing certificate recovery, SAN and private-key mismatch',flush=True)
finally:
    try:stop()
    finally:print('SCRATCH='+str(root),flush=True)
