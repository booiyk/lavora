import { COLOR_CHOICES, fontStack, installed, KNOWN_FONTS, palette } from '../shared/konsol.ts'
import type { Settings } from '../shared/types.ts'
import { h } from '../lib/dom.ts'

const OTHER = '?'
let fonts: string[] | undefined
/** Mencari font memakan sekitar 8 md tiap nama, jadi dicicil setelah halamannya tampil. */
async function findFonts(done: () => void): Promise<void> {
  fonts = []
  const all: string[] = []
  for (const name of KNOWN_FONTS) {
    await new Promise((ok) => setTimeout(ok))
    if (installed(name)) all.push(name)
  }
  fonts = all
  done()
}
/** Pengguna memilih "Font lain…" dan belum menuliskan namanya. */
let naming = false

function choose(id: string, value: string, options: [string, string][], run: (value: string) => void): HTMLSelectElement {
  const el = h('select', { id }, ...options.map(([v, label]) => h('option', { value: v }, label)))
  el.value = value
  el.addEventListener('change', () => run(el.value))
  return el
}

/** Font, ukuran huruf, dan warna terminal, beserta contohnya. */
export function terminalLook(s: Settings, item: (title: string, detail: string | null, control: HTMLElement) => HTMLElement, set: (patch: Partial<Settings>) => void, redraw: () => void): HTMLElement[] {
  if (!fonts) void findFonts(redraw)
  const mine = s.terminalFont
  const all = [...(!mine || fonts?.includes(mine) ? [] : [mine]), ...fonts ?? []]
  const font = choose('terminalFont', naming ? OTHER : mine, [['', 'Bawaan'], ...all.map((f): [string, string] => [f, f]), [OTHER, 'Font lain…']], (v) => {
    naming = v === OTHER
    if (naming) redraw()
    else set({ terminalFont: v })
  })
  const name = h('input', { cls: 'kolom', id: 'nama-font', type: 'text', value: mine, maxlength: 60, placeholder: 'Misalnya MesloLGS NF', spellcheck: 'false', autocomplete: 'off' })
  name.addEventListener('change', () => { naming = false; set({ terminalFont: name.value.trim() }); redraw() })
  const missing = !!mine && !installed(mine)

  const dark = s.theme === 'dark' || (s.theme === 'system' && matchMedia('(prefers-color-scheme: dark)').matches)
  const { theme: t } = palette(s.terminalColors, dark)
  const ink = (color: string | undefined, text: string): HTMLElement => h('span', { style: `color:${color}` }, text)
  const sample = h('pre', { cls: 'contoh', 'aria-label': 'Contoh tampilan terminal', style: `background:${t.background};color:${t.foreground};font:${s.terminalSize}px/1.45 ${fontStack(mine)}` },
    ink(t.cyan, '~/proyek'), ' ', ink(t.green, '$'), ' ls\n', ink(t.blue, 'gambar'), '  catatan.md  ', ink(t.green, 'mulai.sh'), '\n', ink(t.red, 'galat'), '  ', ink(t.yellow, 'peringatan'), '  ', ink(t.magenta, '0O 1lI'))

  const sizes = [...new Set([10, 11, 12, 13, 14, 15, 16, 18, 20, 24, s.terminalSize])].sort((a, b) => a - b)
  return [
    item('Font', missing ? `${mine} tidak ditemukan di komputer ini, jadi font bawaan yang dipakai.` : null, font),
    ...(naming ? [item('Nama font', 'Tulis persis seperti namanya di komputer Anda.', name)] : []),
    item('Ukuran huruf', 'Bisa juga diubah dari terminal dengan pintasan perbesar dan perkecil.', choose('terminalSize', String(s.terminalSize), sizes.map((n) => [String(n), String(n)]), (v) => set({ terminalSize: Number(v) }))),
    item('Warna', null, choose('terminalColors', s.terminalColors, COLOR_CHOICES, (v) => set({ terminalColors: v }))),
    sample
  ]
}
