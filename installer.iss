; Installer Tag Wajah. Dibuat oleh bangun.py, jangan dijalankan langsung.
; Butuh /DVersi=... /DSumber=<folder berisi TagWajah.exe + DLL> /DKeluar=<folder installer>

#define Nama "Tag Wajah"

[Setup]
AppId={{B3E4C1A7-5D2F-4E8B-A9C6-7F1D0E2B8C53}
AppName={#Nama}
AppVersion={#Versi}
AppPublisher=EEDTAN
AppPublisherURL=https://github.com/EEDTAN/tag-wajah
AppSupportURL=https://github.com/EEDTAN/tag-wajah/issues
DefaultDirName={autopf}\{#Nama}
DefaultGroupName={#Nama}
DisableProgramGroupPage=yes
; dipasang untuk pengguna ini saja, tanpa izin administrator
PrivilegesRequired=lowest
OutputDir={#Keluar}
OutputBaseFilename=TagWajah-{#Versi}-Setup
SetupIconFile=ikon.ico
UninstallDisplayIcon={app}\TagWajah.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Sumber}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#Nama}"; Filename: "{app}\TagWajah.exe"
Name: "{group}\{cm:UninstallProgram,{#Nama}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#Nama}"; Filename: "{app}\TagWajah.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\TagWajah.exe"; Description: "{cm:LaunchProgram,{#Nama}}"; Flags: nowait postinstall skipifsilent
