; PinPix multilingual Windows installer & uninstaller hooks (NSIS MUI2)
; Included automatically by MyGo via mygo.json -> windows.installerInclude.

!define MUI_LANGDLL_ALLLANGUAGES
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_WINDOWTITLE "PinPix · Language / 选择安装语言"
!define MUI_LANGDLL_INFO "Please select an installer language / 请选择安装界面语言:"
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "Software\PinPix"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguageID"

!insertmacro MUI_RESERVEFILE_LANGDLL

!macro customInit
  ; Show language selector on interactive installs (automatically skipped on /S silent updates).
  !insertmacro MUI_LANGDLL_DISPLAY
!macroend

Function un.onInit
  ; Reuse the language selected during installation for the uninstaller UI.
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

!macro customInstall
  ; Persist both NSIS LANGID (for uninstaller) and canonical locale tag (for PinPix first-launch sync).
  WriteRegStr HKCU "Software\PinPix" "InstallerLanguageID" "$LANGUAGE"
  ${If} $LANGUAGE == ${LANG_SIMPCHINESE}
    WriteRegStr HKCU "Software\PinPix" "InstallerLocale" "zh-CN"
  ${Else}
    WriteRegStr HKCU "Software\PinPix" "InstallerLocale" "en"
  ${EndIf}
!macroend

!macro customUnInstall
  DeleteRegValue HKCU "Software\PinPix" "InstallerLanguageID"
  DeleteRegValue HKCU "Software\PinPix" "InstallerLocale"
  DeleteRegKey /ifempty HKCU "Software\PinPix"
!macroend
