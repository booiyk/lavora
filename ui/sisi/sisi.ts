import { sceneFor } from '../shared/scenes.ts'
import type { Suggestion, SuggestReply } from '../shared/suggest.ts'
import type { Bookmark, TabProblem, TabState, WindowState, Question } from '../shared/types.ts'
import { hostOf, isWeb, prettyUrl } from '../shared/urls.ts'
import { $, button, h, isMac, siteIcon } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { applyTheme, caller, listen } from '../lib/jembatan.ts'
import { showKey } from '../lib/pintasan.ts'
import { Drag } from '../lib/seret.ts'
import { Omnibox, PAGE_ICON, suggestionRow } from '../lib/omnibox.ts'

const call = caller('shell')
const root = document.documentElement
let s: WindowState

/** Pintasan yang berlaku, karena pengguna bisa menggantinya di Pengaturan. */
let keys: Record<string, string> = {}
const named: [HTMLElement, () => string, string][] = []
/** Tulis nama tombol beserta pintasannya, dan perbarui bila pintasannya berubah. */
function tip<T extends HTMLElement>(el: T, cmd: string, label: string | (() => string)): T {
  named.push([el, typeof label === 'string' ? () => label : label, cmd])
  return el
}
function drawTips(): void {
  for (const [el, label, cmd] of named) {
    const text = label() + (keys[cmd] ? ` (${showKey(keys[cmd]!)})` : '')
    if (el.title !== text) { el.title = text; el.setAttribute('aria-label', label()) }
  }
}
let keysFor = ''
async function loadKeys(): Promise<void> {
  const now = JSON.stringify(s.settings.keys)
  if (now === keysFor) return
  keysFor = now
  keys = await call<Record<string, string>>('keys')
  drawTips()
}

const active = (): TabState | undefined => s.tabs.find((t) => t.id === s.active)

// Navigasi

const back = button('Kembali', 'back', () => call('back'))
const forward = button('Maju', 'forward', () => call('forward'))
const loading = (): boolean => !!active()?.loading && !active()?.page
const reload = tip(button('Muat ulang', 'reload', () => call(loading() ? 'stop' : 'reload')), 'muat-ulang', () => (loading() ? 'Berhenti memuat' : 'Muat ulang'))
const tools = button('Alat halaman', 'halaman', () => (panelName === 'alat' ? closePanel() : toolbox()))
tools.id = 'alat'
const collapse = tip(button('Ciutkan bilah', 'bilah', () => call('compact', !s.settings.compact)), 'ciutkan', () => (s.settings.compact ? 'Lebarkan bilah' : 'Ciutkan bilah'))
collapse.id = 'ciutkan'
const badge = h('b')
$('#atas').append(collapse, badge, back, forward, reload, tools)
$('#atas').addEventListener('mousedown', (e) => {
  if (e.button !== 0 || (e.target as HTMLElement).closest('button')) return
  void call(e.detail === 2 ? 'maximize' : 'drag')
})

// Kolom alamat

const input = h('input', { type: 'text', spellcheck: 'false', autocomplete: 'off', placeholder: 'Cari atau ketik alamat', 'aria-label': 'Cari atau ketik alamat' })
const lock = button('Info situs', 'lock', () => (panelName === 'situs' ? closePanel() : siteInfo()))
const zoom = h('button', { cls: 'zum', type: 'button', title: 'Kembalikan ke ukuran asli', onclick: () => call('zoom', 0) })
const star = tip(button('Tandai halaman ini', 'star', () => call('star')), 'tandai', 'Tandai halaman ini')
const glass = h('span', { cls: 'kaca', hidden: true }, icon('search', 16))

/** Bilah yang diciutkan melebar sebentar selama kolom alamat, pencarian, atau panelnya dipakai. */
let peeking = false
function peek(on: boolean): void {
  if (!s?.settings.compact && !peeking) return
  if (on === peeking) return
  peeking = on
  root.classList.toggle('ringkas', s.settings.compact && !on)
  void call('peek', on)
}
/** Tunggu sebentar: fokus bisa sedang berpindah ke bagian lain di bilah ini. */
const settle = (): void => void setTimeout(() => {
  if (!searching && !panelName && document.activeElement !== input) peek(false)
}, 60)
$('#alamat').addEventListener('mousedown', (e) => {
  if (!root.classList.contains('ringkas')) return
  e.preventDefault()
  peek(true)
  input.focus()
})
$('#alamat').append(lock, glass, input, zoom, star)

const results = $('#hasil')
const lists = $('#isi')

function showResults(...nodes: Node[]): void {
  results.hidden = !nodes.length
  lists.hidden = nodes.length > 0
  results.replaceChildren(...nodes)
  if (s) drawHorizon()
}
const options = (): HTMLElement[] => [...results.querySelectorAll<HTMLElement>('[role=option]')]
const mark = (n: number): void => options().forEach((el, i) => {
  el.setAttribute('aria-selected', String(i === n))
  if (i === n) el.scrollIntoView({ block: 'nearest' })
})

const omni = new Omnibox(input, {
  fetch: (q) => call<SuggestReply>('suggest', q),
  render: (rows, selected) => showResults(...rows.map((row, i) => suggestionRow(row, i === selected, (bg) => pick(row, bg)))),
  select: mark,
  choose: (row, background) => pick(row, background),
  submit: (text) => { leave(); void call('navigate', text) },
  cancel: () => { leave(); void call('focus-page') }
})

function pick(row: Suggestion, background: boolean): void {
  leave()
  void call('choose', { row, background })
}

/** Selesai dengan kolom alamat atau pencarian tab; daftar biasa tampil lagi. */
function leave(): void {
  searching = false
  omni.reset()
  showResults()
  input.blur()
  shownUrl = null
  drawAddress()
  settle()
}

/** Saat tidak disunting cukup nama situsnya, karena bilah ini sempit. */
function brief(t: TabState): string {
  if (t.page) return ''
  return isWeb(t.url) ? hostOf(t.url).replace(/^www\./, '') : t.url
}
input.addEventListener('focus', () => {
  peek(true)
  const t = active()
  if (!t || searching) return
  input.value = t.page ? '' : t.url
  shownUrl = null
  // Klik pertama memilih semuanya; menunggu mouseup supaya pilihannya tidak hilang.
  setTimeout(() => { if (input.selectionStart === input.selectionEnd) input.select() })
})
input.addEventListener('blur', () => { if (!results.contains(document.activeElement)) leave() })

let shownUrl: string | null = null
function drawAddress(): void {
  const t = active()
  if (!t || document.activeElement === input || searching) return
  const text = brief(t)
  if (shownUrl !== text) input.value = shownUrl = text
}

// Pencarian tab memakai kolom yang sama

let searching = false
let found: Suggestion[] = []
let chosen = 0
let turn = 0
const finder = h('input', { type: 'text', spellcheck: 'false', autocomplete: 'off', placeholder: 'Cari tab, penanda, riwayat', 'aria-label': 'Cari tab' })

async function searchTabs(): Promise<void> {
  const mine = ++turn
  const rows = await call<Suggestion[]>('search-tabs', finder.value)
  if (mine !== turn || !searching) return
  found = rows
  chosen = 0
  const group = (title: string, test: (k: Suggestion['kind']) => boolean): Node[] => {
    const part = rows.filter((r) => test(r.kind))
    return part.length ? [h('h2', {}, title), ...part.map((r) => suggestionRow(r, false, (bg) => endSearch(() => pick(r, bg)), false))] : []
  }
  // Urutan di layar harus sama dengan urutan tombol panah.
  found = [...rows.filter((r) => r.kind === 'tab'), ...rows.filter((r) => r.kind === 'closed'), ...rows.filter((r) => r.kind !== 'tab' && r.kind !== 'closed')]
  showResults(...group('Tab terbuka', (k) => k === 'tab'), ...group('Baru ditutup', (k) => k === 'closed'), ...group('Penanda dan riwayat', (k) => k !== 'tab' && k !== 'closed'),
    ...(rows.length ? [] : [h('p', { cls: 'kosong' }, 'Tidak ada tab, penanda, atau riwayat yang cocok.')]))
  mark(0)
}
function startSearch(): void {
  if (searching) return endSearch(() => void call('focus-page'))
  searching = true
  peek(true)
  closePanel()
  input.replaceWith(finder)
  lock.hidden = star.hidden = true
  glass.hidden = false
  finder.value = ''
  finder.focus()
  void searchTabs()
}
function endSearch(then?: () => void): void {
  if (finder.isConnected) finder.replaceWith(input)
  lock.hidden = star.hidden = false
  glass.hidden = true
  leave()
  then?.()
  render()
}
finder.addEventListener('input', () => void searchTabs())
finder.addEventListener('blur', () => { if (searching) endSearch() })
finder.addEventListener('keydown', (e) => {
  if (e.isComposing) return
  if (e.key === 'Escape') endSearch(() => void call('focus-page'))
  else if (e.key === 'Enter' && found[chosen]) { const row = found[chosen]!; endSearch(() => pick(row, e.metaKey || e.ctrlKey)) }
  else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && found.length) mark((chosen = (chosen + (e.key === 'ArrowDown' ? 1 : found.length - 1)) % found.length))
  else return
  e.preventDefault()
})

// Panel di bawah alamat: info situs, sunting penanda, pertanyaan, dan temukan

const panel = $('#panel')
let panelName = ''
function openPanel(name: string, cls: string, ...nodes: (Node | null)[]): void {
  panelName = name
  peek(true)
  panel.className = cls
  panel.replaceChildren(...nodes.filter((n) => n !== null))
  panel.hidden = false
}
function closePanel(focusPage = false): void {
  if (panelName === 'temukan') void call('find-text', { text: '' })
  if (panelName === 'luar') void call('answer', { id: question, yes: false })
  if (panelName === 'tanya') void call('answer-ask', { id: question, how: 'nanti' })
  panelName = ''
  panel.hidden = true
  panel.replaceChildren()
  settle()
  if (focusPage) void call('focus-page')
}
panel.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); closePanel(true) } })

function siteInfo(): void {
  const t = active()
  if (!t || !isWeb(t.url)) return
  const text = {
    secure: 'Sambungan terenkripsi. Orang lain di jaringan yang sama tidak bisa membaca isi halaman ini.',
    unverified: 'Sambungan terenkripsi, tetapi sertifikatnya buatan sendiri, jadi pemiliknya tidak bisa dipastikan. Izin yang tadi Anda beri berlaku sampai Lavora ditutup.',
    insecure: 'Sambungan tidak terenkripsi. Jangan masukkan kata sandi atau nomor kartu di sini.',
    internal: 'Alamat di komputer atau jaringan Anda sendiri.', error: 'Halaman ini tidak berhasil dibuka.'
  }[s.security]
  openPanel('situs', '', h('h2', {}, hostOf(t.url)), h('p', {}, text),
    s.settings.blockAds ? blocker(hostOf(t.url).replace(/^www\./, '')) : null,
    h('p', {}, 'Izin kamera, mikrofon, lokasi, dan notifikasi ditanyakan langsung saat situs memintanya. Cabut izin di Pengaturan.'),
    s.private ? null : h('div', { cls: 'deret' }, h('button', { cls: 'tombol', type: 'button', onclick: () => void forgetSite() }, 'Hapus data situs ini')))
}

/** Yang dihapus bisa lebih luas dari alamat yang terbuka, jadi namanya ditanyakan dulu ke mesin web. */
async function forgetSite(): Promise<void> {
  const name = await call<string | null>('site-name')
  if (!name || panelName !== 'situs') return
  const no = h('button', { cls: 'tombol', type: 'button', onclick: () => closePanel(true) }, 'Batal')
  openPanel('situs', '', h('h2', {}, `Hapus data ${name}?`),
    h('p', {}, `Cookie dan semua yang disimpan ${name} di komputer ini dihapus, jadi Anda keluar dari akun di sana. Izinnya akan ditanyakan lagi. Riwayat, penanda, dan kata sandi tetap ada.`),
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol bahaya', type: 'button', onclick: () => { closePanel(true); void call('site-forget', name) } }, 'Hapus'), no))
  no.focus({ focusVisible: false } as FocusOptions)
}

function blocker(host: string): HTMLElement {
  const box = h('input', { type: 'checkbox', cls: 'sakelar', checked: !s.settings.allowedSites.includes(host) })
  box.addEventListener('change', () => { void call('allow-ads', !box.checked); closePanel(true) })
  return h('label', { cls: 'saklar' }, h('span', {}, 'Blokir iklan dan pelacak'), box)
}

// Alat halaman

function toolbox(): void {
  const t = active()
  const web = !!t && isWeb(t.url) && !t.problem
  const row = (cmd: string, symbol: string, label: string, enabled: boolean, run = (): void => { closePanel(); void call('run', cmd) }): HTMLElement =>
    h('button', { cls: 'alat', type: 'button', disabled: !enabled, onclick: run }, icon(symbol, 18), h('span', {}, label), keys[cmd] ? h('kbd', {}, showKey(keys[cmd]!)) : null)
  const paired = !!s.pair && (s.pair.left === s.active || s.pair.right === s.active)
  openPanel('alat', 'peralatan',
    row('mode-baca', 'buku', 'Mode baca', web),
    row('belah', 'belah', paired ? 'Satu halaman' : 'Dua halaman', true),
    row('mengambang', 'mengambang', 'Video mengambang', web),
    row('tangkap', 'tangkap', 'Tangkap layar', web),
    row('tangkap-semua', 'gulung', isMac ? 'Seluruh halaman ke PDF' : 'Tangkap seluruh halaman', web),
    row('terjemahkan', 'terjemah', 'Terjemahkan…', web && s.security !== 'internal', translate))
  panel.querySelector<HTMLElement>('button:enabled')?.focus({ focusVisible: false } as FocusOptions)
}

const LANGUAGES: [string, string][] = [['id', 'Indonesia'], ['en', 'Inggris'], ['ms', 'Melayu'], ['jv', 'Jawa'], ['su', 'Sunda'], ['ar', 'Arab'], ['zh-CN', 'Mandarin'], ['ja', 'Jepang'], ['ko', 'Korea'], ['de', 'Jerman'], ['fr', 'Prancis'], ['es', 'Spanyol'], ['nl', 'Belanda']]
function translate(): void {
  const t = active()
  if (!t || !isWeb(t.url) || s.security === 'internal') return
  const to = h('select', { cls: 'kolom' }, ...LANGUAGES.map(([id, name]) => h('option', { value: id }, name)))
  to.value = s.settings.translateTo
  const go = h('button', { cls: 'tombol utama', type: 'button', onclick: () => { closePanel(); void call('translate', to.value) } }, 'Buka terjemahan')
  openPanel('terjemah', '', h('h2', {}, 'Terjemahkan halaman'), h('label', {}, 'Ke bahasa', to),
    h('p', {}, 'Google Translate dibuka di tab baru dan menerima alamat halaman ini. Halaman yang membutuhkan akun Anda tidak bisa diterjemahkan.'),
    h('div', { cls: 'deret' }, go, h('button', { cls: 'tombol', type: 'button', onclick: () => closePanel(true) }, 'Batal')))
  go.focus({ focusVisible: false } as FocusOptions)
}

/** Profil baru punya akun, riwayat, dan penanda sendiri. */
function newProfile(): void {
  const field = h('input', { cls: 'kolom', placeholder: 'Misalnya Kerja', 'aria-label': 'Nama profil', maxlength: '30' })
  const save = (): void => {
    if (!field.value.trim()) return field.focus()
    void call('profile-new', field.value)
    closePanel(true)
  }
  openPanel('profil', '', h('h2', {}, 'Profil baru'), h('p', {}, 'Dibuka di jendela sendiri, dengan akun, riwayat, dan penanda yang terpisah dari profil ini.'), field,
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol utama', type: 'button', onclick: save }, 'Buat dan buka'), h('button', { cls: 'tombol', type: 'button', onclick: () => closePanel(true) }, 'Batal')))
  panel.onkeydown = (e) => { if (e.key === 'Enter' && e.target === field && !e.isComposing) save() }
  field.focus()
}

/** Beri nama kelompok baru untuk sebuah tab, atau ganti nama kelompok yang ada. */
function nameGroup(q: { id?: number; name?: string }): void {
  const field = h('input', { cls: 'kolom', value: q.name ?? '', placeholder: 'Misalnya Kerja', 'aria-label': 'Nama kelompok', maxlength: '40' })
  const save = (): void => {
    const name = field.value.trim()
    if (!name) return field.focus()
    if (q.id) void call('group', { id: q.id, name })
    else void call('group-rename', { from: q.name, to: name })
    closePanel(true)
  }
  openPanel('kelompok', '', h('h2', {}, q.id ? 'Kelompok baru' : 'Ganti nama kelompok'), field,
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol utama', type: 'button', onclick: save }, 'Simpan'), h('button', { cls: 'tombol', type: 'button', onclick: () => closePanel(true) }, 'Batal')))
  panel.onkeydown = (e) => { if (e.key === 'Enter' && e.target === field && !e.isComposing) save() }
  field.focus()
  field.select()
}

function editBookmark(b: Bookmark, isNew: boolean): void {
  const title = h('input', { cls: 'kolom', value: b.title })
  const folder = h('input', { cls: 'kolom', value: b.folder, list: 'folder', placeholder: 'Tanpa folder' })
  const save = (): void => { void call('bookmark-save', { ...b, title: title.value, folder: folder.value }); closePanel(true) }
  openPanel('sunting', '', h('h2', {}, isNew ? 'Penanda ditambahkan' : 'Sunting penanda'),
    h('label', {}, 'Nama', title), h('label', {}, 'Folder', folder),
    h('datalist', { id: 'folder' }, ...folders().map((f) => h('option', { value: f }))),
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol utama', type: 'button', onclick: save }, 'Simpan'),
      h('button', { cls: 'tombol bahaya', type: 'button', onclick: () => { void call('bookmark-delete', b.id); closePanel(true) } }, 'Hapus')))
  panel.onkeydown = (e) => { if (e.key === 'Enter' && e.target instanceof HTMLInputElement && !e.isComposing) save() }
  title.focus()
  title.select()
}

let question = 0
function askExternal(q: { id: number; from: string; url: string }): void {
  if (panelName) closePanel()
  question = q.id
  const answer = (yes: boolean): void => { panelName = ''; void call('answer', { id: q.id, yes }); closePanel(true) }
  openPanel('luar', '', h('h2', {}, 'Buka dengan aplikasi lain?'),
    h('p', {}, `${q.from || 'Halaman ini'} ingin membuka tautan ${q.url.split(':')[0]}: di aplikasi lain.`), h('p', {}, q.url.length > 90 ? q.url.slice(0, 90) + '…' : q.url),
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol utama', type: 'button', onclick: () => answer(true) }, 'Buka'), h('button', { cls: 'tombol', type: 'button', onclick: () => answer(false) }, 'Batal')))
}

const DEVICES: Record<number, string> = { 1: 'mikrofon', 2: 'kamera', 3: 'lokasi Anda' }
/** Izin situs dan penyimpanan kata sandi. Kosong berarti tab yang dilihat sekarang tidak bertanya apa-apa. */
function askTab(q: Question | null): void {
  if (!q) {
    if (panelName !== 'tanya') return
    // Pertanyaannya hanya disembunyikan bersama tabnya, belum dijawab.
    panelName = ''
    return closePanel()
  }
  if (panelName && panelName !== 'tanya') closePanel()
  question = q.id
  const answer = (how: 'ya' | 'tidak' | 'nanti'): void => { panelName = ''; void call('answer-ask', { id: q.id, how }); closePanel(true) }
  const choice = (label: string, how: 'ya' | 'tidak' | 'nanti', cls = ''): HTMLElement => h('button', { cls: 'tombol' + cls, type: 'button', onclick: () => answer(how) }, label)
  if (q.kind === 'izin') {
    const what = q.kinds.map((k) => DEVICES[k] ?? 'perangkat').sort().join(' dan ')
    const [title, wish] = q.kinds.includes(3) ? ['Beri tahu lokasi Anda?', 'mengetahui lokasi Anda']
      : q.kinds.includes(4) ? ['Izinkan notifikasi?', 'menampilkan notifikasi'] : [`Izinkan ${what}?`, `memakai ${what}`]
    openPanel('tanya', '', h('h2', {}, title), h('p', {}, `${q.host} ingin ${wish}.`),
      h('div', { cls: 'deret' }, choice('Izinkan', 'ya', ' utama'), choice('Tolak', 'tidak')))
  } else {
    openPanel('tanya', '', h('h2', {}, q.update ? 'Perbarui kata sandi?' : 'Simpan kata sandi?'),
      h('p', {}, q.user ? `${q.user} di ${q.host}` : q.host),
      h('div', { cls: 'deret' }, choice(q.update ? 'Perbarui' : 'Simpan', 'ya', ' utama'), choice('Nanti saja', 'nanti')),
      q.update ? null : h('button', { cls: 'tautan', type: 'button', onclick: () => answer('tidak') }, 'Jangan pernah untuk situs ini'))
  }
}

function find(): void {
  if (panelName === 'temukan') { const el = panel.querySelector('input')!; el.focus(); el.select(); return }
  const field = h('input', { cls: 'kolom', type: 'text', placeholder: 'Temukan', 'aria-label': 'Temukan di halaman' })
  const count = h('output')
  const go = async (backward: boolean, fresh: boolean): Promise<void> => {
    const n = await call<number>('find-text', { text: field.value, back: backward, fresh })
    count.textContent = !field.value ? '' : n ? String(n) : 'Tidak ada'
  }
  field.addEventListener('input', () => void go(false, true))
  field.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); void go(e.shiftKey, false) } })
  openPanel('temukan', 'temukan', field, count, button('Sebelumnya', 'up', () => go(true, false)), button('Berikutnya', 'down', () => go(false, false)), button('Tutup', 'close', () => closePanel(true)))
  field.focus()
}

// Seret dan lepas

type Item = { tab: TabState; bookmark?: undefined } | { bookmark: Bookmark; tab?: undefined }
const drag = new Drag<Item>(() => render())
/** Penanda, atau tab berisi situs yang akan ditandai. */
const savable = (d: Item): boolean => !!d.bookmark || isWeb(d.tab.url)

// Penanda

const folders = (): string[] => [...new Set(s.bookmarks.map((b) => b.folder).filter(Boolean))]
const patch = (p: Partial<WindowState['settings']>): void => void call('folders', p)
const bookmarkHead = h('button', { type: 'button', onclick: () => patch({ bookmarksOpen: !s.settings.bookmarksOpen }) }, 'Penanda', icon('down', 12))
bookmarkHead.lastElementChild!.classList.add('panah')
const bookmarkList = h('div', { cls: 'daftar', id: 'daftar-penanda' })
$('#penanda').append(h('div', { cls: 'kepala' }, bookmarkHead, button('Kelola penanda', 'pencil', () => call('open-page', 'lavora://penanda/'), 'ikon', 16)), bookmarkList)

function bookmarkRow(b: Bookmark, inside: boolean): HTMLElement {
  const el = h('button', { cls: inside ? 'baris dalam' : 'baris', type: 'button', title: `${b.title}\n${prettyUrl(b.url)}`, 'data-penanda': b.id }, siteIcon(b.url), h('span', { cls: 'nama' }, b.title))
  el.addEventListener('click', (e) => void call('open-bookmark', { url: b.url, background: e.metaKey || e.ctrlKey }))
  el.addEventListener('auxclick', (e) => { if (e.button === 1) void call('open-bookmark', { url: b.url, background: true }) })
  el.addEventListener('contextmenu', () => void call('bookmark-menu', b.id))
  drag.source(el, () => ({ bookmark: b }))
  drag.target(el, {
    accepts: savable,
    drop: (d, after) => {
      const list = s.bookmarks.filter((x) => x.folder === b.folder)
      const before = after ? list[list.findIndex((x) => x.id === b.id) + 1]?.id ?? null : b.id
      if (d.bookmark) void call('bookmark-move', { id: d.bookmark.id, folder: b.folder, before })
      else saveTab(d.tab, b.folder)
    }
  })
  return el
}

const saveTab = (t: TabState, folder: string): void => void call('bookmark-save', { id: 0, url: t.url, title: t.title, folder })

// Tab yang dilepas di mana saja pada bagian ini tersimpan tanpa folder.
drag.target($('#penanda'), { whole: true, accepts: (d) => !!d.tab && savable(d), drop: (d) => saveTab(d.tab!, '') })

let bookmarkKey = ''
function drawBookmarks(): void {
  const { bookmarksOpen, openFolders } = s.settings
  bookmarkHead.setAttribute('aria-expanded', String(bookmarksOpen))
  bookmarkList.hidden = !bookmarksOpen
  for (const el of bookmarkList.querySelectorAll<HTMLElement>('.folder')) {
    el.firstElementChild!.setAttribute('aria-expanded', String(openFolders.includes(el.dataset['folder']!)))
  }
  const now = JSON.stringify(s.bookmarks)
  if (now === bookmarkKey || drag.item) return
  bookmarkKey = now
  const rows: Node[] = []
  const seen = new Set<string>()
  for (const b of s.bookmarks) {
    if (!b.folder) rows.push(bookmarkRow(b, false))
    else if (!seen.has(b.folder)) {
      seen.add(b.folder)
      rows.push(folderGroup(b.folder, openFolders.includes(b.folder)))
    }
  }
  bookmarkList.replaceChildren(...(rows.length ? rows : [h('p', { cls: 'petunjuk' }, 'Ketuk bintang di kolom alamat untuk menyimpan halaman di sini.')]))
}
function folderGroup(name: string, open: boolean): HTMLElement {
  const inside = s.bookmarks.filter((b) => b.folder === name)
  const arrow = icon('down', 12)
  arrow.classList.add('panah')
  const head = h('button', {
    cls: 'baris', type: 'button', 'aria-expanded': String(open), title: `${name}, ${inside.length} penanda`,
    onclick: () => {
      const now = s.settings.openFolders
      patch({ openFolders: now.includes(name) ? now.filter((f) => f !== name) : [...now, name] })
    }
  }, h('span', { cls: 'tanda' }, icon('folder', 16, true)), h('span', { cls: 'nama' }, name), h('span', { cls: 'jumlah' }, String(inside.length)), arrow)
  drag.target(head, {
    whole: true, accepts: savable,
    drop: (d) => (d.bookmark ? void call('bookmark-move', { id: d.bookmark.id, folder: name, before: null }) : saveTab(d.tab, name))
  })
  return h('div', { cls: 'folder', 'data-folder': name }, head, h('div', { cls: 'anak' }, h('div', {}, ...inside.map((b) => bookmarkRow(b, true)))))
}

// Tab

const tabHead = h('span', { cls: 'jumlah' })
const newTab = tip(h('button', { cls: 'baris tambah', type: 'button', onclick: () => call('new-tab') }, h('span', { cls: 'tanda' }, icon('plus', 16)), h('span', { cls: 'nama' }, 'Tab baru')), 'tab-baru', 'Tab baru')
const pinned = h('div', { id: 'sematan' })
const loose = h('div', { id: 'lepas' })
const tabList = h('div', { cls: 'daftar', role: 'tablist', 'aria-orientation': 'vertical', 'aria-label': 'Semua tab' }, h('div', { cls: 'pil-tab', 'aria-hidden': 'true' }), pinned, loose)
const pill = tabList.firstElementChild as HTMLElement
$('#tab').append(h('div', { cls: 'kepala' }, newTab, tabHead, tip(button('Cari tab', 'search', startSearch, 'ikon', 16), 'cari-tab', 'Cari tab')), tabList)
tabList.addEventListener('dblclick', (e) => { if (e.target === tabList || e.target === loose) void call('new-tab') })

const calm = matchMedia('(prefers-reduced-motion: reduce)')

/** Alas tab aktif: satu elemen yang meluncur ke tab berikutnya, dengan pendar dari warna ikon situsnya. */
let pillTab = 0
let glow = ''
function placePill(): void {
  const el = rows.get(s.active)?.el
  pill.hidden = !el
  if (!el) return
  const slide = pillTab !== 0 && pillTab !== s.active
  if (slide) pill.classList.add('luncur')
  pillTab = s.active
  Object.assign(pill.style, { width: el.offsetWidth + 'px', height: el.offsetHeight + 'px', transform: `translate(${el.offsetLeft}px, ${el.offsetTop}px)` })
  const t = active()!
  const now = isWeb(t.url) && !t.problem ? hostOf(t.url) + (t.icon ?? '') : ''
  if (now !== glow) { glow = now; pill.replaceChildren(...(now ? [siteIcon(t.url, t.icon, 64)] : [])) }
}
pill.addEventListener('transitionend', () => pill.classList.remove('luncur'))

interface Row { el: HTMLElement; draw: (t: TabState) => void }
const rows = new Map<number, Row>()

function tabRow(id: number): Row {
  const sign = h('span', { cls: 'tanda' })
  const name = h('span', { cls: 'nama' })
  const sound = button('Bisukan', 'sound', (e) => { e.stopPropagation(); void call('mute', id) }, 'ikon suara', 16)
  const close = button('Tutup tab', 'close', (e) => { e.stopPropagation(); void call('close', id) }, 'ikon tutup', 16)
  close.tabIndex = sound.tabIndex = -1
  const el = h('div', { cls: 'baris', role: 'tab', 'data-tab': id }, sign, name, sound, close)
  const tab = (): TabState | undefined => s.tabs.find((t) => t.id === id)
  el.addEventListener('click', () => void call('activate', id))
  el.addEventListener('mousedown', (e) => { if (e.button === 1) e.preventDefault() })
  el.addEventListener('auxclick', (e) => { if (e.button === 1) void call('close', id) })
  el.addEventListener('contextmenu', () => void call('tab-menu', id))
  el.addEventListener('keydown', (e) => {
    const all = s.tabs.map((t) => t.id)
    const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
    if (step) rows.get(all[(all.indexOf(id) + step + all.length) % all.length]!)?.el.focus()
    else if (e.key === 'Enter' || e.key === ' ') void call('activate', id)
    else if (e.key === 'Delete') void call('close', id)
    else return
    e.preventDefault()
  })
  drag.source(el, () => ({ tab: tab()! }))
  drag.target(el, {
    accepts: (d) => d.tab?.pinned === tab()?.pinned,
    beside: () => el.parentElement === pinned,
    drop: (d, after) => {
      const rest = s.tabs.filter((t) => t.id !== d.tab!.id)
      void call('move', { id: d.tab!.id, to: rest.findIndex((t) => t.id === id) + (after ? 1 : 0), group: tab()!.group })
    }
  })

  let look = ''
  let sounding = ''
  return {
    el,
    draw(t) {
      const now = t.loading && !t.page ? 'muat' : t.problem ? 'warn' : t.page ? PAGE_ICON[t.page]! : 'situs ' + (t.icon ?? hostOf(t.url))
      if (now !== look) {
        look = now
        sign.replaceChildren(now === 'muat' ? h('span', { cls: 'putar' }) : now.startsWith('situs') ? siteIcon(t.url, t.icon) : icon(now, 16))
      }
      if (name.textContent !== t.title) name.textContent = t.title
      el.title = t.page ? t.title : `${t.title}\n${prettyUrl(t.url)}${t.asleep ? '\nTidur, tidak memakai memori' : ''}`
      el.setAttribute('aria-label', t.title + (t.asleep ? ', tidur' : ''))
      el.classList.toggle('tidur', t.asleep)
      el.classList.toggle('sebelah', !!s.pair && t.id !== s.active && [s.pair.left, s.pair.right].includes(t.id) && [s.pair.left, s.pair.right].includes(s.active))
      el.classList.toggle('anggota', !!t.group)
      el.classList.toggle('terlipat', s.folded.includes(t.group) && t.id !== s.active)
      if (t.group) el.style.setProperty('--h', hue(t.group))
      el.setAttribute('aria-selected', String(t.id === s.active))
      el.tabIndex = t.id === s.active ? 0 : -1
      const heard = t.muted ? 'mute' : t.audible ? 'sound' : ''
      sound.hidden = !heard
      if (heard && heard !== sounding) sound.replaceChildren(icon(heard, 15))
      sound.disabled = !s.canMute
      sound.title = t.muted ? 'Bunyikan' : s.canMute ? 'Bisukan' : 'Sedang bersuara'
      sounding = heard
    }
  }
}

// Kelompok

/** Warna kelompok tetap sama selama namanya sama. */
const hue = (name: string): string => String([...name].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7))
const heads = new Map<string, HTMLElement>()
function groupHead(name: string, count: number): HTMLElement {
  let el = heads.get(name)
  if (!el) {
    const arrow = icon('down', 12)
    arrow.classList.add('panah')
    el = h('button', { cls: 'kelompok', type: 'button', onclick: () => call('group-fold', name) }, h('i'), h('span', { cls: 'nama' }, name), h('span', { cls: 'jumlah' }), arrow)
    el.style.setProperty('--h', hue(name))
    el.addEventListener('contextmenu', () => void call('group-menu', name))
    drag.target(el, { whole: true, accepts: (d) => !!d.tab && !d.tab.pinned, drop: (d) => void call('group', { id: d.tab!.id, name }) })
    heads.set(name, el)
  }
  el.title = `${name}, ${count} tab`
  el.setAttribute('aria-expanded', String(!s.folded.includes(name)))
  el.querySelector('.jumlah')!.textContent = String(count)
  return el
}

let lastActive = 0
function drawTabs(): void {
  for (const [id, row] of rows) if (!s.tabs.some((t) => t.id === id)) { row.el.remove(); rows.delete(id) }
  const groups = new Set(s.tabs.map((t) => t.group))
  for (const [name, el] of heads) if (!groups.has(name)) { el.remove(); heads.delete(name) }
  let at = 0
  const put = (box: HTMLElement, el: HTMLElement): void => { if (box.children[at] !== el) box.insertBefore(el, box.children[at] ?? null); at++ }
  const place = (box: HTMLElement, tabs: TabState[]): void => tabs.forEach((t, i) => {
    if (!i) at = 0
    if (t.group && t.group !== tabs[i - 1]?.group) put(box, groupHead(t.group, tabs.filter((x) => x.group === t.group).length))
    let row = rows.get(t.id)
    const fresh = !row
    if (!row) rows.set(t.id, (row = tabRow(t.id)))
    row.draw(t)
    put(box, row.el)
    if (fresh && lastActive && !calm.matches) row.el.animate([{ opacity: 0, translate: '-8px 0' }, {}], { duration: 180, easing: 'cubic-bezier(.2,.8,.2,1)' })
  })
  place(pinned, s.tabs.filter((t) => t.pinned))
  place(loose, s.tabs.filter((t) => !t.pinned))
  tabHead.textContent = `${s.tabs.length} tab`
  const resting = s.tabs.filter((t) => t.asleep).length
  tabHead.title = resting ? `${resting} tab sedang tidur dan tidak memakai memori` : ''
  placePill()
  if (lastActive !== s.active) rows.get((lastActive = s.active))?.el.scrollIntoView({ block: 'nearest' })
}

// Dua halaman: peta kecil dari kedua halaman, sekaligus tempat mengatur pembagian lebarnya.

const halves = [half('left'), half('right')] as const
const divider = h('div', { cls: 'sekat', role: 'separator', 'aria-orientation': 'vertical', 'aria-label': 'Pembagian lebar', tabindex: '0', title: 'Geser untuk mengatur lebar' })
const map = h('div', { id: 'belah', role: 'group', 'aria-label': 'Dua halaman', hidden: true }, h('div', { cls: 'peta' }, halves[0].el, divider, halves[1].el),
  button('Tukar kiri dan kanan', 'tukar', () => call('split-swap')), button('Kembali ke satu halaman', 'close', () => call('split-end')))
$('#tab').prepend(map)

function half(side: 'left' | 'right'): { el: HTMLElement; draw: () => void } {
  const el = h('button', { type: 'button', onclick: () => { if (s.pair) void call('activate', s.pair[side]) } })
  let look = ''
  return {
    el,
    draw() {
      const t = s.tabs.find((t) => t.id === s.pair?.[side])
      if (!t) return
      const now = [t.id, t.title, t.icon, t.page].join()
      if (now !== look) {
        look = now
        el.replaceChildren(t.page ? icon(PAGE_ICON[t.page]!, 15) : siteIcon(t.url, t.icon, 15), h('span', {}, t.title))
        el.title = t.title
      }
      el.setAttribute('aria-pressed', String(t.id === s.active))
    }
  }
}
function splitAt(ratio: number, tell = true): void {
  const now = Math.min(.8, Math.max(.2, ratio))
  map.style.setProperty('--kiri', String(now))
  map.style.setProperty('--kanan', String(1 - now))
  if (tell) void call('split-ratio', now)
}
divider.addEventListener('pointerdown', (e) => { if (e.button === 0) { divider.setPointerCapture(e.pointerId); divider.classList.add('jalan') } })
divider.addEventListener('pointermove', (e) => {
  if (!divider.hasPointerCapture(e.pointerId)) return
  const box = divider.parentElement!.getBoundingClientRect()
  splitAt((e.clientX - box.left) / box.width)
})
divider.addEventListener('lostpointercapture', () => divider.classList.remove('jalan'))
divider.addEventListener('dblclick', () => splitAt(.5))
divider.addEventListener('keydown', (e) => {
  const step = { ArrowLeft: -.05, ArrowRight: .05 }[e.key]
  if (step && s.pair) splitAt(s.pair.ratio + step)
})
function drawPair(): void {
  map.hidden = !s.pair
  if (!s.pair) return
  halves.forEach((x) => x.draw())
  map.classList.toggle('jauh', s.pair.left !== s.active && s.pair.right !== s.active)
  if (!divider.classList.contains('jalan')) splitAt(s.pair.ratio, false)
}

// Kaki dan kabar

const downloads = button('Unduhan', 'download', () => call('open-page', 'lavora://unduhan/'))
const menuButton = button('Menu Lavora', 'menu', () => { const r = menuButton.getBoundingClientRect(); void call('app-menu', { x: Math.round(r.left), y: Math.round(r.top) }) })
menuButton.classList.add('dorong')
$('#kaki').append(button('Riwayat', 'clock', () => call('open-page', 'lavora://riwayat/')), downloads, tip(button('Terminal', 'konsol', () => call('run', 'terminal')), 'terminal', 'Terminal'), button('Pengaturan', 'gear', () => call('open-page', 'lavora://pengaturan/')), menuButton)

const news = $('#kabar')
const update = h('button', { cls: 'pasang', type: 'button', hidden: true, onclick: () => call('install-update') })
news.append(update)
function toast(symbol: string, text: string, open: string | null): void {
  news.querySelector('.kilas')?.remove()
  const el = h('button', { cls: 'kilas', type: 'button', title: text, onclick: () => { el.remove(); if (open) void call('open-page', open) } }, icon(symbol, 17), h('span', {}, text))
  news.prepend(el)
  setTimeout(() => el.remove(), 5000)
}

// Halaman bermasalah

const PROBLEMS: Record<TabProblem['cause'], [title: string, text: string, symbol: string]> = {
  putus: ['Tidak ada koneksi internet', 'Periksa Wi-Fi atau kabel jaringan, lalu coba lagi.', 'globe'],
  nama: ['Situs tidak ditemukan', 'Alamat ini tidak terdaftar. Periksa ejaannya, lalu coba lagi.', 'globe'],
  tolak: ['Situs menolak sambungan', 'Servernya mungkin sedang mati. Coba lagi beberapa saat lagi.', 'globe'],
  lambat: ['Situs terlalu lama menjawab', 'Servernya mungkin sibuk, atau koneksi Anda sedang lambat.', 'clock'],
  sertifikat: ['Sambungan ke situs ini tidak aman', 'Sertifikatnya tidak bisa dipastikan. Bisa jadi ada pihak lain yang menyamar, jadi Lavora tidak membukanya.', 'warn'],
  henti: ['Halaman ini berhenti bekerja', 'Tab lain tidak terpengaruh. Muat ulang untuk membukanya lagi.', 'restore'],
  lain: ['Halaman tidak bisa dibuka', 'Terjadi gangguan saat memuat alamat ini.', 'globe']
}
let problemKey = ''
function drawProblem(): void {
  const p = active()?.problem ?? null
  const box = $('#masalah')
  box.hidden = !p
  const now = p ? s.active + p.cause + p.url : ''
  if (now === problemKey) return
  problemKey = now
  if (!p) return
  const [title, text, symbol] = PROBLEMS[p.cause]
  const again = h('button', { cls: 'tombol utama', type: 'button', onclick: () => call('reload') }, p.kind === 'crash' ? 'Muat ulang' : 'Coba lagi')
  box.replaceChildren(h('div', {}, icon(symbol, 44), h('h1', {}, title), h('p', {}, text), h('p', {}, prettyUrl(p.url)),
    h('div', { cls: 'deret' }, again,
      p.canTryHttp ? h('button', { cls: 'tombol', type: 'button', onclick: () => call('insecure', p.url.replace(/^https:/, 'http:')) }, 'Coba tanpa enkripsi (http)') : null,
      p.canTrust ? h('button', { cls: 'tombol', type: 'button', onclick: () => askTrust(p) }, 'Tetap buka…') : null),
    h('small', {}, p.detail)))
  if (document.activeElement === document.body) again.focus({ focusVisible: false } as FocusOptions)
}

/** Izinnya diminta di langkah kedua, supaya peringatannya sempat terbaca. */
function askTrust(p: TabProblem): void {
  const no = h('button', { cls: 'tombol', type: 'button', onclick: () => { problemKey = ''; drawProblem() } }, 'Batal')
  $('#masalah').replaceChildren(h('div', {}, icon('warn', 44), h('h1', {}, `Tetap buka ${hostOf(p.url)}?`),
    h('p', {}, 'Lanjutkan hanya bila ini perangkat Anda sendiri, misalnya router atau NAS. Perangkat seperti itu memakai sertifikat buatan sendiri, jadi Lavora tidak bisa memastikan siapa yang menjawab.'),
    h('p', {}, 'Izin ini hanya untuk sertifikat yang sekarang, sampai Lavora ditutup.'),
    h('div', { cls: 'deret' }, h('button', { cls: 'tombol bahaya', type: 'button', onclick: () => call('trust') }, 'Tetap buka'), no)))
  no.focus({ focusVisible: false } as FocusOptions)
}

// Lebar bilah

const grip = $('#tarik')
const width = (px: number): number => Math.round(Math.min(420, Math.max(220, px)))
function resize(px: number, done: boolean): void {
  root.style.setProperty('--lebar', width(px) + 'px')
  void call('sidebar-width', { width: width(px), done })
}
grip.addEventListener('pointerdown', (e) => {
  if (e.button !== 0) return
  grip.setPointerCapture(e.pointerId)
  grip.classList.add('jalan')
})
grip.addEventListener('pointermove', (e) => { if (grip.hasPointerCapture(e.pointerId)) resize(e.clientX, false) })
grip.addEventListener('pointerup', (e) => { if (grip.classList.contains('jalan')) resize(e.clientX, true); grip.classList.remove('jalan') })
grip.addEventListener('dblclick', () => resize(268, true))
grip.addEventListener('keydown', (e) => {
  const step = { ArrowLeft: -12, ArrowRight: 12 }[e.key]
  if (step) resize(s.settings.sideWidth + step, true)
})

// Pemandangan: foto halaman tab baru, menjadi kabut di seluruh bilah dan tampak jelas di ruang kosong terbawah.

function drawHorizon(): void {
  const list = results.hidden ? loose : results
  // Tab di kelompok yang dilipat tidak punya ukuran.
  const last = Math.max(list.getBoundingClientRect().top, ...[...list.children].slice(-1).concat(rows.get(s.active)?.el ?? []).map((el) => el.getBoundingClientRect().bottom), ...[...heads.values()].map((el) => el.getBoundingClientRect().bottom))
  const room = innerHeight - last - 10
  root.style.setProperty('--ruang', Math.max(0, Math.min(300, room)) + 'px')
  root.classList.toggle('lega', room > 130)
}
const watch = new ResizeObserver(() => { if (s) { placePill(); drawHorizon() } })
for (const el of [document.body, tabList, loose, pinned]) watch.observe(el)

// Gambar ulang

let lastTab = 0
let photo = ''
function render(): void {
  if (!s) return
  const t = active()
  // Di layar yang dibelah, foto hanya menyambung bila halaman tab baru ada di sebelah bilah.
  const start = t?.page === 'tab-baru' && !s.private && s.pair?.right !== s.active
  applyTheme(s.settings.theme, s.private)
  root.classList.toggle('awal', start)
  root.classList.toggle('penuh', s.fullscreen)
  root.classList.toggle('memuat', !!t?.loading && !t.page)
  root.classList.toggle('ringkas', s.settings.compact && !peeking)
  if (!s.settings.compact) peeking = false
  if (!grip.classList.contains('jalan')) root.style.setProperty('--lebar', s.side + 'px')
  root.style.setProperty('--jendela', s.width + 'px')
  root.classList.toggle('privat', s.private)
  if (!s.private) {
    const scene = sceneFor(new Date(), s.settings.scene)
    if (scene.id !== photo) {
      photo = scene.id
      const at = (file: string): string => `url("/_/assets/scenes/${file}.webp") ${scene.focus} / cover`
      $('#foto').style.background = at(scene.id + '-kabut')
      root.style.setProperty('--foto-kabut', `url("/_/assets/scenes/${scene.id}-kabut.webp")`)
      root.style.setProperty('--fokus', scene.focus)
      $('#cakrawala').style.background = at(scene.id + '-bilah')
    }
  }
  if (lastTab !== s.active) {
    lastTab = s.active
    // Pertanyaan sebuah tab disembunyikan dan ditampilkan lagi oleh intinya; lihat tanya.rs.
    if (panelName && !['luar', 'tanya'].includes(panelName)) closePanel()
  }
  back.disabled = !s.canBack
  forward.disabled = !s.canForward
  const act = loading() ? 'close' : 'reload'
  if (reload.dataset['isi'] !== act) { reload.dataset['isi'] = act; reload.replaceChildren(icon(act)) }
  reload.disabled = !!t?.page
  badge.replaceChildren(...(s.private ? [icon('private', 16), 'Jendela privat'] : s.profile ? [icon('orang', 15), s.profile] : []))

  const symbol = { secure: 'lock', unverified: 'warn', insecure: 'warn', error: 'warn', internal: 'search' }[s.security]
  if (lock.dataset['isi'] !== symbol) { lock.dataset['isi'] = symbol; lock.replaceChildren(icon(symbol, 16)) }
  lock.classList.toggle('tidak-aman', symbol === 'warn')
  lock.disabled = !t || !isWeb(t.url)
  zoom.hidden = s.zoom === 100
  zoom.textContent = s.zoom + '%'
  star.hidden = searching || !t || !isWeb(t.url)
  if (star.dataset['isi'] !== String(s.bookmarked)) { star.dataset['isi'] = String(s.bookmarked); star.replaceChildren(icon('star', 18, s.bookmarked)) }
  star.classList.toggle('bertanda', s.bookmarked)
  downloads.classList.toggle('ada', s.downloads > 0)
  downloads.title = s.downloads ? `${s.downloads} unduhan berjalan` : 'Unduhan'
  update.hidden = s.update.status !== 'ready'
  if (s.update.status === 'ready') update.replaceChildren(icon('restore', 17), h('span', {}, `Mulai ulang ke versi ${s.update.version}`))

  drawAddress()
  drawBookmarks()
  drawPair()
  drawTabs()
  drawHorizon()
  drawProblem()
  drawTips()
  void loadKeys()
}

listen((event, data) => {
  if (event === 'state') { if (data) { s = data as WindowState; render() } }
  else if (event === 'alamat') { if (searching) endSearch(); peek(true); input.focus(); input.select() }
  else if (event === 'cari-tab') startSearch()
  else if (event === 'temukan') find()
  else if (event === 'sunting') { const { bookmark, isNew } = data as { bookmark: Bookmark; isNew: boolean }; editBookmark(bookmark, isNew) }
  else if (event === 'kelompok') nameGroup(data as { id?: number; name?: string })
  else if (event === 'luar') askExternal(data as { id: number; from: string; url: string })
  else if (event === 'tanya') askTab(data as Question | null)
  else if (event === 'kabar') { const { icon, text, open } = data as { icon: string; text: string; open: string | null }; toast(icon, text, open) }
  else if (event === 'terjemahkan') translate()
  else if (event === 'profil') newProfile()
})
addEventListener('contextmenu', (e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault() })
// Pagi berganti siang tanpa menunggu peristiwa lain.
setInterval(render, 300_000)
root.classList.add(...(isMac ? ['macos'] : []))
// Jawabannya bisa tiba setelah kabar yang lebih baru; kabar itu tidak boleh tertimpa.
void call<WindowState>('ready').then((now) => { if (!s) { s = now; render() } })
