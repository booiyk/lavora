import { hostOf } from '../shared/urls.ts'
import { icon } from './icons.ts'

type Child = Node | string | null | undefined | false
type Props = Record<string, unknown>

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag)
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v as EventListener)
    else if (k === 'value' || k === 'checked') (el as unknown as Props)[k] = v
    else el.setAttribute(k === 'cls' ? 'class' : k, v === true ? '' : String(v))
  }
  el.append(...children.filter((c): c is Node | string => c !== null && c !== undefined && c !== false))
  return el
}

export const $ = <T extends HTMLElement = HTMLElement>(sel: string): T => document.querySelector<T>(sel)!

export function button(label: string, iconName: string, run: (e: MouseEvent) => void, cls = 'ikon', size = 20): HTMLButtonElement {
  return h('button', { cls, type: 'button', title: label, 'aria-label': label, onclick: run }, icon(iconName, size))
}

/** Ikon situs; huruf pertama nama situs bila ikonnya tidak ada. */
export function siteIcon(url: string, src?: string | null, size = 16): HTMLElement {
  const host = hostOf(url).replace(/^www\./, '')
  const box = h('span', { cls: 'situs' })
  box.style.setProperty('--s', size + 'px')
  const letter = (): void => {
    box.classList.add('huruf')
    let n = 0
    for (const c of host) n = (n * 31 + c.charCodeAt(0)) % 360
    box.style.setProperty('--h', String(n))
    box.replaceChildren((host[0] ?? '?').toUpperCase())
  }
  if (src === null) letter()
  else {
    const img = h('img', { src: src ?? `/_/ikon?h=${encodeURIComponent(hostOf(url))}`, alt: '', draggable: 'false' })
    img.addEventListener('error', letter)
    box.append(img)
  }
  return box
}

export const isMac = navigator.userAgent.includes('Mac')

export function formatBytes(n: number): string {
  if (n < 1000) return `${n} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let i = -1
  do { n /= 1000; i++ } while (n >= 1000 && i < units.length - 1)
  return `${n.toLocaleString('id-ID', { maximumFractionDigits: n < 10 ? 1 : 0 })} ${units[i]}`
}
