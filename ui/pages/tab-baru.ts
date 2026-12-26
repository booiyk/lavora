import { ENGINES } from '../shared/engines.ts'
import { periodAt, sceneFor, SCENES } from '../shared/scenes.ts'
import type { PageBoot } from '../shared/types.ts'
import type { SuggestReply } from '../shared/suggest.ts'
import { h, siteIcon } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { Omnibox, suggestionRow } from '../lib/omnibox.ts'
import { call, on } from './bridge.ts'

interface Start {
  sites: { url: string; title: string; host: string }[]
  openTabs: number
  resume: number
}

let boot: PageBoot
const photo = h('div', { id: 'foto' })
const headline = h('h1')
const input = h('input', { type: 'text', spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Cari di web atau di tab Anda', autofocus: true })
const results = h('div', { id: 'hasil', role: 'listbox', hidden: true })
const engineButton = h('button', { id: 'mesin', type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false', onclick: () => showEngines(!!engineMenu.hidden) })
const engineMenu = h('div', { id: 'pilih-mesin', role: 'menu', 'aria-label': 'Mesin pencari', hidden: true })
const go = h('button', { id: 'cari-sekarang', type: 'button', title: 'Cari', 'aria-label': 'Cari', onclick: () => { if (input.value.trim()) void call('navigate', input.value.trim()) } }, icon('forward', 20))
const search = h('div', { id: 'cari' }, h('div', { cls: 'kolom-cari' }, engineButton, input, go), results, engineMenu)
const sites = h('nav', { id: 'situs-sering', 'aria-label': 'Sering dibuka' })
const credit = h('div', { id: 'sumber' })
const actions = h('div', { id: 'aksi' })
const picker = h('div', { id: 'pilih', hidden: true, role: 'dialog', 'aria-label': 'Pilih latar' })
document.body.append(photo, h('main', {}, headline, search, sites), h('footer', {}, credit, actions), picker)

const omni = new Omnibox(input, {
  fetch: (q) => call<SuggestReply>('suggest', q),
  render: (rows, selected) => {
    results.hidden = !rows.length
    document.body.classList.toggle('mencari', rows.length > 0)
    results.replaceChildren(...rows.map((row, i) =>
      suggestionRow(row, i === selected, (background) => call('choose', { row, background }))))
  },
  select: (n) => [...results.children].forEach((el, i) => el.setAttribute('aria-selected', String(i === n))),
  choose: (row, background) => void call('choose', { row, background }),
  submit: (text) => void call('navigate', text),
  cancel: clear
})

function clear(): void {
  input.value = ''
  omni.reset()
  results.hidden = true
  document.body.classList.remove('mencari')
}

// Mesin pencari, bisa diganti tanpa membuka Pengaturan

function showEngines(open: boolean): void {
  if (open) clear()
  engineMenu.hidden = !open
  engineButton.setAttribute('aria-expanded', String(open))
  if (open) engineMenu.querySelector<HTMLElement>('[aria-checked=true]')?.focus()
  else if (engineMenu.contains(document.activeElement)) input.focus()
}
function drawEngines(): void {
  const all = [...ENGINES.map((e) => ({ id: e.id, name: e.name, url: `https://${e.host}/` })), ...boot.settings.engines.map((e) => ({ id: e.id, name: e.name, url: e.url }))]
  const now = all.find((e) => e.id === boot.settings.engine) ?? all[0]!
  engineButton.replaceChildren(siteIcon(now.url, undefined, 20), h('span', {}, now.name), icon('down', 12))
  engineButton.title = `Mencari dengan ${now.name}. Klik untuk mengganti.`
  input.placeholder = 'Cari di web atau di tab Anda'
  engineMenu.replaceChildren(...all.map((e) => h('button', { type: 'button', role: 'menuitemradio', 'aria-checked': String(e === now), onclick: () => { showEngines(false); input.focus(); void call('settings', { engine: e.id }) } },
    siteIcon(e.url, undefined, 20), h('span', {}, e.name), e === now ? icon('check', 16) : null)))
}
engineMenu.addEventListener('keydown', (e) => {
  const rows = [...engineMenu.querySelectorAll<HTMLElement>('button')]
  const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
  if (step) rows[(rows.indexOf(document.activeElement as HTMLElement) + step + rows.length) % rows.length]?.focus()
  else if (e.key === 'Escape') showEngines(false)
  else return
  e.preventDefault()
  e.stopPropagation()
})

/** "www.tokopedia.com" menjadi "tokopedia", "mail.google.com" menjadi "mail.google". */
const brand = (host: string): string =>
  /^[\d.:[\]]+$/.test(host) ? host : host.replace(/^www\./, '').replace(/(?<=.)(\.(co|com|go|ac|or|web|sch|net|org))?\.[a-z]{2,}$/, '')

const pill = (name: string, label: string, run: () => void): HTMLElement => h('button', { type: 'button', cls: 'pil', onclick: run }, icon(name, 17), label)

/** Foto selebar jendela, jadi menyambung dengan bilah sisi dan tetap di tempat saat layar dibelah. */
function around([left, right]: [number, number]): void {
  document.documentElement.style.setProperty('--kiri', left + 'px')
  document.documentElement.style.setProperty('--kanan', right + 'px')
}

async function draw(): Promise<void> {
  const [b, start] = await Promise.all([call<PageBoot>('boot'), call<Start>('start')])
  boot = b
  around(b.around)
  document.body.classList.toggle('privat', b.private)
  drawEngines()

  if (!b.private) {
    const scene = sceneFor(new Date(), b.settings.scene)
    photo.style.backgroundImage = `url("/_/assets/scenes/${scene.id}.webp")`
    photo.style.backgroundPosition = scene.focus
    headline.replaceChildren(`Selamat ${periodAt(new Date().getHours())}`, h('br'), `dari ${scene.place}`)
    credit.replaceChildren(h('strong', {}, `${scene.place}, ${scene.region}`), h('a', { href: scene.source, title: 'Lihat foto ini di Unsplash' }, `Foto oleh ${scene.photographer}`))
  } else {
    photo.style.backgroundImage = ''
    headline.textContent = 'Jendela privat'
    credit.replaceChildren(h('span', {}, 'Riwayat dan cookie dibuang saat jendela privat terakhir ditutup. Situs dan penyedia internet tetap bisa melihat kunjungan Anda.'))
  }

  sites.replaceChildren(...start.sites.map((s) => {
    const name = brand(s.host)
    const hide = h('button', { cls: 'sembunyi', type: 'button', title: `Jangan tampilkan ${name}`, 'aria-label': `Jangan tampilkan ${name}` }, icon('close', 13))
    hide.addEventListener('click', () => call('settings', { hiddenSites: [...boot.settings.hiddenSites, s.host] }))
    return h('div', { cls: 'pintas' }, h('a', { href: s.url, title: s.title }, h('span', { cls: 'pintas-ikon' }, siteIcon(s.url, undefined, 28)), h('span', { cls: 'nama' }, name)), hide)
  }))

  actions.replaceChildren(
    ...(start.resume ? [pill('restore', `Lanjutkan ${start.resume} tab terakhir`, () => call('resume'))] : []),
    ...(start.openTabs ? [pill('tabs', `${start.openTabs} tab terbuka`, () => call('tabs'))] : []),
    ...(b.private ? [] : [pill('image', 'Ganti latar', togglePicker)]))
  drawPicker()
}

function togglePicker(): void {
  picker.hidden = !picker.hidden
  if (!picker.hidden) picker.querySelector('button')?.focus()
}

function drawPicker(): void {
  const now = boot.settings.scene
  const choice = (id: string, label: string, image: string | null): HTMLElement => {
    const el = h('button', { type: 'button', 'aria-pressed': String(now === id), onclick: () => call('settings', { scene: id }) },
      image ? h('img', { src: `/_/assets/scenes/${image}-kecil.webp`, alt: '', loading: 'lazy' }) : h('span', { cls: 'otomatis' }, icon('clock', 24)), h('span', {}, label))
    return el
  }
  picker.replaceChildren(choice('ikuti-jam', 'Ikuti jam', null),
    ...SCENES.map((s) => choice(s.id, `${s.place}, ${s.period}`, s.id)))
}

addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !picker.hidden) { picker.hidden = true; input.focus() }
  // Ketikan di mana pun pada halaman ini langsung masuk ke pencarian.
  else if (document.activeElement === document.body && e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey) input.focus()
})
addEventListener('mousedown', (e) => {
  const at = e.target as HTMLElement
  if (!picker.hidden && !at.closest('#pilih') && !at.closest('#aksi')) picker.hidden = true
  if (!at.closest('#pilih-mesin, #mesin') && !engineMenu.hidden) showEngines(false)
  if (!at.closest('#cari') && !results.hidden) clear()
})

on((event, data) => {
  if (event === 'refresh') void draw()
  if (event === 'tampil') { clear(); showEngines(false); void draw(); input.focus() }
  if (event === 'fokus') { input.focus(); input.select() }
  if (event === 'sekitar') around(data as [number, number])
})
// Pergantian pagi ke siang tidak menunggu tab dibuka ulang.
setInterval(() => { if (!document.hidden) void draw() }, 300_000)
void draw().then(() => input.focus())
