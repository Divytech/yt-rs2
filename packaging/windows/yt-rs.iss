; Inno Setup 6 per-user Windows x64 installer for yt-rs
; Build via: ISCC.exe /DMyAppVersion=0.1.0 /DStageDir=..\..\dist\stage packaging\windows\yt-rs.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#ifndef StageDir
  #define StageDir "..\..\dist\stage"
#endif

#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

#define MyAppName "yt-rs"
#define MyAppPublisher "yt-rs Contributors"
#define MyAppExeName "yt-rs.exe"
#define MyAppAumid "yt-rs.Desktop"

[Setup]
AppId={{7D5D5C1A-9F0E-4B1B-9F7E-2E4E6E8B3D12}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=yt-rs-{#MyAppVersion}-windows-x64-setup
SetupIconFile=yt-rs.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
LicenseFile=..\..\LICENSE

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\yt-rs.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\USER_GUIDE.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\{#MyAppName}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "{#MyAppAumid}"
Name: "{autoprograms}\{#MyAppName}\{#MyAppName} (Safe Mode)"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--safe-mode"; AppUserModelID: "{#MyAppAumid}"
Name: "{autoprograms}\{#MyAppName}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; AppUserModelID: "{#MyAppAumid}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--cleanup-user-registrations"; Flags: runhidden waituntilterminated; RunOnceId: "CleanupUserRegistrations"

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: string;
  PromptText: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\yt-rs');
    if DirExists(DataDir) and not UninstallSilent then
    begin
      PromptText :=
        'Do you also want to delete your local yt-rs user data directory?' + #13#10 + #13#10 +
        'Path: ' + DataDir + #13#10 +
        'Contains: local watch history, subscriptions, playlists, settings, logs, and caches.' + #13#10 + #13#10 +
        'Choose No (default) to keep your data for future installs.' + #13#10 +
        'Note: Optional Google sign-in tokens are stored separately in Windows Credential Manager.';
      if MsgBox(PromptText, mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        DelTree(DataDir, True, True, True);
      end;
    end;
  end;
end;
