// Foto pembuka mengikuti jam pengunjung, seperti halaman tab baru di Lavora.
const hero = document.querySelector('.pembuka')
const show = (input) => {
  const img = hero.querySelector(`img[data-waktu=${input.value}]`)
  if (img.dataset.src) { img.src = img.dataset.src; delete img.dataset.src }
  const swap = () => {
    if (!input.checked) return
    hero.dataset.waktu = input.value
    document.getElementById('tempat').textContent = input.dataset.tempat
    document.getElementById('kredit').textContent = input.dataset.foto
  }
  img.decode().then(swap, swap)
}
const hour = new Date().getHours()
const now = hour >= 4 && hour < 10 ? 'pagi' : hour >= 10 && hour < 15 ? 'siang' : hour >= 15 && hour < 19 ? 'sore' : 'malam'
for (const input of hero.querySelectorAll('.waktu input')) {
  input.addEventListener('change', () => show(input))
  if (input.value === now) { input.checked = true; show(input) }
}

// Dahulukan unduhan untuk komputer yang sedang dipakai.
const ua = navigator.userAgent
const os = /Windows/.test(ua) ? 'windows' : /Macintosh/.test(ua) && navigator.maxTouchPoints < 2 ? 'mac' : ''
if (os) document.documentElement.dataset.os = os
