import changelog from '../../content/changelog.json'
import { SCENES } from '../shared/scenes.ts'
import type { PageBoot } from '../shared/types.ts'
import { h } from '../lib/dom.ts'
import { call, on } from './bridge.ts'
import { frame, isoDate, main } from './kerangka.ts'
import { updateRow } from './pembaruan.ts'

frame()
main.classList.add('naskah')
const update = h('div')
const info = h('dl')
const version = h('p', { cls: 'pudar' })
version.style.margin = '4px 0 0'
main.append(
  h('div', { cls: 'kepala-info' }, h('img', { src: '/_/assets/ikon.svg', alt: '' }), h('div', {}, h('h1', {}, 'Lavora'), version)), update,
  h('h2', {}, 'Catatan perubahan'),
  ...changelog.flatMap((r) => [
    h('h3', {}, `${r.version}, ${isoDate(r.date)}`), h('p', {}, r.title),
    ...r.changes.flatMap((c) => [h('p', { cls: 'pudar' }, c.kind), h('ul', {}, ...c.items.map((i) => h('li', {}, i)))])
  ]),
  h('h2', {}, 'Rincian versi'), info,
  h('h2', {}, 'Layar terminal'), h('p', { cls: 'pudar' }, 'xterm.js, hak cipta para penulis xterm.js, lisensi MIT. Warna Solarized oleh Ethan Schoonover, Dracula oleh Dracula Theme, dan Nord oleh Sven Greb, semuanya berlisensi MIT.'),
  h('h2', {}, 'Ikon'), h('p', { cls: 'pudar' }, 'Fluent UI System Icons, hak cipta Microsoft Corporation, lisensi MIT.'),
  h('h2', {}, 'Foto'), h('p', { cls: 'pudar' }, 'Semua foto memakai Lisensi Unsplash. Terima kasih kepada para fotografernya.'),
  h('ul', {}, ...SCENES.map((s) => h('li', {}, h('a', { href: s.source }, `${s.place}, ${s.region}`), ` oleh ${s.photographer}`))))

const ENGINE = { macos: 'WebKit', windows: 'WebView2 (Chromium)', linux: 'WebKitGTK' }
const SYSTEM = { macos: 'Mac', windows: 'Windows', linux: 'Linux' }
async function draw(): Promise<void> {
  const boot = await call<PageBoot>('boot')
  version.textContent = `Versi ${boot.version}`
  update.replaceChildren(updateRow(boot.update))
  const rows: [string, string][] = [['Lavora', boot.version], ['Mesin web', `${ENGINE[boot.platform]} ${boot.engine}`], ['Sistem', `${SYSTEM[boot.platform]} (${boot.arch})`]]
  info.replaceChildren(...rows.flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, v)]),
    ...(boot.repo ? [h('dt', {}, 'Semua rilis'), h('dd', {}, h('a', { href: `https://github.com/${boot.repo}/releases` }, `github.com/${boot.repo}`))] : []),
    ...(boot.report ? [h('dt', {}, 'Ada yang salah?'), h('dd', {}, h('a', { href: boot.report }, 'Laporkan masalah'))] : []))
}
on((e) => { if (e === 'refresh') void draw() })
void draw()
