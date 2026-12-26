//! Dua halaman berdampingan, dan memindahkan tab ke jendela lain tanpa memuatnya ulang.
use crate::inti::{Inti, Tab, Win};
use crate::urls::NEW_TAB;
use tauri::Webview;

/// Dua tab yang tampil bersama. Bila tab ketiga dibuka, pasangannya tetap diingat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub left: u32,
    pub right: u32,
    /// Bagian lebar untuk halaman kiri.
    pub ratio: f64,
}

/// Jarak antara dua halaman, dan lebar tersempit yang masih berguna untuk sebuah halaman.
const GAP: f64 = 6.0;
const NARROW: f64 = 260.0;

impl Pair {
    pub fn other(&self, id: u32) -> Option<u32> {
        if id == self.left { Some(self.right) } else if id == self.right { Some(self.left) } else { None }
    }
}

/// Letak kedua halaman di area selebar `area`; kosong bila jendelanya terlalu sempit.
fn split(area: f64, ratio: f64) -> Option<(f64, f64)> {
    let room = area - GAP;
    (room >= NARROW * 2.0).then(|| {
        let left = (room * ratio).round().clamp(NARROW, room - NARROW);
        (left, room - left)
    })
}

impl Win {
    /// Tab yang tampil di samping tab aktif.
    pub fn partner(&self) -> Option<&Tab> {
        self.tab(self.pair?.other(self.active)?)
    }

    /// Sedang dilihat pengguna, jadi tidak boleh ditidurkan.
    pub fn seen(&self, id: u32) -> bool {
        id == self.active || self.partner().is_some_and(|t| t.id == id)
    }

    /// Halaman yang tampil beserta posisi kiri dan lebarnya, di area yang mulai dari `side`.
    pub fn panes(&self, side: f64, width: f64) -> Vec<(Webview, f64, f64)> {
        let whole = |t: &Tab| if t.problem.is_none() { self.view_of(t).cloned() } else { None };
        let Some(now) = self.current().and_then(whole) else { return vec![] };
        let area = width - side;
        // Satu halaman internal hanya punya satu webview, jadi tidak bisa berada di dua sisi.
        let mate = self.partner().filter(|_| !self.theatre).and_then(whole).filter(|m| m.label() != now.label());
        match (mate, self.pair.and_then(|p| Some((p, split(area, p.ratio)?)))) {
            (Some(mate), Some((p, (l, r)))) => {
                let (a, b) = if p.left == self.active { (now, mate) } else { (mate, now) };
                vec![(a, side, l), (b, side + l + GAP, r)]
            }
            _ => vec![(now, side, area)],
        }
    }
}

impl Inti {
    /// Jendela tempat sebuah tab berada sekarang; tab bisa saja sudah dipindahkan sejak webview-nya dibuat.
    pub fn home(&self, win: u32, tab: u32) -> u32 {
        if self.win(win).is_some_and(|w| w.tab(tab).is_some()) {
            return win;
        }
        self.windows.iter().find(|w| w.tab(tab).is_some()).map_or(win, |w| w.id)
    }

    /// Belah layar dengan tab baru di kanan, atau kembali ke satu halaman.
    pub fn toggle_split(&mut self, win: u32) {
        let Some(w) = self.win_mut(win) else { return };
        let me = w.active;
        if w.partner().is_some() {
            return self.split_end(win);
        }
        if w.on_start() {
            // Halaman tab baru memilih pasangannya sendiri: tab yang terakhir dilihat.
            let last = w.tabs.iter().filter(|t| t.id != me && t.page() != Some("tab-baru")).max_by_key(|t| t.seen).map(|t| t.id);
            if let Some(last) = last {
                self.pair_up(win, last, me, me);
            }
        } else if let Some(new) = self.open(win, NEW_TAB, true, Some(me)) {
            // Baru ditampilkan setelah berpasangan. Bila halaman kiri sempat disembunyikan, Windows mengembalikan
            // fokus ke sana begitu ia tampil lagi, dan perintah berikutnya jatuh ke sisi yang salah.
            self.pair_up(win, me, new, new);
        }
    }

    /// Tampilkan sebuah tab di samping tab aktif.
    pub fn split_with(&mut self, win: u32, id: u32) {
        let Some(w) = self.win(win) else { return };
        let me = w.active;
        // Satu halaman internal hanya punya satu webview per jendela.
        let same = matches!((w.current().and_then(Tab::page), w.tab(id).and_then(Tab::page)), (Some(a), Some(b)) if a == b);
        if me != id && !same {
            self.pair_up(win, me, id, me);
        }
    }

    fn pair_up(&mut self, win: u32, left: u32, right: u32, active: u32) {
        let Some(w) = self.win_mut(win) else { return };
        w.pair = Some(Pair { left, right, ratio: 0.5 });
        self.activate(win, active);
    }

    pub fn split_ratio(&mut self, win: u32, ratio: f64) {
        if let Some(w) = self.win_mut(win)
            && let Some(p) = &mut w.pair
        {
            p.ratio = ratio.clamp(0.2, 0.8);
            w.layout();
        }
        self.push(win);
    }

    pub fn split_end(&mut self, win: u32) {
        if let Some(w) = self.win_mut(win) {
            w.pair = None;
            w.layout();
        }
        self.push(win);
    }

    pub fn split_swap(&mut self, win: u32) {
        if let Some(w) = self.win_mut(win) {
            w.pair = w.pair.map(|p| Pair { left: p.right, right: p.left, ratio: 1.0 - p.ratio });
            w.layout();
        }
        self.push(win);
    }

    /// Pengguna mengeklik halaman di sebelah; tab itulah yang sekarang diperintah bilah sisi.
    pub fn pane_focused(&mut self, win: u32, id: u32) {
        let win = self.home(win, id);
        let Some(w) = self.win_mut(win) else { return };
        if w.partner().is_some_and(|t| t.id == id && t.problem.is_none()) && !w.theatre {
            #[cfg(feature = "uji")]
            eprintln!("fokus memindahkan perintah dari tab {} ke tab {id}", w.active);
            w.active = id;
            self.push(win);
        }
    }

    #[cfg(target_os = "macos")]
    pub fn refocus(&mut self, win: u32) {
        let clicked = self.win(win).and_then(Win::partner).and_then(|t| Some((t.id, t.web.as_ref()?))).filter(|(_, v)| crate::native::focused(v));
        if let Some(id) = clicked.map(|c| c.0) {
            self.pane_focused(win, id);
        }
    }

    /// Pindahkan tab ke jendela lain, atau ke jendela baru bila `to` kosong. Halamannya tidak dimuat ulang.
    pub fn move_to(&mut self, win: u32, id: u32, to: Option<u32>) {
        let Some(w) = self.win(win).filter(|w| w.tab(id).is_some()) else { return };
        let (secret, alone) = (w.secret, w.tabs.len() == 1);
        // Tab privat tidak boleh tercampur dengan tab biasa.
        if to.is_some_and(|t| t == win || self.win(t).is_none_or(|x| x.secret != secret)) || (to.is_none() && alone) {
            return;
        }
        let Some(target) = to.or_else(|| self.open_window(secret, None, &[])) else { return };
        let empty = self.win(target).filter(|_| to.is_none()).map(|w| w.active);
        let Some(there) = self.win(target).map(|w| w.window.clone()) else { return };
        let Some(view) = self.win(win).and_then(|w| w.tab(id)).map(|t| t.web.clone()) else { return };
        if let Some(v) = &view {
            if let Err(e) = v.reparent(&there) {
                eprintln!("tab gagal dipindahkan: {e}");
                return;
            }
            if let Some(w) = self.win_mut(win) {
                w.forget_place(v);
            }
        }
        let Some(mut t) = self.take_out(win, id) else { return };
        t.opener = None;
        let Some(w) = self.win_mut(target) else { return };
        let at = if t.pinned { w.tabs.iter().filter(|t| t.pinned).count() } else { w.tabs.len() };
        w.tabs.insert(at, t);
        w.regroup();
        self.activate(target, id);
        if let Some(e) = empty {
            self.close(target, e);
        }
        let _ = there.unminimize();
        let _ = there.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letak_dua_halaman() {
        assert_eq!(split(1006.0, 0.5), Some((500.0, 500.0)));
        assert_eq!(split(1006.0, 0.1), Some((NARROW, 1000.0 - NARROW)), "tidak ada yang terlalu sempit");
        assert_eq!(split(500.0, 0.5), None, "jendela sempit hanya menampilkan satu");
        let p = Pair { left: 1, right: 2, ratio: 0.5 };
        assert_eq!((p.other(1), p.other(2), p.other(3)), (Some(2), Some(1), None));
    }
}
