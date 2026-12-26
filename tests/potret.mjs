// Potret Lavora di komputer sungguhan: gambar layar, situs nyata, kemampuan mesin web, dan memori.
// Bukan uji lulus atau gagal, melainkan bahan untuk dilihat orang sebelum merilis.
//   node tests/potret.mjs [folder hasil]
// Dengan SITUS (alamat dipisah spasi) dan ULANG, situs itu saja yang dibuka berkali-kali, tiap kali dengan profil kosong,
// untuk mencari sebab yang jarang muncul. Dengan PEMBANDING, situsnya dibuka di peramban Chromium itu, bukan di Lavora.
import { execFileSync, spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { Lavora, site, sleep, until } from './bantu.mjs'

const out = resolve(process.argv[2] ?? 'potret')
mkdirSync(out, { recursive: true })
const system = process.platform
const report = { sistem: system, situs: [], kemampuan: null, memori: {}, galat: [] }
const attempt = async (what, run) => { try { return await run() } catch (e) { report.galat.push(`${what}: ${e.message.split('\n')[0]}`) } }
const powershell = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script]).toString()

const shot = (l, name) => attempt('potret ' + name, () => {
  const file = join(out, name + '.jpg')
  if (system === 'darwin') {
    execFileSync('screencapture', ['-x', '-t', 'jpg', file])
    execFileSync('sips', ['-Z', '1600', '-s', 'formatOptions', '65', file], { stdio: 'ignore' })
  } else if (system === 'win32') {
    powershell(`Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
      $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
      [System.Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
      $i.Save('${file}', [System.Drawing.Imaging.ImageFormat]::Jpeg)`)
  } else execFileSync('import', ['-window', 'root', '-quality', '70', file], { env: l.env })
})

/** Rinciannya ikut dicatat: angka 0 berarti prosesnya tidak terbaca, jadi jumlahnya kurang. */
const total = (mb) => ({ MB: Math.round(mb.reduce((a, b) => a + b, 0)), proses: mb.map((n) => Math.round(n)).sort((a, b) => b - a).join(' ') })

/** Memori Lavora beserta semua proses pembantunya, dalam MB, dengan ukuran yang ditampilkan pengelola tugas tiap sistem. */
const memory = () => {
  if (system === 'win32') {
    const rows = JSON.parse(powershell(`@(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.Name -match '^(lavora|msedgewebview2)' } | Select-Object Name, WorkingSetPrivate) | ConvertTo-Json -Compress`) || '[]')
    const all = [rows].flat()
    return total(all.map((r) => Number(r.WorkingSetPrivate) / 1048576))
  }
  const pids = execFileSync('ps', ['-axo', 'pid=,command=']).toString().split('\n').filter((r) => /target\/debug\/lavora$|WebKit(Web|Network|GPU)Process|com\.apple\.WebKit/.test(r) && !/dbus-run/.test(r)).map((r) => r.trim().split(' ')[0])
  if (system === 'linux') {
    return total(pids.map((p) => { try { return Number(/^Pss: +(\d+)/m.exec(readFileSync(`/proc/${p}/smaps_rollup`, 'utf8'))[1]) / 1024 } catch { return 0 } }))
  }
  const unit = { KB: 1 / 1024, MB: 1, GB: 1024 }
  const mb = pids.map((p) => { try { const m = /Footprint: ([\d.]+) (KB|MB|GB)/.exec(execFileSync('sudo', ['-n', 'footprint', p], { stdio: ['ignore', 'pipe', 'ignore'] }).toString()); return Number(m[1]) * unit[m[2]] } catch { return 0 } })
  return total(mb)
}

const ABILITIES = `(async () => {
  const drm = async (name) => { try { await navigator.requestMediaKeySystemAccess(name, [{ initDataTypes: ['cenc', 'sinf', 'skd', 'keyids'], videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"' }] }]); return true } catch (e) { return e.name } }
  const quick = (p) => Promise.race([Promise.resolve(p).catch((e) => e.name), new Promise((ok) => setTimeout(ok, 3000, 'tanpa jawaban'))])
  window.lavoraKemampuan = {
    ua: navigator.userAgent, aman: isSecureContext,
    notifikasi: typeof Notification === 'undefined' ? 'tidak ada' : Notification.permission, push: 'PushManager' in window, pekerjaLayanan: 'serviceWorker' in navigator,
    passkey: typeof PublicKeyCredential !== 'undefined' && await quick(PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()),
    berbagiLayar: !!navigator.mediaDevices?.getDisplayMedia, kamera: !!navigator.mediaDevices?.getUserMedia,
    widevine: await quick(drm('com.widevine.alpha')), playready: await quick(drm('com.microsoft.playready.recommendation')), fairplay: await quick(drm('com.apple.fps')),
    video: Object.fromEntries([['h264', 'video/mp4; codecs="avc1.42E01E"'], ['hevc', 'video/mp4; codecs="hvc1.1.6.L93.B0"'], ['vp9', 'video/webm; codecs="vp9"'], ['av1', 'video/mp4; codecs="av01.0.05M.08"']].map(([k, t]) => [k, document.createElement('video').canPlayType(t) || 'tidak'])),
    webgl: !!document.createElement('canvas').getContext('webgl2'), webgpu: !!navigator.gpu, bahasa: navigator.language
  }
})(), 1`

/** Mengapa sebuah halaman tidak kunjung selesai: menurut mesin webnya sendiri, dan menurut peristiwa yang diterima Lavora. */
const STUCK = `(() => {
  const done = new Set(performance.getEntriesByType('resource').map((r) => r.name))
  const rest = [...document.querySelectorAll('img[src], script[src], link[rel=stylesheet], iframe')].map((e) => e.src || e.href).filter((u) => u && !done.has(u))
  return JSON.stringify({ siap: document.readyState, onload: performance.timing.loadEventEnd - performance.timing.navigationStart, bingkai: [...document.querySelectorAll('iframe')].map((f) => f.src.slice(0, 120)), belum: rest.slice(0, 12).map((u) => u.slice(0, 160)) })
})()`
/** Bingkai yang selesai dimuat tercatat beserta lamanya; yang tidak tercatat masih ditunggu. Dibaca beberapa saat setelah halamannya selesai. */
const FRAMES = `JSON.stringify([...document.querySelectorAll('iframe')].filter((f) => /^http/.test(f.src)).map((f) => [f.src.slice(0, 60), performance.getEntriesByType('resource').filter((r) => r.name === f.src).map((r) => Math.round(r.duration)).join() || 'belum']))`
const settled = async (run) => { if (!process.env.JEDA) return; await sleep(Number(process.env.JEDA)); return JSON.parse(await run(FRAMES)) }
const visit = (l, url) => attempt(url, async () => {
  await l.command('tab-baru')
  const [from, before] = [Date.now(), l.log.length]
  await l.shell(`window.__TAURI_INTERNALS__.invoke('shell',{name:'navigate',arg:${JSON.stringify(url)}}) && 1`)
  try {
    const t = await until('halaman ' + url, async () => { const now = await l.tab(); return (now.problem || (!now.loading && now.url.startsWith('http') && now.title)) && now }, 25_000)
    report.situs.push({ url: t.url, judul: t.title, masalah: t.problem?.cause ?? null, detail: t.problem?.detail ?? null, ms: Date.now() - from, bingkai: await settled((js) => l.web(js)) })
  } catch (e) {
    report.situs.push({ url, macet: await l.web(STUCK).then(JSON.parse, String), catatan: l.log.slice(before).split('\n').slice(-40) })
    throw e
  }
})

/** Situs yang sama di peramban lain, supaya jelas apakah sebabnya Lavora atau situs dan jaringannya. */
async function rival(exe, urls) {
  const base = 'http://127.0.0.1:9333/json'
  const args = ['--remote-debugging-port=9333', `--user-data-dir=${mkdtempSync(join(tmpdir(), 'pembanding-'))}`, '--no-first-run', '--no-default-browser-check', ...(system === 'linux' ? ['--headless', '--no-sandbox'] : []), 'about:blank']
  const p = spawn(exe, args, { stdio: 'ignore' })
  const gone = new Promise((ok) => p.on('exit', ok))
  try {
    await until('peramban pembanding', async () => (await fetch(base + '/version')).ok, 30_000)
    for (const url of urls) {
      const from = Date.now()
      const page = await (await fetch(`${base}/new?${encodeURIComponent(url)}`, { method: 'PUT' })).json()
      const ws = new WebSocket(page.webSocketDebuggerUrl)
      await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no })
      const run = (expression) => new Promise((ok) => { ws.onmessage = (m) => ok(JSON.parse(m.data).result?.result?.value); ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, returnByValue: true } })) })
      try {
        await until(url, async () => (await run('location.href !== "about:blank" && document.readyState')) === 'complete', 25_000)
        report.situs.push({ url, ms: Date.now() - from, bingkai: await settled(run) })
      } catch { report.situs.push({ url, macet: JSON.parse(await run(STUCK)) }) }
      ws.close()
    }
  } finally { p.kill(); await gone; await sleep(1000) }
}

if (process.env.SITUS) {
  const urls = process.env.SITUS.split(' ')
  for (let n = Number(process.env.ULANG ?? 10); n > 0; n--) {
    if (process.env.PEMBANDING) await rival(process.env.PEMBANDING, urls)
    else {
      const l = await Lavora.start({ settings: { onboarded: true } })
      try { for (const url of urls) await visit(l, url) } finally { await l.stop() }
      if (n < 2) console.log(l.log)
    }
    console.log(report.situs.splice(0).map((x) => x.macet ? 'MACET ' + JSON.stringify(x, null, 1) : `${x.ms} ms ${x.masalah ?? ''} ${x.url} ${x.bingkai ? JSON.stringify(x.bingkai) : ''}`).join('\n'))
  }
  process.exit()
}

const l = await Lavora.start({ settings: { onboarded: true } })
try {
  await attempt('halaman tab baru', () => l.page('tab-baru', '1'))
  await sleep(1800)
  await shot(l, '1-tab-baru')
  report.memori.awal = await attempt('memori awal', memory)

  for (const url of ['https://id.wikipedia.org/wiki/Indonesia', 'https://github.com/', 'https://www.google.com/', 'https://www.youtube.com/']) await visit(l, url)
  await attempt('penanda', () => l.shell(`window.__TAURI_INTERNALS__.invoke('shell', { name: 'bookmark-save', arg: { id: 0, url: 'https://id.wikipedia.org/', title: 'Wikipedia', folder: '' } }) && 1`))
  await sleep(2500)
  await shot(l, '2-situs')
  await attempt('kemampuan', async () => {
    await l.command('tab-baru')
    await l.go(report.situs.find((x) => !x.masalah && !x.macet).url)
    await l.web(ABILITIES)
    report.kemampuan = await until('kemampuan', () => l.web('window.lavoraKemampuan ?? false'))
  })
  for (const [cmd, name] of [['pengaturan', '3-pengaturan'], ['terminal', '4-terminal'], ['ciutkan', '5-ringkas']]) {
    await attempt(cmd, () => l.command(cmd))
    await sleep(2500)
    await shot(l, name)
  }
} finally { await l.stop() }

// Memori dengan banyak tab, memakai halaman yang sama di setiap sistem supaya bisa dibandingkan.
const heavy = await site({ '/': '<title>Berat</title>' + '<p>isi halaman yang cukup panjang</p>'.repeat(4000) })
const many = await Lavora.start({ settings: { onboarded: true, memory: 'otomatis' }, env: { LAVORA_UJI_CEPAT: '30' } })
try {
  for (let i = 0; i < 20; i++) {
    await many.command('tab-baru')
    await attempt('tab ' + i, () => many.go(heavy.url + '/?' + i))
  }
  await sleep(7000)
  report.memori['20 tab'] = await attempt('memori 20 tab', memory)
  report.memori['tab hidup'] = (await many.views()).filter((v) => v.label.startsWith('web-')).length
} finally { await many.stop(); heavy.close() }

writeFileSync(join(out, 'laporan.json'), JSON.stringify(report, null, 2))
console.log(JSON.stringify(report, null, 2))
