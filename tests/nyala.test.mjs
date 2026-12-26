// Uji nyala singkat yang juga berjalan di Mac dan Windows, tempat kode khusus tiap sistem dipakai.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { test } from 'node:test'
import { Lavora, site, until } from './bantu.mjs'

test('nyala: bilah kiri, menjelajah, tab, penanda, dan halaman gagal', { timeout: 180_000 }, async () => {
  const web = await site({
    '/': '<title>Beranda</title><a id=dua href="/dua">Dua</a>', '/dua': '<title>Halaman dua</title><h1>Dua</h1>',
    '/baru': '<title>Baru</title><script>onload = () => { document.body.append(String(typeof window.__TAURI_INTERNALS__?.invoke)) }</script><body>'
  })
  // Porta yang pasti tertutup.
  const gone = await new Promise((ok) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)) }) })
  const l = await Lavora.start()
  try {
    assert.match(await l.page('tab-baru', 'document.querySelector("h1").textContent'), /^Selamat /)
    assert.equal((await l.go(web.url + '/')).title, 'Beranda')
    await l.web('document.querySelector("#dua").click()')
    await until('halaman dua', async () => (await l.tab()).title === 'Halaman dua' && (await l.state()).canBack)
    await l.command('kembali')
    await until('kembali', async () => (await l.tab()).title === 'Beranda' && (await l.state()).canForward)

    const views = await l.views()
    const side = views.find((v) => v.label.startsWith('sisi-')), web1 = views.find((v) => v.label.startsWith('web-'))
    assert.equal(side.x, 0, 'bilah ada di kiri')
    assert.ok(Math.abs(web1.x - side.w) <= 2, `halaman mulai di tepi bilah: ${JSON.stringify([side, web1])}`)

    await l.command('tab-baru')
    await l.go(web.url + '/dua')
    await until('dua tab', async () => (await l.shell('document.querySelectorAll("[role=tab]").length')) === 2)
    await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'bookmark-save', arg: ${JSON.stringify({ id: 0, url: web.url + '/', title: 'Penanda uji', folder: '' })} }) && 1`)
    await until('penanda di kiri', () => l.shell('document.querySelector("[data-penanda] .nama")?.textContent === "Penanda uji"'))

    await l.go(web.url + '/baru')
    assert.equal(await l.web(`window.__TAURI_INTERNALS__?.invoke('shell', { name: 'close', arg: 1 }).catch(() => {}); 1`), 1)
    await until('situs tidak bisa memerintah', async () => (await l.state()).tabs.length === 2)

    await l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'navigate', arg: 'http://127.0.0.1:${gone}/' }) && 1`)
    await until('pesan gagal', async () => (await l.tab()).problem, 30_000)

    await l.quit()
    assert.equal(l.p.exitCode, 0, 'keluar tanpa kerusakan')
  } catch (e) { e.message += '\n' + l.log; throw e } finally { await l.stop(); web.close() }
})
