import type { ITheme } from '@xterm/xterm'

/** Font bawaan terminal; yang pertama terpasang yang dipakai. */
export const FONTS = 'ui-monospace, "SF Mono", Menlo, "Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace'
export const fontStack = (name: string): string => name ? `"${name}", ${FONTS}` : FONTS

/** Font berlebar tetap yang lazim. Hanya yang terpasang yang ditawarkan. */
export const KNOWN_FONTS = ['SF Mono', 'Menlo', 'Monaco', 'Cascadia Mono', 'Cascadia Code', 'Consolas', 'Lucida Console', 'Courier New', 'JetBrains Mono', 'Fira Code', 'Fira Mono', 'Hack', 'Source Code Pro',
  'IBM Plex Mono', 'Roboto Mono', 'Ubuntu Mono', 'Inconsolata', 'Iosevka', 'Geist Mono', 'DejaVu Sans Mono', 'Liberation Mono', 'Noto Sans Mono', 'MesloLGS NF', 'JetBrainsMono Nerd Font', 'FiraCode Nerd Font', 'Hack Nerd Font']

/** Teks yang diukur dengan font yang tidak ada akan selebar font cadangannya. */
export function installed(name: string): boolean {
  const c = document.createElement('canvas').getContext('2d')
  if (!c) return false
  const width = (font: string): number => { c.font = `72px ${font}`; return c.measureText('mmmmmiiiiiWWlli01@#').width }
  return ['monospace', 'serif', 'sans-serif'].some((spare) => width(`"${name}", ${spare}`) !== width(spare))
}

const LIGHT: ITheme = {
  background: '#fbfcfc', foreground: '#1c282c', cursor: '#0a6e6a', cursorAccent: '#fbfcfc', selectionBackground: '#bfe2de',
  black: '#1c282c', red: '#b3341f', green: '#2f7a3d', yellow: '#8a6400', blue: '#1f5fa8', magenta: '#8a3f96', cyan: '#0a6e6a', white: '#6b7a80',
  brightBlack: '#56666c', brightRed: '#cf4630', brightGreen: '#3c8f4c', brightYellow: '#a07a10', brightBlue: '#3478c6', brightMagenta: '#a355af', brightCyan: '#168a85', brightWhite: '#1c282c'
}
const DARK: ITheme = {
  background: '#131b1f', foreground: '#dfe7e9', cursor: '#5cc7bb', cursorAccent: '#131b1f', selectionBackground: '#2f6f6d',
  black: '#2a373c', red: '#ff8a75', green: '#8fd08a', yellow: '#e9c24a', blue: '#7db4f0', magenta: '#d79be0', cyan: '#5cc7bb', white: '#c7d2d5',
  brightBlack: '#7f9097', brightRed: '#ffab9a', brightGreen: '#aee3a9', brightYellow: '#f4d97c', brightBlue: '#a6cdf7', brightMagenta: '#e6bdec', brightCyan: '#8bdcd3', brightWhite: '#f3f7f8'
}
const SOLAR = {
  black: '#073642', red: '#dc322f', green: '#859900', yellow: '#b58900', blue: '#268bd2', magenta: '#d33682', cyan: '#2aa198', white: '#eee8d5',
  brightRed: '#cb4b16', brightGreen: '#859900', brightYellow: '#b58900', brightBlue: '#268bd2', brightMagenta: '#6c71c4', brightCyan: '#2aa198', brightWhite: '#fdf6e3'
}
export type Palette = { id: string; name: string; dark: boolean; theme: ITheme }
const PALETTES: Palette[] = [
  { id: 'terang', name: 'Lavora terang', dark: false, theme: LIGHT },
  { id: 'gelap', name: 'Lavora gelap', dark: true, theme: DARK },
  { id: 'solarized-terang', name: 'Solarized terang', dark: false, theme: { ...SOLAR, background: '#fdf6e3', foreground: '#586e75', cursor: '#586e75', cursorAccent: '#fdf6e3', selectionBackground: '#e0dac5', brightBlack: '#93a1a1' } },
  { id: 'solarized-gelap', name: 'Solarized gelap', dark: true, theme: { ...SOLAR, background: '#002b36', foreground: '#93a1a1', cursor: '#93a1a1', cursorAccent: '#002b36', selectionBackground: '#0f4a58', brightBlack: '#657b83' } },
  { id: 'dracula', name: 'Dracula', dark: true, theme: {
    background: '#282a36', foreground: '#f8f8f2', cursor: '#f8f8f2', cursorAccent: '#282a36', selectionBackground: '#44475a',
    black: '#21222c', red: '#ff5555', green: '#50fa7b', yellow: '#f1fa8c', blue: '#bd93f9', magenta: '#ff79c6', cyan: '#8be9fd', white: '#f8f8f2',
    brightBlack: '#6272a4', brightRed: '#ff6e6e', brightGreen: '#69ff94', brightYellow: '#ffffa5', brightBlue: '#d6acff', brightMagenta: '#ff92df', brightCyan: '#a4ffff', brightWhite: '#ffffff' } },
  { id: 'nord', name: 'Nord', dark: true, theme: {
    background: '#2e3440', foreground: '#d8dee9', cursor: '#d8dee9', cursorAccent: '#2e3440', selectionBackground: '#4c566a',
    black: '#3b4252', red: '#bf616a', green: '#a3be8c', yellow: '#ebcb8b', blue: '#81a1c1', magenta: '#b48ead', cyan: '#88c0d0', white: '#e5e9f0',
    brightBlack: '#7b88a1', brightRed: '#d08770', brightGreen: '#a3be8c', brightYellow: '#ebcb8b', brightBlue: '#81a1c1', brightMagenta: '#b48ead', brightCyan: '#8fbcbb', brightWhite: '#eceff4' } }
]
export const COLOR_CHOICES: [string, string][] = [['lavora', 'Ikuti tema Lavora'], ...PALETTES.map((p): [string, string] => [p.id, p.name])]

/** Susunan warna yang dipilih; bawaannya mengikuti terang atau gelapnya Lavora. */
export const palette = (id: string, dark: boolean): Palette => PALETTES.find((p) => p.id === id) ?? PALETTES[dark ? 1 : 0]!
