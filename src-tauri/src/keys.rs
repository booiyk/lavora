//! Semua pintasan papan ketik: bawaannya, pengganti pilihan pengguna, dan tulisan yang tampil di menu.
//! Di Windows dan Linux ketikan dicocokkan di sini; di Mac oleh bilah menu.
use std::collections::BTreeMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub type Changes = BTreeMap<String, String>;

/// Perintah, namanya di Pengaturan, pintasan di Mac, dan pintasan di sistem lain.
pub const ALL: [(&str, &str, &str, &str); 38] = [
    ("tab-baru", "Tab baru", "Cmd+T", "Ctrl+T"),
    ("tutup-tab", "Tutup tab", "Cmd+W", "Ctrl+W"),
    ("buka-lagi", "Buka lagi tab yang ditutup", "Cmd+Shift+T", "Ctrl+Shift+T"),
    ("tab-berikut", "Tab berikutnya", "Ctrl+Tab", "Ctrl+Tab"),
    ("tab-sebelum", "Tab sebelumnya", "Ctrl+Shift+Tab", "Ctrl+Shift+Tab"),
    ("cari-tab", "Cari tab", "Cmd+Shift+A", "Ctrl+Shift+A"),
    ("sematkan", "Sematkan atau lepas tab", "", ""),
    ("duplikat", "Duplikat tab", "", ""),
    ("kelompokkan", "Kelompokkan tab menurut situs", "", ""),
    ("tidurkan", "Tidurkan semua tab lain", "", ""),
    ("jendela-baru", "Jendela baru", "Cmd+N", "Ctrl+N"),
    ("jendela-privat", "Jendela privat baru", "Cmd+Shift+N", "Ctrl+Shift+N"),
    ("tutup-jendela", "Tutup jendela", "Cmd+Shift+W", "Ctrl+Shift+W"),
    ("alamat", "Buka alamat", "Cmd+L", "Ctrl+L"),
    ("kembali", "Kembali", "Cmd+[", "Alt+Left"),
    ("maju", "Maju", "Cmd+]", "Alt+Right"),
    ("muat-ulang", "Muat ulang", "Cmd+R", "Ctrl+R"),
    ("belah", "Dua halaman berdampingan", "Cmd+Shift+E", "Ctrl+Shift+E"),
    ("mode-baca", "Mode baca", "Cmd+Shift+R", "F9"),
    ("mengambang", "Video mengambang", "Cmd+Shift+P", "Alt+P"),
    ("tangkap", "Tangkap layar", "Cmd+Shift+S", "Ctrl+Shift+S"),
    ("tangkap-semua", "Tangkap seluruh halaman", "", ""),
    ("terjemahkan", "Terjemahkan halaman", "", ""),
    ("temukan", "Temukan di halaman", "Cmd+F", "Ctrl+F"),
    ("cetak", "Cetak", "Cmd+P", "Ctrl+P"),
    ("perbesar", "Perbesar", "Cmd+=", "Ctrl+="),
    ("perkecil", "Perkecil", "Cmd+-", "Ctrl+-"),
    ("ukuran-asli", "Ukuran asli", "Cmd+0", "Ctrl+0"),
    ("ciutkan", "Ciutkan atau lebarkan bilah", "Cmd+Shift+B", "Ctrl+Shift+B"),
    ("layar-penuh", "Layar penuh", "", "F11"),
    ("tandai", "Tandai halaman ini", "Cmd+D", "Ctrl+D"),
    ("penanda", "Kelola penanda", "Cmd+Shift+O", "Ctrl+Shift+O"),
    ("riwayat", "Riwayat", "Cmd+Y", "Ctrl+H"),
    ("unduhan", "Unduhan", "Cmd+Alt+L", "Ctrl+J"),
    ("hapus-data", "Hapus data penjelajahan", "Cmd+Shift+Backspace", "Ctrl+Shift+Delete"),
    ("pengaturan", "Pengaturan", "Cmd+,", "Ctrl+,"),
    ("terminal", "Terminal", "Ctrl+`", "Ctrl+`"),
    ("alat-pengembang", "Alat pengembang", "Cmd+Alt+I", "Ctrl+Shift+I"),
];

static CHANGES: RwLock<Changes> = RwLock::new(Changes::new());
/// Pengguna sedang menekan pintasan baru di Pengaturan, jadi ketikannya tidak boleh dijalankan.
static LISTENING: AtomicBool = AtomicBool::new(false);

pub fn set(changes: &Changes) {
    CHANGES.write().unwrap_or_else(|e| e.into_inner()).clone_from(changes);
}

pub fn listen(on: bool) {
    LISTENING.store(on, Ordering::Relaxed);
}

fn default(cmd: &str) -> &'static str {
    ALL.iter().find(|c| c.0 == cmd).map_or("", |c| if cfg!(target_os = "macos") { c.2 } else { c.3 })
}

fn now(cmd: &str, changes: &Changes) -> String {
    changes.get(cmd).cloned().unwrap_or_else(|| default(cmd).into())
}

/// Pintasan yang berlaku untuk sebuah perintah; kosong berarti tidak ada.
pub fn shown(cmd: &str) -> String {
    if LISTENING.load(Ordering::Relaxed) {
        return String::new();
    }
    now(cmd, &CHANGES.read().unwrap_or_else(|e| e.into_inner()))
}

/// Harus memakai Ctrl, Alt, atau Cmd, kecuali tombol F. Ctrl+Alt adalah AltGr di Windows, jadi tidak dipakai.
fn usable(accel: &str) -> bool {
    let mut part: Vec<&str> = accel.split('+').collect();
    let Some(key) = part.pop() else { return false };
    let function = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
    let plain = key.len() == 1 && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let main = part.iter().any(|m| ["Ctrl", "Cmd", "Alt"].contains(m));
    let known = part.iter().all(|m| ["Ctrl", "Cmd", "Alt", "Shift"].contains(m));
    let alt_gr = cfg!(not(target_os = "macos")) && part.contains(&"Ctrl") && part.contains(&"Alt");
    known && !alt_gr && (function || (plain && main))
}

pub fn valid(changes: &Changes) -> bool {
    changes.iter().all(|(cmd, accel)| ALL.iter().any(|c| c.0 == cmd) && (accel.is_empty() || usable(accel) || accel == default(cmd)))
}

/// Ganti pintasan sebuah perintah. Perintah lain yang memakainya kehilangan pintasan itu. `None` mengembalikan bawaannya.
pub fn changed(changes: &Changes, cmd: &str, accel: Option<&str>) -> Changes {
    let mut all = changes.clone();
    let accel = accel.map_or_else(|| default(cmd).to_string(), String::from);
    if !accel.is_empty() {
        for (other, ..) in ALL.iter().filter(|c| c.0 != cmd && now(c.0, changes) == accel) {
            all.insert((*other).into(), String::new());
        }
    }
    all.insert(cmd.into(), accel);
    all.retain(|c, a| a != default(c));
    all
}

#[cfg(any(test, not(target_os = "macos")))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// `key` berupa huruf kecil, angka, atau nama tombol seperti "tab" dan "f5".
/// Di dalam terminal hanya pintasan yang tidak dipakai shell yang ditangkap.
#[cfg(not(target_os = "macos"))]
pub fn command(key: &str, m: Mods, terminal: bool) -> Option<&'static str> {
    if LISTENING.load(Ordering::Relaxed) || key.is_empty() {
        return None;
    }
    if terminal && let Some(own) = in_terminal(key, m) {
        return own;
    }
    find(key, m, &CHANGES.read().unwrap_or_else(|e| e.into_inner()))
}

/// `Some(None)` berarti ketikan ini milik shell; `None` berarti pintasan biasa berlaku.
#[cfg(any(test, not(target_os = "macos")))]
fn in_terminal(key: &str, m: Mods) -> Option<Option<&'static str>> {
    match (m.ctrl, m.shift, m.alt, key) {
        // Kebiasaan di terminal lain: Ctrl+Shift+W menutup tabnya saja, bukan jendelanya.
        (true, true, false, "w") => Some(Some("tutup-tab")),
        (true, true, false, "t") => Some(Some("terminal")),
        // Ctrl+F milik shell, jadi pencarian memakai Shift, seperti di Windows Terminal.
        (true, true, false, "f") => Some(Some("temukan")),
        (true, true, false, "c" | "v") => Some(None),
        (true, true, false, _) | (false, false, false, "f11" | "f12") => None,
        (true, false, false, "tab" | "pageup" | "pagedown" | "`" | "," | "+" | "=" | "-") => None,
        (true, false, false, d) if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => None,
        _ => Some(None),
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn find(key: &str, m: Mods, changes: &Changes) -> Option<&'static str> {
    const TABS: [&str; 9] = ["tab-1", "tab-2", "tab-3", "tab-4", "tab-5", "tab-6", "tab-7", "tab-8", "tab-9"];
    if !(m.ctrl || m.alt || key.starts_with('f') && key.len() > 1) {
        return None; // mengetik biasa
    }
    let mut accel = String::new();
    for (on, name) in [(m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
        accel.push_str(if on { name } else { "" });
    }
    accel.extend(key.chars().next().map(|c| c.to_ascii_uppercase()));
    accel.push_str(key.get(1..).unwrap_or_default());
    if let Some(c) = ALL.iter().find(|c| changes.get(c.0) == Some(&accel)) {
        return Some(c.0);
    }
    if let Some(c) = ALL.iter().find(|c| c.3 == accel && !changes.contains_key(c.0)) {
        return Some(c.0);
    }
    // Tombol kedua yang sudah menjadi kebiasaan di peramban lain; tidak tampil di Pengaturan.
    Some(match (m.ctrl, m.shift, m.alt, key) {
        (false, false, true, "d") | (false, false, false, "f6") => "alamat",
        (true, false, false, "f4") => "tutup-tab",
        (true, true, false, "r") | (_, false, false, "f5") => "muat-ulang",
        (true, _, false, "+" | "=") => "perbesar",
        (false, false, false, "f12") => "alat-pengembang",
        (true, false, false, "pagedown") => "tab-berikut",
        (true, false, false, "pageup") => "tab-sebelum",
        (true, false, false, d) if d.len() == 1 && ("1"..="9").contains(&d) => TABS[usize::from(d.as_bytes()[0] - b'1')],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pintasan() {
        let c = Mods { ctrl: true, ..Default::default() };
        let get = |k: &str, m| find(k, m, &Changes::new());
        assert_eq!(get("t", c), Some("tab-baru"));
        assert_eq!(get("t", Mods { shift: true, ..c }), Some("buka-lagi"));
        assert_eq!(get("tab", c), Some("tab-berikut"));
        assert_eq!(get("9", c), Some("tab-9"));
        assert_eq!(get("0", c), Some("ukuran-asli"));
        assert_eq!(get("left", Mods { alt: true, ..Default::default() }), Some("kembali"));
        assert_eq!(get("f9", Mods::default()), Some("mode-baca"));
        assert_eq!(get("t", Mods::default()), None, "mengetik biasa tidak ditangkap");
        assert_eq!(get("f", Mods::default()), None, "huruf f bukan tombol F");
        assert_eq!(get("a", c), None, "Ctrl+A milik halaman");
        assert_eq!(get("c", c), None);
    }

    #[test]
    fn pintasan_di_terminal() {
        let c = Mods { ctrl: true, ..Default::default() };
        let cs = Mods { shift: true, ..c };
        for k in ["w", "c", "r", "l", "t", "d"] {
            assert_eq!(in_terminal(k, c), Some(None), "Ctrl+{k} milik shell");
        }
        assert_eq!(in_terminal("left", Mods { alt: true, ..Default::default() }), Some(None));
        assert_eq!(in_terminal("w", cs), Some(Some("tutup-tab")));
        assert_eq!(in_terminal("f", cs), Some(Some("temukan")));
        assert_eq!((in_terminal("tab", c), in_terminal("`", c), in_terminal("a", cs)), (None, None, None));
        assert_eq!(find("`", c, &Changes::new()), Some("terminal"));
    }

    #[test]
    fn pintasan_pengguna() {
        let mine = changed(&Changes::new(), "cetak", Some(default("tandai")));
        // Di Mac pintasannya ditangani menu, bukan `find`.
        if cfg!(not(target_os = "macos")) {
            let c = Mods { ctrl: true, ..Default::default() };
            assert_eq!(find("d", c, &mine), Some("cetak"));
            assert_eq!(find("p", c, &mine), None, "pintasan lamanya dilepas");
        }
        assert_eq!(mine.get("tandai").map(String::as_str), Some(""), "yang bentrok kehilangan pintasannya");
        let back = changed(&changed(&mine, "cetak", None), "tandai", None);
        assert!(back.is_empty(), "{back:?}");
        assert!(valid(&mine));
        for bad in ["D", "Shift+D", "Ctrl+", "Ctrl+é", "F13", ""] {
            assert_eq!(usable(bad), false, "{bad}");
        }
        // Di Windows Ctrl+Alt sama dengan AltGr, yang dipakai untuk mengetik huruf.
        assert_eq!(usable("Ctrl+Alt+D"), cfg!(target_os = "macos"));
        assert!(usable("F2") && usable("Ctrl+Shift+7") && usable("Alt+P"));
    }
}
