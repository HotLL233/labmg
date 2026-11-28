"""Prove migration atomicity against the disposable database produced by staged-smoke.py."""
import ctypes, json, os, pathlib, re, secrets, socket, subprocess, sys
root=pathlib.Path(sys.argv[1]).resolve(); tmp=pathlib.Path(os.environ['TEMP']).resolve()
assert root.is_relative_to(tmp) and root.name.startswith('labos-package-smoke-')
app=root/'程序 中文'; data=root/'数据 中文'; cfg=json.loads((data/'settings.json').read_text(encoding='utf-8-sig'));secret=json.loads((data/'secrets.json').read_text(encoding='utf-8-sig'));port=cfg['DbPort'];assert port not in {5432,55432,56379,6379,8088,18080}
with socket.socket() as s: assert s.connect_ex(('127.0.0.1',port))!=0
buf=ctypes.create_unicode_buffer(32768);n=ctypes.windll.kernel32.GetShortPathNameW(str(data/'pgdata'),buf,len(buf));assert n and n<len(buf),'short path unavailable for isolated PostgreSQL fixture';pgdata=buf.value
pgctl=app/'runtime/postgresql/bin/pg_ctl.exe';psql=app/'runtime/postgresql/bin/psql.exe';env=dict(os.environ,PGPASSWORD=secret['OwnerPassword'],PGCLIENTENCODING='UTF8')
def run(args,sql=None):return subprocess.run(list(map(str,args)),input=None if sql is None else sql.encode(),env=env,capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=90)
def query(sql):
 p=run([psql,'-w','-X','-q','-A','-t','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',port,'-U','labos_owner','-d','labos'],sql);assert p.returncode==0,p.stderr.decode('utf8','replace');return p.stdout.decode('utf8').strip()
r=subprocess.run([str(pgctl),'start','-D',pgdata,'-l',str(root/'atomic-pg.log'),'-o',f'-p {port} -h 127.0.0.1','-w','-t','60'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW,timeout=90);assert r.returncode==0,'see isolated atomic-pg.log'
try:
 suffix=secrets.token_hex(4);old='package_old_'+suffix;new='package_fixed_'+suffix
 def source(table):return f'BEGIN;\nCREATE TABLE {table}(id int);\nCOMMIT;\nBEGIN;\nSELECT 1/0;\nCOMMIT;'
 oldsql=source(old);oldsql=oldsql[:-7]+"\nSELECT 1;\nCOMMIT;" # actual old launcher appends marker only before final COMMIT
 p=run([psql,'-w','-X','-q','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',port,'-U','labos_owner','-d','labos'],oldsql);assert p.returncode!=0
 assert query(f"SELECT to_regclass('public.{old}') IS NOT NULL;")=='t'
 fixed=re.sub(r'(?im)^[ \t]*(?:BEGIN|COMMIT);[ \t]*(?:\r?\n|$)','',source(new));fixed='BEGIN;\n'+fixed+'\nSELECT 1;\nCOMMIT;'
 p=run([psql,'-w','-X','-q','-v','ON_ERROR_STOP=1','-h','127.0.0.1','-p',port,'-U','labos_owner','-d','labos'],fixed);assert p.returncode!=0
 assert query(f"SELECT to_regclass('public.{new}') IS NOT NULL;")=='f'
 print('PASS real isolated PostgreSQL failure injection: old wrapper leaves first transaction committed; single wrapper rolls back all',flush=True)
finally:
 r=run([pgctl,'stop','-D',pgdata,'-m','fast','-w','-t','60']);assert r.returncode==0,r.stderr.decode('utf8','replace')
with socket.socket() as s: assert s.connect_ex(('127.0.0.1',port))!=0
print('PASS isolated PostgreSQL stopped; production ports untouched',flush=True)
