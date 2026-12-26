// Pilih video yang sedang diputar, atau yang terbesar, lalu pindahkan ke jendela kecil yang selalu di atas.
(() => {
  if (document.pictureInPictureElement) { document.exitPictureInPicture(); return 'selesai' }
  const roots = [document], all = []
  while (roots.length) {
    const r = roots.pop()
    all.push(...r.querySelectorAll('video'))
    for (const el of r.querySelectorAll('*')) if (el.shadowRoot) roots.push(el.shadowRoot)
  }
  const size = (v) => { const b = v.getBoundingClientRect(); return b.width * b.height }
  const v = all.filter((v) => v.readyState > 0 && v.videoWidth > 0 && size(v) > 5000).sort((a, b) => (b.paused ? 0 : 1) - (a.paused ? 0 : 1) || size(b) - size(a))[0]
  if (!v) return 'kosong'
  if (v.webkitSupportsPresentationMode?.('picture-in-picture')) {
    const on = v.webkitPresentationMode === 'picture-in-picture'
    v.webkitSetPresentationMode(on ? 'inline' : 'picture-in-picture')
    return on ? 'selesai' : 'mulai'
  }
  if (!document.pictureInPictureEnabled || !v.requestPictureInPicture) return 'gagal'
  v.disablePictureInPicture = false
  v.requestPictureInPicture().catch(() => {})
  return 'mulai'
})()
