#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "Ocasum"
#define MyAppPublisher "JoseIgnacioGC"
#define MyAppURL "https://github.com/JoseIgnacioGC/ocasum"
#define MyAppExeName "ocasum-ui.exe"
#define MyDaemonExeName "ocasum-daemon.exe"

[Setup]
AppId={{FE699D61-59E8-4A81-B5C8-C107078B1F8E}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
UsePreviousAppDir=yes
UsePreviousTasks=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=dist
OutputBaseFilename=ocasum-windows-x64-setup
SetupIconFile=..\assets\ocasum.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
VersionInfoVersion={#MyAppVersion}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start Ocasum background service when Windows starts"; GroupDescription: "Startup:"

[Files]
Source: "..\target\release\ocasum-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release-lean\ocasum-daemon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release-lean\ocasum-ctl.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\ocasum.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\ocasum.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\ocasum.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "OcasumDaemon"; ValueData: """{app}\{#MyDaemonExeName}"""; Flags: uninsdeletevalue; Tasks: autostart
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\JoseIgnacioGC.Ocasum"; ValueType: string; ValueName: "DisplayName"; ValueData: "Ocasum"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\JoseIgnacioGC.Ocasum"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\ocasum.ico"; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyDaemonExeName}"; StatusMsg: "Starting Ocasum background service..."; Flags: nowait runhidden
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
type
  TInstallState = (isFresh, isUpgrade, isSameVersion, isDowngrade);

var
  InstallState: TInstallState;
  InstalledVersion: String;

function GetUninstallKey(): String;
begin
  Result := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{FE699D61-59E8-4A81-B5C8-C107078B1F8E}_is1';
end;

function NextVersionPart(var S: String): Integer;
var
  P, DashPos: Integer;
  Part: String;
begin
  if S = '' then
  begin
    Result := 0;
    Exit;
  end;
  DashPos := Pos('-', S);
  if DashPos > 0 then
    S := Copy(S, 1, DashPos - 1);
  P := Pos('.', S);
  if P > 0 then
  begin
    Part := Copy(S, 1, P - 1);
    Delete(S, 1, P);
  end else
  begin
    Part := S;
    S := '';
  end;
  Result := StrToIntDef(Part, 0);
end;

function CompareSemver(const A, B: String): Integer;
var
  SA, SB: String;
  NA, NB, I: Integer;
begin
  SA := Trim(A);
  SB := Trim(B);
  if (Length(SA) > 0) and ((SA[1] = 'v') or (SA[1] = 'V')) then Delete(SA, 1, 1);
  if (Length(SB) > 0) and ((SB[1] = 'v') or (SB[1] = 'V')) then Delete(SB, 1, 1);

  for I := 1 to 4 do
  begin
    NA := NextVersionPart(SA);
    NB := NextVersionPart(SB);
    if NA < NB then
    begin
      Result := -1;
      Exit;
    end else if NA > NB then
    begin
      Result := 1;
      Exit;
    end;
  end;
  Result := 0;
end;

function DetectExistingInstall(): Boolean;
var
  RootKey: Integer;
  KeyPath: String;
begin
  InstallState := isFresh;
  InstalledVersion := '';
  Result := False;
  KeyPath := GetUninstallKey();

  if RegKeyExists(HKCU, KeyPath) then
    RootKey := HKCU
  else if RegKeyExists(HKLM, KeyPath) then
    RootKey := HKLM
  else
    Exit;

  Result := True;
  if not RegQueryStringValue(RootKey, KeyPath, 'DisplayVersion', InstalledVersion) then
    InstalledVersion := '0.0.0';

  case CompareSemver(InstalledVersion, '{#MyAppVersion}') of
    -1: InstallState := isUpgrade;
    0: InstallState := isSameVersion;
    else InstallState := isDowngrade;
  end;
end;

procedure StopOcasumProcesses();
var
  DaemonExe: String;
  ResultCode: Integer;
begin
  DaemonExe := ExpandConstant('{app}\{#MyDaemonExeName}');
  if FileExists(DaemonExe) then
    Exec(DaemonExe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

  Sleep(600);

  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyDaemonExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function InitializeSetup(): Boolean;
var
  Prompt: String;
  Reply: Integer;
begin
  Result := True;
  if not DetectExistingInstall() then
    Exit;

  if WizardSilent() then
    Exit;

  if InstallState = isSameVersion then
  begin
    Prompt :=
      'Ocasum ' + InstalledVersion + ' is already installed.' + #13#10#13#10 +
      'Do you want to reinstall and replace the existing installation?';
    Reply := MsgBox(Prompt, mbConfirmation, MB_YESNO or MB_DEFBUTTON2);
    if Reply <> IDYES then
      Result := False;
  end
  else if InstallState = isDowngrade then
  begin
    Prompt :=
      'A newer version of Ocasum (' + InstalledVersion + ') is already installed.' + #13#10#13#10 +
      'Do you want to replace it with older version {#MyAppVersion}?';
    Reply := MsgBox(Prompt, mbConfirmation, MB_YESNO or MB_DEFBUTTON2);
    if Reply <> IDYES then
      Result := False;
  end;
end;

procedure InitializeWizard();
begin
  if InstallState = isUpgrade then
  begin
    WizardForm.Caption := 'Update Ocasum';
    WizardForm.WelcomeLabel1.Caption := 'Update Ocasum to {#MyAppVersion}';
    WizardForm.WelcomeLabel2.Caption :=
      'Ocasum ' + InstalledVersion + ' is currently installed on your computer.' + #13#10#13#10 +
      'This wizard will stop running Ocasum background processes and update your installation to {#MyAppVersion}, preserving your configuration.';
  end
  else if InstallState = isSameVersion then
  begin
    WizardForm.Caption := 'Reinstall Ocasum';
    WizardForm.WelcomeLabel1.Caption := 'Reinstall Ocasum {#MyAppVersion}';
    WizardForm.WelcomeLabel2.Caption :=
      'Setup will stop running Ocasum background processes and replace the existing installation of {#MyAppVersion} while preserving your settings.';
  end;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;
  if InstallState = isUpgrade then
  begin
    if PageID = wpSelectDir then
      Result := True;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpReady then
  begin
    if InstallState = isUpgrade then
      WizardForm.NextButton.Caption := '&Update'
    else if InstallState = isSameVersion then
      WizardForm.NextButton.Caption := '&Reinstall';
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopOcasumProcesses();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopOcasumProcesses();
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
  DataDir: String;
  UpdateTempDir: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    Exec(
      ExpandConstant('{sys}\schtasks.exe'),
      '/delete /tn "\Ocasum\OcasumDaemon" /f',
      '',
      SW_HIDE,
      ewWaitUntilTerminated,
      ResultCode
    );
    Exec(
      ExpandConstant('{sys}\schtasks.exe'),
      '/delete /tn "OcasumDaemon" /f',
      '',
      SW_HIDE,
      ewWaitUntilTerminated,
      ResultCode
    );
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'OcasumDaemon');
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'UmbraDaemon');

    UpdateTempDir := ExpandConstant('{localappdata}\Ocasum');
    if DirExists(UpdateTempDir) then
      DelTree(UpdateTempDir, True, True, True);

    if not UninstallSilent then
    begin
      DataDir := ExpandConstant('{userappdata}\Ocasum');
      if DirExists(DataDir) then
      begin
        if MsgBox(
          'Do you also want to remove your Ocasum configuration file and logs?' + #13#10 + DataDir,
          mbConfirmation,
          MB_YESNO or MB_DEFBUTTON2
        ) = IDYES then
        begin
          DelTree(DataDir, True, True, True);
        end;
      end;
    end;
  end;
end;
