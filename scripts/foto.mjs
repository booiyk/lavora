// Turunan ringan dari tiap foto latar, dibuat sekali dengan ImageMagick dan ikut disimpan di ui/assets/scenes:
// `-kabut` sudah kabur sehingga bilah sisi tidak perlu filter langsung, dan `-bilah` cukup untuk lebar bilah.
import { execFileSync } from 'node:child_process'
import { SCENES } from '../ui/shared/scenes.ts'

const dir = 'ui/assets/scenes/'
// Daftarnya dari adegannya, bukan dari nama berkas: nama adegan pun bisa berakhir dengan "kabut".
for (const { id } of SCENES) {
  execFileSync('convert', [`${dir}${id}.webp`, '-resize', '192x', '-blur', '0x9', '-modulate', '100,75', '-quality', '88', `${dir}${id}-kabut.webp`])
  execFileSync('convert', [`${dir}${id}.webp`, '-resize', '1200x', '-quality', '80', `${dir}${id}-bilah.webp`])
}
