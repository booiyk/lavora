# Lavora

Peramban web yang rapi untuk Mac dan Windows, dengan kolom alamat, penanda, dan semua tab di sisi kiri.

Status: beta (0.10.0-beta.9). Ditulis dengan Rust memakai Tauri. Halaman web ditampilkan oleh WebKit di Mac dan WebView2 di Windows.

## Menjalankan dari kode

Butuh Node.js 22.18, Rust 1.90, dan [prasyarat Tauri](https://v2.tauri.app/start/prerequisites/) untuk sistem Anda.

```sh
npm install
npm start
```

| Perintah | Kegunaan |
| --- | --- |
| `npm test` | Uji unit |
| `npm run typecheck` | Pemeriksaan TypeScript |
| `npm run test:e2e` | Menjalankan Lavora sungguhan dan mengujinya (Linux; butuh Xvfb, openbox, xdotool, dbus) |
| `node --test tests/nyala.test.mjs` | Uji nyala singkat, juga di Mac dan Windows. Rakit dulu dengan `cargo build --manifest-path src-tauri/Cargo.toml --features uji` |
| `npm run dist` | Membuat .dmg (di Mac) atau pemasang .exe (di Windows) |
| `npm run site` | Membuat situs proyek di `situs/` |

## Menerbitkan pertama kali

1. Buat kunci pembaruan. Kunci ini menandatangani setiap versi, dan Lavora menolak pembaruan yang tanda tangannya tidak cocok.

   ```sh
   npx tauri signer generate -w ~/lavora-pembaruan.key
   ```

   Simpan salinan kunci dan sandinya di tempat aman, jangan di repositori. Bila hilang, Lavora yang sudah terpasang tidak bisa diperbarui lagi.
2. Buat repositori GitHub publik dan dorong kode ini ke cabang `main`. Repositori privat membuat unduhan dan pembaruan tidak bisa diakses pengguna.
3. Di Settings, Secrets and variables, Actions, isi:

   | Jenis | Nama | Isi |
   | --- | --- | --- |
   | Variable | `LAVORA_PUBKEY` | Isi `lavora-pembaruan.key.pub` |
   | Secret | `TAURI_SIGNING_PRIVATE_KEY` | Isi `lavora-pembaruan.key` |
   | Secret | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Sandi kunci |

4. Di Settings, Pages, pilih GitHub Actions sebagai sumber. Di Settings, Environments, github-pages, izinkan tag `v*`.
5. Dorong tag yang sama dengan nomor versi:

   ```sh
   git tag v0.10.0-beta.9
   git push origin v0.10.0-beta.9
   ```

GitHub Actions lalu menguji di tiga sistem, mengemas untuk Mac dan Windows, membuat rilis, dan memperbarui tautan unduhan di situs.

Untuk versi berikutnya: ubah versi di `package.json` dan `src-tauri/Cargo.toml`, tambahkan entri di `content/changelog.json`, lalu dorong tag baru. Rilis harus tetap yang bertanda "latest" di GitHub, karena dari situlah pembaruan dibaca.

## Sertifikat Apple dan Windows

Tanpa sertifikat, Lavora tetap bisa dipasang, tetapi Mac dan Windows menampilkan peringatan saat pertama dibuka. Untuk Mac, isi rahasia `APPLE_CERTIFICATE` (.p12 dalam base64), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (sandi khusus aplikasi), dan `APPLE_TEAM_ID`. Penandatanganan Windows belum diatur.

## Isi repositori

- `src-tauri/src` inti Rust: jendela, tab, basis data, unduhan, pembaruan; `native/` memuat kode khusus tiap sistem
- `ui/sisi` bilah kiri, `ui/pages` halaman `lavora://`, `ui/shared` dan `ui/lib` bagian bersama
- `content` catatan perubahan, kebijakan privasi, dan daftar domain yang diblokir (`pelacak.txt`)
- `site` gaya dan gambar situs proyek
- `tests` uji yang menjalankan aplikasinya
- `docs/rancangan.md` alasan di balik keputusan utama

Kode memakai lisensi MIT. Layar terminal memakai [xterm.js](https://xtermjs.org) (MIT). Ikon antarmuka berasal dari [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (MIT, Microsoft) dan disalin ke `ui/lib/ikon-data.ts` oleh `scripts/ikon-ui.mjs`. Foto memakai Lisensi Unsplash; sumbernya tercatat di `ui/shared/scenes.ts`.
