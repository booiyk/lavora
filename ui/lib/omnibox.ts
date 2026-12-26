import type { Suggestion, SuggestReply } from '../shared/suggest.ts'
import { internalPage, prettyUrl } from '../shared/urls.ts'
import { h, siteIcon } from './dom.ts'
import { icon } from './icons.ts'

interface Hooks {
  fetch: (query: string) => Promise<SuggestReply>
  render: (rows: Suggestion[], selected: number) => void
  select: (i: number) => void
  choose: (row: Suggestion, background: boolean) => void
  submit: (text: string) => void
  cancel: () => void
}

/** Perilaku kolom alamat yang sama untuk bilah alat dan halaman tab baru. */
export class Omnibox {
  #input: HTMLInputElement
  #hooks: Hooks
  #rows: Suggestion[] = []
  #typed = ''
  #answered = ''
  selected = 0

  constructor(input: HTMLInputElement, hooks: Hooks) {
    this.#input = input
    this.#hooks = hooks
    input.addEventListener('input', (e) => void this.#typing((e as InputEvent).inputType ?? ''))
    input.addEventListener('keydown', (e) => this.#key(e))
  }

  get open(): boolean {
    return this.#rows.length > 0
  }

  reset(): void {
    this.#rows = []
    this.#typed = this.#answered = ''
    this.selected = 0
  }

  async #typing(how: string): Promise<void> {
    const typed = (this.#typed = this.#input.value)
    const { rows, complete } = await this.#hooks.fetch(typed)
    if (typed !== this.#typed || typed !== this.#input.value) return
    this.#rows = rows
    this.#answered = typed
    this.selected = 0
    if (complete && how.startsWith('insert') && this.#input.selectionStart === typed.length) {
      this.#input.value = typed + complete.slice(typed.length)
      this.#input.setSelectionRange(typed.length, this.#input.value.length)
    } else if (complete) this.selected = Math.max(0, rows.findIndex((r) => r.title === typed.trim()))
    this.#hooks.render(rows, this.selected)
  }

  #key(e: KeyboardEvent): void {
    if (e.isComposing) return
    if (e.key === 'Enter') {
      e.preventDefault()
      const text = this.#input.value.trim()
      if (!text) return
      const row = this.#answered === this.#typed ? this.#rows[this.selected] : undefined
      if (row) this.#hooks.choose(row, e.metaKey || e.ctrlKey || e.altKey)
      else this.#hooks.submit(this.#typed.trim() || text)
    } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && this.#rows.length) {
      e.preventDefault()
      const n = this.#rows.length
      this.selected = (this.selected + (e.key === 'ArrowDown' ? 1 : n - 1)) % n
      const row = this.#rows[this.selected]!
      // Pilihan dari daftar yang terlihat tetap berlaku walau saran untuk huruf terakhir belum datang.
      this.#answered = this.#typed
      this.#input.value = row.kind === 'search' ? row.title : prettyUrl(row.url)
      this.#hooks.select(this.selected)
    } else if (e.key === 'Escape') {
      e.preventDefault()
      this.#hooks.cancel()
    }
  }
}

const HINT: Partial<Record<Suggestion['kind'], string>> = { tab: 'Pindah ke tab', closed: 'Baru ditutup' }
const SYMBOL: Partial<Record<Suggestion['kind'], string>> = { search: 'search', url: 'globe' }

export const PAGE_ICON: Record<string, string> = {
  'tab-baru': 'globe', 'selamat-datang': 'info', riwayat: 'clock', penanda: 'bookmark', unduhan: 'download', terminal: 'konsol', pengaturan: 'gear', privasi: 'shield', tentang: 'info'
}

/** `hint` mati bila judul kelompoknya sudah mengatakan hal yang sama. */
export function suggestionRow(s: Suggestion, selected: boolean, choose: (background: boolean) => void, hint = true): HTMLElement {
  const page = internalPage(s.url)
  const symbol = SYMBOL[s.kind]
  const detail = s.kind === 'search' ? `Cari di ${s.engine ?? 'web'}` : s.kind === 'url' ? 'Buka alamat' : page ? 'Halaman Lavora' : prettyUrl(s.url)
  const row = h('div', { cls: 'saran', role: 'option', 'aria-selected': selected ? 'true' : 'false' },
    h('span', { cls: 'saran-ikon' }, symbol ? icon(symbol, 18) : page ? icon(PAGE_ICON[page] ?? 'info', 18) : siteIcon(s.url, undefined, 18)),
    h('span', { cls: 'saran-judul' }, s.title), h('span', { cls: 'saran-rinci' }, detail),
    hint && HINT[s.kind] ? h('span', { cls: 'saran-tanda' }, HINT[s.kind]!) : s.kind === 'bookmark' && !page ? h('span', { cls: 'saran-tanda' }, icon('star', 14, true)) : null)
  // mousedown: fokus tidak boleh berpindah dulu, kalau tidak daftar ini keburu tertutup.
  row.addEventListener('mousedown', (e) => {
    e.preventDefault()
    if (e.button === 0) choose(e.metaKey || e.ctrlKey)
    else if (e.button === 1) choose(true)
  })
  return row
}
