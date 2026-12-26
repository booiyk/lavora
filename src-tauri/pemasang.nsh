; Daftarkan Lavora sebagai peramban, supaya muncul di Setelan Windows > Aplikasi default.
; Windows tetap meminta pengguna yang memilih; pemasang tidak mengubah pilihan itu.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML" "" "Dokumen Lavora"
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML" "URL Protocol" ""
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML\Application" "ApplicationName" "Lavora"
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML\Application" "ApplicationIcon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHELL_CONTEXT "Software\Classes\LavoraHTML\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'

  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora" "" "Lavora"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities" "ApplicationName" "Lavora"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities" "ApplicationIcon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities" "ApplicationDescription" "Peramban web yang tenang."
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities\StartMenu" "StartMenuInternet" "Lavora"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities\URLAssociations" "http" "LavoraHTML"
  WriteRegStr SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora\Capabilities\URLAssociations" "https" "LavoraHTML"
  WriteRegStr SHELL_CONTEXT "Software\RegisteredApplications" "Lavora" "Software\Clients\StartMenuInternet\Lavora\Capabilities"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Saat pembaruan, versi lama dicopot dulu. Pendaftaran dibiarkan agar pilihan pengguna tidak hilang.
  ${If} $UpdateMode <> 1
    DeleteRegValue SHELL_CONTEXT "Software\RegisteredApplications" "Lavora"
    DeleteRegKey SHELL_CONTEXT "Software\Clients\StartMenuInternet\Lavora"
    DeleteRegKey SHELL_CONTEXT "Software\Classes\LavoraHTML"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  ${EndIf}
!macroend
