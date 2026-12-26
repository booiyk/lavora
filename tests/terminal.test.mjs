// Terminal: shell sungguhan di dalam tab, dan sesi yang sama di jendela terminal sistem (di Linux: xterm).
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, realpathSync } from 'node:fs'
import { join } from 'node:path'
import { after, before, describe, test } from 'node:test'
import { site, sleep, until, use } from './bantu.mjs'

const web = {}
before(async () => { Object.assign(web, await site({
  '/': '<title>Beranda</title>halo <input id=k autofocus>',
  '/berkas.txt': (_, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="berkas.txt"' }); res.end('isi') }
})) })
after(() => web.close())

const uji = (name, run, env) => test(name, { timeout: 90_000 }, (t) => use(t, { env: { SHELL: '/bin/bash', ...env } }, run))
const screen = (l) => l.page('terminal', '[...document.querySelectorAll(".xterm-rows > div")].map(r => r.textContent.replace(/\\u00a0/g, " ").trimEnd()).join("\\n")')
const sees = (l, what) => until(`tulisan ${what}`, async () => { const t = await screen(l); return (what instanceof RegExp ? what.test(t) : t.includes(what)) && { t } })
const start = async (l) => {
  l.needsInput()
  await l.command('terminal')
  await until('halaman terminal', async () => (await l.tab()).page === 'terminal')
  await sees(l, /[$#] *$/m)
  await until('fokus', () => l.page('terminal', 'document.hasFocus() && document.activeElement.classList.contains("xterm-helper-textarea")'))
}
const run = (l, text) => { l.type(text); l.key('Return') }
/** Tanpa papan ketik buatan: teksnya masuk lewat kolom masukan terminal, seperti dari papan ketik layar. */
const send = (l, text) => l.page('terminal', `document.querySelector('.xterm-helper-textarea').dispatchEvent(new InputEvent('input', { inputType: 'insertText', data: ${JSON.stringify(text)} }))`)
const windows = process.platform === 'win32'

describe('terminal', { concurrency: Number(process.env.UJI_SERENTAK || 2) }, () => {
  uji('shell bawaan sistem ini', async (l) => {
    await l.go(web.url + '/')
    await l.command('terminal')
    await until('halaman terminal', async () => (await l.tab()).page === 'terminal')
    const ready = () => until('siap menerima perintah', async () => /[$#%>] *$/.test((await screen(l)).trimEnd()), 40_000)
    await ready()
    await send(l, windows ? 'echo "a$(6*7)b $env:TERM_PROGRAM"\r' : 'echo a$((6*7))b $TERM_PROGRAM\r')
    await sees(l, /^a42b Lavora$/m)
    // Ukuran yang dilihat shell sama dengan yang tampil.
    await send(l, windows ? 'echo "ukuran $($Host.UI.RawUI.WindowSize.Height)"\r' : 'echo ukuran $(stty size)\r')
    const { t } = await sees(l, /^ukuran \d+/m)
    assert.equal(Number(/^ukuran (\d+)/m.exec(t)[1]), await l.page('terminal', 'document.querySelectorAll(".xterm-rows > div").length'))
    assert.equal(await l.page('terminal', '(e => e.offsetWidth - e.clientWidth)(document.querySelector(".xterm-viewport"))'), 0, 'tidak ada bilah gulir kedua')
    // Ctrl+C menghentikan program, dan `exit` menutup tabnya.
    await ready()
    await send(l, windows ? 'Start-Sleep 60\r' : 'sleep 60\r')
    await sleep(700)
    await send(l, '\x03')
    await ready()
    await send(l, 'echo lanjut\r')
    await sees(l, /^lanjut$/m)
    await send(l, 'exit\r')
    await until('tab tertutup', async () => (await l.state()).tabs.every((t) => t.page !== 'terminal'))
  })

  uji('mengetik, ukuran, dan tombol milik shell', async (l) => {
    await l.go(web.url + '/')
    await start(l)
    run(l, 'echo a$((6*7))b $TERM_PROGRAM')
    await sees(l, 'a42b Lavora')
    // Ukuran yang dilihat shell sama dengan yang tampil.
    run(l, 'echo ukuran $(stty size)')
    const { t } = await sees(l, /^ukuran \d+ \d+$/m)
    const rows = await l.page('terminal', 'document.querySelectorAll(".xterm-rows > div").length')
    assert.equal(Number(/^ukuran (\d+)/m.exec(t)[1]), rows)
    // Ctrl+W menghapus kata, bukan menutup tab; Ctrl+C menghentikan program.
    l.type('echo satu salah')
    l.key('ctrl+w')
    run(l, 'dua')
    await sees(l, /^satu dua$/m)
    run(l, 'sleep 60')
    await sleep(300)
    l.key('ctrl+c')
    run(l, 'echo lanjut-$?')
    await sees(l, 'lanjut-130')
    // Menutup tab selagi ada program berjalan ditanyakan dulu.
    run(l, 'sleep 61')
    await sleep(400)
    l.key('ctrl+shift+w')
    const ask = () => l.x11('search', '--onlyvisible', '--name', 'Tutup terminal ini').split('\n')[0]
    await until('pertanyaan', ask)
    l.key('Escape')
    await until('pertanyaan ditutup', () => { try { return !ask() } catch { return true } })
    assert.equal((await l.tab()).page, 'terminal', 'batal berarti tab tetap terbuka')
    l.key('ctrl+c')
    assert.equal(await l.page('terminal', 'getComputedStyle(document.querySelector(".xterm-viewport")).backgroundColor'), 'rgba(0, 0, 0, 0)', 'tidak ada bingkai hitam')
    // Zoom mengubah ukuran huruf terminal saja.
    l.key('ctrl+equal')
    await until('huruf membesar', async () => (await l.state()).settings.terminalSize === 14)
    run(l, 'echo sesudah-zoom')
    await sees(l, 'sesudah-zoom')
    // Judul dari program tampil di bilah, dan `exit` menutup tabnya.
    run(l, "printf '\\033]0;Judul saya\\007'")
    await until('judul', async () => (await l.tab()).title === 'Judul saya')
    run(l, 'exit')
    await until('tab tertutup', async () => (await l.state()).tabs.every((t) => t.page !== 'terminal'))
  }, { LAVORA_UJI_DIALOG: '1' })

  uji('shell tetap berjalan di latar, dan layarnya kembali utuh', async (l) => {
    await l.go(web.url + '/')
    await start(l)
    run(l, "printf '\\033[31mmerah\\033[0m\\n'; (sleep 1; echo selesai-di-latar) &")
    await sees(l, /^merah$/m)
    const first = (await l.tab()).id
    await l.command('terminal')
    await until('tab kedua', async () => (await l.tab()).id !== first && (await l.tab()).page === 'terminal')
    await until('layar kedua kosong', async () => !(await screen(l)).includes('merah'))
    await sees(l, /[$#] *$/m)
    run(l, 'echo yang-kedua')
    await sees(l, 'yang-kedua')
    assert.equal((await l.views()).filter((v) => v.label.endsWith('-terminal')).length, 1, 'semua terminal memakai satu halaman')
    await sleep(900)
    const win = (await l.windows()).at(-1)
    await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'activate',arg:${first}}) && 1`, win)
    const { t } = await sees(l, 'selesai-di-latar')
    assert.ok(t.includes('merah') && !t.includes('yang-kedua'), t)
    assert.ok(await l.page('terminal', '[...document.querySelectorAll(".xterm-rows span")].some(s => s.textContent.includes("merah") && /xterm-fg-1/.test(s.className))'), 'warnanya ikut kembali')
    run(l, 'echo masih-hidup')
    await sees(l, 'masih-hidup')
  })

  uji('sesi yang sama di Terminal bawaan', async (l) => {
    await start(l)
    run(l, 'echo dari-lavora')
    await sees(l, 'dari-lavora')
    await l.page('terminal', 'document.querySelector("#luar").click()')
    const id = await until('jendela xterm', () => l.x11('search', '--onlyvisible', '--class', 'xterm').split('\n')[0])
    await until('tersambung', () => l.page('terminal', 'document.querySelector("#luar").getAttribute("aria-pressed") === "true"'))
    l.x11('windowactivate', '--sync', id)
    await sleep(300)
    run(l, 'echo dari-luar $((40+2))')
    await sees(l, 'dari-luar 42')
    if (process.env.POTRET) l.shot(process.env.POTRET)
    // Ukuran mengikuti jendela luar, dan Lavora menampilkan persis layar itu.
    l.x11('windowsize', '--sync', id, 500, 300)
    await sleep(900)
    run(l, 'echo ukuran $(stty size)')
    const { t } = await sees(l, /ukuran \d+ \d+/)
    assert.equal(Number(/^ukuran (\d+)/m.exec(t)[1]), await l.page('terminal', 'document.querySelectorAll(".xterm-rows > div").length'))
    l.x11('windowkill', id)
    await until('lepas', () => l.page('terminal', 'document.querySelector("#luar").getAttribute("aria-pressed") === "false"'))
    l.x11('windowactivate', '--sync', l.x11('search', '--onlyvisible', '--name', 'Lavora$').split('\n').at(-1))
    await l.page('terminal', 'document.querySelector(".xterm-helper-textarea").focus()')
    await sleep(300)
    run(l, 'echo tetap-hidup')
    await sees(l, 'tetap-hidup')
  })

  uji('mencari di dalam terminal', async (l) => {
    await start(l)
    run(l, 'for i in $(seq 1 300); do echo baris-$i; done; echo jarum-akhir')
    await sees(l, /^jarum-akhir$/m)
    l.key('ctrl+shift+f')
    await until('kotak cari', () => l.page('terminal', 'document.activeElement === document.querySelector("#cari input")'))
    const count = () => l.page('terminal', 'document.querySelector("#cari output").textContent')
    l.type('baris-7')
    // 7, 70 sampai 79, dan tidak ada yang lain di bawah 300; perintahnya sendiri memuat "baris-$i".
    await until('jumlah', async () => (await count()) === '11 dari 11')
    await sees(l, /^baris-79$/m)
    l.key('Return')
    await until('ke atas', async () => (await count()) === '10 dari 11')
    l.key('shift+Return')
    await until('ke bawah', async () => (await count()) === '11 dari 11')
    l.key('ctrl+a')
    l.type('tidak-mungkin-ada')
    await until('kosong', async () => (await count()) === 'Tidak ada')
    l.key('Escape')
    await until('tertutup', () => l.page('terminal', 'document.querySelector("#cari").hidden && document.activeElement.classList.contains("xterm-helper-textarea")'))
    // Ctrl+F tanpa Shift tetap milik shell: kursor maju satu huruf.
    l.type('echo ab')
    for (const k of ['ctrl+b', 'ctrl+b', 'ctrl+f']) l.key(k)
    run(l, 'X')
    await sees(l, /^aXb$/m)
  })

  uji('folder terakhir diingat, dan terminal bisa dibuka di folder unduhan', async (l) => {
    await l.go(web.url + '/')
    await start(l)
    const dir = join(realpathSync(l.home), 'proyek & coba')
    mkdirSync(dir)
    run(l, `cd ~/proyek*; pwd`)
    await sees(l, 'proyek & coba')
    const newest = async () => (await l.state()).tabs.filter((t) => t.page === 'terminal').length
    // Terminal baru mulai di folder yang sama.
    await l.command('terminal')
    await until('tab kedua', async () => (await newest()) === 2)
    await sees(l, /[$#] *$/m)
    run(l, 'echo di=$PWD=')
    await sees(l, `di=${dir}=`)
    // Ditutup lalu dibuka lagi.
    run(l, 'mkdir -p sub; cd sub; pwd')
    await sees(l, 'coba/sub')
    await l.command('tutup-tab')
    await until('tertutup', async () => (await newest()) === 1)
    await l.command('buka-lagi')
    await until('terbuka lagi', async () => (await newest()) === 2)
    await until('layar baru', async () => { const t = await screen(l); return !t.includes('mkdir') && /[$#] *$/m.test(t) })
    run(l, 'echo di=$PWD=')
    await sees(l, `di=${dir}/sub=`)
    // Setelah Lavora ditutup dan dibuka kembali.
    await l.page('terminal', 'window.__TAURI_INTERNALS__.invoke("page", { name: "settings", arg: { startup: "restore" } }) && 1')
    await until('pengaturan', async () => (await l.state()).settings.startup === 'restore')
    await l.quit()
    await l.launch()
    await until('terminal kembali', async () => (await l.tab()).page === 'terminal')
    await sees(l, /[$#] *$/m)
    await until('fokus', () => l.page('terminal', 'document.activeElement.classList.contains("xterm-helper-textarea")'))
    run(l, 'echo di=$PWD=')
    await sees(l, `di=${dir}/sub=`)
    // Dari daftar unduhan.
    await l.command('tab-baru')
    await l.go(web.url + '/')
    await l.web('location.href = "/berkas.txt"; 1')
    await until('berkas', () => existsSync(join(l.home, 'Downloads', 'berkas.txt')))
    await l.command('unduhan')
    await until('tombol', () => l.page('unduhan', '!!document.querySelector("[aria-label=\\"Buka terminal di folder ini\\"]")'))
    await l.page('unduhan', 'document.querySelector("[aria-label=\\"Buka terminal di folder ini\\"]").click()')
    await until('terminal unduhan', async () => (await l.tab()).page === 'terminal')
    await until('layar unduhan', async () => { const t = await screen(l); return !t.includes('sub') && /[$#] *$/m.test(t) })
    run(l, 'ls; pwd')
    await sees(l, /berkas\.txt[\s\S]*\/Downloads$/m)
  })

  uji('font dan warna', async (l) => {
    await start(l)
    const css = (sel, prop) => l.page('terminal', `getComputedStyle(document.querySelector(${JSON.stringify(sel)})).${prop}`)
    await l.command('pengaturan')
    await until('pilihan', () => l.page('pengaturan', '!!document.querySelector("#terminalColors")'))
    const pick = (id, v) => l.page('pengaturan', `(() => { const e = document.querySelector('#${id}'); e.value = ${JSON.stringify(v)}; e.dispatchEvent(new Event('change')); return 1 })()`)
    const fonts = await until('daftar font', async () => { const all = await l.page('pengaturan', '[...document.querySelector("#terminalFont").options].map(o => o.value)'); return all.length > 2 && all })
    assert.ok(fonts.includes('DejaVu Sans Mono') && !fonts.includes('Consolas'), 'hanya font yang terpasang: ' + fonts)
    await pick('terminalFont', 'DejaVu Sans Mono')
    await pick('terminalColors', 'dracula')
    await pick('terminalSize', '16')
    await until('tersimpan', async () => { const s = (await l.state()).settings; return s.terminalFont === 'DejaVu Sans Mono' && s.terminalColors === 'dracula' && s.terminalSize === 16 })
    assert.equal(await until('contoh', () => l.page('pengaturan', 'getComputedStyle(document.querySelector(".contoh")).backgroundColor')), 'rgb(40, 42, 54)')
    // Font yang tidak terdaftar bisa ditulis sendiri, dan yang tidak ada diberi tahu.
    await pick('terminalFont', '?')
    await until('kolom nama', () => l.page('pengaturan', '!!document.querySelector("#nama-font")'))
    await pick('nama-font', 'Font Khayalan')
    await until('kabar font', () => l.page('pengaturan', 'document.body.innerText.includes("Font Khayalan tidak ditemukan")'))
    await l.command('terminal')
    await until('warna terminal', async () => (await css('body', 'backgroundColor')) === 'rgb(40, 42, 54)')
    assert.equal(await css('h1', 'color'), 'rgb(232, 238, 240)', 'kepalanya ikut gelap')
    assert.match(await css('.xterm-rows', 'fontFamily'), /^"?Font Khayalan/)
    assert.equal(await css('.xterm-rows', 'fontSize'), '16px')
    await sees(l, /[$#] *$/m)
    run(l, 'echo tetap jalan')
    await sees(l, /^tetap jalan$/m)
  })

  uji('hanya halaman terminal yang boleh memakai shell', async (l) => {
    await l.go(web.url + '/')
    const tries = `Promise.resolve().then(() => window.__TAURI_INTERNALS__.invoke('terminal',{name:'new',id:0,data:''})).then(() => 'boleh', () => 'ditolak').then(r => { document.title = 'hasil ' + r }) && 1`
    await l.web(tries)
    await until('situs ditolak', async () => (await l.tab()).title === 'hasil ditolak')
    await l.command('pengaturan')
    await l.page('pengaturan', `window.__TAURI_INTERNALS__.invoke('terminal',{name:'new',id:0,data:''}).then(() => { window.hasil = 'boleh' }, () => { window.hasil = 'ditolak' }) && 1`)
    assert.equal(await until('halaman lain ditolak', () => l.page('pengaturan', 'window.hasil ?? false')), 'ditolak')
    // Situs juga tidak bisa membuka halaman terminal.
    await l.go(web.url + '/')
    await l.web('location.href = "lavora://localhost/terminal"; 1')
    await sleep(700)
    assert.ok(!(await l.state()).tabs.some((t) => t.page === 'terminal'))
  })
})
