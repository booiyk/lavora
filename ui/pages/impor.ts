import type { ImportSource } from '../shared/types.ts'
import { h } from '../lib/dom.ts'
import { call } from './bridge.ts'

const count = (n: number, what: string): string => `${n.toLocaleString('id-ID')} ${what}`

/** Pilih peramban lama, lalu impor. Dipakai di layar awal, Penanda, dan Pengaturan. */
export function importer(): HTMLElement {
  const from = h('select', { id: 'impor-dari', 'aria-label': 'Impor dari' })
  const note = h('span', { cls: 'catatan', role: 'status' })
  const go = h('button', { cls: 'tombol', type: 'button', id: 'impor-mulai' }, 'Impor')
  go.addEventListener('click', async () => {
    go.disabled = true
    note.textContent = 'Mengimpor…'
    note.textContent = from.value ? await fromBrowser(from.value) : await fromFile()
    go.disabled = false
  })
  void call<ImportSource[]>('import-sources').then((all) =>
    from.replaceChildren(...all.map((s) => h('option', { value: s.id }, s.profile ? `${s.browser} (${s.profile})` : s.browser)), h('option', { value: '' }, 'Berkas HTML…')))
  return h('div', { cls: 'impor' }, h('div', {}, from, go, note),
    h('small', {}, 'Penanda dan riwayat 90 hari terakhir. Kata sandi tidak ikut.'))
}

async function fromBrowser(id: string): Promise<string> {
  const r = await call<{ error?: string; bookmarks: number; visits: number }>('import-from', id)
  if (r.error) return r.error
  if (!r.bookmarks && !r.visits) return 'Tidak ada yang baru untuk diimpor.'
  return `${count(r.bookmarks, 'penanda')} dan ${count(r.visits, 'kunjungan')} diimpor.`
}

async function fromFile(): Promise<string> {
  const r = await call<{ found: number; added: number } | null>('bookmark-import')
  if (!r) return ''
  if (!r.found) return 'Berkas itu tidak berisi penanda. Pilih berkas HTML hasil ekspor dari peramban lama Anda.'
  return r.added === r.found ? `${count(r.added, 'penanda')} diimpor.` : `${count(r.added, 'penanda')} diimpor, ${r.found - r.added} sudah ada sebelumnya.`
}
