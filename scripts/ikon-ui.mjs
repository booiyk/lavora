// Menulis ui/lib/ikon-data.ts dari Fluent UI System Icons (Microsoft, lisensi MIT).
// Pakai: npm pack @fluentui/svg-icons, bongkar, lalu node scripts/ikon-ui.mjs <folder>/package/icons
import { existsSync, readFileSync, writeFileSync } from 'node:fs'

const from = process.argv[2]
/** Nama di Lavora, nama di Fluent, lalu bentuk tambahan: k = ukuran kecil 16, t = terisi. */
const NAMES = `
back arrow_left; forward arrow_right; reload arrow_clockwise; close dismiss k; plus add k; search search k; star star kt; lock lock_closed k; warn warning kt
menu more_horizontal; download arrow_download kt; tabs tab_desktop_multiple; sound speaker_2 k; mute speaker_mute k; globe globe k; clock history kt; bookmark bookmark kt
gear settings kt; shield shield kt; info info kt; image image; folder folder kt; trash delete; pencil edit k; check checkmark k; up chevron_up k; down chevron_down k
private incognito; external open; restore arrow_counterclockwise k; bilah panel_left; halaman toolbox; buku document_text; belah layout_column_two; mengambang picture_in_picture
tangkap screenshot; gulung document_arrow_down; terjemah translate; tukar arrow_swap; orang person k; konsol window_console`
const path = (name, size, kind) => {
  const file = `${from}/${name}_${size}_${kind}.svg`
  if (!existsSync(file)) return console.warn('tidak ada:', file)
  const d = [...readFileSync(file, 'utf8').matchAll(/<path d="([^"]+)"\s*\/>/g)].map((m) => m[1])
  if (d.length !== 1 || !/^[\d\s.,a-zA-Z-]+$/.test(d[0])) throw new Error('bentuk tak terduga: ' + file)
  return d[0]
}
const out = []
for (const row of NAMES.split(/[;\n]/).map((r) => r.trim()).filter(Boolean)) {
  const [id, name, extra = ''] = row.split(' ')
  const add = (key, d) => d && out.push(`  '${key}': '${d}',`)
  add(id, path(name, 20, 'regular'))
  if (extra.includes('k')) add(id + '/16', path(name, 16, 'regular'))
  if (extra.includes('t')) { add(id + '/isi', path(name, 20, 'filled')); if (extra.includes('k')) add(id + '/16/isi', path(name, 16, 'filled')) }
}
writeFileSync('ui/lib/ikon-data.ts', `// Dibuat oleh scripts/ikon-ui.mjs dari Fluent UI System Icons, hak cipta Microsoft Corporation, lisensi MIT.\nexport const PATHS: Record<string, string> = {\n${out.join('\n')}\n}\n`)
console.log(out.length, 'bentuk')
