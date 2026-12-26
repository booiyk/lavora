// Merakit antarmuka ke dist/ui. Tauri menanamkan isinya ke dalam aplikasi.
import * as esbuild from 'esbuild'
import { bundle } from 'lightningcss'
import { cpSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs'

const dev = process.argv.includes('--dev')
const out = 'dist/ui'
rmSync(out, { recursive: true, force: true })
mkdirSync(out + '/assets', { recursive: true })

const pages = readdirSync('ui/pages').filter((f) => f.endsWith('.html')).map((f) => f.slice(0, -5))
// macOS 13 datang dengan Safari 16; WebView2 selalu lebih baru.
await esbuild.build({
  entryPoints: Object.fromEntries([['sisi', 'ui/sisi/sisi.ts'], ...pages.map((p) => [p, `ui/pages/${p}.ts`])]),
  bundle: true, minify: !dev, sourcemap: dev ? 'inline' : false, format: 'iife', target: 'safari16', outdir: out, logLevel: 'warning', legalComments: 'none'
})
for (const file of ['ui/sisi/sisi.css', 'ui/pages/tab-baru.css', 'ui/pages/selamat-datang.css', 'ui/pages/halaman.css', 'ui/pages/terminal.css']) {
  const { code } = bundle({ filename: file, minify: !dev, targets: { safari: 16 << 16 } })
  writeFileSync(`${out}/${file.split('/').at(-1)}`, code)
}
cpSync('ui/sisi/sisi.html', out + '/sisi.html')
for (const p of pages) cpSync(`ui/pages/${p}.html`, `${out}/${p}.html`)
cpSync('ui/assets', out + '/assets', { recursive: true })
