; The shell window is hidden even while the main panel is visible. Validate
; its owner by full executable path before requesting a clean application quit.
!include "LogicLib.nsh"
!include "WinMessages.nsh"
!macro PinPixRequestClose WINDOW TARGET
  System::Store S
  StrCpy $R0 "${WINDOW}"
  StrCpy $R1 "${TARGET}"
  System::Call 'user32::GetWindowThreadProcessId(p R0, *i .R2)i.R3'
  ${If} $R3 != 0
    System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i R2)p.R4'
    ${If} $R4 P<> 0
      System::Call 'kernel32::QueryFullProcessImageNameW(p R4, i 0, w .R5, *i ${NSIS_MAX_STRLEN})i.R6'
      System::Call 'kernel32::CloseHandle(p R4)'
      ${If} $R6 != 0
      ${AndIf} $R5 == $R1
        System::Call 'user32::GetWindowThreadProcessId(p R0, *i .R7)i.R8'
        ${If} $R8 == $R3
        ${AndIf} $R7 == $R2
          SendMessage $R0 ${WM_CLOSE} 0 0 /TIMEOUT=500
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  System::Store L
!macroend
