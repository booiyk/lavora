// Tangkapan layar Lavora dengan data contoh, untuk memeriksa tampilan dan untuk situs. Pakai: node scripts/potret.mjs <folder>
import { DatabaseSync } from 'node:sqlite'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createServer } from 'node:http'
import { Lavora, sleep, until } from '../tests/bantu.mjs'

const out = process.argv[2] ?? 'dist/potret'
mkdirSync(out, { recursive: true })
const only = process.argv[3]?.split(',')

const color = { 'kopi.localhost': '#7a4a2b', 'resep.localhost': '#c0562f', 'peta.localhost': '#2f7d5b', 'kabar.localhost': '#23456e', 'musik.localhost': '#7b3f8c', 'cuaca.localhost': '#2c7fb0', 'buku.localhost': '#8a6d1f', 'foto.localhost': '#3d4a54' }
const mark = (host) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="${color[host] ?? '#456'}"/><circle cx="16" cy="16" r="7" fill="#fff" opacity=".92"/></svg>`
const article = (title, lead) => `<!doctype html><html lang=id><meta charset=utf-8><title>${title}</title><link rel=icon type="image/svg+xml" href="/ikon.svg">
<style>body{margin:0;font:17px/1.7 Georgia,serif;color:#24211d;background:#fbfaf7}main{max-width:660px;margin:0 auto;padding:64px 32px}h1{font-size:40px;line-height:1.15;margin:0 0 16px}p{margin:0 0 18px}.b{height:230px;border-radius:6px;margin:0 0 28px;background:linear-gradient(120deg,#8a9a5b,#3f5a3c)}</style>
<main><div class=b></div><h1>${title}</h1><p>${lead}</p><p>Pagi di dataran tinggi dimulai sebelum matahari naik. Petani memetik buah yang sudah merah penuh, lalu membawanya turun untuk dicuci dan dijemur selama beberapa hari.</p><p>Hasilnya baru terasa setelah disangrai: asamnya lembut, dengan sisa rasa gula aren.</p></main>`
const titles = {
  'kopi.localhost': ['Mengenal kopi Gayo dari kebun ke cangkir', 'Kopi arabika dari Aceh Tengah tumbuh di ketinggian 1.200 sampai 1.700 meter.'], 'resep.localhost': ['Resep soto Lamongan rumahan', 'Kuah kuning, koya gurih, dan sedikit kesabaran.'],
  'peta.localhost': ['Jalur pendakian Rinjani via Sembalun', 'Tiga hari dua malam, dengan pos air di Pos 3.'], 'kabar.localhost': ['Kabar hari ini', 'Ringkasan berita pagi.'], 'musik.localhost': ['Daftar putar keroncong', 'Untuk sore yang pelan.'],
  'cuaca.localhost': ['Prakiraan cuaca Bandung', 'Berawan, 22 derajat.'], 'buku.localhost': ['Rak buku bulan ini', 'Lima judul untuk Desember.'], 'foto.localhost': ['Album Pulau Padar', 'Tiga teluk dari satu puncak.']
}
const handler = (req, res) => {
  const host = req.headers.host.split(':')[0]
  if (req.url === '/ikon.svg' || req.url === '/favicon.ico') { res.writeHead(200, { 'content-type': 'image/svg+xml' }); return res.end(mark(host)) }
  res.writeHead(200, { 'content-type': 'text/html' }); res.end(article(...(titles[host] ?? ['Halaman', ''])))
}
const server = createServer(handler)
await new Promise((ok) => server.listen(0, '127.0.0.1', ok))
const port = server.address().port
const url = (name) => `http://${name}.localhost:${port}/`

const seed = (db) => {
  const now = Date.now()
  const visits = []
  Object.entries(titles).forEach(([host, [title]], i) => {
    const page = db.prepare('INSERT INTO pages(url, host, title) VALUES (?, ?, ?) RETURNING id').get(`http://${host}:${port}/`, host, title)
    for (let n = 0; n < 12 - i; n++) visits.push([page.id, now - (n * 26 + i) * 3_600_000 - 600_000])
    db.prepare('INSERT INTO icons(host, type, data, at) VALUES (?, ?, ?, ?)').run(host, 'image/svg+xml', Buffer.from(mark(host)), now)
  })
  for (const v of visits.sort((a, b) => a[1] - b[1])) db.prepare('INSERT INTO visits(page, at) VALUES (?, ?)').run(...v)
  const add = db.prepare('INSERT INTO bookmarks(url, title, folder, pos) VALUES (?, ?, ?, ?)')
  ;[['kabar', 'Kabar pagi', ''], ['cuaca', 'Cuaca Bandung', ''], ['resep', 'Soto Lamongan', 'Dapur'], ['kopi', 'Kopi Gayo', 'Dapur'], ['peta', 'Jalur Rinjani', 'Liburan'], ['foto', 'Pulau Padar', 'Liburan'], ['buku', 'Rak buku', '']]
    .forEach(([name, title, folder], i) => add.run(url(name), title, folder, i))
}

async function shoot(name, settings, run) {
  if (only && !only.includes(name)) return
  const l = await Lavora.start({ settings: { onboarded: true, openFolders: ['Dapur'], ...settings }, size: '2640x1650', wm: false, env: { GDK_SCALE: '2', SHELL: '/bin/bash' } })
  try {
    await l.quit()
    const db = new DatabaseSync(join(l.data, 'lavora.db'))
    seed(db)
    db.close()
    await l.launch()
    const id = l.x11('search', '--onlyvisible', '--name', 'Lavora$').split('\n').at(-1)
    l.x11('windowmove', id, 0, 0, 'windowsize', id, 2640, 1650)
    l.x11('mousemove', 300, 1450)
    await run(l)
    l.x11('mousemove', 300, 1450)
    // Tunggu sampai huruf termuat dan gambar terakhir benar-benar sampai di layar.
    await until('huruf', () => l.shell('document.fonts.status === "loaded" && !!document.querySelector("[role=tab] .nama")'))
    await sleep(1500)
    l.shot(join(out, name + '.png'))
  } finally { await l.stop() }
}
const open = async (l) => {
  for (const n of ['musik', 'kabar', 'resep', 'peta', 'kopi']) {
    await l.go(url(n))
    if (n === 'musik') await l.command('sematkan')
    if (n !== 'kopi') await l.command('tab-baru')
  }
  await until('ikon', async () => (await l.tab()).icon)
  await sleep(500)
}
const grouped = async (l) => {
  await open(l)
  await l.command('tidurkan')
  const tabs = (await l.state()).tabs.filter((t) => !t.pinned)
  for (const [i, name] of [[0, 'Bacaan'], [1, 'Bacaan'], [2, 'Liburan']]) await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'group', arg: { id: ${tabs[i].id}, name: '${name}' } }) && 1`)
  await sleep(900)
}
const pair = async (l) => {
  await open(l)
  await l.command('belah')
  await l.go(url('peta'))
  await until('ikon', async () => (await l.tab()).icon)
  await sleep(700)
}
const terminal = async (l) => {
  writeFileSync(join(l.home, '.bash_profile'), "PS1='\\[\\e[36m\\]\\w\\[\\e[0m\\] \\[\\e[32m\\]❯\\[\\e[0m\\] '\nalias ls='ls --color --group-directories-first'\n")
  mkdirSync(join(l.home, 'catatan-kopi/foto'), { recursive: true })
  for (const f of ['gayo.md', 'toraja.md', 'daftar-belanja.txt']) writeFileSync(join(l.home, 'catatan-kopi', f), '- Biji arabika 250 g\n- Saringan kertas\n- Air 92 derajat\n')
  await open(l)
  await l.command('terminal')
  await sleep(1500)
  for (const t of ['cd catatan-kopi; clear', 'ls', 'cat daftar-belanja.txt', 'date +%Y']) { l.type(t); l.key('Return'); await sleep(500) }
  const tab = (await l.state()).tabs.find((t) => t.url === url('kopi'))
  await l.menu(`tab:${(await l.windows())[0]}:${tab.id}:belah`)
  await sleep(1500)
}
const all = [
  () => shoot('terminal', { theme: 'light', scene: 'raja-ampat' }, terminal),
  () => shoot('kelompok', { theme: 'light', scene: 'raja-ampat' }, grouped),
  () => shoot('ciut', { theme: 'light', scene: 'raja-ampat', compact: true }, grouped),
  () => shoot('ciut-malam', { theme: 'dark', scene: 'padar', compact: true }, async (l) => { await grouped(l); await l.command('tab-baru'); await sleep(1200) }),
  () => shoot('info-situs', { theme: 'light', scene: 'komodo' }, async (l) => { await open(l); await l.shell('document.querySelector("#alamat button")?.click(), 1'); await sleep(600) }),
  () => shoot('tab-baru', { scene: 'padar' }, async (l) => { await open(l); await l.command('tab-baru'); await sleep(1200) }),
  () => shoot('dua', { theme: 'light', scene: 'raja-ampat' }, async (l) => { await pair(l) }),
  () => shoot('alat', { theme: 'dark', scene: 'padar' }, async (l) => { await pair(l); await l.shell('document.querySelector("#alat").click(), 1'); await sleep(500) }),
  () => shoot('dua-ciut', { theme: 'light', scene: 'raja-ampat', compact: true }, async (l) => { await pair(l) }),
  () => shoot('mesin', { scene: 'raja-ampat' }, async (l) => { await open(l); await l.command('tab-baru'); await sleep(900); await l.page('tab-baru', 'document.querySelector("#mesin").click()'); await sleep(400) }),
  () => shoot('sambutan', { theme: 'light' }, async (l) => { await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'open-page', arg: 'lavora://selamat-datang/' }) && 1`); await sleep(1200) }),
  () => shoot('baca', { theme: 'light', scene: 'raja-ampat' }, async (l) => { await open(l); await l.command('mode-baca'); await sleep(500) }),
  () => shoot('dua-awal', { theme: 'light', scene: 'raja-ampat' }, async (l) => { await open(l); await l.command('belah'); await sleep(1200) }),
  () => shoot('situs', { theme: 'light', scene: 'raja-ampat' }, open),
  () => shoot('malam', { theme: 'dark', scene: 'padar' }, open),
  () => shoot('gelap', { theme: 'dark' }, async (l) => { await open(l); await l.command('riwayat'); await sleep(1000) }),
  () => shoot('cari-tab', { theme: 'light', scene: 'komodo' }, async (l) => { await open(l); await l.command('cari-tab'); await sleep(400); l.type('ri'); await sleep(600) }),
  () => shoot('pengaturan', { theme: 'light' }, async (l) => { await l.command('pengaturan'); await sleep(1200) }),
  () => shoot('pengaturan-terminal', { theme: 'light' }, async (l) => { await l.command('pengaturan'); await sleep(1200); await l.page('pengaturan', '[...document.querySelectorAll("h2")].find((x) => x.textContent === "Terminal").scrollIntoView(), 1') }),
  () => shoot('privat', {}, async (l) => { await l.command('jendela-privat'); await until('halaman privat', () => l.page('tab-baru', 'document.fonts.status === "loaded"')); const id = l.x11('search', '--onlyvisible', '--name', 'Lavora').split('\n'); for (const w of id) l.x11('windowmove', w, 0, 0, 'windowsize', w, 2640, 1650); await sleep(4000) }),
  () => shoot('galat', { theme: 'light' }, async (l) => { await open(l); await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'navigate', arg: 'tidak-ada.invalid' }) && 1`); await until('galat', async () => (await l.tab()).problem); await sleep(500) }),
  () => shoot('sunting', { theme: 'light', scene: 'bromo-pagi' }, async (l) => { await open(l); await l.command('tandai'); await sleep(600) }),
  () => shoot('saran', { scene: 'sawah' }, async (l) => { await open(l); await l.command('tab-baru'); await sleep(900); l.type('ko'); await sleep(900) }),
]
// Dua sekaligus; lebih dari itu gambar tertinggal di komputer tanpa kartu grafis.
const lane = async () => { for (let f; (f = all.shift());) await f() }
await Promise.all([lane(), lane()])
server.close()
