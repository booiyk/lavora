// Jembatan `Notification` untuk mesin web yang tidak menampilkannya sendiri. Berjalan di halamannya, sebelum skrip situs.
(() => {
  const live = new Map(), asking = [];
  let state = 'denied';
  const tell = (what, id, more) => webkit.messageHandlers.lavoraKabar.postMessage(JSON.stringify({ what, id, ...more }));
  const later = (n, what) => setTimeout(() => n.dispatchEvent(new Event(what)));

  class Notification extends EventTarget {
    #id = crypto.randomUUID();
    onshow = null; onclick = null; onclose = null; onerror = null;
    static get permission() { return state }
    static requestPermission(done) {
      const answer = new Promise((ok) => {
        // Seperti di Safari, pertanyaannya hanya boleh muncul karena ketukan pengguna.
        if (state !== 'default' || navigator.userActivation?.isActive === false) return ok(state);
        if (asking.push(ok) === 1) tell('tanya');
      });
      if (typeof done === 'function') answer.then(done);
      return answer;
    }
    constructor(title, options) {
      super();
      if (!arguments.length) throw new TypeError('Notification memerlukan judul');
      const { dir = 'auto', lang = '', body = '', tag = '', icon = '', data = null, silent = null, renotify = false, requireInteraction = false } = options ?? {};
      Object.assign(this, { title: `${title}`, dir, lang, body: `${body}`, tag: `${tag}`, icon, data, silent, renotify, requireInteraction });
      for (const what of ['show', 'click', 'close', 'error']) this.addEventListener(what, (e) => this['on' + what]?.(e));
      if (state !== 'granted') return void later(this, 'error');
      live.set(this.#id, this);
      if (live.size > 100) live.delete(live.keys().next().value);
      tell('tampil', this.#id, { title: this.title, body: this.body, tag: this.tag, silent: !!silent, again: !!renotify });
    }
    close() {
      if (!live.delete(this.#id)) return;
      tell('tutup', this.#id);
      later(this, 'close');
    }
  }
  Object.defineProperty(window, 'Notification', { value: Notification, writable: true, configurable: true });

  // Banyak situs menampilkannya lewat pekerja layanan, karena cara di atas tidak ada di ponsel.
  if (window.ServiceWorkerRegistration) ServiceWorkerRegistration.prototype.showNotification = async function (title, options) {
    if (state !== 'granted') throw new TypeError('Notifikasi belum diizinkan');
    new Notification(title, options);
  };
  const query = window.Permissions?.prototype.query;
  if (query) Permissions.prototype.query = async function (what) {
    const status = await query.apply(this, arguments);
    if (what?.name === 'notifications') Object.defineProperty(status, 'state', { get: () => (state === 'default' ? 'prompt' : state) });
    return status;
  };

  // Dipanggil Lavora: izin yang berlaku, jawaban pengguna, dan nasib sebuah notifikasi.
  Object.defineProperty(window, '__lavora_kabar', { value: (what, value) => {
    if (what === 'izin') return void (state = isSecureContext ? value : 'denied');
    if (what === 'jawab') {
      if (asking.length) state = value;
      return asking.splice(0).forEach((ok) => ok(state));
    }
    const n = live.get(value);
    if (!n) return;
    n.dispatchEvent(new Event(what, { cancelable: what === 'click' }));
    // macOS membuang notifikasi yang sudah diklik.
    if (what !== 'show' && live.delete(value) && what === 'click') later(n, 'close');
  } });
})();
