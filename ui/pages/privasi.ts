import policy from '../../content/privasi.json'
import { h } from '../lib/dom.ts'
import { frame, isoDate, main } from './kerangka.ts'

frame()
main.classList.add('naskah')
main.append(
  h('div', { cls: 'atas' }, h('h1', {}, 'Privasi')), h('p', {}, policy.summary),
  ...policy.sections.flatMap((s) => [
    h('h2', {}, s.title), h('ul', {}, ...s.items.map((i) => h('li', {}, i))), ...(s.note ? [h('p', { cls: 'pudar' }, s.note)] : [])
  ]),
  h('p', { cls: 'pudar' }, `Diperbarui ${isoDate(policy.updated)}.`))
