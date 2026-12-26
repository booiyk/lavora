import { ENGINES } from '../shared/engines.ts'
import type { PageBoot, Settings } from '../shared/types.ts'
import { h } from '../lib/dom.ts'
import { call } from './bridge.ts'
import { importer } from './impor.ts'

const set = (patch: Partial<Settings>): Promise<unknown> => call('settings', patch)
const panel = h('main')
document.body.append(h('div', { cls: 'foto' }), panel)

function safety(s: Settings): HTMLElement {
  const box = h('input', { type: 'checkbox', checked: s.warnUnsafe })
  box.addEventListener('change', () => void set({ warnUnsafe: box.checked }))
  return h('label', { cls: 'jaga' }, box, h('span', {}, 'Peringatkan situs berbahaya. Alamat yang Anda buka diperiksa oleh Microsoft SmartScreen.'))
}

async function draw(): Promise<void> {
  const [{ settings: s, platform }, isDefault] = await Promise.all([call<PageBoot>('boot'), call<boolean>('default-browser')])
  const defaultNote = h('span', { cls: 'catatan', role: 'status' }, isDefault ? 'Lavora sudah menjadi peramban utama.' : '')
  panel.replaceChildren(
    h('img', { src: '/_/assets/ikon.svg', alt: '', width: '56', height: '56' }),
    h('h1', {}, 'Selamat datang di Lavora'),
    h('p', {}, 'Pilih mesin pencari, dan Anda siap menjelajah. Semuanya bisa diubah nanti di Pengaturan.'),
    h('fieldset', {}, h('legend', {}, 'Mesin pencari'), ...ENGINES.map((e) => {
      const input = h('input', { type: 'radio', name: 'mesin', value: e.id, checked: s.engine === e.id })
      input.addEventListener('change', () => void set({ engine: e.id }))
      return h('label', {}, input, h('b', {}, e.name), h('small', {}, e.note))
    })),
    h('div', { cls: 'pilihan' },
      h('b', {}, 'Bawa isi peramban lama Anda'), importer(),
      platform === 'windows' ? safety(s) : null,
      h('div', {}, h('button', { cls: 'tombol', type: 'button', disabled: isDefault, onclick: async () => {
        const ok = await call<boolean>('set-default-browser')
        defaultNote.textContent = ok ? 'Lavora sudah menjadi peramban utama.' : platform === 'windows' ? 'Pilih Lavora di Setelan Windows yang baru terbuka.' : 'Setujui permintaan dari sistem.'
      } }, 'Jadikan peramban utama'), defaultNote)),
    h('button', { cls: 'tombol utama mulai', type: 'button', id: 'mulai', onclick: () => call('finish-setup') }, 'Mulai menjelajah'),
    h('p', { cls: 'kaki' }, 'Lavora tidak mengumpulkan data penjelajahan Anda. ', h('a', { href: 'lavora://privasi/' }, 'Baca halaman privasi')))
  document.getElementById('mulai')!.focus({ focusVisible: false } as FocusOptions)
}
void draw()
