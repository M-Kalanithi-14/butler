; File Explorer menu (SPEC-004 FR-9). The program writes and removes its own per-user entries
; (HKCU, no administrator rights), so the installer and the uninstaller stay in step with `butler shell`.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --shell-install'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --shell-uninstall'
!macroend
