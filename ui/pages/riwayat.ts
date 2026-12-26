import type { HistoryVisit } from '../shared/types.ts'
import { prettyUrl } from '../shared/urls.ts'
import { button, h, siteIcon } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { call, on } from './bridge.ts'
import { debounce, frame, longDate, main } from './kerangka.ts'

frame()
const input = h('input', { cls: 'kolom', type: 'search', placeholder: 'Cari judul atau alamat', 'aria-label': 'Cari di riwayat' })
const list = h('div')
const more = h('button', { cls: 'tombol', type: 'button', hidden: true, onclick: () => load(false) }, 'Muat yang lebih lama')
main.append(
  h('div', { cls: 'atas' }, h('h1', {}, 'Riwayat'), h('a', { cls: 'tombol', href: 'lavora://pengaturan/#data' }, 'Hapus data…')),
  h('div', { cls: 'cari-daftar' }, icon('search', 18), input), list, more)

let last: [at: number, id: number] | null = null
let day = ''
let turn = 0

function heading(at: number): string {
  const d = new Date(at)
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 86_400_000)
  return days === 0 ? `Hari ini, ${longDate(d)}` : days === 1 ? `Kemarin, ${longDate(d)}` : longDate(d)
}

async function load(fresh: boolean): Promise<void> {
  const mine = ++turn
  const rows = await call<HistoryVisit[]>('history', { query: input.value, before: fresh ? null : last })
  if (mine !== turn) return
  if (fresh) { list.replaceChildren(); day = '' }
  for (const v of rows) {
    const title = heading(v.at)
    if (title !== day) list.append(h('h3', {}, (day = title)))
    const row = h('div', { cls: 'lajur' },
      h('time', {}, new Date(v.at).toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' })), siteIcon(v.url),
      h('a', { href: v.url, title: v.url }, h('b', {}, v.title || prettyUrl(v.url)), h('small', {}, prettyUrl(v.url))),
      button('Hapus dari riwayat', 'close', async () => { await call('history-delete', [v.id]); row.remove() }))
    list.append(row)
  }
  const end = rows.at(-1)
  if (end) last = [end.at, end.id]
  more.hidden = rows.length < 100
  if (!list.children.length) list.append(h('div', { cls: 'kosong' }, input.value ? 'Tidak ada halaman yang cocok.' : 'Halaman yang Anda buka akan muncul di sini.'))
}

input.addEventListener('input', debounce(() => void load(true)))
on((e) => { if (e === 'refresh' && scrollY < 40) void load(true) })
void load(true).then(() => input.focus())
