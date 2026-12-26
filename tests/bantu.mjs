// Menjalankan Lavora (build dengan fitur `uji`) dan mengendalikannya lewat soket. Di Linux memakai layar maya;
// di Mac dan Windows memakai layar yang ada, tanpa tetikus dan papan ketik buatan.
import { execFileSync, spawn } from 'node:child_process'
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { createServer as createSecureServer } from 'node:https'
import { lookup } from 'node:dns/promises'
import { connect } from 'node:net'
import { release, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

export { sleep }
const linux = process.platform === 'linux'
export const BIN = fileURLToPath(new URL('../src-tauri/target/debug/lavora' + (process.platform === 'win32' ? '.exe' : ''), import.meta.url))
// Beberapa berkas uji bisa berjalan serentak, jadi tiap proses mendapat 50 nomor layar dan porta sendiri.
let counter = (process.pid % 80) * 50
// Semua situs uji ada di komputer ini, jadi proksi hanya mengaburkan sebab kegagalan.
const withoutProxy = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/proxy/i.test(k)))

/** Lavora sisa uji yang dihentikan paksa masih menjawab di portanya, dan uji berikutnya tidak boleh tersambung ke sana. */
const taken = (port) => new Promise((ok) => {
  const c = connect(port, '127.0.0.1', () => { c.destroy(); ok(true) }).on('error', () => ok(false))
})

/** Mac dan Windows tidak punya tetikus dan papan ketik buatan seperti xdotool di layar maya Linux. */
class NoInput extends Error {}

export async function until(what, run, ms = 15_000) {
  const end = Date.now() + ms
  let last
  while (Date.now() < end) {
    try { last = await run() } catch (e) {
      if (e instanceof NoInput) throw e
      last = String(e)
      await sleep(60)
      continue
    }
    if (last && typeof last !== 'string') return last
    if (typeof last === 'string' && !last.startsWith('Error')) return last
    await sleep(60)
  }
  throw new Error(`Terlalu lama menunggu: ${what} (terakhir: ${JSON.stringify(last)})`)
}

/** Satu uji: Lavora dibuka, dipakai, lalu ditutup. Yang butuh tetikus buatan berhenti di titik itu dan tercatat dilewati. */
export async function use(t, options, run) {
  if (process.env.UJI_HANYA && !new RegExp(process.env.UJI_HANYA).test(t.name)) return t.skip('tidak dipilih')
  const l = await Lavora.start(options)
  try { await run(l) } catch (e) {
    if (e instanceof NoInput) return t.skip(e.message)
    // Catatan Lavora ditempelkan ke galat baru, karena pesan milik assert tidak ikut berubah.
    throw new Error([e.message, ...l.log.split('\n').filter((x) => !/dbus|^$/.test(x))].join('\n'), { cause: e })
  } finally { await l.stop() }
}

/** Sertifikat yang dibuat sendiri, seperti di router dan NAS: tidak ada pihak yang menjaminnya. `sloppy`: ditulis tidak baku, dan ditolak mentah-mentah oleh Chromium. */
export function certificate({ sloppy } = {}) {
  const der = (tag, ...parts) => {
    const body = Buffer.concat(parts), n = body.length
    const length = n < 128 ? [n] : n < 256 && !sloppy ? [0x81, n] : [0x82, n >> 8, n & 255]
    return Buffer.concat([Buffer.from([tag, ...length]), body])
  }
  const hex = (s) => Buffer.from(s, 'hex')
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' })
  const ecdsa = der(0x30, hex('06082a8648ce3d040302'))
  const name = der(0x30, der(0x31, der(0x30, hex('0603550403'), der(0x0c, Buffer.from('Router')))))
  const time = (years) => der(0x17, Buffer.from(new Date(Date.now() + years * 31e9).toISOString().slice(2, 19).replace(/[-:T]/g, '') + 'Z'))
  const names = der(0x30, der(0x87, Buffer.from([127, 0, 0, 1])), der(0x82, Buffer.from('localhost')))
  const body = der(0x30, der(0xa0, der(2, hex('02'))), der(2, hex('01'), randomBytes(8)), ecdsa, name, der(0x30, time(-1), time(1)), name,
    publicKey.export({ type: 'spki', format: 'der' }), der(0xa3, der(0x30, der(0x30, hex('0603551d11'), der(4, names)))))
  const all = der(0x30, body, ecdsa, der(3, hex('00'), sign('sha256', body, privateKey))).toString('base64')
  return { key: privateKey.export({ type: 'pkcs8', format: 'pem' }), cert: `-----BEGIN CERTIFICATE-----\n${all}\n-----END CERTIFICATE-----\n` }
}

/** Situs kecil untuk uji: { '/jalur': 'html' | (req, res) => void }. Dengan `tls`, situsnya memakai https. */
export async function site(routes, tls, port = 0) {
  const server = (tls ? createSecureServer : createServer)(tls ?? {}, (req, res) => {
    const r = routes[req.url.split('?')[0]]
    if (typeof r === 'function') return r(req, res)
    res.writeHead(r === undefined ? 404 : 200, { 'content-type': 'text/html; charset=utf-8' })
    res.end(r ?? '')
  })
  await new Promise((ok) => server.listen(port, '127.0.0.1', ok))
  // Bila Lavora gagal dibuka, situs ini tidak boleh menahan proses uji sampai batas waktu.
  server.unref()
  const url = `http${tls ? 's' : ''}://127.0.0.1:${server.address().port}`
  return { url, server, close: () => { server.closeAllConnections(); server.close() } }
}

/** macOS hanya melayani notifikasi dari program yang berada di dalam paket .app bertanda tangan. */
let bundled
function bundle() {
  if (process.platform !== 'darwin') return BIN
  if (bundled) return bundled
  const app = join(dirname(BIN), 'Lavora Uji.app', 'Contents')
  mkdirSync(join(app, 'MacOS'), { recursive: true })
  const info = { CFBundleIdentifier: 'id.lavora.browser.uji', CFBundleExecutable: 'lavora', CFBundleName: 'Lavora Uji', CFBundlePackageType: 'APPL', CFBundleVersion: '1' }
  const own = Object.entries(info).map(([k, v]) => `<key>${k}</key><string>${v}</string>`).join('')
  writeFileSync(join(app, 'Info.plist'), readFileSync(new URL('../src-tauri/Info.plist', import.meta.url), 'utf8').replace('<dict>', '<dict>' + own))
  copyFileSync(BIN, join(app, 'MacOS', 'lavora'))
  execFileSync('codesign', ['--force', '--sign', '-', dirname(app)], { stdio: 'ignore' })
  return (bundled = join(app, 'MacOS', 'lavora'))
}

export class Lavora {
  asked = []

  /** `app`: jalankan dari dalam paket .app di Mac. */
  static async start({ home, settings = { onboarded: true }, args = [], env = {}, size = '1280x820', wm = true, files = {}, app } = {}) {
    const l = new Lavora()
    l.bin = app ? bundle() : BIN
    l.home = home ?? mkdtempSync(join(tmpdir(), 'lavora-uji-'))
    let n
    do n = ++counter + 100; while (await taken(21000 + n))
    const data = join(l.home, 'data', 'id.lavora.browser')
    mkdirSync(data, { recursive: true })
    mkdirSync(join(l.home, 'Downloads'), { recursive: true })
    // Mac dan Windows punya folder unduhan sendiri; hasil uji tidak boleh jatuh ke folder milik pengguna.
    const place = linux ? {} : { downloadDir: join(l.home, 'Downloads') }
    if (!home && settings) writeFileSync(join(data, 'pengaturan.json'), JSON.stringify({ ...place, ...settings }))
    for (const [name, body] of Object.entries(files)) writeFileSync(join(data, name), body)
    l.data = data
    l.display = `:${n}`
    l.port = 21000 + n
    if (linux) l.x = spawn('Xvfb', [l.display, '-screen', '0', `${size}x24`, '-nolisten', 'tcp'], { stdio: 'ignore' })
    if (linux) await until('layar maya', () => { execFileSync('xdotool', ['getdisplaygeometry'], { env: { ...process.env, DISPLAY: l.display }, stdio: 'ignore' }); return true })
    if (linux && wm) l.wm = spawn('openbox', ['--sm-disable'], { env: { ...process.env, DISPLAY: l.display, HOME: l.home }, stdio: 'ignore' })
    l.env = {
      ...withoutProxy, HOME: l.home, DISPLAY: l.display, LAVORA_UJI_PORT: String(l.port), LAVORA_UJI_DATA: data, TZ: 'Asia/Jakarta', LIBGL_ALWAYS_SOFTWARE: '1', RUST_BACKTRACE: '1',
      XDG_DATA_HOME: join(l.home, 'data'), XDG_CACHE_HOME: join(l.home, 'cache'), XDG_CONFIG_HOME: join(l.home, 'config'),
      XDG_DOWNLOAD_DIR: join(l.home, 'Downloads'), NO_AT_BRIDGE: '1', ...env
    }
    mkdirSync(join(l.home, 'config'), { recursive: true })
    writeFileSync(join(l.home, 'config', 'user-dirs.dirs'), 'XDG_DOWNLOAD_DIR="$HOME/Downloads"\n')
    try { await l.launch(args) } catch (e) {
      l.#kill()
      l.wm?.kill()
      l.x?.kill()
      throw new Error(`${e.message}\n${l.log}`)
    }
    return l
  }

  /** `clicked`: alamatnya diklik di aplikasi lain. Di Mac alamat itu datang sebagai peristiwa ke paket .app, bukan lewat baris perintah. */
  async launch(args = [], clicked) {
    this.log = ''
    // Bus sendiri, supaya beberapa uji serentak tidak saling dianggap peluncuran kedua.
    const bus = join(this.home, 'bus')
    const stdio = ['ignore', 'pipe', 'pipe']
    this.p = linux
      ? spawn('dbus-run-session', ['--', 'sh', '-c', 'echo "$DBUS_SESSION_BUS_ADDRESS" > "$0"; exec "$@"', bus, this.bin, ...args], { env: this.env, stdio, detached: true })
      : clicked && process.platform === 'darwin'
        ? spawn('open', ['-W', '-a', dirname(dirname(dirname(this.bin))), '--env', `LAVORA_UJI_PORT=${this.port}`, '--env', `LAVORA_UJI_DATA=${this.data}`, ...args], { env: this.env, stdio })
        : spawn(this.bin, args, { env: this.env, stdio })
    for (const s of [this.p.stdout, this.p.stderr]) s.on('data', (d) => (this.log += d))
    this.exited = new Promise((ok) => this.p.on('exit', (code, signal) => {
      // Kode kerusakan di Windows baru terbaca dalam heksadesimal, misalnya c0000005.
      this.log += `\n[Lavora berhenti: kode ${code} (${((code ?? 0) >>> 0).toString(16)}), sinyal ${signal}; permintaan terakhir: ${this.asked.slice(-3).join(' ')}]\n`
      ok()
    }))
    await until('soket uji', () => this.#open(), linux ? 20_000 : 60_000)
    await until('bilah sisi', async () => (await this.shell('document.querySelectorAll("[role=tab]").length')) > 0, linux ? 20_000 : 60_000)
  }

  #open() {
    return new Promise((ok, no) => {
      const c = connect(this.port, '127.0.0.1')
      c.on('error', no)
      c.on('connect', () => {
        this.c = c
        this.waiting = []
        // Galat soket juga muncul di sini; penutupannya sudah ditangani di bawah.
        createInterface({ input: c }).on('error', () => {}).on('line', (line) => this.waiting.shift()?.(JSON.parse(line)))
        c.on('close', () => this.waiting.splice(0).forEach((f) => f({ error: 'soket tertutup' })))
        ok(true)
      })
    })
  }

  async ask(q) {
    if (this.c.destroyed) {
      // Beri waktu agar sebab berhentinya sempat tercatat.
      await Promise.race([this.exited, sleep(2000, null, { ref: false })])
      throw new Error('soket tertutup')
    }
    const line = JSON.stringify(q)
    this.asked.push(line.slice(0, 200))
    const r = await new Promise((ok) => { this.waiting.push(ok); this.c.write(line + '\n') })
    if ('error' in r) throw new Error(r.error)
    return r.ok
  }

  state(win) { return this.ask({ op: 'state', win }) }
  views() { return this.ask({ op: 'views' }) }
  command(arg, win) { return this.ask({ op: 'command', arg, win }) }
  menu(arg) { return this.ask({ op: 'menu', arg }) }
  windows() { return this.ask({ op: 'windows' }) }
  /** Pertanyaan yang sedang tampil sebagai dialog, misalnya sebelum menghentikan unduhan. */
  question() { return until('pertanyaan', () => this.ask({ op: 'question' })) }
  answer(yes) { return this.ask({ op: 'answer', arg: yes }) }
  async eval(label, arg) { return this.ask({ op: 'eval', label, arg }) }
  async view(start) { return until(`webview ${start}`, async () => (await this.views()).find((v) => v.label.startsWith(start))?.label) }
  async shell(js, win) { return this.eval(win ? `sisi-${win}` : `sisi-${(await this.windows()).at(-1)}`, js) }
  async page(name, js) {
    const label = await this.view(`dalam-${(await this.windows()).at(-1)}-${name}`)
    await until('halaman ' + name, () => this.eval(label, '!!window.lavoraPeristiwa && !!document.querySelector("h1")'))
    return this.eval(label, js)
  }
  /** Jalankan di situs yang sedang tampil. */
  async web(js) { return this.eval(await this.view(`web-${(await this.windows()).at(-1)}-${(await this.state()).active}-`), js) }
  async tab() { const s = await this.state(); return s.tabs.find((t) => t.id === s.active) }
  async go(url) {
    await this.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'navigate',arg:${JSON.stringify(url)}}) && 1`)
    let since = 0, t
    return until('halaman ' + url, async () => {
      t = await this.tab()
      if (!t.url.startsWith(url) || t.loading || t.problem) return (since = 0) || false
      // Judul tiba sesaat setelah halaman selesai dimuat; sampai saat itu yang tampil alamatnya.
      since ||= Date.now()
      return (!url.includes(t.title.split('/')[0]) || Date.now() - since > 700) && t
    }).catch((e) => { e.message += ' ' + JSON.stringify(t); throw e })
  }

  /** Buka situs yang sertifikatnya ditolak, lewat dua tombol yang sama dengan yang ditekan pengguna. */
  async trust() {
    for (const text of ['Tetap buka…', 'Tetap buka']) {
      await until('tombol ' + text, () => this.shell(`(() => { const b = [...document.querySelectorAll('#masalah button')].find((b) => b.textContent === ${JSON.stringify(text)}); b?.click(); return !!b })()`))
    }
  }

  /** Jalankan Lavora sekali lagi pada bus yang sama, seperti mengeklik tautan di aplikasi lain. */
  async second(...args) {
    const env = { ...this.env, LAVORA_UJI_PORT: '', ...(linux && { DBUS_SESSION_BUS_ADDRESS: readFileSync(join(this.home, 'bus'), 'utf8').trim() }) }
    return new Promise((ok) => spawn(this.bin, args, { env, stdio: 'ignore' }).on('exit', ok))
  }
  /** Sudut kiri atas isi jendela di layar; bingkai pengelola jendela tidak ikut dihitung. */
  async origin() {
    const id = await until('jendela Lavora', () => this.x11('search', '--onlyvisible', '--name', 'Lavora$').split('\n').at(-1))
    this.x11('mousemove', '--window', id, 0, 0)
    const g = Object.fromEntries(this.x11('getmouselocation', '--shell').split('\n').map((r) => r.split('=')))
    return { x: Number(g.X), y: Number(g.Y) }
  }

  /** Gerakan jari hanya bisa ditiru lewat jalan uji milik WebView2 dan WKWebView. */
  needsTouch() { if (linux) throw new NoInput('perlu papan sentuh buatan') }
  /** Tiruan geseran bawaan baru ada di WebKit milik macOS 26 (Darwin 25). */
  needsSwipe() {
    this.needsTouch()
    if (process.platform === 'darwin' && parseInt(release()) < 25) throw new NoInput('WebKit di sini belum bisa meniru geseran')
  }
  /** macOS 15 tidak mengenal *.localhost. Tanpa alamatnya, iklan yang tidak tampil bukan bukti pemblokirnya bekerja. */
  async needsAds() {
    if (process.platform === 'darwin') await lookup('iklan-uji.localhost').catch(() => { throw new NoInput('tambahkan "127.0.0.1 iklan-uji.localhost" ke /etc/hosts') })
  }
  /** WebView2 menampilkan notifikasi dan menanyakan izinnya sendiri. */
  needsNotices() { if (process.platform === 'win32') throw new NoInput('notifikasinya milik WebView2') }
  /** Hanya WebKit di Mac yang memberi tahu ukuran jendela yang diminta situs. */
  needsPopup() { if (process.platform !== 'darwin') throw new NoInput('jendela pop-up di sini dibuka sebagai tab, atau milik WebView2') }
  /** Nama domain karangan hanya sampai ke situs uji lewat proksi, dan WKWebView memakai proksi milik Mac. */
  needsProxy() { if (process.platform === 'darwin') throw new NoInput('perlu proksi untuk nama domain karangan') }
  needsInput() { if (!linux || process.env.UJI_TANPA_MASUKAN) throw new NoInput('perlu tetikus dan papan ketik buatan') }
  x11(...args) {
    this.needsInput()
    return execFileSync('xdotool', args.map(String), { env: this.env }).toString().trim()
  }
  key(...keys) { this.x11('key', '--clearmodifiers', ...keys) }
  type(text) { this.x11('type', '--delay', '12', text) }
  click(x, y, button = 1) { this.x11('mousemove', Math.round(x), Math.round(y), 'click', button) }
  shot(file) { execFileSync('import', ['-window', 'root', file], { env: this.env }) }

  async quit() {
    if (this.p.exitCode === null) await this.menu('keluar').then(() => this.answer(true)).catch(() => {})
    await Promise.race([this.exited, sleep(5000, null, { ref: false })])
    // Proses pembantu WebKit bisa hidup sebentar lebih lama daripada Lavora.
    this.#kill()
  }

  #kill() {
    try { linux ? process.kill(-this.p.pid, 'SIGKILL') : this.p.kill('SIGKILL') } catch {}
  }

  /** Jendela profil lain adalah proses sendiri. Di Linux ia ikut berhenti bersama kelompok prosesnya. */
  #sweep() {
    try {
      if (process.platform === 'darwin') execFileSync('pkill', ['-9', '-f', this.bin], { stdio: 'ignore' })
      if (process.platform === 'win32') {
        execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `Get-Process lavora -ErrorAction SilentlyContinue | Where-Object Path -eq '${BIN}' | Stop-Process -Force`], { stdio: 'ignore' })
      }
    } catch {}
  }

  async stop({ keep = false } = {}) {
    await this.quit()
    this.#sweep()
    this.wm?.kill()
    this.x?.kill()
    // Proses yang sedang berhenti masih bisa menulis ke sini, dan percobaan ulang milik Node tidak menghapus berkas yang baru muncul.
    if (!keep) await until('folder uji terhapus', () => { rmSync(this.home, { recursive: true, force: true }); return true }, 6000)
  }
}
