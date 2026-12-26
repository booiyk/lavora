// Alur pembaruan sungguhan terhadap server lokal: periksa, unduh, periksa tanda tangan, siap dipasang.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { after, before, test } from 'node:test'
import { Lavora, site, until } from './bantu.mjs'

const dir = mkdtempSync(join(tmpdir(), 'lavora-kunci-'))
const cli = fileURLToPath(new URL('../node_modules/@tauri-apps/cli/tauri.js', import.meta.url))
const signer = (...args) => execFileSync(process.execPath, [cli, 'signer', ...args], { stdio: 'pipe', env: { ...process.env, CI: 'true' } })
const bytes = randomBytes(300_000)
const sign = (name, version) => {
  writeFileSync(join(dir, name), bytes)
  signer('sign', '-f', join(dir, 'kunci'), '-p', '', '--app-version', version, join(dir, name))
  return readFileSync(join(dir, name + '.sig'), 'utf8')
}
let signature
before(() => {
  signer('generate', '-w', join(dir, 'kunci'), '-p', '', '--force')
  signature = sign('paket', '9.0.0-beta.1')
})
after(() => rmSync(dir, { recursive: true, force: true }))

async function run({ version = '9.0.0-beta.1', served = bytes, sig = signature }, check) {
  const server = await site({
    '/latest.json': (_q, res) => {
      const update = { url: server.url + '/paket', signature: sig }
      res.writeHead(200, { 'content-type': 'application/json' })
      const systems = ['linux', 'darwin', 'windows'].flatMap((s) => [s + '-x86_64', s + '-aarch64'])
      res.end(JSON.stringify({ version, platforms: Object.fromEntries(systems.map((s) => [s, update])) }))
    },
    '/paket': (_q, res) => { res.writeHead(200, { 'content-length': served.length }); res.end(served) }
  })
  const l = await Lavora.start({ env: { LAVORA_UPDATE_URL: server.url + '/latest.json', LAVORA_UPDATE_KEY: readFileSync(join(dir, 'kunci.pub'), 'utf8') } })
  try {
    await check(async (status) => until(status, async () => { const u = (await l.state()).update; return u.status === status && u }), l)
  } catch (e) { e.message += '\n' + l.log; throw e } finally { await l.stop(); server.close() }
}

test('pembaruan', { concurrency: Number(process.env.UJI_SERENTAK ?? 4) }, async (t) => {
  await Promise.all([
    t.test('versi baru diunduh, diperiksa, lalu siap dipasang', () => run({}, async (is, l) => {
      assert.equal((await is('ready')).version, '9.0.0-beta.1')
      await until('tombol di bilah sisi', () => l.shell('document.querySelector(".pasang:not([hidden])")?.textContent === "Mulai ulang ke versi 9.0.0-beta.1"'))
      await l.command('tentang')
      await until('kabar di halaman Tentang', async () => /siap dipasang/.test(await l.page('tentang', 'document.querySelector("[data-pembaruan]")?.textContent')))
    })),
    t.test('berkas yang diubah di jalan ditolak', () => run({ served: Buffer.concat([bytes.subarray(0, -1), Buffer.from([bytes.at(-1) ^ 1])]) }, async (is) => {
      assert.match((await is('error')).message, /tidak lolos pemeriksaan keaslian/)
    })),
    t.test('rilis lama yang menyamar sebagai versi baru ditolak', () => run({ version: '9.5.0' }, async (is) => {
      assert.match((await is('error')).message, /tidak lolos pemeriksaan keaslian/)
    })),
    t.test('versi yang sama tidak dianggap baru', () => run({ version: JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version }, async (is) => {
      await until('selesai memeriksa', async () => (await is('idle')).checkedAt)
    }))
  ])
})
