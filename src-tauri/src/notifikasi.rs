//! Notifikasi situs di Mac. WebKit tidak menampilkannya sendiri, jadi `notifikasi.js` menggantikan `Notification` di halaman
//! dan meneruskannya ke sini, lalu macOS yang menampilkannya. Di Windows WebView2 mengurus semuanya.
//! Isi pesan dari halaman tidak dipercaya: asalnya disebutkan oleh WebKit, dan izinnya diperiksa lagi tiap kali.
use crate::inti::{Inti, post};
use crate::native::{self, Notice};
use crate::urls::{host_of, is_local, is_web, origin_of};
use crate::{profil, tanya};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tauri::Manager;

/// Nama pendengar pesan dari halaman.
pub const EAR: &str = "lavoraKabar";
const BRIDGE: &str = include_str!("notifikasi.js");
/// Notifikasi milik profil lain dibuka oleh Lavora milik profil itu.
const FLAG: &str = "--notifikasi=";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Word {
    what: String,
    id: String,
    title: String,
    body: String,
    tag: String,
    silent: bool,
    again: bool,
}

/// Notifikasi yang sudah ditampilkan, supaya kliknya sampai ke halaman yang membuatnya.
pub struct Sent {
    key: String,
    tab: u32,
    id: String,
}

fn clip(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// Halaman yang bisa disusupi di jalan tidak boleh bertanya atas nama situsnya, juga bila ia mengirim pesannya tanpa jembatan.
fn trusted(origin: &str) -> bool {
    origin.starts_with("https://") || (origin.starts_with("http://") && is_local(&host_of(origin)))
}

/// Dipanggil mesin web di utas utama.
pub fn heard(tab: u32, origin: String, text: &str) {
    let Some(w) = serde_json::from_str::<Word>(text).ok().filter(|_| trusted(&origin)) else { return };
    match w.what.as_str() {
        "tanya" => tanya::permission(tab, origin.clone(), vec![tanya::NOTICE], Box::new(move |yes| answered(tab, origin, yes))),
        "tampil" => post(move |l| l.show_notice(tab, &origin, w)),
        "tutup" => post(move |l| l.close_notice(tab, &w.id)),
        _ => {}
    }
}

/// macOS punya izinnya sendiri untuk seluruh Lavora, yang ditanyakan saat pengguna mengizinkan sebuah situs.
fn answered(tab: u32, origin: String, yes: bool) {
    let tell = move |l: &mut Inti| {
        l.spread_notices();
        l.tell_page(tab, &origin, "jawab", l.notice_state(&origin));
    };
    if !yes {
        return post(tell);
    }
    native::allow_notices(Box::new(move |ok| {
        post(move |l| {
            tell(l);
            if !ok {
                let win = l.home(0, tab);
                l.toast(win, "info", "macOS belum mengizinkan notifikasi dari Lavora. Nyalakan di Pengaturan Sistem, bagian Notifikasi.", None);
            }
        });
    }));
}

/// Sebuah notifikasi diklik, mungkin lama setelah halamannya ditutup.
pub fn clicked(key: &str) {
    let mut parts = key.splitn(3, '|');
    let (Some(profile), Some(origin)) = (parts.next(), parts.next()) else { return };
    if profile != profil::here() {
        if profil::known(profile) {
            profil::launch(profile, Some(format!("{FLAG}{key}")));
        }
        return;
    }
    let (key, origin) = (key.to_string(), origin.to_string());
    post(move |l| l.open_notice(&key, &origin));
}

/// Buka notifikasi yang disebut di baris perintah.
pub fn passed(args: &[String]) -> bool {
    args.iter().find_map(|a| a.strip_prefix(FLAG)).map(clicked).is_some()
}

impl Inti {
    fn notice_state(&self, origin: &str) -> &'static str {
        match self.permissions(false).iter().find(|p| p.kind == tanya::NOTICE && p.origin == origin) {
            Some(p) if p.allowed => "granted",
            Some(_) => "denied",
            None => "default",
        }
    }

    /// Jawaban untuk `Notification.permission` di situs mana pun. Dijalankan sebelum skrip situs, jadi daftarnya tidak bisa dibaca halaman.
    fn notice_answers(&self) -> String {
        let all = self.permissions(false).into_iter().filter(|p| p.kind == tanya::NOTICE);
        let all: Map<String, Value> = all.map(|p| (p.origin, json!(if p.allowed { "granted" } else { "denied" }))).collect();
        // Tanpa `__proto__: null`, situs bisa membaca daftarnya lewat Object.prototype yang sudah ia ubah.
        format!("__lavora_kabar('izin', ({{ __proto__: null, ...{} }})[location.origin] ?? 'default')", json!(all))
    }

    /// Yang dipasang di tab baru. Jendela privat tidak pernah menampilkan notifikasi, karena isinya tertinggal di Pusat Notifikasi.
    pub fn notice_scripts(&self, secret: bool) -> Vec<String> {
        if !native::OWN_NOTICES {
            return vec![];
        }
        [Some(BRIDGE.into()), (!secret).then(|| self.notice_answers())].into_iter().flatten().collect()
    }

    /// Kabarkan perubahan izin ke halaman yang sedang terbuka, dan ke halaman berikutnya di tab yang sama.
    pub fn spread_notices(&self) {
        if !native::OWN_NOTICES {
            return;
        }
        let answers = self.notice_answers();
        for t in self.windows.iter().filter(|w| !w.secret).flat_map(|w| &w.tabs) {
            let (Some(v), Some(origin)) = (&t.web, origin_of(&t.url)) else { continue };
            native::add_script(v, &answers);
            // Halaman yang sudah terbuka hanya boleh tahu tentang dirinya sendiri.
            let _ = v.eval(format!("location.origin === {} && window.__lavora_kabar?.('izin', {})", json!(origin), json!(self.notice_state(&origin))));
        }
    }

    /// Balas halaman yang mengirim pesan lewat tab ini. Di Mac jendela pop-up memakai skrip milik tab pembukanya, jadi ia ikut
    /// dikabari; halaman yang tidak merasa bertanya mengabaikannya.
    fn tell_page(&self, tab: u32, origin: &str, what: &str, value: &str) {
        let js = format!("location.origin === {} && window.__lavora_kabar?.({}, {})", json!(origin), json!(what), json!(value));
        let own = self.windows.iter().find_map(|w| w.tab(tab)).and_then(|t| t.web.clone());
        for v in self.app.webviews().into_values().filter(|v| v.label().starts_with("popup-")).chain(own) {
            let _ = v.eval(&js);
        }
    }

    fn show_notice(&mut self, tab: u32, origin: &str, w: Word) {
        if self.secret_tab(tab) != Some(false) || self.notice_state(origin) != "granted" {
            return self.tell_page(tab, origin, "error", &w.id);
        }
        // Yang bertanda sama menggantikan yang lama, dan tidak berbunyi lagi kecuali diminta.
        let key = format!("{}|{origin}|{}", profil::here(), clip(if w.tag.is_empty() { &w.id } else { &w.tag }, 300));
        let before = self.notices.len();
        self.notices.retain(|n| n.key != key);
        let quiet = self.notices.len() < before && !w.again;
        self.notices.push(Sent { key: key.clone(), tab, id: w.id.clone() });
        if self.notices.len() > 200 {
            self.notices.remove(0);
        }
        let n = Notice { key, title: clip(&w.title, 300), from: host_of(origin), body: clip(&w.body, 2000), sound: !w.silent && !quiet, quiet };
        let origin = origin.to_string();
        native::show_notice(n, Box::new(move |ok| post(move |l| l.tell_page(tab, &origin, if ok { "show" } else { "error" }, &w.id))));
    }

    fn close_notice(&mut self, tab: u32, id: &str) {
        if let Some(i) = self.notices.iter().position(|n| n.tab == tab && n.id == id) {
            native::withdraw_notice(&self.notices.remove(i).key);
        }
    }

    /// Buka tab yang mengirimnya, atau tab lain dari situs yang sama, atau situsnya di tab baru.
    fn open_notice(&mut self, key: &str, origin: &str) {
        native::withdraw_notice(key);
        let sent = self.notices.iter().position(|n| n.key == key).map(|i| self.notices.remove(i));
        let tabs = self.windows.iter().filter(|w| !w.secret).flat_map(|w| &w.tabs).filter(|t| origin_of(&t.url).is_some_and(|o| o == origin));
        let tab = tabs.max_by_key(|t| (sent.as_ref().is_some_and(|s| s.tab == t.id), t.seen)).map(|t| t.id);
        match tab {
            Some(tab) => {
                self.activate_anywhere(tab);
                if let Some(s) = sent.filter(|s| s.tab == tab) {
                    self.tell_page(tab, origin, "click", &s.id);
                }
            }
            None if is_web(origin) => self.open_outside(&[origin.into()]),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asal_yang_boleh_mengirim() {
        assert!(["https://a.id", "http://localhost:3000", "http://127.0.0.1:8080"].iter().all(|o| trusted(o)));
        assert!(["http://a.id", "null", "", "file://", "httpsx://a.id"].iter().all(|o| !trusted(o)));
    }
}
