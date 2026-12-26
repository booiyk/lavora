//! Alat untuk halaman yang sedang dibuka: mode baca, video mengambang, tangkapan layar, terjemahan, dan https.
//! Semuanya baru bekerja saat diminta; tidak ada yang dipasang di halaman sebelumnya.
use crate::db::{Download, now};
use crate::inti::{Inti, Win, post};
use crate::urls::{host_of, is_local, is_web};
use crate::{downloads, native};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::collections::HashSet;
use std::sync::Mutex;
use tauri::Webview;

struct Https {
    only: bool,
    /// Situs yang boleh dibuka tanpa enkripsi sampai Lavora ditutup.
    plain: Option<HashSet<String>>,
}
/// Dibaca dari dalam peristiwa navigasi, saat keadaan utama mungkin sedang dipakai.
static HTTPS: Mutex<Https> = Mutex::new(Https { only: false, plain: None });

pub fn set_https_only(on: bool) {
    HTTPS.lock().unwrap_or_else(|e| e.into_inner()).only = on;
}

pub fn allow_http(host: &str) {
    HTTPS.lock().unwrap_or_else(|e| e.into_inner()).plain.get_or_insert_default().insert(host.into());
}

/// Alamat https pengganti, bila mode selalu https aktif dan situsnya tidak dikecualikan.
pub fn upgrade(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let host = host_of(url);
    let h = HTTPS.lock().unwrap_or_else(|e| e.into_inner());
    // Nama tanpa titik ada di jaringan lokal, yang jarang punya sertifikat.
    let ours = h.only && host.contains('.') && !is_local(&host) && !h.plain.as_ref().is_some_and(|p| p.contains(&host));
    ours.then(|| format!("https://{rest}"))
}

const READER: &str = include_str!("skrip/baca.js");
const FLOAT: &str = include_str!("skrip/mengambang.js");

impl Inti {
    /// Webview situs yang sedang diperintah. Halaman internal dan halaman galat tidak punya.
    fn page_view(&self, win: u32) -> Option<Webview> {
        self.win(win).and_then(Win::current).filter(|t| t.problem.is_none()).and_then(|t| t.web.clone())
    }

    pub fn read_mode(&mut self, win: u32) {
        let Some(v) = self.page_view(win) else { return };
        let dark = self.dark(self.win(win).is_some_and(|w| w.secret));
        let _ = v.eval_with_callback(format!("{}({dark})", READER.trim_end()), move |reply| {
            if reply.contains("kosong") {
                post(move |l| l.toast(win, "buku", "Tidak ada tulisan panjang untuk dirapikan di sini", None));
            }
        });
        let _ = v.set_focus();
    }

    pub fn float_video(&mut self, win: u32) {
        let Some(v) = self.page_view(win) else { return };
        native::act(&v, FLOAT, move |reply| {
            let text = match reply {
                r if r.contains("kosong") => "Tidak ada video di halaman ini",
                r if r.contains("gagal") => "Video ini tidak bisa mengambang",
                _ => return,
            };
            post(move |l| l.toast(win, "mengambang", text, None));
        });
    }

    pub fn capture(&mut self, win: u32, whole: bool) {
        let Some(v) = self.page_view(win) else { return };
        let Some(w) = self.win(win) else { return };
        let (secret, url) = (w.secret, w.current().map(|t| t.url.clone()).unwrap_or_default());
        let dir = downloads::dir(&self.app);
        native::capture(
            &v,
            whole,
            Box::new(move |shot| {
                // Gambarnya bisa beberapa megabita, jadi ditulis di luar utas utama.
                std::thread::spawn(move || {
                    let name = |kind: &str| format!("Tangkapan {}.{kind}", host_of(&url).trim_start_matches("www."));
                    let saved = shot.and_then(|(data, kind)| {
                        let path = downloads::unique(&dir, &name(kind), std::path::Path::exists);
                        std::fs::write(&path, &data).inspect_err(|e| eprintln!("tangkapan gagal disimpan: {e}")).ok()?;
                        Some((path, data.len() as i64))
                    });
                    post(move |l| match saved {
                        Some((path, received)) => {
                            let name = path.file_name().unwrap_or_default().to_string_lossy().into();
                            l.add_file(secret, Download { id: 0, url, path: path.to_string_lossy().into(), name, received, state: "done".into(), started: now() });
                            l.toast(win, "tangkap", "Tangkapan disimpan", Some("lavora://unduhan/"));
                        }
                        None => l.toast(win, "tangkap", "Halaman ini tidak bisa ditangkap", None),
                    });
                });
            }),
        );
    }

    /// Terjemahan dibuka di tab sebelahnya. Alamat halaman dikirim ke Google, jadi hanya dipanggil setelah pengguna menyetujuinya.
    pub fn translate(&mut self, win: u32, to: &str) {
        self.update_settings(&serde_json::json!({ "translateTo": to }));
        let to = self.settings.value.translate_to.clone();
        let Some((id, url)) = self.win(win).and_then(Win::current).map(|t| (t.id, t.url.clone())) else { return };
        if is_web(&url) && !is_local(&host_of(&url)) {
            let url = utf8_percent_encode(&url, NON_ALPHANUMERIC);
            self.open(win, &format!("https://translate.google.com/translate?sl=auto&tl={to}&u={url}"), false, Some(id));
        }
    }

    /// Halaman http mulai dibuka padahal mode selalu https aktif: coba lagi lewat https.
    pub fn secure(&mut self, win: u32, id: u32, url: &str) {
        let win = self.home(win, id);
        let host = host_of(url);
        let better = upgrade(url);
        let Some(t) = self.tab_mut(win, id) else { return };
        // Situs yang mengembalikan https ke http akan berputar tanpa henti bila dipaksa.
        let loops = t.upgraded == host;
        let next = if loops { url.to_string() } else { better.unwrap_or_else(|| url.into()) };
        if loops {
            allow_http(&host);
        }
        t.upgraded = host;
        t.url.clone_from(&next);
        t.assumed_https = !loops;
        t.loading = true;
        t.waiting = Some((next.clone(), 0));
        if let (Some(v), Ok(u)) = (&t.web, next.parse()) {
            let _ = v.navigate(u);
        }
        self.push(win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selalu_https() {
        assert_eq!(upgrade("http://a.id/x"), None, "mati sejak awal");
        set_https_only(true);
        assert_eq!(upgrade("http://a.id/x?y=http://b").as_deref(), Some("https://a.id/x?y=http://b"));
        for url in ["https://a.id/", "http://localhost:3000/", "http://192.168.1.1/", "http://router/", "lavora://riwayat/"] {
            assert_eq!(upgrade(url), None, "{url}");
        }
        allow_http("a.id");
        assert_eq!(upgrade("http://a.id/"), None, "situs yang diizinkan pengguna");
        set_https_only(false);
    }
}
