import type { DownloadItem } from '../shared/types.ts'
import { hostOf } from '../shared/urls.ts'
import { button, formatBytes, h } from '../lib/dom.ts'
import { call, on } from './bridge.ts'
import { frame, main } from './kerangka.ts'

frame()
const clear = h('button', { cls: 'tombol', type: 'button', onclick: () => call('downloads-clear') }, 'Bersihkan daftar')
const list = h('div')
const note = h('p', { cls: 'pudar', role: 'status' })
main.append(h('div', { cls: 'atas' }, h('h1', {}, 'Unduhan'), clear), note, list)

function status(d: DownloadItem): string {
  const from = hostOf(d.url)
  const running = d.total ? `${formatBytes(d.received)} dari ${formatBytes(d.total)}` : `${formatBytes(d.received)} diterima`
  const parts = { progress: d.paused ? `Dijeda, ${running}` : running, done: formatBytes(d.received), failed: 'Unduhan terputus', cancelled: 'Dibatalkan' }
  return from ? `${parts[d.state]}, dari ${from}` : parts[d.state]
}

function bar(d: DownloadItem): HTMLElement {
  const part = d.total ? Math.min(100, (d.received / d.total) * 100) : null
  return h('div', { cls: part === null ? 'maju' : 'maju terukur', role: 'progressbar', 'aria-label': d.name, 'aria-valuenow': part === null ? null : Math.round(part) },
    h('i', { style: part === null ? null : `width:${part}%` }))
}

async function act(id: number, action: string): Promise<void> {
  note.textContent = (await call<string | null>('download-action', { id, action })) ?? ''
}

async function load(): Promise<void> {
  const items = await call<DownloadItem[]>('downloads')
  clear.hidden = !items.length
  if (!items.length) return list.replaceChildren(h('div', { cls: 'kosong' }, 'Berkas yang Anda unduh akan muncul di sini.'))
  list.replaceChildren(...items.map((d) => {
    const busy = d.state === 'progress'
    return h('div', { cls: 'unduhan' }, h('b', {}, d.name),
      h('div', { cls: 'baris' },
        ...(d.state === 'done' ? [h('button', { cls: 'tombol', type: 'button', onclick: () => act(d.id, 'open') }, 'Buka'), button('Tampilkan di folder', 'folder', () => act(d.id, 'reveal')), button('Buka terminal di folder ini', 'konsol', () => act(d.id, 'terminal')),
          h('button', { cls: 'tombol', type: 'button', onclick: () => act(d.id, 'move') }, 'Pindahkan…')] : []),
        ...(d.state === 'failed' || d.state === 'cancelled' ? [h('button', { cls: 'tombol', type: 'button', onclick: () => act(d.id, 'retry') }, 'Unduh lagi')] : []),
        ...(busy && d.canPause ? [button(d.paused ? 'Lanjutkan' : 'Jeda', d.paused ? 'play' : 'pause', () => act(d.id, d.paused ? 'resume' : 'pause'))] : []),
        ...(busy && d.canCancel ? [h('button', { cls: 'tombol', type: 'button', onclick: () => act(d.id, 'cancel') }, 'Batalkan')] : []),
        busy ? null : button('Hapus dari daftar', 'close', () => act(d.id, 'remove'))),
      h('small', {}, status(d)), busy ? bar(d) : null)
  }))
}
on((e) => { if (e === 'refresh') void load() })
void load()
