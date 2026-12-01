export interface RecoveryDraft {
  filePath: string | null
  title: string
  content: string
  savedContent: string
}

export interface RecoveryRecord {
  id: string
  draft: RecoveryDraft
}

export interface RecoveryChange {
  id: string
  draft: RecoveryDraft | null
}

export interface RecoveryList {
  records: RecoveryRecord[]
  unreadable: boolean
  legacyImported: boolean
}
