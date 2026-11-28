"""Non-destructively exercise the upgrade file-occupancy preflight on a temp DLL."""
import ctypes,hashlib,json,os,pathlib,shutil,subprocess,sys,tempfile
helper=pathlib.Path(sys.argv[1]).resolve();source=pathlib.Path('windows/build/stage/runtime/postgresql/bin/icudt77.dll').resolve();assert helper.is_file() and source.is_file()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-preflight-qa-')).resolve();assert root.is_relative_to(pathlib.Path(os.environ['TEMP']).resolve());app=root/'app';app.mkdir();dll=app/'icudt77.dll';shutil.copyfile(source,dll);before=hashlib.sha256(dll.read_bytes()).hexdigest();report=root/'report.txt';manifest=root/'files.sha256.json';manifest.write_text(json.dumps([{'path':'icudt77.dll','sha256':before}]),encoding='utf-8')
code='import ctypes,sys;ctypes.WinDLL(sys.argv[1]);print("READY",flush=True);sys.stdin.readline()'
proc=subprocess.Popen([sys.executable,'-u','-c',code,str(dll)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,creationflags=subprocess.CREATE_NO_WINDOW,text=True)
try:
 assert proc.stdout.readline().strip()=='READY'
 result=subprocess.run([str(helper),str(app),str(manifest),str(report)],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=60)
 text=report.read_text(encoding='utf-8');assert result.returncode==2,(result.returncode,text);assert str(proc.pid) in text,text;assert hashlib.sha256(dll.read_bytes()).hexdigest()==before
 print('PASS loaded DLL detected, process identified, file unmodified',flush=True)
finally:
 if proc.poll() is None:proc.stdin.write('\n');proc.stdin.flush();proc.wait(timeout=15)
result=subprocess.run([str(helper),str(app),str(manifest),str(report)],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=60)
assert result.returncode==0,(result.returncode,report.read_text(encoding='utf-8'));assert hashlib.sha256(dll.read_bytes()).hexdigest()==before
print('PASS after process exits preflight permits upgrade; isolated file unchanged',flush=True)
print('SCRATCH='+str(root),flush=True)
