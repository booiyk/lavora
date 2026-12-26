// Dipasang di tiap situs, tetapi di dunia skrip terpisah: halamannya tidak bisa melihat atau memanggil apa pun di sini.
// Kata sandi baru dikirim ke sini setelah pengguna memilih akunnya.
(() => {
  const post = (m) => window.webkit.messageHandlers.lavoraSandi.postMessage(JSON.stringify(m))
  const TEXT = ['text', 'email', 'tel', '']
  const origin = location.origin
  const seen = new WeakSet() // pernah berupa kolom kata sandi, walau sekarang sedang ditampilkan
  const typed = new WeakSet() // diketik pengguna atau diisi Lavora
  let target = null, lastName = null, lastSecret = null, sent = '', armed = null

  const visible = (el) => el.isConnected && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden'
  const isInput = (el) => el instanceof HTMLInputElement
  const isSecret = (el) => isInput(el) && (el.type === 'password' || seen.has(el))
  const isText = (el) => isInput(el) && !seen.has(el) && TEXT.includes(el.getAttribute('type')?.toLowerCase() ?? '')
  const hint = (el, word) => (el.autocomplete || el.getAttribute('autocomplete') || '').split(/\s+/).includes(word)
  const near = (el) => [...(el.form ? el.form.elements : el.getRootNode().querySelectorAll('input'))].filter(isInput)
  const secretsNear = (el) => near(el).filter(isSecret)

  function nameFor(secret) {
    const all = near(secret).filter(isText)
    return all.find((x) => hint(x, 'username')) ?? all.filter((x) => visible(x) && x.compareDocumentPosition(secret) & 4).at(-1) ?? null
  }
  /** Kolom masuk: kata sandi, atau nama yang ditemani kata sandi atau ditandai situsnya sendiri. */
  function isLogin(el) {
    if (isSecret(el)) return !hint(el, 'new-password') && !hint(el, 'one-time-code')
    if (!isText(el)) return false
    if (hint(el, 'username')) return true
    const secret = secretsNear(el).find(visible)
    return !!secret && !hint(secret, 'new-password') && nameFor(secret) === el
  }
  /** Saat mendaftar atau mengganti kata sandi, yang disimpan adalah yang baru. */
  function secretOf(el) {
    const all = secretsNear(el).filter((x) => x.value)
    const fresh = all.find((x) => hint(x, 'new-password'))
    return (fresh ?? (all.length === 2 || all.length === 3 ? all[1] : all[0]))?.value ?? ''
  }

  function snapshot() {
    const el = lastSecret?.deref()
    if (!el || !typed.has(el)) return null
    const password = secretOf(el)
    return password ? { k: 'kirim', user: nameFor(el)?.value.trim() ?? '', password } : null
  }
  function send(m) {
    const key = JSON.stringify(m)
    if (!m || key === sent) return
    sent = key
    armed = null
    post(m)
  }
  /** Banyak situs tidak mengirim formulir sungguhan. Dianggap terkirim bila kolomnya lalu hilang atau halamannya pergi. */
  function arm() {
    const name = lastName?.deref()
    if (name?.value && !secretsNear(name).some(visible)) post({ k: 'nama', user: name.value.trim() })
    const m = snapshot()
    if (!m) return
    const mine = armed = { m, el: lastSecret, left: 24 }
    const look = () => {
      if (armed !== mine) return
      const el = mine.el.deref()
      if (!el || !visible(el)) return send(mine.m)
      if (--mine.left) setTimeout(look, 500)
      else armed = null
    }
    setTimeout(look, 500)
  }

  addEventListener('input', (e) => {
    const el = e.composedPath()[0]
    if (!e.isTrusted || !isInput(el)) return
    close()
    if (el.type === 'password') seen.add(el)
    if (isSecret(el)) { typed.add(el); lastSecret = new WeakRef(el) }
    else if (isText(el) && (el.type === 'email' || hint(el, 'username'))) lastName = new WeakRef(el)
  }, true)
  addEventListener('submit', (e) => {
    const m = snapshot()
    if (m && lastSecret.deref()?.form === e.composedPath()[0]) send(m)
    else arm()
  }, true)
  addEventListener('click', (e) => {
    if (!e.isTrusted) return
    const path = e.composedPath()
    if (isInput(path[0]) && isLogin(path[0])) offer(path[0])
    if (path.some((x) => x instanceof Element && x.matches('button,[role=button],input[type=submit],input[type=button],input[type=image],a'))) arm()
  }, true)
  addEventListener('pagehide', () => { if (armed) send(armed.m) })

  // Daftar akun di bawah kolomnya

  let box = null, rows = [], chosen = -1
  function close() {
    box?.remove()
    box = null
    rows = []
    chosen = -1
  }
  function offer(el) {
    if (el.type === 'password') seen.add(el)
    if (box && target === el) return
    target = el
    post({ k: 'kolom' })
  }
  addEventListener('focusin', (e) => {
    const el = e.composedPath()[0]
    if (isInput(el) && isLogin(el)) offer(el)
    else close()
  }, true)
  addEventListener('focusout', close, true)
  addEventListener('scroll', close, true)
  addEventListener('resize', close)

  const css = (el, style) => { el.style.cssText = 'all:initial;box-sizing:border-box;' + style; return el }
  function mark(i) {
    chosen = i
    const dark = matchMedia('(prefers-color-scheme: dark)').matches
    rows.forEach((r, n) => { r.style.background = n === i ? (dark ? '#2d3c42' : '#e3eeee') : 'transparent'; r.setAttribute('aria-selected', String(n === i)) })
  }
  function pick(user) {
    const alone = isSecret(target) || secretsNear(target).some(visible)
    close()
    if (alone) return post({ k: 'pilih', user })
    // Langkah pertama dari situs yang menanyakan kata sandi di halaman berikutnya.
    put(target, user)
    post({ k: 'nama', user })
  }
  addEventListener('keydown', (e) => {
    if (!e.isTrusted) return
    if (box && ['ArrowDown', 'ArrowUp', 'Escape'].includes(e.key) || (box && e.key === 'Enter' && chosen >= 0)) {
      e.preventDefault()
      e.stopImmediatePropagation()
      if (e.key === 'Escape') close()
      else if (e.key === 'Enter') pick(rows[chosen].dataset.nama)
      else mark((chosen + (e.key === 'ArrowDown' ? 1 : rows.length - (chosen < 0 ? 0 : 1))) % rows.length)
    } else if (e.key === 'Enter' && isInput(e.composedPath()[0])) arm()
  }, true)

  function show(users) {
    close()
    const at = target.getBoundingClientRect()
    const dark = matchMedia('(prefers-color-scheme: dark)').matches
    const tall = Math.min(users.length, 5) * 36 + 38
    const below = at.bottom + tall + 8 < innerHeight || at.top < tall
    const width = Math.min(Math.max(at.width, 220), 380)
    box = css(document.createElement('lavora-sandi'), `position:fixed;z-index:2147483647;width:${width}px;left:${Math.max(4, Math.min(at.left, innerWidth - width - 4))}px;`
      + (below ? `top:${at.bottom + 4}px` : `bottom:${innerHeight - at.top + 4}px`))
    const list = css(document.createElement('div'), `display:block;padding:5px;max-height:${5 * 36 + 40}px;overflow:auto;border-radius:12px;font:13.5px system-ui,sans-serif;`
      + (dark ? 'background:#1d282c;color:#e8eef0;box-shadow:0 0 0 1px #ffffff1f,0 10px 28px #0009' : 'background:#fff;color:#172024;box-shadow:0 0 0 1px #17202419,0 10px 28px #1720242e'))
    list.setAttribute('role', 'listbox')
    const title = css(document.createElement('div'), 'display:block;padding:5px 9px 6px;font:12px system-ui,sans-serif;color:' + (dark ? '#9fb0b6' : '#5a6b72'))
    title.textContent = 'Kata sandi tersimpan di Lavora'
    rows = users.map((user, i) => {
      const r = css(document.createElement('div'), 'display:block;height:36px;padding:0 9px;border-radius:8px;font:13.5px/36px system-ui,sans-serif;color:inherit;cursor:pointer;overflow:hidden;white-space:nowrap;text-overflow:ellipsis')
      r.dataset.nama = user
      r.textContent = user || 'Tanpa nama pengguna'
      r.setAttribute('role', 'option')
      r.addEventListener('pointerenter', () => mark(i))
      r.addEventListener('click', (e) => { if (e.isTrusted) pick(user) })
      return r
    })
    list.append(title, ...rows)
    // Menekan daftar tidak boleh memindahkan fokus dari kolomnya.
    list.addEventListener('mousedown', (e) => e.preventDefault())
    box.attachShadow({ mode: 'closed' }).append(list)
    ;(target.closest('dialog') ?? document.documentElement).append(box)
  }

  function put(el, value) {
    if (!el || el.readOnly || el.disabled) return
    el.value = value
    el.dispatchEvent(new Event('input', { bubbles: true, composed: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }
  // Dipanggil dari Rust, juga hanya di dunia skrip ini. Asalnya diperiksa lagi karena halamannya bisa sudah berganti.
  globalThis.lavoraSandi = {
    tampil(from, users) {
      if (from === origin && target && visible(target) && target.getRootNode().activeElement === target) show(users)
    },
    isi(from, user, password) {
      if (from !== origin || !target?.isConnected) return
      const secret = isSecret(target) ? target : secretsNear(target).find(visible)
      if (!secret) return
      const name = nameFor(secret)
      if (name && user) put(name, user)
      put(secret, password)
      typed.add(secret)
      lastSecret = new WeakRef(secret)
    }
  }
})()
