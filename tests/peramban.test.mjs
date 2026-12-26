import assert from 'node:assert/strict'
import { existsSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { site, sleep, until, use } from './bantu.mjs'

const page = (title, body = '') => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`
let web, visitor
before(async () => {
  web = await site({
    '/': page('Beranda', '<a id=dua href="/dua">ke dua</a><br><a id=baru target=_blank href="/dua">tab baru</a><br><a id=surat href="mailto:halo@contoh.id">surat</a>'),
    '/dua': page('Halaman dua'),
    '/kopi': page('Kopi Gayo', '<p>kopi kopi teh</p>'),
    '/spa': page('Aplikasi', '<script>setTimeout(()=>{history.pushState({}, "", "/spa/isi"); document.title="Isi"}, 300)</script>'),
    '/video': page('Video', '<button id=layar style="position:fixed;inset:0;width:100%" onclick="document.documentElement.requestFullscreen()">layar</button>'),
    '/jahat': page('Jahat', `<script>
      window.hasil = {}
      const coba = async (n, f) => { try { hasil[n] = 'lolos: ' + await f() } catch (e) { hasil[n] = 'ditolak' } }
      const T = window.__TAURI_INTERNALS__
      Promise.all([
        coba('shell', () => T.invoke('shell', { name: 'new-tab', arg: null })), coba('page', () => T.invoke('page', { name: 'history', arg: {} })),
        coba('pembaruan', () => T.invoke('plugin:updater|check', {})), coba('buka', () => T.invoke('plugin:opener|open_url', { url: 'https://example.com' })),
        coba('dialog', () => T.invoke('plugin:dialog|open', { options: {} })),
        coba('ikon', async () => { const r = await fetch('lavora://localhost/_/ikon?h=127.0.0.1'); if (!r.ok) throw 0; return r.status })
      ]).then(() => { hasil.selesai = true })
      for (let i = 0; i < 5; i++) window.open('/dua')
      location.href = 'lavora-latar:' + encodeURIComponent(location.origin + '/dua')
    </script>`),
    '/hilang': (_q, res) => { res.writeHead(404, { 'content-type': 'text/html' }); res.end(page('Tidak ada di sini')) },
    '/diam': (_q, res) => { res.writeHead(204); res.end() },
    // Sambungannya diputus, dan pemeriksaan sebabnya (HEAD) dibiarkan menunggu.
    '/putus': (req) => { if (req.method === 'GET') req.socket.destroy() },
    // Tidak pernah selesai dimuat, sedangkan pemeriksaan sebabnya langsung dijawab.
    '/gantung': (req, res) => { if (req.method === 'HEAD') res.end() },
    '/kue': (req, res) => {
      res.writeHead(200, { 'content-type': 'text/html', 'set-cookie': 'nama=lavora; Max-Age=3600' })
      res.end(page('Kue', `<p id=kue>${req.headers.cookie ?? 'kosong'}</p>`))
    },
    '/berkas': (_q, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="laporan.bin"' }); res.end(Buffer.alloc(50_000, 7)) },
    // Seperti Wikipedia: yang tidak menyebut perambannya ditolak.
    '/ikon.png': (req, res) => {
      const known = req.headers['user-agent'] === visitor
      res.writeHead(known ? 200 : 403, { 'content-type': 'image/png' })
      res.end(known ? readFileSync(new URL('../src-tauri/icons/32x32.png', import.meta.url)) : '')
    },
    '/berikon': (req, res) => { visitor = req.headers['user-agent']; res.writeHead(200, { 'content-type': 'text/html' }); res.end(page('Berikon', '<link rel=icon href="/ikon.png">')) }
  })
})
after(() => web.close())

const rows = (l) => l.shell('[...document.querySelectorAll("#hasil .saran-judul")].map(e => e.textContent)')
const tabs = async (l) => (await l.state()).tabs.map((t) => t.title)
const call = (l, name, arg) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: ${JSON.stringify(name)}, arg: ${JSON.stringify(arg)} }) && 1`)
const broken = (l, cause) => until(`gagal karena ${cause}`, async () => {
  const p = (await l.tab()).problem
  assert.match(p?.cause ?? '', cause, JSON.stringify(p))
  return p
})

test('peramban', { concurrency: Number(process.env.UJI_SERENTAK ?? 3) }, async (t) => {
  const uji = (name, options, run) => t.test(name, { timeout: 60_000 }, (t) => use(t, options, run))
  await Promise.all([
    uji('menjelajah, kembali, maju, dan aplikasi satu halaman', {}, async (l) => {
      assert.equal((await l.go(web.url + '/')).title, 'Beranda')
      await l.web('document.querySelector("#dua").click()')
      await until('halaman dua', async () => (await l.tab()).title === 'Halaman dua' && (await l.state()).canBack)
      await l.command('kembali')
      await until('kembali', async () => (await l.tab()).url === web.url + '/' && (await l.state()).canForward)
      await l.command('maju')
      await until('maju', async () => (await l.tab()).url.endsWith('/dua'))
      await l.go(web.url + '/spa')
      await until('alamat berubah tanpa muat ulang', async () => (await l.tab()).url.endsWith('/spa/isi') && (await l.tab()).title === 'Isi')
      await l.command('riwayat')
      const list = await until('riwayat', async () => { const r = await l.page('riwayat', '[...document.querySelectorAll(".lajur b")].map(e => e.textContent)'); return r?.length >= 4 && r })
      assert.deepEqual([...new Set(list)].sort(), ['Aplikasi', 'Beranda', 'Halaman dua', 'Isi'])
    }),

    uji('semua tab dan penanda ada di kiri, halaman mengisi sisanya', {}, async (l) => {
      await l.go(web.url + '/')
      const [side, view] = await Promise.all(['sisi-', 'web-'].map(async (p) => (await l.views()).find((v) => v.label.startsWith(p))))
      assert.deepEqual([side.x, side.w, view.x, view.y], [0, 268, 268, 0])
      assert.equal(side.h, view.h)
      const at = await l.shell('["#daftar-penanda", "[role=tablist]", "#alamat"].map(q => { const r = document.querySelector(q).getBoundingClientRect(); return [r.left, r.right] })')
      for (const [left, right] of at) assert.ok(left >= 0 && right <= 268)
      await l.shell('window.__TAURI_INTERNALS__.invoke("shell", { name: "sidebar-width", arg: { width: 340, done: true } }) && 1')
      await until('lebar baru', async () => (await l.views()).some((v) => v.label.startsWith('web-') && v.x === 340))
    }),

    uji('mengetik di kolom alamat memberi saran dan melengkapi alamat', {}, async (l) => {
      await l.go(web.url + '/kopi')
      await l.go(web.url + '/dua')
      l.key('ctrl+l')
      await until('fokus alamat', () => l.shell('document.activeElement.tagName === "INPUT" && document.hasFocus()'))
      l.type('kopi')
      const found = await until('saran', async () => { const r = await rows(l); return r.length > 1 && r })
      assert.ok(found.includes('Kopi Gayo'), JSON.stringify(found))
      l.key('Down')
      l.key('Return')
      await until('kopi terbuka', async () => (await l.tab()).title === 'Kopi Gayo')
      assert.equal(await l.shell('document.querySelector("#isi").hidden'), false, 'daftar tab tampil lagi')
      l.key('ctrl+l')
      l.type('teh')
      await until('saran', async () => (await rows(l)).length > 0)
      l.key('Escape')
      await until('kembali ke daftar', () => l.shell('!document.querySelector("#isi").hidden && document.querySelector("#alamat input").value === "127.0.0.1"'))
    }),

    uji('pencarian tab', {}, async (l) => {
      await l.go(web.url + '/kopi')
      l.key('ctrl+t')
      await until('tab baru', async () => (await l.state()).tabs.length === 2)
      await l.go(web.url + '/dua')
      l.key('ctrl+t')
      await until('tab ketiga', async () => (await l.state()).tabs.length === 3)
      l.key('ctrl+shift+a')
      const all = await until('daftar tab', async () => { const r = await rows(l); return r.length && r })
      assert.deepEqual([...all].sort(), ['Halaman dua', 'Kopi Gayo'])
      await until('fokus', () => l.shell('document.hasFocus() && document.activeElement.getAttribute("aria-label") === "Cari tab"'))
      l.type('gayo')
      await until('tersaring', async () => (await rows(l)).length === 1)
      l.key('Return')
      await until('pindah', async () => (await l.tab()).title === 'Kopi Gayo')
      assert.equal((await l.state()).tabs.length, 2, 'tab baru yang kosong ditutup')
    }),

    uji('penanda: tandai, folder, urutan, dan buka', {}, async (l) => {
      const call = (name, arg) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell', ${JSON.stringify({ name, arg })}) && 1`)
      await l.go(web.url + '/kopi')
      l.key('ctrl+d')
      await until('panel penanda', () => l.shell('document.querySelector("#panel h2")?.textContent === "Penanda ditambahkan"'))
      l.key('Tab')
      l.type('Minuman')
      l.key('Return')
      await until('masuk folder', async () => (await l.state()).bookmarks[0]?.folder === 'Minuman')
      assert.equal((await l.state()).bookmarked, true)
      await until('folder tampil', () => l.shell('!!document.querySelector("#daftar-penanda [aria-expanded]")'))
      await l.shell('document.querySelector("#daftar-penanda [aria-expanded]").click()')
      await until('folder terbuka', () => l.shell('document.querySelector("#daftar-penanda .dalam .nama")?.textContent === "Kopi Gayo"'))
      await call('bookmark-save', { id: 0, url: web.url + '/dua', title: 'Dua', folder: '' })
      const [first, second] = await until('dua penanda', async () => { const b = (await l.state()).bookmarks; return b.length === 2 && b })
      await call('bookmark-move', { id: second.id, before: first.id })
      await until('urutan baru', async () => (await l.state()).bookmarks[0].title === 'Dua')
      await l.shell('[...document.querySelectorAll("[data-penanda]")].find(e => e.querySelector(".nama").textContent === "Dua").click()')
      await until('tab baru dari penanda', async () => (await l.tab()).url.endsWith('/dua') && (await l.state()).tabs.length === 2)
      await l.shell('[...document.querySelectorAll("[data-penanda]")].find(e => e.querySelector(".nama").textContent === "Kopi Gayo").click()')
      await until('pindah ke tab yang sudah ada', async () => (await l.tab()).title === 'Kopi Gayo')
      assert.equal((await l.state()).tabs.length, 2)
    }),

    uji('alas tab aktif, pemandangan, dan folder tertutup', {}, async (l) => {
      const place = () => l.shell(`(() => { const p = document.querySelector('.pil-tab').getBoundingClientRect(), t = document.querySelector('[role=tab][aria-selected=true]').getBoundingClientRect()
        return Math.max(Math.abs(p.x - t.x), Math.abs(p.y - t.y), Math.abs(p.width - t.width), Math.abs(p.height - t.height)) < 1.5 })()`)
      const wide = () => l.shell('document.documentElement.classList.contains("lega")')
      await l.go(web.url + '/kopi')
      await until('pemandangan tampak', wide)
      await l.command('sematkan')
      await until('alas pada tab tersemat', place)
      for (let i = 0; i < 3; i++) { await l.command('tab-baru'); await l.go(web.url + '/dua') }
      await until('alas pada tab terakhir', place)
      await l.command('tutup-tab')
      await until('alas pindah setelah ditutup', place)
      for (let i = 0; i < 16; i++) await l.command('tab-baru')
      await until('pemandangan menyingkir saat tab penuh', async () => !(await wide()))
      await until('alas ikut saat digulir', place)
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'bookmark-save', arg: { id: 0, url: 'https://contoh.test/', title: 'Dalam', folder: 'Tutup' } }) && 1`)
      await until('isi folder tertutup tersembunyi', () => l.shell('getComputedStyle(document.querySelector(".anak")).visibility === "hidden" && document.querySelector(".anak").offsetHeight === 0'))
    }),
    uji('seret tab dengan tetikus', {}, async (l) => {
      for (const p of ['/kopi', '/dua', '/']) { await l.go(web.url + p); await l.command('tab-baru') }
      await until('empat tab', async () => (await l.state()).tabs.length === 4)
      const offset = await l.origin()
      const place = (title) => l.shell(`(() => { const r = [...document.querySelectorAll('[role=tab]')].find(e => e.querySelector('.nama').textContent === ${JSON.stringify(title)}).getBoundingClientRect(); return [r.x + 60, r.y, r.height] })()`)
      const [x, y, h] = await place('Beranda')
      const [, top] = await place('Kopi Gayo')
      l.x11('mousemove', x + offset.x, y + h / 2 + offset.y, 'mousedown', 1)
      for (let i = 1; i <= 8; i++) { l.x11('mousemove', x + offset.x, Math.round(y + h / 2 + (top + 5 - y - h / 2) * i / 8) + offset.y); await sleep(40) }
      l.x11('mouseup', 1)
      await until('urutan berubah', async () => (await tabs(l))[0] === 'Beranda')
      assert.deepEqual(await tabs(l), ['Beranda', 'Kopi Gayo', 'Halaman dua', 'Tab baru'])
    }),

    uji('tab: latar, tersemat, duplikat, tutup, dan buka lagi', {}, async (l) => {
      await l.go(web.url + '/')
      const { id, win } = { id: (await l.tab()).id, win: (await l.windows())[0] }
      await l.web('document.querySelector("#baru").click()')
      await until('target blank', async () => (await l.tab()).title === 'Halaman dua')
      l.key('ctrl+w')
      await until('kembali ke pembuka', async () => (await l.state()).active === id)
      const offset = await l.origin()
      const [x, y] = await l.web('(() => { const r = document.querySelector("#dua").getBoundingClientRect(); return [r.x + 8, r.y + 8] })()')
      l.click(268 + x + offset.x, y + offset.y, 2)
      await until('klik tengah', async () => (await l.state()).tabs.length === 2)
      assert.equal((await l.state()).active, id, 'tetap di tab asal')
      l.x11('mousemove', 268 + x + offset.x, y + offset.y, 'keydown', 'ctrl', 'click', 1, 'keyup', 'ctrl')
      await until('ctrl klik', async () => (await l.state()).tabs.length === 3)
      await l.menu(`tab:${win}:${id}:duplikat`)
      await until('duplikat', async () => (await l.state()).tabs.length === 4)
      const last = (await l.state()).tabs.at(-1).id
      await l.menu(`tab:${win}:${last}:sematkan`)
      await until('sematan di depan', async () => (await l.state()).tabs[0].id === last && (await l.state()).tabs[0].pinned)
      await until('kotak sematan', () => l.shell('document.querySelectorAll("#sematan [role=tab]").length === 1'))
      await l.menu(`tab:${win}:${id}:tutup-lain`)
      await until('tab lain tertutup', async () => (await l.state()).tabs.length === 2)
      l.key('ctrl+shift+t')
      await until('dibuka lagi', async () => (await l.state()).tabs.length === 3)
      l.key('ctrl+Tab')
      l.key('ctrl+1')
      await until('ke tab pertama', async () => (await l.state()).active === last)
    }),

    uji('situs tidak bisa memerintah Lavora atau membanjiri tab', {}, async (l) => {
      await l.go(web.url + '/jahat')
      const r = await until('semua percobaan', async () => { const h = await l.web('window.hasil'); return h?.selesai && h })
      delete r.selesai
      for (const [name, value] of Object.entries(r)) assert.equal(value, 'ditolak', name)
      await sleep(600)
      assert.equal((await l.state()).tabs.length, 1, 'pop-up tanpa klik dan skema tebakan diabaikan')
      assert.equal((await l.tab()).url, web.url + '/jahat')
      await l.web(`location.href = 'lavora://localhost/pengaturan'`)
      await sleep(500)
      assert.equal((await l.tab()).url, web.url + '/jahat')
    }),

    uji('halaman gagal dibuka dan http ditawarkan', {}, async (l) => {
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'navigate', arg: 'http://127.0.0.1:2/' }) && 1`)
      await broken(l, /tolak/)
      assert.equal(await l.shell('document.querySelector("#masalah h1").textContent'), 'Situs menolak sambungan')
      const views = await l.views()
      assert.ok(views.find((v) => v.label.startsWith('sisi-')).w > 900, 'bilah melebar untuk pesan galat')
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'navigate', arg: 'tidak-ada.invalid' }) && 1`)
      assert.equal((await broken(l, /nama|putus/)).canTryHttp, true)
      await l.go(web.url + '/kopi')
      assert.equal((await l.tab()).problem, null)
      await until('bilah kembali sempit', async () => (await l.views()).find((v) => v.label.startsWith('sisi-')).w === 268)
    }),

    uji('halaman milik situs tidak ditutupi pesan galat', {}, async (l) => {
      const still = async (what) => {
        await sleep(1200)
        const t = await l.tab()
        assert.equal(t.problem, null, what)
        assert.equal(t.url, web.url + '/hilang', what)
        assert.equal(t.loading, false, what)
      }
      assert.equal((await l.go(web.url + '/hilang')).title, 'Tidak ada di sini')
      await still('halaman 404 yang punya isi')
      await l.web(`location.href = '/diam', 1`)
      await still('jawaban kosong 204')
    }),

    uji('tombol kembali dari halaman gagal menuju halaman yang tadi tampil', {}, async (l) => {
      await l.go(web.url + '/kopi')
      await call(l, 'navigate', 'http://127.0.0.1:2/')
      await broken(l, /tolak/)
      await until('bisa kembali', async () => (await l.state()).canBack)
      await l.command('kembali')
      await until('halaman pertama', async () => { const t = await l.tab(); return t.title === 'Kopi Gayo' && t.url === web.url + '/kopi' && !t.problem && !t.loading })
      await l.go(web.url + '/dua')
      await l.web(`location.href = 'http://127.0.0.1:2/lagi', 1`)
      await broken(l, /tolak/)
      await l.command('kembali')
      await until('halaman kedua, bukan yang pertama', async () => { const t = await l.tab(); return t.title === 'Halaman dua' && t.url === web.url + '/dua' && !t.problem && !t.loading })
    }),

    uji('halaman yang dihentikan sebelum terbuka tidak dianggap gagal', {}, async (l) => {
      const icon = (await l.go(web.url + '/kopi')).icon
      await call(l, 'navigate', web.url + '/gantung')
      await until('memuat', async () => { const t = await l.tab(); return t.loading && t.url.endsWith('/gantung') })
      await call(l, 'stop', null)
      await sleep(2000)
      const t = await l.tab()
      assert.deepEqual([t.problem, t.loading, t.url, t.title, t.icon], [null, false, web.url + '/kopi', 'Kopi Gayo', icon], 'yang tampil masih halaman sebelumnya')
    }),

    uji('sebab kegagalan yang terlambat tidak menimpa alamat baru', {}, async (l) => {
      await l.go(web.url + '/')
      await call(l, 'navigate', web.url + '/putus')
      await sleep(3000)
      await l.go(web.url + '/kopi')
      await sleep(8000)
      const t = await l.tab()
      assert.equal(t.problem, null)
      assert.equal(t.url, web.url + '/kopi')
    }),

    uji('membuka alamat yang sama sekali lagi tidak menghilangkan judulnya', {}, async (l) => {
      for (let i = 0; i < 2; i++) {
        await call(l, 'navigate', web.url + '/kopi')
        await until('judul', async () => { const t = await l.tab(); return !t.loading && t.title === 'Kopi Gayo' })
      }
      await sleep(500)
      assert.equal((await l.tab()).title, 'Kopi Gayo')
    }),

    uji('unduhan', {}, async (l) => {
      await l.go(web.url + '/')
      for (let i = 1; i <= 2; i++) {
        // Tanpa ketukan pengguna, Windows menanyakan dulu unduhan kedua dari halaman yang sama.
        await l.go(web.url + '/')
        await l.web(`location.href = '/berkas'`)
        await until('unduhan ke-' + i, () => existsSync(join(l.home, 'Downloads', i === 1 ? 'laporan.bin' : 'laporan (1).bin')) && statSync(join(l.home, 'Downloads', i === 1 ? 'laporan.bin' : 'laporan (1).bin')).size === 50_000)
        await until('selesai', async () => (await l.state()).downloads === 0)
      }
      assert.equal((await l.tab()).url, web.url + '/', 'halaman tidak berpindah')
      assert.equal((await l.tab()).problem, null)
      // Alamat berkas yang diketik tidak pernah tampil sebagai halaman.
      await call(l, 'navigate', web.url + '/berkas')
      await until('unduhan dari alamat yang diketik', () => existsSync(join(l.home, 'Downloads', 'laporan (2).bin')))
      await until('kembali ke halaman yang masih tampil', async () => { const t = await l.tab(); return t.url === web.url + '/' && t.title === 'Beranda' && !t.loading && !t.problem })
      await l.command('unduhan')
      const text = await until('daftar unduhan', async () => { const r = await l.page('unduhan', '[...document.querySelectorAll(".unduhan")].map(e => e.innerText)'); return r?.length === 3 && r })
      assert.match(text[0], /laporan \(2\)\.bin[\s\S]*50 KB, dari 127\.0\.0\.1/)
    }),

    uji('jendela privat tidak meninggalkan jejak', {}, async (l) => {
      await l.go(web.url + '/kue')
      await l.go(web.url + '/kue?lagi')
      assert.equal(await l.web('document.querySelector("#kue").textContent'), 'nama=lavora')
      const normal = (await l.windows())[0]
      await l.command('jendela-privat')
      const secret = await until('jendela privat', async () => { const w = await l.windows(); return w.length === 2 && w.at(-1) })
      await until('siap', async () => (await l.shell('document.querySelectorAll("[role=tab]").length')) > 0)
      assert.equal((await l.state(secret)).private, true)
      await l.go(web.url + '/kue')
      assert.equal(await l.web('document.querySelector("#kue").textContent'), 'kosong')
      await l.go(web.url + '/kopi')
      await l.command('tutup-jendela')
      await until('tertutup', async () => (await l.windows()).length === 1)
      await l.command('riwayat', normal)
      const list = await until('riwayat', async () => { const r = await l.page('riwayat', '[...document.querySelectorAll(".lajur b")].map(e => e.textContent)'); return r?.length && r })
      assert.ok(!list.includes('Kopi Gayo'))
      assert.ok(!readFileSync(join(l.data, 'lavora.db')).includes('/kopi'))
    }),

    uji('sesi: tawaran, lanjutkan, dan tab tersemat', {}, async (l) => {
      await l.go(web.url + '/kopi')
      await l.command('sematkan')
      await l.command('tab-baru')
      await l.go(web.url + '/dua')
      await l.quit()
      await l.launch()
      assert.deepEqual(await tabs(l), ['Kopi Gayo', 'Tab baru'])
      await until('tawaran', () => l.page('tab-baru', '[...document.querySelectorAll(".pil")].some(e => e.textContent === "Lanjutkan 1 tab terakhir")'))
      await l.page('tab-baru', '[...document.querySelectorAll(".pil")].find(e => e.textContent.startsWith("Lanjutkan")).click()')
      await until('dilanjutkan', async () => (await tabs(l)).join() === 'Kopi Gayo,Halaman dua')
      assert.equal((await l.tab()).title, 'Halaman dua')
      await l.command('pengaturan')
      await l.page('pengaturan', 'window.__TAURI_INTERNALS__.invoke("page", { name: "settings", arg: { startup: "restore" } }) && 1')
      await until('pengaturan tersimpan', async () => (await l.state()).settings.startup === 'restore')
      await l.quit()
      await l.launch([web.url + '/'])
      await until('semua kembali', async () => (await tabs(l)).join() === 'Kopi Gayo,Halaman dua,Pengaturan,Beranda')
    }),

    uji('peluncuran pertama', { settings: null }, async (l) => {
      assert.equal((await l.tab()).page, 'selamat-datang')
      await until('halaman siap', () => l.page('selamat-datang', '!!document.querySelector("#mulai")'))
      await l.page('selamat-datang', 'document.querySelector("[value=duckduckgo]").click()')
      await until('mesin pencari', async () => (await l.state()).settings.engine === 'duckduckgo')
      await l.page('selamat-datang', 'document.querySelector("#mulai").click()')
      await until('mulai', async () => (await tabs(l)).join() === 'Tab baru')
      await until('sapaan', async () => /^Selamat (pagi|siang|sore|malam)/.test(await l.page('tab-baru', 'document.querySelector("h1").textContent')))
      assert.equal(JSON.parse(readFileSync(join(l.data, 'pengaturan.json'))).onboarded, true)
    }),

    uji('aplikasi luar selalu ditanyakan', {}, async (l) => {
      await l.go(web.url + '/')
      await l.web('document.querySelector("#surat").click()')
      await until('pertanyaan', () => l.shell('document.querySelector("#panel h2")?.textContent === "Buka dengan aplikasi lain?"'))
      await l.shell('[...document.querySelectorAll("#panel button")].at(-1).click()')
      await until('tertutup', () => l.shell('document.querySelector("#panel").hidden'))
      assert.equal((await l.tab()).url, web.url + '/')
    }),

    uji('temukan di halaman, perbesar, dan layar penuh', {}, async (l) => {
      await l.go(web.url + '/kopi')
      l.key('ctrl+f')
      await until('kolom temukan', () => l.shell('document.hasFocus() && document.activeElement.placeholder === "Temukan"'))
      l.type('kopi')
      await until('jumlah', () => l.shell('document.querySelector("#panel output").textContent === "3"'))
      l.key('Escape')
      await until('tertutup', () => l.shell('document.querySelector("#panel").hidden'))
      l.key('ctrl+plus')
      await until('zoom', async () => (await l.state()).zoom === 110)
      l.key('ctrl+0')
      await until('zoom asli', async () => (await l.state()).zoom === 100)
      await l.go(web.url + '/video')
      const offset = await l.origin()
      l.click(700 + offset.x, 300 + offset.y)
      await until('layar penuh', async () => (await l.views()).some((v) => v.label.startsWith('web-') && v.x === 0 && v.w === 1280))
      l.key('Escape')
      await until('normal lagi', async () => (await l.views()).some((v) => v.label.startsWith('web-') && v.x === 268))
    }),

    uji('hapus data', {}, async (l) => {
      await l.go(web.url + '/kue')
      await l.command('hapus-data')
      await until('pengaturan', () => l.page('pengaturan', '!!document.querySelector("#hapus-data")'))
      await l.page('pengaturan', 'document.querySelector("#d-sites").checked = true; document.querySelector("#rentang").value = "all"; document.querySelector("#hapus-data").click()')
      await until('selesai', () => l.page('pengaturan', 'document.body.innerText.includes("Data terpilih sudah dihapus.")'))
      await l.command('tab-baru')
      await l.go(web.url + '/kue')
      assert.equal(await l.web('document.querySelector("#kue").textContent'), 'kosong')
      await l.command('riwayat')
      const list = await until('riwayat', async () => { const r = await l.page('riwayat', '[...document.querySelectorAll(".lajur b")].map(e => e.textContent)'); return r?.length && r })
      assert.deepEqual(list, ['Kue'])
    }),

    uji('ikon situs tersimpan dan peluncuran kedua diteruskan', {}, async (l) => {
      await l.go(web.url + '/berikon')
      const icon = await until('ikon', async () => (await l.tab()).icon)
      assert.match(icon, /^\/_\/ikon\?h=/, 'gambarnya sendiri tidak ikut terkirim')
      await until('ikon tampil', () => l.shell('document.querySelector("[role=tab][aria-selected=true] img")?.naturalWidth === 32'))
      await l.second(web.url + '/kopi')
      await until('tab dari luar', async () => (await l.tab()).title === 'Kopi Gayo')
      assert.equal((await l.windows()).length, 1)
    }),

    uji('alamat dari aplikasi lain mengisi tab baru yang belum dipakai', {}, async (l) => {
      const tabs = async () => (await l.state()).tabs.map((t) => t.url)
      const outside = async (path, title) => {
        await l.second(web.url + path)
        await until(title, async () => (await l.tab()).title === title)
      }
      assert.deepEqual(await tabs(), ['lavora://tab-baru/'])
      await outside('/kopi', 'Kopi Gayo')
      assert.deepEqual(await tabs(), [web.url + '/kopi'], 'tidak ada tab kosong yang tertinggal')
      await outside('/kue', 'Kue')
      assert.deepEqual(await tabs(), [web.url + '/kopi', web.url + '/kue'], 'halaman yang sedang dibaca tidak diganti')
      await l.command('tab-baru')
      await outside('/kopi', 'Kopi Gayo')
      assert.equal((await tabs()).length, 4, 'tab baru yang dibuka sendiri di antara tab lain dibiarkan')
    }),

    uji('tautan yang diklik selagi Lavora belum berjalan', { app: true }, async (l) => {
      await l.quit()
      await l.launch([web.url + '/kopi'], true)
      await until('situsnya tampil', async () => (await l.tab()).title === 'Kopi Gayo')
      assert.deepEqual((await l.state()).tabs.map((t) => t.url), [web.url + '/kopi'])
      assert.equal((await l.windows()).length, 1)
    })
  ])
})
