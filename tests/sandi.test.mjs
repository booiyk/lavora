// Penyimpan kata sandi dan izin situs milik Lavora. Dipakai di Mac; logikanya sama di Linux, sehingga bisa diuji dengan
// tetikus dan papan ketik buatan. Bagian yang khusus Mac (Keychain, Touch ID) tidak tersentuh di sini.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { certificate, site, sleep, until, use } from './bantu.mjs'

const page = (title, body) => `<!doctype html><title>${title}</title><style>input,button{display:block;width:260px;height:32px;margin:8px 0}</style>${body}`
const form = '<form action="/masuk" method="post"><input id="n" name="n" autocomplete="username"><input id="s" name="s" type="password"><button id="b">Masuk</button></form>'
let web
let router
before(async () => {
  router = await site({ '/': page('Router', form), '/masuk': page('Sudah masuk', '<h1>Halo</h1>') }, certificate())
  web = await site({
    '/': page('Formulir', form),
    '/masuk': page('Sudah masuk', '<h1>Halo</h1>'),
    '/spa': page('Tanpa formulir', `<div id="kotak"><input id="n" type="email"><input id="s" type="password"><button id="b" type="button">Masuk</button></div>
      <script>b.onclick = () => setTimeout(() => { kotak.innerHTML = '<h1>Halo</h1>' }, 200)</script>`),
    '/langkah': page('Langkah satu', '<form action="/langkah2"><input id="n" type="email" autocomplete="username"><button id="b">Lanjut</button></form>'),
    '/langkah2': page('Langkah dua', '<form action="/masuk"><input id="s" type="password" name="s"><button id="b">Masuk</button></form>'),
    '/daftar': page('Daftar', '<form action="/masuk"><input id="n" autocomplete="username"><input id="s" type="password" autocomplete="new-password"><input id="u" type="password" autocomplete="new-password"><button id="b">Daftar</button></form>'),
    '/lokasi': page('Lokasi', '<h1 id="h">-</h1><script>window.tanya = () => navigator.geolocation.getCurrentPosition(() => h.textContent = "dapat", (e) => h.textContent = "kode " + e.code)</script>')
  })
})
after(() => { web.close(); router.close() })

const click = async (l, id) => {
  const r = await l.web(`(() => { const r = document.getElementById("${id}").getBoundingClientRect(); return [r.left + 40, r.top + 14] })()`)
  const at = await l.origin()
  const side = (await l.views()).find((v) => v.shown && v.label.startsWith('web-')).x
  l.click(at.x + side + r[0], at.y + r[1])
}
const type = async (l, id, text) => {
  await click(l, id)
  await until('fokus ' + id, () => l.web(`document.activeElement.id === "${id}"`))
  l.type(text)
  await until('tertulis ' + id, () => l.web(`document.getElementById("${id}").value === ${JSON.stringify(text)}`))
}
const panel = (l) => l.shell('(() => { const p = document.querySelector("#panel"); return p.hidden ? "" : p.innerText })()')
const asked = (l, re) => until('panel ' + re, async () => { const t = await panel(l); return re.test(t) && t })
const press = (l, label) => l.shell(`[...document.querySelectorAll("#panel button")].find((b) => b.textContent === ${JSON.stringify(label)}).click()`)
const box = (l) => l.web('!!document.querySelector("lavora-sandi")')
const calm = async (l, what) => { await sleep(900); assert.equal(await panel(l), '', what) }
const list = (l) => l.page('pengaturan', '[...document.querySelectorAll("#kata-sandi .atur small")].map((x) => x.textContent)')
const login = async (l, path, name, secret) => {
  await l.go(web.url + path)
  if (name) await type(l, 'n', name)
  await type(l, 's', secret)
  await click(l, 'b')
}
const fill = async (l) => {
  await click(l, 's')
  await until('daftar akun', () => box(l))
  l.key('Down')
  l.key('Return')
  return until('terisi', () => l.web('document.getElementById("s").value'))
}

test('kata sandi dan izin', { skip: process.platform !== 'linux', concurrency: Number(process.env.UJI_SERENTAK ?? 3) }, async (t) => {
  const uji = (name, options, run) => t.test(name, { timeout: 60_000 }, (t) => use(t, options, run))
  await Promise.all([
    uji('simpan, isi, perbarui, dan hapus', {}, async (l) => {
      await login(l, '/', 'budi', 'Rahasia-1')
      assert.match(await asked(l, /Simpan kata sandi/), /budi di 127\.0\.0\.1/)
      await press(l, 'Simpan')
      await l.go(web.url + '/')
      assert.equal(await l.web('document.getElementById("s").value'), '', 'tidak terisi sebelum diminta')
      assert.equal(await fill(l), 'Rahasia-1')
      assert.equal(await l.web('document.getElementById("n").value'), 'budi')

      // Halamannya tidak boleh bisa melihat atau memanggil penyimpan kata sandi.
      assert.deepEqual(await l.web('[typeof lavoraSandi, typeof window.webkit?.messageHandlers?.lavoraSandi, document.querySelector("lavora-sandi")?.shadowRoot ?? null]'), ['undefined', 'undefined', null])
      for (const f of ['lavora.db', 'lavora.db-wal']) assert.ok(!readFileSync(join(l.data, f)).includes('Rahasia-1'), 'tidak tersimpan sebagai teks biasa')

      await click(l, 'b')
      await calm(l, 'kata sandi yang sama tidak ditawarkan lagi')
      await login(l, '/', 'budi', 'Rahasia-2')
      await asked(l, /Perbarui kata sandi/)
      await press(l, 'Perbarui')
      await l.go(web.url + '/')
      assert.equal(await fill(l), 'Rahasia-2')

      await l.command('pengaturan')
      assert.deepEqual(await until('daftar', async () => { const a = await list(l); return a.length && a }), ['budi'])
      const remove = '[...document.querySelectorAll("#kata-sandi button")].find((b) => /^(Hapus|Yakin)/.test(b.textContent)).click()'
      await l.page('pengaturan', remove)
      await until('ditanya lagi', () => l.page('pengaturan', '/Yakin/.test(document.querySelector("#kata-sandi").textContent)'))
      assert.equal((await list(l)).length, 1, 'sekali tekan belum menghapus')
      await l.page('pengaturan', remove)
      await until('kosong', async () => (await list(l)).length === 0)
    }),

    uji('situs tanpa formulir, dan situs yang dikecualikan', {}, async (l) => {
      await login(l, '/spa', 'ani@a.id', 'Kopi-Gayo')
      assert.match(await asked(l, /Simpan kata sandi/), /ani@a\.id/)
      await press(l, 'Jangan pernah untuk situs ini')
      await login(l, '/', 'budi', 'Lain-1')
      await calm(l, 'situs yang dikecualikan')
      await l.command('pengaturan')
      await until('daftar pengecualian', () => l.page('pengaturan', '/tidak pernah disimpan untuk/.test(document.body.innerText)'))
    }),

    uji('nama dan kata sandi di dua halaman', {}, async (l) => {
      await l.go(web.url + '/langkah')
      await type(l, 'n', 'cici@a.id')
      await click(l, 'b')
      await until('langkah dua', () => l.web('!!document.getElementById("s")'))
      await type(l, 's', 'Dua-Langkah')
      await click(l, 'b')
      assert.match(await asked(l, /Simpan kata sandi/), /cici@a\.id/)
      await press(l, 'Simpan')
      await l.go(web.url + '/langkah')
      await click(l, 'n')
      await until('daftar akun', () => box(l))
      l.key('Down')
      l.key('Return')
      await until('nama terisi', () => l.web('document.getElementById("n").value === "cici@a.id"'))
    }),

    uji('kata sandi baru saat mendaftar', {}, async (l) => {
      await l.go(web.url + '/daftar')
      await type(l, 'n', 'dodi')
      await type(l, 's', 'Baru-123')
      await type(l, 'u', 'Baru-123')
      await click(l, 'b')
      assert.match(await asked(l, /Simpan kata sandi/), /dodi/)
      await press(l, 'Nanti saja')
      await calm(l)
    }),

    uji('situs yang pemiliknya tidak bisa dipastikan tidak ditawari', {}, async (l) => {
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'navigate',arg:${JSON.stringify(router.url + '/')}}) && 1`)
      await l.trust()
      await until('router terbuka', async () => { const t = await l.tab(); return t.title === 'Router' && !t.loading })
      await type(l, 'n', 'admin')
      await type(l, 's', 'rahasia-router')
      await click(l, 'b')
      await until('masuk', async () => (await l.tab()).title === 'Sudah masuk')
      await calm(l, 'kata sandinya tidak ditawari untuk disimpan')
    }),

    uji('jendela privat tidak menyimpan apa pun', {}, async (l) => {
      await l.command('jendela-privat')
      await until('jendela kedua', async () => (await l.windows()).length === 2)
      await until('siap', async () => (await l.state()).private && (await l.shell('document.querySelectorAll("[role=tab]").length')) > 0)
      await login(l, '/', 'budi', 'Diam-diam')
      await calm(l)
      await l.go(web.url + '/lokasi')
      await l.web('tanya() ?? 1')
      await asked(l, /lokasi/)
      await press(l, 'Tolak')
      await until('ditolak', () => l.web('h.textContent === "kode 1"'))
      assert.equal((await l.windows()).length, 2)
      assert.ok(!readFileSync(join(l.data, 'lavora.db-wal')).includes('127.0.0.1'), 'izin privat tidak ditulis ke disk')
    }),

    uji('izin diingat per situs dan bisa dicabut', {}, async (l) => {
      // Dimuat ulang tiap kali, karena WebKit sendiri mengingat jawabannya selama halamannya sama.
      let n = 0
      const again = async () => { await l.go(web.url + '/lokasi?' + ++n); await l.web('(tanya(), 1)') }
      await again()
      assert.match(await asked(l, /lokasi/), /127\.0\.0\.1/)

      // Pertanyaan ikut tabnya: hilang saat tab lain dilihat, dan muncul lagi saat kembali.
      const mine = (await l.state()).active
      await l.command('tab-baru')
      await until('tersembunyi', async () => (await panel(l)) === '')
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${mine}}) && 1`)
      await asked(l, /lokasi/)
      assert.equal(await l.web('h.textContent'), '-', 'belum dijawab')
      await press(l, 'Tolak')
      await until('ditolak', () => l.web('h.textContent === "kode 1"'))
      await again()
      await until('masih ditolak', () => l.web('h.textContent === "kode 1"'))
      await calm(l, 'tidak ditanya lagi')

      await l.command('pengaturan')
      await until('tercatat', () => l.page('pengaturan', '/Ditolak: lokasi/.test(document.body.innerText)'))
      await l.page('pengaturan', '[...document.querySelectorAll("button")].find((b) => b.textContent === "Cabut").click()')
      await until('tercabut', () => l.page('pengaturan', '/Belum ada situs yang diberi/.test(document.body.innerText)'))
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${mine}}) && 1`)
      await until('tab lokasi', () => l.web('!!window.tanya'))
      await again()
      await asked(l, /lokasi/)
      await press(l, 'Izinkan')
      // Komputer uji tidak punya layanan lokasi, jadi izin yang diberikan terlihat dari galat yang berbeda.
      await until('diizinkan', () => l.web('/dapat|kode [23]/.test(h.textContent)'))

      // Pertanyaan milik halaman yang sudah pergi ikut hilang.
      await l.command('pengaturan')
      await l.page('pengaturan', '[...document.querySelectorAll("button")].find((b) => b.textContent === "Cabut").click()')
      await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${mine}}) && 1`)
      await until('tab lokasi', () => l.web('!!window.tanya'))
      await again()
      await asked(l, /lokasi/)
      await l.go(web.url + '/')
      await until('hilang', async () => (await panel(l)) === '')
    })
  ])
})
