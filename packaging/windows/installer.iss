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

; An update is unpacked beside what is installed, and PutInPlace moves it over
; once all of it is there. The compiler stores each file once. What is new in this
; version also goes right to its place, for the uninstaller to know it.
[Files]
Source: "..\..\dist\{#Folder}\*"; DestDir: "{app}"; Check: not Updating; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\dist\{#Folder}\*"; DestDir: "{app}"; Check: Updating; Flags: onlyifdoesntexist recursesubdirs createallsubdirs
Source: "..\..\dist\{#Folder}\*"; DestDir: "{app}\new-version"; Check: Updating; Flags: ignoreversion recursesubdirs createallsubdirs

[UninstallDelete]
; Left by an update that was cut short, or that somebody still ran the old
; version of.
Type: filesandordirs; Name: "{app}\new-version"
Type: filesandordirs; Name: "{app}\old-version-*"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\tangle.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\tangle.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\tangle.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

; Size is what all of the files take up, added up here one folder at a time.
#define Root SourcePath + "..\..\dist\" + Folder + "\"
#define Size 0
#define Folders "|"
#define Dir ""
#define Name ""
#define Found 0
#define More 0
#sub AddFound
  #expr Name = FindGetFileName(Found)
  #if DirExists(Root + Dir + Name)
    #if Name != "." && Name != ".."
      #expr Folders = Folders + Dir + Name + "\|"
    #endif
  #else
    #expr Size = Size + FileSize(Root + Dir + Name)
  #endif
#endsub
#sub AddFolder
  #expr Dir = Copy(Folders, 1, Pos("|", Folders) - 1)
  #expr Folders = Copy(Folders, Pos("|", Folders) + 1)
  #for {Found = More = FindFirst(Root + Dir + "*", faAnyFile); More; More = FindNext(Found)} AddFound
  #expr FindClose(Found)
#endsub
#for {0; Folders != ""; 0} AddFolder
#if Size <= 0
  #error There is nothing to install.
#endif

[Code]
// Tangle updates itself by running this installer with /update=1, and with
// /relaunch=1 to be opened again afterwards. SetupMutex is all of what follows
// that also happens in an install a person runs.

const
  // There for as long as this installer may be replacing files. A Tangle that
  // is opened meanwhile looks for it, writes the file named by /wanted= and ends
  // at once, or its own files would be in the way. src/update/installer.rs has
  // the same names in it.
  UpdateMutex = 'Local\TangleBrowserUpdate';
  // There while any installer of Tangle runs. A Tangle that closes for it does
  // not start another one.
  SetupMutex = 'Local\TangleBrowserSetup';
  WAIT_OBJECT_0 = 0;
  WAIT_ABANDONED = $80;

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
// owns it for an instant whenever it looks. Whoever owns it for longer is another
// update at work, and two would write over each other.
function InitializeSetup: Boolean;
var
  Waited: DWORD;
begin
  Result := True;
  // Windows closes it when Setup ends.
  CreateMutexW(0, False, SetupMutex);
  if not Updating then
    exit;
  AtWork := CreateMutexW(0, False, UpdateMutex);
  Result := AtWork <> 0;
  if not Result then
    exit;
  Waited := WaitForSingleObject(AtWork, 5000);
  Result := (Waited = WAIT_OBJECT_0) or (Waited = WAIT_ABANDONED);
  if not Result then
  begin
    Log('Another update is being installed.');
    CloseHandle(AtWork);
    AtWork := 0;
  end;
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

// Deletes both versions' folders beside the program. False when somebody still
// runs from one, which then stays.
function ClearWay: Boolean;
var
  App: String;
  Found: TFindRec;
begin
  App := ExpandConstant('{app}\');
  Result := not DirExists(App + 'new-version') or DelTree(App + 'new-version', True, True, True);
  if FindFirst(App + 'old-version-*', Found) then
  try
    repeat
      if not DelTree(App + Found.Name, True, True, True) then
        Result := False;
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

// Names all files in the folder Root + Sub, from Root on.
procedure ListFiles(const Root, Sub: String; Files: TStringList);
var
  Found: TFindRec;
begin
  if FindFirst(Root + Sub + '*', Found) then
  try
    repeat
      if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0 then
        Files.Add(Sub + Found.Name)
      else if (Found.Name <> '.') and (Found.Name <> '..') then
        ListFiles(Root, Sub + Found.Name + '\', Files);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

// Puts one new file in the place of the old one, which goes to the folder Old. A
// file in use can't be replaced or deleted, but it can be moved. Somebody may
// open one in between, or a virus scanner keep it: that ends, so it goes round
// again, 120 times 250 ms, which make 30 s.
function Swap(const App, New, Old, Name: String): Boolean;
var
  Tries: Integer;
begin
  Result := False;
  ForceDirectories(ExtractFileDir(App + Name));
  ForceDirectories(ExtractFileDir(Old + Name));
  for Tries := 0 to 120 do
  begin
    if Tries > 0 then
      Sleep(250);
    if not FileExists(App + Name) or RenameFile(App + Name, Old + Name) then
    begin
      Result := RenameFile(New + Name, App + Name);
      if Result then
        exit;
      if FileExists(Old + Name) then
        RenameFile(Old + Name, App + Name);
    end;
  end;
end;

// All of the new version, or none of it.
procedure PutInPlace;
var
  App, New, Old: String;
  Files: TStringList;
  I, Done: Integer;
begin
  App := ExpandConstant('{app}\');
  New := App + 'new-version\';
  // One that somebody still runs from can be there.
  I := 1;
  while DirExists(App + 'old-version-' + IntToStr(I)) do
    I := I + 1;
  Old := App + 'old-version-' + IntToStr(I) + '\';
  Files := TStringList.Create;
  try
    ListFiles(New, '', Files);
    Done := 0;
    while (Done < Files.Count) and Swap(App, New, Old, Files[Done]) do
      Done := Done + 1;
    if Done < Files.Count then
    begin
      Log('Going back to the old version, this could not be replaced: ' + Files[Done]);
      for I := Done - 1 downto 0 do
        if RenameFile(App + Files[I], New + Files[I]) and FileExists(Old + Files[I]) then
          RenameFile(Old + Files[I], App + Files[I]);
    end
    else
      Log('All in place: ' + IntToStr(Done));
  finally
    Files.Free;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if Updating and (CurStep = ssPostInstall) then
    PutInPlace;
end;

// Tangle may still be closing, or a second one may be running from the same
// folder. Giving up here ends the update before any file has changed.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
  Free, Total: Int64;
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
  ClearWay;
  // Setup only looks at this when a person runs it. Both versions are there for a
  // moment, and the 50 MB are for what files take up beyond their size.
  if GetSpaceOnDisk64(ExpandConstant('{app}'), Free, Total) and (Free < {#Size} + 50000000) then
    Result := 'There is not enough room for the new version.';
end;

// Tangle comes back whether or not the update worked, if it closed itself to be
// updated or if somebody has tried to open it since.
procedure DeinitializeSetup;
var
  Wanted: String;
  Open: Boolean;
  Code, Tries: Integer;
begin
  // Without the mutex, this one has done nothing and is not waited for.
  if not Updating or (AtWork = 0) then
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
