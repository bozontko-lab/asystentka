; Skrót „Hub” na pulpicie (etap 3): otwiera okno Hubu, a gdy aplikacja nie działa,
; uruchamia ją od razu z oknem Hubu. Instalator Tauri wstawia te makra do swojego skryptu.

!macro NSIS_HOOK_POSTINSTALL
  CreateShortcut "$DESKTOP\Hub.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--hub" "$INSTDIR\${MAINBINARYNAME}.exe" 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$DESKTOP\Hub.lnk"
!macroend
