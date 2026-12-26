//! Menjaga Lavora tetap ringan: tab yang lama ditinggalkan ditidurkan, sehingga pemakaian memori mengikuti
//! jumlah tab yang aktif, bukan jumlah tab yang terbuka. Saat dibuka lagi, halamannya dimuat ulang dengan
//! riwayat maju-mundur, posisi gulir, dan data sesinya seperti semula.
use crate::inti::{Inti, Tab, post};
use crate::urls::{host_of, internal_page, is_web, origin_of};
use crate::native;
use serde::Deserialize;
use tauri::Manager;
use std::time::{Duration, Instant};

/// Lama sebuah tab dibiarkan hidup setelah ditinggalkan, walau jumlahnya melewati batas.
const GRACE: Duration = Duration::from_secs(30);
/// Halaman internal cepat dibuat lagi, jadi tidak perlu disimpan lama.
const PAGE_IDLE: Duration = Duration::from_secs(45);
const SUSPEND: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// Banyaknya tab situs yang boleh hidup bersamaan, termasuk yang sedang dilihat.
    pub live: usize,
    pub idle: Duration,
}

pub fn rule(mode: &str, low: bool) -> Option<Rule> {
    let minutes = |m: u64| Duration::from_secs(m * 60);
    Some(match (mode, low) {
        ("mati", _) => return None,
        ("hemat", _) | (_, true) => Rule { live: 2, idle: minutes(1) },
        _ => Rule { live: 4, idle: minutes(5) },
    })
}

/// Uji mempercepat waktu supaya tidak perlu menunggu bermenit-menit.
fn elapsed(since: Instant) -> Duration {
    #[cfg(feature = "uji")]
    if let Some(n) = std::env::var("LAVORA_UJI_CEPAT").ok().and_then(|n| n.parse::<u32>().ok()) {
        return since.elapsed() * n;
    }
    since.elapsed()
}

/// Yang diingat dari halaman yang ditidurkan.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Rest {
    busy: bool,
    /// Situs ini boleh menampilkan notifikasi, yang hanya datang selama halamannya hidup.
    notify: bool,
    x: f64,
    y: f64,
    origin: String,
    /// Isi sessionStorage. Banyak situs menyimpan status masuk di sini. Hanya diingat di memori.
    store: Option<String>,
}

/// Dipasang di tiap situs: mengingat kolom yang pernah diketik pengguna, supaya tulisan yang belum dikirim tidak hilang.
pub const WATCH: &str = r"(() => {
  const seen = new WeakSet(), typed = [];
  addEventListener('input', (e) => {
    const el = e.composedPath()[0];
    if (e.isTrusted && el instanceof Element && !seen.has(el)) { seen.add(el); typed.push(new WeakRef(el)) }
  }, true);
  const search = 'input[type=search],[role=searchbox],[role=combobox],[name=q],[name=query],[name=search_query],[role=search] *';
  const draft = () => typed.some((r) => {
    const el = r.deref();
    return el?.isConnected && !el.matches(search) && !['checkbox', 'radio', 'range'].includes(el.type) && String(el.value ?? el.textContent).trim() !== '';
  });
  const playing = () => !!document.pictureInPictureElement || [...document.querySelectorAll('video,audio')].some((m) => !m.paused && !m.ended && !m.muted && m.volume > 0);
  Object.defineProperty(window, '__lavora_rehat', { value: () => {
    let store = null;
    try { if (sessionStorage.length) store = JSON.stringify({ ...sessionStorage }) } catch {}
    return JSON.stringify({ busy: draft() || playing() || document.activeElement?.tagName === 'IFRAME', notify: self.Notification?.permission === 'granted', x: scrollX, y: scrollY, origin: location.origin, store });
  } });
})()";

impl Rest {
    /// Kembalikan data sesi dan posisi gulir. Hanya berlaku untuk dokumen pertama, dalam beberapa detik setelah dibangunkan.
    pub fn script(&self) -> Option<String> {
        if self.origin.is_empty() || (self.y == 0.0 && self.x == 0.0 && self.store.is_none()) {
            return None;
        }
        let until = crate::db::now() + 15_000;
        // Saat skrip ini berjalan, WebView2 masih menghitung halaman kosong pembukanya. Tautan di sana dikenali dari perujuknya.
        let moved_on = if cfg!(windows) { "history.length > 2 || document.referrer" } else { "history.length > 1" };
        Some(format!(
            "(() => {{
              if (Date.now() > {until} || {moved_on} || location.origin !== {origin}) return;
              const store = {store}, x = {x}, y = {y};
              try {{ if (store && !sessionStorage.length) for (const [k, v] of Object.entries(JSON.parse(store))) sessionStorage.setItem(k, v) }} catch {{}}
              if (!x && !y) return;
              let on = true;
              for (const t of ['wheel', 'pointerdown', 'keydown', 'touchstart']) addEventListener(t, () => {{ on = false }}, {{ once: true, capture: true, passive: true }});
              const end = performance.now() + 8000;
              const go = () => {{
                if (!on || performance.now() > end) return;
                if (document.body) scrollTo(x, y);
                if (document.readyState !== 'complete' || Math.abs(scrollY - y) > 2) setTimeout(go, 80);
              }};
              go();
            }})()",
            origin = serde_json::json!(self.origin),
            store = serde_json::json!(self.store),
            x = self.x,
            y = self.y,
        ))
    }
}

impl Tab {
    pub fn asleep(&self) -> bool {
        self.web.is_none() && self.page().is_none() && self.problem.is_none() && is_web(&self.url)
    }

    /// Ingat riwayat webview yang akan ditutup.
    pub fn remember(&mut self, trail: native::Trail) {
        self.prior.extend(trail.back);
        if !trail.forward.is_empty() {
            self.later = trail.forward;
        }
    }
}

impl Inti {
    pub fn kept_awake(&self, url: &str) -> bool {
        let host = host_of(url);
        self.settings.value.awake_sites.contains(&host)
    }

    fn rule(&self) -> Option<Rule> {
        rule(&self.settings.value.memory, native::memory_low())
    }

    fn live(&self) -> usize {
        self.windows.iter().flat_map(|w| &w.tabs).filter(|t| t.web.is_some()).count()
    }

    /// Tab latar yang dibuka saat banyak tab sudah hidup baru dimuat ketika dilihat.
    pub fn full(&self) -> bool {
        self.rule().is_some_and(|r| self.live() >= r.live + 2)
    }

    /// Dipanggil tiap dua detik.
    pub fn tidy(&mut self) {
        self.drop_pages();
        let Some(rule) = self.rule() else { return };
        let popup = self.app.webviews().keys().any(|l| l.starts_with("popup-"));
        let over = self.live().saturating_sub(rule.live);
        let mut idle: Vec<(bool, Instant, u32, u32, Duration)> = vec![];
        for w in &self.windows {
            for t in w.tabs.iter().filter(|t| !w.seen(t.id) && t.web.is_some() && t.problem.is_none()) {
                let audible = t.info.audible && !t.info.muted;
                if audible || t.capturing || popup || self.fetching.iter().any(|f| f.1 == t.id) || self.kept_awake(&t.url) {
                    continue;
                }
                let limit = if !t.group.is_empty() && w.folded.contains(&t.group) { GRACE } else if t.pinned { rule.idle * 3 } else { rule.idle };
                // Data masuk jendela privat hilang bersama webview terakhirnya, jadi tab privat hanya ditangguhkan.
                let gone = elapsed(t.seen);
                if gone >= SUSPEND && !t.suspended && t.asking.is_none() {
                    idle.push((t.pinned, t.seen, w.id, t.id, Duration::MAX));
                }
                if !w.secret && t.asking.is_none() && t.retry.is_none_or(|r| elapsed(r) >= RETRY) {
                    idle.push((t.pinned, t.seen, w.id, t.id, limit));
                }
            }
            for t in w.tabs.iter().filter(|t| t.asking.is_some_and(|a| a.elapsed() > Duration::from_secs(20))) {
                idle.push((false, t.seen, w.id, t.id, Duration::ZERO));
            }
        }
        idle.sort_by_key(|t| (t.0, t.1));
        let mut extra = over;
        for (_, seen, win, id, limit) in idle {
            let gone = elapsed(seen);
            if limit == Duration::MAX {
                self.suspend(win, id);
            } else if limit == Duration::ZERO {
                // Halaman yang macet tidak menjawab; coba lagi nanti.
                if let Some(t) = self.tab_mut(win, id) {
                    t.asking = None;
                    t.retry = Some(Instant::now());
                }
            } else if gone >= limit || (extra > 0 && gone >= GRACE) {
                extra = extra.saturating_sub(1);
                self.rest(win, id);
            }
        }
    }

    /// Hentikan sementara tab yang tidak terlihat, kecuali videonya sedang mengambang atau situsnya boleh mengirim notifikasi.
    fn suspend(&mut self, win: u32, id: u32) {
        let Some(t) = self.tab_mut(win, id) else { return };
        t.suspended = true;
        let Some(v) = t.web.clone() else { return };
        let label = v.label().to_string();
        let _ = v.eval_with_callback("!!document.pictureInPictureElement || self.Notification?.permission === 'granted'", move |needed| {
            let label = label.clone();
            post(move |l| {
                let win = l.home(win, id);
                if needed != "true"
                    && l.win(win).is_some_and(|w| !w.seen(id))
                    && let Some(v) = l.tab_mut(win, id).filter(|t| t.suspended).and_then(|t| t.web.as_ref()).filter(|v| v.label() == label)
                {
                    native::suspend(v);
                }
            });
        });
    }

    /// Tab terakhir yang dilihat dari sebuah situs. Tab itulah yang tetap bangun untuk menerima notifikasinya.
    fn latest_of(&self, origin: &str, id: u32) -> bool {
        let all = self.windows.iter().filter(|w| !w.secret).flat_map(|w| &w.tabs).filter(|t| t.web.is_some() && origin_of(&t.url).is_some_and(|o| o == origin));
        all.max_by_key(|t| t.seen).is_some_and(|t| t.id == id)
    }

    /// Minta halaman bersiap tidur. Bila sedang bersuara atau berisi tulisan yang belum dikirim, ia dibiarkan.
    fn rest(&mut self, win: u32, id: u32) {
        let Some(t) = self.tab_mut(win, id) else { return };
        let Some(v) = t.web.clone() else { return };
        t.asking = Some(Instant::now());
        t.suspended = false;
        native::resume(&v);
        let label = v.label().to_string();
        let view = v.clone();
        let _ = v.eval_with_callback("window.__lavora_rehat?.() ?? '{}'", move |reply| {
            // Balasannya teks JSON di dalam JSON.
            let rest: Option<Rest> = serde_json::from_str::<String>(&reply).ok().and_then(|r| serde_json::from_str(&r).ok());
            let (view, label) = (view.clone(), label.clone());
            post(move |l| {
                let win = l.home(win, id);
                let needed = rest.as_ref().is_some_and(|r| r.notify && l.latest_of(&r.origin, id));
                let Some(t) = l.tab_mut(win, id) else { return };
                match rest {
                    Some(r) if !r.busy && !needed && r.store.as_ref().is_none_or(|s| s.len() < 1_000_000) => {
                        native::trail(&view, Box::new(move |trail| post(move |l| l.sleep(win, id, &label, r, trail))));
                    }
                    _ => {
                        t.asking = None;
                        t.retry = Some(Instant::now());
                    }
                }
            });
        });
    }

    fn sleep(&mut self, win: u32, id: u32, label: &str, rest: Rest, trail: native::Trail) {
        let Some(w) = self.win_mut(win) else { return };
        let active = w.seen(id);
        let Some(t) = w.tab_mut(id) else { return };
        t.asking = None;
        if active || trail.busy || t.web.as_ref().is_none_or(|v| v.label() != label) {
            t.retry = Some(Instant::now());
            return;
        }
        t.remember(trail);
        #[cfg(feature = "uji")]
        eprintln!("tidur tab {id}: {rest:?}");
        t.rest = Some(rest);
        self.unload(win, id);
        self.push(win);
    }

    /// Bebaskan memori sekarang juga: tidurkan semua tab yang tidak sedang dilihat.
    pub fn rest_all(&mut self, only: Option<(u32, &str)>) {
        let all: Vec<(u32, u32)> = self
            .windows
            .iter()
            .filter(|w| !w.secret && only.is_none_or(|(win, _)| win == w.id))
            .flat_map(|w| w.tabs.iter().filter(|t| !w.seen(t.id) && t.web.is_some() && only.is_none_or(|(_, g)| g == t.group)).map(|t| (w.id, t.id)))
            .collect();
        for (win, id) in all {
            self.rest(win, id);
        }
        self.drop_pages();
    }

    /// Bebaskan memori sebuah tab; tabnya sendiri tetap ada di daftar.
    pub fn unload(&mut self, win: u32, id: u32) {
        let fetching = self.fetching.iter().any(|f| f.1 == id);
        let Some(w) = self.win_mut(win) else { return };
        let Some(t) = w.tab_mut(id) else { return };
        t.info = native::Info::default();
        t.turn += 1;
        (t.loading, t.suspended, t.capturing, t.waiting, t.behind, t.asking) = (false, false, false, None, None, None);
        let Some(v) = t.web.take() else { return };
        if fetching && native::hold(&v) {
            w.forget_place(&v);
            self.limbo.push((id, v));
        } else {
            w.forget(&v);
        }
    }

    /// Webview yang masih mengunduh pindah ke jendela lain, karena jendelanya akan ditutup.
    pub fn hand_over(&mut self, win: u32) {
        for id in self.win(win).iter().flat_map(|w| &w.tabs).map(|t| t.id).collect::<Vec<_>>() {
            if self.fetching.iter().any(|f| f.1 == id) {
                self.unload(win, id);
            }
        }
        let Some(from) = self.win(win).map(|w| w.window.label().to_string()) else { return };
        let Some(to) = self.windows.iter().rev().find(|w| w.id != win).map(|w| w.window.clone()) else { return };
        for (_, v) in self.limbo.iter().filter(|x| x.1.window().label() == from) {
            if let Err(e) = v.reparent(&to) {
                eprintln!("unduhan gagal dipindahkan: {e}");
            }
        }
    }

    /// Sebuah unduhan selesai. Webview yang disimpan hanya untuknya ikut dibuang.
    pub fn release(&mut self, path: &str) {
        self.fetching.retain(|f| f.0 != path);
        let fetching = &self.fetching;
        self.limbo.retain(|(tab, v)| {
            let busy = fetching.iter().any(|f| f.1 == *tab);
            if !busy {
                let _ = v.close();
            }
            busy
        });
    }

    /// Halaman internal yang tidak dilihat dibuang; datanya tetap ada di Rust.
    fn drop_pages(&mut self) {
        for w in &mut self.windows {
            let now = [w.current().and_then(Tab::page), w.partner().and_then(Tab::page)];
            let old: Vec<&'static str> = w
                .inner
                .keys()
                .copied()
                .filter(|p| !now.contains(&Some(*p)) && w.left.get(p).is_some_and(|at| elapsed(*at) >= PAGE_IDLE))
                .collect();
            for p in w.inner.keys().filter(|p| !now.contains(&Some(**p))) {
                w.left.entry(p).or_insert_with(Instant::now);
            }
            w.left.retain(|p, _| !now.contains(&Some(*p)));
            for p in old {
                w.left.remove(p);
                if let Some(v) = w.inner.remove(p) {
                    w.forget(&v);
                }
            }
        }
    }

    /// Maju atau mundur melewati titik tidur: halaman dibuka di webview baru, dan sisanya tetap teringat.
    pub fn step_over(&mut self, win: u32, id: u32, back: bool, trail: native::Trail) {
        let Some(w) = self.win_mut(win) else { return };
        let Some(t) = w.tab_mut(id) else { return };
        let next = if back { t.prior.pop() } else { (!t.later.is_empty()).then(|| t.later.remove(0)) };
        let Some(next) = next else { return };
        let here = std::mem::replace(&mut t.url, next);
        if back {
            let mut later = vec![here];
            later.extend(trail.forward);
            later.append(&mut t.later);
            t.later = later;
        } else {
            t.prior.extend(trail.back);
            t.prior.push(here);
        }
        t.title.clear();
        t.icon = None;
        t.rest = None;
        t.recorded.clear();
        self.unload(win, id);
        self.activate(win, id);
    }

    pub fn toggle_awake(&mut self, url: &str) {
        let host = host_of(url);
        if host.is_empty() || internal_page(url).is_some() {
            return;
        }
        let mut list = self.settings.value.awake_sites.clone();
        match list.iter().position(|h| *h == host) {
            Some(i) => drop(list.remove(i)),
            None => list.push(host),
        }
        self.update_settings(&serde_json::json!({ "awakeSites": list }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aturan() {
        assert_eq!(rule("mati", true), None, "pilihan pengguna selalu menang");
        assert!(rule("otomatis", true).unwrap().live < rule("otomatis", false).unwrap().live);
        assert_eq!(rule("nilai-lama", false), rule("otomatis", false));
    }

    #[test]
    fn naskah_bangun_aman() {
        assert!(Rest::default().script().is_none());
        let r = Rest { origin: "https://a.id".into(), y: 40.0, store: Some("{\"a\":\"</script>'\\\"\"}".into()), ..Default::default() };
        let s = r.script().unwrap();
        assert!(s.contains("y = 40") && s.contains(r#""https://a.id""#));
    }
}
