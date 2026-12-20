; Inno Setup script for the Windows installer. The release workflow passes
; /DAppVersion, /DSourceExe and /DOutputName; the defaults build from a local checkout.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\target\release\eay-sweep.exe"
#endif
#ifndef OutputName
  #define OutputName "eay-sweep-setup"
#endif

[Setup]
; Never change AppId: Windows uses it to find the installed app on upgrade and uninstall.
AppId={{91CB9BEC-886D-4A71-8EA2-6FF61BE63329}
AppName=eay-sweep
AppVersion={#AppVersion}
AppVerName=eay-sweep {#AppVersion}
AppPublisher=EAY Corp
AppPublisherURL=https://github.com/Eay-Core/eay-sweep
AppSupportURL=https://github.com/Eay-Core/eay-sweep/issues
AppUpdatesURL=https://github.com/Eay-Core/eay-sweep/releases
; Per-user install by default (no admin prompt); the dialog offers all users.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\eay-sweep
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=.
OutputBaseFilename={#OutputName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=yes
VersionInfoVersion={#AppVersion}
VersionInfoCompany=EAY Corp
VersionInfoProductName=eay-sweep
VersionInfoDescription=eay-sweep Desktop Storage Manager
SetupIconFile=..\..\assets\eay-sweep.ico
UninstallDisplayIcon={app}\eay-sweep.ico
UninstallDisplayName=eay-sweep

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\eay-sweep.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\eay-sweep"; Filename: "{app}\eay-sweep.exe"; IconFilename: "{app}\eay-sweep.ico"
Name: "{autodesktop}\eay-sweep"; Filename: "{app}\eay-sweep.exe"; IconFilename: "{app}\eay-sweep.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\eay-sweep.exe"; Description: "{cm:LaunchProgram,eay-sweep}"; Flags: nowait postinstall skipifsilent
; Relaunch automatically after an in-app silent upgrade (/SILENT).
Filename: "{app}\eay-sweep.exe"; Parameters: ""; Flags: nowait postinstall; Check: WizardSilent
