#define MyAppName "PRIMUS"
#define MyAppVersion "0.2.0"
#define MyAppPublisher "PRIMUS Project"
[Setup]
AppId={{A6A0A65B-9F83-4DA8-99D4-0A0B00000002}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\PRIMUS
DefaultGroupName=PRIMUS
OutputDir=..\dist
OutputBaseFilename=PRIMUS-Setup-x64
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\PRIMUS.exe
[Files]
Source: "..\dist\desktop\PRIMUS.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\bundle\primus.exe"; DestDir: "{app}"; DestName: "primus-core.exe"; Flags: ignoreversion
Source: "..\dist\bundle\llama-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\bundle\*.dll"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\PRIMUS"; Filename: "{app}\PRIMUS.exe"
Name: "{autodesktop}\PRIMUS"; Filename: "{app}\PRIMUS.exe"; Tasks: desktopicon
[Tasks]
Name: "desktopicon"; Description: "Crear acceso directo en el escritorio"; GroupDescription: "Accesos directos:"
[Run]
Filename: "{app}\PRIMUS.exe"; Description: "Iniciar PRIMUS"; Flags: postinstall nowait skipifsilent runasoriginaluser
