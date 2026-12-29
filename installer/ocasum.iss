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
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=dist
OutputBaseFilename=ocasum-v{#MyAppVersion}-setup
SetupIconFile=..\assets\ocasum.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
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
Source: "..\ocasum-ui\target\release\ocasum-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\ocasum-daemon\target\release\ocasum-daemon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\ocasum.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\ocasum.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\ocasum.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "OcasumDaemon"; ValueData: """{app}\{#MyDaemonExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyDaemonExeName}"; StatusMsg: "Starting Ocasum background service..."; Flags: nowait runhidden
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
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
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'OcasumDaemon');
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'UmbraDaemon');

    if not UninstallSilent then
    begin
      DataDir := ExpandConstant('{userappdata}\Ocasum');
      if DirExists(DataDir) then
      begin
        if MsgBox(
          'Do you also want to remove your Ocasum configuration and logs?' + #13#10 + DataDir,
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
