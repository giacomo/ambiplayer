; Installer for AmbiPlayer, built by scripts/package.py with Inno Setup 6.
; It passes the version, the built program, the notices and the file types.

#define Exe "AmbiPlayer.exe"

[Setup]
AppId={{6B0E4C1A-7D0B-4E5E-9A43-1C2F8B5D9E71}
AppName=AmbiPlayer
AppVersion={#Version}
AppPublisher=AmbiPlayer
AppPublisherURL=https://github.com/giacomo/ambiplayer
AppSupportURL=https://github.com/giacomo/ambiplayer/issues
VersionInfoVersion={#Version}
; For the current user only, so no administrator rights are needed.
PrivilegesRequired=lowest
DefaultDirName={autopf}\AmbiPlayer
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
UninstallDisplayIcon={app}\{#Exe}
SetupIconFile=..\assets\icon.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#OutputDir}
OutputBaseFilename=AmbiPlayer-{#Version}-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[CustomMessages]
en.ContextMenu=Add "Play with AmbiPlayer" to the right-click menu of videos and songs
de.ContextMenu="Mit AmbiPlayer abspielen" ins Rechtsklick-Menü von Videos und Liedern
en.PlayWith=Play with AmbiPlayer
de.PlayWith=Mit AmbiPlayer abspielen
en.DefaultApps=Choose AmbiPlayer as the default player (Windows settings)
de.DefaultApps=AmbiPlayer als Standardplayer wählen (Windows-Einstellungen)
en.NoVlc=AmbiPlayer needs VLC media player 3.x, 64-bit, which was not found.%n%nInstall it from videolan.org, before or after AmbiPlayer.
de.NoVlc=AmbiPlayer braucht den VLC media player 3.x (64 Bit), der nicht gefunden wurde.%n%nInstalliere ihn von videolan.org, vor oder nach AmbiPlayer.

[Tasks]
Name: "contextmenu"; Description: "{cm:ContextMenu}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "{#Exe}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Notices}"; DestDir: "{app}"; DestName: "THIRD-PARTY-LICENSES.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AmbiPlayer"; Filename: "{app}\{#Exe}"
Name: "{autodesktop}\AmbiPlayer"; Filename: "{app}\{#Exe}"; Tasks: desktopicon

[Registry]
; Makes AmbiPlayer known to "Open with" and to "Default apps". Which program opens a file type
; remains the choice of the user; Windows does not let an installer take that over.
Root: HKA; Subkey: "Software\Classes\Applications\{#Exe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "AmbiPlayer"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#Exe}\shell\open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKA; Subkey: "Software\Classes\Applications\{#Exe}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"" --open ""%1"""
Root: HKA; Subkey: "Software\AmbiPlayer"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\AmbiPlayer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "AmbiPlayer"
Root: HKA; Subkey: "Software\AmbiPlayer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Video player that turns your other monitors into ambient lighting"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "AmbiPlayer"; ValueData: "Software\AmbiPlayer\Capabilities"; Flags: uninsdeletevalue

; One class each for videos, songs and lists.
#sub AddClass
  #define public Id "AmbiPlayer." + ClassName
Root: HKA; Subkey: "Software\Classes\{#Id}"; ValueType: string; ValueData: "{#ClassName} (AmbiPlayer)"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#Id}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Exe},0"
Root: HKA; Subkey: "Software\Classes\{#Id}\shell\open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKA; Subkey: "Software\Classes\{#Id}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"" --open ""%1"""
#endsub
#define public ClassName "Video"
#expr AddClass
#define public ClassName "Audio"
#expr AddClass
#define public ClassName "Playlist"
#expr AddClass

; The entries for each file type, written by scripts/package.py.
#include FileTypes

[Run]
Filename: "ms-settings:defaultapps?registeredAppUser=AmbiPlayer"; Description: "{cm:DefaultApps}"; Flags: postinstall shellexec skipifsilent unchecked
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,AmbiPlayer}"; Flags: postinstall nowait skipifsilent
; The player updating itself runs the setup silently and wants to be opened again.
Filename: "{app}\{#Exe}"; Flags: nowait; Check: Relaunch

[Code]
function HasVlc: Boolean;
var
  Folder: String;
begin
  Result := RegQueryStringValue(HKLM64, 'SOFTWARE\VideoLAN\VLC', 'InstallDir', Folder)
    and FileExists(AddBackslash(Folder) + 'libvlc.dll');
end;

function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpReady) and not HasVlc and not WizardSilent then
    MsgBox(CustomMessage('NoVlc'), mbInformation, MB_OK);
end;
