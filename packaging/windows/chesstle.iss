; Inno Setup script for the Chesstle Windows installer.
; The release workflow passes AppVersion, SourceDir and OutputDir with /D.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\windows\Chesstle"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist\windows"
#endif

[Setup]
AppName=Chesstle
AppVersion={#AppVersion}
AppPublisher=Chesstle
DefaultDirName={autopf}\Chesstle
DefaultGroupName=Chesstle
DisableProgramGroupPage=yes
OutputDir={#OutputDir}
OutputBaseFilename=Chesstle-{#AppVersion}-windows-x86-64-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\assets\icons\brand.ico
UninstallDisplayIcon={app}\chess-trainer.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Chesstle"; Filename: "{app}\chess-trainer.exe"
Name: "{autodesktop}\Chesstle"; Filename: "{app}\chess-trainer.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\chess-trainer.exe"; Description: "Launch Chesstle"; Flags: nowait postinstall skipifsilent
