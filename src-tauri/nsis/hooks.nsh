; Installer hooks for the HardwareMonitorCli sidecar.
;
; The sidecar runs as a LocalSystem Windows service so it can use the PawnIO kernel
; driver (CPU temperatures) without the app ever asking for admin rights. Admin rights
; are needed only here, at install time (installMode = perMachine).

; Up to 0.1.x the product name (and the exe name) was "divoom-monitor". Tauri's NSIS template
; keys the install folder, the Apps entry, the shortcuts and the autostart value by product name,
; so an install of the old name is removed here (see MigrateLegacyInstall).
; App data follows `identifier`, which did not change, so settings are kept.
!define LEGACY_PRODUCTNAME "divoom-monitor"
!define LEGACY_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_PRODUCTNAME}"
!define AUTOSTART_RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define AUTOSTART_APPROVEDKEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

; Which shortcuts the old install had. The old uninstaller deletes them, and in update mode
; (/UPDATE, as the in-app updater runs us) the template only re-targets existing shortcuts,
; so NSIS_HOOK_POSTINSTALL creates them again under the new name.
Var LegacyDesktopShortcut
Var LegacyStartMenuShortcut

!macro MigrateLegacyInstall
  Push $0
  Push $1
  Push $2

  ReadRegStr $0 HKLM "${LEGACY_UNINSTKEY}" "InstallLocation"
  ${If} $0 != ""
    ; The template stores InstallLocation in quotes.
    StrCpy $1 $0 1
    ${If} $1 == '"'
      StrCpy $0 $0 -1 1
    ${EndIf}

    ; Ask to close a running old app (or close it when silent) before its uninstaller would kill it.
    !insertmacro CheckIfAppIsRunning "${LEGACY_PRODUCTNAME}.exe" "${PRODUCTNAME}"

    ; The old uninstaller removes the autostart value (it is not run with /UPDATE); keep its state.
    ReadRegStr $2 HKCU "${AUTOSTART_RUNKEY}" "${LEGACY_PRODUCTNAME}"

    ${If} ${FileExists} "$DESKTOP\${LEGACY_PRODUCTNAME}.lnk"
      StrCpy $LegacyDesktopShortcut 1
    ${EndIf}
    ${If} ${FileExists} "$SMPROGRAMS\${LEGACY_PRODUCTNAME}.lnk"
      StrCpy $LegacyStartMenuShortcut 1
    ${EndIf}

    DetailPrint "Removing the previous version from $0..."
    ${If} ${FileExists} "$0\uninstall.exe"
      ; Silent: app data is deleted only when its checkbox is ticked, which never happens here.
      ; It also removes the old service, firewall rule, shortcuts and Apps entry; this install
      ; creates them again. `_?=` makes ExecWait wait for it (and leaves uninstall.exe behind).
      ClearErrors
      ExecWait '"$0\uninstall.exe" /S _?=$0' $1
      ${If} ${Errors}
      ${OrIf} $1 <> 0
        DetailPrint "The previous version's uninstaller failed (exit code $1)."
      ${Else}
        Delete "$0\uninstall.exe"
        ${If} $0 != $INSTDIR
          RMDir "$0"
        ${EndIf}
      ${EndIf}
    ${Else}
      ; Folder already gone: drop the dangling Apps entry.
      DeleteRegKey HKLM "${LEGACY_UNINSTKEY}"
    ${EndIf}
    DeleteRegKey HKLM "${MANUKEY}\${LEGACY_PRODUCTNAME}"

    DeleteRegValue HKCU "${AUTOSTART_RUNKEY}" "${LEGACY_PRODUCTNAME}"
    DeleteRegValue HKCU "${AUTOSTART_APPROVEDKEY}" "${LEGACY_PRODUCTNAME}"
    ${If} $2 != ""
      ; Same value tauri-plugin-autostart writes (src-tauri/src/lib.rs), under the new name.
      WriteRegStr HKCU "${AUTOSTART_RUNKEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
    ${EndIf}

    ; The uninstaller may have removed the folder if it is the same as the new one.
    SetOutPath $INSTDIR
  ${EndIf}

  Pop $2
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; On update/reinstall the running service locks its files; stop it first.
  ; `net stop` waits for the service to stop (sc stop does not). Fails harmlessly if absent.
  ; Stopped before the old uninstaller runs, so its `sc delete` removes the service at once
  ; instead of marking it for deletion (which would make `sc create` below fail).
  DetailPrint "Stopping HardwareMonitorCli service..."
  nsExec::ExecToLog 'net stop "HardwareMonitorCli"'

  !insertmacro MigrateLegacyInstall
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $LegacyDesktopShortcut == 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
  ${If} $LegacyStartMenuShortcut == 1
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  ${EndIf}

  ; PawnIO is a shared, signed driver (also used by LibreHardwareMonitor and others).
  ; Its setup handles "already installed" and upgrades by itself.
  DetailPrint "Installing PawnIO driver..."
  nsExec::ExecToLog '"$INSTDIR\redist\PawnIO_setup.exe" -install -silent'

  DetailPrint "Registering HardwareMonitorCli as Windows Service..."
  ; binPath is quoted: the install dir contains spaces (unquoted service paths are a security issue).
  nsExec::ExecToLog 'sc create "HardwareMonitorCli" binPath= "\"$INSTDIR\sidecar\HardwareMonitorCli.exe\"" start= auto DisplayName= "Hardware Monitor CLI"'
  ; If the service already existed (update or a dev registration), point it at this install.
  nsExec::ExecToLog 'sc config "HardwareMonitorCli" binPath= "\"$INSTDIR\sidecar\HardwareMonitorCli.exe\"" start= auto'
  nsExec::ExecToLog 'sc description "HardwareMonitorCli" "Provides CPU/GPU metrics for PixelHub"'
  nsExec::ExecToLog 'sc failure "HardwareMonitorCli" reset= 60 actions= restart/5000/restart/10000/restart/30000'
  nsExec::ExecToLog 'sc start "HardwareMonitorCli"'
  DetailPrint "HardwareMonitorCli service registered."

  ; Live screen values: the Times Gate fetches them from the app over the LAN
  ; (src-tauri/src/live_screen.rs), so inbound connections must be allowed.
  ; "Divoom Monitor" is the rule name from before the app was renamed to PixelHub.
  DetailPrint "Allowing PixelHub through Windows Firewall..."
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Divoom Monitor"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="PixelHub"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="PixelHub" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=TCP enable=yes profile=private,public'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Divoom Monitor"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="PixelHub"'
  DetailPrint "Removing HardwareMonitorCli service..."
  nsExec::ExecToLog 'net stop "HardwareMonitorCli"'
  nsExec::ExecToLog 'sc delete "HardwareMonitorCli"'
  ; PawnIO is intentionally left installed: other apps may rely on it.
  DetailPrint "HardwareMonitorCli service removed."
!macroend
