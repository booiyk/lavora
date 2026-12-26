# Rancangan Lavora

## Tujuan

Peramban harian yang tenang: satu bilah di kiri untuk alamat, penanda, dan semua tab, lalu halaman web yang mengisi sisanya. Bukan tujuan versi ini: ekstensi dan sinkronisasi.

## Mengapa Rust dan Tauri

Versi 0.9 memakai Electron. Versi 0.10 memakai Tauri karena inti aplikasinya diminta memakai Rust.

| | Electron (0.9) | Tauri (0.10) |
| --- | --- | --- |
| Pemasang Windows | 129 MB | sekitar 12 MB |
| Mesin web | Chromium sendiri, sama di kedua sistem | WebKit di Mac, WebView2 di Windows |
| Perbaikan keamanan mesin | Harus merilis Lavora baru | Ikut pembaruan sistem |
| Kendali atas mesin | Penuh | Terbatas pada yang dibuka WebKit dan WebView2 |

Akibatnya situs bisa tampil sedikit berbeda di Mac dan Windows, dan beberapa fitur 0.9 hilang. Daftarnya ada di `content/changelog.json`.

## Susunan jendela

- Bilah kiri dan halaman adalah webview terpisah yang tidak pernah bertumpuk, jadi tidak perlu lapisan transparan. Saran dan panel terbuka di dalam bilah.
- Setiap tab adalah webview sendiri, dibuat baru saat tab pertama kali dibuka.
- Seluruh keadaan dipegang satu struktur (`inti.rs`) di utas utama. Kejadian dari mesin web masuk lewat antrean.
- Pesan gagal muat digambar oleh bilah, yang melebar memenuhi jendela.
- Kegagalan memuat dibaca langsung dari mesin webnya, karena Tauri tidak meneruskannya. Bila sebabnya tidak jelas, Lavora memeriksanya sendiri (`web::diagnose`).
- Alamat yang diminta langsung tampil di bilah, tetapi yang masih terlihat diingat (`Shown`). Bila permintaannya dihentikan atau ternyata unduhan, alamat dan judul lama kembali.
- Alamat yang diklik di aplikasi lain datang sebelum Lavora siap di macOS 15, dan sesudahnya di macOS 26. Karena itu antrean pekerjaan di `inti.rs` sudah menerima sebelum `start`, dan `start` mendahulukan pembukaan jendela.
- Dialog `alert`, `confirm`, `prompt`, dan masuk HTTP di Mac disediakan sendiri (`native/macos_dialog.rs`), karena wry tidak menyediakannya.

## Dua halaman

Dua webview yang sudah ada ditaruh bersebelahan (`belah.rs`); tidak ada webview tambahan untuk pembatasnya. Pengaturnya adalah peta kecil di bilah kiri. Di jendela yang sempit hanya halaman aktif yang tampil. Kedua halaman dianggap sedang dilihat, jadi tidak ditidurkan.

Tab yang dipindahkan ke jendela lain membawa webview-nya (`Webview::reparent`). Kejadian dari webview itu tetap membawa nomor jendela lamanya, jadi `Inti::home` mencari jendela yang sebenarnya.

## Alat halaman

Mode baca dan video mengambang adalah skrip di `src-tauri/src/skrip/` yang disisipkan hanya saat diminta, jadi tidak membebani halaman lain. Mode baca menyusun ulang tulisan elemen demi elemen, tanpa memakai HTML dari situs. Tangkapan layar memakai kemampuan mesin web masing-masing.

## Terminal

Shell-nya hidup di Rust (`src-tauri/src/terminal`), bukan di halamannya. Tiap terminal adalah satu tab, tetapi semua terminal di sebuah jendela memakai satu webview. Saat tidak dilihat, halaman itu menitipkan potret layarnya ke Rust lalu berhenti membaca; keluaran berikutnya ditampung paling banyak 1 MB. Dengan begitu terminal di latar hampir tidak memakan memori.

"Buka juga di Terminal" membuka Terminal bawaan yang menjalankan `lavora --sambung`. Proses kecil itu meneruskan ketikan dan keluaran lewat soket Unix, atau TCP lokal di Windows. Pintunya baru dibuat saat pertama diperlukan, dan tiap sambungan harus menunjukkan kunci acak dari folder yang hanya bisa dibaca pemilik akun. Selama tersambung, ukuran layar mengikuti jendela luar, karena hanya halaman Lavora yang bisa menyesuaikan diri. Terminal yang dibuka pengguna sendiri tidak bisa diambil alih; sistem operasi tidak menyediakan caranya.

Folder tiap shell diingat bersama tabnya, sehingga terminal yang dibuka lagi mulai di tempat yang sama. Mac dan Linux bisa ditanya langsung proses itu sedang di folder mana. Windows tidak bisa, jadi prompt cmd, PowerShell, Git Bash, dan bash di WSL diminta menyebutkannya dengan kode OSC 9;9 yang juga dipakai Windows Terminal. Folder jaringan (`\\server\...`) yang disebutkan lewat kode itu diabaikan, karena memeriksanya saja sudah mengirim nama akun ke komputer lain.

Perintah `terminal` punya izin tersendiri yang hanya diberikan kepada `dalam-*-terminal`. Situs maupun halaman Lavora lain ditolak. Saat terminal diketiki, Ctrl+huruf menjadi milik shell; yang ditangkap hanya kombinasi yang lazim di aplikasi terminal, seperti Ctrl+Shift+T dan Ctrl+Shift+W.

## Profil

Tiap profil adalah proses Lavora sendiri dengan pengenal aplikasi sendiri (`--profil=p2`). Folder data, cookie, dan pencegah peluncuran gandanya ikut terpisah tanpa kode khusus, dan profil yang tertutup tidak memakai memori. Di Mac, WebKit menyimpan data per aplikasi, jadi profil memakai penyimpanan bernomor yang baru ada sejak macOS 14.

## Geser dan cubit

WebKit di Mac mengenali geseran dua jari sendiri. Di Windows geseran bawaan WebView2 dimatikan dan diganti skrip di halaman (`SWIPE` di `web.rs`), karena yang bawaan tidak mengenal riwayat dari sebelum tabnya tidur. Skrip yang sama dipakai di Mac untuk tab yang baru bangun. Satu gerakan berakhir setelah 200 milidetik tanpa peristiwa roda, dan jeda karena halamannya sibuk tidak dihitung. Tanpa aturan itu satu luncuran panjang mundur beberapa halaman di situs yang lambat.

## Unduhan yang masih berjalan

Unduhan milik webview yang memulainya, dan ikut terputus bila webview itu ditutup. Webview milik tab yang ditutup atau ditidurkan karena itu disimpan tersembunyi sampai unduhannya selesai, dan pindah ke jendela lain bila jendelanya ditutup (`hemat.rs`). Lavora baru bertanya bila unduhannya memang akan berhenti: saat keluar, saat memasang versi baru, dan saat jendela terakhir ditutup di Windows.

## Sertifikat buatan sendiri

Router dan NAS biasanya memakai sertifikat yang tidak dijamin siapa pun. Lavora menawarkan "Tetap buka" hanya untuk alamat di jaringan sendiri: angka, nama tanpa titik, dan akhiran seperti `.local`. Izinnya berlaku untuk sertifikat yang persis dilihat saat itu, sampai Lavora ditutup (`sertifikat.rs`). Situs umum tidak pernah dikecualikan, karena di sanalah sertifikat palsu dipakai untuk mencuri kata sandi.

## Hemat memori

Memori dipakai oleh tab yang hidup, jadi yang dibatasi adalah jumlahnya (`hemat.rs`).

- Bawaannya paling banyak empat tab situs hidup. Tab ke-5 dan seterusnya tidur setelah 30 detik ditinggalkan, mulai dari yang paling lama tidak dilihat. Tab lain tidur setelah lima menit. Mode "Sehemat mungkin", dan komputer yang memorinya hampir habis, memakai batas dua tab dan satu menit.
- Sebelum tidur, halaman ditanya apakah ia bersuara, memakai kamera atau mikrofon, atau berisi ketikan yang belum dikirim. Bila ya, ia dibiarkan hidup, walau batasnya terlewati.
- Situs yang diizinkan menampilkan notifikasi hanya bisa mengirimnya selama halamannya hidup. Karena itu satu tabnya, yang terakhir dilihat, tidak ditidurkan. Tab lain dari situs yang sama tetap tidur.
- Tidur berarti webview-nya ditutup. Posisi gulir, `sessionStorage`, dan daftar maju-mundur diingat di memori Lavora dan dikembalikan saat bangun. Isi halaman yang hanya hidup di JavaScript akan dimuat ulang.
- Tab privat hanya ditangguhkan, karena menutup webview terakhirnya akan mengeluarkan pengguna dari semua situs.
- Di Windows, tab yang tidak terlihat juga diminta melepas cache-nya dan ditangguhkan setelah satu menit.
- Permintaan iklan dan pelacak dihentikan sebelum dimuat. Daftarnya sengaja pendek dan hanya berisi domain yang tidak melayani hal lain, supaya situs tidak rusak.

## Keamanan dan privasi

- Hanya bilah dan halaman `lavora://` yang boleh memanggil Rust; diatur di `capabilities/` dan diperiksa lagi dari nama webview. Situs mendapat 403 dari `lavora:`.
- Klik tengah membuka tab lewat skema acak per webview, supaya situs tidak bisa membanjiri tab.
- Aplikasi luar (`mailto:` dan sejenisnya) selalu ditanyakan. Berkas yang bisa dijalankan meminta konfirmasi sebelum dibuka.
- Tidak ada telemetri dari Lavora. SmartScreen aktif di Windows karena melindungi dari penipuan, tetapi ia mengirim alamat ke Microsoft. Karena itu hal ini disebutkan di layar pertama dan bisa dimatikan.

## Kata sandi dan izin di Mac

WebView2 menyimpan kata sandi dan izin situs sendiri. WebKit tidak, jadi Lavora yang mengerjakannya (`sandi.rs` dan `tanya.rs`). Logikanya sama di Linux, sehingga bisa diuji tanpa Mac (`tests/sandi.test.mjs`). Bagian khusus Mac ada di `native/macos_sandi.rs`.

- Pertanyaannya tampil di bilah kiri, bukan di atas halaman, jadi situs tidak bisa menirunya atau menutupinya. Satu pertanyaan tampil dalam satu waktu, hanya selama tabnya dilihat.
- Skrip pengisi (`skrip/sandi.js`) berjalan di dunia skrip terpisah, hanya di halaman utama. Halaman tidak bisa memanggilnya. Kata sandi baru dikirim ke sana setelah pengguna memilih akunnya, dan alamat situsnya diambil dari WebKit, bukan dari pesan skrip.
- Tiap kata sandi dienkripsi dengan AES-256-GCM dan terikat pada situs serta nama penggunanya. Hanya satu kunci yang disimpan di Keychain, supaya macOS tidak bertanya untuk tiap situs. Selama aplikasinya belum ditandatangani dengan sertifikat Apple, macOS bisa bertanya lagi setelah pembaruan.

## Notifikasi situs di Mac

WebView2 menampilkan notifikasi sendiri. WebKit tidak, jadi `notifikasi.js` menggantikan `Notification` di halaman utama dan meneruskan isinya ke Rust (`notifikasi.rs`), lalu macOS yang menampilkannya (`native/macos_kabar.rs`).

- Pesan dari halaman tidak dipercaya. Asalnya disebutkan oleh WebKit, dan izinnya diperiksa lagi di Rust untuk tiap notifikasi.
- `Notification.permission` dibaca situs tanpa menunggu, jadi jawabannya harus sudah ada sebelum skrip situs berjalan. Situs hanya bisa membaca jawaban untuk dirinya sendiri.
- macOS menanyakan izinnya hanya untuk paket `.app` yang bertanda tangan. Tanda tangan sendiri (`signingIdentity: "-"`) sudah cukup. Yang sudah dicoba: dari folder Aplikasi macOS bertanya, dari `/tmp` permintaannya ditolak tanpa bertanya.
- Tidak ada layanan pendorong. Notifikasi hanya datang selama situsnya terbuka di sebuah tab.
- Jendela privat tidak pernah menampilkan notifikasi, karena isinya tertinggal di Pusat Notifikasi.
- Semua profil memakai satu nama aplikasi di macOS. Kunci tiap notifikasi memuat profilnya, sehingga klik diteruskan ke Lavora milik profil itu.

## Jeda unduhan di Mac

WebKit tidak punya jeda. Lavora membatalkan unduhannya sambil meminta data lanjutan, lalu memulai unduhan baru dari data itu (`native/macos_unduhan.rs`). Tombol Jeda hanya tampil bila server melayani potongan berkas dan memberi tanda versi. Unduhan lanjutan tidak lagi membawa alamat asalnya, sedangkan delegasi wry menganggap alamat itu selalu ada, jadi unduhan ini memakai delegasi Lavora sendiri.

## Pembaruan

Lavora membaca `latest.json` dari rilis GitHub terbaru. Berkas harus ditandatangani dengan kunci Lavora, dan nomor versi di dalam tanda tangan harus sama dengan yang diumumkan. Rilis lama tidak bisa disamarkan sebagai versi baru.

## Tampilan

Warna diambil dari Kawah Ijen: kabut, basal, danau kawah, dan belerang. Foto di halaman tab baru berlanjut sampai ke belakang bilah kiri, dan berganti menurut pagi, siang, sore, dan malam. Selebihnya sengaja dibuat sepi.

Di halaman lain, foto itu tetap hadir di bilah kiri. Versi kaburnya dibuat sebelumnya oleh `scripts/foto.mjs` dan hanya menyumbang rona (`background-blend-mode: color`), sedangkan terang-gelapnya dari tema, jadi kontras teks terjaga di atas foto apa pun. Bagian yang jelas hanya tampak di ruang kosong di bawah tab dan menyingkir begitu tab memenuhi bilah. Jendela privat tidak memakai foto.

Baris tab setinggi 30 piksel dan penanda 27 piksel, supaya sekitar dua puluh tab tetap bernama dan terlihat di layar laptop. Ikon antarmuka memakai Fluent UI System Icons, yang digambar khusus untuk ukuran 16 dan 20 piksel; bentuk terisinya hanya untuk yang sedang aktif.

Alas tab aktif adalah satu elemen (`.pil-tab`) yang meluncur antar-tab. Pendarnya dibuat dari ikon situs itu sendiri.
