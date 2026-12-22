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
; Windows 10, the oldest this Chromium supports.
MinVersion=10.0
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

[Code]
// Tangle updates itself by running this installer with /update=1, and with
// /relaunch=1 to be opened again afterwards. None of what follows happens in
// an install a person runs.

function Updating: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

// Windows will not let a running program's files be opened for writing, so a
// file that opens with nobody else let in is one no copy of Tangle is using.
// A file that is not there holds nothing up.
function IsFree(const Name: String): Boolean;
var
  Path: String;
  Stream: TFileStream;
begin
  Path := ExpandConstant('{app}\') + Name;
  Result := not FileExists(Path);
  if Result then
    exit;
  try
    Stream := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
    Result := True;
  except
    Result := False;
  end;
end;

// Tangle may still be closing, or a second one may be running from the same
// folder. Giving up here ends the update before any file has changed, where
// failing later would leave a mix of old and new.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
begin
  Result := '';
  if not Updating then
    exit;
  // 120 waits of 250 ms make 30 s.
  Tries := 0;
  while not (IsFree('tangle.exe') and IsFree('libcef.dll')) do
  begin
    if Tries = 120 then
    begin
      Result := 'Tangle Browser is still running.';
      exit;
    end;
    Sleep(250);
    Tries := Tries + 1;
  end;
end;

// Tangle closed itself to be updated, so it comes back whether or not the
// update worked.
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if not Updating or (ExpandConstant('{param:relaunch|0}') <> '1') then
    exit;
  try
    Exec(ExpandConstant('{app}\tangle.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
  except
    // Setup can end before it knows the folder, and then asking for it fails.
    Log('Tangle was not started again: ' + GetExceptionMessage);
  end;
end;
