"""End-to-end guest-label and loan restore between two isolated temporary installations."""
import copy, json, os, pathlib, secrets, shutil, socket, subprocess, tempfile, time, urllib.error, urllib.request, uuid
from datetime import datetime, timezone, timedelta
stage=pathlib.Path(os.environ.get('LABOS_TEST_STAGE', str(pathlib.Path(__file__).resolve().parents[1]/'build/stage'))).resolve()
jar=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_JAR']).resolve()
webdir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_WEB']).resolve()
sqldir=pathlib.Path(os.environ['LABOS_TEST_CANDIDATE_SQL']).resolve()
assert (stage/'LabOS.exe').is_file() and jar.is_file() and (webdir/'index.html').is_file() and (sqldir/'047-guest-borrow.sql').is_file()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-guest-restore-')).resolve();assert root.is_relative_to(pathlib.Path(os.environ['TEMP']).resolve())
reserved={8080,8088,8188,8443,8543,18080,18180,55432,55433,56379,56380,5432,6379};ports=[];sockets=[]
while len(ports)<8:
    sock=socket.socket();sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
    if port in reserved or port in ports:sock.close();continue
    sockets.append(sock);ports.append(port)
class App:
    def __init__(self,name,index,copyfrom):
        self.app=root/(name+'程序');self.data=root/(name+'数据');shutil.copytree(copyfrom,self.app);self.data.mkdir()
        (self.app/'install.json').write_text(json.dumps({'dataDirectory':str(self.data)},ensure_ascii=False),encoding='utf8')
        self.web,self.db,self.cache,self.api=ports[index:index+4];self.base=f'http://127.0.0.1:{self.web}'
        (self.data/'settings.json').write_text(json.dumps({'WebPort':self.web,'DbPort':self.db,'CachePort':self.cache,'ApiPort':self.api,'HeapMb':512,'AllowLan':False,'OpenBrowser':False}),encoding='utf8')
        self.password='T-'+secrets.token_hex(16)+'-aA1';self.proc=None
    def start(self):
        env=os.environ.copy();env['LABOS_SETUP_ADMIN_PASSWORD']=self.password
        self.proc=subprocess.Popen([str(self.app/'LabOS.exe'),'--headless'],env=env,creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for _ in range(300):
            time.sleep(1)
            if self.proc.poll() is not None:raise AssertionError('isolated launcher exited: '+str(self.data/'logs'))
            try:
                status=json.loads((self.data/'status.json').read_text(encoding='utf-8-sig'))
                if status.get('pid')==self.proc.pid and status.get('running'):return
                if status.get('pid')==self.proc.pid and status.get('status','').startswith('启动失败'):raise AssertionError(status['status'])
            except FileNotFoundError:pass
        raise AssertionError('isolated launcher timeout')
    def stop(self):
        if self.proc and self.proc.poll() is None:
            r=subprocess.run([str(self.app/'LabOS.exe'),'--stop'],creationflags=subprocess.CREATE_NO_WINDOW,timeout=75,capture_output=True);assert r.returncode==0
            self.proc.wait(timeout=75)
        self.proc=None
    def request(self,path,body=None,token=None,origin=False):
        headers={'Content-Type':'application/json'}
        if token:headers['Authorization']='Bearer '+token
        if origin:headers['Origin']=self.base
        req=urllib.request.Request(self.base+path,data=None if body is None else json.dumps(body,ensure_ascii=False).encode('utf8'),headers=headers)
        try:
            with urllib.request.urlopen(req,timeout=35) as r:return r.status,r.read()
        except urllib.error.HTTPError as e:return e.code,e.read()
    def ok(self,path,body=None,token=None,origin=False):
        status,raw=self.request(path,body,token,origin);result=json.loads(raw);assert status==200 and result.get('code')==200,(path,status,result.get('msg'));return result.get('data')
    def sql(self,query):
        secret=json.loads((self.data/'secrets.json').read_text(encoding='utf-8-sig'))
        env=os.environ.copy();env['PGPASSWORD']=secret['OwnerPassword'];env['PGCLIENTENCODING']='UTF8'
        r=subprocess.run([str(self.app/'runtime/postgresql/bin/psql.exe'),'-w','-X','-q','-A','-t','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',str(self.db),'-U','labos_owner','-d','labos'],input=(query+'\n').encode(),env=env,capture_output=True,timeout=30,creationflags=subprocess.CREATE_NO_WINDOW)
        assert r.returncode==0,r.stderr.decode('utf8','replace');return r.stdout.decode('utf8').strip()
    def captcha(self,code):
        secret=json.loads((self.data/'secrets.json').read_text(encoding='utf-8-sig'))
        def wire(parts):
            parts=[str(x).encode() for x in parts];return b'*'+str(len(parts)).encode()+b'\r\n'+b''.join(b'$'+str(len(x)).encode()+b'\r\n'+x+b'\r\n' for x in parts)
        with socket.create_connection(('127.0.0.1',self.cache),timeout=8) as conn:
            conn.sendall(wire(['AUTH',secret['CachePassword']])+wire(['GET','captcha_codes:'+code]));f=conn.makefile('rb');assert f.readline()==b'+OK\r\n';h=f.readline();assert h.startswith(b'$');value=f.read(int(h[1:-2]));assert f.read(2)==b'\r\n'
        try:return str(json.loads(value))
        except (ValueError,UnicodeDecodeError):return value.decode('utf8')
    def login(self,username="admin",password=None):
        _,raw=self.request('/api/captchaImage');cap=json.loads(raw);answer=self.captcha(cap['uuid']);_,raw=self.request('/api/login',{'username':username,'password':password or self.password,'code':answer,'uuid':cap['uuid']});r=json.loads(raw);assert r.get('code')==200,r.get('msg');return r['token']
source=target=None
try:
    source=App('源',0,stage)
    shutil.copy2(jar,source.app/'app/labos.jar');shutil.copytree(webdir,source.app/'web',dirs_exist_ok=True)
    for item in sqldir.glob('*.sql'):
        dest=source.app/'sql'/item.name
        if dest.exists():assert dest.read_bytes()==item.read_bytes(),'published migration changed: '+item.name
        else:shutil.copy2(item,dest)
    for sock in sockets[:4]:sock.close()
    source.start();auth=source.login()
    source.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82001,100,'隔离共同申报部门','0','0'); UPDATE sys_user SET dept_id=82001 WHERE user_id=1")
    deadline=(datetime.now(timezone.utc)+timedelta(days=4)).isoformat().replace('+00:00','Z')
    shared=source.ok('/api/lab/materials/requests',{'title':'固定部门恢复','collaborativeDeadline':deadline},auth)
    assert shared['collaborativeDepartmentId']==82001
    cat=source.ok('/api/lab/materials/categories',{'name':'游客恢复分类'},auth)['id'];reg=source.ok('/api/lab/materials/regions',{'name':'游客恢复区域'},auth)['id']
    mid=source.ok('/api/lab/materials/catalog',{'name':'游客恢复工具','spec':'一套','unit':'套','categoryId':cat,'trackingMode':'quantity'},auth)['id']
    opening=source.ok('/api/lab/materials/openings',{'title':'游客恢复期初','date':'2026-11-20'},auth)
    opening=source.ok('/api/lab/materials/openings/'+str(opening['id'])+'/items',{'version':opening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'RECOVER','quantity':'2','amount':'20'},auth)
    source.ok('/api/lab/materials/openings/'+str(opening['id'])+'/post',{'version':opening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    stocks=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=RECOVER&expiryDate=&detail=1',token=auth)['items'];assert len(stocks)==1;stock=stocks[0]['id']
    fixed={'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'RECOVER','expiryDate':'','manufacturer':'','date':'2026-11-20','adjustKind':'inventory','reason':'旧格式模式验证'}
    source.ok('/api/lab/materials/stock/adjustments',{**fixed,'direction':'increase','quantity':'1','amount':'10','requestIdempotencyKey':str(uuid.uuid4())},auth)
    source.ok('/api/lab/materials/stock/adjustments',{**fixed,'direction':'decrease','quantity':'1','amount':'10','requestIdempotencyKey':str(uuid.uuid4())},auth)
    assert source.sql("SELECT count(*) FROM lab_stock_adjustment WHERE return_cost_mode='fixed'")=='2'
    family=source.ok('/api/lab/materials/families',{'name':'游客恢复品种','requestIdempotencyKey':str(uuid.uuid4())},auth)
    source.ok('/api/lab/materials/families/membership',{'catalogId':mid,'expectedFamilyId':None,'familyId':family['id'],'reason':'隔离验证','requestIdempotencyKey':str(uuid.uuid4())},auth)
    v19Like=source.ok('/api/lab/materials/backup',token=auth);assert v19Like['platformFormat']=='ruoyi-pg-v20';v19Like['platformFormat']='ruoyi-pg-v19'
    for row in v19Like['data']['lab_opening_item']:
        for field in ('draft_name','draft_spec','draft_unit','draft_tracking','draft_region'): del row[field]
    v15Like=copy.deepcopy(v19Like);del v15Like['data']['lab_cost_return_override'];v15Like['platformFormat']='ruoyi-pg-v15'
    for row in v15Like['data']['lab_opening_item']: assert not row.pop('amount_pending')
    for row in v15Like['data']['lab_receipt_price']: assert row.pop('opening_movement_id') is None
    for row in v15Like['data']['lab_stock_adjustment']:
        for key in ['bottle_opened_on','bottle_balance_m','bottle_exit_movement_id','remainder_unit','package_capacity','measured_remainder']: assert row.pop(key) is None
    v14Like=copy.deepcopy(v15Like)
    for table in ['lab_borrow_tracking','lab_borrow_event','lab_borrow_event_unit']:del v14Like['data'][table]
    v14Like['platformFormat']='ruoyi-pg-v14';v12Like=copy.deepcopy(v14Like);del v12Like['data']['lab_inventory_count'];del v12Like['data']['lab_inventory_count_line']
    v13Like=copy.deepcopy(v12Like);v13Like['platformFormat']='ruoyi-pg-v13'
    v12Like['platformFormat']='ruoyi-pg-v12'
    v11Like=copy.deepcopy(v12Like);v11Like['platformFormat']='ruoyi-pg-v11'
    for row in v11Like['data']['lab_stock_adjustment']:del row['return_cost_mode']
    v10Like=copy.deepcopy(v11Like);v10Like['platformFormat']='ruoyi-pg-v10'
    for table in ['lab_receipt_price','lab_cost_repricing','lab_cost_correction']:del v10Like['data'][table]
    v9Like=copy.deepcopy(v10Like);v9Like['platformFormat']='ruoyi-pg-v9';del v9Like['departments']
    for row in v9Like['data']['lab_request']:del row['collaborative_department_id']
    v8Like=copy.deepcopy(v9Like);v8Like['platformFormat']='ruoyi-pg-v8';del v8Like['data']['lab_material_family'];del v8Like['data']['lab_material_family_member']
    oldLike=copy.deepcopy(v8Like);oldLike['platformFormat']='ruoyi-pg-v7';del oldLike['data']['lab_guest_borrow']
    for table in ['lab_stock','lab_stock_unit']:
        for row in oldLike['data'][table]:del row['public_borrow_id'];del row['public_borrow_enabled'];del row['public_scan_enabled']
    # An older release could record a fixed manual return against a borrow without bumping the issue version.
    legacyOpening=source.ok('/api/lab/materials/openings',{'title':'旧借用退库恢复','date':'2026-11-20'},auth)
    legacyOpening=source.ok(f"/api/lab/materials/openings/{legacyOpening['id']}/items",{'version':legacyOpening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'OLD-BORROW-RESTORE','quantity':'2','amount':'20'},auth)
    source.ok(f"/api/lab/materials/openings/{legacyOpening['id']}/post",{'version':legacyOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    legacyStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=OLD-BORROW-RESTORE&detail=1',token=auth)['items'][0]['id']
    legacyDue=(datetime.now(timezone.utc)+timedelta(days=7)).date().isoformat()
    legacyLoan=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'OLD-BORROW-RESTORE','expiryDate':'','stockId':legacyStock,'quantity':'2','purpose':'旧归还恢复','borrow':True,'expectedReturnDate':legacyDue,'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    legacyLoan=source.ok(f"/api/lab/materials/issues/{legacyLoan['id']}/dispatch",{'version':legacyLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    source.sql(f"DO $$ DECLARE a bigint; m bigint; BEGIN INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode) VALUES({legacyStock},'return','increase',1000,1000,{legacyLoan['id']},'旧借用手工退库',CURRENT_DATE,'升级前记录',1,'fixed') RETURNING id INTO a; UPDATE lab_stock SET qty_m=qty_m+1000,amount_cents=amount_cents+1000,version=version+1 WHERE id={legacyStock}; INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,1000,1000,'adjustment:'||a,1,location FROM lab_stock WHERE id={legacyStock} RETURNING id INTO m; UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a; END $$;")
    # Commit a valid quantity incident only in this disposable source; no public write endpoint exists.
    incidentOpening=source.ok('/api/lab/materials/openings',{'title':'异常备份隔离','date':'2026-11-20'},auth)
    incidentOpening=source.ok(f"/api/lab/materials/openings/{incidentOpening['id']}/items",{'version':incidentOpening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-RESTORE','quantity':'2','amount':'20'},auth)
    source.ok(f"/api/lab/materials/openings/{incidentOpening['id']}/post",{'version':incidentOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    incidentStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=INCIDENT-RESTORE&detail=1',token=auth)['items'][0]['id']
    incidentDue=(datetime.now(timezone.utc)+timedelta(days=7)).date().isoformat()
    incidentLoan=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'INCIDENT-RESTORE','expiryDate':'','stockId':incidentStock,'quantity':'2','purpose':'异常备份隔离','borrow':True,'expectedReturnDate':incidentDue,'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    incidentLoan=source.ok(f"/api/lab/materials/issues/{incidentLoan['id']}/dispatch",{'version':incidentLoan['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    incidentLoan=source.ok(f"/api/lab/materials/issues/{incidentLoan['id']}/return-borrow",{'version':incidentLoan['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    incidentReport=source.ok(f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/report",{'version':incidentLoan['version'],'kind':'damage','quantity':'1','reason':'隔离损坏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    incidentNow=source.ok(f"/api/lab/materials/issues/{incidentLoan['id']}",token=auth)['issue'];source.ok(f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/reports/{incidentReport['eventId']}/resolve",{'version':incidentNow['version'],'kind':'writeoff','quantity':'1','reason':'隔离报废','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    incidentSource=source.ok(f"/api/lab/materials/issues/{incidentLoan['id']}",token=auth)['issue'];assert incidentSource['borrowedQtyM']==0 and incidentSource['lostQtyM']==1000
    # A separately tracked unit proves incident/unit links survive backup and restore.
    unitCatalog=source.ok('/api/lab/materials/catalog',{'name':'异常恢复逐件工具','spec':'一件','unit':'件','categoryId':cat,'trackingMode':'unit'},auth)['id']
    unitOpening=source.ok('/api/lab/materials/openings',{'title':'异常逐件期初','date':'2026-11-20'},auth)
    unitOpening=source.ok(f"/api/lab/materials/openings/{unitOpening['id']}/items",{'version':unitOpening['version'],'catalogId':unitCatalog,'regionId':reg,'warehouse':'MAIN','batch':'UNIT-INCIDENT-RESTORE','quantity':'2','amount':'20'},auth)
    source.ok(f"/api/lab/materials/openings/{unitOpening['id']}/post",{'version':unitOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    unitStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={unitCatalog}&batch=UNIT-INCIDENT-RESTORE&detail=1',token=auth)['items'][0]['id']
    incidentUnits=source.ok(f'/api/lab/materials/stock/units?catalogId={unitCatalog}&batch=UNIT-INCIDENT-RESTORE',token=auth)['items'];assert len(incidentUnits)==2
    unitLoan=source.ok('/api/lab/materials/issues',{'catalogId':unitCatalog,'regionId':reg,'warehouse':'MAIN','batch':'UNIT-INCIDENT-RESTORE','expiryDate':'','stockId':unitStock,'quantity':'1','purpose':'逐件异常恢复','borrow':True,'expectedReturnDate':incidentDue,'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    unitLoan=source.ok(f"/api/lab/materials/issues/{unitLoan['id']}/dispatch",{'version':unitLoan['version'],'unitCodes':[incidentUnits[0]['code']],'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    source.ok(f"/api/lab/materials/incidents/issues/{unitLoan['id']}/report",{'version':unitLoan['version'],'kind':'loss','quantity':'1','reason':'隔离逐件丢失','unitCodes':[incidentUnits[0]['code']],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    assert source.ok(f"/api/lab/materials/stock/units?unitId={incidentUnits[0]['id']}&status=lost",token=auth)['total']==1
    label=source.ok('/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':stock,'allowGuest':True},auth)['code']
    secret=str(uuid.uuid4());due=(datetime.now(timezone.utc)+timedelta(days=7)).date().isoformat()
    source.ok(f'/api/lab/public-borrow/items/stock/{label}/requests',{'claim':secret,'borrowerName':'恢复游客','contact':'隔离部门','purpose':'恢复验证','quantity':'2','expectedReturnDate':due},origin=True)
    guest=next(x for x in source.ok('/api/lab/materials/guest-borrows',token=auth)['items'] if x['borrowerName']=='恢复游客')
    approved=source.ok(f"/api/lab/materials/guest-borrows/{guest['id']}/approve",{'version':guest['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    source.ok('/api/lab/public-borrow/return',{'claim':secret,'quantity':'1'},origin=True)
    # A second guest has a real outstanding request, then one item is recorded as damaged.
    guestOpening=source.ok('/api/lab/materials/openings',{'title':'游客异常期初','date':'2026-11-20'},auth)
    guestOpening=source.ok(f"/api/lab/materials/openings/{guestOpening['id']}/items",{'version':guestOpening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'GUEST-INCIDENT-RESTORE','quantity':'2','amount':'20'},auth)
    source.ok(f"/api/lab/materials/openings/{guestOpening['id']}/post",{'version':guestOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    guestStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=GUEST-INCIDENT-RESTORE&detail=1',token=auth)['items'][0]['id']
    guestLabel=source.ok('/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':guestStock,'allowGuest':True},auth)['code'];guestClaim=str(uuid.uuid4())
    source.ok(f'/api/lab/public-borrow/items/stock/{guestLabel}/requests',{'claim':guestClaim,'borrowerName':'异常恢复游客','contact':'隔离部门','purpose':'异常恢复','quantity':'2','expectedReturnDate':due},origin=True)
    guestRow=next(x for x in source.ok('/api/lab/materials/guest-borrows',token=auth)['items'] if x['borrowerName']=='异常恢复游客')
    guestPosted=source.ok(f"/api/lab/materials/guest-borrows/{guestRow['id']}/approve",{'version':guestRow['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth);source.ok('/api/lab/public-borrow/return',{'claim':guestClaim,'quantity':'2'},origin=True)
    guestIssue=source.ok(f"/api/lab/materials/issues/{guestPosted['issueId']}",token=auth)['issue'];guestReport=source.ok(f"/api/lab/materials/incidents/issues/{guestPosted['issueId']}/report",{'version':guestIssue['version'],'kind':'damage','quantity':'1','reason':'游客物品损坏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    guestState=source.ok('/api/lab/public-borrow/claim',{'claim':guestClaim},origin=True);assert guestState['borrowedQtyM']==1000 and guestState['damagedQtyM']==1000 and guestState['returnRequestedM']==1000
    lostGuestOpening=source.ok('/api/lab/materials/openings',{'title':'游客找回期初','date':'2026-11-20'},auth)
    lostGuestOpening=source.ok(f"/api/lab/materials/openings/{lostGuestOpening['id']}/items",{'version':lostGuestOpening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'GUEST-FOUND-RESTORE','quantity':'2','amount':'20'},auth)
    source.ok(f"/api/lab/materials/openings/{lostGuestOpening['id']}/post",{'version':lostGuestOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    lostGuestStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=GUEST-FOUND-RESTORE&detail=1',token=auth)['items'][0]['id']
    lostGuestLabel=source.ok('/api/lab/materials/guest-borrows/labels/prepare',{'kind':'stock','id':lostGuestStock,'allowGuest':True},auth)['code'];lostGuestClaim=str(uuid.uuid4())
    source.ok(f'/api/lab/public-borrow/items/stock/{lostGuestLabel}/requests',{'claim':lostGuestClaim,'borrowerName':'找回隔离游客','contact':'隔离部门','purpose':'找回恢复','quantity':'2','expectedReturnDate':due},origin=True)
    lostGuestRow=next(x for x in source.ok('/api/lab/materials/guest-borrows',token=auth)['items'] if x['borrowerName']=='找回隔离游客')
    lostGuestPosted=source.ok(f"/api/lab/materials/guest-borrows/{lostGuestRow['id']}/approve",{'version':lostGuestRow['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    lostGuestIssue=source.ok(f"/api/lab/materials/issues/{lostGuestPosted['issueId']}",token=auth)['issue'];lostGuestReport=source.ok(f"/api/lab/materials/incidents/issues/{lostGuestPosted['issueId']}/report",{'version':lostGuestIssue['version'],'kind':'loss','quantity':'1','reason':'游客物品丢失','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    lostGuestIssue=source.ok(f"/api/lab/materials/issues/{lostGuestPosted['issueId']}",token=auth)['issue'];source.ok(f"/api/lab/materials/issues/{lostGuestPosted['issueId']}/return-borrow",{'version':lostGuestIssue['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},auth)
    lostGuestState=source.ok('/api/lab/public-borrow/claim',{'claim':lostGuestClaim},origin=True);assert lostGuestState['status']=='issued' and lostGuestState['borrowedQtyM']==0 and lostGuestState['lostQtyM']==1000
    # Create a second isolated stock with two unknown receipt sources and a partially returned loan.
    def zeroReceipt():
        line={'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2'}
        draft=source.ok('/api/lab/materials/requests/batch-draft',{'title':'补价恢复隔离单','items':[line],'requestIdempotencyKey':str(uuid.uuid4())},auth)
        order=source.ok(f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},auth);item=order['items'][0]
        body={'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[{'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PRICE-BACKUP','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}]}
        source.ok(f"/api/lab/materials/requests/{order['id']}/receipts/confirm",body,auth)
        row=source.ok(f"/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=PRICE-BACKUP&expiryDate=&detail=1",token=auth)['items'][0]
        receipt=source.ok(f"/api/lab/materials/receipts?requestId={order['id']}",token=auth)['items'][0]
        return order['id'],row['id'],receipt['id']
    priceOrder,priceStock,pricedReceipt=zeroReceipt();otherOrder,otherStock,otherReceipt=zeroReceipt();assert otherStock==priceStock
    loan=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PRICE-BACKUP','expiryDate':'','stockId':priceStock,'quantity':'1','purpose':'补价恢复借用','borrow':True,'expectedReturnDate':due,'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    dispatchBody={'version':loan['version'],'requestIdempotencyKey':str(uuid.uuid4())}
    issued=source.ok(f"/api/lab/materials/issues/{loan['id']}/dispatch",dispatchBody,auth)['issue']
    source.ok(f"/api/lab/materials/issues/{loan['id']}/return-borrow",{'version':issued['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},auth)
    srcMove=int(source.sql(f"SELECT id FROM lab_movement WHERE stock_id={priceStock} AND source='receipt:{pricedReceipt}'"))
    issueMove=int(source.sql(f"SELECT movement_id FROM lab_issue_item WHERE issue_id={loan['id']} AND stock_id={priceStock}"))
    returnMove=int(source.sql(f"SELECT movement_id FROM lab_stock_adjustment WHERE issue_id={loan['id']} AND stock_id={priceStock} AND kind='return'"))
    price=source.ok(f'/api/lab/materials/receipts/{pricedReceipt}/price',token=auth)
    firstPriceBody={'stockId':price['stockId'],'stockVersion':price['stockVersion'],'priceVersion':price['priceVersion'],'amount':'20','reason':'隔离首次补价','requestIdempotencyKey':str(uuid.uuid4())}
    priced=source.ok(f'/api/lab/materials/receipts/{pricedReceipt}/price',firstPriceBody,auth)
    repriced=source.ok(f'/api/lab/materials/receipts/{pricedReceipt}/price',{'stockId':priced['stockId'],'stockVersion':priced['stockVersion'],'priceVersion':priced['priceVersion'],'amount':'25','reason':'隔离再次调价','requestIdempotencyKey':str(uuid.uuid4())},auth)
    assert repriced['amountCents']==2500 and repriced['stockAmountPending']
    # Verify chronological visibility survives cross-instance backup/restore.
    def orderedReceipt(pending):
        line={'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2'}
        draft=source.ok('/api/lab/materials/requests/batch-draft',{'title':'先后顺序恢复','items':[line],'requestIdempotencyKey':str(uuid.uuid4())},auth)
        order=source.ok(f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},auth);item=order['items'][0]
        row={'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'ORDER-RESTORE','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}
        row.update({'amountPending':True} if pending else {'amount':'20'})
        source.ok(f"/api/lab/materials/requests/{order['id']}/receipts/confirm",{'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[row]},auth)
    orderedReceipt(False)
    orderStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=ORDER-RESTORE&detail=1',token=auth)['items'][0]['id']
    orderIssue=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'ORDER-RESTORE','expiryDate':'','stockId':orderStock,'quantity':'1','purpose':'先后金额恢复','requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
    source.ok(f"/api/lab/materials/issues/{orderIssue['id']}/dispatch",{'version':orderIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    orderedReceipt(True)
    beforeRestore=source.ok(f"/api/lab/materials/issues/{orderIssue['id']}",token=auth)['issue'];assert not beforeRestore['amountPending'] and beforeRestore['amountCents']==1000
    countRow=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=ORDER-RESTORE&detail=1',token=auth)['items'][0]
    physical=source.ok('/api/lab/materials/stock/adjustments',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'ORDER-RESTORE','expiryDate':'','manufacturer':'','stockId':orderStock,'stockVersion':countRow['version'],'date':'2026-11-20','adjustKind':'inventory','direction':'increase','quantity':'1','countedQuantity':'4','amount':'10','reason':'盘点恢复验证','physicalCount':True,'requestIdempotencyKey':str(uuid.uuid4())},auth)
    task=source.ok('/api/lab/materials/inventory-counts',{'title':'恢复无差异盘点','stockIds':[orderStock],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    # App.request uses POST by default; PUT is sent explicitly for a draft line.
    taskLine=task['lines'][0]['id'];saveBody={'version':task['version'],'countedQuantity':'4','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
    request=urllib.request.Request(source.base+f"/api/lab/materials/inventory-counts/{task['id']}/lines/{taskLine}",data=json.dumps(saveBody).encode(),headers={'Content-Type':'application/json','Authorization':'Bearer '+auth},method='PUT')
    with urllib.request.urlopen(request,timeout=35) as response:saveResult=json.loads(response.read());assert saveResult.get('code')==200,saveResult
    task=saveResult['data'];taskSubmit={'version':task['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())}
    completedTask=source.ok(f"/api/lab/materials/inventory-counts/{task['id']}/submit",taskSubmit,auth);assert completedTask['status']=='completed'
    diffTask=source.ok('/api/lab/materials/inventory-counts',{'title':'恢复差异盘点','stockIds':[orderStock],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    diffLine=diffTask['lines'][0]['id'];diffBody={'version':diffTask['version'],'countedQuantity':'3','amount':'10','reason':'恢复盘亏','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
    req=urllib.request.Request(source.base+f"/api/lab/materials/inventory-counts/{diffTask['id']}/lines/{diffLine}",data=json.dumps(diffBody,ensure_ascii=False).encode(),headers={'Content-Type':'application/json','Authorization':'Bearer '+auth},method='PUT')
    with urllib.request.urlopen(req,timeout=35) as response:diffResult=json.loads(response.read());assert diffResult.get('code')==200,diffResult
    diffTask=diffResult['data'];diffTask=source.ok(f"/api/lab/materials/inventory-counts/{diffTask['id']}/submit",{'version':diffTask['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},auth);assert diffTask['lines'][0]['adjustmentId']
    draftTask=source.ok('/api/lab/materials/inventory-counts',{'title':'恢复未完成盘点','stockIds':[orderStock],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    # Optional real fixed-return correction; SQL only reconstructs the old release's fixed return.
    fixedRestore=os.environ.get('LABOS_FIXED_RETURN_RESTORE')=='1'
    if fixedRestore:
        fixedLine={'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2'}
        fixedDraft=source.ok('/api/lab/materials/requests/batch-draft',{'title':'固定退库纠偏恢复','items':[fixedLine],'requestIdempotencyKey':str(uuid.uuid4())},auth)
        fixedOrder=source.ok(f"/api/lab/materials/requests/{fixedDraft['id']}/submit",{'requestVersion':fixedDraft['version']},auth);fixedItem=fixedOrder['items'][0]
        fixedRow={'itemId':fixedItem['id'],'itemVersion':fixedItem['version'],'quantity':'2','amountPending':True,'date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'FIXED-RESTORE','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}
        source.ok(f"/api/lab/materials/requests/{fixedOrder['id']}/receipts/confirm",{'version':fixedOrder['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[fixedRow]},auth)
        fixedStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=FIXED-RESTORE&detail=1',token=auth)['items'][0]['id'];fixedReceipt=source.ok(f"/api/lab/materials/receipts?requestId={fixedOrder['id']}",token=auth)['items'][0]['id']
        fixedIssue=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'FIXED-RESTORE','expiryDate':'','stockId':fixedStock,'quantity':'1','purpose':'固定金额退库恢复','requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
        source.ok(f"/api/lab/materials/issues/{fixedIssue['id']}/dispatch",{'version':fixedIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
        source.sql(f"DO $$ DECLARE a bigint; m bigint; BEGIN INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode) VALUES({fixedStock},'return','increase',1000,0,{fixedIssue['id']},'旧固定零额退库',CURRENT_DATE,'仅隔离测试',1,'fixed') RETURNING id INTO a; UPDATE lab_stock SET qty_m=qty_m+1000,version=version+1 WHERE id={fixedStock}; INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,1000,0,'adjustment:'||a,1,location FROM lab_stock WHERE id={fixedStock} RETURNING id INTO m; UPDATE lab_stock_adjustment SET movement_id=m WHERE id=a; END $$;")
        fixedAdjustment=int(source.sql(f"SELECT id FROM lab_stock_adjustment WHERE issue_id={fixedIssue['id']} AND kind='return'"));fixedPrice=source.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',token=auth)
        fixedBody={'stockId':fixedStock,'stockVersion':fixedPrice['stockVersion'],'priceVersion':fixedPrice['priceVersion'],'amount':'20','reason':'核实原固定退库金额','returnOverrides':[{'adjustmentId':fixedAdjustment,'amount':'10'}],'requestIdempotencyKey':str(uuid.uuid4())}
        assert source.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price/preview',fixedBody,auth)['returnChanges']==1
        assert source.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',fixedBody,auth)['amountCents']==2000
        assert source.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',fixedBody,auth)['amountCents']==2000
        assert source.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fixedStock}")=='2000:2000'
    pendingUndoRestore=os.environ.get('LABOS_PENDING_REVERSED_RESTORE')=='1'
    if pendingUndoRestore:
        def pendingUndoReceipt(pending):
            itemLine={'catalogId':mid,'categoryId':cat,'regionId':reg,'warehouse':'MAIN','quantity':'2'}
            draft=source.ok('/api/lab/materials/requests/batch-draft',{'title':'待补冲正恢复','items':[itemLine],'requestIdempotencyKey':str(uuid.uuid4())},auth)
            order=source.ok(f"/api/lab/materials/requests/{draft['id']}/submit",{'requestVersion':draft['version']},auth);item=order['items'][0]
            row={'itemId':item['id'],'itemVersion':item['version'],'quantity':'2','date':'2026-11-20','manufacturerStatus':'known','manufacturer':'','batch':'PENDING-UNDO-RESTORE','expiryDate':'','location':'','note':'','rejectedQuantity':'0'}
            row.update({'amountPending':True} if pending else {'amount':'20'})
            source.ok(f"/api/lab/materials/requests/{order['id']}/receipts/confirm",{'version':order['version'],'requestIdempotencyKey':str(uuid.uuid4()),'items':[row]},auth)
            receipt=source.ok(f"/api/lab/materials/receipts?requestId={order['id']}",token=auth)['items'][0]['id'];return order['id'],receipt
        pendingUndoReceipt(False);undoOrder,undoReceipt=pendingUndoReceipt(True);undoOrder2,undoReceipt2=pendingUndoReceipt(True)
        undoStock=source.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-UNDO-RESTORE&detail=1',token=auth)['items'][0]['id']
        for orderId,receiptId in [(undoOrder,undoReceipt),(undoOrder2,undoReceipt2)]:
            order=source.ok(f'/api/lab/materials/requests/{orderId}',token=auth)
            source.ok(f'/api/lab/materials/receipts/{receiptId}/reverse',{'requestVersion':order['version'],'version':order['items'][0]['version'],'reason':'多笔隔离冲正恢复','requestIdempotencyKey':str(uuid.uuid4())},auth)
        undoIssue=source.ok('/api/lab/materials/issues',{'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-UNDO-RESTORE','expiryDate':'','stockId':undoStock,'quantity':'1','purpose':'冲正后发放恢复','requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
        undoIssue=source.ok(f"/api/lab/materials/issues/{undoIssue['id']}/dispatch",{'version':undoIssue['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)['issue']
        assert not undoIssue['amountPending'] and undoIssue['amountCents']==1000
    restoreOpening=source.ok('/api/lab/materials/openings',{'title':'待补期初恢复','date':'2026-11-20'},auth)
    restoreOpening=source.ok(f"/api/lab/materials/openings/{restoreOpening['id']}/items",{'version':restoreOpening['version'],'catalogId':mid,'regionId':reg,'warehouse':'MAIN','batch':'PENDING-OPENING-RESTORE','quantity':'2','amountPending':True},auth)
    source.ok(f"/api/lab/materials/openings/{restoreOpening['id']}/post",{'version':restoreOpening['version'],'requestIdempotencyKey':str(uuid.uuid4())},auth)
    openingPriceRoute=f"/api/lab/materials/opening-items/{restoreOpening['items'][0]['id']}/price"
    restoreDraft=source.ok('/api/lab/materials/openings',{'title':'待建档草稿恢复','date':'2026-11-20'},auth)
    restoreDraftPath=f"/api/lab/materials/openings/{restoreDraft['id']}"
    restoreDraft=source.ok(restoreDraftPath+'/items',{'version':restoreDraft['version'],'name':'未建档盘库试剂','unit':'瓶',
                            'quantity':'3','regionName':'恢复测试室','location':'恢复试剂柜 / 第二层'},auth)
    payload=source.ok('/api/lab/materials/backup',token=auth);assert len(payload['data']['lab_guest_borrow'])==3 and len(payload['data']['lab_receipt_price'])==4+int(fixedRestore)+2*int(pendingUndoRestore) and len(payload['data']['lab_cost_correction'])==(9 if fixedRestore else 6)
    if fixedRestore:assert len(payload['data']['lab_cost_return_override'])==1
    # Backup row order is not authoritative; the validator must reconstruct event order by identity.
    payload['data']['lab_cost_repricing'].reverse();payload['data']['lab_cost_correction'].reverse()
    payload['data']['lab_borrow_event'].reverse()  # report must be restored before its dependent resolution
    source.stop();time.sleep(2)
    target=App('目标',4,source.app)
    for sock in sockets[4:]:sock.close()
    target.start();targetToken=target.login()
    target.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82002,100,'隔离共同申报部门','0','0')")
    assert target.ok('/api/lab/materials/backup/preflight',v9Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v10Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v11Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v12Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v13Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v14Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v15Like,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v19Like,targetToken)['totalRows']>0
    # A same numeric source ID in target must not substitute for the matching department path.
    target.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82001,100,'其他部门','0','0')")
    target.sql("UPDATE sys_dept SET dept_name='不匹配' WHERE dept_id=82002")
    status,raw=target.request('/api/lab/materials/backup/preflight',payload,targetToken);assert status in (400,409),(status,raw)
    target.sql("UPDATE sys_dept SET dept_name='隔离共同申报部门' WHERE dept_id=82002")
    target.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82003,100,'隔离共同申报部门','0','0')")
    status,raw=target.request('/api/lab/materials/backup/preflight',payload,targetToken);assert status in (400,409),(status,raw)
    target.sql("DELETE FROM sys_dept WHERE dept_id=82003")
    assert target.ok('/api/lab/materials/backup/preflight',oldLike,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/backup/preflight',v8Like,targetToken)['totalRows']>0
    # Equal-and-opposite corruption keeps the final stock total but must fail per-event replay.
    badIncident=copy.deepcopy(payload);next(x for x in badIncident['data']['lab_borrow_event'] if x['issue_id']==incidentLoan['id'] and x['kind']=='damage')['qty_m']=2000
    status,raw=target.request('/api/lab/materials/backup/preflight',badIncident,targetToken);assert status in (400,409) and '借用异常' in json.loads(raw).get('msg',''),(status,raw)
    badUnitIncident=copy.deepcopy(payload);next(x for x in badUnitIncident['data']['lab_borrow_event_unit'] if x['unit_id']==incidentUnits[0]['id'])['unit_id']=incidentUnits[1]['id']
    status,raw=target.request('/api/lab/materials/backup/preflight',badUnitIncident,targetToken);assert status in (400,409) and '借用异常' in json.loads(raw).get('msg',''),(status,raw)
    badIncidentAmount=copy.deepcopy(payload);next(x for x in badIncidentAmount['data']['lab_issue_item'] if x['issue_id']==incidentLoan['id'])['amount_cents']+=1
    status,raw=target.request('/api/lab/materials/backup/preflight',badIncidentAmount,targetToken);assert status in (400,409) and '补价' in json.loads(raw).get('msg',''),(status,raw)
    badGuestIncident=copy.deepcopy(payload);next(x for x in badGuestIncident['data']['lab_guest_borrow'] if x['id']==guestRow['id'])['return_requested_m']=2000
    status,raw=target.request('/api/lab/materials/backup/preflight',badGuestIncident,targetToken);assert status in (400,409) and '游客' in json.loads(raw).get('msg',''),(status,raw)
    badTask=copy.deepcopy(payload);next(x for x in badTask['data']['lab_inventory_count_line'] if x['id']==taskLine)['counted_qty_m']-=1000
    status,raw=target.request('/api/lab/materials/backup/preflight',badTask,targetToken);assert status in (400,409) and '盘点' in json.loads(raw).get('msg',''),(status,raw)
    badCost=copy.deepcopy(payload);byMove={x['movement_id']:x for x in badCost['data']['lab_cost_correction']};byMove[srcMove]['delta_cents']+=1;byMove[issueMove]['delta_cents']-=1
    status,raw=target.request('/api/lab/materials/backup/preflight',badCost,targetToken);assert status in (400,409),(status,raw)
    badCutoff=copy.deepcopy(payload);badCutoff['data']['lab_cost_repricing'][0]['through_movement_id']=srcMove
    status,raw=target.request('/api/lab/materials/backup/preflight',badCutoff,targetToken);assert status in (400,409),(status,raw)
    badReason=copy.deepcopy(payload);badReason['data']['lab_cost_repricing'][0]['reason']='异常\n原因'
    status,raw=target.request('/api/lab/materials/backup/preflight',badReason,targetToken);assert status in (400,409),(status,raw)
    badReference=copy.deepcopy(payload);badReference['data']['lab_cost_correction'][0]['movement_id']=999999999
    status,raw=target.request('/api/lab/materials/backup/preflight',badReference,targetToken);assert status in (400,409),(status,raw)
    bad=copy.deepcopy(payload);bad['data']['lab_guest_borrow'][0]['issue_id']=999999999
    status,raw=target.request('/api/lab/materials/backup/preflight',bad,targetToken);badResult=json.loads(raw)
    assert status>=400 or badResult.get('code') in (400,409),(status,badResult)
    badMode=copy.deepcopy(payload);badMode['data']['lab_stock_adjustment'][0]['return_cost_mode']='proportional'
    status,raw=target.request('/api/lab/materials/backup/preflight',badMode,targetToken);assert status in (400,409),(status,raw)
    badFamily=copy.deepcopy(payload);badFamily['data']['lab_material_family_member'][0]['family_id']=999999999
    status,raw=target.request('/api/lab/materials/backup/preflight',badFamily,targetToken);badFamilyResult=json.loads(raw)
    assert status>=400 or badFamilyResult.get('code') in (400,409),(status,badFamilyResult)
    if fixedRestore:
        for field,value in [('stock_id',stock),('adjustment_id',99999999),('movement_id',99999999),('repricing_id',99999999),('previous_cents',1),('corrected_cents',999)]:
            corrupted=copy.deepcopy(payload);corrupted['data']['lab_cost_return_override'][0][field]=value
            status,_=target.request('/api/lab/materials/backup/preflight',corrupted,targetToken);assert status in (400,409),(field,status)
        duplicate=copy.deepcopy(payload);duplicate['data']['lab_cost_return_override'].append(copy.deepcopy(duplicate['data']['lab_cost_return_override'][0]))
        status,_=target.request('/api/lab/materials/backup/preflight',duplicate,targetToken);assert status in (400,409)
        missing=copy.deepcopy(payload);missing['data']['lab_cost_return_override'].clear()
        status,_=target.request('/api/lab/materials/backup/preflight',missing,targetToken);assert status in (400,409)
        fixedCorrections=[x for x in payload['data']['lab_cost_correction'] if x['stock_id']==fixedStock]
        balanced=copy.deepcopy(payload);rows=[x for x in balanced['data']['lab_cost_correction'] if x['stock_id']==fixedStock];rows[0]['delta_cents']+=1;rows[1]['delta_cents']-=1
        status,_=target.request('/api/lab/materials/backup/preflight',balanced,targetToken);assert status in (400,409)
        print('PASS nonempty fixed-return backup rejects missing, duplicate, cross-stock and balanced tampering',flush=True)
    assert target.ok('/api/lab/materials/backup/preflight',payload,targetToken)['totalRows']>0
    assert target.ok('/api/lab/materials/restore',payload,targetToken)['restored']
    pendingLine=target.ok(restoreDraftPath,token=targetToken)['items'][0]
    assert (pendingLine['catalogId'],pendingLine['regionId'],pendingLine['regionName'],pendingLine['location'])==(None,None,'恢复测试室','恢复试剂柜 / 第二层')
    postedDraft=target.ok(restoreDraftPath+'/post',{'version':restoreDraft['version'],'requestIdempotencyKey':str(uuid.uuid4())},targetToken)['opening']
    assert postedDraft['items'][0]['catalogId'] and postedDraft['items'][0]['location']=='恢复试剂柜 / 第二层'
    print('PASS v19 backup preflight and v20 draft restores and posts with its original physical location',flush=True)
    if fixedRestore:
        assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fixedStock}")=='2000:2000'
        restored=target.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',token=targetToken)
        status,_=target.request(f'/api/lab/materials/receipts/{fixedReceipt}/price/preview',{'stockId':fixedStock,'stockVersion':restored['stockVersion'],'priceVersion':restored['priceVersion'],'amount':'30'},targetToken);assert status in (400,409)
        nextBody={'stockId':fixedStock,'stockVersion':restored['stockVersion'],'priceVersion':restored['priceVersion'],'amount':'30','reason':'恢复后核实金额','returnOverrides':[{'adjustmentId':fixedAdjustment,'amount':'15'}],'requestIdempotencyKey':str(uuid.uuid4())}
        assert target.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',nextBody,targetToken)['amountCents']==3000
        assert target.ok(f'/api/lab/materials/receipts/{fixedReceipt}/price',nextBody,targetToken)['amountCents']==3000
        assert target.sql(f"SELECT count(*) FROM lab_cost_return_override WHERE stock_id={fixedStock}")=='2'
        assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={fixedStock}")=='2000:3000'
        assert len(target.ok('/api/lab/materials/backup',token=targetToken)['data']['lab_cost_return_override'])==2
        print('PASS fixed-return correction survives restore and explicit later correction with idempotent replay',flush=True)
    if pendingUndoRestore:
        recoveredStock=target.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=PENDING-UNDO-RESTORE&detail=1',token=targetToken)['items'][0]
        assert not recoveredStock['amountPending'] and recoveredStock['amountCents']==1000 and recoveredStock['qtyM']==1000
        recoveredIssue=target.ok(f"/api/lab/materials/issues/{undoIssue['id']}",token=targetToken)['issue'];assert not recoveredIssue['amountPending'] and recoveredIssue['amountCents']==1000
        historical=target.ok(f'/api/lab/materials/receipts?requestId={undoOrder}',token=targetToken)['items'];assert len(historical)==2 and all(x['amountPending'] and 'amountCents' not in x for x in historical)
        for receiptId,amount in [(undoReceipt,'30'),(undoReceipt2,'40')]:
            undonePrice=target.ok(f'/api/lab/materials/receipts/{receiptId}/price',token=targetToken);assert undonePrice['state']=='pending' and not undonePrice['stockAmountPending']
            target.ok(f'/api/lab/materials/receipts/{receiptId}/price',{'stockId':undoStock,'stockVersion':undonePrice['stockVersion'],'priceVersion':undonePrice['priceVersion'],'amount':amount,'reason':'恢复后补充冲正金额','requestIdempotencyKey':str(uuid.uuid4())},targetToken)
            assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={undoStock}")=='1000:1000'
            assert target.ok(f"/api/lab/materials/issues/{undoIssue['id']}",token=targetToken)['issue']['amountCents']==1000
        print('PASS multiple reversed pending sources survive restore without tainting later amounts; historical pricing is neutral',flush=True)
    restoredOpeningPrice=target.ok(openingPriceRoute,token=targetToken);assert restoredOpeningPrice['state']=='pending' and restoredOpeningPrice['amountCents'] is None
    zero=target.ok(openingPriceRoute,{'stockId':restoredOpeningPrice['stockId'],'stockVersion':restoredOpeningPrice['stockVersion'],'priceVersion':restoredOpeningPrice['priceVersion'],'amount':'0','reason':'经核实为无偿物资','requestIdempotencyKey':str(uuid.uuid4())},targetToken)
    assert zero['state']=='confirmed' and zero['amountCents']==0 and not zero['stockAmountPending']
    print('PASS pending opening restores with original source and confirms actual zero distinctly',flush=True)
    restoredIncident=target.ok(f"/api/lab/materials/issues/{incidentLoan['id']}",token=targetToken)['issue'];assert restoredIncident['borrowedQtyM']==0 and restoredIncident['lostQtyM']==1000 and not restoredIncident['canReturnBorrow']
    assert target.sql(f"SELECT string_agg(kind,',' ORDER BY sequence) FROM lab_borrow_event WHERE issue_id={incidentLoan['id']}")=='damage,writeoff'
    restoredIncidentDetail=target.ok(f"/api/lab/materials/incidents/issues/{incidentLoan['id']}",token=targetToken);writtenEvent=next(x for x in restoredIncidentDetail['events'] if x['kind']=='writeoff')
    foundWrittenBody={'version':restoredIncidentDetail['issue']['version'],'kind':'found','quantity':'1','reason':'报废记录核实找回','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
    recoveredIncident=target.ok(f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/reports/{writtenEvent['id']}/resolve",foundWrittenBody,targetToken)
    assert recoveredIncident['lostQtyM']==0 and target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={incidentStock}")=='2000:2000'
    print('PASS nonempty incident journal restores in sequence and preserves lost/returned quantities',flush=True)
    restoredUnit=target.ok(f"/api/lab/materials/stock/units?unitId={incidentUnits[0]['id']}&status=lost",token=targetToken);assert restoredUnit['total']==1
    unitTrace=target.ok(f"/api/lab/materials/stock/units/{incidentUnits[0]['id']}/movements",token=targetToken);assert unitTrace['unit']['status']=='lost' and any(x['kind']=='loss' for x in unitTrace['incidents'])
    restoredUnitDetail=target.ok(f"/api/lab/materials/incidents/issues/{unitLoan['id']}",token=targetToken);unitLoss=next(x for x in restoredUnitDetail['events'] if x['kind']=='loss')
    wrongUnitFound={'version':restoredUnitDetail['issue']['version'],'kind':'found','quantity':'1','reason':'错误单件校验','date':'2026-11-20','unitCodes':[incidentUnits[1]['code']],'requestIdempotencyKey':str(uuid.uuid4())}
    status,raw=target.request(f"/api/lab/materials/incidents/issues/{unitLoan['id']}/reports/{unitLoss['id']}/resolve",wrongUnitFound,targetToken);assert status==409,(status,raw)
    assert target.ok(f"/api/lab/materials/stock/units?unitId={incidentUnits[0]['id']}&status=lost",token=targetToken)['total']==1
    recoveredUnit=target.ok(f"/api/lab/materials/incidents/issues/{unitLoan['id']}/reports/{unitLoss['id']}/resolve",{'version':restoredUnitDetail['issue']['version'],'kind':'found','quantity':'1','reason':'单件核实找回','date':'2026-11-20','unitCodes':[incidentUnits[0]['code']],'requestIdempotencyKey':str(uuid.uuid4())},targetToken)
    assert recoveredUnit['lostQtyM']==0 and target.ok(f"/api/lab/materials/stock/units?unitId={incidentUnits[0]['id']}&status=in_stock",token=targetToken)['total']==1
    print('PASS nonempty unit incident preserves exact lost identity and trace through restore',flush=True)
    restoredGuest=target.ok('/api/lab/public-borrow/claim',{'claim':guestClaim},origin=True);assert restoredGuest['borrowedQtyM']==1000 and restoredGuest['damagedQtyM']==1000 and restoredGuest['returnRequestedM']==1000
    guestIssue=target.ok(f"/api/lab/materials/issues/{guestPosted['issueId']}",token=targetToken)['issue'];guestIssue=target.ok(f"/api/lab/materials/issues/{guestPosted['issueId']}/return-borrow",{'version':guestIssue['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['issue'];assert guestIssue['borrowedQtyM']==0 and guestIssue['damagedQtyM']==1000
    guestAfter=target.ok('/api/lab/public-borrow/claim',{'claim':guestClaim},origin=True);assert guestAfter['status']=='issued' and guestAfter['borrowedQtyM']==0 and guestAfter['returnRequestedM'] is None
    assert any(x['issue_id']==guestPosted['issueId'] and x['kind']=='return' for x in target.ok('/api/lab/materials/backup',token=targetToken)['data']['lab_borrow_event'])
    if os.environ.get('LABOS_UI_BATCH_SMOKE')=='1':
        env=os.environ.copy();env.update({'LABOS_UI_URL':target.base,'LABOS_UI_GUEST_CODE':guestLabel,'LABOS_UI_GUEST_CLAIM':guestClaim})
        browser=subprocess.run(['node',str(pathlib.Path(__file__).with_name('materials-incident-guest-ui.cjs'))],env=env,capture_output=True,text=True,encoding='utf-8',timeout=90,creationflags=subprocess.CREATE_NO_WINDOW);assert browser.returncode==0,(browser.stdout,browser.stderr);print(browser.stdout.strip(),flush=True)
    repairedGuest=target.ok(f"/api/lab/materials/incidents/issues/{guestPosted['issueId']}/reports/{guestReport['eventId']}/resolve",{'version':guestIssue['version'],'kind':'repair','quantity':'1','reason':'隔离维修完成','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},targetToken);assert repairedGuest['damagedQtyM']==0 and repairedGuest['returnedQtyM']==2000
    assert target.ok('/api/lab/public-borrow/claim',{'claim':guestClaim},origin=True)['status']=='returned'
    print('PASS guest incident restores with clamped requests and records subsequent normal return',flush=True)
    restoredLostGuest=target.ok('/api/lab/public-borrow/claim',{'claim':lostGuestClaim},origin=True);assert restoredLostGuest['status']=='issued' and restoredLostGuest['borrowedQtyM']==0 and restoredLostGuest['lostQtyM']==1000
    lostGuestCurrent=target.ok(f"/api/lab/materials/issues/{lostGuestPosted['issueId']}",token=targetToken)['issue']
    target.ok(f"/api/lab/materials/incidents/issues/{lostGuestPosted['issueId']}/reports/{lostGuestReport['eventId']}/resolve",{'version':lostGuestCurrent['version'],'kind':'found','quantity':'1','reason':'游客物品核实找回','date':'2026-11-20','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())},targetToken)
    assert target.ok('/api/lab/public-borrow/claim',{'claim':lostGuestClaim},origin=True)['status']=='returned';assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={lostGuestStock}")=='2000:2000'
    print('PASS guest loss survives restore and becomes returned only after found item is received',flush=True)
    restoredLegacy=target.ok(f"/api/lab/materials/issues/{legacyLoan['id']}",token=targetToken)['issue'];assert restoredLegacy['borrowedQtyM']==1000
    restoredLegacy=target.ok(f"/api/lab/materials/issues/{legacyLoan['id']}/return-borrow",{'version':restoredLegacy['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['issue'];assert restoredLegacy['borrowedQtyM']==0
    assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={legacyStock}")=='2000:2000'
    print('PASS historical fixed borrow return survives restore and remaining quantity returns normally',flush=True)
    restoredTask=target.ok(f"/api/lab/materials/inventory-counts/{task['id']}",token=targetToken);assert restoredTask['status']=='completed' and restoredTask['lines'][0]['countedQtyM']==4000 and restoredTask['lines'][0]['adjustmentId'] is None
    assert target.ok(f"/api/lab/materials/inventory-counts/{task['id']}/submit",taskSubmit,targetToken)['status']=='completed'
    restoredDraft=target.ok(f"/api/lab/materials/inventory-counts/{draftTask['id']}",token=targetToken);assert restoredDraft['status']=='draft' and restoredDraft['lines'][0]['countedQtyM'] is None
    addRestored={'version':restoredDraft['version'],'stockIds':[stock],'requestIdempotencyKey':str(uuid.uuid4())}
    restoredDraft=target.ok(f"/api/lab/materials/inventory-counts/{draftTask['id']}/lines",addRestored,targetToken);assert len(restoredDraft['lines'])==2
    assert len(target.ok('/api/lab/materials/backup',token=targetToken)['data']['lab_inventory_count_line'])>=4
    addedLine=next(x for x in restoredDraft['lines'] if x['stockId']==stock)
    restoredDraft=target.ok(f"/api/lab/materials/inventory-counts/{draftTask['id']}/lines/{addedLine['id']}/remove",{'version':restoredDraft['version'],'requestIdempotencyKey':str(uuid.uuid4())},targetToken);assert len(restoredDraft['lines'])==1
    status,raw=target.request(f"/api/lab/materials/inventory-counts/{draftTask['id']}/lines",addRestored,targetToken);assert status==409,(status,raw)
    restoredDiff=target.ok(f"/api/lab/materials/inventory-counts/{diffTask['id']}",token=targetToken);assert restoredDiff['status']=='completed' and restoredDiff['lines'][0]['adjustmentId']==diffTask['lines'][0]['adjustmentId']
    draftBody={'version':restoredDraft['version'],'countedQuantity':'3','unitCodes':[],'requestIdempotencyKey':str(uuid.uuid4())}
    req=urllib.request.Request(target.base+f"/api/lab/materials/inventory-counts/{draftTask['id']}/lines/{restoredDraft['lines'][0]['id']}",data=json.dumps(draftBody).encode(),headers={'Content-Type':'application/json','Authorization':'Bearer '+targetToken},method='PUT')
    with urllib.request.urlopen(req,timeout=35) as response:draftResult=json.loads(response.read());assert draftResult.get('code')==200,draftResult
    updatedDraft=draftResult['data'];assert target.ok(f"/api/lab/materials/inventory-counts/{draftTask['id']}/submit",{'version':updatedDraft['version'],'date':'2026-11-20','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['status']=='completed'
    newTask=target.ok('/api/lab/materials/inventory-counts',{'title':'恢复后新建','stockIds':[orderStock],'requestIdempotencyKey':str(uuid.uuid4())},targetToken)
    assert newTask['id']>max(x['id'] for x in payload['data']['lab_inventory_count'])
    assert newTask['lines'][0]['id']>max(x['id'] for x in payload['data']['lab_inventory_count_line'])
    print('PASS restored count drafts support append/remove and submission; no-difference, idempotency and sequences survive restore',flush=True)
    restoredPrior=target.ok(f"/api/lab/materials/issues/{orderIssue['id']}",token=targetToken)['issue'];assert not restoredPrior['amountPending'] and restoredPrior['amountCents']==1000
    print('PASS earlier issue amount remains known after pending receipt and isolated restore',flush=True)
    assert target.sql(f"SELECT qty_m FROM lab_stock WHERE id={orderStock}")=='3000'
    assert target.sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE id={physical['id']} AND note LIKE '盘点账面=%' AND note LIKE '%实盘=%'")=='1'
    print('PASS physical count adjustment and evidence survive isolated restore',flush=True)
    priceRows=target.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&regionId={reg}&warehouse=MAIN&batch=PRICE-BACKUP&expiryDate=&detail=1',token=targetToken)['items'];assert len(priceRows)==1 and priceRows[0]['amountPending'] and 'amountCents' not in priceRows[0]
    restoredLoan=target.ok(f"/api/lab/materials/issues/{loan['id']}",token=targetToken)['issue'];assert restoredLoan['borrowedQtyM']==500 and restoredLoan['amountPending'] and 'amountCents' not in restoredLoan
    returnedLoan=target.ok(f"/api/lab/materials/issues/{loan['id']}/return-borrow",{'version':restoredLoan['version'],'quantity':'0.5','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['issue']
    assert returnedLoan['borrowedQtyM']==0 and target.sql(f"SELECT amount_cents FROM lab_stock_adjustment WHERE issue_id={loan['id']} ORDER BY id DESC LIMIT 1")=='312'
    assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={priceStock}")=='4000:2500'
    second=target.ok(f'/api/lab/materials/receipts/{otherReceipt}/price',token=targetToken)
    secondDone=target.ok(f'/api/lab/materials/receipts/{otherReceipt}/price',{'stockId':second['stockId'],'stockVersion':second['stockVersion'],'priceVersion':second['priceVersion'],'amount':'0','reason':'隔离确认赠送','requestIdempotencyKey':str(uuid.uuid4())},targetToken)
    assert secondDone['amountCents']==0 and not secondDone['stockAmountPending']
    latestPrice=target.ok(f'/api/lab/materials/receipts/{pricedReceipt}/price',firstPriceBody,targetToken);assert latestPrice['amountCents']==2500
    latestIssue=target.ok(f"/api/lab/materials/issues/{loan['id']}/dispatch",dispatchBody,targetToken)['issue'];assert latestIssue['amountCents']==625 and not latestIssue['amountPending']
    assert target.ok('/api/lab/materials/backup',token=targetToken)['platformFormat']=='ruoyi-pg-v20'
    assert target.sql(f"SELECT collaborative_department_id FROM lab_request WHERE id={shared['id']}")=='82002'
    peerpass='T-'+secrets.token_hex(16)+'-aA1'
    peer=target.ok('/api/lab/users',{'username':'restore-peer','display_name':'部门成员','roles':['TESTER'],'password':peerpass},targetToken)
    target.sql(f"UPDATE sys_user SET dept_id=82002 WHERE user_id={peer['id']}")
    peerToken=target.login('restore-peer',peerpass)
    assert target.ok(f"/api/lab/materials/requests/{shared['id']}",token=peerToken)['id']==shared['id']
    target.sql(f"UPDATE sys_user SET dept_id=82001 WHERE user_id={peer['id']}")
    status,raw=target.request(f"/api/lab/materials/requests/{shared['id']}",token=peerToken);assert status==403,(status,raw)
    restoredFamilies=target.ok('/api/lab/materials/families',token=targetToken)['items'];assert any(x['id']==family['id'] and x['name']=='游客恢复品种' for x in restoredFamilies)
    newFamily=target.ok('/api/lab/materials/families',{'name':'恢复后新品种','requestIdempotencyKey':str(uuid.uuid4())},targetToken);assert newFamily['id']>family['id']
    assert target.ok(f'/api/lab/public-borrow/items/stock/{label}')['name']=='游客恢复工具'
    claim=target.ok('/api/lab/public-borrow/claim',{'claim':secret},origin=True);assert claim['status']=='issued' and claim['borrowedQtyM']==2000 and claim['returnRequestedM']==1000
    restoredStock=target.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=RECOVER&detail=1',token=targetToken)['items'][0];assert restoredStock['qtyM']==0 and restoredStock['borrowedQtyM']==2000 and restoredStock['ownedQtyM']==2000
    entry=next(x for x in target.ok('/api/lab/materials/guest-borrows',token=targetToken)['items'] if x['borrowerName']=='恢复游客');assert entry['issueId']==approved['issueId']
    issue=target.ok(f"/api/lab/materials/issues/{entry['issueId']}",token=targetToken)['issue'];assert issue['guestBorrow'] and issue['creatorName']=='恢复游客'
    part=target.ok(f"/api/lab/materials/issues/{entry['issueId']}/return-borrow",{'version':issue['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['issue'];assert part['borrowedQtyM']==1000
    assert target.ok('/api/lab/public-borrow/claim',{'claim':secret},origin=True)['returnRequestedM'] is None
    done=target.ok(f"/api/lab/materials/issues/{entry['issueId']}/return-borrow",{'version':part['version'],'quantity':'1','requestIdempotencyKey':str(uuid.uuid4())},targetToken)['issue'];assert done['borrowedQtyM']==0
    assert target.sql(f"SELECT count(*) FROM lab_stock_adjustment WHERE issue_id={entry['issueId']} AND return_cost_mode='proportional'")=='2'
    assert target.ok('/api/lab/public-borrow/claim',{'claim':secret},origin=True)['status']=='returned'
    returnedStock=target.ok(f'/api/lab/materials/stock/batches?catalogId={mid}&batch=RECOVER&detail=1',token=targetToken)['items'][0];assert returnedStock['qtyM']==2000 and returnedStock['borrowedQtyM']==0 and returnedStock['ownedQtyM']==2000
    newSecret=str(uuid.uuid4())
    target.ok(f'/api/lab/public-borrow/items/stock/{label}/requests',{'claim':newSecret,'borrowerName':'恢复后新游客','contact':'隔离部门','purpose':'序列验证','quantity':'1','expectedReturnDate':due},origin=True)
    newEntry=next(x for x in target.ok('/api/lab/materials/guest-borrows',token=targetToken)['items'] if x['borrowerName']=='恢复后新游客');assert newEntry['id']>entry['id']
    foundPayload=target.ok('/api/lab/materials/backup',token=targetToken);assert foundPayload['platformFormat']=='ruoyi-pg-v20' and any(x['kind']=='found' for x in foundPayload['data']['lab_borrow_event'])
    target.stop();time.sleep(2)
    target=App('找回事件目标',4,source.app);target.start();foundToken=target.login()
    target.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82002,100,'隔离共同申报部门','0','0')")
    badFound=copy.deepcopy(foundPayload);foundRow=next(x for x in badFound['data']['lab_borrow_event'] if x['id']==recoveredIncident['eventId']);foundRow['report_id']=next(x['id'] for x in badFound['data']['lab_borrow_event'] if x['issue_id']==incidentLoan['id'] and x['kind']=='damage')
    status,raw=target.request('/api/lab/materials/backup/preflight',badFound,foundToken);assert status in (400,409) and '借用异常' in json.loads(raw).get('msg',''),(status,raw)
    assert target.ok('/api/lab/materials/restore',foundPayload,foundToken)['restored']
    foundAgain=target.ok(f"/api/lab/materials/incidents/issues/{incidentLoan['id']}/reports/{writtenEvent['id']}/resolve",foundWrittenBody,foundToken);assert foundAgain['eventId']==recoveredIncident['eventId'] and foundAgain['lostQtyM']==0
    assert target.sql(f"SELECT qty_m||':'||amount_cents FROM lab_stock WHERE id={incidentStock}")=='2000:2000'
    assert target.ok(f"/api/lab/materials/stock/units?unitId={incidentUnits[0]['id']}&status=in_stock",token=foundToken)['total']==1
    assert target.ok('/api/lab/public-borrow/claim',{'claim':lostGuestClaim},origin=True)['status']=='returned'
    print('PASS found events, exact unit, guest closure and original idempotency survive a second restore',flush=True)
    target.stop();time.sleep(2)
    target=App('旧格式目标',4,source.app);target.start();oldToken=target.login()
    preview=target.ok('/api/lab/materials/backup/preflight',v9Like,oldToken);assert any('v9' in x for x in preview['warnings'])
    assert target.ok('/api/lab/materials/restore',v9Like,oldToken)['restored']
    assert target.sql(f"SELECT collaborative_department_id FROM lab_request WHERE id={shared['id']}")=='100'
    assert target.sql("SELECT count(*) FROM lab_stock_adjustment WHERE return_cost_mode='fixed'")=='2'
    target.stop();time.sleep(2)
    target=App('v11格式目标',4,source.app);target.start();v11Token=target.login()
    target.sql("INSERT INTO sys_dept(dept_id,parent_id,dept_name,status,del_flag) VALUES(82002,100,'隔离共同申报部门','0','0')")
    assert target.ok('/api/lab/materials/restore',v11Like,v11Token)['restored']
    assert target.sql(f"SELECT collaborative_department_id FROM lab_request WHERE id={shared['id']}")=='82002'
    assert target.sql("SELECT count(*) FROM lab_stock_adjustment WHERE return_cost_mode='fixed'")=='2'
    print('PASS isolated v7-v15 preflight, v9 and v11 restores preserve fixed legacy costs and department mapping; v17 preserves counts, pricing, family, labels, claims and ledger',flush=True)
finally:
    for sock in sockets:
        try:sock.close()
        except OSError:pass
    if target:target.stop()
    if source:source.stop()
for port in ports:
    with socket.socket() as sock:assert sock.connect_ex(('127.0.0.1',port))!=0
print('PASS isolated installations stopped; real installation untouched',flush=True)
print('SCRATCH='+str(root),flush=True)
