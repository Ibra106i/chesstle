; NSIS installer script for Chesstle on Windows.
;
; The release workflow / scripts/package.py passes AppVersion, NumericVersion,
; SourceDir, OutputDir and OutputBaseFilename with /D.
;
; Design choices:
; - per-user install under %LOCALAPPDATA%\Programs\Chesstle, no admin rights;
; - Start Menu shortcut created for the current user;
; - optional Desktop shortcut, unchecked by default;
; - custom uninstaller prompt asking whether to delete user data, defaulting
;   to keep it (so reinstalling keeps profiles, games and settings);
; - "Beta" is visible in the installer title, branding and Apps & Features.

Unicode true

!ifndef AppVersion
  !define AppVersion "0.1.0"
!endif
!ifndef NumericVersion
  !define NumericVersion "0.1.0.0"
!endif
!ifndef SourceDir
  !define SourceDir "..\..\dist\windows\Chesstle"
!endif
!ifndef OutputDir
  !define OutputDir "..\..\dist\windows"
!endif
!ifndef OutputBaseFilename
  !define OutputBaseFilename "Chesstle-${AppVersion}-windows-x86-64-setup"
!endif
!ifndef IconFile
  !define IconFile "${__FILEDIR__}\..\..\assets\icons\brand.ico"
!endif

!include "MUI2.nsh"

Name "Chesstle ${AppVersion} Beta"
Caption "Chesstle ${AppVersion} Beta Setup"
BrandingText "Chesstle ${AppVersion} Beta"
OutFile "${OutputDir}\${OutputBaseFilename}.exe"
InstallDir "$LOCALAPPDATA\Programs\Chesstle"
InstallDirRegKey HKCU "Software\Chesstle" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${NumericVersion}"
VIAddVersionKey "ProductName" "Chesstle"
VIAddVersionKey "FileDescription" "Chesstle ${AppVersion} Beta installer"
VIAddVersionKey "CompanyName" "Chesstle"
VIAddVersionKey "LegalCopyright" "Chesstle contributors"
VIAddVersionKey "ProductVersion" "${AppVersion} Beta"
VIAddVersionKey "FileVersion" "${AppVersion}"

!define MUI_ICON "${IconFile}"
!define MUI_UNICON "${IconFile}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Install Chesstle ${AppVersion} Beta"
!define MUI_WELCOMEPAGE_TEXT "This will install Chesstle ${AppVersion} Beta for you only (no administrator rights needed).$\r$\n$\r$\nGames, reviews, profiles and settings are stored in your user data folder and are kept when you uninstall unless you choose to delete them."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "Chesstle (required)" SEC_APP
  SectionIn RO
  SetOutPath "$INSTDIR"
  File /r "${SourceDir}\*"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Chesstle" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Chesstle" "Version" "${AppVersion}"

  SetShellVarContext current
  CreateDirectory "$SMPROGRAMS"
  CreateShortCut "$SMPROGRAMS\Chesstle.lnk" "$INSTDIR\chess-trainer.exe" "" "$INSTDIR\chess-trainer.exe" 0

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "DisplayName" "Chesstle ${AppVersion} Beta"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "DisplayVersion" "${AppVersion}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "Publisher" "Chesstle"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "DisplayIcon" "$INSTDIR\chess-trainer.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "NoRepair" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle" "EstimatedSize" 150000
SectionEnd

Section /o "Desktop shortcut" SEC_DESKTOP
  SetShellVarContext current
  CreateShortCut "$DESKTOP\Chesstle.lnk" "$INSTDIR\chess-trainer.exe" "" "$INSTDIR\chess-trainer.exe" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_APP} "Chesstle desktop app, bundled Stockfish builds, starter content and legal notices. Installed for the current user only."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} "Also create a shortcut to Chesstle on your Desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; Default button is No (MB_DEFBUTTON2), so pressing Enter keeps user data.
  ; User data lives in %APPDATA%\chesstrainer\ChessTrainer (database, profiles,
  ; saved games, reviews, settings, crash report, credentials fallback).
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
    "Also delete your Chesstle user data?$\r$\n$\r$\nYes - delete profiles, games, reviews, settings and other local data in:$\r$\n$APPDATA\chesstrainer\ChessTrainer$\r$\n$\r$\nNo - keep my data for a future install (recommended)." \
    IDYES delete_user_data

  Goto remove_app

delete_user_data:
  RMDir /r "$APPDATA\chesstrainer\ChessTrainer"
  RMDir "$APPDATA\chesstrainer"

remove_app:
  SetShellVarContext current
  Delete "$SMPROGRAMS\Chesstle.lnk"
  Delete "$DESKTOP\Chesstle.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle"
  DeleteRegKey HKCU "Software\Chesstle"
  ; Remove the installed application files. User data lives outside $INSTDIR.
  RMDir /r "$INSTDIR"
SectionEnd
