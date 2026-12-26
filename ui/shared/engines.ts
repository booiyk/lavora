export interface Engine {
  id: string
  name: string
  note: string
  /** Situsnya, untuk ikon. */
  host: string
}

export const ENGINES: Engine[] = [
  { id: 'google', name: 'Google', note: 'Hasil paling lengkap', host: 'www.google.com' },
  { id: 'duckduckgo', name: 'DuckDuckGo', note: 'Tidak membuat profil Anda', host: 'duckduckgo.com' },
  { id: 'brave', name: 'Brave Search', note: 'Indeks mandiri', host: 'search.brave.com' },
  { id: 'bing', name: 'Bing', note: 'Milik Microsoft', host: 'www.bing.com' },
  { id: 'ecosia', name: 'Ecosia', note: 'Labanya untuk menanam pohon', host: 'www.ecosia.org' }
]

/** Ditambahkan pengguna; `%s` di alamatnya diganti dengan kata pencarian. */
export interface OwnEngine {
  id: string
  name: string
  url: string
  /** Kata pendek di depan pencarian; boleh kosong. */
  key: string
}
