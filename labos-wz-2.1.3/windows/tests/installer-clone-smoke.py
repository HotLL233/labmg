"""Install a uniquely identified clone of the package into TEMP without touching an existing LabOS install.
The clone differs only in AppId/display/shortcut names, output paths and the disabled VC++ prerequisite.
"""
import gzip, hashlib, json, os, pathlib, subprocess, sys, tempfile, uuid, winreg

stage=pathlib.Path(os.environ.get('LABOS_TEST_STAGE',str(pathlib.Path(__file__).resolve().parents[1]/'build/stage'))).resolve()
assert stage.is_relative_to((pathlib.Path(__file__).resolve().parents[1]/'build').resolve()), 'stage outside build workspace'
installer=(pathlib.Path(__file__).resolve().parents[1]/'installer/LabOS.iss').resolve();compiler=pathlib.Path(r'D:\APP\Inno Setup 6\ISCC.exe')
assert (stage/'files.sha256.json').is_file() and installer.is_file() and compiler.is_file()
root=pathlib.Path(tempfile.mkdtemp(prefix='labos-installer-clone-')).resolve();tmp=pathlib.Path(os.environ['TEMP']).resolve();assert root.is_relative_to(tmp)
app=root/'安装 中文';data=root/'数据 中文';guid=str(uuid.uuid4()).upper();name='LabOS-QA-'+guid[:8]
source=installer.read_text(encoding='utf-8-sig');original='01A20892-E31C-7F63-B8BC-E8AD0812F61A';assert source.count(original)==4
source=source.replace(original,guid).replace('LabOS 物资管理',name).replace('ValueName: "LabOS-WZ"','ValueName: "'+name+'"')
source=source.replace('DefaultDirName={localappdata}\\Programs\\LabOS-WZ','DefaultDirName='+str(app)).replace('SetupMutex=Local\\LabOS-WZ-Setup','SetupMutex=Local\\'+name)
source=source.replace('OutputDir=..\\dist','OutputDir='+str(root)).replace('OutputBaseFilename=LabOS-WZ-Setup-{#AppVersion}-windows-x64','OutputBaseFilename=isolated-setup')
source=source.replace('SetupIconFile=..\\Launcher\\labos.ico','SetupIconFile='+str(installer.parents[1]/'Launcher/labos.ico')).replace('LicenseFile=..\\使用说明.txt','LicenseFile='+str(installer.parents[1]/'使用说明.txt'))
lines=source.splitlines();prereq=[x for x in lines if x.startswith('Filename: "{app}\\prerequisites\\vc_redist.x64.exe"')];assert len(prereq)==1;source='\n'.join(x for x in lines if x!=prereq[0])+'\n'
clone=root/'isolated.iss';clone.write_text(source,encoding='utf-8-sig');log=root/'compiler.log'
def registry(path,value):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,path) as key:return winreg.QueryValueEx(key,value)
    except FileNotFoundError:return None
origkey=r'Software\Microsoft\Windows\CurrentVersion\Uninstall\{'+original+r'}_is1';runkey=r'Software\Microsoft\Windows\CurrentVersion\Run';clonekey=r'Software\Microsoft\Windows\CurrentVersion\Uninstall\{'+guid+r'}_is1'
before=(registry(origkey,'InstallLocation'),registry(origkey,'DisplayVersion'),registry(runkey,'LabOS-WZ'));assert registry(clonekey,'InstallLocation') is None
version=os.environ.get('LABOS_SMOKE_VERSION','0.1.12')
with log.open('wb') as output:
    result=subprocess.run([str(compiler),'/DAppVersion='+version,'/DStageDir='+str(stage),str(clone)],stdout=output,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW,timeout=900)
assert result.returncode==0,'isolated Inno compilation failed: '+str(log)
setup=root/'isolated-setup.exe';assert setup.is_file()
oldStageValue=os.environ.get('LABOS_OLD_STAGE');oldSetup=None
if oldStageValue:
    oldStage=pathlib.Path(oldStageValue).resolve();assert oldStage.is_relative_to((pathlib.Path(__file__).resolve().parents[1]/'build').resolve()) and (oldStage/'files.sha256.json').is_file()
    oldVersion=os.environ.get('LABOS_OLD_VERSION','0.1.12')
    oldSource=source.replace('OutputBaseFilename=isolated-setup','OutputBaseFilename=isolated-old')
    oldIss=root/'isolated-old.iss';oldIss.write_text(oldSource,encoding='utf-8-sig')
    with (root/'compiler-old.log').open('wb') as output:
        oldResult=subprocess.run([str(compiler),'/DAppVersion='+oldVersion,'/DStageDir='+str(oldStage),str(oldIss)],stdout=output,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW,timeout=900)
    assert oldResult.returncode==0,'isolated old Inno compilation failed';oldSetup=root/'isolated-old.exe';assert oldSetup.is_file()
def install(expect_success=True, executable=setup):
    r=subprocess.run([str(executable),'/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/DIR='+str(app),'/DATADIR='+str(data),'/TASKS=','/LOG='+str(root/'setup.log')],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW,timeout=300)
    if expect_success:assert r.returncode==0,'isolated setup failed: '+str(r.returncode)
    else:assert r.returncode!=0,'occupied files must block upgrade before overwrite'
    return r
def digest(file):
    h=hashlib.sha256()
    with file.open('rb') as f:
        for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
    return h.hexdigest().upper()
try:
    install(executable=oldSetup or setup);config=json.loads((app/'install.json').read_text(encoding='utf-8-sig'));assert pathlib.Path(config['dataDirectory']).resolve()==data.resolve()
    assert pathlib.Path(registry(clonekey,'InstallLocation')[0]).resolve()==app.resolve()
    initialStage=oldStage if oldSetup else stage
    manifest=json.loads((initialStage/'files.sha256.json').read_text(encoding='utf-8-sig'))
    for entry in manifest:
        file=app/pathlib.Path(entry['path']);assert file.is_file() and digest(file)==entry['sha256'].upper(),entry['path']
    print('PASS isolated clone installation: installed payload matches all '+('old' if oldSetup else 'candidate')+' stage SHA256 entries',len(manifest),flush=True)
    marker=data/'preserve-test.txt';marker.write_text('isolated data survives upgrade and uninstall',encoding='utf-8')
    old_index=b'<html><script src="/static/js/old.js"></script></html>';(app/'web/index.html').write_bytes(old_index);(app/'web/index.html.gz').write_bytes(gzip.compress(old_index))
    holder_code='import ctypes,sys;ctypes.WinDLL(sys.argv[1]);print("READY",flush=True);sys.stdin.readline()'
    holder=subprocess.Popen([sys.executable,'-u','-c',holder_code,str(app/'runtime/postgresql/bin/icudt77.dll')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        assert holder.stdout.readline().strip()=='READY';install(False);assert (app/'web/index.html').read_bytes()==old_index,'upgrade wrote app files before reporting lock';assert marker.read_text(encoding='utf-8')=='isolated data survives upgrade and uninstall';print('PASS full package blocks mapped PostgreSQL DLL before replacing old files',flush=True)
    finally:
        if holder.poll() is None:holder.stdin.write('\n');holder.stdin.flush();holder.wait(timeout=15)
    install();assert (app/'web/index.html').read_bytes()==(stage/'web/index.html').read_bytes();assert (app/'web/index.html.gz').exists();assert marker.read_text(encoding='utf-8')=='isolated data survives upgrade and uninstall'
    upgradedManifest=json.loads((stage/'files.sha256.json').read_text(encoding='utf-8-sig'))
    for entry in upgradedManifest:
        file=app/pathlib.Path(entry['path']);assert file.is_file() and digest(file)==entry['sha256'].upper(),entry['path']
    print('PASS isolated clone upgrade from '+('old stage '+oldVersion if oldSetup else 'candidate stage')+' retains data and matches all new files',len(upgradedManifest),flush=True)
finally:
    uninstaller=app/'unins000.exe'
    if uninstaller.exists():
        assert app.resolve().is_relative_to(root) and data.resolve().is_relative_to(root)
        r=subprocess.run([str(uninstaller),'/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/LOG='+str(root/'uninstall.log')],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW,timeout=180)
        assert r.returncode==0,'isolated uninstaller failed: '+str(r.returncode)
assert not (app/'LabOS.exe').exists() and (data/'preserve-test.txt').is_file();assert registry(clonekey,'InstallLocation') is None
assert before==(registry(origkey,'InstallLocation'),registry(origkey,'DisplayVersion'),registry(runkey,'LabOS-WZ')),'existing LabOS registry changed'
print('PASS isolated clone uninstall retains data; existing LabOS installation and autostart registry unchanged',flush=True)
print('NOTE clone uses unique AppId/display/shortcuts and omits VC++ prerequisite; original setup EXE not executed',flush=True)
print('SCRATCH='+str(root),flush=True)
