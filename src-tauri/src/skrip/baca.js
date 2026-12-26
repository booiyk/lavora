// Mode baca: disisipkan hanya saat diminta. Tulisan utama disusun ulang di atas halaman aslinya,
// elemen demi elemen, jadi tidak ada HTML atau skrip dari situs yang ikut terbawa.
((dark) => {
  const id = 'lavora-baca'
  const old = document.getElementById(id)
  if (old) { old.remove(); document.documentElement.style.removeProperty('overflow'); return 'tutup' }

  const junk = /(^|[-_ ])(comments?|komentar|related|terkait|share|berbagi|social|promo|advert\w*|iklan|ads?|newsletter|sidebar|baca-?juga|recommend\w*|breadcrumbs?|cookie\w*|popup|modal|toolbar|nav\w*|footer)([-_ ]|$)/i
  const skip = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'NAV', 'ASIDE', 'FORM', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA', 'IFRAME', 'OBJECT', 'EMBED', 'CANVAS', 'DIALOG', 'FOOTER', 'svg', 'VIDEO', 'AUDIO'])
  const bad = (el) => skip.has(el.tagName) || el.hidden || el.getAttribute('aria-hidden') === 'true' || junk.test(el.id) || junk.test(typeof el.className === 'string' ? el.className : '') || getComputedStyle(el).display === 'none'
  const words = (el) => (el.textContent ?? '').trim()

  // Wadah yang paralelnya paling banyak menang; judul halaman dan tautan tidak dihitung.
  const score = new Map()
  for (const p of document.querySelectorAll('p, pre, blockquote, li, div > br')) {
    const el = p.tagName === 'BR' ? p.parentElement : p
    const text = words(el)
    if (text.length < 50) continue
    const linked = [...el.querySelectorAll('a')].reduce((n, a) => n + words(a).length, 0) / text.length
    if (linked > 0.5) continue
    const worth = Math.min(text.length, 1200) * (1 - linked) * (el.tagName === 'LI' ? 0.4 : 1)
    let up = p.tagName === 'BR' ? el : el.parentElement
    for (const share of [1, 0.55, 0.25]) {
      if (!up || up === document.documentElement) break
      if (junk.test(up.id) || junk.test(typeof up.className === 'string' ? up.className : '')) break
      score.set(up, (score.get(up) ?? 0) + worth * share)
      up = up.parentElement
    }
  }
  for (const [el, n] of score) if (el.matches('article, main, [role=main], [itemprop=articleBody]')) score.set(el, n * 1.25)
  const best = [...score].sort((a, b) => b[1] - a[1])[0]
  if (!best || best[1] < 300) return 'kosong'

  const block = new Set(['P', 'H2', 'H3', 'H4', 'UL', 'OL', 'LI', 'BLOCKQUOTE', 'PRE', 'FIGURE', 'FIGCAPTION', 'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD', 'HR', 'DL', 'DT', 'DD'])
  const inline = new Set(['A', 'EM', 'STRONG', 'B', 'I', 'CODE', 'SUB', 'SUP', 'MARK', 'S', 'U', 'BR', 'KBD', 'Q', 'SMALL'])
  const web = (url) => { try { const u = new URL(url, location.href); return /^https?:$/.test(u.protocol) ? u.href : null } catch { return null } }
  const seen = new Set()
  function copy(from, to, depth) {
    for (const n of from.childNodes) {
      if (n.nodeType === 3) { if (n.data.trim() || to.lastChild?.nodeType === 1) to.append(n.data) ; continue }
      if (n.nodeType !== 1 || depth > 40 || bad(n)) continue
      if (n.tagName === 'IMG') {
        const src = web(n.currentSrc || n.dataset.src || n.src)
        if (!src || seen.has(src) || (n.naturalWidth && n.naturalWidth < 160)) continue
        seen.add(src)
        const img = document.createElement('img')
        img.src = src
        img.alt = n.alt
        to.append(img)
      } else if (n.tagName === 'H1') {
        // Judulnya sudah tampil di atas.
        if (words(n) !== title) { const h = document.createElement('h2'); copy(n, h, depth + 1); to.append(h) }
      } else if (block.has(n.tagName) || inline.has(n.tagName)) {
        const el = document.createElement(n.tagName)
        const href = n.tagName === 'A' && web(n.getAttribute('href'))
        if (href) el.href = href
        copy(n, el, depth + 1)
        if (el.childNodes.length || /^(BR|HR)$/.test(el.tagName)) to.append(el)
      } else if (getComputedStyle(n).display.startsWith('inline')) copy(n, to, depth + 1)
      else {
        const p = document.createElement('div')
        copy(n, p, depth + 1)
        if (words(p) || p.querySelector('img')) to.append(p)
      }
    }
  }

  const meta = (...names) => names.map((n) => document.querySelector(`meta[property="${n}"], meta[name="${n}"]`)?.content?.trim()).find(Boolean)
  const heading = [...document.querySelectorAll('h1')].map(words).find((t) => t && t.length < 300)
  const title = heading || meta('og:title') || document.title
  const body = document.createElement('div')
  copy(best[0], body, 0)
  const count = words(body).split(/\s+/).length

  const host = document.createElement('div')
  host.id = id
  host.style.cssText = `all: initial; position: fixed; inset: 0; z-index: 2147483647; overflow-y: auto; overscroll-behavior: contain; color-scheme: ${dark ? 'dark' : 'light'}; background: ${dark ? '#172024' : '#fbfcfc'}`
  const root = host.attachShadow({ mode: 'closed' })
  const css = `
    article { max-width: 680px; margin: 0 auto; padding: 72px 32px 120px; color: ${dark ? '#dfe7e9' : '#1c282c'}; font: 18.5px/1.72 ui-serif, Charter, 'Iowan Old Style', Cambria, Georgia, serif; overflow-wrap: break-word }
    h1 { margin: 0 0 12px; font-size: 38px; line-height: 1.16; letter-spacing: -.018em; font-weight: 650; text-wrap: balance }
    .asal { margin: 0 0 40px; color: ${dark ? '#9fb0b5' : '#55666c'}; font: 14px/1.5 system-ui, sans-serif }
    h2, h3, h4 { margin: 1.7em 0 .5em; line-height: 1.28; font-weight: 650 }
    h2 { font-size: 25px } h3 { font-size: 21px } h4 { font-size: 18.5px }
    p, ul, ol, pre, blockquote, figure, table { margin: 0 0 1.15em }
    a { color: ${dark ? '#6fd0c5' : '#0a6e6a'}; text-underline-offset: 3px; text-decoration-thickness: 1px }
    img { display: block; max-width: 100%; height: auto; margin: 1.4em auto; border-radius: 10px }
    figcaption { margin-top: -.6em; text-align: center; color: ${dark ? '#9fb0b5' : '#55666c'}; font: 13.5px/1.5 system-ui, sans-serif }
    blockquote { padding-left: 22px; border-left: 3px solid ${dark ? '#3c4f55' : '#c9d5d8'}; font-style: italic }
    pre { padding: 16px 18px; overflow-x: auto; border-radius: 10px; background: ${dark ? '#202c31' : '#eef2f3'} }
    code, kbd, pre { font: 15px/1.6 ui-monospace, Consolas, monospace }
    table { display: block; overflow-x: auto; border-collapse: collapse; font-size: 16px } th, td { padding: 7px 12px; border-bottom: 1px solid ${dark ? '#33444a' : '#dbe3e5'}; text-align: left }
    li { margin-bottom: .4em } hr { margin: 2em 0; border: 0; border-top: 1px solid ${dark ? '#33444a' : '#dbe3e5'} }
    button { position: fixed; top: 18px; right: 22px; height: 34px; padding: 0 14px; border: 0; border-radius: 11px; background: ${dark ? '#2b3a40' : '#e6ecee'}; color: ${dark ? '#dfe7e9' : '#1c282c'}; font: 600 13px system-ui, sans-serif; cursor: default }
    button:hover { background: ${dark ? '#36474e' : '#d9e2e4'} } :focus-visible { outline: 2px solid ${dark ? '#6fd0c5' : '#0a6e6a'}; outline-offset: 2px }`
  // Lembar gaya buatan skrip tidak dihalangi kebijakan keamanan situs; Safari lama belum mengenalnya.
  try { const sheet = new CSSStyleSheet(); sheet.replaceSync(css); root.adoptedStyleSheets = [sheet] } catch { const s = document.createElement('style'); s.textContent = css; root.append(s) }
  const el = (tag, text, cls) => { const e = document.createElement(tag); e.textContent = text; if (cls) e.className = cls; return e }
  const article = document.createElement('article')
  const by = meta('author', 'article:author')
  article.append(el('h1', title), el('p', [by && !/^https?:/.test(by) ? by : '', location.hostname.replace(/^www\./, ''), `${Math.max(1, Math.round(count / 200))} menit baca`].filter(Boolean).join(', '), 'asal'), body)
  const close = () => { host.remove(); document.documentElement.style.removeProperty('overflow'); removeEventListener('keydown', key, true) }
  const key = (e) => { if (e.key === 'Escape' && host.isConnected) { e.preventDefault(); e.stopImmediatePropagation(); close() } }
  const button = el('button', 'Tutup mode baca')
  button.addEventListener('click', close)
  addEventListener('keydown', key, true)
  root.append(button, article)
  document.documentElement.append(host)
  document.documentElement.style.overflow = 'hidden'
  button.focus({ focusVisible: false, preventScroll: true })
  return 'buka'
})
