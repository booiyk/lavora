// Fitur beta.9: laporan masalah, gerakan jari, data satu situs, sertifikat buatan sendiri, dan notifikasi.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { connect } from 'node:net'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { isDeepStrictEqual, promisify } from 'node:util'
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
// Banyak situs menyibukkan peramban sebentar saat mulai tampil, dan geserannya baru sampai sesudah itu.
const SLOW = 'if (location.search) { const end = performance.now() + 400; while (performance.now() < end); }'
// Seperti situs percakapan: izinnya dibaca secepat mungkin, dan jamnya terus berjalan di latar.
const CHAT = page('Obrolan', `<script>
  const early = Notification.permission
  addEventListener('load', () => Notification.requestPermission().then((now) => { document.title = early + ' lalu ' + now }))
  const tanya = () => Notification.requestPermission().then((now) => { document.title = 'dijawab ' + now })
  const kabar = (title, options) => {
    const n = new Notification(title, options)
    for (const what of ['show', 'click', 'error']) n['on' + what] = () => { document.title = title + ' ' + what }
    n.onclose = () => { document.title += ' close' }
    return n
  }
  const berdetak = () => setInterval(() => { document.title = 'detik ' + Math.round(performance.now()) }, 200)
</script>`)
let web
before(async () => {
  web = await site({
    '/': page('Beranda'),
    '/satu': page('Satu'),
    ...Object.fromEntries(['Dua', 'Tiga', 'Empat'].map((name) => ['/' + name.toLowerCase(), page(name, `<script>${SMOOTH}; ${SLOW}</script>`)])),
    '/masuk': LOGIN,
    '/obrolan': CHAT,
    '/pekerja.js': (_q, res) => { res.writeHead(200, { 'content-type': 'text/javascript' }); res.end('') },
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

/** Orang melihat halamannya dulu sebelum menggeser. Mesin yang sibuk kadang baru menggambar lagi setengah detik kemudian. */
const calm = async (l) => {
  await l.web('window.tenang = 0, requestAnimationFrame(() => setTimeout(() => requestAnimationFrame(() => { window.tenang = 1 }), 400)), 1')
  await until('halamannya tenang', () => l.web('window.tenang'))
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
const titled = (l, title) => until(title, async () => (await l.tab()).title === title)
const panel = (l) => l.shell('document.querySelector("#panel").innerText')
/** Isi Pusat Notifikasi. macOS memperbaruinya sesaat setelah diminta. */
const notices = async (l, want) => {
  let now
  await until('notifikasi ' + JSON.stringify(want), async () => {
    now = (await l.ask({ op: 'notices' })).map((n) => [n.title, n.from, n.body])
    return isDeepStrictEqual(now, want)
  }).catch(() => assert.deepEqual(now, want))
}
const activate = (l, id) => l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${id}}) && 1`)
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
      await calm(l)
      await swipe()
      await until('kembali', async () => { const t = await l.tab(); return t.title === 'Beranda' && !t.loading })
    }),

    ...[['', 'satu geseran panjang hanya mundur satu halaman'], ['?lambat', 'satu geseran panjang hanya mundur satu halaman, juga di situs yang lambat']].map(([kind, name]) => uji(name, { settings: { onboarded: true, memory: 'mati' } }, async (l) => {
      for (const p of ['/', '/dua', '/tiga', '/empat']) await l.go(web.url + p + kind)
      if (process.platform !== 'win32') await rewake(l)
      const swipe = await swiper(l, 25)
      await calm(l)
      // Papan sentuh meluncur sesudah jarinya diangkat, jadi sisa geserannya sampai ke halaman yang baru tampil.
      await swipe()
      await until('mundur', async () => { const t = await l.tab(); return t.title !== 'Empat' && !t.loading })
      await sleep(1000)
      assert.equal((await l.tab()).title, 'Tiga')
    })),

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
    }),

    uji('situs bertanya dulu, lalu bisa menampilkan notifikasi', { app: true }, async (l) => {
      l.needsNotices()
      await l.go(web.url + '/obrolan')
      await titled(l, 'default lalu default')
      assert.equal(await panel(l), '', 'tanpa ketukan pengguna, situs tidak bisa bertanya')
      await l.web('tanya(), 1')
      await until('pertanyaan', async () => /127\.0\.0\.1 ingin menampilkan notifikasi/.test(await panel(l)))
      await press(l, 'Izinkan')
      await titled(l, 'dijawab granted')
      await l.web('kabar("Pesan", { body: "Halo dari Rani", tag: "obrolan" }), 1')
      await titled(l, 'Pesan show')
      await notices(l, [['Pesan', '127.0.0.1', 'Halo dari Rani']])
      await l.web('kabar("Dua pesan", { tag: "obrolan" }), 1')
      await titled(l, 'Dua pesan show')
      await notices(l, [['Dua pesan', '127.0.0.1', '']])
      await l.web('window.n = kabar("Sementara"), 1')
      await titled(l, 'Sementara show')
      await l.web('n.close(), 1')
      await titled(l, 'Sementara show close')
      await notices(l, [['Dua pesan', '127.0.0.1', '']])

      const { id } = await l.tab()
      await l.command('tab-baru')
      await l.ask({ op: 'notice-click', arg: 'Dua pesan' })
      await until('tabnya dibuka', async () => (await l.tab()).id === id)
      await titled(l, 'Dua pesan click close')
      await notices(l, [])
    }),

    uji('izin notifikasi terbaca sejak halamannya dimuat, dan bisa dicabut', { app: true }, async (l) => {
      l.needsNotices()
      await l.go(web.url + '/obrolan')
      const first = (await l.tab()).id
      await open(l, web.url + '/obrolan')
      await l.web('tanya(), 1')
      await press(l, 'Izinkan')
      await titled(l, 'dijawab granted')
      await l.command('muat-ulang')
      await titled(l, 'granted lalu granted')
      await activate(l, first)
      await l.command('muat-ulang')
      await titled(l, 'granted lalu granted')

      await l.command('pengaturan')
      await until('tercatat', () => l.page('pengaturan', '/Diizinkan: notifikasi/.test(document.body.innerText)'))
      await l.page('pengaturan', '[...document.querySelectorAll("button")].find((b) => b.textContent === "Cabut").click()')
      await until('tercabut', () => l.page('pengaturan', '/Belum ada situs yang diberi/.test(document.body.innerText)'))
      await activate(l, first)
      await l.web('kabar("Basi"), 1')
      await titled(l, 'Basi error')
      await notices(l, [])
      await l.command('muat-ulang')
      await titled(l, 'default lalu default')
    }),

    uji('notifikasi lewat pekerja layanan dan status izinnya', { app: true }, async (l) => {
      l.needsNotices()
      await l.ask({ op: 'notice-allow', arg: web.url })
      await l.go(web.url + '/obrolan')
      await l.web(`navigator.permissions.query({ name: 'notifications' }).then((s) => { document.title = 'status ' + s.state }), 1`)
      await titled(l, 'status granted')
      await l.web(`navigator.serviceWorker.register('/pekerja.js').then((r) => r.showNotification('Pesanan tiba', { body: 'Di depan pintu' })).then(() => { document.title = 'terkirim' }), 1`)
      await titled(l, 'terkirim')
      await notices(l, [['Pesanan tiba', '127.0.0.1', 'Di depan pintu']])
    }),

    uji('notifikasi lama membuka situsnya', {}, async (l) => {
      l.needsNotices()
      await l.second(`--notifikasi=|${web.url}|lama`)
      await until('situsnya terbuka', async () => (await l.tab()).url === web.url + '/')
      const tabs = (await l.state()).tabs.length
      await l.command('tab-baru')
      await l.second(`--notifikasi=|${web.url}|lama`)
      await until('tab yang sama', async () => (await l.tab()).url === web.url + '/')
      assert.equal((await l.state()).tabs.length, tabs + 1, 'tidak membuka tab kedua')
      await l.second('--notifikasi=|file:///etc/passwd|lama')
      await l.second('--notifikasi=p9|https://a.id|lama')
      await sleep(1500)
      assert.equal((await l.state()).tabs.length, tabs + 1)
      assert.ok(!existsSync(l.data + '.p9'), 'profil yang sudah tidak ada tidak dibuat lagi')
    }),

    uji('notifikasi dari jendela pop-up', { app: true }, async (l) => {
      l.needsPopup()
      await l.go(web.url + '/satu')
      await l.web(`open('/obrolan', 'baru', 'width=400,height=300') && 1`)
      const name = await l.view('popup-')
      const shows = (title) => until(title, async () => (await l.eval(name, 'document.title')) === title)
      await shows('default lalu default')
      await l.eval(name, 'tanya(), 1')
      await press(l, 'Izinkan')
      await shows('dijawab granted')
      await l.eval(name, 'kabar("Dari pop-up"), 1')
      await shows('Dari pop-up show')
      await notices(l, [['Dari pop-up', '127.0.0.1', '']])
    }),

    uji('jendela privat tidak menampilkan notifikasi', { app: true }, async (l) => {
      l.needsNotices()
      await l.command('jendela-privat')
      await until('jendela kedua', async () => (await l.windows()).length === 2)
      await until('siap', async () => (await l.state()).private && (await l.shell('document.querySelectorAll("[role=tab]").length')) > 0)
      await l.go(web.url + '/obrolan')
      await titled(l, 'denied lalu denied')
      await l.web('tanya(), 1')
      await titled(l, 'dijawab denied')
      assert.equal(await panel(l), '')
    }),

    uji('daftar situs yang diizinkan tidak terbaca oleh situs lain', {}, async (l) => {
      l.needsNotices()
      await l.ask({ op: 'notice-allow', arg: 'https://rahasia.example' })
      await l.go(web.url + '/obrolan')
      // Halaman kosong yang dibuka sebuah situs memakai jendela skrip yang sama untuk halaman berikutnya.
      await l.web(`(() => {
        const w = open('about:blank', 'baru', 'width=400,height=300') ?? document.body.appendChild(document.createElement('iframe')).contentWindow
        const peek = function () { document.title = 'bocor ' + Object.keys(this) }
        w.Object.prototype.__defineGetter__(location.origin, peek)
        Object.prototype.__defineGetter__(location.origin, peek)
        w.location = '/satu'
      })(), 1`)
      await sleep(1200)
      await l.ask({ op: 'notice-allow', arg: 'https://lain.example' })
      await sleep(300)
      assert.equal((await l.tab()).title, 'default lalu default')
    }),

    uji('tab yang boleh mengirim notifikasi tidak ditidurkan, satu untuk tiap situs', { env: { LAVORA_UJI_CEPAT: '60' }, settings: { onboarded: true, memory: 'hemat' } }, async (l) => {
      await l.ask({ op: 'notice-allow', arg: web.url })
      await l.go(web.url + '/obrolan')
      const old = (await l.tab()).id
      await open(l, web.url + '/obrolan')
      await titled(l, 'granted lalu granted')
      await l.web('berdetak(), 1')
      const latest = (await l.tab()).id
      await open(l, web.url.replace('127.0.0.1', 'localhost') + '/satu')
      const plain = (await l.tab()).id
      await l.command('tab-baru')
      const tab = async (id) => (await l.state()).tabs.find((t) => t.id === id)
      await until('yang lain tidur', async () => (await tab(old)).asleep && (await tab(plain)).asleep)
      const { title } = await tab(latest)
      await until('masih berdetak', async () => { const t = await tab(latest); return !t.asleep && t.title !== title })
      await sleep(1500)
      assert.ok(!(await tab(latest)).asleep)
    })
  ])
})
