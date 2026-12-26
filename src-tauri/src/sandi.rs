//! Penyimpan kata sandi untuk Mac. WebView2 di Windows sudah punya sendiri.
//! Kata sandinya dienkripsi dan disimpan di basis data Lavora; kuncinya disimpan sistem di Keychain. Dengan begitu
//! macOS cukup bertanya sekali, bukan sekali untuk tiap situs.
use crate::inti::{Inti, post};
use crate::urls::host_of;
use crate::{native, sertifikat};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::OnceLock;

const NONCE: usize = 12;
static KEY: OnceLock<[u8; 32]> = OnceLock::new();

/// Dipasang di dunia skrip terpisah, hanya di halaman utama.
pub const SCRIPT: &str = include_str!("skrip/sandi.js");
/// Nama penerima pesannya; sama dengan yang dipanggil skrip.
pub const EAR: &str = "lavoraSandi";

#[derive(Serialize)]
pub struct Saved {
    pub id: i64,
    pub origin: String,
    pub user: String,
}

pub struct Offer {
    pub origin: String,
    pub user: String,
    pub password: String,
    pub update: bool,
}

#[derive(Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
enum Message {
    /// Kolom masuk sedang dipakai.
    Kolom,
    /// Nama yang diketik di langkah pertama, sebelum halaman kata sandinya.
    Nama { user: String },
    Kirim { user: String, password: String },
    Pilih { user: String },
}

/// Terikat pada situs dan namanya, jadi isi satu baris tidak bisa dipindahkan ke situs lain.
fn label(origin: &str, user: &str) -> Vec<u8> {
    format!("{origin}\0{user}").into_bytes()
}

fn cipher(key: &[u8; 32]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("panjang kuncinya tetap"))
}

fn seal(key: &[u8; 32], origin: &str, user: &str, password: &str) -> Option<Vec<u8>> {
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).ok()?;
    let mut body = password.as_bytes().to_vec();
    cipher(key).seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(label(origin, user)), &mut body).ok()?;
    Some([&nonce[..], &body].concat())
}

fn unseal(key: &[u8; 32], origin: &str, user: &str, sealed: &[u8]) -> Option<String> {
    let (nonce, body) = sealed.split_at_checked(NONCE)?;
    let mut body = body.to_vec();
    let plain = cipher(key).open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(label(origin, user)), &mut body).ok()?;
    String::from_utf8(plain.to_vec()).ok()
}

/// Sambungan yang bisa dibaca orang lain, atau yang pemiliknya tidak pasti, tidak pernah diisi atau ditawari. Komputer sendiri dikecualikan.
fn safe(origin: &str) -> bool {
    (origin.starts_with("https://") && !sertifikat::excepted(origin)) || (origin.starts_with("http://") && ["localhost", "127.0.0.1", "[::1]"].contains(&host_of(origin).as_str()))
}

/// Ambil kunci, lalu lanjutkan di utas utama. Keychain bisa menunggu jawaban pengguna, jadi ditanya dari utas lain.
fn with_key(win: u32, then: impl FnOnce(&mut Inti, &[u8; 32]) + Send + 'static) {
    if KEY.get().is_some() {
        return post(move |l| then(l, KEY.get().expect("baru saja diperiksa")));
    }
    std::thread::spawn(move || {
        // Dua permintaan sekaligus tidak boleh membuat dua kunci.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let found = KEY.get().map_or_else(|| native::vault_key().map(|k| *KEY.get_or_init(|| k)), |k| Ok(*k));
        match found {
            Ok(key) => post(move |l| then(l, &key)),
            Err(e) => {
                eprintln!("Keychain tidak bisa dibuka: {e}");
                post(move |l| l.toast(win, "lock", "Keychain tidak mengizinkan Lavora, jadi kata sandinya tidak bisa dipakai.", None));
            }
        }
    });
}

/// Pesan dari skrip di sebuah situs. `origin` berasal dari mesin web, bukan dari pesannya.
pub fn heard(tab: u32, origin: String, text: &str) {
    let Ok(m) = serde_json::from_str::<Message>(text) else { return };
    if safe(&origin) {
        post(move |l| l.password_message(tab, origin, m));
    }
}

impl Inti {
    fn in_login(&mut self, tab: u32, call: &str, args: &[&dyn erased::Json]) {
        let win = self.home(0, tab);
        let Some(v) = self.tab_mut(win, tab).and_then(|t| t.web.clone()) else { return };
        let args: Vec<String> = args.iter().map(|a| a.json()).collect();
        native::run_apart(&v, format!("globalThis.lavoraSandi?.{call}({})", args.join(",")));
    }

    fn password_message(&mut self, tab: u32, origin: String, m: Message) {
        let win = self.home(0, tab);
        let Some(secret) = self.win(win).filter(|w| w.tab(tab).is_some()).map(|w| w.secret) else { return };
        match m {
            Message::Kolom => {
                let mut users = self.db.password_users(&origin).unwrap_or_default();
                // Nama yang baru dipilih di langkah pertama tampil paling atas.
                if let Some((_, name)) = self.tab_mut(win, tab).and_then(|t| t.login.clone()).filter(|n| n.0 == origin) {
                    users.sort_by_key(|u| *u != name);
                }
                if !users.is_empty() {
                    self.in_login(tab, "tampil", &[&origin, &users]);
                }
            }
            Message::Nama { user } => {
                if let Some(t) = self.tab_mut(win, tab) {
                    t.login = Some((origin, user.chars().take(300).collect()));
                }
            }
            Message::Pilih { user } => {
                let Ok(Some(sealed)) = self.db.password(&origin, &user) else { return };
                with_key(win, move |l, key| match unseal(key, &origin, &user, &sealed) {
                    Some(password) => l.in_login(tab, "isi", &[&origin, &user, &password]),
                    None => l.toast(win, "lock", "Kata sandi ini tidak bisa dibuka lagi. Hapus di Pengaturan, lalu simpan ulang.", Some("lavora://pengaturan/")),
                });
            }
            Message::Kirim { mut user, password } => {
                let never = self.settings.value.never_save.contains(&host_of(&origin));
                if user.is_empty()
                    && let Some((_, name)) = self.tab_mut(win, tab).and_then(|t| t.login.clone()).filter(|n| n.0 == origin)
                {
                    user = name;
                }
                if secret || never || !self.settings.value.passwords || user.chars().count() > 300 || password.chars().count() > 1000 {
                    return;
                }
                let mut offer = Offer { origin, user, password, update: false };
                match self.db.password(&offer.origin, &offer.user) {
                    Ok(Some(sealed)) => with_key(win, move |l, key| {
                        if unseal(key, &offer.origin, &offer.user, &sealed).as_ref() != Some(&offer.password) {
                            offer.update = true;
                            l.ask_password(tab, offer);
                        }
                    }),
                    _ => self.ask_password(tab, offer),
                }
            }
        }
    }

    pub fn save_password(&mut self, win: u32, o: Offer) {
        with_key(win, move |l, key| {
            let done = seal(key, &o.origin, &o.user, &o.password).is_some_and(|s| l.db.save_password(&o.origin, &o.user, &s).is_ok());
            l.toast(win, "lock", if done { "Kata sandi disimpan" } else { "Kata sandi gagal disimpan" }, done.then_some("lavora://pengaturan/"));
            l.refresh_pages();
        });
    }

    pub fn never_save(&mut self, origin: &str) {
        let mut all = self.settings.value.never_save.clone();
        all.push(host_of(origin));
        self.update_settings(&json!({ "neverSave": all }));
    }

    /// Salin ke papan klip setelah pemilik komputer memastikan dirinya.
    pub fn copy_password(&mut self, win: u32, id: i64) {
        let Ok(Some((origin, user, sealed))) = self.db.password_by_id(id) else { return };
        let why = format!("menyalin kata sandi untuk {}", host_of(&origin));
        native::confirm_owner(&why, Box::new(move |yes| {
            if yes {
                with_key(win, move |l, key| match unseal(key, &origin, &user, &sealed) {
                    Some(password) => {
                        native::copy_secret(&password);
                        l.toast(win, "lock", "Kata sandi disalin. Papan klip dikosongkan dalam satu menit.", None);
                    }
                    None => l.toast(win, "lock", "Kata sandi ini tidak bisa dibuka lagi.", None),
                });
            }
        }));
    }
}

mod erased {
    /// Nilai yang bisa ditulis sebagai argumen skrip.
    pub trait Json {
        fn json(&self) -> String;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> String {
            serde_json::to_string(self).unwrap_or_else(|_| "null".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terkunci_dan_terikat() {
        let key = [3; 32];
        let s = seal(&key, "https://a.id", "budi", "rahasia ✓").unwrap();
        assert!(!s.windows(7).any(|w| w == b"rahasia"));
        assert_eq!(unseal(&key, "https://a.id", "budi", &s).as_deref(), Some("rahasia ✓"));
        assert_eq!(unseal(&key, "https://b.id", "budi", &s), None, "dipindahkan ke situs lain");
        assert_eq!(unseal(&key, "https://a.id", "ani", &s), None);
        assert_eq!(unseal(&[4; 32], "https://a.id", "budi", &s), None);
        assert_eq!(unseal(&key, "https://a.id", "budi", &s[..5]), None);
        assert_ne!(s, seal(&key, "https://a.id", "budi", "rahasia ✓").unwrap());
    }

    #[test]
    fn hanya_sambungan_aman() {
        assert!(safe("https://a.id") && safe("http://localhost:3000") && safe("http://127.0.0.1:8080"));
        assert!(!safe("http://a.id") && !safe("http://localhost.a.id") && !safe("null") && !safe("file://"));
    }
}
