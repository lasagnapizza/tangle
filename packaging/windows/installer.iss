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
; Setup counts no file that has a Check, or counts it twice.
ExtraDiskSpaceRequired={#Size}
UninstallDisplaySize={#Size}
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

[Code]
// Tangle updates itself by running this installer with /update=1, and with
// /relaunch=1 to be opened again afterwards. Of what follows, an install a person
// runs only has SetupMutex, NoUpdate and ForgetOldFolders.
//
// An update and an install by hand never work at the same time: each makes its own
// mutex first and then looks for the other's, so one of them always sees the other.

const
  // There for as long as this installer may be replacing files. A Tangle that
  // is opened meanwhile looks for it, writes the file named by /wanted= and ends
  // at once, or its own files would be in the way. src/update/installer.rs has
  // the same names in it.
  UpdateMutex = 'Local\TangleBrowserUpdate';
  // There while any installer of Tangle runs. A Tangle that closes for it does
  // not start another one.
  SetupMutex = 'Local\TangleBrowserSetup';
  BeingUpdated = 'Tangle Browser is being updated. Try again when that is done.';
  SYNCHRONIZE = $100000;
  ERROR_ACCESS_DENIED = 5;
  ERROR_ALREADY_EXISTS = 183;
  WAIT_OBJECT_0 = 0;
  WAIT_ABANDONED = $80;

var
  // The two mutexes, as an update has them open.
  AtWork, OfSetup: THandle;

// Inno Setup's own CreateMutex can't be let go of before Setup ends.
function CreateMutexW(Attributes: THandle; Owned: BOOL; Name: String): THandle;
  external 'CreateMutexW@kernel32.dll stdcall';
function OpenMutexW(Access: DWORD; Inherit: BOOL; Name: String): THandle;
  external 'OpenMutexW@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

function Updating: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

function IsThere(const Mutex: String): Boolean;
var
  Handle: THandle;
begin
  Handle := OpenMutexW(SYNCHRONIZE, False, Mutex);
  // One of an administrator is there, and not for everybody to open.
  Result := (Handle <> 0) or (DLLGetLastError = ERROR_ACCESS_DENIED);
  if Handle <> 0 then
    CloseHandle(Handle);
end;

// For an install a person runs: whether no update is at work, or not any more. It
// must not take that mutex itself, or the Tangle it opens at its end would leave
// it to an update.
function NoUpdate: Boolean;
var
  Tries: Integer;
begin
  Tries := 0;
  Result := not IsThere(UpdateMutex);
  while not Result do
  begin
    if WizardSilent then
    begin
      // 240 waits of 250 ms make a minute.
      if Tries = 240 then
      begin
        Log(BeingUpdated);
        exit;
      end;
      Sleep(250);
      Tries := Tries + 1;
    end
    else if MsgBox(BeingUpdated, mbError, MB_RETRYCANCEL) <> IDRETRY then
      exit;
    Result := not IsThere(UpdateMutex);
  end;
end;

// The first thing Setup does. The Tangle that started it has the mutex open, and
// ends once it finds it owned: from then on this keeps it there. That Tangle
// owns it for an instant whenever it looks. Whoever owns it for longer is another
// update at work, and two would write over each other.
function InitializeSetup: Boolean;
var
  Waited: DWORD;
begin
  if not Updating then
  begin
    // Windows closes it when Setup ends.
    CreateMutexW(0, False, SetupMutex);
    Result := NoUpdate;
    exit;
  end;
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
    exit;
  end;
  // Tangle has ended by now, or is about to, so AtWork stays for DeinitializeSetup
  // to bring it back.
  OfSetup := CreateMutexW(0, False, SetupMutex);
  if (OfSetup = 0) or (DLLGetLastError = ERROR_ALREADY_EXISTS) then
  begin
    Log('Somebody is installing Tangle Browser.');
    if OfSetup <> 0 then
      CloseHandle(OfSetup);
    OfSetup := 0;
    Result := False;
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

// All files in Folder. The program is the last: it is swapped last and goes back
// first, so as long as anything is missing it is still the old one, which knows
// that the update did not work and tries again.
function FilesOf(const Folder: String): TStringList;
var
  I: Integer;
begin
  Result := TStringList.Create;
  ListFiles(Folder + '\', '', Result);
  I := Result.IndexOf('tangle.exe');
  if I >= 0 then
  begin
    Result.Delete(I);
    Result.Add('tangle.exe');
  end;
end;

// The folders that hold files of a version that was replaced. One of them can only
// be deleted once `<folder>.done` is beside it: all of the new version was in its
// place then. Without that, some of what it holds may be nowhere else.
function OldFolders: TStringList;
var
  App: String;
  Found: TFindRec;
begin
  Result := TStringList.Create;
  App := ExpandConstant('{app}\');
  if FindFirst(App + 'old-version-*', Found) then
  try
    repeat
      if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then
        Result.Add(App + Found.Name);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

// For when every file of the new version is in its place. If the mark can't be
// written, the folder goes at once, or the next update would go back to it. What
// is in use stays, and gets another chance to be marked: there is more room now.
procedure MarkDone(const Folder: String);
begin
  if SaveStringToFile(Folder + '.done', '', False) then
    exit;
  if not DelTree(Folder, True, True, True) and not SaveStringToFile(Folder + '.done', '', False) then
    Log('Neither marked as done nor deleted: ' + Folder);
end;

// Deletes what an update has left beside the program and nobody needs. False when
// some of it is still in use, and stays.
function ClearWay: Boolean;
var
  New: String;
  Folders: TStringList;
  I: Integer;
begin
  New := ExpandConstant('{app}\new-version');
  Result := not DirExists(New) or DelTree(New, True, True, True);
  Folders := OldFolders;
  try
    for I := 0 to Folders.Count - 1 do
      if FileExists(Folders[I] + '.done') then
      begin
        // The mark goes last, or what is left would be taken for the only copy.
        if DelTree(Folders[I], True, True, True) then
          DeleteFile(Folders[I] + '.done')
        else
          Result := False;
      end;
  finally
    Folders.Free;
  end;
end;

// Deletes a folder with no files in it, however deep. Any file keeps it there.
procedure RemoveEmpty(const Folder: String);
var
  Found: TFindRec;
begin
  if FindFirst(Folder + '\*', Found) then
  try
    repeat
      if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and (Found.Name <> '.') and (Found.Name <> '..') then
        RemoveEmpty(Folder + '\' + Found.Name);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
  RemoveDir(Folder);
end;

// Moves one old file back. The new one has to go first, and comes back if the old
// one can't be moved: better that than none.
function Return(const App, New, Old, Name: String): Boolean;
begin
  Result := False;
  if FileExists(App + Name) then
  begin
    ForceDirectories(ExtractFileDir(New + Name));
    DeleteFile(New + Name);
    if not RenameFile(App + Name, New + Name) then
      exit;
  end;
  ForceDirectories(ExtractFileDir(App + Name));
  Result := RenameFile(Old + Name, App + Name);
  if not Result then
    RenameFile(New + Name, App + Name);
end;

// Moves all that Folder holds back to its place, however often that takes, for as
// many times 250 ms as Limit says. What is not back by then stays in Folder.
function GoBack(const Folder: String; const Limit: Integer): Boolean;
var
  App: String;
  Files: TStringList;
  I, Tries: Integer;
begin
  App := ExpandConstant('{app}\');
  Files := FilesOf(Folder);
  try
    Tries := 0;
    repeat
      if Tries > 0 then
        Sleep(250);
      for I := Files.Count - 1 downto 0 do
        if Return(App, App + 'new-version\', Folder + '\', Files[I]) then
          Files.Delete(I);
      Tries := Tries + 1;
    until (Files.Count = 0) or (Tries > Limit);
    Result := Files.Count = 0;
    for I := 0 to Files.Count - 1 do
      Log('Still not back in place: ' + Files[I]);
  finally
    Files.Free;
  end;
  if Result then
  begin
    Log('The old version is back in place.');
    RemoveEmpty(Folder);
  end;
end;

// Ends what an earlier update could not, or was cut short in: a mix of two
// versions becomes the old one again.
function FinishGoingBack: Boolean;
var
  Folders: TStringList;
  I: Integer;
begin
  Result := True;
  Folders := OldFolders;
  try
    for I := 0 to Folders.Count - 1 do
      if not FileExists(Folders[I] + '.done') then
      begin
        Log('An earlier update did not end, going back: ' + Folders[I]);
        // 120 waits of 250 ms make 30 s.
        if not GoBack(Folders[I], 120) then
          Result := False;
      end;
  finally
    Folders.Free;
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
  // One that somebody still runs from can be there. A mark without its folder is
  // of one that is gone, and must not count for this one.
  I := 0;
  repeat
    I := I + 1;
    Old := App + 'old-version-' + IntToStr(I);
    if not DirExists(Old) then
      DeleteFile(Old + '.done');
  until not DirExists(Old) and not FileExists(Old + '.done');
  Files := FilesOf(App + 'new-version');
  try
    Done := 0;
    while (Done < Files.Count) and Swap(App, New, Old + '\', Files[Done]) do
      Done := Done + 1;
    if Done < Files.Count then
    begin
      Log('Going back to the old version, this could not be replaced: ' + Files[Done]);
      // 1200 waits of 250 ms make 5 minutes. Nobody can use Tangle before.
      GoBack(Old, 1200);
    end
    else
    begin
      MarkDone(Old);
      Log('All in place: ' + IntToStr(Done));
    end;
  finally
    Files.Free;
  end;
end;

// A person who installs by hand puts every file in its place. What an update left
// is of no use then, and going back to it later would undo this install.
procedure ForgetOldFolders;
var
  Folders: TStringList;
  I: Integer;
begin
  Folders := OldFolders;
  try
    for I := 0 to Folders.Count - 1 do
      MarkDone(Folders[I]);
  finally
    Folders.Free;
  end;
  ClearWay;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  if Updating then
    PutInPlace
  else
    ForgetOldFolders;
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
  begin
    // Again, as the wizard can have been open for an hour.
    if not NoUpdate then
      Result := BeingUpdated;
    exit;
  end;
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
  if not FinishGoingBack then
  begin
    Result := 'Files of Tangle Browser are still in use.';
    exit;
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
  Wanted, Folder: String;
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
  Folder := ExpandConstant('{param:DIR|}');
  try
    Folder := ExpandConstant('{app}');
    while not ClearWay and (Tries < 40) do
    begin
      Sleep(250);
      Tries := Tries + 1;
    end;
  except
    // Setup can end before it knows the folder, and then asking for it fails.
    // Tangle has told it.
    Log('Nothing was cleared up: ' + GetExceptionMessage);
  end;
  Wanted := ExpandConstant('{param:wanted|}');
  Open := (ExpandConstant('{param:relaunch|0}') = '1') or FileExists(Wanted);
  // An install by hand that came later waits for this one. It copies its files as
  // soon as AtWork is gone, and a Tangle opened now would hold them. It opens
  // Tangle itself at its end.
  if OfSetup <> 0 then
  begin
    CloseHandle(OfSetup);
    if IsThere(SetupMutex) then
    begin
      Log('Somebody waits to install Tangle Browser, so it is not opened.');
      DeleteFile(Wanted);
      CloseHandle(AtWork);
      exit;
    end;
  end;
  // Between that look and this, a launch can still have written the file. One
  // that writes it later finds the mutex gone, and opens by itself.
  CloseHandle(AtWork);
  if not (Open or FileExists(Wanted)) then
    exit;
  DeleteFile(Wanted);
  try
    if not Exec(AddBackslash(Folder) + 'tangle.exe', '', '', SW_SHOWNORMAL, ewNoWait, Code) then
      Log('Tangle was not started again: ' + SysErrorMessage(Code));
  except
    Log('Tangle was not started again: ' + GetExceptionMessage);
  end;
end;
