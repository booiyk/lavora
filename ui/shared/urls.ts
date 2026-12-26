export const INTERNAL_PAGES = {
  'tab-baru': 'Tab baru',
  'selamat-datang': 'Selamat datang',
  riwayat: 'Riwayat',
  penanda: 'Penanda',
  unduhan: 'Unduhan',
  terminal: 'Terminal',
  pengaturan: 'Pengaturan',
  privasi: 'Privasi',
  tentang: 'Tentang Lavora'
} as const

export type InternalPage = keyof typeof INTERNAL_PAGES

export function internalPage(url: string): InternalPage | null {
  if (!url.startsWith('lavora://')) return null
  try {
    const host = new URL(url).hostname
    return Object.hasOwn(INTERNAL_PAGES, host) ? (host as InternalPage) : null
  } catch {
    return null
  }
}

export function hostOf(url: string): string {
  try {
    return new URL(url).hostname
  } catch {
    return ''
  }
}

/** Bentuk ringkas untuk daftar: tanpa skema, www, dan garis miring penutup. */
export function prettyUrl(url: string): string {
  return url.replace(/^https?:\/\/(www\.)?/i, '').replace(/\/$/, '')
}

/** Halaman web biasa: boleh masuk riwayat, penanda, dan sesi tersimpan. */
export function isWeb(url: string): boolean {
  return /^https?:\/\//i.test(url)
}
