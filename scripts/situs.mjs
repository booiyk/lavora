// Buat situs proyek ke situs/ dari content/*.json dan, bila ada, daftar rilis GitHub.
//   LAVORA_RELEASES=berkas.json   hasil `gh api repos/PEMILIK/NAMA/releases`
//   GITHUB_REPOSITORY             "pemilik/nama"
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { SCENES } from '../ui/shared/scenes.ts'

const json = (f) => JSON.parse(readFileSync(f, 'utf8'))
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])
const day = (d) => new Date(d).toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Jakarta' })
const mb = (n) => `${Math.round(n / 1e6)} MB`
const list = (items) => `<ul>${items.map((i) => `<li>${esc(i)}</li>`).join('')}</ul>`

const pkg = json('package.json')
const changelog = json('content/changelog.json')
const privacy = json('content/privasi.json')
const repo = process.env.GITHUB_REPOSITORY || ''
const repoUrl = repo && `https://github.com/${repo}`
const macSigned = process.env.LAVORA_MAC_SIGNED === 'true'

const FILES = [
  { os: 'mac', arch: 'arm64', match: /-mac-arm64\.dmg$/, name: 'Mac dengan chip Apple', short: 'Unduh untuk Mac (chip Apple)', hint: 'M1 dan yang lebih baru' },
  { os: 'mac', arch: 'x64', match: /-mac-x64\.dmg$/, name: 'Mac dengan prosesor Intel', short: 'Unduh untuk Mac Intel', hint: 'Umumnya Mac keluaran 2020 ke bawah' },
  { os: 'windows', arch: 'x64', match: /-windows-x64\.exe$/, name: 'Windows', short: 'Unduh untuk Windows', hint: 'Windows 10 atau 11, 64-bit' }
]

/** Rilis terbaru yang memang punya berkas unduhan. */
function findRelease() {
  const file = process.env.LAVORA_RELEASES
  if (!file || !existsSync(file)) return null
  for (const r of json(file)) {
    if (r.draft) continue
    const files = FILES.flatMap((f) => {
      const a = r.assets.find((x) => f.match.test(x.name))
      return a ? [{ ...f, url: a.browser_download_url, size: a.size, file: a.name, sha256: a.digest?.replace(/^sha256:/, '') }] : []
    })
    if (files.length) return { version: r.tag_name.replace(/^v/, ''), date: r.published_at, url: r.html_url, files }
  }
  return null
}

const release = findRelease()
const version = release?.version ?? pkg.version

const NAV = [['./#unduh', 'Unduh'], ['perubahan.html', 'Catatan perubahan'], ['rilis.html', 'Info rilis'], ['privasi.html', 'Privasi']]

const page = ({ file, title, description, body, hero = '' }) => writeFileSync(`situs/${file}`, `<!doctype html>
<html lang="id">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<meta name="description" content="${esc(description)}">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(description)}">
<meta property="og:image" content="gambar/pratinjau.jpg">
<meta name="theme-color" content="#e6ecee" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#172024" media="(prefers-color-scheme: dark)">
<link rel="icon" href="ikon.svg" type="image/svg+xml">
<link rel="preload" href="jakarta.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="gaya.css">
</head>
<body${hero ? ' class="beranda"' : ''}>
<a class="lompat" href="#isi">Lompat ke isi</a>
<header class="atas">
  <a class="merek" href="./"><img src="ikon.svg" alt="" width="34" height="34">Lavora</a>
  <nav aria-label="Utama">${NAV.map(([href, name]) => `<a href="${href}"${href === file ? ' aria-current="page"' : ''}>${name}</a>`).join('')}</nav>
</header>
${hero}<main id="isi">
${body}
</main>
<footer>
  <p>Lavora ${esc(version)}, versi beta.</p>
  <nav aria-label="Kaki halaman">${NAV.slice(1).map(([href, name]) => `<a href="${href}">${name}</a>`).join('')}${repoUrl ? `<a href="${repoUrl}">Kode sumber</a><a href="${repoUrl}/issues">Laporkan masalah</a>` : ''}</nav>
</footer>
</body>
</html>
`)

rmSync('situs', { recursive: true, force: true })
mkdirSync('situs/foto', { recursive: true })
cpSync('site/gaya.css', 'situs/gaya.css')
cpSync('site/beranda.js', 'situs/beranda.js')
cpSync('site/gambar', 'situs/gambar', { recursive: true })
cpSync('ui/assets/ikon.svg', 'situs/ikon.svg')
cpSync('ui/assets/plus-jakarta-sans-latin-wght-normal.woff2', 'situs/jakarta.woff2')
writeFileSync('situs/.nojekyll', '')

// Beranda

const HOURS = { pagi: 'bromo-pagi', siang: 'raja-ampat', sore: 'padar', malam: 'sumba' }
const scenes = Object.entries(HOURS).map(([period, id]) => ({ period, ...SCENES.find((s) => s.id === id) }))
for (const s of scenes) cpSync(`ui/assets/scenes/${s.id}.webp`, `situs/foto/${s.id}.webp`)

const buttons = release
  ? `<p class="tombol-tombol">${release.files.filter((f) => f.arch === 'arm64' || f.os === 'windows').map((f) => `<a class="tombol" data-os="${f.os}" href="${esc(f.url)}">${f.short}</a>`).join('')}</p>
    <p class="kecil">Gratis. Versi ${esc(version)}, <a href="#unduh">pilihan lain dan cara memasang</a>.</p>`
  : `<p class="tombol-tombol"><a class="tombol" href="#unduh">Lihat cara memasang</a></p>
    <p class="kecil">Tautan unduhan muncul di sini begitu rilis pertama diterbitkan.</p>`

const hero = `<section class="pembuka" data-waktu="pagi">
  ${scenes.map((s, i) => `<img class="foto" data-waktu="${s.period}" ${i ? 'data-' : ''}src="foto/${s.id}.webp" alt="" style="object-position:${s.focus}"${i ? '' : ' fetchpriority="high"'}>`).join('\n  ')}
  <div class="kata">
    <h1>Buka tab baru, <br>lihat <span id="tempat">${esc(scenes[0].place)}</span></h1>
    <p>Lavora adalah peramban web yang rapi untuk Mac dan Windows. Tab dan penanda berjajar di sisi kiri, dan sisanya milik halaman yang Anda baca.</p>
    ${buttons}
  </div>
  <fieldset class="waktu">
    <legend>Lihat pada waktu</legend>
    ${scenes.map((s, i) => `<label><input type="radio" name="waktu" value="${s.period}" data-tempat="${esc(s.place)}" data-foto="${esc(`${s.place}, ${s.region}. Foto oleh ${s.photographer}`)}"${i ? '' : ' checked'}><span>${s.period[0].toUpperCase()}${s.period.slice(1)}</span></label>`).join('')}
    <p id="kredit">${esc(`${scenes[0].place}, ${scenes[0].region}. Foto oleh ${scenes[0].photographer}`)}</p>
  </fieldset>
</section>
`

const DAILY = [
  ['Satu kolom untuk semuanya', 'Ketik alamat, kata pencarian, atau nama tab. Saran dibuat di komputer Anda, tanpa mengirim ketikan ke mesin pencari.'],
  ['Riwayat yang bisa dicari', 'Cari halaman minggu lalu dari sepotong judulnya. Hapus satu baris, satu jam terakhir, atau semuanya.'],
  ['Penanda dan folder', 'Tekan bintang untuk menyimpan, atau seret tab ke bagian penanda. Penanda dan riwayat dari Chrome, Edge, atau Firefox bisa diimpor langsung.'],
  ['Tab yang patuh', 'Sematkan, geser, kelompokkan, atau buka lagi tab yang tidak sengaja ditutup. Tab sesi terakhir menunggu di halaman tab baru.'],
  ['Pintasan sesuai kebiasaan', 'Ganti pintasan papan ketik mana pun, dan tambahkan mesin pencari sendiri dengan kata kunci singkat.'],
  ['Mode baca', 'Tampilkan tulisannya saja, dengan huruf yang nyaman, tanpa menu dan iklan di sekelilingnya.'],
  ['Lebih sedikit iklan', 'Permintaan ke domain iklan dan pelacak dihentikan sebelum dimuat. Bisa dimatikan per situs.'],
  ['Jendela privat', 'Riwayat, cookie, dan cache dibuang setelah jendela privat terakhir ditutup.'],
  ['Kerja dan pribadi terpisah', 'Buat profil dengan akun, riwayat, dan penandanya sendiri. Profil yang tidak dibuka tidak memakai memori.']
]

const downloads = release
  ? `<ul class="berkas">${release.files.map((f) => `<li data-os="${f.os}"><div><b>${f.name}</b><span>${f.hint}</span></div><a class="tombol" href="${esc(f.url)}" aria-label="Unduh Lavora untuk ${f.name}">Unduh, ${mb(f.size)}</a></li>`).join('')}</ul>
  <p>Belum yakin Mac Anda yang mana? Buka menu Apple, pilih Tentang Mac Ini, lalu lihat baris Chip atau Prosesor.</p>`
  : `<div class="kosong"><p><b>Belum ada rilis yang diterbitkan.</b> Tautan untuk Mac dan Windows muncul di sini secara otomatis setelah rilis pertama.</p></div>`

const install = `<div class="pasang">
  <section data-os="mac"><h3>Di Mac</h3><ol>
    <li>Buka berkas .dmg, lalu seret Lavora ke folder Applications.</li>
    <li>Buka Lavora dari Applications.</li>
    ${macSigned ? '' : '<li>Mac akan menahan aplikasi ini karena versi beta belum disahkan Apple. Buka System Settings, pilih Privacy &amp; Security, gulir ke Security, lalu klik Open Anyway.</li>'}
  </ol>${macSigned ? '' : '<p>Lanjutkan hanya bila berkasnya Anda unduh dari halaman ini. Kode SHA-256 untuk mencocokkannya ada di <a href="rilis.html">Info rilis</a>.</p>'}</section>
  <section data-os="windows"><h3>Di Windows</h3><ol>
    <li>Buka berkas .exe yang terunduh. Pemasangan tidak butuh akun admin.</li>
    <li>Jika muncul layar biru SmartScreen, klik More info, lalu Run anyway. Peringatan ini muncul karena versi beta belum memakai sertifikat penerbit.</li>
    <li>Klik Finish untuk membuka Lavora. Bila WebView2 belum ada di komputer Anda, pemasang mengunduhnya dari Microsoft.</li>
  </ol></section>
</div>
<p>Setelah itu Lavora memperbarui dirinya sendiri, di Mac maupun Windows.</p>`

page({
  file: 'index.html', hero,
  title: 'Lavora, peramban web untuk Mac dan Windows',
  description: 'Peramban web yang rapi untuk Mac dan Windows, dengan semua tab dan penanda di sisi kiri.',
  body: `<section class="cari">
  <div><h2>Tab di kiri, judulnya terbaca</h2>
  <p>Di bilah kiri, dua puluh tab tetap punya nama, bukan sekadar ikon. Penanda dan foldernya ada di atasnya, kolom alamat di puncaknya. Geser tepinya bila perlu lebih lebar.</p></div>
  <img src="gambar/tab-baru.webp" width="1920" height="1200" loading="lazy" alt="Jendela Lavora. Bilah kiri memuat kolom alamat, penanda dengan folder, dan enam tab. Sisanya halaman tab baru dengan foto Labuan Bajo saat senja.">
</section>
<section class="cari">
  <div><h2>Punya tiga puluh tab? Ketik tiga huruf.</h2>
  <p>Pencarian tab menyisir tab yang terbuka, yang baru ditutup, penanda, dan riwayat sekaligus. Buka dengan Ctrl+Shift+A, atau Command+Shift+A di Mac.</p></div>
  <img src="gambar/cari-tab.webp" width="1920" height="1200" loading="lazy" alt="Jendela Lavora dengan pencarian tab di bilah kiri. Kata “ri” menemukan tab Kabar hari ini dan Jalur pendakian Rinjani.">
</section>
<section class="cari">
  <div><h2>Tab yang Anda tinggalkan ikut istirahat</h2>
  <p>Hanya beberapa tab terakhir yang tetap hidup. Sisanya tidur dan berhenti memakai memori, lalu kembali ke posisi semula saat dibuka. Ditulis dengan Rust, pemasang Windows-nya sekitar 11 MB.</p></div>
  <img src="gambar/kelompok.webp" width="1920" height="1200" loading="lazy" alt="Jendela Lavora dengan kelompok tab Bacaan dan Liburan di bilah kiri. Tab yang sedang tidur tampil lebih redup.">
</section>
<section class="cari">
  <div><h2>Dua halaman dalam satu jendela</h2>
  <p>Bandingkan dua situs, atau mencatat sambil membaca. Buka dengan Ctrl+Shift+E, atau Command+Shift+E di Mac, lalu atur lebarnya dari peta kecil di bilah kiri.</p></div>
  <img src="gambar/dua.webp" width="1920" height="1200" loading="lazy" alt="Jendela Lavora dengan dua halaman bersebelahan: artikel tentang kopi Gayo di kiri dan halaman tab baru di kanan.">
</section>
<section class="cari">
  <div><h2>Terminal, tepat di samping halaman</h2>
  <p>Shell yang sama dengan di Terminal Mac atau Windows Anda, di dalam tab. Perlu jendela terpisah? Buka sesi yang sama di Terminal bawaan, dan keduanya menampilkan hal yang sama.</p></div>
  <img src="gambar/terminal.webp" width="1920" height="1200" loading="lazy" alt="Jendela Lavora dengan terminal di kiri dan halaman artikel di kanan.">
</section>
<section class="harian">
  <h2>Untuk dipakai setiap hari</h2>
  <dl>${DAILY.map(([t, d]) => `<div><dt>${esc(t)}</dt><dd>${esc(d)}</dd></div>`).join('')}</dl>
</section>
<section class="unduh" id="unduh">
  <h2>Unduh dan pasang</h2>
  ${downloads}
  ${install}
</section>
<section class="belum">
  <h2>Yang belum ada di versi beta</h2>
  ${list(changelog[0].changes.find((c) => c.kind === 'Belum tersedia')?.items ?? [])}
</section>
<script src="beranda.js"></script>`
})

// Catatan perubahan

page({
  file: 'perubahan.html', title: 'Catatan perubahan Lavora', description: 'Apa yang baru di setiap versi Lavora.',
  body: `<article class="teks"><h1>Catatan perubahan</h1>
${changelog.map((r) => `<section id="v${esc(r.version)}"><h2>${esc(r.title)}</h2><p class="kapan">Versi ${esc(r.version)}, <time datetime="${r.date}">${day(r.date)}</time></p>
${r.changes.map((c) => `<h3>${esc(c.kind)}</h3>${list(c.items)}`).join('')}</section>`).join('\n')}</article>`
})

// Info rilis

const facts = [
  ['Versi', esc(version)],
  ['Saluran', 'Beta. Pengguna beta menerima versi beta berikutnya, lalu versi stabil.'],
  ['Tanggal', release ? day(release.date) : 'Belum diterbitkan'],
  ['Mac', 'macOS 13 Ventura atau lebih baru, chip Apple atau Intel'],
  ['Windows', 'Windows 10 atau 11, 64-bit'],
  ['Mesin halaman', 'WebKit di Mac, WebView2 (Chromium) di Windows'],
  ['Tanda tangan Mac', macSigned ? 'Ditandatangani dan disahkan Apple' : 'Belum disahkan Apple, jadi Mac menampilkan peringatan saat pertama dibuka'],
  ['Tanda tangan Windows', 'Belum ditandatangani, jadi SmartScreen bisa menampilkan peringatan']
]

page({
  file: 'rilis.html', title: 'Info rilis Lavora', description: 'Versi terbaru Lavora, syarat sistem, berkas unduhan, dan cara pembaruan bekerja.',
  body: `<article class="teks"><h1>Info rilis</h1>
<dl class="fakta">${facts.map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>
<h2>Berkas</h2>
${release ? `<p>Cocokkan kode SHA-256 dengan berkas yang Anda unduh. Di Mac jalankan <code>shasum -a 256 nama-berkas</code>, di Windows <code>Get-FileHash nama-berkas</code>.</p>
<ul class="berkas">${release.files.map((f) => `<li><div><b><a href="${esc(f.url)}">${esc(f.file)}</a></b><span>${f.name}, ${mb(f.size)}</span>${f.sha256 ? `<code>${esc(f.sha256)}</code>` : ''}</div></li>`).join('')}</ul>
<p><a href="${esc(release.url)}">Lihat rilis ini di GitHub</a></p>` : '<div class="kosong"><p>Daftar berkas dan kode SHA-256 muncul di sini setelah rilis pertama diterbitkan.</p></div>'}
<h2>Pembaruan</h2>
<p>Lavora memeriksa versi baru tidak lama setelah dibuka, lalu tiap empat jam. Versi baru diunduh di latar, tanda tangannya diperiksa, dan dipasang saat Lavora dimulai ulang atau ditutup.</p>
<p>Pemeriksaan bisa dimatikan di Pengaturan. Mesin halamannya diperbarui terpisah: WebKit bersama macOS, WebView2 oleh Microsoft. Jadi pasang juga pembaruan sistem Anda.</p>
</article>`
})

// Privasi

page({
  file: 'privasi.html', title: 'Privasi di Lavora', description: privacy.summary,
  body: `<article class="teks"><h1>Privasi</h1><p class="ringkas">${esc(privacy.summary)}</p>
${privacy.sections.map((s) => `<h2>${esc(s.title)}</h2>${list(s.items)}${s.note ? `<p>${esc(s.note)}</p>` : ''}`).join('\n')}
<h2>Situs ini</h2><p>Halaman yang sedang Anda baca tidak memakai cookie, analitik, atau skrip pihak ketiga.${repoUrl ? ' Situs ini disimpan di GitHub Pages, yang mencatat alamat IP pengunjung untuk keamanan.' : ''}</p>
<p class="kapan">Diperbarui ${day(privacy.updated)}</p></article>`
})

console.log(`Situs selesai: situs/ (${release ? `rilis ${release.version}` : 'belum ada rilis'})`)
