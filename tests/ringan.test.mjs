// Tab tidur, pemblokir, unduhan, kelompok tab, dan bilah yang diciutkan.
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { site, sleep, until, use } from './bantu.mjs'

const page = (title, body = '') => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`
let web
let ads = 0
// Isinya tidak berulang, supaya potongan yang salah tempat ketahuan.
const LONG = Buffer.from(Uint32Array.from({ length: 1_000_000 }, (_, i) => i).buffer)
const starts = []
const framed = []
before(async () => {
  web = await site({
    '/': page('Beranda'),
    '/satu': page('Satu'),
    '/panjang': page('Panjang', '<div style="height:5000px">isi</div><script>sessionStorage.kunci ??= "nilai " + Date.now()</script>'),
    '/tulis': page('Tulis', '<textarea autofocus style="position:fixed;inset:0;width:100%;height:100%"></textarea>'),
    '/beriklan': page('Beriklan', `<script>const i = new Image(); i.onload = () => { document.title = 'Iklan tampil' }; i.onerror = () => { document.title = 'Iklan diblokir' }
      i.src = 'http://iklan-uji.localhost:' + location.port + '/iklan.svg?' + Math.random()</script>`),
    '/iklan.svg': (_q, res) => { ads++; res.writeHead(200, { 'content-type': 'image/svg+xml' }); res.end('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>') },
    // Iklan biasanya dimuat di dalam bingkai situs lain, dan sering bingkainya sendiri milik jaringan iklan.
    '/berbingkai': page('Berbingkai', `<script>onmessage = (e) => { window.isi = e.data }
      for (const a of ['localhost:' + location.port + '/dalam', 'iklan-uji.localhost:' + location.port + '/iklan.html']) document.write('<iframe src="http://' + a + '"></iframe>')</script>`),
    '/dalam': page('Dalam', `<script>const i = new Image(); i.onload = () => parent.postMessage('tampil', '*'); i.onerror = () => parent.postMessage('diblokir', '*')
      i.src = 'http://iklan-uji.localhost:' + location.port + '/iklan-dalam.svg?' + Math.random()</script>`),
    '/iklan-dalam.svg': (_q, res) => { framed.push('gambar'); res.writeHead(200, { 'content-type': 'image/svg+xml' }); res.end('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>') },
    '/iklan.html': (_q, res) => { framed.push('bingkai'); res.writeHead(200, { 'content-type': 'text/html' }); res.end('<p>iklan') },
    '/berlanjut': (req, res) => {
      const from = Number(/^bytes=(\d+)-/.exec(req.headers.range ?? '')?.[1] ?? 0)
      starts.push(from)
      res.writeHead(from ? 206 : 200, {
        'content-type': 'application/octet-stream', 'accept-ranges': 'bytes', etag: '"tetap"', 'last-modified': 'Mon, 06 Jan 2025 00:00:00 GMT',
        'content-length': LONG.length - from, 'content-disposition': 'attachment; filename="lanjut.bin"', ...(from && { 'content-range': `bytes ${from}-${LONG.length - 1}/${LONG.length}` })
      })
      let at = from
      const send = setInterval(() => { res.write(LONG.subarray(at, at += 100_000)); if (at >= LONG.length) { clearInterval(send); res.end() } }, 100)
      res.on('close', () => clearInterval(send))
    },
    '/lambat': (_q, res) => {
      res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-length': 4_000_000, 'content-disposition': 'attachment; filename="besar.bin"' })
      let n = 0
      const send = setInterval(() => { res.write(Buffer.alloc(100_000, 1)); if (++n === 40) { clearInterval(send); res.end() } }, 100)
      res.on('close', () => clearInterval(send))
    }
  })
})
const folder = mkdtempSync(join(tmpdir(), 'lavora-unduhan-'))
after(() => { web.close(); rmSync(folder, { recursive: true, force: true }) })

const call = (l, name, arg) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:${JSON.stringify(name)},arg:${JSON.stringify(arg)}}) && 1`)
const live = async (l) => (await l.views()).filter((v) => v.label.startsWith('web-')).length
const named = async (l, title) => (await l.state()).tabs.find((t) => t.title === title)
const open = async (l, path, base = web.url) => { await l.command('tab-baru'); return l.go(base + path) }
const second = async (l, cmd) => {
  await l.command(cmd)
  await until('jendela kedua', async () => (await l.windows()).length === 2)
  await until('bilahnya siap', async () => (await l.shell('document.querySelectorAll("[role=tab]").length')) > 0)
}
/** Mulai mengunduh berkas yang butuh empat detik, dan tunggu sampai sebagian isinya tertulis. */
const starting = async (l) => {
  const folder = join(l.home, 'Downloads')
  await l.web(`location.href = '/lambat', 1`)
  await until('mulai ditulis', () => readdirSync(folder).some((f) => statSync(join(folder, f)).size > 0))
}
const finished = async (l) => {
  const file = join(l.home, 'Downloads', 'besar.bin')
  await until('tercatat selesai', async () => (await l.state()).downloads === 0)
  assert.equal(statSync(file).size, 4_000_000, 'berkasnya lengkap')
  await l.command('unduhan')
  await until('selesai di daftar', () => l.page('unduhan', 'document.body.innerText.includes("Pindahkan")'))
}
const asleep = (l, title) => until(title + ' tidur', async () => (await named(l, title)).asleep)

test('ringan', { concurrency: Number(process.env.UJI_SERENTAK ?? 3) }, async (t) => {
  const uji = (name, { cepat = 60, ...options }, run) => t.test(name, { timeout: 60_000 }, (t) => use(t, { env: { LAVORA_UJI_CEPAT: String(cepat) }, ...options }, run))
  const saved = (more) => ({ settings: { onboarded: true, ...more } })
  await Promise.all([
    uji('tab tidur lalu bangun di tempat semula', saved({ memory: 'hemat' }), async (l) => {
      await l.go(web.url + '/')
      await l.go(web.url + '/panjang')
      const key = await l.web('scrollTo(0, 1800), sessionStorage.kunci')
      await open(l, '/satu')
      await asleep(l, 'Panjang')
      assert.equal(await live(l), 1, 'webview-nya benar-benar ditutup')
      assert.ok(await l.shell('!!document.querySelector("[role=tab].tidur")'))
      await call(l, 'activate', (await named(l, 'Panjang')).id)
      await until('gulir kembali', async () => {
        const at = await l.web('[scrollY, history.length, innerHeight, sessionStorage.kunci]')
        assert.ok(Math.abs(at[0] - 1800) < 3, at.join())
        return true
      })
      assert.equal(await l.web('sessionStorage.kunci'), key, 'data sesi tetap ada')
      assert.ok((await l.state()).canBack)
      await l.command('kembali')
      await until('mundur melewati tidur', async () => { const x = await l.tab(); return x.url === web.url + '/' && !x.loading && (await l.state()).canForward })
      await l.command('maju')
      await until('maju lagi', async () => (await l.tab()).url.endsWith('/panjang') && !(await l.state()).canForward)
    }),

    uji('tulisan yang belum dikirim dan situs pilihan tidak ditidurkan', saved({ memory: 'hemat', awakeSites: ['localhost'] }), async (l) => {
      await l.go(web.url + '/tulis')
      const at = await l.origin()
      l.click(700 + at.x, 400 + at.y)
      l.type('surat')
      await until('terketik', async () => (await l.web('document.querySelector("textarea").value')) === 'surat')
      await open(l, '/', web.url.replace('127.0.0.1', 'localhost'))
      await open(l, '/panjang')
      await open(l, '/satu')
      await asleep(l, 'Panjang')
      await sleep(5000)
      assert.equal((await named(l, 'Tulis')).asleep, false, 'tulisan aman')
      assert.equal((await named(l, 'Beranda')).asleep, false, 'situs pilihan tetap bangun')
    }),

    uji('banyak tab, sedikit yang hidup', saved({ memory: 'otomatis' }), async (l) => {
      for (let i = 0; i < 10; i++) await open(l, '/satu?' + i)
      await until('batas', async () => (await live(l)) <= 4)
      assert.equal((await l.state()).tabs.length, 11)
      await call(l, 'activate', (await l.state()).tabs[2].id)
      await until('bangun', async () => { const x = await l.tab(); return !x.asleep && !x.loading && (await l.web('document.title')) === 'Satu' })
    }),

    uji('tidak tidur bila dimatikan, kecuali diminta', saved({ memory: 'mati' }), async (l) => {
      for (let i = 0; i < 5; i++) await open(l, '/satu?' + i)
      await sleep(8000)
      assert.equal(await live(l), 5)
      await l.command('tidurkan')
      await until('semua tidur', async () => (await live(l)) === 1)
    }),

    uji('iklan diblokir, dengan pengecualian per situs', { cepat: 1 }, async (l) => {
      await l.needsAds()
      await l.go(web.url + '/beriklan')
      await until('diblokir', async () => (await l.tab()).title === 'Iklan diblokir')
      assert.equal(ads, 0, 'permintaannya tidak pernah sampai')
      await call(l, 'allow-ads', true)
      await until('diizinkan', async () => (await l.tab()).title === 'Iklan tampil')
      assert.equal(ads, 1)
      await call(l, 'allow-ads', false)
      await until('diblokir lagi', async () => (await l.tab()).title === 'Iklan diblokir')
    }),

    uji('iklan di dalam bingkai situs lain ikut diblokir', { cepat: 1 }, async (l) => {
      await l.needsAds()
      await l.go(web.url + '/berbingkai')
      assert.equal(await until('isi bingkai', () => l.web('window.isi ?? null')), 'diblokir')
      await sleep(300)
      assert.deepEqual(framed, [], 'tidak satu pun permintaannya sampai')
      await call(l, 'allow-ads', true)
      await until('diizinkan', async () => (await l.web('window.isi ?? null')) === 'tampil')
      await until('keduanya dimuat', () => framed.includes('gambar') && framed.includes('bingkai'))
    }),

    uji('unduhan: kemajuan, batal, ulang, dan folder pilihan', { cepat: 1, ...saved({ downloadDir: folder }) }, async (l) => {
      await l.go(web.url + '/')
      await l.web(`location.href = ${JSON.stringify(web.url + '/lambat')}, 1`)
      await l.command('unduhan')
      await until('persen', () => l.page('unduhan', 'Number(document.querySelector("[role=progressbar]")?.ariaValueNow ?? document.querySelector("[role=progressbar]")?.getAttribute("aria-valuenow")) > 3'))
      assert.match(await l.page('unduhan', 'document.body.innerText'), /dari 4/)
      await l.page('unduhan', '[...document.querySelectorAll("button")].find(b => b.textContent === "Batalkan").click()')
      await until('batal', () => l.page('unduhan', 'document.body.innerText.includes("Dibatalkan")'))
      await sleep(1500)
      assert.ok(!(await l.page('unduhan', 'document.body.innerText.includes("terputus")')), 'tetap tercatat dibatalkan')
      await l.page('unduhan', '[...document.querySelectorAll("button")].find(b => b.textContent === "Unduh lagi").click()')
      const file = join(folder, 'besar.bin')
      const inside = () => JSON.stringify(readdirSync(folder).map((f) => [f, statSync(join(folder, f)).size]))
      await until('selesai', async () => existsSync(file) && statSync(file).size === 4_000_000).catch(async (e) => { e.message += ` ${inside()} ${await l.page('unduhan', 'document.body.innerText')}`; throw e })
      assert.equal(readdirSync(folder).length, 1, 'sisa yang dibatalkan ikut dihapus: ' + inside())
      await l.command('unduhan')
      await until('selesai tercatat', () => l.page('unduhan', 'document.body.innerText.includes("Pindahkan")'))
    }),

    uji('unduhan dijeda lalu dilanjutkan', { cepat: 1 }, async (l) => {
      const folder = join(l.home, 'Downloads')
      const has = (what) => l.page('unduhan', what)
      await l.go(web.url + '/')
      await l.web(`location.href = '/berlanjut', 1`)
      await l.command('unduhan')
      await until('sepertiganya', () => has('Number(document.querySelector("[role=progressbar]")?.getAttribute("aria-valuenow")) > 20'))
      if (process.platform === 'linux') return assert.ok(!(await has('!!document.querySelector("[aria-label=Jeda]")')), 'mesin web di Linux tidak punya jeda')
      await has('document.querySelector("[aria-label=Jeda]").click()')
      const at = await until('dijeda', () => has('!!document.querySelector("[aria-label=Lanjutkan]") && document.querySelector(".unduhan small").textContent'))
      assert.match(at, /^Dijeda/)
      await sleep(1500)
      assert.equal(await has('document.querySelector(".unduhan small").textContent'), at, 'tidak bergerak selama dijeda')
      if (process.platform === 'darwin') assert.deepEqual(readdirSync(folder), ['lanjut.bin.unduhan'], 'yang belum lengkap tidak memakai nama aslinya')
      await has('document.querySelector("[aria-label=Lanjutkan]").click()')
      await until('selesai tercatat', () => has('document.body.innerText.includes("Pindahkan")'), 25_000)
      assert.deepEqual(readdirSync(folder), ['lanjut.bin'])
      assert.ok(readFileSync(join(folder, 'lanjut.bin')).equals(LONG), 'isinya utuh')
      // Windows menahan sambungannya selama dijeda; Mac menyambung lagi dan cukup meminta sisanya.
      assert.ok(starts.slice(1).every((from) => from > 0), 'tidak mengulang dari awal: ' + starts)
    }),

    uji('keluar saat mengunduh ditanyakan dulu', { cepat: 1 }, async (l) => {
      await l.go(web.url + '/')
      await starting(l)
      await l.menu('keluar')
      const q = await l.question()
      assert.equal(q.title, 'Keluar dari Lavora?')
      assert.match(q.text, /^"besar\.bin" belum selesai diunduh\./)
      await l.answer(false)
      if (process.platform === 'darwin') {
        await l.ask({ op: 'terminate' })
        assert.equal((await l.question()).title, 'Keluar dari Lavora?', 'keluar lewat Dock juga ditanyakan')
        await l.answer(false)
      }
      await finished(l)
      await (process.platform === 'darwin' ? l.ask({ op: 'terminate' }) : l.menu('keluar'))
      assert.equal(await Promise.race([l.exited.then(() => 'keluar'), sleep(8000, 'masih berjalan', { ref: false })]), 'keluar', 'tidak ada lagi yang perlu ditanyakan')
    }),

    uji('menutup jendela terakhir saat mengunduh', { cepat: 1 }, async (l) => {
      const folder = join(l.home, 'Downloads')
      await l.go(web.url + '/')
      await starting(l)
      await l.command('tutup-tab')
      if (process.platform === 'darwin') {
        // Lavora tetap berjalan tanpa jendela, dan unduhannya juga.
        await until('tanpa jendela', async () => !(await l.windows()).length)
        await until('lengkap', () => existsSync(join(folder, 'besar.bin')) && statSync(join(folder, 'besar.bin')).size === 4_000_000)
        await l.menu('jendela-baru')
        await until('bilahnya siap', async () => (await l.shell('document.querySelectorAll("[role=tab]").length')) > 0)
        return finished(l)
      }
      assert.equal((await l.question()).title, 'Tutup jendela ini?')
      await l.answer(false)
      await sleep(300)
      assert.equal((await l.tab()).url, web.url + '/', 'batal berarti tabnya tetap ada')
      await l.command('tutup-jendela')
      assert.match((await l.question()).text, /besar\.bin/)
      await l.answer(true)
      await until('Lavora berhenti', () => l.p.exitCode !== null)
      await until('bersih', () => !readdirSync(folder).length, 5000).catch((e) => { e.message += ' ' + readdirSync(folder); throw e })
    }),

    uji('jendela privat terakhir bertanya sebelum menghentikan unduhannya', { cepat: 1 }, async (l) => {
      const folder = join(l.home, 'Downloads')
      await second(l, 'jendela-privat')
      await l.go(web.url + '/')
      await starting(l)
      await l.command('tutup-jendela')
      assert.match((await l.question()).text, /besar\.bin/)
      await l.answer(false)
      assert.equal((await l.state()).private, true)
      await l.command('tutup-jendela')
      await l.question()
      await l.answer(true)
      await until('tinggal satu jendela', async () => (await l.windows()).length === 1)
      await until('bersih', () => !readdirSync(folder).length, 5000).catch((e) => { e.message += ' ' + readdirSync(folder); throw e })
      assert.equal((await l.state()).downloads, 0)
    }),

    uji('keluar saat mengunduh tidak meninggalkan berkas setengah jadi', { cepat: 1 }, async (l) => {
      const folder = join(l.home, 'Downloads')
      await l.go(web.url + '/')
      await l.web(`location.href = '/lambat', 1`)
      await until('mulai ditulis', () => readdirSync(folder).some((f) => statSync(join(folder, f)).size > 0))
      await l.quit()
      await until('bersih', () => !readdirSync(folder).length, 5000).catch((e) => { e.message += ' ' + readdirSync(folder); throw e })
      await l.launch()
      await l.command('unduhan')
      await until('tercatat terputus', async () => { assert.match(await l.page('unduhan', 'document.body.innerText'), /besar\.bin[\s\S]*Unduh lagi[\s\S]*Unduhan terputus/); return true })
    }),

    uji('menutup tab tidak memutus unduhannya', { cepat: 1 }, async (l) => {
      await l.go(web.url + '/')
      await open(l, '/satu')
      await starting(l)
      await l.command('tutup-tab')
      await until('tab tertutup', async () => !(await named(l, 'Satu')))
      await finished(l)
    }),

    uji('menidurkan tab tidak memutus unduhannya', { cepat: 1 }, async (l) => {
      await l.go(web.url + '/satu')
      await starting(l)
      await open(l, '/')
      await l.command('tidurkan')
      await asleep(l, 'Satu')
      await finished(l)
    }),

    uji('menutup satu dari dua jendela tidak memutus unduhannya', { cepat: 1 }, async (l) => {
      await l.go(web.url + '/')
      await second(l, 'jendela-baru')
      await l.go(web.url + '/satu')
      await starting(l)
      await l.command('tutup-jendela')
      await until('tinggal satu', async () => (await l.windows()).length === 1)
      await finished(l)
    }),

    uji('kelompok tab: menurut situs, dilipat, dan bertahan', saved({ memory: 'mati', startup: 'restore' }), async (l) => {
      await l.go(web.url + '/')
      await open(l, '/satu')
      await open(l, '/panjang', web.url.replace('127.0.0.1', 'localhost'))
      await open(l, '/satu?2', web.url.replace('127.0.0.1', 'localhost'))
      await l.command('kelompokkan')
      const heads = () => l.shell('[...document.querySelectorAll(".kelompok .nama")].map(e => e.textContent)')
      await until('dua kelompok', async () => (await heads()).length === 2)
      assert.deepEqual(await heads(), ['127.0.0.1', 'Localhost'])
      await l.shell('document.querySelector(".kelompok").click()')
      await until('terlipat', () => l.shell('[...document.querySelectorAll("#daftar-tab [role=tab], [role=tab]")].filter(e => !e.offsetParent).length === 2'))
      await call(l, 'group-rename', { from: 'Localhost', to: 'Kerja: utama' })
      await until('nama baru', async () => (await heads())[1] === 'Kerja: utama')
      await l.quit()
      await l.launch()
      await until('kembali setelah dibuka ulang', async () => (await heads()).join() === '127.0.0.1,Kerja: utama')
      assert.deepEqual((await l.state()).folded, ['127.0.0.1'])
    }),

    uji('bilah diciutkan dan melebar saat mengetik alamat', { cepat: 1 }, async (l) => {
      await l.go(web.url + '/')
      const left = async () => (await l.views()).find((v) => v.label.startsWith('web-')).x
      const wide = await left()
      l.key('ctrl+shift+b')
      await until('ciut', async () => (await left()) === 60)
      const over = await l.shell('[...document.querySelectorAll("body *")].filter(e => e.offsetParent && getComputedStyle(e).position !== "fixed" && e.getBoundingClientRect().right > 61 && !e.closest("svg,#alam")).map(e => e.id || e.className || e.tagName)')
      assert.deepEqual(over, [], 'tidak ada yang terpotong')
      l.key('ctrl+l')
      await until('melebar', async () => (await left()) === wide)
      await sleep(300)
      l.type('satu')
      await until('terketik', async () => (await l.shell('document.querySelector("#alamat input").value')).startsWith('satu'))
      l.key('Escape')
      l.key('Escape')
      await until('ciut lagi', async () => (await left()) === 60)
      l.key('ctrl+shift+b')
      await until('lebar', async () => (await left()) === wide)
    })
  ])
})
