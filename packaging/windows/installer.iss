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
Source: "..\..\dist\{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; BeforeInstall: MakeWay

[UninstallDelete]
; What MakeWay moved aside and nobody has deleted since.
Type: files; Name: "{app}\*.before-update"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\tangle.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\tangle.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\tangle.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// Tangle updates itself by running this installer with /update=1, and with
// /relaunch=1 to be opened again afterwards. None of what follows happens in
// an install a person runs.

const
  // There for as long as this installer may be replacing files. A Tangle that
  // is opened meanwhile looks for it, writes the file named by /wanted= and ends
  // at once, or its own files would be in the way. src/update/installer.rs has
  // the same name in it.
  UpdateMutex = 'Local\TangleBrowserUpdate';

var
  AtWork: THandle;

// Inno Setup's own CreateMutex can't be let go of before Setup ends.
function CreateMutexW(Attributes: THandle; Owned: BOOL; Name: String): THandle;
  external 'CreateMutexW@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

function Updating: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

// The first thing Setup does. The Tangle that started it has the mutex open, and
// ends once it finds it owned: from then on this keeps it there. That Tangle
// owns it for an instant whenever it looks.
function InitializeSetup: Boolean;
begin
  Result := True;
  if not Updating then
    exit;
  AtWork := CreateMutexW(0, False, UpdateMutex);
  if AtWork <> 0 then
    WaitForSingleObject(AtWork, 5000);
end;

// Windows will not let a running program's files be opened for writing, so a
// file that opens with nobody else let in is one no copy of Tangle is using.
// A file that is not there holds nothing up.
function IsFree(const Path: String): Boolean;
var
  Stream: TFileStream;
begin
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

// Called before each file. A Tangle that is opened meanwhile is gone in a moment,
// but Setup only waits 4 s for a file and then stops half way, which leaves a mix
// of two versions. A file in use can't be replaced or deleted, but it can be
// given another name.
procedure MakeWay;
var
  Path: String;
begin
  if not Updating then
    exit;
  Path := ExpandConstant(CurrentFilename);
  // A launch that ends at once has nothing open in the folders below, and
  // ClearWay does not look there.
  if (CompareText(ExtractFileDir(Path), ExpandConstant('{app}')) = 0) and not IsFree(Path) then
  begin
    DeleteFile(Path + '.before-update');
    if RenameFile(Path, Path + '.before-update') then
      Log('In use, and moved aside: ' + Path);
  end;
end;

// Deletes what was moved aside, or moves it back if nothing came in its place.
// False when some of it is still in use, and stays.
function ClearWay: Boolean;
var
  Folder, Path: String;
  Found: TFindRec;
begin
  Result := True;
  Folder := ExpandConstant('{app}\');
  if FindFirst(Folder + '*.before-update', Found) then
  try
    repeat
      Path := Folder + ChangeFileExt(Found.Name, '');
      if not FileExists(Path) then
        RenameFile(Folder + Found.Name, Path)
      else if not DeleteFile(Folder + Found.Name) then
        Result := False;
    until not FindNext(Found);
  finally
    FindClose(Found);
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
  while not (IsFree(ExpandConstant('{app}\tangle.exe')) and IsFree(ExpandConstant('{app}\libcef.dll'))) do
  begin
    if Tries = 120 then
    begin
      Result := 'Tangle Browser is still running.';
      exit;
    end;
    Sleep(250);
    Tries := Tries + 1;
  end;
  ClearWay;
end;

// Tangle comes back whether or not the update worked, if it closed itself to be
// updated or if somebody has tried to open it since.
procedure DeinitializeSetup;
var
  Wanted: String;
  Open: Boolean;
  Code, Tries: Integer;
begin
  if not Updating then
    exit;
  // One that still runs from a file that was moved aside is the old version. It
  // has to find the mutex when it gets to looking, or it would open. 40 waits of
  // 250 ms make 10 s, for a virus scanner that keeps it from getting there.
  Tries := 0;
  try
    while not ClearWay and (Tries < 40) do
    begin
      Sleep(250);
      Tries := Tries + 1;
    end;
  except
    // Setup can end before it knows the folder, and then asking for it fails.
    Log('Nothing was cleared up: ' + GetExceptionMessage);
  end;
  Wanted := ExpandConstant('{param:wanted|}');
  Open := (ExpandConstant('{param:relaunch|0}') = '1') or FileExists(Wanted);
  // Between that look and this, a launch can still have written the file. One
  // that writes it later finds the mutex gone, and opens by itself.
  if AtWork <> 0 then
    CloseHandle(AtWork);
  if not (Open or FileExists(Wanted)) then
    exit;
  DeleteFile(Wanted);
  try
    Exec(ExpandConstant('{app}\tangle.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
  except
    Log('Tangle was not started again: ' + GetExceptionMessage);
  end;
end;
