import { PATHS } from './ikon-data.ts'

/** Bentuk terisi menandai yang sedang aktif. Ukuran 17 ke bawah memakai gambar 16 bila ada, supaya garisnya tetap tajam. */
export function icon(name: string, size = 20, filled = false): SVGSVGElement {
  const style = filled ? '/isi' : ''
  const small = size < 18 ? PATHS[name + '/16' + style] : undefined
  const box = small ? 16 : 20
  const t = document.createElement('template')
  t.innerHTML = `<svg viewBox="0 0 ${box} ${box}" width="${size}" height="${size}" fill="currentColor" aria-hidden="true"><path d="${small ?? PATHS[name + style] ?? PATHS[name] ?? ''}"/></svg>`
  return t.content.firstChild as SVGSVGElement
}
