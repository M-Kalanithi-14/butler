; Butler installer (SPEC-004 FR-25). NSIS 3, Modern UI 2. Build it with build-installer.ps1, which passes:
;   /DVERSION=1.2.0  /DOUTFILE=<setup.exe>  /DBUTLER_EXE=<butler.exe>  /DICON=<butler.ico>
;   /DLICENSE_PAGE=<both licence texts>  /DLICENSE_MIT=<file>  /DLICENSE_APACHE=<file>  /DWELCOME_BMP=<welcome.bmp>
;
; Rules this script keeps:
;  - It starts without administrator rights. Only "for everyone" asks for them: the installer starts itself
;    again through Windows (runas) and the new process skips the first pages. In the elevated process nothing
;    reads or writes anything of the user account (HKCU, %LOCALAPPDATA%), because that account may be another
;    one than the person at the keyboard (a standard user who typed an administrator password of another account).
;  - PATH is never edited by NSIS text functions. `butler path add|remove` does it, keeping every other entry.
;  - Nothing in an install folder is ever run with administrator rights. The installer and the uninstaller each carry their
;    own copy of butler.exe and run it from a fresh folder under Program Files (only administrators can create files
;    there) while elevated. A missing or damaged butler.exe in the install folder does not matter.
;  - "For everyone" has ONE folder, Program Files\Butler: no folder page, /D= is refused (87). It is created by the elevated
;    process, so it inherits from Program Files, and `butler path check-dir --everyone` must find no link, an owner
;    SYSTEM/Administrators/TrustedInstaller and no other writer, before anything else happens.
;  - Files that the installer is going to run with administrator rights (butler.exe, uninstall.exe) are deleted before they are
;    written, so the new ones inherit the rights of the folder. A file that was moved in keeps its own rights, and writing over
;    it in place would keep them.
;  - /S silent, /ALLUSERS, /CURRENTUSER, /FORCE (older over newer), /D=folder (last, only for /CURRENTUSER). NSIS drops a /D=
;    value it cannot use (a drive root, a relative or network path) without a word; .onInit reads the command line to see that.
;  - A silent run says why it stopped (a message box would not be seen): the reasons go to a log file that each run starts new,
;    with one header line (name, version, date, time). With administrator rights it is $PROGRAMFILES64\butler-setup.log, which
;    normal users can neither write nor replace, so the elevated setup cannot be made to write somewhere else through a link
;    (a link or a folder at that place is not written to). Without them it is %TEMP%\butler-setup.log. A run that ends
;    with exit code 0 deletes the file of its own place.
;  - Exit codes: 0 done, 2 stopped by the user, 3 installed/removed but the PATH step failed, 32 butler.exe in use (after
;    10 seconds when silent), 87 folder refused, 740 administrator rights needed, 1603 the setup could not run its own copy of butler.exe,
;    1638 a newer Butler is installed.
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!include FileFunc.nsh
!include nsDialogs.nsh
!include Sections.nsh

!insertmacro GetParameters
!insertmacro GetOptions
!include WordFunc.nsh
!insertmacro VersionCompare
!insertmacro WordFind
!insertmacro GetTime
!insertmacro un.GetTime

!ifndef VERSION
  !error "pass /DVERSION=x.y.z"
!endif
!ifndef OUTFILE
  !error "pass /DOUTFILE=<setup.exe>"
!endif

!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler"
!define PUBLISHER "Butler contributors"
!define URL "https://github.com/M-Kalanithi-14/butler"

Name "Butler ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$PROGRAMFILES64\Butler"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
BrandingText "Butler ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Butler"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 MK"
VIAddVersionKey "FileDescription" "Butler installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Var AllUsers     ; "1" everyone, "0" only me
Var CustomDir    ; "1" when /D= gave the folder
Var Elevated     ; "1" in the process that Windows started with administrator rights for this install
Var IsAdmin
Var RadioAll
Var RadioMe
Var FinishText
Var PathFailed
Var Force
Var Helper
Var HelperDir
Var LogStarted   ; "1" once this run has started its log file
Var Created      ; "1" when this run made the folder for everyone (it is removed again if nothing came into it)

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "${WELCOME_BMP}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${WELCOME_BMP}"

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfElevated
!define MUI_WELCOMEPAGE_TEXT "Butler keeps the history of your files, so that you can go back to any earlier version.$\r$\n$\r$\nYou use it from a terminal: when the setup is done, open a new terminal and type butler.$\r$\n$\r$\nClick Next to continue."
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfElevated
!insertmacro MUI_PAGE_LICENSE "${LICENSE_PAGE}"
Page custom WhomPage WhomLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipDirForEveryone
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Butler is installed"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH

!define MUI_WELCOMEPAGE_TEXT "Butler will be removed from this computer and taken out of PATH.$\r$\n$\r$\nYour repositories and settings stay where they are.$\r$\n$\r$\nClick Next to continue."
!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------- shared pieces

; Is butler.exe in $INSTDIR in use? Opening a running program for writing fails.
!macro BusyCheck UN
Function ${UN}BusyCheck
  IfFileExists "$INSTDIR\butler.exe" 0 done
  ; A read-only file cannot be opened for writing, so the probe would call it "in use": the attribute is cleared for the
  ; probe (NoLink has run before) and put back when the run stops here.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\butler.exe") i .r2'
  System::Call 'kernel32::SetFileAttributesW(w "$INSTDIR\butler.exe", i 0x80)'
  StrCpy $1 0
  again:
  ClearErrors
  FileOpen $0 "$INSTDIR\butler.exe" a
  ${IfNot} ${Errors}
    FileClose $0
    Goto done
  ${EndIf}
  IfSilent silent
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Butler is running: a terminal or another program is using $INSTDIR\butler.exe.$\r$\n$\r$\nClose it, then choose Retry. Cancel stops here and changes nothing." IDRETRY again
  System::Call 'kernel32::SetFileAttributesW(w "$INSTDIR\butler.exe", i r2)'
  Call ${UN}DropHelper
  Abort
  silent:
  ; a program that was just closed may still hold the file for a moment: try for about 10 seconds
  IntOp $1 $1 + 1
  ${If} $1 < 10
    Sleep 1000
    Goto again
  ${EndIf}
  Push "$INSTDIR\butler.exe is still in use after 10 seconds. Nothing was changed."
  Call ${UN}Say
  System::Call 'kernel32::SetFileAttributesW(w "$INSTDIR\butler.exe", i r2)'
  Call ${UN}DropHelper
  SetErrorLevel 32 ; ERROR_SHARING_VIOLATION
  Abort
  done:
FunctionEnd
!macroend
!insertmacro BusyCheck ""
!insertmacro BusyCheck "un."

; Starts the program in $2 again with administrator rights (the Windows question) with the parameters in $0.
; Result in $0: "1" when Windows started it.
!macro Relaunch UN
Function ${UN}Relaunch
  System::Call 'shell32::ShellExecuteW(p 0, w "runas", w r2, w r0, p 0, i 1) i .r1'
  ${If} $1 > 32
    StrCpy $0 "1"
  ${Else}
    StrCpy $0 "0"
  ${EndIf}
FunctionEnd
!macroend
!insertmacro Relaunch ""
!insertmacro Relaunch "un."

; Where the log goes: see the head of this file.
!macro Log UN
Function ${UN}LogPath
  ${If} $IsAdmin == "1"
    StrCpy $R7 "$PROGRAMFILES64\butler-setup.log"
  ${Else}
    StrCpy $R7 "$TEMP\butler-setup.log"
  ${EndIf}
FunctionEnd

; Shows the text on the stack. Silent (/S) nobody sees a message box, so the text goes to the log file instead.
Function ${UN}Say
  Pop $R9
  IfSilent 0 box
  Call ${UN}LogPath
  System::Call 'kernel32::GetFileAttributesW(w R7) i .R8'
  IntOp $R6 $R8 & 0x410 ; a folder or a link: not written to
  ${If} $R8 != -1
  ${AndIf} $R6 != 0
    Goto box
  ${EndIf}
  ${If} $LogStarted == "1"
    FileOpen $R8 "$R7" a
    FileSeek $R8 0 END
  ${Else}
    StrCpy $LogStarted "1"
    FileOpen $R8 "$R7" w
    ${${UN}GetTime} "" "L" $R0 $R1 $R2 $R3 $R4 $R5 $R6
    !if "${UN}" == ""
      FileWrite $R8 "Butler setup ${VERSION}, $R2-$R1-$R0 $R4:$R5:$R6$\r$\n"
    !else
      FileWrite $R8 "Butler uninstaller ${VERSION}, $R2-$R1-$R0 $R4:$R5:$R6$\r$\n"
    !endif
  ${EndIf}
  FileWrite $R8 "$R9$\r$\n"
  FileClose $R8
  box:
  MessageBox MB_OK|MB_ICONSTOP "$R9" /SD IDOK
FunctionEnd

; The run ended with exit code 0: the file of an earlier run that stopped is not needed any more.
Function ${UN}DropLog
  Call ${UN}LogPath
  Delete "$R7"
FunctionEnd
!macroend
!insertmacro Log ""
!insertmacro Log "un."

; A link or a folder where butler.exe or uninstall.exe stands is refused, before anything is opened or changed through it
; (setup and uninstaller). $0: the full path. Silent: exit code 87.
!macro NoLink UN
Function ${UN}NoLink
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1'
  IntOp $2 $1 & 0x410 ; a folder or a link
  ${If} $1 != -1
  ${AndIf} $2 != 0
    Push "$0 is a link or a folder, so Butler leaves it alone. Nothing was changed."
    Call ${UN}Say
    Call ${UN}DropHelper
    SetErrorLevel 87 ; ERROR_INVALID_PARAMETER
    Abort
  ${EndIf}
FunctionEnd
!macroend
!insertmacro NoLink ""
!insertmacro NoLink "un."

; Deletes a file that is going to be written again, so that the new one gets the rights of the folder (a read-only file
; is made normal first; NoLink has run). A file that stays is refused. $0: the full path. Silent: exit code 87. The old
; file is not kept for a way back: if writing the new one fails (disk full), the old one is gone, as it would be damaged
; by writing over it in place.
Function Replaceable
  System::Call 'kernel32::SetFileAttributesW(w r0, i 0x80)' ; FILE_ATTRIBUTE_NORMAL
  Delete "$0"
  IfFileExists "$0" 0 done
  Push "$0 cannot be replaced: Windows does not let it go. Nothing else was changed."
  Call Say
  Call DropHelper
  SetErrorLevel 87 ; ERROR_INVALID_PARAMETER
  Abort
  done:
FunctionEnd

Function TrimSlash
  StrCpy $0 $INSTDIR 1 -1
  ${If} $0 == "\"
    StrCpy $INSTDIR $INSTDIR -1
  ${EndIf}
FunctionEnd

; The folder offered for the chosen kind: an earlier install of that kind, else the default. Not when /D= was given.
Function SetModeDefaults
  ${If} $AllUsers == "1"
    StrCpy $INSTDIR "$PROGRAMFILES64\Butler" ; the one folder for everyone
    Return
  ${EndIf}
  ${If} $CustomDir == "1"
    Return
  ${EndIf}
  ReadRegStr $1 HKCU "${UNKEY}" "InstallLocation"
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Butler"
  ${If} $1 != ""
    StrCpy $INSTDIR $1
  ${EndIf}
FunctionEnd


; ---------------------------------------------------------------- the private copy of butler.exe

; Leftovers of an earlier run (a crash): folders named exactly .butler-setup-<digits> in Program Files, real folders only.
Function CleanLeftovers
  FindFirst $2 $3 "$PROGRAMFILES64\.butler-setup-*"
  next:
  StrCmp $3 "" done
  StrCpy $4 $3 "" 14
  StrCmp $4 "" skip
  StrCpy $5 0
  digits:
  StrCpy $6 $4 1 $5
  StrCmp $6 "" isname
  IntOp $7 $6 + 0
  StrCmp $7 $6 0 skip
  IntOp $5 $5 + 1
  Goto digits
  isname:
  System::Call 'kernel32::GetFileAttributesW(w "$PROGRAMFILES64\$3") i .r7'
  IntOp $8 $7 & 0x10
  IntOp $9 $7 & 0x400
  ${If} $8 != 0
  ${AndIf} $9 == 0
    Delete "$PROGRAMFILES64\$3\helper.exe"
    RMDir "$PROGRAMFILES64\$3"
  ${EndIf}
  skip:
  FindNext $2 $3
  Goto next
  done:
  FindClose $2
FunctionEnd

; A fresh folder for the copy of butler.exe that does the work. For everyone (elevated): under Program Files, where only
; administrators can create files. Otherwise (only for me, or the question before the administrator rights): inside the
; plugins folder of this process.
!macro HelperDir UN
Function ${UN}MakeHelperDir
  ${If} $AllUsers == "1"
  ${AndIf} $IsAdmin == "1"
    !if "${UN}" == ""
      Call CleanLeftovers
    !endif
    System::Call 'kernel32::GetTickCount() i .r0'
    StrCpy $HelperDir "$PROGRAMFILES64\.butler-setup-$0"
  ${Else}
    InitPluginsDir
    StrCpy $HelperDir "$PLUGINSDIR\h"
  ${EndIf}
  CreateDirectory "$HelperDir"
  SetOutPath "$PLUGINSDIR"
FunctionEnd
Function ${UN}DropHelper
  !if "${UN}" == ""
    ${If} $Created == "1"
      RMDir "$INSTDIR" ; only when empty: a refused or stopped run leaves no folder that it made
    ${EndIf}
  !endif
  ${If} $HelperDir != ""
    Delete "$HelperDir\helper.exe"
    RMDir "$HelperDir"
    StrCpy $HelperDir ""
    StrCpy $Helper ""
  ${EndIf}
FunctionEnd
Function ${UN}EnsureHelper
  ${If} $Helper != ""
    Return
  ${EndIf}
  Call ${UN}MakeHelperDir
  SetOutPath "$HelperDir"
  File /nonfatal "/oname=helper.exe" "${BUTLER_EXE}"
  IfFileExists "$HelperDir\helper.exe" ready
  Push "The setup could not write its working copy of butler.exe to $HelperDir (the temp folder is $TEMP). Nothing was changed."
  Call ${UN}Say
  SetErrorLevel 1603 ; ERROR_INSTALL_FAILURE
  Abort
  ready:
  SetOutPath "$PLUGINSDIR"
  StrCpy $Helper "$HelperDir\helper.exe"
FunctionEnd
!macroend
!insertmacro HelperDir ""
!insertmacro HelperDir "un."

; Is the folder one this kind of install may use? Everyone: the one folder is created here (it inherits from Program Files)
; and checked before anything is put in it. Silent: exit code 87 (only then, so a corrected folder ends with 0).
Function CheckInstDir
  ${If} $AllUsers == "1"
    ${If} $IsAdmin != "1"
      Abort
    ${EndIf}
    StrCpy $INSTDIR "$PROGRAMFILES64\Butler"
    IfFileExists "$INSTDIR\*.*" made
    StrCpy $Created "1"
    made:
    CreateDirectory "$INSTDIR"
    Call EnsureHelper
    nsExec::ExecToStack '"$Helper" path check-dir --everyone'
  ${Else}
    Call EnsureHelper
    nsExec::ExecToStack '"$Helper" path check-dir --dir "$INSTDIR"'
  ${EndIf}
  Pop $0
  Pop $1
  ; "error" is not an answer about the folder: the copy of butler.exe did not start.
  ${If} $0 == "error"
    Push "The setup could not run its check of the folder $INSTDIR: its copy of butler.exe did not start. A security program or the rights of the temp folder $TEMP may be the reason. Nothing was changed."
    Call Say
    Call DropHelper
    SetErrorLevel 1603 ; ERROR_INSTALL_FAILURE
    Abort
  ${EndIf}
  ${If} $0 != "0"
    Push "$1"
    Call Say
    Call DropHelper
    IfSilent 0 notsilent
    SetErrorLevel 87 ; ERROR_INVALID_PARAMETER
    notsilent:
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- installer

Function .onInit
  System::Call 'shell32::IsUserAnAdmin() i .r0'
  StrCpy $IsAdmin $0
  ${IfNot} ${RunningX64}
    Push "Butler needs 64-bit Windows. This computer runs 32-bit Windows, so Butler cannot be installed here."
    Call Say
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetRegView 64
  StrCpy $CustomDir "0"
  System::Call 'kernel32::GetCommandLineW() w .r1'
  ClearErrors
  ${GetOptions} $1 "/D=" $2
  ${IfNot} ${Errors}
    StrCpy $CustomDir "1"
  ${EndIf}
  Call TrimSlash
  ${If} $CustomDir == "1"
  ${AndIf} $INSTDIR == "$PROGRAMFILES64\Butler"
    Push "The folder after /D= cannot be used. Give a full path on a local drive, such as /D=C:\Tools\Butler. A drive root, a network folder and $PROGRAMFILES64\Butler (the folder for everyone) are not accepted."
    Call Say
    SetErrorLevel 87 ; ERROR_INVALID_PARAMETER
    Abort
  ${EndIf}
  StrCpy $AllUsers "1"
  StrCpy $Elevated "0"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/CURRENTUSER" $R1
  ${IfNot} ${Errors}
    StrCpy $AllUsers "0"
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/ALLUSERS" $R1
  ${IfNot} ${Errors}
    StrCpy $AllUsers "1"
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/ELEVATED" $R1
  ${IfNot} ${Errors}
    StrCpy $Elevated "1"
  ${EndIf}
  StrCpy $Force "0"
  ClearErrors
  ${GetOptions} $R0 "/FORCE" $R1
  ${IfNot} ${Errors}
    StrCpy $Force "1"
  ${EndIf}
  Call SetModeDefaults
  IfSilent 0 done
  ${If} $AllUsers == "1"
  ${AndIf} $CustomDir == "1"
    Push "For everyone on this computer Butler is always installed in $PROGRAMFILES64\Butler, so /D= cannot be used with it. Use /CURRENTUSER to choose a folder."
    Call Say
    SetErrorLevel 87 ; ERROR_INVALID_PARAMETER
    Abort
  ${EndIf}
  ${If} $AllUsers == "1"
  ${AndIf} $IsAdmin != "1"
    Push "Installing for everyone needs administrator rights. Start this setup from a terminal opened with $\"Run as administrator$\", or add /CURRENTUSER to install only for yourself."
    Call Say
    SetErrorLevel 740 ; ERROR_ELEVATION_REQUIRED
    Abort
  ${EndIf}
  Call TrimSlash
  Call CheckInstDir
  done:
FunctionEnd

Function .onGUIEnd
  Call DropHelper
FunctionEnd

Function .onInstFailed
  Call DropHelper
FunctionEnd

Function SkipDirForEveryone
  ${If} $AllUsers == "1"
    Abort
  ${EndIf}
FunctionEnd

Function SkipIfElevated
  ${If} $Elevated == "1"
    Abort
  ${EndIf}
FunctionEnd

Function WhomPage
  ${If} $Elevated == "1"
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Who is Butler for?" "Choose where Butler is installed and whose terminals can run it."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateRadioButton} 0 8u 100% 12u "For everyone on this computer (recommended)"
  Pop $RadioAll
  ${NSD_CreateLabel} 12u 22u 94% 24u "Installs in Program Files and adds Butler to the PATH of every account. Windows asks for administrator rights."
  Pop $0
  ${NSD_CreateRadioButton} 0 56u 100% 12u "Only for me"
  Pop $RadioMe
  ${NSD_CreateLabel} 12u 70u 94% 24u "Installs in your own folder and adds Butler to your PATH only. No administrator rights are needed."
  Pop $0
  ${If} $AllUsers == "1"
    ${NSD_Check} $RadioAll
  ${Else}
    ${NSD_Check} $RadioMe
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function WhomLeave
  ${NSD_GetState} $RadioAll $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $AllUsers "1"
  ${Else}
    StrCpy $AllUsers "0"
  ${EndIf}
  ${If} $AllUsers == "1"
  ${AndIf} $CustomDir == "1"
    MessageBox MB_OK|MB_ICONEXCLAMATION "For everyone on this computer Butler is always installed in $PROGRAMFILES64\Butler, so the folder from /D= cannot be used. Choose $\"Only for me$\" to use that folder."
    Abort
  ${EndIf}
  Call SetModeDefaults
  ${If} $AllUsers == "1"
  ${AndIf} $IsAdmin != "1"
    ; Start again with administrator rights. The new process skips the first pages and the choice stays.
    StrCpy $0 "/ALLUSERS /ELEVATED"
    ${If} $Force == "1"
      StrCpy $0 "/ALLUSERS /ELEVATED /FORCE"
    ${EndIf}
    StrCpy $2 "$EXEPATH"
    Call Relaunch
    ${If} $0 == "1"
      Quit
    ${EndIf}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Windows did not give administrator rights, so nothing was installed. Choose $\"Only for me$\" to install without them, or try again and answer Yes."
    Abort
  ${EndIf}
  ${If} $AllUsers == "0"
  ${AndIf} $IsAdmin == "1"
    System::Call 'advapi32::GetUserNameW(w .r2, *i ${NSIS_MAX_STRLEN} r3) i .r4'
    MessageBox MB_YESNO|MB_ICONQUESTION "This setup runs with administrator rights, so $\"Only for me$\" installs for the account $\"$2$\". If you started the setup with the password of another account, that is not the account you are signed in with. Continue?" IDYES +2
    Abort
  ${EndIf}
FunctionEnd

Function DirLeave
  Call TrimSlash
  Call CheckInstDir
FunctionEnd

Function FinishShow
  ${NSD_SetText} $mui.FinishPage.Text "$FinishText"
FunctionEnd

Section "Butler" SecMain
  SectionIn RO
  SetRegView 64
  ; Last gate: the folder, whatever the way it came here.
  Call TrimSlash
  Call CheckInstDir
  ; An older setup does not go over a newer Butler without a question (silent: exit code 1638, or /FORCE).
  ${If} $AllUsers == "1"
    ReadRegStr $1 HKLM "${UNKEY}" "DisplayVersion"
  ${Else}
    ReadRegStr $1 HKCU "${UNKEY}" "DisplayVersion"
  ${EndIf}
  ${If} $1 != ""
  ${AndIf} $Force != "1"
    ${VersionCompare} "${VERSION}" "$1" $2
    ${If} $2 == "2"
      IfSilent 0 ask
      Push "Butler $1 is installed, which is newer than this setup (${VERSION}). Use /FORCE to install the older one. Nothing was changed."
      Call Say
      Call DropHelper
      SetErrorLevel 1638 ; ERROR_PRODUCT_VERSION
      Abort
      ask:
      MessageBox MB_YESNO|MB_ICONQUESTION "Butler $1 is installed, which is newer than this setup (${VERSION}). Install the older version over it?" IDYES +3
      Call DropHelper
      Abort
    ${EndIf}
  ${EndIf}
  StrCpy $0 "$INSTDIR\butler.exe"
  Call NoLink
  StrCpy $0 "$INSTDIR\uninstall.exe"
  Call NoLink
  StrCpy $0 "$INSTDIR\Butler-THIRD-PARTY.txt"
  Call NoLink
  Call BusyCheck
  SetOutPath "$INSTDIR"
  StrCpy $0 "$INSTDIR\Butler-THIRD-PARTY.txt"
  Call Replaceable
  StrCpy $0 "$INSTDIR\butler.exe"
  Call Replaceable
  StrCpy $0 "$INSTDIR\uninstall.exe"
  Call Replaceable
  File "/oname=butler.exe" "${BUTLER_EXE}"
  File "/oname=Butler-THIRD-PARTY.txt" "${NOTICES}"
  File "/oname=LICENSE-MIT.txt" "${LICENSE_MIT}"
  File "/oname=LICENSE-APACHE.txt" "${LICENSE_APACHE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  SectionGetSize ${SecMain} $3
  ${If} $AllUsers == "1"
    WriteRegStr HKLM "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKLM "${UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegStr HKLM "${UNKEY}" "DisplayName" "Butler"
    WriteRegStr HKLM "${UNKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNKEY}" "Publisher" "${PUBLISHER}"
    WriteRegStr HKLM "${UNKEY}" "DisplayIcon" "$INSTDIR\butler.exe,0"
    WriteRegStr HKLM "${UNKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKLM "${UNKEY}" "URLInfoAbout" "${URL}"
    WriteRegDWORD HKLM "${UNKEY}" "EstimatedSize" $3
    WriteRegDWORD HKLM "${UNKEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNKEY}" "NoRepair" 1
  ${Else}
    WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegStr HKCU "${UNKEY}" "DisplayName" "Butler"
    WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNKEY}" "Publisher" "${PUBLISHER}"
    WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\butler.exe,0"
    WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNKEY}" "URLInfoAbout" "${URL}"
    WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" $3
    WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${EndIf}

  ; PATH: the private copy does it (never a file in $INSTDIR); its exit code is checked and its text is read for a warning.
  StrCpy $PathFailed "0"
  ${If} $AllUsers == "1"
    nsExec::ExecToStack '"$Helper" path add --system --dir "$INSTDIR"'
  ${Else}
    nsExec::ExecToStack '"$Helper" path add --dir "$INSTDIR"'
  ${EndIf}
  Pop $0
  Pop $5
  DetailPrint "$5"
  Call DropHelper
  StrCpy $FinishText "Butler ${VERSION} is installed.$\r$\n$\r$\nClose all terminal windows (also the ones in VS Code), open a new one and type:$\r$\n$\r$\n    butler --version"
  ${If} $0 != "0"
    StrCpy $PathFailed "1"
    SetErrorLevel 3
    StrCpy $FinishText "Butler ${VERSION} is installed, but it could not be added to PATH (code $0).$\r$\n$\r$\nAdd this folder to PATH yourself: Start menu, type $\"environment variables$\", open $\"Edit environment variables for your account$\" (or the system one), select Path, Edit, New, paste:$\r$\n$\r$\n$INSTDIR"
    Push "$FinishText"
    Call Say
  ${Else}
    ; Another butler.exe that a terminal would start first.
    ReadEnvStr $4 "PATH"
    System::Call 'kernel32::SearchPathW(w r4, w "butler.exe", p 0, i ${NSIS_MAX_STRLEN}, w .r1, p 0) i .r2'
    ${If} $2 > 0
    ${AndIf} $1 != "$INSTDIR\butler.exe"
      StrCpy $FinishText "$FinishText$\r$\n$\r$\nAnother butler.exe is found first on PATH:$\r$\n$1$\r$\nA new terminal may start that one, not this one. Remove it, or move $INSTDIR to the front of PATH."
    ${EndIf}
    ; Command Prompt cannot use a PATH of more than 8,191 characters (the names filled in): butler is installed all the same.
    ClearErrors
    ${WordFind} "$5" "Warning: PATH is" "E+1" $6
    ${IfNot} ${Errors}
      StrCpy $FinishText "$FinishText$\r$\n$\r$\nYour PATH is longer than Command Prompt (cmd.exe) can use (8,191 characters), so butler will not run in Command Prompt. PowerShell and Git Bash are not affected. Setup did not shorten PATH; remove entries you no longer need."
    ${EndIf}
    Call DropLog
  ${EndIf}
SectionEnd

; ---------------------------------------------------------------- uninstaller

Function un.onInit
  SetRegView 64
  System::Call 'shell32::IsUserAnAdmin() i .r0'
  StrCpy $IsAdmin $0
  StrCpy $AllUsers "0"
  ReadRegStr $1 HKLM "${UNKEY}" "InstallLocation"
  ${If} $1 != ""
  ${AndIf} $1 == $INSTDIR
  ${AndIf} $INSTDIR == "$PROGRAMFILES64\Butler"
    StrCpy $AllUsers "1"
  ${EndIf}
  ${If} $AllUsers == "1"
  ${AndIf} $IsAdmin != "1"
    IfSilent silent
    ; The file is judged before Windows starts it with administrator rights: a copy moved into the folder keeps its own rights.
    Call un.EnsureHelper
    nsExec::ExecToStack '"$Helper" path check-dir --everyone --file uninstall.exe'
    Pop $0
    Pop $1
    Call un.DropHelper
    ${If} $0 != "0"
      MessageBox MB_OK|MB_ICONSTOP "$1"
      Abort
    ${EndIf}
    ; Not with _?=$INSTDIR: an uninstaller that runs in its own folder cannot delete itself or the folder. Without it,
    ; Windows runs a copy from the temp folder of the account that answered the question, which is how every NSIS
    ; uninstaller works; the copy is taken from the file judged above.
    StrCpy $0 ""
    StrCpy $2 "$INSTDIR\uninstall.exe"
    Call un.Relaunch
    ${If} $0 == "1"
      Quit
    ${EndIf}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Windows did not give administrator rights, so Butler was not removed. Try again and answer Yes."
    Abort
    silent:
    SetErrorLevel 740 ; ERROR_ELEVATION_REQUIRED
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetRegView 64
  StrCpy $0 "$INSTDIR\butler.exe"
  Call un.NoLink
  StrCpy $0 "$INSTDIR\uninstall.exe"
  Call un.NoLink
  Call un.BusyCheck
  ; The PATH entry goes first, so nothing is left pointing at a folder that is gone. The uninstaller carries its own
  ; butler.exe and runs that from a private folder, so a missing or damaged butler.exe in the install folder does not
  ; matter. If the step fails, the removal goes on and the end says so.
  StrCpy $PathFailed "0"
  Call un.EnsureHelper
  ${If} $AllUsers == "1"
    nsExec::ExecToLog '"$Helper" path remove --system --dir "$INSTDIR"'
  ${Else}
    nsExec::ExecToLog '"$Helper" path remove --dir "$INSTDIR"'
  ${EndIf}
  Pop $0
  ${If} $0 != "0"
    StrCpy $PathFailed "1"
  ${EndIf}
  Call un.DropHelper
  ; Only what the installer placed. Repositories and settings are not here and stay.
  SetFileAttributes "$INSTDIR\butler.exe" NORMAL ; a read-only file must not stop the removal
  SetFileAttributes "$INSTDIR\uninstall.exe" NORMAL
  Delete "$INSTDIR\butler.exe"
  Delete "$INSTDIR\Butler-THIRD-PARTY.txt"
  Delete "$INSTDIR\LICENSE-MIT.txt"
  Delete "$INSTDIR\LICENSE-APACHE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  ${If} $AllUsers == "1"
    DeleteRegKey HKLM "${UNKEY}"
  ${Else}
    DeleteRegKey HKCU "${UNKEY}"
  ${EndIf}
  ${If} $PathFailed == "1"
    SetErrorLevel 3
    DetailPrint "Butler could not be taken out of PATH."
    Push "Butler was removed, but its folder could not be taken out of PATH.$\r$\n$\r$\nRemove $INSTDIR from PATH yourself: Start menu, type $\"environment variables$\", open the editor, select Path, Edit, and delete that line."
    Call un.Say
  ${Else}
    Call un.DropLog
  ${EndIf}
SectionEnd
