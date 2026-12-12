; Xenon for Windows: the installer of a preview (an Inno Setup 6 script).
;
; Compiled by tools/preview_installer.py, in .github/workflows/preview.yml,
; from the folder tools/preview_zip.py puts together. Every name that
; changes from one build to the next comes in from there with /D. The
; decision is docs/decisions/release-002-windows-preview-installer.md.
;
; What the installer does on the computer it is run on:
;   - it copies the program, its icon, the guide and the licences to
;     %LOCALAPPDATA%\Programs\Xenon, for the person who runs it only, and
;     asks for no administrator's rights;
;   - it puts "Xenon" into that person's Start menu and onto their desktop;
;   - it enters "Xenon (preview)" in Windows' list of installed apps, which
;     is where Xenon is removed again.
; It leaves %LOCALAPPDATA%\Xenon alone, the folder in which the program
; keeps its list of opened presentations and their earlier versions.
; Removing Xenon leaves that folder alone too.

#ifndef Version
  #error Version is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef Numbers
  #error Numbers is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef What
  #error What is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef ProjectUrl
  #error ProjectUrl is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef Files
  #error Files is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef OutputDir
  #error OutputDir is not defined: this script is compiled by tools/preview_installer.py
#endif
#ifndef OutputName
  #error OutputName is not defined: this script is compiled by tools/preview_installer.py
#endif

[Setup]
; One id for every preview, so that a newer one replaces an older one
; instead of standing beside it.
AppId={{9793ABE4-591A-44F5-B548-CDA7BB4B8F98}
AppName=Xenon
AppVersion={#Version}
AppVerName=Xenon {#Version}, {#What}
AppPublisher=The Xenon project
AppPublisherURL={#ProjectUrl}
AppSupportURL={#ProjectUrl}/issues
DefaultDirName={autopf}\Xenon
DisableDirPage=yes
DisableProgramGroupPage=yes
AlwaysShowDirOnReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
UninstallDisplayName=Xenon (preview)
UninstallDisplayIcon={app}\Xenon.ico
SetupIconFile=xenon.ico
VersionInfoVersion={#Numbers}
VersionInfoProductName=Xenon
VersionInfoDescription=Xenon for Windows, {#What}: setup
; A running Xenon is found by this script itself (see [Code]), which can
; say in plain words what to do. Windows' own way of closing programs is
; made for programs with a window of their own.
CloseApplications=no

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
; Started in the person's Documents: the program offers the folder it was
; started in as a place to open presentations from.
Name: "{autoprograms}\Xenon"; Filename: "{app}\Xenon.exe"; WorkingDir: "{userdocs}"; IconFilename: "{app}\Xenon.ico"; Comment: "Open, show and edit PowerPoint presentations"
Name: "{autodesktop}\Xenon"; Filename: "{app}\Xenon.exe"; WorkingDir: "{userdocs}"; IconFilename: "{app}\Xenon.ico"; Comment: "Open, show and edit PowerPoint presentations"

[Run]
Filename: "{app}\Xenon.exe"; WorkingDir: "{userdocs}"; Description: "Start Xenon now"; Flags: nowait postinstall skipifsilent

[Code]
// Whether the installed program is running. Windows lets nobody open a
// running program for writing, so trying to is the test. The mode is
// "read and write" (2) with "shared with nobody" (16).
function XenonIsRunning(): Boolean;
var
  Stream: TFileStream;
  Path: String;
begin
  Result := False;
  Path := ExpandConstant('{app}\Xenon.exe');
  if not FileExists(Path) then
    Exit;
  try
    Stream := TFileStream.Create(Path, 2 or 16);
    Stream.Free;
  except
    Result := True;
  end;
end;

// Installing over a running Xenon: say so and stop, before anything is
// copied.
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if XenonIsRunning() then
    Result := 'Xenon is running. Close its black window, then start this installer again.';
end;

// Removing a running Xenon: say so and stop, before anything is removed.
// The box is one that a run without windows leaves out (MsgBox is not:
// it stopped such a run for good, in preview runs 48926697251 and
// 48926697577).
function InitializeUninstall(): Boolean;
begin
  Result := True;
  if XenonIsRunning() then
  begin
    SuppressibleMsgBox('Xenon is running. Close its black window, then remove Xenon again.', mbInformation, MB_OK, IDOK);
    Result := False;
  end;
end;
