//! Pertanyaan yang tampil di bilah sisi untuk sebuah tab: izin situs dan penyimpanan kata sandi.
//! Tidak dipakai di Windows, tempat WebView2 menanyakan dan mengingat keduanya sendiri.
//! Satu pertanyaan tampil dalam satu waktu, dan hanya selama tabnya dilihat; yang lain menunggu gilirannya.
use crate::inti::{Inti, post};
use crate::native::Permission;
use crate::sandi;
use crate::urls::host_of;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

/// Jawaban untuk mesin web. Harus selalu dipanggil: WebKit menghentikan aplikasi yang melupakannya.
pub type Decide = Box<dyn FnOnce(bool)>;

// Nomornya sama dengan milik WebView2, supaya halaman Pengaturan tidak perlu membedakannya.
pub const MICROPHONE: i32 = 1;
pub const CAMERA: i32 = 2;
pub const LOCATION: i32 = 3;
pub const NOTICE: i32 = 4;

thread_local! {
    static WAITING: RefCell<HashMap<u32, Decide>> = RefCell::default();
}
static NEXT: AtomicU32 = AtomicU32::new(1);

pub enum What {
    Permission { origin: String, kinds: Vec<i32> },
    Password(sandi::Offer),
}

pub struct Question {
    pub id: u32,
    pub tab: u32,
    pub what: What,
}

impl Question {
    fn view(&self) -> Value {
        match &self.what {
            What::Permission { origin, kinds } => json!({ "id": self.id, "kind": "izin", "host": host_of(origin), "kinds": kinds }),
            What::Password(o) => json!({ "id": self.id, "kind": "sandi", "host": host_of(&o.origin), "user": o.user, "update": o.update }),
        }
    }
}

/// Dipanggil mesin web di utas utama saat situs meminta izin.
pub fn permission(tab: u32, origin: String, kinds: Vec<i32>, decide: Decide) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    WAITING.with_borrow_mut(|w| w.insert(id, decide));
    post(move |l| l.asked_permission(Question { id, tab, what: What::Permission { origin, kinds } }));
}

/// `None` berarti pengguna masih perlu ditanya. Satu penolakan cukup untuk menolak semuanya.
fn known(answers: &[Option<bool>]) -> Option<bool> {
    if answers.contains(&Some(false)) { Some(false) } else { answers.iter().all(|a| *a == Some(true)).then_some(true) }
}

impl Inti {
    fn decide(&mut self, id: u32, yes: bool) {
        // Setelah keadaan dilepas, karena mesin web bisa langsung memanggil balik.
        self.after.push(Box::new(move || {
            if let Some(f) = WAITING.with_borrow_mut(|w| w.remove(&id)) {
                f(yes);
            }
        }));
    }

    pub fn secret_tab(&self, tab: u32) -> Option<bool> {
        self.windows.iter().find(|w| w.tab(tab).is_some()).map(|w| w.secret)
    }

    /// Jawaban dari jendela privat hanya diperlihatkan di jendela privat.
    pub fn permissions(&self, secret: bool) -> Vec<Permission> {
        self.private_permissions.iter().filter(|_| secret).cloned().chain(self.db.permissions().unwrap_or_default()).collect()
    }

    fn asked_permission(&mut self, q: Question) {
        let What::Permission { origin, kinds } = &q.what else { return };
        let Some(secret) = self.secret_tab(q.tab).filter(|secret| !(*secret && kinds.contains(&NOTICE))) else { return self.decide(q.id, false) };
        let all = if secret { self.private_permissions.clone() } else { self.db.permissions().unwrap_or_default() };
        let answers: Vec<_> = kinds.iter().map(|k| all.iter().find(|p| p.kind == *k && p.origin == *origin).map(|p| p.allowed)).collect();
        match known(&answers) {
            Some(yes) => self.decide(q.id, yes),
            None => self.ask(q),
        }
    }

    pub fn ask_password(&mut self, tab: u32, offer: sandi::Offer) {
        // Tawaran yang lebih baru menggantikan yang belum dijawab.
        self.questions.retain(|q| q.tab != tab || !matches!(q.what, What::Password(_)));
        self.ask(Question { id: NEXT.fetch_add(1, Ordering::Relaxed), tab, what: What::Password(offer) });
    }

    fn ask(&mut self, q: Question) {
        let win = self.home(0, q.tab);
        self.questions.push(q);
        self.push(win);
    }

    /// Samakan panel di bilah sisi dengan pertanyaan milik tab yang sedang dilihat.
    pub fn show_question(&mut self, win: u32) {
        self.prune_questions();
        let Some(active) = self.win(win).map(|w| w.active) else { return };
        let now = self.questions.iter().find(|q| q.tab == active).map(|q| (q.id, q.view()));
        let Some(w) = self.win_mut(win) else { return };
        let id = now.as_ref().map(|n| n.0);
        if w.asked != id {
            w.asked = id;
            w.send("tanya", &now.map(|n| n.1));
        }
    }

    /// Buang pertanyaan dari tab yang sudah ditutup, dan izin yang diminta halaman yang sudah ditidurkan.
    pub fn prune_questions(&mut self) {
        let tab = |id: u32| self.windows.iter().find_map(|w| w.tab(id));
        let alive = |q: &Question| tab(q.tab).is_some_and(|t| t.web.is_some() || matches!(q.what, What::Password(_)));
        let gone: Vec<u32> = self.questions.iter().filter(|q| !alive(q)).map(|q| q.id).collect();
        self.drop_questions(&gone);
    }

    fn drop_questions(&mut self, ids: &[u32]) {
        for id in ids {
            self.decide(*id, false);
        }
        self.questions.retain(|q| !ids.contains(&q.id));
    }

    /// Halaman yang bertanya sudah pergi. Tawaran kata sandi justru biasanya muncul saat halaman berganti, jadi dibiarkan.
    pub fn asker_left(&mut self, tab: u32) {
        let gone: Vec<u32> = self.questions.iter().filter(|q| q.tab == tab && matches!(q.what, What::Permission { .. })).map(|q| q.id).collect();
        self.drop_questions(&gone);
    }

    /// `how` berisi ya, tidak, atau nanti.
    pub fn answer_question(&mut self, win: u32, id: u32, how: &str) {
        let Some(i) = self.questions.iter().position(|q| q.id == id) else { return };
        let q = self.questions.remove(i);
        let secret = self.secret_tab(q.tab);
        match q.what {
            What::Permission { origin, kinds } => {
                self.decide(id, how == "ya");
                for kind in kinds.into_iter().filter(|_| how != "nanti") {
                    let p = Permission { kind, origin: origin.clone(), allowed: how == "ya" };
                    if secret == Some(false) {
                        let _ = self.db.save_permission(&p);
                    } else {
                        self.private_permissions.retain(|x| x.kind != kind || x.origin != p.origin);
                        self.private_permissions.push(p);
                    }
                }
                self.refresh_pages();
            }
            What::Password(offer) => match how {
                "ya" => self.save_password(win, offer),
                "tidak" => self.never_save(&offer.origin),
                _ => {}
            },
        }
        self.push(win);
    }

    pub fn forget_permission(&mut self, kind: i32, origin: &str) {
        let _ = self.db.forget_permission(kind, origin);
        self.private_permissions.retain(|p| p.kind != kind || p.origin != origin);
        if kind == NOTICE {
            self.spread_notices();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jawaban_lama() {
        assert_eq!(known(&[Some(true), Some(true)]), Some(true));
        assert_eq!(known(&[Some(true), None]), None, "mikrofon sudah boleh, kamera belum ditanya");
        assert_eq!(known(&[None, Some(false)]), Some(false));
    }
}
