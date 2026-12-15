#define AppName "LabOS 物资管理"
#ifndef AppVersion
  #define AppVersion "1.1.16"
#endif
#ifdef SmallUpdate
  #ifndef FromVersion
    #define FromVersion AppVersion
  #endif
#endif
#ifndef StageDir
  #define StageDir "..\build\stage"
#endif
[Setup]
AppId={{01A20892-E31C-7F63-B8BC-E8AD0812F61A}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=LabOS
VersionInfoProductName=LabOS-WZ
VersionInfoVersion={#AppVersion}
#ifdef SmallUpdate
VersionInfoDescription=LabOS-WZ windows-x64 small from {#FromVersion}
#else
VersionInfoDescription=LabOS-WZ windows-x64 full
#endif
DefaultDirName={localappdata}\Programs\LabOS-WZ
DefaultGroupName=LabOS 物资管理
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
DisableWelcomePage=no
#ifdef SmallUpdate
DisableDirPage=yes
#else
DisableDirPage=no
#endif
UsePreviousAppDir=yes
UsePreviousTasks=yes
OutputDir=..\dist
#ifdef SmallUpdate
OutputBaseFilename=LabOS-WZ-Update-{#AppVersion}-windows-x64
#else
OutputBaseFilename=LabOS-WZ-Setup-{#AppVersion}-windows-x64
#endif
SetupIconFile=..\Launcher\labos.ico
UninstallDisplayIcon={app}\LabOS.exe
Compression=lzma2
SolidCompression=yes
CloseApplications=no
RestartApplications=no
SetupMutex=Local\LabOS-WZ-Setup
LicenseFile=..\使用说明.txt
SetupLogging=yes
[Languages]
Name: "chinesesimp"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#ifndef SmallUpdate
[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "快捷方式："
Name: "startup"; Description: "登录 Windows 后自动启动 LabOS（当前用户）"; GroupDescription: "自动启动："; Flags: unchecked
#endif
[Files]
Source: "{#StageDir}\LabOSUpgradePreflight.exe"; Flags: dontcopy
Source: "{#StageDir}\files.sha256.json"; Flags: dontcopy
#ifdef SmallUpdate
Source: "{#StageDir}\reuse.sha256.json"; Flags: dontcopy
Source: "{#StageDir}\*"; Excludes: "reuse.sha256.json"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
#else
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
[Icons]
Name: "{userdesktop}\LabOS 物资管理"; Filename: "{app}\LabOS.exe"; WorkingDir: "{app}"; Tasks: desktopicon
Name: "{group}\LabOS 物资管理"; Filename: "{app}\LabOS.exe"; WorkingDir: "{app}"
Name: "{group}\卸载 LabOS 物资管理"; Filename: "{uninstallexe}"
[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "LabOS-WZ"; ValueData: """{app}\LabOS.exe"" --background"; Flags: uninsdeletevalue; Tasks: startup
#endif
[Run]
#ifndef SmallUpdate
Filename: "{app}\prerequisites\vc_redist.x64.exe"; Parameters: "/install /quiet /norestart"; StatusMsg: "正在安装 Microsoft Visual C++ 运行库…"; Flags: shellexec waituntilterminated; Verb: "runas"; Check: NeedsVCRuntime
#endif
Filename: "{app}\LabOS.exe"; Description: "启动 LabOS，首次运行设置管理员密码"; Flags: nowait postinstall skipifsilent
[UninstallDelete]
Type: files; Name: "{app}\install.json"
Type: files; Name: "{app}\labos-wz.app"
[Code]
var
  DataPage: TInputDirWizardPage;
  PreviousData, PreviousApp, FullApp: String;

function NeedsVCRuntime: Boolean;
var Installed, Minor: Cardinal;
begin
  Result := not (RegQueryDWordValue(HKLM64, 'Software\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Installed', Installed) and (Installed = 1) and RegQueryDWordValue(HKLM64, 'Software\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Minor', Minor) and (Minor >= 44));
end;

function NormalPath(Path: String): String;
begin
  Result := Lowercase(RemoveBackslashUnlessRoot(ExpandFileName(Path)));
end;
function Overlaps(A, B: String): Boolean;
begin
  A := AddBackslash(NormalPath(A)); B := AddBackslash(NormalPath(B));
  Result := (Pos(A, B) = 1) or (Pos(B, A) = 1);
end;
procedure InitializeWizard;
begin
  PreviousData := GetPreviousData('DataDirectory', '');
  if not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{01A20892-E31C-7F63-B8BC-E8AD0812F61A}_is1', 'InstallLocation', PreviousApp) then PreviousApp := '';
  if not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{D70ECCB5-6581-46E6-943B-8BB919B2EC91}_is1', 'InstallLocation', FullApp) then FullApp := '';
  DataPage := CreateInputDirPage(wpSelectDir, '选择数据目录', '数据库、附件和运行日志将保存在这里。', '请优先选择 SSD 上的本地目录。数据目录必须与安装目录分开；升级和卸载默认保留数据。', False, 'LabOS 数据');
  DataPage.Add('数据目录：');
  if PreviousData <> '' then DataPage.Values[0] := PreviousData
  else DataPage.Values[0] := ExpandConstant('{localappdata}\LabOS-WZ\Data');
  DataPage.Values[0] := ExpandConstant('{param:DATADIR|' + DataPage.Values[0] + '}');
end;
function DirectoryError: String;
var DataPath, AppPath, InstalledVersion, OnlineFrom: String;
begin
  Result := '';
  DataPath := DataPage.Values[0];
  AppPath := WizardDirValue;
  OnlineFrom := ExpandConstant('{param:ONLINEFROM|}');
  if (OnlineFrom <> '') and ((PreviousApp = '') or (PreviousData = '') or
    not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{01A20892-E31C-7F63-B8BC-E8AD0812F61A}_is1', 'DisplayVersion', InstalledVersion) or
    (InstalledVersion <> OnlineFrom) or not FileExists(AddBackslash(PreviousApp) + 'labos-wz.app') or
    not FileExists(AddBackslash(PreviousApp) + 'install.json')) then begin
    Result := '当前实例与在线更新时的版本或目录不符。安装未继续。'; Exit;
  end;
#ifdef SmallUpdate
  if (PreviousApp = '') or (PreviousData = '') or
    not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{01A20892-E31C-7F63-B8BC-E8AD0812F61A}_is1', 'DisplayVersion', InstalledVersion) or
    ((InstalledVersion <> '{#FromVersion}') and (InstalledVersion <> '{#AppVersion}')) or not FileExists(AddBackslash(PreviousApp) + 'labos-wz.app') or
    not FileExists(AddBackslash(PreviousApp) + 'install.json') then begin
    Result := '小升级包要求已安装 LabOS 物资独立版 {#FromVersion} 或 {#AppVersion}。其他情况请使用完整安装包。'; Exit;
  end;
#endif
  if Overlaps(AppPath, ExpandConstant('{localappdata}\Programs\LabOS')) or
    ((FullApp <> '') and Overlaps(AppPath, FullApp)) or
    (FileExists(AddBackslash(AppPath) + 'LabOS.exe') and not FileExists(AddBackslash(AppPath) + 'labos-wz.app')) then begin
    Result := '所选安装目录与其他 LabOS 冲突。请选择独立版程序目录。'; Exit;
  end;
  if (PreviousApp <> '') and (NormalPath(PreviousApp) <> NormalPath(AppPath)) then begin
    Result := '升级时请保留原安装目录。迁移程序目录请先卸载并保留数据，再重新安装。'; Exit;
  end;
  if (Length(DataPath) < 4) or (Copy(DataPath, 2, 2) <> ':\') or (Pos('"', DataPath) <> 0) or Overlaps(DataPath, AppPath) then begin
    Result := '请选择本地磁盘上的独立数据目录，安装目录与数据目录须分开。'; Exit;
  end;
  if (DirExists(AddBackslash(DataPath) + 'pgdata') or FileExists(AddBackslash(DataPath) + 'initialized') or
    FileExists(AddBackslash(DataPath) + 'secrets.json')) and not FileExists(AddBackslash(DataPath) + 'labos-wz.instance') then begin
    Result := '所选目录已有其他 LabOS 数据。请选择独立版的数据目录。'; Exit;
  end;
  if (PreviousData <> '') and (NormalPath(PreviousData) <> NormalPath(DataPath)) then
    Result := '升级须继续使用独立版原数据目录。';
end;
#ifdef SmallUpdate
function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := PageID = DataPage.ID;
end;
#endif
function NextButtonClick(CurPageID: Integer): Boolean;
var ErrorText: String;
begin
  Result := True;
  if (CurPageID <> DataPage.ID) and (CurPageID <> wpSelectDir) then Exit;
  ErrorText := DirectoryError;
  Result := ErrorText = '';
  if not Result then SuppressibleMsgBox(ErrorText, mbError, MB_OK, IDOK);
end;
procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'DataDirectory', DataPage.Values[0]);
end;
function JsonEscape(S: String): String;
begin
  StringChangeEx(S, '\', '\\', True); StringChangeEx(S, '"', '\"', True); Result := S;
end;
function PrepareToInstall(var NeedsRestart: Boolean): String;
var ExitCode: Integer; Report: AnsiString; Args: String;
begin
  Result := DirectoryError;
  if Result <> '' then Exit;
  ExtractTemporaryFile('LabOSUpgradePreflight.exe');
#ifdef SmallUpdate
  ExtractTemporaryFile('reuse.sha256.json');
  Args := '"' + ExpandConstant('{app}') + '" "' + ExpandConstant('{tmp}\reuse.sha256.json') + '" "' + ExpandConstant('{tmp}\upgrade-check.txt') + '" verify';
  if not Exec(ExpandConstant('{tmp}\LabOSUpgradePreflight.exe'), Args, ExpandConstant('{tmp}'), SW_HIDE, ewWaitUntilTerminated, ExitCode) or (ExitCode <> 0) then begin
    Result := '原运行环境校验失败，LabOS 尚未停止。请使用完整安装包。';
    if LoadStringFromFile(ExpandConstant('{tmp}\upgrade-check.txt'), Report) then Result := Result + #13#10 + UTF8Decode(Report);
    Log(Result);
    Exit;
  end;
#endif
  if FileExists(ExpandConstant('{app}\LabOS.exe')) then begin
    if not Exec(ExpandConstant('{app}\LabOS.exe'), '--stop', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ExitCode) or (ExitCode <> 0) then begin
      Result := 'LabOS 正在启动/停止或尚未退出。请先从托盘退出，然后重试。'; Exit;
    end;
  end;
  ExtractTemporaryFile('files.sha256.json');
  Args := '"' + ExpandConstant('{app}') + '" "' + ExpandConstant('{tmp}\files.sha256.json') + '" "' + ExpandConstant('{tmp}\upgrade-check.txt') + '"';
  if not Exec(ExpandConstant('{tmp}\LabOSUpgradePreflight.exe'), Args, ExpandConstant('{tmp}'), SW_HIDE, ewWaitUntilTerminated, ExitCode) then begin
    Result := '无法运行文件占用检查；安装未覆盖文件。请检查系统环境后重试。'; Exit;
  end;
  if ExitCode <> 0 then begin
    if LoadStringFromFile(ExpandConstant('{tmp}\upgrade-check.txt'), Report) then
      Result := UTF8Decode(Report)
    else Result := '安装目录有文件被占用、权限不足或检查失败；安装未覆盖文件。';
  end;
end;
#ifndef SmallUpdate
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    if not ForceDirectories(DataPage.Values[0]) then RaiseException('无法创建数据目录，请检查磁盘空间和权限。');
    if not SaveStringToFile(ExpandConstant('{app}\install.json'), UTF8Encode('{"dataDirectory":"' + JsonEscape(DataPage.Values[0]) + '"}'), False) then RaiseException('无法保存安装配置。');
    if not SaveStringToFile(ExpandConstant('{app}\labos-wz.app'), 'LabOS-WZ', False) then RaiseException('无法保存独立版标识。');
  end;
end;
#endif
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := MemoDirInfo + NewLine + NewLine + '数据目录：' + NewLine + Space + DataPage.Values[0] + NewLine + NewLine + MemoTasksInfo;
end;
function InitializeUninstall(): Boolean;
var ExitCode: Integer;
begin
  Result := True;
  if FileExists(ExpandConstant('{app}\LabOS.exe')) then begin
    Result := Exec(ExpandConstant('{app}\LabOS.exe'), '--stop', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ExitCode) and (ExitCode = 0);
    if not Result then MsgBox('请等待启动/停止完成，并从托盘退出 LabOS 后再卸载。', mbError, MB_OK);
  end;
end;
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
    MsgBox('程序已卸载，数据库、附件和日志仍保留在原数据目录。请确认备份后再自行删除。', mbInformation, MB_OK);
end;

