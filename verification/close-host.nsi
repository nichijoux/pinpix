; Standalone Win32 macro regression. No installation, no file operations,
; no FindWindow or external window handles. Only its own invisible STATIC.
Unicode true
RequestExecutionLevel user
Name "PinPix Window Test"
OutFile "${TEST_OUTPUT}"
SilentInstall silent
AutoCloseWindow true
!include "..\installer\close-host.nsh"
Section
  SetErrorLevel 11
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "Private", i 0x80000000, i 0, i 0, i 16, i 16, p 0, p 0, p 0, p 0)p.r3'
  ${If} $3 P= 0
    Quit
  ${EndIf}
  System::Call 'kernel32::GetCurrentProcessId()i.r4'
  System::Call 'user32::GetWindowThreadProcessId(p r3, *i .r5)'
  ${If} $4 != $5
    Quit
  ${EndIf}
  SetErrorLevel 12
  !insertmacro PinPixRequestClose "$3" "$EXEDIR\other\$EXEFILE"
  System::Call 'user32::IsWindow(p r3)i.r5'
  ${If} $5 = 0
    Quit
  ${EndIf}
  SetErrorLevel 13
  !insertmacro PinPixRequestClose "$3" "$EXEPATH"
  System::Call 'user32::IsWindow(p r3)i.r5'
  ${If} $5 != 0
    Quit
  ${EndIf}
  SetErrorLevel 0
SectionEnd
