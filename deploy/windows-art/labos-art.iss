#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#ifndef ProductVersion
  #error ProductVersion is required
#endif
#ifndef BuildId
  #error BuildId is required
#endif

[Setup]
AppId={{8DBAC65E-F195-4E48-B39A-ABBC85361AB8}
AppName=LabOS Art Test
AppVersion={#ProductVersion}
AppVerName=LabOS Art Test {#ProductVersion} ({#BuildId})
VersionInfoVersion={#ProductVersion}.0
DefaultDirName={localappdata}\Programs\LabOS Art Test
DefaultGroupName=LabOS Art Test
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.18362
OutputDir={#OutputDir}
OutputBaseFilename=labos-art-test-{#ProductVersion}-{#BuildId}-windows-x64-setup
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=LabOS Art Test
DisableProgramGroupPage=yes
CloseApplications=no
RestartApplications=no
SetupLogging=yes

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\LabOS Art Test"; Filename: "{sys}\wscript.exe"; Parameters: """{app}\run.vbs"" start"; WorkingDir: "{app}"
Name: "{group}\Stop LabOS Art Test"; Filename: "{sys}\wscript.exe"; Parameters: """{app}\run.vbs"" stop"; WorkingDir: "{app}"
Name: "{group}\Logs"; Filename: "{code:GetDataDir}\logs"
Name: "{group}\Uninstall LabOS Art Test"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LabOS Art Test"; Filename: "{sys}\wscript.exe"; Parameters: """{app}\run.vbs"" start"; WorkingDir: "{app}"; Tasks: desktopicon

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked

[Run]
Filename: "{sys}\wscript.exe"; Parameters: """{app}\run.vbs"" start"; Description: "Start LabOS Art Test"; Flags: postinstall nowait skipifsilent

[Code]
var
  DataPage: TInputDirWizardPage;
  DataDir: String;
  PreviousAppDir: String;

function GetDataDir(Param: String): String;
begin
  Result := DataDir;
end;

procedure InitializeWizard;
var
  Selected: String;
begin
  PreviousAppDir := GetPreviousData('AppDir', '');
  if PreviousAppDir = '' then
    RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8DBAC65E-F195-4E48-B39A-ABBC85361AB8}_is1', 'InstallLocation', PreviousAppDir);
  DataDir := GetPreviousData('DataDir', ExpandConstant('{localappdata}\LabOS Art Test'));
  Selected := ExpandConstant('{param:DATADIR|}');
  if Selected <> '' then DataDir := Selected;
  DataPage := CreateInputDirPage(wpSelectDir, 'Local test data',
    'Choose a separate folder for local test data.',
    'The database, uploads and logs stay in this folder when the application is uninstalled. Do not select an existing production data folder.', False, '');
  DataPage.Add('Data folder:');
  DataPage.Values[0] := DataDir;
end;

function DataDirError: String;
begin
  DataDir := RemoveBackslashUnlessRoot(ExpandFileName(DataPage.Values[0]));
  Result := '';
  if (PreviousAppDir <> '') and
    (CompareText(RemoveBackslashUnlessRoot(ExpandFileName(PreviousAppDir)), RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) <> 0) then begin
    Result := 'An existing LabOS Art Test installation must be upgraded in its current program folder. Uninstall it before choosing a different program folder; its data is preserved.';
    Exit;
  end;
  if (Length(DataDir) <= 3) or (ExtractFileDrive(DataDir) = '') or (Pos('\\', DataDir) = 1) or
    (CompareText(DataDir, ExpandConstant('{app}')) = 0) or
    (Pos(Lowercase(AddBackslash(ExpandConstant('{app}'))), Lowercase(AddBackslash(DataDir))) = 1) then
    Result := 'Choose an absolute local data folder outside the installation folder.';
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Error: String;
begin
  Result := True;
  if CurPageID = DataPage.ID then begin
    Error := DataDirError;
    if Error <> '' then begin
      MsgBox(Error, mbError, MB_OK);
      Result := False;
    end;
  end;
end;

function StopInstalledApplication: Boolean;
var
  ResultCode: Integer;
begin
  Result := True;
  if FileExists(ExpandConstant('{app}\launcher.cjs')) then
    Result := Exec(ExpandConstant('{app}\runtime\node.exe'), '"' + ExpandConstant('{app}\launcher.cjs') + '" stop',
      ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := DataDirError;
  if (Result = '') and not StopInstalledApplication then
    Result := 'The existing LabOS Art Test could not stop. Installation was cancelled to preserve its runtime and data.';
end;

function InitializeUninstall: Boolean;
begin
  Result := StopInstalledApplication;
  if not Result then
    MsgBox('LabOS Art Test could not stop. Uninstall was cancelled; preserve the runtime and inspect its logs.', mbError, MB_OK);
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'DataDir', DataDir);
  SetPreviousData(PreviousDataKey, 'AppDir', ExpandConstant('{app}'));
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  DataLines: TArrayOfString;
begin
  if CurStep = ssPostInstall then begin
    DataDir := RemoveBackslashUnlessRoot(ExpandFileName(DataPage.Values[0]));
    SetArrayLength(DataLines, 1);
    DataLines[0] := DataDir;
    if not SaveStringsToUTF8File(ExpandConstant('{app}\data-dir.txt'), DataLines, False) then
      RaiseException('Cannot save the local test data directory. Installation was not completed.');
  end;
end;
