; Note++ GPUI development installer (NSIS), source only: building or running it is a separate, explicit step.
;
; Build-only parity for the GPUI application. It never takes over the shipping Note++:
;  - its own folder, executable (notepp-gpui.exe), ProgID, registry keys, shortcut names and uninstall entry;
;  - it never touches the shipping uninstall key, window class or processes, and it never sets a default program:
;    associations are only "Open with" offers, and only when the matching component is chosen;
;  - per user (no administrator rights); the profile (%LOCALAPPDATA%\NotePP-GPUI) is left behind on uninstall.
; Input is the folder written by scripts\package-gpui.ps1:
;   makensis /DVERSION=0.1.0 /DAPP_DIR=..\dist\NotePP-GPUI installer\NotePP-GPUI.nsi

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!insertmacro GetFileName

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef APP_DIR
  !define APP_DIR "..\dist\NotePP-GPUI"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\dist\release\NotePP-GPUI-Setup-${VERSION}.exe"
!endif
!define APP_EXE "notepp-gpui.exe"
!define APP_NAME "Note++ GPUI (preview)"
!define INSTALL_FOLDER "Note++ GPUI"
!define PROGID "NotePP.GPUI.File"
!define APP_KEY "Software\NotePP-GPUI"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotePP-GPUI"
!define MENU_NAME "NotePP-GPUI"
!define WEBVIEW2_KEY "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${APP_NAME}"
Caption "${APP_NAME} ${VERSION} Setup"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${INSTALL_FOLDER}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${VERSION}"
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "Yogesh Prajapati"
VIAddVersionKey "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Yogesh Prajapati"

!define MUI_ICON "..\assets\app.ico"
!define MUI_UNICON "..\assets\app.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "${APP_NAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This is a side-by-side preview build. It does not replace or change the installed Note++, and it keeps its own settings and recovery files.$\r$\n$\r$\nMicrosoft Edge WebView2 is required for previews and the whiteboard."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!macro ExtList M
  !insertmacro ${M} "txt"
  !insertmacro ${M} "log"
  !insertmacro ${M} "md"
  !insertmacro ${M} "markdown"
  !insertmacro ${M} "json"
  !insertmacro ${M} "jsonc"
  !insertmacro ${M} "excalidraw"
  !insertmacro ${M} "html"
  !insertmacro ${M} "css"
  !insertmacro ${M} "xml"
  !insertmacro ${M} "yaml"
  !insertmacro ${M} "yml"
  !insertmacro ${M} "toml"
  !insertmacro ${M} "ini"
  !insertmacro ${M} "csv"
  !insertmacro ${M} "mmd"
  !insertmacro ${M} "mermaid"
  !insertmacro ${M} "js"
  !insertmacro ${M} "ts"
  !insertmacro ${M} "py"
  !insertmacro ${M} "rs"
!macroend

!macro AssocAdd EXT
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
!macroend

!macro AssocRemove EXT
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${APP_NAME} needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
FunctionEnd

; Previews and the whiteboard need the Evergreen runtime; it is not installed here.
Function CheckWebView2
  ReadRegStr $0 HKLM "${WEBVIEW2_KEY}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "${WEBVIEW2_KEY}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_OK|MB_ICONEXCLAMATION "Microsoft Edge WebView2 Runtime was not found. Previews and the whiteboard will not work until it is installed." /SD IDOK
  ${EndIf}
FunctionEnd

Section "${APP_NAME}" SecMain
  SectionIn RO
  SetShellVarContext current
  SetRegView 64

  ; Everything lives in a folder of this installer's own, so uninstalling never removes a shared folder.
  StrCpy $1 $INSTDIR 1 -1
  ${If} $1 == "\"
    StrCpy $INSTDIR $INSTDIR -1
  ${EndIf}
  ${GetFileName} $INSTDIR $0
  ${If} $0 != "${INSTALL_FOLDER}"
    StrCpy $INSTDIR "$INSTDIR\${INSTALL_FOLDER}"
  ${EndIf}

  SetOutPath "$INSTDIR"
  File "${APP_DIR}\${APP_EXE}"
  File "${APP_DIR}\WebView2Loader.dll"
  SetOutPath "$INSTDIR\assets"
  File /r "${APP_DIR}\assets\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "${APP_NAME} document"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}" "FriendlyAppName" "${APP_NAME}"
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Yogesh Prajapati"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  Call CheckWebView2
SectionEnd

Section "Start menu shortcut" SecMenu
  SetShellVarContext current
  CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  SetShellVarContext current
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section /o "Offer in 'Open with' for common text types" SecAssoc
  SetRegView 64
  !insertmacro ExtList AssocAdd
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section /o "Explorer context menu entries" SecContext
  SetRegView 64
  WriteRegStr HKCU "Software\Classes\*\shell\${MENU_NAME}" "" "Edit with ${APP_NAME}"
  WriteRegStr HKCU "Software\Classes\*\shell\${MENU_NAME}" "Icon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\*\shell\${MENU_NAME}\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\shell\${MENU_NAME}" "" "Open Folder with ${APP_NAME}"
  WriteRegStr HKCU "Software\Classes\Directory\shell\${MENU_NAME}" "Icon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\${MENU_NAME}\command" "" '"$INSTDIR\${APP_EXE}" "%V"'
SectionEnd

LangString DESC_Main ${LANG_ENGLISH} "The application and its web resources."
LangString DESC_Assoc ${LANG_ENGLISH} "Lists the app in 'Open with'. It never becomes the default program."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_Main)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAssoc} $(DESC_Assoc)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64

  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  DeleteRegKey HKCU "Software\Classes\Applications\${APP_EXE}"
  !insertmacro ExtList AssocRemove
  DeleteRegKey HKCU "Software\Classes\*\shell\${MENU_NAME}"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\${MENU_NAME}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$INSTDIR\assets"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
