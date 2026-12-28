[Setup]
AppId=doen444
AppName=doen444
AppVersion=1.3.0
AppPublisher=Pouria444r
DefaultDirName={localappdata}\Programs\doen444
PrivilegesRequired=lowest
SetupIconFile=logo.ico
UninstallDisplayIcon={app}\logo.ico
OutputBaseFilename=doen444-Setup
WizardStyle=modern
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
[Files]
Source: "target\release\doen444.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "logo.ico"; DestDir: "{app}"
Source: "THIRD_PARTY.md"; DestDir: "{app}"
[Icons]
Name: "{autoprograms}\doen444"; Filename: "{app}\doen444.exe"; IconFilename: "{app}\logo.ico"
[Run]
Filename: "{app}\doen444.exe"; Description: "Launch doen444"; Flags: nowait postinstall skipifsilent
