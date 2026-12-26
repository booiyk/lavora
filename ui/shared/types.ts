import type { OwnEngine } from './engines.ts'
import type { InternalPage } from './urls.ts'

// Semua bentuk di sini dibuat di Rust: settings.rs, inti.rs, db.rs, dan updater.rs.

export interface Settings {
  onboarded: boolean
  /** Id bawaan atau id dari `engines`. */
  engine: string
  engines: OwnEngine[]
  theme: 'system' | 'light' | 'dark'
  /** 'ikuti-jam' atau id foto. */
  scene: string
  startup: 'start' | 'restore'
  autoUpdate: boolean
  /** Situs yang disembunyikan dari halaman tab baru. */
  hiddenSites: string[]
  sideWidth: number
  bookmarksOpen: boolean
  openFolders: string[]
  /** mati berarti tab tidak pernah ditidurkan. */
  memory: 'otomatis' | 'hemat' | 'mati'
  awakeSites: string[]
  blockAds: boolean
  allowedSites: string[]
  /** Hanya Windows. */
  warnUnsafe: boolean
  passwords: boolean
  neverSave: string[]
  /** Kosong berarti folder unduhan sistem. */
  downloadDir: string
  compact: boolean
  httpsOnly: boolean
  spellcheck: boolean
  /** Pintasan yang diganti pengguna. */
  keys: Record<string, string>
  translateTo: string
  terminalShell: string
  terminalSize: number
  /** Kosong berarti font bawaan. */
  terminalFont: string
  /** Id dari konsol.ts; 'lavora' mengikuti tema. */
  terminalColors: string
}

/** Dua tab yang tampil berdampingan. */
export interface Pair {
  left: number
  right: number
  /** Bagian lebar untuk halaman kiri. */
  ratio: number
}

/** Halaman gagal dimuat atau berhenti; bilah sisi melebar untuk menampilkannya. */
export interface TabProblem {
  kind: 'load' | 'crash'
  cause: 'putus' | 'nama' | 'tolak' | 'lambat' | 'sertifikat' | 'henti' | 'lain'
  detail: string
  url: string
  /** https dipilihkan Lavora, jadi http layak ditawarkan. */
  canTryHttp: boolean
  /** Alamat di jaringan sendiri dengan sertifikat buatan sendiri, jadi pengguna boleh tetap membukanya. */
  canTrust: boolean
}

export interface TabState {
  id: number
  title: string
  url: string
  icon: string | null
  loading: boolean
  audible: boolean
  muted: boolean
  pinned: boolean
  page: InternalPage | null
  problem: TabProblem | null
  /** Tidur: dimuat lagi saat dibuka, dan sampai saat itu tidak memakai memori. */
  asleep: boolean
  group: string
}

export interface Bookmark {
  id: number
  url: string
  title: string
  folder: string
}

export interface DownloadItem {
  id: number
  url: string
  path: string
  name: string
  received: number
  state: 'progress' | 'done' | 'failed' | 'cancelled'
  started: number
  /** Hanya ada selama berjalan; total 0 berarti ukurannya tidak diketahui. */
  total?: number
  paused?: boolean
  canPause?: boolean
  canCancel?: boolean
}

export interface Permission {
  kind: number
  origin: string
  allowed: boolean
}

export interface SavedPassword {
  id: number
  origin: string
  user: string
}

/** Pertanyaan untuk tab yang sedang dilihat. */
export type Question =
  | { id: number; kind: 'izin'; host: string; kinds: number[] }
  | { id: number; kind: 'sandi'; host: string; user: string; update: boolean }

export interface ImportSource {
  id: string
  browser: string
  /** Kosong bila peramban itu hanya punya satu profil. */
  profile: string
}

export interface ShortcutInfo {
  cmd: string
  label: string
  accel: string
  /** Sudah diganti dari bawaannya. */
  own: boolean
}

export interface Profiles {
  all: { id: string; name: string }[]
  here: string
  /** Profil terpisah membutuhkan macOS 14. */
  supported: boolean
}

export interface HistoryVisit {
  id: number
  url: string
  title: string
  at: number
}

export type UpdateState =
  | { status: 'off'; reason: string }
  | { status: 'idle'; checkedAt: number | null }
  | { status: 'checking' }
  | { status: 'downloading'; version: string; percent: number }
  | { status: 'ready'; version: string }
  | { status: 'error'; message: string }

export type Platform = 'macos' | 'windows' | 'linux'

export interface WindowState {
  tabs: TabState[]
  active: number
  canBack: boolean
  canForward: boolean
  /** unverified: terbuka atas izin pengguna, dengan sertifikat buatan sendiri. */
  security: 'secure' | 'unverified' | 'insecure' | 'internal' | 'error'
  bookmarked: boolean
  zoom: number
  private: boolean
  platform: Platform
  canMute: boolean
  fullscreen: boolean
  /** Kelompok tab yang dilipat. */
  folded: string[]
  /** Lebar bilah sisi yang sedang berlaku. */
  side: number
  pair: Pair | null
  /** Kosong untuk profil utama. */
  profile: string
  blockable: boolean
  settings: Settings
  bookmarks: Bookmark[]
  /** Jumlah unduhan yang sedang berjalan. */
  downloads: number
  update: UpdateState
  /** Lebar seluruh jendela, supaya foto di bilah sisi menyambung dengan halaman tab baru. */
  width: number
}

export interface PageBoot {
  settings: Settings
  private: boolean
  platform: Platform
  /** Kata sandi disimpan Lavora sendiri; di Windows oleh WebView2. */
  ownPasswords: boolean
  arch: string
  version: string
  /** Versi WebKit atau WebView2 yang sedang dipakai. */
  engine: string
  repo: string
  /** Formulir masalah di GitHub; kosong bila versi ini dibuat tanpa alamat rilis. */
  report: string | null
  /** Sisa jendela di kiri dan kanan halaman ini. */
  around: [number, number]
  profile: string
  update: UpdateState
}
