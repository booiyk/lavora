import { INTERNAL_PAGES, internalPage, type InternalPage } from '../shared/urls.ts'
import { h } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'

const NAV: [InternalPage, string][] = [
  ['riwayat', 'clock'], ['penanda', 'bookmark'], ['unduhan', 'download'], ['pengaturan', 'gear'], ['privasi', 'shield'], ['tentang', 'info']
]

export const main = h('main')

export function frame(): void {
  const here = internalPage(`lavora:/${location.pathname}/`)
  document.body.append(h('nav', { cls: 'samping', 'aria-label': 'Halaman Lavora' }, ...NAV.map(([page, symbol]) =>
    h('a', { href: `lavora://${page}/`, title: INTERNAL_PAGES[page], 'aria-current': page === here ? 'page' : null }, icon(symbol, 20, page === here), INTERNAL_PAGES[page]))), main)
}

export const longDate = (d: Date): string => d.toLocaleDateString('id-ID', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
export const isoDate = (s: string): string => new Date(s + 'T00:00:00').toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: 'numeric' })

/** Tunda pencarian sesaat supaya tidak ada kueri untuk tiap huruf. */
export function debounce(run: () => void, ms = 120): () => void {
  let t = 0
  return () => { clearTimeout(t); t = window.setTimeout(run, ms) }
}
