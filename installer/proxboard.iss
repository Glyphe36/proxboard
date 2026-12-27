; Installeur Windows de Proxboard (Inno Setup 6).
; Ne pas compiler à la main : utiliser installer\build-installer.ps1, qui compile
; l'appli en release puis passe la version lue dans Cargo.toml (/DAppVersion=…).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "Proxboard"
#define AppExe "proxboard.exe"
#define AppUrl "https://github.com/Glyphe36/proxboard"

[Setup]
; Identifiant unique de l'appli : ne jamais le changer (sert aux mises à jour).
AppId={{783DC468-CD6F-4131-AE84-294BC0FDE49C}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Proxboard
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
; Installation pour l'utilisateur courant, sans droits administrateur :
; %LOCALAPPDATA%\Programs\Proxboard (le dossier plugins reste modifiable).
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#AppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=Proxboard-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
CloseApplications=yes
; Demande à Windows de relire les icônes : sans cela, la barre des tâches peut
; garder une icône blanche d'une version précédente.
ChangesAssociations=yes
#ifexist "..\assets\proxboard.ico"
SetupIconFile=..\assets\proxboard.ico
#endif

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
french.Demarrage=Lancer Proxboard à l'ouverture de session Windows
english.Demarrage=Start Proxboard when I sign in to Windows

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "demarrage"; Description: "{cm:Demarrage}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
; Plugins fournis : copiés seulement s'ils n'existent pas encore (on garde les
; modifications de l'utilisateur lors d'une mise à jour).
Source: "..\plugins\*"; DestDir: "{app}\plugins"; Flags: recursesubdirs createallsubdirs onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"""; Flags: uninsdeletevalue; Tasks: demarrage

[Run]
Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
