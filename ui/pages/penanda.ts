import type { Bookmark } from '../shared/types.ts'
import { prettyUrl } from '../shared/urls.ts'
import { button, h, siteIcon } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { Drag } from '../lib/seret.ts'
import { call, on } from './bridge.ts'
import { importer } from './impor.ts'
import { debounce, frame, main } from './kerangka.ts'

frame()
const input = h('input', { cls: 'kolom', type: 'search', placeholder: 'Cari nama, alamat, atau folder', 'aria-label': 'Cari penanda' })
const note = h('p', { cls: 'pudar', role: 'status', hidden: true })
const list = h('div')
let items: Bookmark[] = []
let editing: number | null = null
const drag = new Drag<Bookmark>(() => draw())

const importBox = h('div', { hidden: true }, importer())
function openImport(): void {
  importBox.hidden = false
  importBox.querySelector('select')!.focus()
}

main.append(
  h('div', { cls: 'atas' }, h('h1', {}, 'Penanda'),
    h('button', { cls: 'tombol', type: 'button', onclick: () => { if (importBox.hidden) openImport(); else importBox.hidden = true } }, 'Impor…'),
    h('button', { cls: 'tombol', type: 'button', onclick: async () => { if (await call('bookmark-export')) { note.hidden = false; note.textContent = 'Penanda diekspor.' } } }, 'Ekspor…'),
    h('button', { cls: 'tombol utama', type: 'button', onclick: () => { editing = 0; draw() } }, 'Tambah')),
  importBox, h('div', { cls: 'cari-daftar' }, icon('search', 18), input), note, list)

function editor(b: Bookmark): HTMLElement {
  const title = h('input', { cls: 'kolom', value: b.title, placeholder: 'Nama', 'aria-label': 'Nama' })
  const url = h('input', { cls: 'kolom', value: b.url, type: 'url', required: true, placeholder: 'https://', 'aria-label': 'Alamat' })
  const folder = h('input', { cls: 'kolom', value: b.folder, placeholder: 'Folder', 'aria-label': 'Folder', list: 'semua-folder' })
  const form = h('form', { cls: 'sunting' }, title, url, folder, h('button', { cls: 'tombol utama', type: 'submit' }, 'Simpan'),
    h('button', { cls: 'tombol', type: 'button', onclick: () => { editing = null; draw() } }, 'Batal'))
  form.addEventListener('submit', (e) => {
    e.preventDefault()
    if (!/^https?:\/\//i.test(url.value)) { url.setCustomValidity('Alamat harus diawali http:// atau https://'); url.reportValidity(); return }
    editing = null
    void call('bookmark-save', { id: b.id, title: title.value, url: url.value, folder: folder.value })
  })
  url.addEventListener('input', () => url.setCustomValidity(''))
  setTimeout(() => (b.id ? title : url).focus())
  return form
}

function row(b: Bookmark): HTMLElement {
  if (editing === b.id) return editor(b)
  const el = h('div', { cls: 'lajur' }, siteIcon(b.url),
    h('a', { href: b.url, title: b.url, draggable: 'false' }, h('b', {}, b.title), h('small', {}, prettyUrl(b.url))),
    button('Ubah', 'pencil', () => { editing = b.id; draw() }), button('Hapus', 'trash', () => call('bookmark-delete', b.id)))
  if (!input.value) drag.source(el, () => b)
  drag.target(el, {
    accepts: () => !input.value,
    drop: (moved, after) => {
      const list = items.filter((x) => x.folder === b.folder)
      const before = after ? list[list.findIndex((x) => x.id === b.id) + 1]?.id ?? null : b.id
      void call('bookmark-move', { id: moved.id, folder: b.folder, before })
    }
  })
  return el
}

function draw(): void {
  const words = input.value.toLowerCase().split(/\s+/).filter(Boolean)
  const found = items.filter((b) => words.every((w) => `${b.title} ${b.url} ${b.folder}`.toLowerCase().includes(w)))
  const folders = [...new Set(items.map((b) => b.folder).filter(Boolean))]
  const out: Node[] = [h('datalist', { id: 'semua-folder' }, ...folders.map((f) => h('option', { value: f })))]
  if (editing === 0) out.push(editor({ id: 0, url: '', title: '', folder: '' }))
  out.push(...found.filter((b) => !b.folder).map(row))
  for (const f of folders) {
    const inside = found.filter((b) => b.folder === f)
    if (inside.length) out.push(h('h3', {}, f), ...inside.map(row))
  }
  if (!found.length && editing !== 0) out.push(h('div', { cls: 'kosong' }, words.length ? 'Tidak ada penanda yang cocok.' : 'Tandai halaman lewat ikon bintang di kolom alamat, atau impor penanda dari peramban lama Anda.'))
  list.replaceChildren(...out)
}

async function load(): Promise<void> {
  items = await call<Bookmark[]>('bookmarks')
  if (editing === null && !drag.item) draw()
}
input.addEventListener('input', debounce(draw, 60))
on((e) => { if (e === 'refresh') void load() })
void load().then(() => { if (location.hash === '#impor') openImport() })
on((e, at) => { if (e === 'lompat' && at === 'impor') openImport() })
