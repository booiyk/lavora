import { isMac } from './dom.ts'

const MAC: Record<string, string> = { Ctrl: '⌃', Alt: '⌥', Shift: '⇧', Cmd: '⌘' }
const KEY: Record<string, string> = { Left: '←', Right: '→', Delete: isMac ? '⌦' : 'Delete', Backspace: isMac ? '⌫' : 'Backspace', Tab: isMac ? '⇥' : 'Tab' }

/** "Cmd+Shift+E" menjadi tulisan yang lazim di sistem ini: ⇧⌘E atau Ctrl+Shift+E. */
export function showKey(accel: string): string {
  if (!accel) return ''
  const part = accel.split('+')
  const last = part.pop()!
  const name = KEY[last] ?? last
  return isMac ? Object.keys(MAC).filter((m) => part.includes(m)).map((m) => MAC[m]).join('') + name : [...part, name].join('+')
}

/** Pintasan dari ketukan papan ketik; null selama baru tombol pengubah yang ditekan. */
export function keyFrom(e: KeyboardEvent): string | null {
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return null
  const name = /^Key[A-Z]$/.test(e.code) ? e.code[3]! : /^Digit\d$/.test(e.code) ? e.code[5]! : e.key
  return [isMac && e.metaKey && 'Cmd', e.ctrlKey && 'Ctrl', e.shiftKey && 'Shift', e.altKey && 'Alt', name].filter(Boolean).join('+')
}
