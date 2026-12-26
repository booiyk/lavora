// Menyiapkan berkas rilis.
//   node scripts/rilis.mjs periksa [tag]    pastikan nomor versi sama di semua tempat
//   node scripts/rilis.mjs atur             tulis dist/rilis.conf.json untuk `tauri build --config`
//   node scripts/rilis.mjs kemas <target>    salin hasil `tauri build` ke rilis/ dengan nama tetap
//   node scripts/rilis.mjs gabung <folder>   buat latest.json (dibaca pembaruan otomatis) dan catatan.md
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const cargo = readFileSync('src-tauri/Cargo.toml', 'utf8')
const version = cargo.match(/^version = "(.+)"/m)[1]
const fail = (text) => { console.error(text); process.exit(1) }
const TARGETS = {
  'aarch64-apple-darwin': 'mac-arm64', 'x86_64-apple-darwin': 'mac-x64',
  'x86_64-pc-windows-msvc': 'windows-x64', 'x86_64-pc-windows-gnu': 'windows-x64'
}
const [action, arg] = process.argv.slice(2)

if (action === 'periksa') {
  const pkg = JSON.parse(readFileSync('package.json', 'utf8')).version
  if (pkg !== version) fail(`package.json (${pkg}) dan src-tauri/Cargo.toml (${version}) harus sama.`)
  if (arg && arg !== 'v' + version) fail(`Tag ${arg} tidak cocok dengan versi ${version}.`)
  if (!JSON.parse(readFileSync('content/changelog.json', 'utf8')).some((r) => r.version === version)) fail(`content/changelog.json belum memuat versi ${version}.`)
  console.log(version)
} else if (action === 'atur') {
  const pubkey = process.env.LAVORA_PUBKEY?.trim() || fail('LAVORA_PUBKEY belum diisi.')
  mkdirSync('dist', { recursive: true })
  writeFileSync('dist/rilis.conf.json', JSON.stringify({ bundle: { createUpdaterArtifacts: true }, plugins: { updater: { pubkey } } }))
} else if (action === 'kemas') {
  const place = TARGETS[arg] ?? fail(`Target tidak dikenal: ${arg}`)
  const from = `src-tauri/target/${arg}/release/bundle`
  mkdirSync('rilis', { recursive: true })
  const take = (dir, end, to, needed = true) => {
    // Folder bundle bisa masih berisi versi lama.
    const names = readdirSync(join(from, dir)).filter((f) => f.endsWith(end) && (!/\d+\.\d+\.\d+/.test(f) || f.includes(version + '_')))
    if (!names[0]) return needed ? fail(`Tidak ada berkas ${end} di ${join(from, dir)}`) : undefined
    copyFileSync(join(from, dir, names[0]), join('rilis', to))
    console.log('rilis/' + to)
  }
  const name = `Lavora-${version}-${place}`
  if (place.startsWith('mac')) {
    take('dmg', '.dmg', `${name}.dmg`)
    take('macos', '.app.tar.gz', `${name}.app.tar.gz`, false)
    take('macos', '.app.tar.gz.sig', `${name}.app.tar.gz.sig`, false)
  } else {
    take('nsis', '-setup.exe', `${name}.exe`)
    take('nsis', '-setup.exe.sig', `${name}.exe.sig`, false)
  }
} else if (action === 'gabung') {
  const repo = process.env.GITHUB_REPOSITORY || fail('GITHUB_REPOSITORY belum diisi.')
  const release = JSON.parse(readFileSync('content/changelog.json', 'utf8')).find((r) => r.version === version) ?? fail(`content/changelog.json belum memuat versi ${version}.`)
  const files = { 'darwin-aarch64': 'mac-arm64.app.tar.gz', 'darwin-x86_64': 'mac-x64.app.tar.gz', 'windows-x86_64': 'windows-x64.exe' }
  const platforms = Object.fromEntries(Object.entries(files).map(([key, end]) => {
    const file = `Lavora-${version}-${end}`
    return [key, { url: `https://github.com/${repo}/releases/download/v${version}/${file}`, signature: readFileSync(join(arg, file + '.sig'), 'utf8') }]
  }))
  writeFileSync(join(arg, 'latest.json'), JSON.stringify({ version, notes: release.title, pub_date: new Date().toISOString(), platforms }, null, 2))
  writeFileSync('catatan.md', release.changes.map((c) => `### ${c.kind}\n${c.items.map((i) => '- ' + i).join('\n')}`).join('\n\n') + '\n')
} else fail('Pakai: node scripts/rilis.mjs periksa [tag] | atur | kemas <target> | gabung <folder>')
