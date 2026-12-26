// Buat src-tauri/icons dari ikon vektor. Jalankan ulang hanya bila ui/assets/ikon.svg berubah.
import { execFileSync } from 'node:child_process'
import { rmSync } from 'node:fs'

execFileSync('npx', ['tauri', 'icon', 'ui/assets/ikon.svg', '-o', 'src-tauri/icons'], { stdio: 'inherit', shell: process.platform === 'win32' })
for (const phone of ['android', 'ios']) rmSync(`src-tauri/icons/${phone}`, { recursive: true, force: true })
