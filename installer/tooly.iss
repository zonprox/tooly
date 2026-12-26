#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\x86_64-pc-windows-msvc\release\tooly.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "tooly-v" + MyAppVersion + "-x86_64-setup"
#endif

[Setup]
AppId={{7D9E2C4A-8B31-4E5F-A219-4F0C8B6E3D10}
AppName=Tooly
AppVersion={#MyAppVersion}
AppVerName=Tooly {#MyAppVersion}
AppPublisher=Tooly Project
AppPublisherURL=https://github.com/zonprox/tooly
AppSupportURL=https://github.com/zonprox/tooly/issues
AppUpdatesURL=https://github.com/zonprox/tooly/releases
DefaultDirName={autopf}\Tooly
DefaultGroupName=Tooly
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
SetupIconFile=..\crates\tooly-app\assets\tooly.ico
UninstallDisplayIcon={app}\tooly.exe
UninstallDisplayName=Tooly
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Dirs]
Name: "{app}\Logs"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "tooly.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Tooly"; Filename: "{app}\tooly.exe"
Name: "{group}\{cm:UninstallProgram,Tooly}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Tooly"; Filename: "{app}\tooly.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\tooly.exe"; Description: "{cm:LaunchProgram,Tooly}"; Flags: nowait postinstall skipifsilent
