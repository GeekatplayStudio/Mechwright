; Makes Mechwright-Setup.exe, the installer for Windows (Inno Setup 6):
;
;     cargo build --release -p mechwright
;     iscc packaging\mechwright.iss
;
; It installs for the user who runs it, into their own profile: no
; administrator is needed, and the program can later replace itself when it
; updates. The version is read from the program's own Cargo.toml.

#define Root SourcePath + "\.."
#define Version StringChange(ReadIni(Root + "\Cargo.toml", "workspace.package", "version", ""), '"', "")
#if Version == ""
  #error The version could not be read from Cargo.toml
#endif
; Where the program was built.
#ifndef Program
  #define Program Root + "\target\release\mechwright.exe"
#endif
; To try the installer beside an installed program: iscc /DTrial. It has a
; name of its own and makes no shortcuts and no link to project files.
#ifdef Trial
  #define Id "A7C1F6E4-2B55-4C0B-8B1E-0D5B6E9C7F10"
#else
  #define Id "6E0B7C52-5B0E-4E0B-9B1C-7A3D2F4C81A6"
#endif

[Setup]
AppId={{{#Id}}
AppName=Mechwright Studio
AppVersion={#Version}
AppVerName=Mechwright Studio {#Version}
AppPublisher=Geekatplay Studio
AppPublisherURL=https://github.com/GeekatplayStudio/Mechwright
AppSupportURL=https://github.com/GeekatplayStudio/Mechwright/issues
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Mechwright
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Nothing to decide: Install, and Finish starts the program.
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=no
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
SetupIconFile={#Root}\crates\app\assets\icon\mechwright.ico
UninstallDisplayIcon={app}\mechwright.ico
UninstallDisplayName=Mechwright Studio
WizardStyle=modern
WizardImageFile=side.bmp
WizardSmallImageFile=corner.bmp
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Root}\target\installer
OutputBaseFilename=Mechwright-Setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
en.WelcomeLabel1=Mechwright Studio
en.WelcomeLabel2=Engineering design for 3D printing.%n%nThere is nothing to choose: one click, and it is installed.%n%nFree for personal, noncommercial use. Commercial use needs a licence: see Help, Licence.
ru.WelcomeLabel1=Mechwright Studio
ru.WelcomeLabel2=Инженерное проектирование для 3D-печати.%n%nВыбирать ничего не нужно: одно нажатие, и программа установлена.%n%nБесплатно для личного, некоммерческого использования. Для коммерческого нужна лицензия: меню Справка, Лицензия.

[CustomMessages]
en.ProjectFile=Mechwright project
ru.ProjectFile=Проект Mechwright

[Files]
Source: "{#Program}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\crates\app\assets\icon\mechwright.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\COMMERCIAL-LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\samples\*"; DestDir: "{app}\samples"; Flags: ignoreversion recursesubdirs createallsubdirs

#ifndef Trial
[Icons]
Name: "{userprograms}\Mechwright Studio"; Filename: "{app}\mechwright.exe"; IconFilename: "{app}\mechwright.ico"; WorkingDir: "{app}"
Name: "{userdesktop}\Mechwright Studio"; Filename: "{app}\mechwright.exe"; IconFilename: "{app}\mechwright.ico"; WorkingDir: "{app}"

[Registry]
; A double click on a project opens it.
Root: HKCU; Subkey: "Software\Classes\.gpb"; ValueType: string; ValueData: "Mechwright.Project"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Mechwright.Project"; ValueType: string; ValueData: "{cm:ProjectFile}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Mechwright.Project\DefaultIcon"; ValueType: string; ValueData: "{app}\mechwright.ico"
Root: HKCU; Subkey: "Software\Classes\Mechwright.Project\shell\open\command"; ValueType: string; ValueData: """{app}\mechwright.exe"" ""%1"""
#endif

[Run]
Filename: "{app}\mechwright.exe"; Description: "{cm:LaunchProgram,Mechwright Studio}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Left behind by an update made in the program.
Type: files; Name: "{app}\mechwright.old"
Type: files; Name: "{app}\mechwright.new"
; Copied by the older script installer.
Type: files; Name: "{app}\README.md"
Type: filesandordirs; Name: "{app}\docs"
