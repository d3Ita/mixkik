; Installateur de mixkik (Inno Setup 6).
; Fichier en UTF-8 avec BOM : Inno Setup lit alors correctement les accents.
;
; Installation pour l'utilisateur courant uniquement : pas de droits
; administrateur, pas de fenêtre UAC.
;
;   iscc /DVersion=0.2.0 packaging\mixkik.iss
;
; L'exécutable doit déjà être compilé (cargo build --release).

#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{6D69786B-696B-4000-8000-696E7374616C}
AppName=mixkik
AppVersion={#Version}
AppVerName=mixkik {#Version}
AppPublisher=kikzill
AppPublisherURL=https://github.com/d3Ita/mixkik
AppSupportURL=https://github.com/d3Ita/mixkik/issues
AppUpdatesURL=https://github.com/d3Ita/mixkik/releases
DefaultDirName={localappdata}\Programs\mixkik
DefaultGroupName=mixkik
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
OutputDir=..\target\installer
OutputBaseFilename=mixkik-{#Version}-installation
UninstallDisplayIcon={app}\mixkik.exe
UninstallDisplayName=mixkik
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Ferme mixkik s'il tourne pendant une mise à jour.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "Créer un raccourci sur le Bureau"; Flags: unchecked
Name: "autostart"; Description: "Lancer mixkik avec Windows (discrètement, dans la zone de notification)"

[Files]
Source: "..\target\release\mixkik.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\mixkik"; Filename: "{app}\mixkik.exe"
Name: "{autodesktop}\mixkik"; Filename: "{app}\mixkik.exe"; Tasks: desktopicon

[Registry]
; Même valeur que celle qu'écrit mixkik lui-même (Réglages → Lancer avec Windows).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; \
  ValueName: "mixkik"; ValueData: """{app}\mixkik.exe"" --minimized"; \
  Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\mixkik.exe"; Description: "Ouvrir mixkik"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM mixkik.exe /F"; Flags: runhidden; \
  RunOnceId: "StopMixkik"
; Retire le lancement automatique, même s'il a été activé depuis mixkik.
Filename: "{sys}\reg.exe"; Parameters: "delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v mixkik /f"; \
  Flags: runhidden; RunOnceId: "RemoveAutostart"

[UninstallDelete]
; Les réglages (%APPDATA%\mixkik) sont gardés volontairement.
Type: dirifempty; Name: "{app}"
