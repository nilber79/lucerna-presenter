; The Windows installer. GitHub builds it from the packaged app:
;   iscc /DAppVersion=0.2.0 /DPackage=C:\path\to\package scripts\windows\installer.iss
; It asks whether to install for one person, which needs no administrator, or
; for everyone on the computer. Updates keep to what was chosen; to change it,
; remove Lucerna first. Without questions: /CURRENTUSER or /ALLUSERS.

#ifndef AppVersion
  #error Say which version it is: /DAppVersion=0.2.0
#endif
#ifndef Package
  #error Say where the packaged app is: /DPackage=C:\path
#endif

[Setup]
; Never change this: it is how a newer version finds the older one.
AppId={{6B0B2C52-3A6E-4A0B-9C53-0B6E1C4D7F21}
AppName=Lucerna Presenter
AppVersion={#AppVersion}
AppVerName=Lucerna Presenter {#AppVersion}
AppPublisher=Lucerna Presenter
AppPublisherURL=https://github.com/nilber79/lucerna-presenter
AppSupportURL=https://github.com/nilber79/lucerna-presenter/issues
DefaultDirName={autopf}\Lucerna Presenter
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
UsePreviousPrivileges=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
LicenseFile={#Package}\LICENSE.txt
SetupIconFile=..\..\apps\desktop\assets\lucerna.ico
UninstallDisplayIcon={app}\lucerna.exe
WizardStyle=modern
Compression=lzma2/max
LZMANumBlockThreads=4
LZMAUseSeparateProcess=yes
SolidCompression=yes
; Lucerna is never closed for you: a service may be on. See below.
CloseApplications=no
OutputBaseFilename=Lucerna-Presenter-v{#AppVersion}-setup

[Tasks]
Name: desktopicon; Description: "Put an icon on the desktop"; Flags: unchecked

[InstallDelete]
; What the older version had and this one may not.
Type: files; Name: "{app}\*.dll"
Type: filesandordirs; Name: "{app}\gstreamer"
Type: filesandordirs; Name: "{app}\locales"
Type: filesandordirs; Name: "{app}\licenses"

[Files]
Source: "{#Package}\*"; DestDir: "{app}"; Excludes: "\clips"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Lucerna Presenter"; Filename: "{app}\lucerna.exe"
Name: "{autodesktop}\Lucerna Presenter"; Filename: "{app}\lucerna.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\lucerna.exe"; Description: "Start Lucerna Presenter"; Flags: nowait postinstall skipifsilent
; Lucerna started this itself, to update: open it again, never as administrator.
Filename: "{app}\lucerna.exe"; Flags: nowait runasoriginaluser; Check: IsUpdate

[Code]
const
  // Lucerna holds this while it runs (platform_windows.rs).
  Running = 'LucernaPresenterRunning';

function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

{ Waits for Lucerna to close by itself, then asks. False to stop. }
function Closed(What: String; Wait: Integer): Boolean;
begin
  while CheckForMutexes(Running) and (Wait > 0) do
  begin
    Sleep(250);
    Wait := Wait - 1;
  end;
  Result := True;
  while Result and CheckForMutexes(Running) do
    Result := SuppressibleMsgBox('Lucerna Presenter is open. Close it, then choose OK to ' + What + '.',
      mbInformation, MB_OKCANCEL, IDCANCEL) = IDOK;
end;

function InitializeSetup: Boolean;
begin
  if IsUpdate then
    Result := Closed('update it', 120)
  else
    Result := Closed('go on', 0);
end;

function InitializeUninstall: Boolean;
begin
  Result := Closed('remove it', 0);
end;
