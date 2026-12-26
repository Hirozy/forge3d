Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
AllowSkipFiles off
!include MUI2.nsh
!include LogicLib.nsh

; Keep the per-user uninstall registration and reuse an existing install path.
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Forge3D"
Name "Forge3D"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Forge3D"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

!define MUI_ICON "${__FILEDIR__}\..\crates\desktop\icons\icon.ico"
!define MUI_UNICON "${MUI_ICON}"
!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "${UNINSTALL_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"
!define MUI_LANGDLL_ALWAYSSHOW
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
LangString Occupied ${LANG_ENGLISH} "This folder contains an unrelated executable. Choose a different folder."
LangString Occupied ${LANG_SIMPCHINESE} "该目录已有其他程序的文件，请选择其他目录。"
LangString InUse ${LANG_ENGLISH} "Close Forge3D and any running Forge3D MCP sessions, then retry."
LangString InUse ${LANG_SIMPCHINESE} "请关闭 Forge3D 及其 MCP 会话后重试。"

Function .onInit
    !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Section "Forge3D"
    ; Only replace executables at a registered upgrade destination.
    ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    ${OrIf} ${FileExists} "$INSTDIR\forge3d.exe"
        ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "UninstallString"
        ${If} $0 != '"$INSTDIR\uninstall.exe"'
            MessageBox MB_OK|MB_ICONSTOP "$(Occupied)" /SD IDOK
            Abort
        ${EndIf}
    ${EndIf}
    SetOutPath "$INSTDIR"
    File "${EXE}"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Forge3D.lnk" "$INSTDIR\forge3d.exe"

    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Forge3D"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\forge3d.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Function un.onInit
    !insertmacro MUI_UNGETLANGUAGE
    ; A copied or outdated uninstaller must not affect a different installation.
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    StrCmp $0 $INSTDIR +2
    Abort
FunctionEnd

Section "Uninstall"
    Delete "$INSTDIR\forge3d.exe"
    ${If} ${FileExists} "$INSTDIR\forge3d.exe"
        MessageBox MB_OK|MB_ICONSTOP "$(InUse)" /SD IDOK
        Abort
    ${EndIf}
    Delete "$SMPROGRAMS\Forge3D.lnk"
    Delete "$INSTDIR\uninstall.exe"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    ; Never remove the library or recursively delete an installation directory.
    RMDir "$INSTDIR"
SectionEnd
