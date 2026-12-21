; OpenArc's Windows installer: a per-user install without administrator rights, into
; %LOCALAPPDATA%\Programs\<app id>, registered with Default Apps, Start, and Apps ▸ Installed apps.
; script/release_windows.sh builds it with makensis on the Linux build host (docs/releasing.md).
;
; makensis -DAPP_ID=OpenArc -DAPP_NAME=OpenArc -DVERSION=0.5.10 -DBUILD=27 -DSOURCE=<layout>
;          -DOUTPUT=<setup.exe> -DICON=<openarc.ico> [-DARCH=x64|arm64] [-DSIGN_COMMAND=<script taking a file>]
;          installer.nsi
;
; ARCH is the processor the layout is built for: x64 (the default) or arm64. The installer itself is x64 either way,
; which Windows 11 on ARM runs; an arm64 installer stops on a machine that is not ARM64.
;
; The layout holds `installed-files.txt`: every file and folder it installs, which the next version's installer
; and the uninstaller remove, so nothing else in the folder is touched.
;
; Switches: /S silent; /UPDATE the app's own update (waits for it to quit, keeps every choice); /RELAUNCH starts the
; app afterwards with the switches in relaunch.txt beside the installer; /D=<folder> last, unquoted.
;
; While it waits for the app's files and replaces them, the installer holds the mutex Local\<app id>-Install. The
; app's program, started meanwhile with no OpenArc running, leaves its arguments in
; %LOCALAPPDATA%\<app id>\launch-after-install.txt and ends; a silent installer starts the app with them when it is
; done (Desktop/openarc-update/src/windows.rs). The launch after an update carries --after-update: an app the person
; already started again opens nothing more for it.
; The profile (%LOCALAPPDATA%\<app id>) stays through updates and, unless the person asks, uninstalls.

Unicode true
ManifestDPIAware true
Target amd64-unicode
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!macro REQUIRE NAME
  !ifndef ${NAME}
    !error "define ${NAME} (APP_ID, APP_NAME, VERSION, BUILD, SOURCE, OUTPUT and ICON)"
  !endif
!macroend
!insertmacro REQUIRE APP_ID
!insertmacro REQUIRE APP_NAME
!insertmacro REQUIRE VERSION
!insertmacro REQUIRE BUILD
!insertmacro REQUIRE SOURCE
!insertmacro REQUIRE OUTPUT
!insertmacro REQUIRE ICON
!ifndef ARCH
  !define ARCH "x64"
!endif

; Authenticode: SIGN_COMMAND signs the installer and the uninstaller as makensis writes them.
!ifdef SIGN_COMMAND
  !finalize '"${SIGN_COMMAND}" "%1"' = 0
  !uninstfinalize '"${SIGN_COMMAND}" "%1"' = 0
!endif

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define CLIENT_KEY "Software\Clients\StartMenuInternet\${APP_ID}"
!define PROG_ID "${APP_ID}HTML"
!define EXE "openarc.exe"
!define INSTALL_MUTEX "Local\${APP_ID}-Install"
!define LAUNCH_REQUEST "$LOCALAPPDATA\${APP_ID}\launch-after-install.txt"

Name "${APP_NAME}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP_ID}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
; No branding line over the buttons: Windows draws it gray on gray.
BrandingText " "
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.${BUILD}"
VIFileVersion "${VERSION}.${BUILD}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey "CompanyName" "OpenArc"
VIAddVersionKey "LegalCopyright" "OpenArc contributors"
VIAddVersionKey "FileVersion" "${VERSION} (${BUILD})"
VIAddVersionKey "ProductVersion" "${VERSION} (${BUILD})"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "TextFunc.nsh"
!include "x64.nsh"

; The welcome and finish pages' picture: the icon on the window's gray, drawn at twice the size so it stays sharp
; when Windows scales the page.
!ifndef WIZARD_BITMAP
  !define WIZARD_BITMAP "wizard.bmp"
!endif
!define MUI_WELCOMEFINISHPAGE_BITMAP "${WIZARD_BITMAP}"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH AspectFitHeight
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${WIZARD_BITMAP}"
!define MUI_WELCOMEPAGE_TITLE "Install ${APP_NAME}"
!define MUI_WELCOMEPAGE_TEXT "${APP_NAME} ${VERSION} installs in your user folder and needs no administrator rights.$\r$\n$\r$\nClick Install to continue."
!define MUI_FINISHPAGE_TITLE "${APP_NAME} is installed"
!define MUI_FINISHPAGE_TEXT "Find ${APP_NAME} in Start. To open links with it, choose it in Settings > Apps > Default apps."
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${APP_NAME}"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Update
Var Relaunch
Var InstallMutex

; Waits until the app's files are free: a running OpenArc keeps its executables and libraries open. A silent update
; waits up to a minute for the app it came from to finish quitting and then returns with $R2 at 1, for the caller
; to end the run; otherwise the person closes the app.
!macro WAIT_FOR_APP UN
Function ${UN}WaitForApp
  StrCpy $R1 0
  ${Do}
    StrCpy $R2 0
    ${If} ${FileExists} "$INSTDIR\${EXE}"
      ClearErrors
      FileOpen $R0 "$INSTDIR\${EXE}" a
      ${If} ${Errors}
        StrCpy $R2 1
      ${Else}
        FileClose $R0
      ${EndIf}
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\chrome-engine\chrome.dll"
      ClearErrors
      FileOpen $R0 "$INSTDIR\chrome-engine\chrome.dll" a
      ${If} ${Errors}
        StrCpy $R2 1
      ${Else}
        FileClose $R0
      ${EndIf}
    ${EndIf}
    ${If} $R2 == 0
      Return
    ${EndIf}
    ${If} ${Silent}
      IntOp $R1 $R1 + 1
      ${If} $R1 > 120
        Return
      ${EndIf}
      Sleep 500
    ${ElseIf} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Quit ${APP_NAME} to continue." IDCANCEL`
      Quit
    ${EndIf}
  ${Loop}
FunctionEnd
!macroend
!insertmacro WAIT_FOR_APP ""
!insertmacro WAIT_FOR_APP "un."

; Deletes what `installed-files.txt` lists: `F <path>` files, then `D <path>` folders, deepest first, if empty.
!macro REMOVE_INSTALLED UN
Function ${UN}RemoveInstalled
  ${IfNot} ${FileExists} "$INSTDIR\installed-files.txt"
    Return
  ${EndIf}
  ClearErrors
  FileOpen $R0 "$INSTDIR\installed-files.txt" r
  ${IfNot} ${Errors}
    ${Do}
      ClearErrors
      FileRead $R0 $R1
      ${If} ${Errors}
        ${Break}
      ${EndIf}
      ${TrimNewLines} $R1 $R1
      StrCpy $R2 $R1 2
      StrCpy $R3 $R1 "" 2
      ${If} $R3 == ""
        ${Continue}
      ${EndIf}
      ${If} $R2 == "F "
        Delete "$INSTDIR\$R3"
      ${ElseIf} $R2 == "D "
        RMDir "$INSTDIR\$R3"
      ${EndIf}
    ${Loop}
    FileClose $R0
  ${EndIf}
  Delete "$INSTDIR\installed-files.txt"
FunctionEnd
!macroend
!insertmacro REMOVE_INSTALLED ""
!insertmacro REMOVE_INSTALLED "un."

; Gives the shortcut $R0 the app's AppUserModelID, the one its process and windows take (the app id), so the taskbar
; groups the running app with the shortcut and a pin of either stays one button. NSIS has no command for it: the
; shell's link, its file and its property store through the System plugin.
!define CLSID_SHELL_LINK "{00021401-0000-0000-C000-000000000046}"
!define IID_SHELL_LINK "{000214F9-0000-0000-C000-000000000046}"
!define IID_PERSIST_FILE "{0000010B-0000-0000-C000-000000000046}"
!define IID_PROPERTY_STORE "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}"
!define PKEY_APP_USER_MODEL "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}"
Function SetShortcutAppId
  System::Call 'ole32::CoCreateInstance(g "${CLSID_SHELL_LINK}", p 0, i 1, g "${IID_SHELL_LINK}", *p .r1) i .r0'
  ${If} $0 != 0
    DetailPrint "No shell link for $R0: $0"
    Return
  ${EndIf}
  System::Call '$1->0(g "${IID_PERSIST_FILE}", *p .r2) i .r0'
  ${If} $0 == 0
    ; IPersistFile::Load, read and write.
    System::Call '$2->5(w R0, i 2) i .r0'
    ${If} $0 == 0
      System::Call '$1->0(g "${IID_PROPERTY_STORE}", *p .r3) i .r0'
      ${If} $0 == 0
        ; PKEY_AppUserModel_ID (pid 5) as a VT_LPWSTR (31) PROPVARIANT; IPropertyStore::SetValue, then Commit.
        System::Call '*(&w128 "${APP_ID}") p .r5'
        System::Call '*(&i2 31, &i2 0, &i4 0, p r5, p 0) p .r4'
        System::Call '*(g "${PKEY_APP_USER_MODEL}", i 5) p .r6'
        System::Call '$3->6(p r6, p r4) i .r0'
        ${If} $0 == 0
          System::Call '$3->7() i .r0'
        ${EndIf}
        ; IPersistFile::Save into the file it loaded.
        ${If} $0 == 0
          System::Call '$2->6(p 0, i 1) i .r0'
        ${EndIf}
        ${If} $0 != 0
          DetailPrint "Cannot give $R0 the app's AppUserModelID: $0"
        ${EndIf}
        System::Free $6
        System::Free $4
        System::Free $5
        System::Call '$3->2()'
      ${EndIf}
    ${EndIf}
    System::Call '$2->2()'
  ${EndIf}
  System::Call '$1->2()'
FunctionEnd

; From here until StartAppAgain the app's files are not its own: its program leaves a launch for later
; (INSTALL_MUTEX above). A request left before this run belongs to a run that is over.
Function HoldLaunches
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "${INSTALL_MUTEX}") p .r0'
  StrCpy $InstallMutex $0
  Delete "${LAUNCH_REQUEST}"
FunctionEnd

; The updater writes UTF-8 without a BOM, including on systems whose ANSI code page is not UTF-8.
; Read the whole command line or none of it. A partial switch could select a different profile.
Function ReadRelaunch
  StrCpy $R1 ""
  ClearErrors
  FileOpen $R0 "$EXEDIR\relaunch.txt" r
  IfErrors done
  FileSeek $R0 0 END $R2
  FileSeek $R0 0 SET
  IfErrors close
  ; At most three UTF-8 bytes per UTF-16 code unit.
  IntOp $R3 ${NSIS_MAX_STRLEN} * 3
  ${If} $R2 > 0
  ${AndIf} $R2 <= $R3
    System::Alloc $R2
    Pop $R3
    ${If} $R3 != 0
      System::Call 'kernel32::ReadFile(p R0, p R3, i R2, *i .R4, p 0) i .R5'
      ${If} $R5 != 0
      ${AndIf} $R4 == $R2
        ; CP_UTF8 and MB_ERR_INVALID_CHARS. The count excludes the terminator.
        System::Call 'kernel32::MultiByteToWideChar(i 65001, i 8, p R3, i R2, w .R1, i ${NSIS_MAX_STRLEN}) i .R5'
        ${If} $R5 > 0
        ${AndIf} $R5 < ${NSIS_MAX_STRLEN}
          StrCpy $R1 $R1 $R5
          StrLen $R4 $R1
          ${If} $R4 == $R5
            ${TrimNewLines} $R1 $R1
          ${Else}
            StrCpy $R1 ""
          ${EndIf}
        ${Else}
          StrCpy $R1 ""
        ${EndIf}
      ${EndIf}
      System::Free $R3
    ${EndIf}
  ${EndIf}
close:
  FileClose $R0
done:
FunctionEnd

; Prefix in $R0 (including the trailing space), arguments in $R1. As in the updater, omit oversized arguments.
Function BuildLaunchCommand
  StrLen $R2 $R0
  StrLen $R3 $R1
  IntOp $R2 $R2 + $R3
  ${If} $R2 < ${NSIS_MAX_STRLEN}
    StrCpy $R0 "$R0$R1"
  ${EndIf}
FunctionEnd

; The files are whole again, replaced or left as they were: lets the app start, and a silent run starts it when a
; launch was held meanwhile (with that launch's arguments), or as the update's own relaunch. The wizard's last page
; offers to open the app instead.
Function StartAppAgain
  System::Call 'kernel32::CloseHandle(p $InstallMutex)'
  StrCpy $R1 ""
  ClearErrors
  FileOpen $R0 "${LAUNCH_REQUEST}" r
  ${IfNot} ${Errors}
    FileReadUTF16LE $R0 $R1
    FileClose $R0
    ${TrimNewLines} $R1 $R1
    Delete "${LAUNCH_REQUEST}"
    ${IfNot} ${Silent}
      Return
    ${EndIf}
    StrCpy $R0 '"$INSTDIR\${EXE}" '
  ${ElseIf} $Relaunch == 1
    Call ReadRelaunch
    StrCpy $R0 '"$INSTDIR\${EXE}" --after-update '
  ${Else}
    Return
  ${EndIf}
  Call BuildLaunchCommand
  Exec $R0
FunctionEnd

Function .onInit
  SetShellVarContext current
  !if "${ARCH}" == "arm64"
    ${IfNot} ${IsNativeARM64}
      ${IfNot} ${Silent}
        MessageBox MB_OK|MB_ICONSTOP "This ${APP_NAME} is for Windows on ARM. Download the x64 version for this PC."
      ${EndIf}
      SetErrorLevel 2
      Quit
    ${EndIf}
  !endif
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"
  Call HoldLaunches
  Call WaitForApp
  ${If} $R2 != 0
    ; The files stayed busy: nothing was replaced, and the app as it is starts again where it was asked for.
    Call StartAppAgain
    SetErrorLevel 2
    Quit
  ${EndIf}
  ; The previous version's files, so none it had and this one dropped stays behind.
  Call RemoveInstalled
  SetOutPath "$INSTDIR"
  File /r "${SOURCE}/*"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Apps ▸ Installed apps.
  ${GetSize} "$INSTDIR" "/S=0K" $R0 $R1 $R2
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION} (${BUILD})"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "OpenArc"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://openarcbrowser.app"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $R0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "VersionBuild" ${BUILD}

  ; The class pages and links open with: http, https and the page files below.
  WriteRegStr HKCU "Software\Classes\${PROG_ID}" "" "${APP_NAME} HTML Document"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\Application" "ApplicationName" "${APP_NAME}"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\Application" "ApplicationIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\Application" "ApplicationCompany" "OpenArc"

  ; Default Apps: OpenArc as a browser, with the links and files it can open.
  WriteRegStr HKCU "${CLIENT_KEY}" "" "${APP_NAME}"
  WriteRegStr HKCU "${CLIENT_KEY}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLIENT_KEY}\shell\open\command" "" '"$INSTDIR\${EXE}"'
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities" "ApplicationName" "${APP_NAME}"
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities" "ApplicationIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities" "ApplicationDescription" "A web browser for your tabs, Spaces and the web."
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities\StartMenu" "StartMenuInternet" "${APP_ID}"
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities\URLAssociations" "http" "${PROG_ID}"
  WriteRegStr HKCU "${CLIENT_KEY}\Capabilities\URLAssociations" "https" "${PROG_ID}"
  !macro ASSOCIATE EXTENSION
    WriteRegStr HKCU "${CLIENT_KEY}\Capabilities\FileAssociations" "${EXTENSION}" "${PROG_ID}"
    WriteRegStr HKCU "Software\Classes\${EXTENSION}\OpenWithProgids" "${PROG_ID}" ""
  !macroend
  !insertmacro ASSOCIATE ".htm"
  !insertmacro ASSOCIATE ".html"
  !insertmacro ASSOCIATE ".shtml"
  !insertmacro ASSOCIATE ".xht"
  !insertmacro ASSOCIATE ".xhtml"
  !insertmacro ASSOCIATE ".svg"
  !insertmacro ASSOCIATE ".webp"
  !insertmacro ASSOCIATE ".pdf"
  WriteRegStr HKCU "Software\RegisteredApplications" "${APP_ID}" "${CLIENT_KEY}\Capabilities"
  !if "${APP_ID}" == "OpenArc"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\App Paths\${EXE}" "" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\App Paths\${EXE}" "Path" "$INSTDIR"
  !endif

  ; Start. An update keeps the shortcut the person may have moved or removed, and gives one from an earlier version
  ; the app's AppUserModelID.
  ${If} $Update != 1
    CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  ${EndIf}
  ${If} ${FileExists} "$SMPROGRAMS\${APP_NAME}.lnk"
    StrCpy $R0 "$SMPROGRAMS\${APP_NAME}.lnk"
    Call SetShortcutAppId
  ${EndIf}
  ; Explorer and Default Apps read the new registration.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  Call StartAppAgain
SectionEnd

Section "Uninstall"
  Call un.WaitForApp
  ${If} $R2 != 0
    SetErrorLevel 2
    Quit
  ${EndIf}
  ; The log Chrome writes beside its program after an error (a process ended by force), which the layout lacks.
  Delete "$INSTDIR\chrome-engine\debug.log"
  Call un.RemoveInstalled
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  ; The sites installed as apps start the program that is gone now: their shortcuts go with it (their data stays
  ; with the profile below).
  RMDir /r "$SMPROGRAMS\${APP_ID} Apps"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${CLIENT_KEY}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${APP_ID}"
  DeleteRegKey HKCU "Software\Classes\${PROG_ID}"
  ; The name and icon notifications show, which the app registers under its AppUserModelID, and Windows' settings for
  ; the app's notifications, which keep the name and icon Windows first read for it.
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APP_ID}"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\${APP_ID}"
  !macro UNASSOCIATE EXTENSION
    DeleteRegValue HKCU "Software\Classes\${EXTENSION}\OpenWithProgids" "${PROG_ID}"
  !macroend
  !insertmacro UNASSOCIATE ".htm"
  !insertmacro UNASSOCIATE ".html"
  !insertmacro UNASSOCIATE ".shtml"
  !insertmacro UNASSOCIATE ".xht"
  !insertmacro UNASSOCIATE ".xhtml"
  !insertmacro UNASSOCIATE ".svg"
  !insertmacro UNASSOCIATE ".webp"
  !insertmacro UNASSOCIATE ".pdf"
  !if "${APP_ID}" == "OpenArc"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\App Paths\${EXE}"
  !endif
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  ; The profile: tabs, history, sign-ins. Kept unless the person asks (a silent uninstall keeps it).
  ${IfNot} ${Silent}
  ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your ${APP_NAME} data (tabs, history, passwords and settings)?" IDYES`
    RMDir /r "$LOCALAPPDATA\${APP_ID}"
  ${EndIf}
SectionEnd
