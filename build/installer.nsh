; The installer already registers the Markdown file type. Explorer handles
; naming, collision resolution and inline rename for an empty .md document.
!define INKDOWN_MD_NEW "Software\Classes\.md\ShellNew"

!macro customInstall
  Push $0
  Push $1
  Push $2
  StrCpy $0 0
  inkdown_md_check:
    ClearErrors
    EnumRegKey $1 HKCR ".md" $0
    IfErrors inkdown_md_add
    StrCmp $1 "" inkdown_md_add
    ; Preserve shared registrations and templates scoped to another ProgID.
    StrCmp $1 "ShellNew" inkdown_md_done
    ClearErrors
    EnumRegValue $2 HKCR ".md\$1\ShellNew" 0
    IfErrors +2
    Goto inkdown_md_done
    IntOp $0 $0 + 1
    Goto inkdown_md_check

  inkdown_md_add:
    ClearErrors
    WriteRegStr SHCTX "${INKDOWN_MD_NEW}" "NullFile" ""
    IfErrors inkdown_md_done
    WriteRegDWORD SHCTX "${INKDOWN_MD_NEW}" "InkdownCreated" 1
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  inkdown_md_done:
  Pop $2
  Pop $1
  Pop $0
  ClearErrors
!macroend

!macro customUnInstall
  Push $0
  ReadRegDWORD $0 SHCTX "${INKDOWN_MD_NEW}" "InkdownCreated"
  StrCmp $0 1 0 inkdown_md_uninstall_done
  ReadRegStr $0 SHCTX "${INKDOWN_MD_NEW}" "NullFile"
  StrCmp $0 "" 0 +2
  DeleteRegValue SHCTX "${INKDOWN_MD_NEW}" "NullFile"
  DeleteRegValue SHCTX "${INKDOWN_MD_NEW}" "InkdownCreated"
  DeleteRegKey /ifempty SHCTX "${INKDOWN_MD_NEW}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  inkdown_md_uninstall_done:
  Pop $0
  ClearErrors
!macroend
