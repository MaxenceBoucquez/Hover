[Setup]
AppId=com.maxenceboucquez.hover
AppName=Hover
AppVersion=0.1.0
DefaultDirName={localappdata}\Programs\Hover
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Hover-Windows-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\Hover.ico
SetupIconFile=..\target\Hover.ico
CloseApplications=yes
[Files]
Source: "..\target\release\hover.exe"; DestDir: "{app}"; DestName: "Hover.exe"
Source: "..\target\Hover.ico"; DestDir: "{app}"
[Icons]
Name: "{userprograms}\Hover"; Filename: "{app}\Hover.exe"; IconFilename: "{app}\Hover.ico"
[Run]
Filename: "{app}\Hover.exe"; Description: "Launch Hover"; Flags: postinstall nowait skipifsilent
[Code]
procedure CurUninstallStepChanged(Step: TUninstallStep);
var Cmd: String;
begin
  if (Step = usUninstall) and RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Hover', Cmd) then
    if CompareText(Cmd, ExpandConstant('"{app}\Hover.exe"')) = 0 then
      RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Hover');
end;
