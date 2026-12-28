; The app was called Project Thread up to version 0.1.36. Installing it under its new name first takes
; the old one off. Its notes and settings stay where they are, because both use the same folder.
; "/UPDATE" leaves its place in the list of apps that start with Windows, which the app takes over.
!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Project Thread" "UninstallString"
  ${If} $R0 != ""
    StrCpy $R0 $R0 -1 1
    ${GetParent} $R0 $R1
    ; With "_?=" it runs in place, so that this waits for it. It can't delete itself then.
    ExecWait '"$R0" /S /UPDATE _?=$R1'
    Delete "$R0"
    RMDir "$R1"
    Delete "$SMPROGRAMS\Project Thread.lnk"
    Delete "$SMPROGRAMS\Project Thread\Project Thread.lnk"
    RMDir "$SMPROGRAMS\Project Thread"
    Delete "$DESKTOP\Project Thread.lnk"
  ${EndIf}
!macroend
