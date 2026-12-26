import { internalPage, isWeb } from '../shared/urls.ts'
import { applyTheme, caller, listen } from '../lib/jembatan.ts'
import type { PageBoot } from '../shared/types.ts'

type Run = (event: string, data?: unknown) => void
const runs: Run[] = []
export const call = caller('page')
/** refresh, tampil, fokus, sekitar, dan lompat; dikirim dari Rust. */
export const on = (run: Run): void => void runs.push(run)

listen((event, data) => {
  if (event === 'refresh') void call<PageBoot>('boot').then((b) => applyTheme(b.settings.theme, b.private))
  for (const run of runs) run(event, data)
})

/** Tautan diteruskan ke Rust, karena halaman internal tidak boleh berpindah sendiri. */
function follow(e: MouseEvent): void {
  const a = (e.target as Element).closest('a')
  if (!a || e.button > 1) return
  e.preventDefault()
  if (!isWeb(a.href) && !internalPage(a.href)) return
  if (e.button === 1 || e.metaKey || e.ctrlKey) void call('open', { url: a.href, background: true })
  else void call('go', a.href)
}
addEventListener('click', follow)
addEventListener('auxclick', follow)
