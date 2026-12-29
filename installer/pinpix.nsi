; Build with package.ps1. All input paths are absolute.
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user
Name "PinPix"
OutFile "${OUTPUT}"
BrandingText " "
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\app.pinpix.capture"
InstallDir "$LOCALAPPDATA\Programs\PinPix"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
VIProductVersion "${NUMERIC_VERSION}.0"
VIAddVersionKey "ProductName" "PinPix"
VIAddVersionKey "FileDescription" "PinPix Setup"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "LegalCopyright" "PinPix"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\PinPix.exe"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopLink)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!include "MUI2.nsh"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!include "i18n.nsh"
!include "close-host.nsh"

LangString DesktopLink ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopLink ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString Running ${LANG_ENGLISH} "Close PinPix to continue?"
LangString Running ${LANG_SIMPCHINESE} "需要关闭 PinPix 才能继续，是否关闭？"
LangString Busy ${LANG_ENGLISH} "Please close PinPix, then try again."
LangString Busy ${LANG_SIMPCHINESE} "请退出 PinPix 后重试。"

Function .onInit
  !insertmacro customInit
FunctionEnd

; Match only PinPix.exe at the selected location. Do not close other
; installations, portable copies, the updater or programs under data\.
!macro closeApp PREFIX
Function ${PREFIX}CloseApp
  IfFileExists "$INSTDIR\PinPix.exe" 0 done
  StrCpy $1 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists "$1" +2
    StrCpy $1 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists "$1" 0 done
  System::Call 'Kernel32::SetEnvironmentVariable(t "PINPIX_SETUP_TARGET", t "$INSTDIR\PinPix.exe")'
  nsExec::Exec '"$1" -NoProfile -NonInteractive -Command "if (Get-Process PinPix -ErrorAction SilentlyContinue | Where-Object Path -EQ $$env:PINPIX_SETUP_TARGET) { exit 2 }"'
  Pop $2
  StrCmp $2 "2" 0 done
  IfSilent close
  MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(Running)" IDOK close
  Abort
  close:
    ; CloseMainWindow cannot reach a tray-only process. Signal the verified
    ; native host after confirmation and retain the old-version fallback.
    FindWindow $3 "PinPix.Native.Host" "PinPix"
    ${If} $3 P<> 0
      !insertmacro PinPixRequestClose "$3" "$INSTDIR\PinPix.exe"
    ${EndIf}
    nsExec::Exec '"$1" -NoProfile -NonInteractive -Command "Get-Process PinPix -ErrorAction SilentlyContinue | Where-Object Path -EQ $$env:PINPIX_SETUP_TARGET | ForEach-Object { [void]$$_.CloseMainWindow(); if (!$$_.WaitForExit(10000) -and $$_.Path -eq $$env:PINPIX_SETUP_TARGET) { $$_.Kill(); if (!$$_.WaitForExit(10000)) { exit 1 } } }"'
    Pop $2
    StrCmp $2 "0" done
    MessageBox MB_OK|MB_ICONSTOP "$(Busy)" /SD IDOK
    SetErrorLevel 2
    Quit
  done:
FunctionEnd
!macroend
!insertmacro closeApp ""
!insertmacro closeApp "un."

Section
  Call CloseApp
  SetOutPath "$INSTDIR"
  File "/oname=PinPix.exe" "${BINARY}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\PinPix.lnk" "$INSTDIR\PinPix.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "PinPix"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "nichijoux"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\PinPix.exe"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  !insertmacro customInstall
SectionEnd

Function CreateDesktopShortcut
  CreateShortCut "$DESKTOP\PinPix.lnk" "$INSTDIR\PinPix.exe"
FunctionEnd

Section "Uninstall"
  Call un.CloseApp
  Delete "$SMPROGRAMS\PinPix.lnk"
  Delete "$DESKTOP\PinPix.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  !insertmacro customUnInstall
  Delete "$INSTDIR\PinPix.exe"
  Delete "$INSTDIR\Uninstall.exe"
  ; Keep user captures, model files and settings even for a custom path.
  RMDir "$INSTDIR"
SectionEnd
