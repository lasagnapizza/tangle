; The Windows installer, built by packaging/windows.sh with Inno Setup 6.
;
; It installs for the person running it, into their own Programs folder, so
; it never asks for administrator rights. It adds a Start menu entry and an
; uninstaller. Boards and settings live in %APPDATA%\tangle and stay when
; the app is removed.

#define AppName "Tangle Browser"
; packaging/windows.sh says what it built through these.
#define AppVersion GetEnv("TANGLE_VERSION")
#define Folder GetEnv("TANGLE_FOLDER")
#define Arch GetEnv("TANGLE_ARCH")
#if AppVersion == "" || Folder == ""
  #error Run packaging/windows.sh, which sets what this needs to know.
#endif

[Setup]
; This id is how Windows knows a newer installer is the same app. Never change it.
AppId={{463EE218-BBFE-4E34-9A84-A0106906286A}
AppName={#AppName}
AppVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir=..\..\dist
OutputBaseFilename={#Folder}-setup
SetupIconFile=..\..\dist\tangle.ico
UninstallDisplayIcon={app}\tangle.exe
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\dist\{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\tangle.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\tangle.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\tangle.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
