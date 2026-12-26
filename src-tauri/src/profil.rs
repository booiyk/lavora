//! Profil terpisah, misalnya Pribadi dan Kerja. Tiap profil adalah Lavora sendiri dengan pengenal aplikasi sendiri,
//! sehingga cookie, riwayat, penanda, dan pengaturannya tidak pernah bercampur. Profil yang tidak dibuka tidak memakai memori.
use crate::settings::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FLAG: &str = "--profil=";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// "p2", "p3", dan seterusnya; profil pertama tidak ditulis di sini.
    pub id: String,
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Nomor terakhir yang pernah dipakai. Tidak pernah dipakai ulang, supaya profil baru tidak mewarisi sisa data.
    last: u32,
    profiles: Vec<Profile>,
}

struct Here {
    id: String,
    /// Folder data profil pertama, tempat daftar profil disimpan.
    root: PathBuf,
    /// Dipegang selama profil ini terbuka, supaya ia tidak bisa dihapus dari profil lain.
    _lock: Option<File>,
}
static HERE: OnceLock<Here> = OnceLock::new();

/// Pengenal aman dipakai sebagai nama folder dan bagian pengenal aplikasi.
fn safe(id: &str) -> bool {
    id.strip_prefix('p').is_some_and(|n| !n.is_empty() && n.len() <= 6 && n.chars().all(|c| c.is_ascii_digit()))
}

/// Profil yang diminta di baris perintah; kosong berarti profil pertama.
pub fn asked() -> String {
    std::env::args().skip(1).find_map(|a| a.strip_prefix(FLAG).filter(|id| safe(id)).map(String::from)).unwrap_or_default()
}

/// Ganti pengenal aplikasi sebelum Tauri memakainya untuk folder data, webview, dan pencegah peluncuran ganda.
pub fn identify(identifier: &mut String) {
    // Kuki di Windows dan pencegah peluncuran ganda memakai pengenal ini. Uji tidak boleh menyentuh Lavora yang terpasang.
    if cfg!(all(feature = "uji", not(target_os = "linux"))) {
        identifier.push_str(".uji");
    }
    let id = asked();
    if !id.is_empty() {
        *identifier = format!("{identifier}.{id}");
    }
}

/// Folder data profil lain: bersebelahan dengan folder profil pertama.
fn folder(root: &Path, id: &str) -> PathBuf {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    root.with_file_name(format!("{name}.{id}"))
}

/// `dir` adalah folder data profil yang sedang dibuka.
pub fn open(dir: &Path) {
    let id = asked();
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let root = name.strip_suffix(&format!(".{id}")).filter(|_| !id.is_empty()).map_or_else(|| dir.to_path_buf(), |base| dir.with_file_name(base));
    let _ = HERE.set(Here { id, root, _lock: lock(dir) });
}

fn lock(dir: &Path) -> Option<File> {
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("terbuka")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

fn file() -> Option<PathBuf> {
    HERE.get().map(|h| h.root.join("profil.json"))
}

fn saved() -> Saved {
    let mut s: Saved = file().and_then(|f| read_json(&f)).unwrap_or_default();
    s.profiles.retain(|p| safe(&p.id));
    s
}

/// Profil selain yang pertama.
pub fn list() -> Vec<Profile> {
    saved().profiles
}

/// Apakah profil ini masih ada di daftar?
#[cfg(not(windows))]
pub fn known(id: &str) -> bool {
    id.is_empty() || list().iter().any(|p| p.id == id)
}

pub fn here() -> &'static str {
    HERE.get().map_or("", |h| h.id.as_str())
}

/// Nama profil yang sedang dibuka; kosong untuk profil pertama.
pub fn name() -> String {
    let id = here();
    if id.is_empty() { String::new() } else { list().into_iter().find(|p| p.id == id).map_or_else(|| id.into(), |p| p.name) }
}

pub fn title() -> String {
    match name() {
        n if n.is_empty() => "Lavora".into(),
        n => format!("Lavora ({n})"),
    }
}

/// WKWebView menyimpan data per aplikasi, bukan per pengenal Tauri, jadi di Mac profil perlu penyimpanan bernomor sendiri.
#[cfg(target_os = "macos")]
pub fn store() -> Option<[u8; 16]> {
    store_of(here())
}

#[cfg(target_os = "macos")]
fn store_of(id: &str) -> Option<[u8; 16]> {
    let n: u32 = id.strip_prefix('p')?.parse().ok()?;
    let mut id = *b"Lavora prof.0000";
    id[12..].copy_from_slice(&n.to_be_bytes());
    Some(id)
}

/// Penyimpanan terpisah baru ada sejak macOS 14.
pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 14;
    #[cfg(not(target_os = "macos"))]
    true
}

/// Tambahkan profil dan kembalikan pengenalnya.
pub fn add(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(30).collect();
    let mut all = saved();
    if name.is_empty() || all.profiles.len() >= 12 {
        return None;
    }
    all.last = all.last.max(1) + 1;
    let id = format!("p{}", all.last);
    all.profiles.push(Profile { id: id.clone(), name });
    write_json(&file()?, &all);
    Some(id)
}

/// Buka profil sebagai Lavora tersendiri. Bila sudah terbuka, jendelanya yang dimunculkan.
pub fn launch(id: &str, extra: Option<String>) {
    if !(id.is_empty() || safe(id)) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(target_os = "macos")]
    let mut c = {
        // Lavora.app/Contents/MacOS/lavora
        let bundle = exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app"));
        let mut c = std::process::Command::new(if bundle.is_some() { Path::new("/usr/bin/open") } else { &exe });
        if let Some(b) = bundle {
            c.args(["-n", "-a"]).arg(b).arg("--args");
        }
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut c = std::process::Command::new(exe);
    if !id.is_empty() {
        c.arg(format!("{FLAG}{id}"));
    }
    c.args(extra);
    match c.spawn() {
        // Tunggu di utas lain supaya prosesnya tidak menjadi zombi.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("profil gagal dibuka: {e}"),
    }
}

/// Hapus profil beserta seluruh datanya. Mengembalikan pesan bila tidak bisa.
pub fn delete(app: &tauri::AppHandle, id: &str) -> Option<&'static str> {
    use tauri::Manager;
    let here = HERE.get()?;
    if !safe(id) || id == here.id {
        return Some("Profil yang sedang dipakai tidak bisa dihapus.");
    }
    let dir = folder(&here.root, id);
    if dir.is_dir() && lock(&dir).is_none() {
        return Some("Tutup dulu semua jendela profil itu, lalu coba lagi.");
    }
    let mut all = saved();
    all.profiles.retain(|p| p.id != id);
    write_json(&file()?, &all);
    // Pengenal profil ini sendiri mungkin sudah berakhiran nomornya; folder profil lain dihitung dari profil pertama.
    let base = |d: PathBuf| match d.file_name().map(|n| n.to_string_lossy().into_owned()) {
        Some(n) if !here.id.is_empty() => d.with_file_name(n.strip_suffix(&format!(".{}", here.id)).unwrap_or(&n)),
        _ => d,
    };
    #[cfg(target_os = "macos")]
    if let Some(store) = store_of(id) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { app.remove_profile(store).await });
    }
    let mut left = false;
    let mut gone = vec![dir];
    let path = app.path();
    gone.extend([path.app_local_data_dir(), path.app_cache_dir()].into_iter().flatten().map(|d| folder(&base(d), id)));
    for d in gone {
        if d.exists()
            && let Err(e) = std::fs::remove_dir_all(&d)
        {
            eprintln!("sisa profil di {} belum terhapus: {e}", d.display());
            left = true;
        }
    }
    left.then_some("Profil sudah dihapus, tetapi sebagian berkasnya masih dipakai sistem dan tertinggal di komputer ini.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pengenal_aman() {
        assert!(safe("p2") && safe("p120"));
        for bad in ["", "p", "../x", "p2/..", "P2", "p1234567", "2"] {
            assert!(!safe(bad), "{bad}");
        }
        assert_eq!(folder(Path::new("/d/id.lavora.browser"), "p2"), Path::new("/d/id.lavora.browser.p2"));
    }
}
