; Cornermark's Windows installer (NSIS 3), shaped as Pano's installer/pano.nsi. Built by
; scripts/windows.sh (from a Mac, cargo-xwin) or scripts/windows-installer.ps1 (on Windows, CI),
; which pass:
;   NAME     "Cornermark" or "Cornermark Dev"
;   APPID    local.emretufan.cornermark or local.emretufan.cornermark.dev (identity.rs: single
;            instance, AppUserModelID, login item)
;   SCHEME   cornermark or cornermark-dev (the build's link scheme)
;   PROGID   Cornermark or CornermarkDev (prefix of the file-type ProgIDs)
;   EXE      file name in the install folder ("Cornermark.exe", "Cornermark Dev.exe")
;   SRC      the built executable
;   ICON     the .ico (crates/cornermark/assets)
;   VERSION  0.6.0
;   OUT      the setup file to write
;
; Per user, no administrator rights: installs into %LOCALAPPDATA%\Programs\<NAME>, adds a Start
; menu shortcut, an entry in Settings › Apps, the build's link scheme (as the macOS bundle's
; CFBundleURLTypes) and Open With entries for the files the macOS bundle opens
; (CFBundleDocumentTypes, all LSHandlerRank Alternate there, so never the default app here).
; Uninstalling removes all of that, the login item and the notification registration; settings
; (%APPDATA%\<NAME>) stay, as they would for a reinstall. The dev and release builds have their own
; names, ids, schemes and ProgIDs, so both can be installed side by side.

Unicode true
ManifestDPIAware true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPID}"
!define CLASSES "Software\Classes"
!define COMMAND '"$INSTDIR\${EXE}" "%1"'

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${NAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "${NAME} setup"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "${NAME}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; English first: it's what a Windows in any other language gets. NSIS picks the one matching the
; system's display language. The app's languages NSIS has pages for (not Bengali, Filipino, Tamil).
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Arabic"
!insertmacro MUI_LANGUAGE "Bulgarian"
!insertmacro MUI_LANGUAGE "Catalan"
!insertmacro MUI_LANGUAGE "Croatian"
!insertmacro MUI_LANGUAGE "Czech"
!insertmacro MUI_LANGUAGE "Danish"
!insertmacro MUI_LANGUAGE "Dutch"
!insertmacro MUI_LANGUAGE "Farsi"
!insertmacro MUI_LANGUAGE "Finnish"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Greek"
!insertmacro MUI_LANGUAGE "Hebrew"
!insertmacro MUI_LANGUAGE "Hindi"
!insertmacro MUI_LANGUAGE "Hungarian"
!insertmacro MUI_LANGUAGE "Indonesian"
!insertmacro MUI_LANGUAGE "Italian"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "Malay"
!insertmacro MUI_LANGUAGE "Norwegian"
!insertmacro MUI_LANGUAGE "Polish"
!insertmacro MUI_LANGUAGE "Portuguese"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Romanian"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Serbian"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Slovak"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "Swedish"
!insertmacro MUI_LANGUAGE "Thai"
!insertmacro MUI_LANGUAGE "TradChinese"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "Ukrainian"
!insertmacro MUI_LANGUAGE "Vietnamese"

; A running copy holds the file open: close it first (only this build's executable).
!macro CloseRunning
  nsExec::Exec 'taskkill /IM "${EXE}" /F'
  Pop $0
  Sleep 600
!macroend

; An update: cargo-packager-updater ends the app and runs this setup with /S /R (silent, then
; reopen the app, as the Swift updater relaunches it). A plain install opens nothing by itself.
Function .onInstSuccess
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/R" $1
  IfErrors +2
    Exec '"$INSTDIR\${EXE}"'
FunctionEnd

; A file type the app opens: a ProgID with the app's open command, listed under each extension's
; OpenWithProgids so Explorer offers it in Open With without taking over the default app.
!macro ProgId ID DESCRIPTION
  WriteRegStr HKCU "${CLASSES}\${ID}" "" "${DESCRIPTION}"
  WriteRegStr HKCU "${CLASSES}\${ID}" "FriendlyTypeName" "${DESCRIPTION}"
  WriteRegStr HKCU "${CLASSES}\${ID}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLASSES}\${ID}\shell\open\command" "" '${COMMAND}'
!macroend
!macro OpenWith EXT ID
  WriteRegStr HKCU "${CLASSES}\${EXT}\OpenWithProgids" "${ID}" ""
  WriteRegStr HKCU "${CLASSES}\Applications\${EXE}\SupportedTypes" "${EXT}" ""
!macroend
!macro NoOpenWith EXT ID
  DeleteRegValue HKCU "${CLASSES}\${EXT}\OpenWithProgids" "${ID}"
!macroend

Section "${NAME}"
  !insertmacro CloseRunning
  SetOutPath "$INSTDIR"
  File "/oname=${EXE}" "${SRC}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0

  ; The link scheme: Windows starts the app with the link as its argument; the first process
  ; gets it as a launch link, a later one hands it to the first (single instance).
  WriteRegStr HKCU "${CLASSES}\${SCHEME}" "" "URL:${NAME}"
  WriteRegStr HKCU "${CLASSES}\${SCHEME}" "URL Protocol" ""
  WriteRegStr HKCU "${CLASSES}\${SCHEME}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLASSES}\${SCHEME}\shell\open\command" "" '${COMMAND}'

  ; Open With: images (PNG, JPEG, HEIC) open in the editor, videos (MP4, QuickTime) as a project.
  !insertmacro ProgId "${PROGID}.Image" "${NAME} image"
  !insertmacro ProgId "${PROGID}.Video" "${NAME} video"
  WriteRegStr HKCU "${CLASSES}\Applications\${EXE}" "FriendlyAppName" "${NAME}"
  WriteRegStr HKCU "${CLASSES}\Applications\${EXE}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLASSES}\Applications\${EXE}\shell\open\command" "" '${COMMAND}'
  !insertmacro OpenWith ".png" "${PROGID}.Image"
  !insertmacro OpenWith ".jpg" "${PROGID}.Image"
  !insertmacro OpenWith ".jpeg" "${PROGID}.Image"
  !insertmacro OpenWith ".heic" "${PROGID}.Image"
  !insertmacro OpenWith ".mp4" "${PROGID}.Video"
  !insertmacro OpenWith ".mov" "${PROGID}.Video"

  ; Record Project folders (.cornermarkvideo): a folder has no extension association on Windows,
  ; so a folder verb, shown only on folders named *.cornermarkvideo, opens one in the app.
  WriteRegStr HKCU "${CLASSES}\Directory\shell\${PROGID}.Project" "MUIVerb" "Open in ${NAME}"
  WriteRegStr HKCU "${CLASSES}\Directory\shell\${PROGID}.Project" "AppliesTo" 'System.FileName:"*.cornermarkvideo"'
  WriteRegStr HKCU "${CLASSES}\Directory\shell\${PROGID}.Project" "Icon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLASSES}\Directory\shell\${PROGID}.Project\command" "" '${COMMAND}'

  ; SHCNE_ASSOCCHANGED: Explorer re-reads the associations.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  !insertmacro CloseRunning
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"

  DeleteRegKey HKCU "${CLASSES}\${SCHEME}"
  DeleteRegKey HKCU "${CLASSES}\${PROGID}.Image"
  DeleteRegKey HKCU "${CLASSES}\${PROGID}.Video"
  DeleteRegKey HKCU "${CLASSES}\Applications\${EXE}"
  DeleteRegKey HKCU "${CLASSES}\Directory\shell\${PROGID}.Project"
  !insertmacro NoOpenWith ".png" "${PROGID}.Image"
  !insertmacro NoOpenWith ".jpg" "${PROGID}.Image"
  !insertmacro NoOpenWith ".jpeg" "${PROGID}.Image"
  !insertmacro NoOpenWith ".heic" "${PROGID}.Image"
  !insertmacro NoOpenWith ".mp4" "${PROGID}.Video"
  !insertmacro NoOpenWith ".mov" "${PROGID}.Video"

  ; Launch at login (rune::set_login_item writes these under the app id).
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APPID}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${APPID}"
  ; Who the toasts come from (rune-notify registers it).
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APPID}"

  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
