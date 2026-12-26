import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon, type ISearchOptions } from '@xterm/addon-search'
import { SerializeAddon } from '@xterm/addon-serialize'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { Terminal } from '@xterm/xterm'
import { fontStack, palette, type Palette } from '../shared/konsol.ts'
import type { PageBoot } from '../shared/types.ts'
import { isWeb } from '../shared/urls.ts'
import { button, h, isMac } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { shellCall } from '../lib/jembatan.ts'
import { call, on } from './bridge.ts'

// Shell-nya hidup di Rust. Halaman ini hanya layarnya: satu layar untuk semua terminal di jendela ini, dan saat
// tidak dilihat ia berhenti membaca, jadi terminal di latar tidak memakan tenaga.

const systemDark = matchMedia('(prefers-color-scheme: dark)')
let colors = 'lavora'
let mode = document.documentElement.dataset['tema']
const look = (): Palette => palette(colors, mode === 'dark' || (mode !== 'light' && systemDark.matches))

const openLink = (url: string): void => { if (isWeb(url)) void call('open', { url }) }
const term = new Terminal({
  allowProposedApi: true, fontFamily: fontStack(''), fontSize: 13, lineHeight: 1.2, scrollback: 5000,
  cursorBlink: true, minimumContrastRatio: 4.5, theme: look().theme, linkHandler: { activate: (_, url) => openLink(url) }
})
const fit = new FitAddon()
const shots = new SerializeAddon()
const search = new SearchAddon({ highlightLimit: 1000 })
term.loadAddon(fit)
term.loadAddon(shots)
term.loadAddon(search)
term.loadAddon(new WebLinksAddon((_, url) => openLink(url)))

// Kerangka

const title = h('h1', {}, 'Terminal')
const outsideText = h('span', {}, 'Buka juga di Terminal')
const outside = h('button', { cls: 'aksi', type: 'button', id: 'luar', 'aria-pressed': 'false', onclick: () => void toggleOutside() }, icon('external', 18), outsideText)
const menu = h('div', { id: 'shell', role: 'menu', hidden: true })
const more = button('Pilih shell', 'down', () => showMenu(!!menu.hidden), 'aksi', 16)
more.setAttribute('aria-haspopup', 'menu')
const screen = h('div', { id: 'layar' })
const note = h('span', {})
const again = h('button', { cls: 'tombol', type: 'button', onclick: () => restart() }, 'Mulai lagi')
const news = h('div', { id: 'kabar', role: 'status', hidden: true }, note, again)
const field = h('input', { type: 'text', placeholder: 'Cari di terminal', 'aria-label': 'Cari di terminal', spellcheck: 'false', autocomplete: 'off' })
const found = h('output')
const finder = h('div', { id: 'cari', role: 'search', hidden: true }, field, found,
  button('Sebelumnya', 'up', () => seek(true), 'ikon', 16), button('Berikutnya', 'down', () => seek(false), 'ikon', 16), button('Tutup pencarian', 'close', () => closeFind(), 'ikon', 16))
document.body.append(
  h('header', {}, icon('konsol', 20), title,
    h('button', { cls: 'aksi', type: 'button', id: 'baru', onclick: () => open('') }, icon('plus', 16), h('span', {}, 'Terminal baru')),
    h('div', { cls: 'pilihan' }, more, menu), button(`Cari di terminal (${isMac ? '⌘F' : 'Ctrl+Shift+F'})`, 'search', () => openFind(), 'aksi', 16), outside),
  finder, screen, news)
term.open(screen)

const open = (shell: string): void => { showMenu(false); void shellCall('new', 0, shell) }
function showMenu(yes: boolean): void {
  menu.hidden = !yes
  more.setAttribute('aria-expanded', String(yes))
  if (!yes) return
  void shellCall<{ id: string; name: string }[]>('shells', 0).then((all) => {
    menu.replaceChildren(...all.map((x) => h('button', { type: 'button', role: 'menuitem', onclick: () => open(x.id) }, icon('konsol', 18), x.name)),
      h('hr'), h('button', { type: 'button', role: 'menuitem', onclick: () => { showMenu(false); void shellCall('new-in', 0) } }, icon('folder', 18), 'Buka di folder…'))
    menu.querySelector('button')?.focus()
  })
}
addEventListener('mousedown', (e) => { if (!more.parentElement!.contains(e.target as Node)) showMenu(false) })
menu.addEventListener('keydown', (e) => {
  const all = [...menu.querySelectorAll('button')]
  const i = all.indexOf(document.activeElement as HTMLButtonElement)
  if (e.key === 'Escape') { showMenu(false); term.focus() }
  else if (e.key === 'ArrowDown') all[(i + 1) % all.length]?.focus()
  else if (e.key === 'ArrowUp') all.at(i - 1)?.focus()
  else return
  e.preventDefault()
})

// Pencarian. Yang terbaru ada di bawah, jadi pencarian berjalan dari bawah ke atas.

const marks = (): ISearchOptions => ({ decorations: { matchBackground: look().dark ? '#6b5716' : '#f6e3a1', matchOverviewRuler: '#e9c24a', activeMatchColorOverviewRuler: '#c98a12' } })
/** Hasil yang aktif adalah teks tersorot, jadi selama mencari warna sorotannya dibuat paling mencolok. */
function paint(): void {
  const { theme } = look()
  term.options.theme = finder.hidden ? theme : { ...theme, selectionBackground: '#f0a51e', selectionInactiveBackground: '#f0a51e', selectionForeground: '#1c1600' }
}
function seek(up: boolean): void {
  if (!field.value) { search.clearDecorations(); term.clearSelection(); found.textContent = ''; return }
  const any = up ? search.findPrevious(field.value, marks()) : search.findNext(field.value, marks())
  if (!any) found.textContent = 'Tidak ada'
}
search.onDidChangeResults(({ resultIndex: i, resultCount: n }) => {
  if (!finder.hidden && field.value) found.textContent = !n ? 'Tidak ada' : n >= 1000 ? 'Lebih dari 1000' : i < 0 ? String(n) : `${i + 1} dari ${n}`
})
function openFind(): void {
  showMenu(false)
  const picked = term.getSelection()
  if (finder.hidden && picked && !picked.includes('\n')) field.value = picked
  finder.hidden = false
  paint()
  field.focus()
  field.select()
  if (field.value) seek(true)
}
function closeFind(): void {
  if (finder.hidden) return
  finder.hidden = true
  paint()
  search.clearDecorations()
  term.clearSelection()
  term.focus()
}
field.addEventListener('input', () => { term.clearSelection(); seek(true) })
finder.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') closeFind()
  else if (e.key === 'Enter' && e.target === field) seek(!e.shiftKey)
  else return
  e.preventDefault()
})

// Sesi yang sedang tampil

let id = 0
let run = 0
/** Letak bacaan di keluaran sesi; null berarti minta dari awal beserta potretnya. */
let from: number | null = null
let rev = 0
let size = 13
let linked = false
let ended = false
let replaying = false
let writing: Promise<void> = Promise.resolve()

const ask = <T = unknown>(name: string, data: unknown = null): Promise<T> => shellCall<T>(name, id, data)
const cells = (): { cols: number; rows: number } => ({ cols: term.cols, rows: term.rows })

/** Sesuaikan layar dengan halaman, atau dengan jendela Terminal di luar bila ia tersambung. */
function arrange(cols?: number, rows?: number): void {
  if (!id || document.hidden) return
  document.body.classList.toggle('luar', linked)
  if (term.options.fontSize !== size) term.options.fontSize = size
  const room = fit.proposeDimensions()
  if (!room || !Number.isFinite(room.cols) || !Number.isFinite(room.rows)) return
  if (linked) {
    if (cols && rows) term.resize(cols, rows)
    // Huruf diperkecil seperlunya supaya seluruh layar terlihat.
    const part = Math.min(room.cols / term.cols, room.rows / term.rows)
    if (part < 1) term.options.fontSize = Math.max(7, Math.floor(size * part * 2) / 2)
    return
  }
  if (room.cols !== term.cols || room.rows !== term.rows) term.resize(room.cols, room.rows)
  void ask('size', cells())
}

const write = (data: Uint8Array | string): Promise<void> => (writing = new Promise((ok) => term.write(data, ok)))

async function follow(): Promise<void> {
  const mine = ++run
  while (mine === run) {
    let buf: ArrayBuffer
    try { buf = await ask<ArrayBuffer>('read', { from, rev }) } catch { return }
    if (mine !== run) return
    const v = new DataView(buf)
    const flags = v.getUint32(24, true)
    const reset = (flags & 1) !== 0
    const wasLinked = linked
    linked = (flags & 2) !== 0
    if (reset) {
      // Pertanyaan lama dari program di dalam terminal ikut terputar ulang; jawabannya tidak boleh dikirim lagi.
      replaying = true
      term.reset()
      term.resize(v.getUint16(20, true), v.getUint16(22, true))
    }
    const next = v.getFloat64(0, true)
    await write(new Uint8Array(buf, 32)).then(() => { from = next })
    replaying = false
    rev = v.getFloat64(8, true)
    if (mine !== run) return
    const cols = v.getUint16(16, true)
    const rows = v.getUint16(18, true)
    if (reset || linked !== wasLinked || (linked && (cols !== term.cols || rows !== term.rows))) arrange(cols, rows)
    if (reset || linked !== wasLinked) drawLink()
    const over = (flags & 4) !== 0
    if (over !== ended || reset) {
      ended = over
      // Kode 0 menutup tabnya sendiri.
      say(ended && v.getInt32(28, true) ? 'Shell berhenti dengan kode ' + v.getInt32(28, true) + '.' : '', true)
    }
  }
}

/** Simpan isi layar di Rust, supaya bisa ditampilkan lagi setelah halaman ini ditutup. */
async function keep(): Promise<void> {
  run++
  await writing
  if (id && from !== null) await ask('keep', { at: from, text: shots.serialize(), ...cells() }).catch(() => {})
}

async function show(): Promise<void> {
  const now = await shellCall<{ id: number; begun: boolean; shell: string | null }>('here', 0)
  if (!now.id || now.id === id) return
  await keep()
  closeFind()
  id = now.id
  from = now.begun ? null : 0
  rev = 0
  linked = ended = false
  title.textContent = now.shell ?? 'Terminal'
  say('')
  drawLink()
  if (!now.begun) {
    term.reset()
    await ready
    arrange()
  }
  void follow()
  term.focus()
}

function say(text: string, retry = false): void {
  note.textContent = text
  again.hidden = !retry
  if (news.hidden === !text) return
  news.hidden = !text
  arrange()
}
function restart(): void {
  if (!ended) return
  say('')
  void ask('restart')
  term.focus()
}

function drawLink(): void {
  outside.setAttribute('aria-pressed', String(linked))
  outsideText.textContent = linked ? 'Putuskan dari Terminal' : 'Buka juga di Terminal'
  outside.title = linked ? 'Sesi ini juga tampil di jendela Terminal komputer Anda' : 'Tampilkan sesi ini di jendela Terminal komputer Anda, bersamaan dengan di sini'
}
async function toggleOutside(): Promise<void> {
  if (linked) return void ask('inside')
  outside.disabled = true
  // Potret terbaru membuat jendela luar mulai dengan layar yang sama persis.
  await keep()
  void follow()
  const error = await ask<string | null>('outside')
  outside.disabled = false
  if (error) say(error)
}

// Ketikan. Kiriman berikutnya menunggu yang sebelumnya supaya urutannya tidak tertukar, dan tiap potongan mengingat
// sesinya supaya tidak masuk ke shell lain saat pengguna pindah tab.
const typed: { to: number; data: string }[] = []
let sending = false
async function send(): Promise<void> {
  if (sending) return
  sending = true
  for (let next; (next = typed.shift());) await shellCall('write', next.to, next.data).catch(() => {})
  sending = false
}
function type(data: string): void {
  const last = typed.at(-1)
  if (last?.to === id) last.data += data
  else typed.push({ to: id, data })
  void send()
}
term.onData((data) => {
  if (replaying) return
  if (ended) { if (data === '\r') restart(); return }
  type(data)
})
term.onBinary((data) => { if (!replaying) type(data) })

const copy = (): void => { document.execCommand('copy'); term.clearSelection() }
term.attachCustomKeyEventHandler((e) => {
  if (e.type !== 'keydown') return true
  const key = e.key.toLowerCase()
  if (isMac) {
    if (!e.metaKey) return true
    if (key === 'k') { term.clear(); e.preventDefault() }
    return false
  }
  if (!e.ctrlKey || e.altKey) return true
  // Ctrl+C menyalin bila ada yang disorot; selain itu ia menghentikan program seperti biasa.
  if (key === 'c' && (e.shiftKey || term.hasSelection())) { copy(); e.preventDefault(); return false }
  // Dibiarkan ke peramban, yang lalu mengirim peristiwa tempel ke xterm.
  return key !== 'v'
})

const setUp = ({ settings: s, private: secret }: PageBoot): void => {
  mode = secret ? 'dark' : s.theme
  size = s.terminalSize
  colors = s.terminalColors
  const font = fontStack(s.terminalFont)
  if (term.options.fontFamily !== font) term.options.fontFamily = font
  applyLook()
}
const ready = call<PageBoot>('boot').then(setUp)
function applyLook(): void {
  const p = look()
  paint()
  // Kepala dan menunya ikut warna terminal, juga bila berbeda dari tema Lavora.
  document.documentElement.dataset['layar'] = p.dark ? 'gelap' : 'terang'
  document.documentElement.style.setProperty('--layar', p.theme.background!)
  if (!finder.hidden) seek(true)
  arrange()
}
systemDark.addEventListener('change', applyLook)
on((e) => {
  if (e === 'lompat') void show()
  if (e === 'refresh') void call<PageBoot>('boot').then(setUp)
  if (e === 'temukan') openFind()
})
document.addEventListener('visibilitychange', () => {
  if (document.hidden) void keep()
  else if (id) { arrange(); void follow() }
})
let wait = 0
new ResizeObserver(() => { clearTimeout(wait); wait = window.setTimeout(() => arrange(), 40) }).observe(screen)
const focused = (yes: boolean): void => { if (id) void ask(yes ? 'focus' : 'blur').catch(() => {}); if (yes && menu.hidden && finder.hidden) term.focus() }
addEventListener('focus', () => focused(true))
addEventListener('blur', () => focused(false))
void show().then(() => { if (document.hasFocus()) focused(true) })
