#ifndef AppVersion
#define AppVersion "1.2.0"
#endif
[Setup]
AppId={{F67D3921-504C-41A1-A7B5-9EDE4986E13B}
AppName=StagePlay by Raj Tandel
AppVersion={#AppVersion}
AppPublisher=StagePlay by Raj Tandel
AppPublisherURL=https://github.com/rajtandel2379-web/stageplay
AppSupportURL=https://github.com/rajtandel2379-web/stageplay/issues
AppUpdatesURL=https://github.com/rajtandel2379-web/stageplay/releases
DefaultDirName={localappdata}\Programs\StagePlay
DefaultGroupName=StagePlay by Raj Tandel
DisableProgramGroupPage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\artifacts
OutputBaseFilename=StagePlay-by-Raj-Tandel-Setup
SetupIconFile=..\dist\StagePlay-release\stageplay.ico
UninstallDisplayIcon={app}\stageplay.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktop"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startmenu"; Description: "Create a Start menu shortcut"; GroupDescription: "Shortcuts:"
Name: "bootcheck"; Description: "Check for StagePlay updates when Windows starts"; GroupDescription: "Updates:"

[Files]
Source: "..\dist\StagePlay-release\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autodesktop}\StagePlay by Raj Tandel"; Filename: "{app}\stageplay.exe"; Tasks: desktop
Name: "{group}\StagePlay by Raj Tandel"; Filename: "{app}\stageplay.exe"; Tasks: startmenu
Name: "{group}\Uninstall StagePlay by Raj Tandel"; Filename: "{uninstallexe}"; Tasks: startmenu

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "StagePlayByRajTandelUpdate"; ValueData: """{app}\stageplay.exe"" --check-at-boot"; Tasks: bootcheck; Flags: uninsdeletevalue

[Run]
Filename: "{app}\stageplay.exe"; Parameters: "--notify-installed"; Flags: runhidden nowait
Filename: "{app}\stageplay.exe"; Description: "Launch StagePlay by Raj Tandel"; Flags: nowait postinstall skipifsilent

