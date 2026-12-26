import type { OwnEngine } from '../shared/engines.ts'
import type { Profiles, Settings, ShortcutInfo } from '../shared/types.ts'
import { button, h, isMac } from '../lib/dom.ts'
import { icon } from '../lib/icons.ts'
import { keyFrom, showKey } from '../lib/pintasan.ts'
import { call } from './bridge.ts'

const set = (patch: Partial<Settings>): void => void call('settings', patch)

// Mesin pencari sendiri

let adding = false
/** Daftar mesin pencari tambahan dan formulirnya. */
export function engines(s: Settings, redraw: () => void): HTMLElement[] {
  const rows = s.engines.map((e) => h('div', { cls: 'lajur mesin' }, h('b', {}, e.name), h('small', {}, e.key ? `Ketik "${e.key} " lalu kata pencarian` : e.url),
    button(`Hapus ${e.name}`, 'trash', () => set({ engines: s.engines.filter((x) => x.id !== e.id) }))))
  if (!adding) return [...rows, h('button', { cls: 'tombol sela', type: 'button', id: 'tambah-mesin', onclick: () => { adding = true; redraw() } }, icon('plus', 16), 'Tambah mesin pencari')]
  const name = h('input', { cls: 'kolom', required: true, maxlength: '40', placeholder: 'YouTube', 'aria-label': 'Nama', id: 'mesin-nama' })
  const url = h('input', { cls: 'kolom', required: true, placeholder: 'https://www.youtube.com/results?search_query=%s', 'aria-label': 'Alamat pencarian', id: 'mesin-alamat', spellcheck: 'false' })
  const word = h('input', { cls: 'kolom', maxlength: '20', placeholder: 'yt', 'aria-label': 'Kata kunci', id: 'mesin-kunci', spellcheck: 'false' })
  const form = h('form', { cls: 'isian' }, h('label', {}, 'Nama', name), h('label', {}, 'Kata kunci, boleh kosong', word), h('label', { cls: 'lebar' }, 'Alamat pencarian, dengan %s di tempat kata yang dicari', url),
    h('div', { cls: 'baris' }, h('button', { cls: 'tombol utama', type: 'submit' }, 'Simpan'), h('button', { cls: 'tombol', type: 'button', onclick: () => { adding = false; redraw() } }, 'Batal')))
  form.addEventListener('input', () => { url.setCustomValidity(''); word.setCustomValidity('') })
  form.addEventListener('submit', async (e) => {
    e.preventDefault()
    const key = word.value.trim()
    const fail = (el: HTMLInputElement, why: string): void => { el.setCustomValidity(why); el.reportValidity() }
    if (/\s/.test(key)) return fail(word, 'Kata kunci tidak boleh berisi spasi.')
    if (key && s.engines.some((x) => x.key.toLowerCase() === key.toLowerCase())) return fail(word, 'Kata kunci ini sudah dipakai.')
    const own: OwnEngine = { id: `sendiri-${Date.now()}`, name: name.value.trim(), url: url.value.trim(), key }
    const now = await call<Settings>('settings', { engines: [...s.engines, own] })
    if (!now.engines.some((x) => x.id === own.id)) return fail(url, 'Alamat harus diawali https:// dan berisi %s setelah nama situsnya.')
    adding = false
    redraw()
  })
  setTimeout(() => { if (!form.contains(document.activeElement)) name.focus() })
  return [...rows, form]
}

// Pintasan

const keyList = h('div')
const keyNote = h('p', { cls: 'pudar', role: 'status' })
export const shortcuts = h('details', { id: 'pintasan' }, h('summary', {}, 'Lihat dan ubah pintasan'),
  h('p', { cls: 'pudar' }, `Klik sebuah pintasan, lalu tekan tombol penggantinya. Backspace mengosongkannya, Esc membatalkan.`), keyNote, keyList)
shortcuts.addEventListener('toggle', () => { if (shortcuts.open) void drawKeys() })

let stop: (() => void) | null = null
export async function drawKeys(): Promise<void> {
  if (!shortcuts.open || stop) return
  const all = await call<ShortcutInfo[]>('keys')
  if (stop) return
  keyList.replaceChildren(...all.map((k) => {
    const el = h('button', { cls: 'tombol pintas-tombol', type: 'button', 'aria-label': `Pintasan ${k.label}`, id: 'k-' + k.cmd, onclick: () => record(el, k, all) }, showKey(k.accel) || 'Tidak ada')
    return h('div', { cls: 'lajur' }, h('span', { cls: 'isi' }, k.label), k.own ? button('Kembalikan bawaan', 'restore', () => save(k.cmd, null, '')) : null, el)
  }))
}
async function save(cmd: string, accel: string | null, note: string): Promise<void> {
  const ok = await call<boolean>('key-set', { cmd, accel })
  keyNote.textContent = ok ? note : `Pakai huruf, angka, atau tombol F bersama ${isMac ? '⌘, ⌃, atau ⌥' : 'Ctrl atau Alt (bukan keduanya sekaligus)'}.`
  await drawKeys()
  document.getElementById('k-' + cmd)?.focus()
}
function record(el: HTMLButtonElement, k: ShortcutInfo, all: ShortcutInfo[]): void {
  stop?.()
  void call('key-listen', true)
  el.textContent = 'Tekan tombol…'
  el.classList.add('rekam')
  const end = (): void => {
    removeEventListener('keydown', press, true)
    el.removeEventListener('blur', cancel)
    clearTimeout(timer)
    stop = null
  }
  const cancel = (): void => { end(); void call('key-listen', false).then(drawKeys) }
  const press = (e: KeyboardEvent): void => {
    e.preventDefault()
    e.stopPropagation()
    if (e.key === 'Escape') return cancel()
    const accel = e.key === 'Backspace' && !e.metaKey && !e.ctrlKey ? '' : keyFrom(e)
    if (accel === null) return
    end()
    const other = accel ? all.find((x) => x.accel === accel && x.cmd !== k.cmd) : undefined
    void save(k.cmd, accel, other ? `${showKey(accel)} sebelumnya milik "${other.label}", yang sekarang tidak punya pintasan.` : '')
  }
  // Rust menyalakan lagi pintasan setelah 12 detik; layar ini berhenti lebih dulu.
  const timer = setTimeout(cancel, 11_000)
  addEventListener('keydown', press, true)
  el.addEventListener('blur', cancel)
  el.focus()
  stop = end
}

// Profil

const profileNote = h('p', { cls: 'pudar', role: 'status' })
const profileName = h('input', { cls: 'kolom', maxlength: '30', placeholder: 'Misalnya Kerja', 'aria-label': 'Nama profil baru', id: 'profil-nama' })
let sure = ''
export function profiles(p: Profiles, redraw: () => void): HTMLElement[] {
  const row = (id: string, name: string): HTMLElement => h('div', { cls: 'lajur' }, icon('orang', 18), h('span', { cls: 'isi' }, name),
    id === p.here ? h('small', { cls: 'pudar' }, 'Sedang dipakai') : h('button', { cls: 'tombol', type: 'button', onclick: () => call('profile-open', id) }, 'Buka'),
    id && id !== p.here ? h('button', { cls: 'tombol bahaya', type: 'button', onclick: async () => {
      if (sure !== id) { sure = id; profileNote.textContent = `Riwayat, penanda, dan akun di profil "${name}" akan hilang selamanya. Klik sekali lagi untuk menghapusnya.`; return redraw() }
      sure = ''
      profileNote.textContent = await call<string | null>('profile-delete', id) ?? `Profil "${name}" dihapus.`
      redraw()
    } }, sure === id ? 'Ya, hapus' : 'Hapus') : null)
  const form = h('form', { cls: 'baris tambah-profil' }, profileName, h('button', { cls: 'tombol', type: 'submit' }, 'Buat dan buka'))
  form.addEventListener('submit', async (e) => {
    e.preventDefault()
    if (!profileName.value.trim()) return profileName.focus()
    const id = await call<string | null>('profile-new', profileName.value)
    profileNote.textContent = id ? '' : 'Profil belum bisa dibuat. Hapus dulu profil yang tidak dipakai.'
    if (id) profileName.value = ''
    redraw()
  })
  return [h('h2', {}, 'Profil'), h('p', { cls: 'pudar' }, 'Tiap profil punya akun, riwayat, penanda, dan pengaturan sendiri, misalnya untuk memisahkan kerja dan pribadi. Profil yang tidak dibuka tidak memakai memori.'),
    row('', 'Utama'), ...p.all.map((x) => row(x.id, x.name)), profileNote, p.supported ? form : h('p', { cls: 'pudar' }, 'Profil baru membutuhkan macOS 14 atau lebih baru.')]
}
