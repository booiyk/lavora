export type SuggestKind = 'search' | 'url' | 'tab' | 'bookmark' | 'history' | 'closed'

/** Disusun oleh src-tauri/src/suggest.rs. */
export interface Suggestion {
  kind: SuggestKind
  title: string
  url: string
  /** Tab terbuka atau tab yang baru ditutup. */
  id?: number | null
  /** Nama mesin pencari, hanya untuk baris pencarian. */
  engine?: string
}

export interface SuggestReply {
  rows: Suggestion[]
  complete: string | null
}
