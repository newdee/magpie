; Installer hooks (bundle > windows > nsis > installerHooks in tauri.conf.json).

; On an update, wait for magpie to exit by itself before the installer looks
; for a running app.
;
; The updater starts this installer and only then exits the app, so the
; installer's check for a running app (Restart Manager, right after this
; hook) can still find magpie. The check then has to end it, and when that
; fails a silent installer gives up without a word: the update "fails" and
; the old version stays. Seen on Windows from v0.6.19: four updates in a row,
; each with Restart Manager event 10006 (magpie.exe, status "error on
; stop") within 0.1 s of the check. With the app already gone there is
; nothing to end.
;
; The test is the one the install needs: can the app's exe be opened for
; writing? A running exe cannot. Only an exe that exists is tried (opening a
; missing one would create it). After 20 seconds the installer goes on and
; its own check runs as before. A manual install (no /UPDATE) does not wait:
; its check runs at once (with a window, it first asks the user to close the
; app).
!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R9 0
    magpie_wait_exit:
      ClearErrors
      FileOpen $R8 "$INSTDIR\${MAINBINARYNAME}.exe" a
      ${IfNot} ${Errors}
        FileClose $R8
        Goto magpie_exited
      ${EndIf}
      IntOp $R9 $R9 + 1
      ${If} $R9 < 80
        Sleep 250
        Goto magpie_wait_exit
      ${EndIf}
    magpie_exited:
  ${EndIf}
!macroend
