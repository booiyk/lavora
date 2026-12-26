use crate::db::{Download, now};
use crate::hemat;
use crate::native::{self, Progress, Steer};
use crate::inti::{Inti, post};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::webview::DownloadEvent;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

/// Berkas yang bisa menjalankan program; dibuka hanya setelah pengguna memastikannya.
const RUNNABLE: [&str; 27] = [
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "app", "pkg", "dmg", "command", "sh",
    "terminal", "workflow", "appimage", "deb", "rpm", "msix", "appx",
];

/// Folder pilihan pengguna. Dibaca dari dalam peristiwa mesin web, saat keadaan utama mungkin sedang dipakai.
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn set_dir(dir: &str) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(PathBuf::from(dir)).filter(|_| !dir.is_empty());
}

/// Tempat berkas buatan Lavora sendiri, seperti tangkapan layar.
pub fn dir(app: &tauri::AppHandle) -> PathBuf {
    use tauri::Manager;
    let chosen = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|d| d.is_dir());
    chosen.or_else(|| app.path().download_dir().ok()).unwrap_or_else(std::env::temp_dir)
}

static BUSY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// "laporan.pdf" menjadi "laporan (1).pdf" bila sudah ada di folder atau sedang diunduh.
pub fn unique(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let clean: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches(['.', ' ']);
    let clean = if clean.is_empty() { "unduhan" } else { clean };
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (clean, String::new()),
    };
    (0..).map(|n| dir.join(if n == 0 { clean.to_string() } else { format!("{stem} ({n}){ext}") })).find(|p| !taken(p)).expect("selalu ada nama yang bebas")
}

/// Tempat berkas selama belum lengkap. WebKit di Mac langsung menulis ke tujuannya, sehingga berkas yang terputus
/// tampak seperti berkas jadi. Mesin web di Windows dan Linux sudah membedakan namanya sendiri.
#[cfg(target_os = "macos")]
pub fn partial(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".unduhan");
    name.into()
}

/// Berkas yang lengkap mendapat namanya, dan yang tidak lengkap dibuang.
#[cfg(target_os = "macos")]
fn settle(d: &mut Download, success: bool) -> bool {
    let (path, from) = (PathBuf::from(&d.path), partial(Path::new(&d.path)));
    if !success {
        let _ = std::fs::remove_file(from);
        return false;
    }
    // Nama itu bisa saja terpakai selama unduhannya berjalan.
    let to = unique(path.parent().unwrap_or(Path::new("")), &d.name, Path::exists);
    let moved = std::fs::rename(from, &to).is_ok();
    if moved {
        d.name = to.file_name().unwrap_or_default().to_string_lossy().into();
        d.path = to.to_string_lossy().into();
    }
    moved
}

/// Unduhan yang terputus karena Lavora ditutup tidak bisa dilanjutkan, jadi sisanya juga tidak berguna.
#[cfg(target_os = "macos")]
pub fn sweep(all: &[Download]) {
    for d in all.iter().filter(|d| d.state == "progress") {
        let _ = std::fs::remove_file(partial(Path::new(&d.path)));
    }
}

/// Dipanggil mesin web, bukan antarmuka. `label` berbentuk `web-<jendela>-<tab>-<nomor>`.
pub fn event(label: &str, secret: bool, e: DownloadEvent) -> bool {
    match e {
        DownloadEvent::Requested { url, destination } => {
            let name = destination.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // Folder di diska lepas bisa saja sedang tidak ada; pakai folder bawaan.
            let chosen = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|d| d.is_dir());
            let dir = chosen.or_else(|| destination.parent().map(Path::to_path_buf)).unwrap_or_default();
            let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
            let busy = busy.get_or_insert_default();
            let path = unique(&dir, &name, |p| p.exists() || busy.contains(p));
            busy.insert(path.clone());
            destination.clone_from(&path);
            #[cfg(target_os = "macos")]
            {
                destination.clone_from(&partial(&path));
                // Sisa dari Lavora yang berhenti mendadak; WebKit tidak mau menimpa berkas yang sudah ada.
                let _ = std::fs::remove_file(&destination);
            }
            let tab: Vec<u32> = label.split('-').filter_map(|p| p.parse().ok()).collect();
            let shell = label.starts_with("sisi-");
            let is_tab = shell || label.starts_with("web-");
            let url = url.to_string();
            native::destined(secret, &url, &path);
            post(move |l| {
                l.download_started(secret, url, &path);
                let active = tab.first().and_then(|w| l.win(*w)).map(|w| w.active).filter(|_| shell);
                if let Some(from) = active.or(tab.get(1).copied()).filter(|_| is_tab) {
                    l.fetching.push((path.to_string_lossy().into(), from));
                }
                if let (true, Some(win), Some(tab)) = (is_tab, tab.first(), active.or(tab.get(1).copied())) {
                    l.became_download(*win, tab);
                }
            });
        }
        DownloadEvent::Finished { url, path, success } => {
            let url = url.to_string();
            post(move |l| l.download_finished(secret, &url, path, success));
        }
        _ => {}
    }
    true
}

impl Inti {
    pub fn downloads(&self, secret: bool) -> Vec<Download> {
        let mut all = if secret { self.private_downloads.clone() } else { vec![] };
        all.extend(self.db.downloads().unwrap_or_default());
        all
    }

    /// Daftar untuk halaman unduhan, lengkap dengan kemajuan yang sedang berjalan.
    pub fn downloads_view(&self, secret: bool) -> Vec<serde_json::Value> {
        let all = self.downloads(secret);
        all.iter()
            .map(|d| {
                let mut v = serde_json::json!(d);
                if d.state == "progress" {
                    let p = native::progress(&d.url, &d.path);
                    v["canCancel"] = p.is_some().into();
                    let p = p.unwrap_or_default();
                    v["received"] = p.received.max(d.received).into();
                    v["total"] = p.total.into();
                    v["paused"] = p.paused.into();
                    v["canPause"] = p.can_pause.into();
                }
                v
            })
            .collect()
    }

    fn save(&mut self, d: &Download) {
        if d.id > 0 {
            let _ = self.db.save_download(d);
        } else if let Some(old) = self.private_downloads.iter_mut().find(|x| x.id == d.id) {
            old.clone_from(d);
        }
    }

    /// Catat berkas di daftar unduhan. Yang berasal dari jendela privat hanya diingat di memori.
    pub fn add_file(&mut self, secret: bool, mut d: Download) {
        if secret {
            d.id = -i64::from(self.id());
            self.private_downloads.insert(0, d);
        } else {
            let _ = self.db.add_download(&d);
        }
        self.everywhere();
    }

    fn download_started(&mut self, secret: bool, url: String, path: &Path) {
        let d = Download {
            id: 0, url, path: path.to_string_lossy().into(), name: path.file_name().unwrap_or_default().to_string_lossy().into(), received: 0,
            state: "progress".into(), started: now(),
        };
        if let Some(w) = self.windows.iter().rev().find(|w| w.secret == secret) {
            self.toast(w.id, "download", &format!("Mengunduh {}", d.name), Some("lavora://unduhan/"));
        }
        self.add_file(secret, d);
    }

    pub fn download_finished(&mut self, secret: bool, url: &str, path: Option<PathBuf>, success: bool) {
        // Bila berkasnya tidak disebut, yang paling lama berjalan dari alamat itu dianggap selesai dulu.
        let path = path.map(|p| p.to_string_lossy().into_owned());
        let all = self.downloads(secret);
        let mut waiting = all.iter().rev().filter(|d| d.state == "progress" && d.url == url && (d.id < 0) == secret);
        let paused = |d: &Download| path.is_none() && native::progress(&d.url, &d.path).is_some_and(|p| p.paused);
        let Some(mut d) = waiting.find(|d| !paused(d) && path.as_ref().is_none_or(|p| *p == d.path)).cloned() else { return };
        if let Some(set) = BUSY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            set.remove(Path::new(&d.path));
        }
        hemat::release(self, &d.path);
        if let Some(p) = path {
            d.name = Path::new(&p).file_name().unwrap_or_default().to_string_lossy().into();
            d.path = p;
        }
        #[cfg(target_os = "macos")]
        let success = settle(&mut d, success);
        d.received = std::fs::metadata(&d.path).map_or(d.received, |m| m.len() as i64);
        d.state = if success { "done" } else { "failed" }.into();
        self.save(&d);
        self.everywhere();
    }

    /// Mesin web tidak melaporkan kemajuan, jadi ukurannya dibaca dari berkas yang sedang ditulis.
    pub fn measure_downloads(&mut self) {
        let mut changed = false;
        for mut d in self.downloads(true).into_iter().filter(|d| d.state == "progress") {
            if let Some(Progress { received, .. }) = native::progress(&d.url, &d.path) {
                if received != d.received {
                    d.received = received;
                    self.save(&d);
                    changed = true;
                }
                continue;
            }
            let size = ["", ".crdownload", ".download", ".wkdownload"].iter().find_map(|s| std::fs::metadata(format!("{}{s}", d.path)).ok()).map_or(0, |m| m.len() as i64);
            if size > d.received {
                d.received = size;
                self.save(&d);
                changed = true;
            }
        }
        if changed {
            self.refresh_pages();
        }
    }

    /// Mengembalikan pesan bila tindakannya tidak bisa dilakukan.
    pub fn download_action(&mut self, win: u32, id: i64, action: &str, secret: bool) -> Option<&'static str> {
        let mut d = self.downloads(secret).into_iter().find(|d| d.id == id)?;
        match action {
            "pause" | "resume" => {
                let done = native::steer(&d.url, &d.path, if action == "pause" { Steer::Pause } else { Steer::Resume });
                self.refresh_pages();
                let failed = if action == "pause" { "Unduhan ini tidak bisa dijeda." } else { "Buka sebuah situs dulu, lalu tekan Lanjutkan lagi." };
                return (!done).then_some(failed);
            }
            "cancel" => {
                // Statusnya diganti lebih dulu, supaya kabar "gagal" dari mesin web tidak menimpanya.
                d.state = "cancelled".into();
                self.save(&d);
                let done = native::steer(&d.url, &d.path, Steer::Cancel);
                if let Some(set) = BUSY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    set.remove(Path::new(&d.path));
                }
                hemat::release(self, &d.path);
                self.everywhere();
                return (!done).then_some("Unduhan ini sudah tidak bisa dibatalkan.");
            }
            "retry" => {
                let tab = self.open(win, &d.url, true, None)?;
                self.wake(win, tab);
                return self.download_action(win, id, "remove", secret);
            }
            _ => {}
        }
        if action == "remove" {
            let _ = self.db.delete_download(id);
            self.private_downloads.retain(|x| x.id != id);
            self.everywhere();
            return None;
        }
        let path = PathBuf::from(&d.path);
        if !path.exists() {
            return Some("Berkas sudah dipindahkan atau dihapus.");
        }
        if action == "terminal" {
            self.open_terminal(win, "", path.parent().map(Path::to_path_buf));
            return None;
        }
        let app = self.app.clone();
        if action == "move" {
            let from = path.clone();
            app.dialog().file().set_file_name(&d.name).pick_folder(move |to| {
                let Some(to) = to.and_then(|t| t.into_path().ok()) else { return };
                let to = unique(&to, &d.name, Path::exists);
                // Beda diska tidak bisa sekadar diganti namanya.
                let moved = std::fs::rename(&from, &to).is_ok() || (std::fs::copy(&from, &to).is_ok() && std::fs::remove_file(&from).is_ok());
                post(move |l| {
                    if moved {
                        d.path = to.to_string_lossy().into();
                        d.name = to.file_name().unwrap_or_default().to_string_lossy().into();
                        l.save(&d);
                    }
                    l.everywhere();
                });
            });
        } else if action == "reveal" {
            std::thread::spawn(move || app.opener().reveal_item_in_dir(path));
        } else if path.extension().is_some_and(|e| RUNNABLE.contains(&e.to_string_lossy().to_lowercase().as_str())) {
            let handle = app.clone();
            app.dialog()
                .message("Berkas ini bisa menjalankan program di komputer Anda. Buka hanya jika Anda mempercayai asalnya.")
                .title(format!("Buka \"{}\"?", d.name))
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom("Buka berkas".into(), "Batal".into()))
                .show(move |yes| {
                    if yes {
                        let _ = handle.opener().open_path(d.path, None::<String>);
                    }
                });
        } else {
            std::thread::spawn(move || app.opener().open_path(d.path, None::<String>));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_unik_dan_aman() {
        let d = Path::new("/d");
        let has = |names: &'static [&'static str]| move |p: &Path| names.iter().any(|n| p == d.join(n));
        assert_eq!(unique(d, "a.pdf", has(&[])), d.join("a.pdf"));
        assert_eq!(unique(d, "a.pdf", has(&["a.pdf", "a (1).pdf"])), d.join("a (2).pdf"));
        assert_eq!(unique(d, "../..\\x:y", has(&[])), d.join("_.._x_y"));
        assert_eq!(unique(d, " .. ", has(&[])), d.join("unduhan"));
        assert_eq!(unique(d, ".env", has(&["env"])), d.join("env (1)"));
    }
}
