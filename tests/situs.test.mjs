// Fitur beta.9: laporan masalah, gerakan jari, data satu situs, sertifikat buatan sendiri, dan pemberitahuan.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { connect } from 'node:net'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { promisify } from 'node:util'
import { certificate, site, sleep, until, use } from './bantu.mjs'

const page = (title, body = '') => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`
// Menyimpan data seperti situs yang meminta masuk, dan menyimpannya sekali lagi saat ditinggalkan.
const LOGIN = page('Masuk', `<script>
  const kunci = localStorage.kunci ??= String(Math.random())
  sessionStorage.sesi ??= String(Math.random())
  if (!document.cookie.includes('akun=')) document.cookie = 'akun=' + Math.random() + ';max-age=9999' + (location.host.endsWith('contoh.co.id') ? ';domain=contoh.co.id' : '')
  addEventListener('pagehide', () => { localStorage.kunci = kunci })
</script>`)
// Roda tiruan Chromium selalu bergerak per 120 seperti tetikus; langkah papan sentuh sebesar geserannya.
const SMOOTH = 'Object.defineProperty(WheelEvent.prototype, "wheelDeltaX", { get() { return -this.deltaX } })'
let web
before(async () => {
  web = await site({
    '/': page('Beranda'),
    '/satu': page('Satu'),
    ...Object.fromEntries(['Dua', 'Tiga', 'Empat'].map((name) => ['/' + name.toLowerCase(), page(name, `<script>${SMOOTH}</script>`)])),
    '/masuk': LOGIN,
    '/lebar': page('Lebar', '<div id=kotak style="overflow-x:auto;width:600px;height:500px"><div style="width:3000px;height:400px">isi</div></div>')
  })
})
after(() => web.close())

/** Geseran dua jari ke kanan di papan sentuh, yang sampai ke halaman sebagai roda mendatar. */
const swiper = async (l, long = 1) => {
  if (process.platform === 'win32') {
    await l.web(SMOOTH + ' && 1')
    return async () => { for (let i = 0; i < long; i++) await l.ask({ op: 'gesture', arg: 'geser' }) }
  }
  const at = await l.origin()
  // Situs ujinya hidup di proses ini juga, dan harus tetap menjawab selama geserannya berlangsung.
  return () => promisify(execFile)('xdotool', ['mousemove', at.x + 500, at.y + 300, 'click', '--repeat', 6 * long, '--delay', 15, 6].map(String), { env: l.env })
}
/** Tidurkan tab yang sedang dilihat, lalu bangunkan lagi. */
const rewake = async (l) => {
  const id = (await l.tab()).id
  await l.command('tab-baru')
  await l.command('tidurkan')
  await until('tidur', async () => (await l.state()).tabs.find((t) => t.id === id).asleep)
  await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${id}}) && 1`)
  await until('bangun', async () => { const t = await l.tab(); return t.id === id && !t.loading && (await l.web('document.readyState')) === 'complete' })
}

/** Tekan tombol di panel bawah kolom alamat, atau di halaman bermasalah. */
const press = (l, text, inside = '#panel') => until('tombol ' + text, () => l.shell(`(() => { const b = [...document.querySelectorAll('${inside} button')].find((b) => b.textContent === ${JSON.stringify(text)}); b?.click(); return !!b })()`))
const stored = (l) => l.web('[localStorage.kunci, document.cookie, sessionStorage.sesi]')
const open = async (l, url) => { await l.command('tab-baru'); return l.go(url) }
/** Hapus data situs yang sedang dibuka lewat gembok, dan kembalikan nama situs yang disebut panelnya. */
const forget = async (l) => {
  await l.shell('document.querySelector("#alamat [aria-label=\\"Info situs\\"]").click()')
  await press(l, 'Hapus data situs ini')
  const title = await until('pertanyaan', () => l.shell('document.querySelector("#panel h2").textContent.startsWith("Hapus data") && document.querySelector("#panel h2").textContent'))
  await press(l, 'Hapus')
  return title
}
/** Buka alamat yang seharusnya gagal, dan kembalikan masalahnya. */
const refused = async (l, url) => {
  await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'navigate',arg:${JSON.stringify(url)}}) && 1`)
  return until('masalah di ' + url, async () => { const p = (await l.tab()).problem; return p?.url === url && p }, 30_000)
}
const file = (name) => (_q, res) => {
  res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': `attachment; filename="${name}"` })
  res.end(Buffer.alloc(5000))
}
const ROUTER = { '/': page('Router'), '/satu': page('Satu'), '/cadangan': file('cadangan.bin'), '/salinan': file('salinan.bin') }
const opened = (l, title) => until(title + ' terbuka', async () => { const t = await l.tab(); return t.title === title && !t.problem && !t.loading })
const fresh = (l, old) => until('data baru', async () => { const now = await stored(l); return now.every((v, i) => v && v !== old[i]) })

test('situs', { concurrency: Number(process.env.UJI_SERENTAK ?? 3) }, async (t) => {
  const uji = (name, options, run) => t.test(name, { timeout: 60_000 }, async (t) => use(t, typeof options === 'function' ? await options() : options, run))
  await Promise.all([
    uji('laporan masalah hanya diisi versi dan sistem', {}, async (l) => {
      await l.go(web.url + '/')
      await l.menu('laporkan')
      const form = new URL((await l.tab()).url)
      assert.equal(form.host, 'github.com')
      assert.match(form.pathname, /^\/[^/]+\/lavora\/issues\/new$/)
      const text = form.searchParams.get('body')
      const system = { linux: 'Linux', darwin: 'Mac', win32: 'Windows' }[process.platform]
      assert.match(text, new RegExp(`\nLavora \\d+\\.\\d+\\.\\S+, ${system} \\(\\w+\\), Web\\S+ .*\\d`))
      assert.ok(!text.includes('127.0.0.1'), 'alamat yang sedang dibuka tidak ikut')
      await l.command('tentang')
      const link = await until('tautan di halaman Tentang', () => l.page('tentang', '[...document.links].find(a => a.textContent === "Laporkan masalah")?.href'))
      assert.equal(link, form.href)
    }),

    uji('gerakan jari berlaku di situs saja', {}, async (l) => {
      await l.go(web.url + '/')
      await l.view('dalam-')
      const on = await l.ask({ op: 'gestures' })
      assert.ok(Object.values(on).every((g) => g.length), 'semuanya terbaca')
      assert.deepEqual(on, Object.fromEntries(Object.entries(on).map(([label, g]) => [label, g.map(() => label.startsWith('web-'))])))
    }),

    uji('cubit memperbesar, dan ukuran asli mengembalikannya', {}, async (l) => {
      l.needsTouch()
      await l.go(web.url + '/')
      await l.ask({ op: 'gesture', arg: 'cubit' })
      let last = 0
      await until('membesar, dan cubitannya selesai', async () => {
        const [before, now] = [last, await l.web('visualViewport.scale')]
        last = now
        return now > 1.5 && now === before
      })
      await l.command('ukuran-asli')
      await until('kembali ke ukuran asli', async () => (await l.web('visualViewport.scale')) === 1)
    }),

    uji('geser dua jari untuk kembali', {}, async (l) => {
      l.needsTouch()
      await l.go(web.url + '/')
      await l.go(web.url + '/satu')
      if (process.platform === 'win32') {
        await l.ask({ op: 'gesture', arg: 'geser' })
        await sleep(800)
        assert.equal((await l.tab()).title, 'Satu', 'roda mendatar milik tetikus hanya menggulir')
        await swiper(l)
      }
      await l.ask({ op: 'gesture', arg: 'geser' })
      await until('kembali ke halaman sebelumnya', async () => (await l.tab()).title === 'Beranda')
      assert.ok((await l.state()).canForward)
    }),

    uji('geser dua jari tetap jalan di tab yang baru bangun', { settings: { onboarded: true, memory: 'mati' } }, async (l) => {
      await l.go(web.url + '/')
      await l.go(web.url + '/lebar')
      await rewake(l)
      const swipe = await swiper(l)
      // Selama isinya masih bisa digulir ke arah itu, geseran hanya menggulir.
      await l.web('document.getElementById("kotak").scrollLeft = 1000')
      await swipe()
      await until('isinya tergulir', async () => (await l.web('document.getElementById("kotak").scrollLeft')) < 1000)
      await sleep(600)
      assert.equal((await l.tab()).title, 'Lebar')
      await l.web('document.getElementById("kotak").scrollLeft = 0')
      await sleep(300)
      await swipe()
      await until('kembali', async () => { const t = await l.tab(); return t.title === 'Beranda' && !t.loading })
    }),

    uji('satu geseran panjang hanya mundur satu halaman', { settings: { onboarded: true, memory: 'mati' } }, async (l) => {
      for (const p of ['/', '/dua', '/tiga', '/empat']) await l.go(web.url + p)
      if (process.platform !== 'win32') await rewake(l)
      const swipe = await swiper(l, 25)
      await sleep(400)
      // Papan sentuh meluncur sesudah jarinya diangkat, jadi sisa geserannya sampai ke halaman yang baru tampil.
      await swipe()
      await until('mundur', async () => { const t = await l.tab(); return t.title !== 'Empat' && !t.loading })
      await sleep(1000)
      assert.equal((await l.tab()).title, 'Tiga')
    }),

    uji('hapus data satu situs, situs lain tidak tersentuh', {}, async (l) => {
      await l.go(web.url.replace('127.0.0.1', 'localhost') + '/masuk')
      const other = [(await l.tab()).id, await stored(l)]
      await open(l, web.url + '/satu')
      await l.go(web.url + '/masuk')
      const mine = await stored(l)
      await l.command('perbesar')
      assert.equal((await l.state()).zoom, 110)
      assert.equal(await forget(l), 'Hapus data 127.0.0.1?')
      await fresh(l, mine)
      assert.equal((await l.state()).zoom, 100, 'ukurannya ikut dilupakan')
      await l.command('kembali')
      await until('riwayat tabnya tetap ada', async () => (await l.tab()).title === 'Satu')
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${other[0]}}) && 1`)
      await l.command('muat-ulang')
      await sleep(700)
      assert.deepEqual(await stored(l), other[1])
    }),

    uji('data subdomain ikut dihapus, sebatas situsnya', async () => {
      // Semua nama dijawab dari sini, supaya aturan nama domain yang sungguhan ikut diuji.
      const names = createServer((_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(LOGIN) })
      await new Promise((ok) => names.listen(0, '127.0.0.1', ok))
      names.unref()
      const at = `http://127.0.0.1:${names.address().port}`
      return { env: { http_proxy: at, LAVORA_UJI_ARGUMEN: `--proxy-server=${at}` } }
    }, async (l) => {
      l.needsProxy()
      await l.go('http://lain.co.id/')
      const other = [(await l.tab()).id, await stored(l)]
      await open(l, 'http://akun.contoh.co.id/')
      const account = [(await l.tab()).id, await stored(l)]
      await open(l, 'http://toko.contoh.co.id/')
      const shop = await stored(l)
      assert.equal(shop[1], account[1][1], 'cookie-nya dipakai bersama')
      assert.equal(await forget(l), 'Hapus data contoh.co.id?')
      await fresh(l, shop)
      const go = (id) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${id}}) && 1`)
      await go(account[0])
      await fresh(l, account[1])
      await go(other[0])
      await l.command('muat-ulang')
      await sleep(700)
      assert.deepEqual(await stored(l), other[1], 'situs lain berakhiran co.id tidak tersentuh')
    }),

    uji('sertifikat buatan sendiri ditolak dulu, lalu dibuka atas izin pengguna', {}, async (l) => {
      const router = await site(ROUTER, certificate())
      try {
        // Halaman pengaturan router dan NAS sering memakai sambungan yang tetap terbuka.
        router.server.on('upgrade', (q, socket) => socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${createHash('sha1').update(q.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64')}\r\n\r\n`))
        assert.equal((await refused(l, router.url + '/')).cause, 'sertifikat')
        assert.equal((await l.state()).security, 'error')
        await press(l, 'Tetap buka…', '#masalah')
        assert.match(await l.shell('document.querySelector("#masalah").innerText'), /router atau NAS/, 'peringatannya dibaca dulu')
        await press(l, 'Batal', '#masalah')
        assert.ok((await l.tab()).problem)
        await l.trust()
        await opened(l, 'Router')
        assert.equal((await l.state()).security, 'unverified', 'gemboknya tidak mengaku aman')
        await l.web('window.soket = Object.assign(new WebSocket(location.href.replace("https", "wss")), { onopen: () => { document.title = "Tersambung" } }) && 1')
        await until('sambungan langsung', async () => (await l.tab()).title === 'Tersambung')
        await open(l, router.url + '/satu')
        const saved = (name) => until(name, () => { const f = join(l.home, 'Downloads', name); return existsSync(f) && statSync(f).size === 5000 })
        await l.web(`location.href = '/cadangan', 1`)
        await saved('cadangan.bin')
        // Chromium menahan unduhan kedua yang tidak dimulai dengan ketukan, jadi yang ini dari tab lain.
        await open(l, router.url + '/satu')
        await l.web(`Object.assign(document.body.appendChild(document.createElement('a')), { href: '/salinan', download: '' }).click(), 1`)
        await saved('salinan.bin')
      } finally { router.close() }
    }),

    uji('izin itu hanya untuk sertifikat yang tadi dilihat', {}, async (l) => {
      const router = await site(ROUTER, certificate())
      await refused(l, router.url + '/')
      await l.trust()
      await opened(l, 'Router')
      router.close()
      const other = await site({ '/': page('Penyamar') }, certificate(), new URL(router.url).port)
      try { assert.equal((await refused(l, router.url + '/')).cause, 'sertifikat') } finally { other.close() }
    }),

    uji('membuka sertifikat sendiri hanya ditawarkan bila memang bisa', {}, async (l) => {
      const router = await site(ROUTER, certificate({ sloppy: true }))
      try {
        await refused(l, router.url + '/')
        await until('sebabnya diketahui', async () => (await l.tab()).problem?.cause === 'sertifikat')
        if (!(await l.tab()).problem.canTrust) return
        await l.trust()
        await opened(l, 'Router')
      } finally { router.close() }
    }),

    uji('situs umum tidak bisa dikecualikan', async () => {
      // Semua nama dijawab oleh penyamar yang sama, seperti di jaringan Wi-Fi yang jahat.
      const fake = await site({ '/': page('Penyamar') }, certificate())
      const names = createServer().on('connect', (_q, socket) => {
        const to = connect(new URL(fake.url).port, '127.0.0.1', () => { socket.write('HTTP/1.1 200 OK\r\n\r\n'); to.pipe(socket).pipe(to) })
        for (const s of [to, socket]) s.on('error', () => { to.destroy(); socket.destroy() })
      })
      await new Promise((ok) => names.listen(0, '127.0.0.1', ok))
      names.unref()
      const at = `http://127.0.0.1:${names.address().port}`
      return { env: { https_proxy: at, LAVORA_UJI_ARGUMEN: `--proxy-server=${at}` } }
    }, async (l) => {
      l.needsProxy()
      assert.equal((await refused(l, 'https://bank.contoh.co.id/')).cause, 'sertifikat')
      const buttons = () => until('halaman masalah', () => l.shell('document.querySelector("#masalah .tombol") && [...document.querySelectorAll("#masalah button")].map((b) => b.textContent)'))
      assert.deepEqual(await buttons(), ['Coba lagi'])
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'trust',arg:null}) && 1`)
      await sleep(1500)
      assert.equal((await l.tab()).problem?.cause, 'sertifikat')
      assert.equal((await refused(l, 'https://nas.contoh/')).cause, 'sertifikat')
      assert.deepEqual(await buttons(), ['Coba lagi'])
      assert.equal((await refused(l, 'https://nas.local/')).cause, 'sertifikat')
      assert.deepEqual(await buttons(), ['Coba lagi', 'Tetap buka…'])
    })
  ])
})
