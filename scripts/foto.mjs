// Turunan ringan dari tiap foto latar, dibuat sekali dengan ImageMagick dan ikut disimpan di ui/assets/scenes:
// `-kabut` sudah kabur sehingga bilah sisi tidak perlu filter langsung, dan `-bilah` cukup untuk lebar bilah.
import { execFileSync } from 'node:child_process'
import { readdirSync } from 'node:fs'

const dir = 'ui/assets/scenes/'
for (const f of readdirSync(dir).filter((f) => /^[a-z]+(-(?!kecil|kabut|bilah)[a-z]+)*\.webp$/.test(f))) {
  const id = f.slice(0, -5)
  execFileSync('convert', [dir + f, '-resize', '192x', '-blur', '0x9', '-modulate', '100,75', '-quality', '88', `${dir}${id}-kabut.webp`])
  execFileSync('convert', [dir + f, '-resize', '1200x', '-quality', '80', `${dir}${id}-bilah.webp`])
}
