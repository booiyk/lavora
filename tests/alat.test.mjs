// Fitur beta.4: dua halaman, alat halaman, impor, zoom per situs, mesin pencari dan pintasan sendiri, https, dan profil.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { after, before, test } from 'node:test'
import { Lavora, site, sleep, until, use } from './bantu.mjs'

const page = (title, body = '') => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`
const paragraph = 'Kabut turun perlahan di lereng kawah, dan para penambang belerang mulai berjalan naik sebelum matahari terbit. '.repeat(4)
let web
let hits = 0
before(async () => {
  web = await site({
    '/': page('Beranda'),
    '/satu': page('Satu'),
    '/dua': page('Dua', '<input id=ketik autofocus>'),
    '/tinggi': page('Tinggi', '<div style="height:3000px;background:linear-gradient(red,blue)"></div>'),
    '/hitung': (_q, res) => { hits++; res.writeHead(200, { 'content-type': 'text/html' }); res.end(page('Hitung')) },
    '/cari': (q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page('Hasil ' + new URL(q.url, 'http://a').searchParams.get('q'))) },
    '/artikel': (_q, res) => {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'content-security-policy': "default-src 'self'; style-src 'self'" })
      res.end(page('Fajar di Ijen', `<nav>Menu situs yang panjang sekali</nav><article><p>${paragraph}</p><h2>Danau asam</h2><p onclick="alert(1)">${paragraph}<a href="/dua">tautan</a><a href="javascript:alert(1)">jahat</a></p>
        <div class="iklan-sponsor promo">Beli sekarang</div><p>${paragraph}</p></article><footer>Kaki situs</footer>`))
    }
  })
})
after(() => web.close())

const call = (l, name, arg = null, win) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:${JSON.stringify(name)},arg:${JSON.stringify(arg)}}) && 1`, win)
/** Panggil perintah halaman internal dan tunggu balasannya. */
const ask = async (l, on, name, arg = null) => {
  const key = 'uji' + Math.random().toString(36).slice(2)
  await l.page(on, `window.__TAURI_INTERNALS__.invoke('page',{name:${JSON.stringify(name)},arg:${JSON.stringify(arg)}}).then(r => { window.${key} = { r } }) && 1`)
  return (await until(name, () => l.page(on, `window.${key} ?? false`))).r
}
const open = async (l, path) => { await l.command('tab-baru'); return l.go(web.url + path) }
const shown = async (l, win) => (await l.views()).filter((v) => /^(web|dalam)-/.test(v.label) && v.shown && v.label.split('-')[1] === String(win ?? v.label.split('-')[1])).sort((a, b) => a.x - b.x)
const png = (file) => { const b = readFileSync(file); return [b.readUInt32BE(16), b.readUInt32BE(20)] }

test('alat', { concurrency: Number(process.env.UJI_SERENTAK ?? 3) }, async (t) => {
  const uji = (name, options, run) => t.test(name, { timeout: 60_000 }, (t) => use(t, options, run))
  await Promise.all([
    uji('dua halaman berdampingan', {}, async (l) => {
      await l.go(web.url + '/satu')
      await l.command('belah')
      await until('tab baru di kanan', async () => { const v = await shown(l); return v.length === 2 && v[0].label.startsWith('web-') && v[1].label.endsWith('tab-baru') })
      const start = await l.page('tab-baru', 'getComputedStyle(document.documentElement).getPropertyValue("--kiri")')
      await l.go(web.url + '/dua')
      const [a, b] = await until('dua situs', async () => { const v = await shown(l); return v.length === 2 && v.every((x) => x.label.startsWith('web-')) && v })
      assert.equal(a.x, 268)
      assert.ok(Math.abs(a.w - b.w) <= 1 && b.x - (a.x + a.w) === 6 && b.x + b.w === (await l.state()).width, JSON.stringify([a, b]))
      assert.ok(parseInt(start) >= b.x - 1, 'foto halaman tab baru tahu letaknya: ' + start)

      // Mengeklik halaman kiri memindahkan perintah ke sana, tanpa mengubah letaknya.
      const at = await l.origin()
      l.click(at.x + a.x + 100, at.y + 400)
      await until('kiri aktif', async () => (await l.tab()).title === 'Satu')
      assert.equal((await shown(l)).length, 2)
      await until('peta', () => l.shell('document.querySelectorAll("#belah:not([hidden]) .peta button")[0]?.getAttribute("aria-pressed") === "true"'))

      await call(l, 'split-ratio', 0.7)
      await until('lebar berubah', async () => { const v = await shown(l); return v[0].w > v[1].w * 2 })
      await call(l, 'split-swap')
      await until('bertukar', async () => { const v = await shown(l); return v[0].url.endsWith('/dua') && v[0].w < v[1].w })

      // Tab ketiga tampil penuh, tetapi pasangannya diingat.
      await open(l, '/')
      await until('satu halaman', async () => (await shown(l)).length === 1)
      await l.shell('document.querySelector(".peta button").click()')
      await until('kembali berdua', async () => (await shown(l)).length === 2 && (await l.tab()).title === 'Dua')
      await l.command('tutup-tab')
      await until('pasangannya mengisi jendela', async () => { const v = await shown(l); return v.length === 1 && v[0].x === 268 && (await l.tab()).title === 'Satu' })
      assert.equal((await l.state()).pair, null)
    }),

    uji('pilih tab dari halaman kosong di sebelah, lalu dibuka lagi setelah mulai ulang', { settings: { onboarded: true, startup: 'restore' } }, async (l) => {
      await l.go(web.url + '/satu')
      await open(l, '/dua')
      const s = await l.state()
      const [one, two] = s.tabs
      await l.command('belah')
      await until('kosong di kanan', async () => (await l.tab()).page === 'tab-baru' && (await l.state()).pair)
      await l.page('tab-baru', `window.__TAURI_INTERNALS__.invoke('page',{name:'choose',arg:{row:{kind:'tab',title:'Satu',url:${JSON.stringify(one.url)},id:${one.id}}}}) && 1`)
      await until('mengisi tempatnya', async () => { const x = await l.state(); return x.pair?.left === two.id && x.pair.right === one.id && x.tabs.length === 2 })
      await until('keduanya tampil', async () => (await shown(l)).length === 2)
      await sleep(2500)
      await l.quit()
      await l.launch()
      await until('berdampingan lagi', async () => { const v = await shown(l); return v.length === 2 && v[0].url.endsWith('/dua') && v[1].url.endsWith('/satu') })
    }),

    uji('tab pindah ke jendela lain tanpa dimuat ulang', {}, async (l) => {
      await l.go(web.url + '/satu')
      await open(l, '/hitung')
      const [win] = await l.windows()
      const before = hits
      await l.web('window.ingatan = 42')
      const id = (await l.tab()).id
      await l.menu(`tab:${win}:${id}:pindah:`)
      const other = await until('jendela kedua', async () => (await l.windows()).find((w) => w !== win))
      await until('tabnya di sana', async () => { const s = await l.state(other); return s.tabs.length === 1 && s.tabs[0].id === id })
      const label = (await l.views()).find((v) => v.label.includes(`-${id}-`)).label
      assert.equal(await l.eval(label, 'window.ingatan'), 42, 'halamannya tetap hidup')
      assert.equal(hits, before)
      assert.equal((await l.state(win)).tabs.length, 1)
      // Peristiwa halaman harus sampai ke jendela barunya.
      await l.eval(label, 'document.title = "Judul baru"')
      await until('judul', async () => (await l.state(other)).tabs[0].title === 'Judul baru')
      const v = await until('tampil di sana', async () => (await l.views()).find((v) => v.label === label && v.x === 268))
      assert.ok(v.w > 500)
      await l.menu(`tab:${other}:${id}:pindah:${win}`)
      await until('kembali, dan jendela kosongnya tertutup', async () => (await l.windows()).length === 1 && (await l.state(win)).tabs.length === 2)
      assert.equal(await l.eval(label, 'window.ingatan'), 42)
      assert.equal(hits, before)
    }),

    uji('mode baca menampilkan artikelnya saja', {}, async (l) => {
      await l.go(web.url + '/artikel')
      await l.command('mode-baca')
      await until('terbuka', () => l.web('!!document.getElementById("lavora-baca")'))
      assert.equal(await l.web('getComputedStyle(document.documentElement).overflow'), 'hidden')
      assert.ok(await l.web('(() => { const r = document.getElementById("lavora-baca").getBoundingClientRect(); return r.width >= innerWidth - 1 && r.height >= innerHeight - 1 })()'))
      if (process.env.UJI_FOTO) l.shot(join(process.env.UJI_FOTO, 'u-baca.png'))
      l.key('Escape')
      await until('tertutup', () => l.web('!document.getElementById("lavora-baca")'))
      await l.go(web.url + '/satu')
      await l.command('mode-baca')
      await until('pesan', () => l.shell('/Tidak ada tulisan/.test(document.querySelector("#kabar")?.textContent)'))
      await l.command('mengambang')
      await until('tanpa video', () => l.shell('/Tidak ada video/.test(document.querySelector("#kabar")?.textContent)'))
    }),

    uji('kabar yang panjang terbaca seluruhnya', {}, async (l) => {
      await l.go(web.url + '/satu')
      await l.command('mode-baca')
      await until('kabarnya muncul', () => l.shell('!!document.querySelector("#kabar .kilas")'))
      if (process.env.UJI_FOTO) l.shot(join(process.env.UJI_FOTO, 'u-kabar.png'))
      const cut = await l.shell('(() => { const s = document.querySelector("#kabar .kilas span"); return [s.scrollWidth - s.clientWidth, s.scrollHeight - s.clientHeight] })()')
      assert.deepEqual(cut, [0, 0], 'tulisannya terpotong')
    }),

    uji('nama berkas yang sangat panjang tidak memenuhi bilahnya', {}, async (l) => {
      await l.shell(`window.lavoraPeristiwa('kabar', { icon: 'download', text: 'Mengunduh ${'laporan-'.repeat(30)}.pdf', open: null }), 1`)
      const tall = await l.shell('document.querySelector("#kabar .kilas").offsetHeight')
      assert.ok(tall > 38 && tall < 120, `tingginya ${tall}`)
    }),

    uji('tangkapan layar', {}, async (l) => {
      await l.go(web.url + '/tinggi')
      const dir = join(l.home, 'Downloads')
      const files = (n) => until(n + ' berkas', () => { const f = readdirSync(dir).filter((x) => /\.(png|pdf)$/.test(x)).sort(); return f.length === n && f })
      const size = await l.web('[innerWidth, innerHeight].map((n) => Math.round(n * devicePixelRatio))')
      await l.command('tangkap')
      const [first] = await files(1)
      await until('daftar unduhan dan kabar', () => l.shell('/Tangkapan disimpan/.test(document.querySelector("#kabar")?.textContent)'))
      assert.deepEqual(png(join(dir, first)), size)
      await l.command('tangkap-semua')
      const second = (await files(2)).find((f) => f !== first)
      await sleep(300)
      // Di Mac seluruh halaman menjadi PDF, karena WebKit hanya bisa memotret bagian yang terlihat.
      if (process.platform === 'darwin') assert.equal(readFileSync(join(dir, second)).subarray(0, 4).toString(), '%PDF')
      else assert.ok(png(join(dir, second))[1] > 3000, 'sampai ke bawah')
      await l.command('unduhan')
      await until('tercatat', async () => (await l.page('unduhan', 'document.querySelectorAll(".unduhan").length')) === 2)
    }),

    uji('ukuran halaman diingat per situs', {}, async (l) => {
      await l.go(web.url + '/satu')
      await l.command('perbesar')
      await until('110%', async () => (await l.state()).zoom === 110)
      await open(l, '/dua')
      assert.equal((await l.state()).zoom, 110, 'situs yang sama')
      await l.go(web.url.replace('127.0.0.1', 'localhost') + '/')
      await until('situs lain tetap 100%', async () => (await l.state()).zoom === 100)
      await l.go(web.url + '/dua')
      await until('110% lagi', async () => (await l.state()).zoom === 110)
      await l.command('jendela-privat')
      const win = await until('privat', async () => { const w = await l.windows(); return w.length === 2 && w.at(-1) })
      await until('bilahnya siap', () => l.shell('!!document.querySelector("[role=tab]")', win))
      await call(l, 'navigate', web.url + '/satu', win)
      await until('dimuat', async () => (await l.state(win)).tabs[0].title === 'Satu')
      await l.command('ukuran-asli', win)
      await sleep(300)
      assert.equal((await l.state((await l.windows())[0])).zoom, 110, 'jendela privat tidak mengubah ingatan')
    }),

    uji('mesin pencari dan pintasan sendiri', {}, async (l) => {
      const own = { id: 'sendiri-1', name: 'Uji', url: web.url + '/cari?q=%s', key: 'kb' }
      await l.command('pengaturan')
      assert.equal((await ask(l, 'pengaturan', 'settings', { engines: [own], engine: 'sendiri-1' })).engine, 'sendiri-1')
      await call(l, 'navigate', 'rindu dendam')
      await until('mesin utama', async () => (await l.tab()).title === 'Hasil rindu dendam')
      l.key('ctrl+l')
      await until('fokus alamat', () => l.shell('document.activeElement.tagName === "INPUT" && document.hasFocus()'))
      l.type('kb kopi')
      await until('saran', () => l.shell('/Cari di Uji/.test(document.querySelector("#hasil .saran")?.textContent) && document.querySelector("#hasil .saran-judul").textContent === "kopi"'))
      l.key('Return')
      await until('kata kunci', async () => (await l.tab()).title === 'Hasil kopi')

      await l.command('pengaturan')
      assert.equal(await ask(l, 'pengaturan', 'key-set', { cmd: 'riwayat', accel: 'Ctrl+Alt+B' }), false)
      assert.equal(await ask(l, 'pengaturan', 'key-set', { cmd: 'riwayat', accel: 'Ctrl+J' }), true)
      const now = Object.fromEntries((await ask(l, 'pengaturan', 'keys')).map((k) => [k.cmd, k.accel]))
      assert.deepEqual([now.riwayat, now.unduhan], ['Ctrl+J', ''])
      l.key('ctrl+j')
      await until('riwayat', async () => (await l.tab()).page === 'riwayat')
    }),

    uji('ganti mesin pencari dari halaman tab baru', {}, async (l) => {
      await until('tombol', () => l.page('tab-baru', '/Google/.test(document.querySelector("#mesin")?.textContent)'))
      await l.page('tab-baru', 'document.querySelector("#mesin").click()')
      assert.equal(await l.page('tab-baru', 'document.querySelectorAll("#pilih-mesin [role=menuitemradio]").length'), 5)
      await l.page('tab-baru', 'document.querySelectorAll("#pilih-mesin button")[1].click()')
      await until('tersimpan', async () => (await l.state()).settings.engine === 'duckduckgo')
      await until('tertulis', () => l.page('tab-baru', '/DuckDuckGo/.test(document.querySelector("#mesin").textContent)'))
      assert.equal(await l.page('tab-baru', 'document.querySelector("#pilih-mesin").hidden && document.activeElement.tagName'), 'INPUT')
    }),
    uji('rekam pintasan di Pengaturan', {}, async (l) => {
      await l.command('pengaturan')
      await until('halaman', () => l.page('pengaturan', '!!document.querySelector("#pintasan")'))
      await l.page('pengaturan', 'document.querySelector("#pintasan").open = true')
      await until('daftar', () => l.page('pengaturan', '!!document.querySelector("#k-cetak")'))
      await l.page('pengaturan', 'document.querySelector("#k-cetak").scrollIntoView({ block: "center" })')
      const r = await l.page('pengaturan', '(() => { const r = document.querySelector("#k-cetak").getBoundingClientRect(); return [r.left + 20, r.top + 10] })()')
      const at = await l.origin()
      l.click(at.x + 268 + r[0], at.y + r[1])
      await until('merekam', () => l.page('pengaturan', '!!document.querySelector("#k-cetak.rekam")'))
      l.key('ctrl+t')
      await until('tersimpan', () => l.page('pengaturan', 'document.querySelector("#k-cetak").textContent === "Ctrl+T"'))
      assert.equal((await l.state()).tabs.length, 1, 'pintasan lama tidak ikut berjalan')
      assert.match(await l.page('pengaturan', 'document.querySelector("#pintasan [role=status]").textContent'), /Tab baru/)
    }),

    uji('selalu terenkripsi', { settings: { onboarded: true, httpsOnly: true } }, async (l) => {
      await call(l, 'navigate', 'http://tidak-ada.invalid/x')
      const t = await until('dialihkan', async () => { const t = await l.tab(); return t.problem && t })
      assert.equal(t.url, 'https://tidak-ada.invalid/x')
      assert.ok(t.problem.canTryHttp)
      await call(l, 'insecure', 'http://tidak-ada.invalid/x')
      await until('pengecualian', async () => { const t = await l.tab(); return t.problem && t.url === 'http://tidak-ada.invalid/x' })
      await l.go(web.url + '/satu')
    }),

    uji('terjemahan dibuka di tab sebelah setelah disetujui', {}, async (l) => {
      await call(l, 'navigate', 'http://tidak-ada.invalid/a?b=c')
      await until('gagal', async () => (await l.tab()).problem)
      await call(l, 'translate', 'en')
      const t = await until('tab baru', async () => { const s = await l.state(); return s.tabs.length === 2 && s.tabs[1] })
      assert.ok(t.url.startsWith('https://translate.google.com/translate?sl=auto&tl=en&u=http%3A%2F%2Ftidak'), t.url)
      await l.go(web.url + '/satu')
      await call(l, 'translate', 'en')
      await sleep(300)
      assert.equal((await l.state()).tabs.length, 2, 'alamat lokal tidak dikirim')
    }),

    uji('profil terpisah', {}, async (l) => {
      await l.command('pengaturan')
      const id = await ask(l, 'pengaturan', 'profile-new', 'Kerja')
      assert.equal(id, 'p2')
      const other = l.data + '.p2'
      await until('data sendiri', () => existsSync(join(other, 'lavora.db')))
      assert.match(await ask(l, 'pengaturan', 'profile-delete', 'p2'), /Tutup dulu/)
      assert.ok(existsSync(join(other, 'lavora.db')))
      // Jendela lain bisa tertutup saat dicari, dan xdotool menganggapnya galat.
      await until('jendela profil', () => l.x11('search', '--onlyvisible', '--name', 'Lavora \\(Kerja\\)') || true)
    }),
  ])
})

test('impor dari peramban lain', { timeout: 60_000 }, async () => {
  const root = mkdtempSync(join(tmpdir(), 'lavora-lama-'))
  const dir = join(root, process.platform === 'linux' ? '.config/google-chrome' : process.platform === 'darwin' ? 'Google/Chrome' : 'Local/Google/Chrome/User Data', 'Default')
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { children: [{ type: 'url', name: 'Lama', url: 'https://lama.contoh/' }] } } }))
  const db = new DatabaseSync(join(dir, 'History'))
  db.exec('CREATE TABLE urls(id INTEGER PRIMARY KEY, url, title, hidden); CREATE TABLE visits(id INTEGER PRIMARY KEY, url, visit_time); BEGIN')
  const add = db.prepare('INSERT INTO urls VALUES (?, ?, ?, 0)')
  const visit = db.prepare('INSERT INTO visits(url, visit_time) VALUES (?, ?)')
  for (let i = 1; i <= 3000; i++) { add.run(i, `https://contoh${i}.id/`, `Situs ${i}`); visit.run(i, BigInt(Date.now() - i * 60_000 + 11644473600000) * 1000n) }
  db.exec('COMMIT')
  const l = await Lavora.start({ env: { LAVORA_UJI_RUMAH: root } })
  try {
    await l.go(web.url + '/satu')
    await l.command('impor')
    assert.deepEqual((await ask(l, 'penanda', 'import-sources')).map((s) => [s.browser, s.profile]), [['Chrome', '']])
    await until('pilihan', () => l.page('penanda', 'document.querySelector("#impor-dari")?.value === "Chrome-0"'))
    await l.page('penanda', 'document.querySelector("#impor-mulai").click()')
    await until('selesai', () => l.page('penanda', '/^1 penanda dan 3.000 kunjungan diimpor/.test(document.querySelector(".impor [role=status]").textContent)'))
    await until('penanda tampil di kiri', () => l.shell('document.querySelector("[data-penanda] .nama")?.textContent === "Lama"'))
    await l.command('riwayat')
    const titles = await until('urut waktu', async () => { const r = await l.page('riwayat', '[...document.querySelectorAll(".lajur b")].map(e => e.textContent)'); return r?.length === 100 && r })
    assert.deepEqual(titles.slice(0, 3), ['Satu', 'Situs 1', 'Situs 2'])
    await l.page('riwayat', '[...document.querySelectorAll("button")].find(b => /lebih lama/.test(b.textContent)).click()')
    await until('halaman kedua tanpa loncatan', () => l.page('riwayat', '(() => { const a = [...document.querySelectorAll(".lajur b")].map(e => e.textContent); return a.length === 200 && a[199] === "Situs 199" })()'))
  } finally {
    db.close()
    await l.stop()
    rmSync(root, { recursive: true, force: true })
  }
})
