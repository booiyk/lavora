import { ENGINES } from '../shared/engines.ts'
import { SCENES } from '../shared/scenes.ts'
import type { PageBoot, Permission, Profiles, SavedPassword, Settings } from '../shared/types.ts'
import { h } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { call, on } from './bridge.ts'
import { importer } from './impor.ts'
import { frame, main } from './kerangka.ts'
import { terminalLook } from './konsol.ts'
import { drawKeys, engines, profiles, shortcuts } from './pelengkap.ts'
import { updateRow } from './pembaruan.ts'

frame()
const body = h('div')
main.append(h('div', { cls: 'atas' }, h('h1', {}, 'Pengaturan')), body)

const set = (patch: Partial<Settings>): void => void call('settings', patch)

function item(title: string, detail: string | null, control: HTMLElement): HTMLElement {
  control.setAttribute('aria-label', title)
  return h('div', { cls: 'atur' }, h('b', {}, title), control, detail ? h('small', {}, detail) : null)
}

function pick<K extends keyof Settings>(s: Settings, key: K, options: [string, string][]): HTMLSelectElement {
  const el = h('select', { id: key }, ...options.map(([v, label]) => h('option', { value: v }, label)))
  el.value = String(s[key])
  el.addEventListener('change', () => set({ [key]: el.value }))
  return el
}

function toggle(s: Settings, key: keyof Settings): HTMLInputElement {
  const el = h('input', { cls: 'sakelar', type: 'checkbox', id: key, checked: Boolean(s[key]) })
  el.addEventListener('change', () => set({ [key]: el.checked }))
  return el
}

/** Daftar situs yang dikecualikan, masing-masing bisa dihapus. */
function sites(s: Settings, key: 'awakeSites' | 'allowedSites' | 'neverSave', title: string): HTMLElement[] {
  return s[key].length ? [h('h3', {}, title), h('div', { cls: 'keping' }, ...s[key].map((host) =>
    h('button', { cls: 'tombol', type: 'button', title: `Hapus ${host} dari daftar`, onclick: () => set({ [key]: s[key].filter((x) => x !== host) }) }, host, icon('close', 13))))] : []
}

const KINDS: Record<number, string> = { 1: 'mikrofon', 2: 'kamera', 3: 'lokasi', 4: 'notifikasi', 5: 'sensor', 6: 'papan klip', 7: 'unduhan beruntun', 8: 'berkas', 9: 'putar otomatis', 10: 'fon', 11: 'MIDI', 12: 'pengaturan jendela' }
function permissions(all: Permission[]): HTMLElement[] {
  return [h('h2', {}, 'Izin situs'), all.length
    ? h('div', {}, ...all.map((p) => item(place(p.origin), `${p.allowed ? 'Diizinkan' : 'Ditolak'}: ${KINDS[p.kind] ?? 'lainnya'}`,
      h('button', { cls: 'tombol', type: 'button', onclick: async () => { await call('permission-forget', { kind: p.kind, origin: p.origin }); void draw() } }, 'Cabut'))))
    : h('p', { cls: 'pudar' }, 'Belum ada situs yang diberi atau ditolak izinnya.')]
}

const place = (origin: string): string => origin.replace(/^https?:\/\/|:443$|\/$/g, '')
let doomed = { id: 0, until: 0 }
const secretNote = h('p', { cls: 'pudar', role: 'status' })
function passwords(all: SavedPassword[]): HTMLElement[] {
  const act = (label: string, name: string, run: () => void): HTMLElement => h('button', { cls: 'tombol', type: 'button', 'aria-label': `${label} kata sandi ${name}`, onclick: run }, label)
  return [h('h2', {}, 'Kata sandi tersimpan'), ...(all.length ? [h('div', { id: 'kata-sandi' }, ...all.map((p) => {
    const name = `${p.user} di ${place(p.origin)}`
    // Hapus meminta tekan dua kali, karena kata sandinya tidak bisa dikembalikan. Halaman ini bisa digambar ulang di antaranya.
    const sure = doomed.id === p.id && Date.now() < doomed.until
    const remove = act(sure ? 'Yakin?' : 'Hapus', name, () => {
      if (doomed.id !== p.id || Date.now() > doomed.until) {
        doomed = { id: p.id, until: Date.now() + 5000 }
        setTimeout(() => void draw(), 5100)
        return void draw()
      }
      void call('password-delete', p.id).then(() => { secretNote.textContent = `Kata sandi ${name} dihapus.`; return draw() })
    })
    remove.id = `hapus-sandi-${p.id}`
    remove.classList.add('bahaya')
    return h('div', { cls: 'atur' }, h('b', {}, place(p.origin)), h('div', { cls: 'baris' }, act('Salin', name, () => void call('password-copy', p.id)), remove), h('small', {}, p.user || 'Tanpa nama pengguna'))
  }))] : [h('p', { cls: 'pudar' }, 'Belum ada. Lavora menawarkannya setelah Anda masuk ke sebuah situs.')]), secretNote]
}

const status = h('p', { cls: 'pudar', role: 'status' })
const range = h('select', { id: 'rentang', 'aria-label': 'Rentang riwayat' }, ...[['hour', 'Satu jam terakhir'], ['day', '24 jam terakhir'], ['week', '7 hari terakhir'], ['all', 'Semua riwayat']]
  .map(([v, t]) => h('option', { value: v }, t!)))
const box = (id: string, label: string, on: boolean): HTMLLabelElement => h('label', {}, h('input', { type: 'checkbox', id, checked: on }), label)
const wipe = h('button', { cls: 'tombol bahaya', type: 'button', id: 'hapus-data' }, 'Hapus data')
const checks = h('div', { cls: 'centang' },
  box('d-history', 'Riwayat penjelajahan dan tab yang baru ditutup', true), box('d-sites', 'Cookie, data situs, cache, dan kata sandi tersimpan (Anda akan keluar dari semua situs)', false),
  box('d-downloads', 'Daftar unduhan (berkasnya tetap ada)', false))
wipe.addEventListener('click', async () => {
  const on = (id: string): boolean => checks.querySelector<HTMLInputElement>('#d-' + id)!.checked
  const what = { history: on('history'), sites: on('sites'), downloads: on('downloads') }
  if (!Object.values(what).some(Boolean)) { status.textContent = 'Pilih dulu data yang ingin dihapus.'; return }
  wipe.disabled = true
  await call('clear-data', { range: range.value, ...what })
  wipe.disabled = false
  status.textContent = 'Data terpilih sudah dihapus.'
})
const dataSection = h('section', { id: 'data' }, h('h2', {}, 'Data penjelajahan'),
  h('p', { cls: 'pudar' }, 'Rentang waktu berlaku untuk riwayat. Pilihan lain dihapus seluruhnya. Untuk satu situs saja, buka situsnya, lalu ketuk gembok di kolom alamat.'), range, checks, h('div', { cls: 'baris' }, wipe, status))

const importBox = importer()

async function draw(): Promise<void> {
  const [{ settings: s, platform, update, ownPasswords }, isDefault, use, people, shells] =
    await Promise.all([call<PageBoot>('boot'), call<boolean>('default-browser'), call<{ tabs: number; live: number }>('memory'), call<Profiles>('profiles'), call<{ id: string; name: string }[]>('shells')])
  const [allowed, secrets] = await Promise.all([call<Permission[]>('permissions'), ownPasswords ? call<SavedPassword[]>('passwords') : []])
  const windows = platform === 'windows'
  const focused = document.activeElement?.id
  const make = h('button', { cls: 'tombol', type: 'button', disabled: isDefault, onclick: async () => { await call('set-default-browser'); setTimeout(draw, 1500) } },
    isDefault ? 'Sudah utama' : 'Jadikan utama')
  const scene = (id: string, label: string, image: string): HTMLElement =>
    h('button', { type: 'button', 'aria-pressed': String(s.scene === id), onclick: () => set({ scene: id }) }, h('img', { src: `/_/assets/scenes/${image}-kecil.webp`, alt: '' }), h('span', {}, label))
  body.replaceChildren(
    h('h2', {}, 'Umum'),
    item('Mesin pencari', 'Dipakai saat Anda mengetik kata, bukan alamat.', pick(s, 'engine', [...ENGINES, ...s.engines].map((e) => [e.id, e.name]))),
    ...engines(s, () => void draw()),
    item('Saat Lavora dibuka', 'Tab yang disematkan selalu ikut terbuka.', pick(s, 'startup', [['start', 'Halaman tab baru'], ['restore', 'Lanjutkan tab terakhir']])),
    item('Peramban utama', platform === 'windows' ? 'Windows akan membuka Setelan. Pilih Lavora di sana.' : 'Tautan dari aplikasi lain akan terbuka di Lavora.', make),
    item('Periksa ejaan', 'Berlaku untuk tab yang dibuka setelah ini. Bahasanya mengikuti sistem.', toggle(s, 'spellcheck')),
    h('h2', {}, 'Impor'), importBox,
    h('h2', {}, 'Pintasan papan ketik'), shortcuts,
    ...profiles(people, () => void draw()),
    h('h2', {}, 'Memori dan kecepatan'),
    item('Tidurkan tab yang ditinggalkan', 'Tab tidur tidak memakai memori. Saat dibuka lagi, halamannya dimuat ulang di posisi terakhir. Tab yang bersuara, berisi tulisan yang belum dikirim, atau boleh menampilkan notifikasi tidak ditidurkan.',
      pick(s, 'memory', [['otomatis', 'Otomatis'], ['hemat', 'Sehemat mungkin'], ['mati', 'Jangan tidurkan']])),
    item(use.tabs ? `${use.live} dari ${use.tabs} tab situs sedang aktif` : 'Belum ada situs yang terbuka', null,
      h('button', { cls: 'tombol', type: 'button', id: 'tidurkan', disabled: use.live < 1, onclick: async () => { await call('rest-all'); setTimeout(draw, 700) } }, 'Tidurkan sekarang')),
    ...sites(s, 'awakeSites', 'Tidak pernah ditidurkan'),
    item('Blokir iklan dan pelacak', 'Halaman lebih cepat dan lebih ringan. Bila sebuah situs jadi bermasalah, matikan hanya untuk situs itu lewat ikon gembok.', toggle(s, 'blockAds')),
    ...sites(s, 'allowedSites', 'Iklan diizinkan di'),
    h('h2', {}, 'Tampilan'),
    item('Ciutkan bilah sisi', 'Hanya ikon yang tampil, sehingga halaman mendapat lebih banyak tempat.', toggle(s, 'compact')),
    item('Tema', null, pick(s, 'theme', [['system', 'Ikuti sistem'], ['light', 'Terang'], ['dark', 'Gelap']])),
    item('Penanda di bilah sisi', 'Tampil di atas daftar tab. Geser tepi bilah untuk mengubah lebarnya.', toggle(s, 'bookmarksOpen')),
    h('h3', {}, 'Latar halaman tab baru'),
    h('div', { cls: 'foto-kecil' }, scene('ikuti-jam', 'Ikuti jam', 'padar'), ...SCENES.map((x) => scene(x.id, `${x.place}, ${x.period}`, x.id))),
    ...(s.hiddenSites.length ? [item(`${s.hiddenSites.length} situs disembunyikan`, 'Situs ini tidak muncul di halaman tab baru.', h('button', { cls: 'tombol', type: 'button', onclick: () => set({ hiddenSites: [] }) }, 'Tampilkan lagi'))] : []),
    h('h2', {}, 'Terminal'),
    item('Shell', 'Dipakai untuk terminal baru. Isinya sama dengan yang ada di Terminal komputer Anda.', pick(s, 'terminalShell', [['', `Bawaan (${shells[0]?.name ?? 'sistem'})`], ...shells.map((x): [string, string] => [x.id, x.name])])),
    ...terminalLook(s, item, set, () => void draw()),
    h('h2', {}, 'Unduhan'),
    item('Folder unduhan', s.downloadDir || 'Folder unduhan dari sistem', h('div', { cls: 'baris' },
      ...(s.downloadDir ? [h('button', { cls: 'tombol', type: 'button', onclick: () => set({ downloadDir: '' }) }, 'Pakai bawaan')] : []),
      h('button', { cls: 'tombol', type: 'button', onclick: () => call('download-folder') }, 'Ganti…'))),
    h('h2', {}, 'Keamanan'),
    item('Selalu pakai sambungan terenkripsi', 'Alamat http dicoba lewat https dulu. Bila situsnya tidak mendukung, Anda bisa memilih untuk tetap membukanya.', toggle(s, 'httpsOnly')),
    ...(windows ? [
      item('Peringatkan situs berbahaya', 'Alamat yang Anda buka diperiksa oleh Microsoft SmartScreen, jadi Microsoft menerima alamat itu.', toggle(s, 'warnUnsafe'))] : []),
    ...(windows || ownPasswords ? [item('Tawarkan menyimpan kata sandi', windows ? 'Disimpan terenkripsi oleh Windows di komputer ini saja.' : 'Disimpan terenkripsi di Mac ini saja. Kuncinya dijaga oleh Keychain.', toggle(s, 'passwords'))] : []),
    ...(ownPasswords ? [...sites(s, 'neverSave', 'Kata sandi tidak pernah disimpan untuk'), ...passwords(secrets)] : []),
    ...permissions(allowed),
    dataSection,
    h('h2', {}, 'Pembaruan'),
    item('Periksa versi baru otomatis', 'Lavora bertanya ke GitHub setelah dibuka dan tiap empat jam.', toggle(s, 'autoUpdate')), updateRow(update))
  void drawKeys()
  if (focused) document.getElementById(focused)?.focus()
}
on((e) => { if (e === 'refresh') void draw() })
addEventListener('focus', () => void draw())
const jump = (): void => { if (location.hash === '#data') dataSection.scrollIntoView() }
on((e) => { if (e === 'lompat') dataSection.scrollIntoView() })
void draw().then(jump)
