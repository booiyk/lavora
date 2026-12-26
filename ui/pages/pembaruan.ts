import type { UpdateState } from '../shared/types.ts'
import { h } from '../lib/dom.ts'
import { call } from './bridge.ts'

export function updateRow(u: UpdateState): HTMLElement {
  const go = (label: string, name: string, cls = 'tombol'): HTMLElement => h('button', { cls, type: 'button', onclick: () => call(name) }, label)
  const row = (title: string, detail: string | null, act: HTMLElement | null): HTMLElement =>
    h('div', { cls: 'atur', 'data-pembaruan': u.status }, h('b', {}, title), act ?? h('span'), detail ? h('small', {}, detail) : null)
  switch (u.status) {
    case 'off': return row('Pembaruan tidak aktif', u.reason, null)
    case 'checking': return row('Memeriksa versi baru…', null, null)
    case 'downloading': return row(`Mengunduh versi ${u.version}`, `${u.percent}% selesai. Anda bisa tetap menjelajah.`, null)
    case 'ready': return row(`Versi ${u.version} siap dipasang`, 'Tab Anda bisa dibuka lagi setelah Lavora dimulai ulang.', go('Mulai ulang untuk memperbarui', 'update-install', 'tombol utama'))
    case 'error': return row('Pembaruan belum bisa diperiksa', u.message, go('Coba lagi', 'update-check'))
    case 'idle': return row(u.checkedAt ? 'Lavora sudah versi terbaru' : 'Pembaruan',
      u.checkedAt ? `Diperiksa pukul ${new Date(u.checkedAt).toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' })}.` : 'Belum diperiksa sejak Lavora dibuka.', go('Periksa sekarang', 'update-check'))
  }
}
