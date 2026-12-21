; The installer for Windows, made by tools/package.py with Inno Setup:
;   ISCC /DVersion=0.3.12 /DProgramFile=C:\...\VecScribe.exe /OFOLDER vecscribe.iss
;
; It installs for whoever starts it, without the password of an administrator. The plotter's settings and the notes lie in
; the folder .vecscribe of the person; neither the installer nor the removal touches it.

#ifndef Version
  #error Version is needed
#endif
#ifndef ProgramFile
  #error ProgramFile is needed
#endif

[Setup]
; never to be changed: by it a newer installer finds what an older one has installed
AppId={{4B3C6583-07B3-4B53-83B8-51E9E7061D26}
AppName=VecScribe
AppVersion={#Version}
AppVerName=VecScribe {#Version}
AppPublisher=VecScribe
AppPublisherURL=https://github.com/xinitkey/VecScribe
AppSupportURL=https://github.com/xinitkey/VecScribe/issues
AppUpdatesURL=https://github.com/xinitkey/VecScribe/releases
VersionInfoVersion={#Version}
VersionInfoDescription=VecScribe Setup
OutputBaseFilename=VecScribe-setup-windows-x64
PrivilegesRequired=lowest
DefaultDirName={autopf}\VecScribe
DisableDirPage=auto
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; an open program may be writing a sheet: it is not closed from outside, the person is asked to (see [Code])
CloseApplications=no
RestartApplications=no
UninstallDisplayName=VecScribe
UninstallDisplayIcon={app}\VecScribe.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\vecscribe.ico
WizardImageFile=side-164.png,side-328.png
WizardSmallImageFile=logo-58.png,logo-116.png

[Languages]
; the first one is for systems in any other language
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
en.ConfirmUninstall=Remove %1?%n%nThe settings of the plotter and your notes stay in the folder .vecscribe.
ru.ConfirmUninstall=Удалить %1?%n%nНастройки плоттера и конспекты останутся в папке .vecscribe.

[CustomMessages]
en.IsOpen=VecScribe is open.%n%nLet it finish the sheet, close it and press Retry.
ru.IsOpen=VecScribe сейчас открыт.%n%nДождитесь, пока допишется лист, закройте программу и нажмите «Повторить».
en.StillOpen=VecScribe is still open, so nothing was changed. Close it and start the installer again.
ru.StillOpen=VecScribe всё ещё открыт, поэтому ничего не изменено. Закройте его и запустите установку снова.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ProgramFile}"; DestDir: "{app}"; DestName: "VecScribe.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\VecScribe"; Filename: "{app}\VecScribe.exe"
Name: "{autodesktop}\VecScribe"; Filename: "{app}\VecScribe.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\VecScribe.exe"; Description: "{cm:LaunchProgram,VecScribe}"; Flags: nowait postinstall skipifsilent

[Code]
{ Windows lets nobody write to the file of a program that is running. }
function IsRunning(const Path: String): Boolean;
var
  Opened: TFileStream;
begin
  Result := False;
  if FileExists(Path) then
    try
      Opened := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
      Opened.Free;
    except
      Result := True;
    end;
end;

{ Asks until the program is closed; False when the person gives up, and at once in a silent run. }
function IsClosed: Boolean;
var
  Path: String;
begin
  Path := ExpandConstant('{app}\VecScribe.exe');
  Result := not IsRunning(Path);
  while not Result do
  begin
    if SuppressibleMsgBox(CustomMessage('IsOpen'), mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
      Exit;
    Result := not IsRunning(Path);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not IsClosed then
    Result := CustomMessage('StillOpen');
end;

function InitializeUninstall: Boolean;
begin
  Result := IsClosed;
end;
