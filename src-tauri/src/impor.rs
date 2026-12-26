//! Impor langsung dari peramban lain di komputer ini: penanda dan riwayat dari keluarga Chrome dan Firefox.
//! Berkasnya hanya dibaca. Basis datanya disalin dulu, karena peramban yang sedang terbuka menguncinya.
use crate::db::{Bookmark, now};
use crate::settings::read_json;
use crate::urls::is_web;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Nama peramban dan folder profilnya, relatif terhadap folder data pengguna.
#[cfg(target_os = "macos")]
const CHROMIUM: [(&str, &str); 6] = [
    ("Chrome", "Google/Chrome"), ("Edge", "Microsoft Edge"), ("Brave", "BraveSoftware/Brave-Browser"),
    ("Vivaldi", "Vivaldi"), ("Arc", "Arc/User Data"), ("Opera", "com.operasoftware.Opera"),
];
#[cfg(windows)]
const CHROMIUM: [(&str, &str); 5] = [
    ("Chrome", "Local/Google/Chrome/User Data"), ("Edge", "Local/Microsoft/Edge/User Data"), ("Brave", "Local/BraveSoftware/Brave-Browser/User Data"),
    ("Vivaldi", "Local/Vivaldi/User Data"), ("Opera", "Roaming/Opera Software/Opera Stable"),
];
#[cfg(target_os = "linux")]
const CHROMIUM: [(&str, &str); 5] = [
    ("Chrome", ".config/google-chrome"), ("Chromium", ".config/chromium"), ("Edge", ".config/microsoft-edge"),
    ("Brave", ".config/BraveSoftware/Brave-Browser"), ("Vivaldi", ".config/vivaldi"),
];

#[cfg(target_os = "macos")]
const FIREFOX: &str = "Firefox/Profiles";
#[cfg(windows)]
const FIREFOX: &str = "Roaming/Mozilla/Firefox/Profiles";
#[cfg(target_os = "linux")]
const FIREFOX: &str = ".mozilla/firefox";

const DAY: i64 = 86_400_000;
const MOST: i64 = 30_000;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Source {
    pub id: String,
    pub browser: &'static str,
    /// Kosong bila peramban itu hanya punya satu profil.
    pub profile: String,
    #[serde(skip)]
    dir: PathBuf,
}

/// Folder yang memuat data semua aplikasi pengguna ini.
pub fn root(app: &tauri::AppHandle) -> PathBuf {
    use tauri::Manager;
    #[cfg(feature = "uji")]
    if let Some(dir) = std::env::var_os("LAVORA_UJI_RUMAH") {
        return dir.into();
    }
    let home = app.path().home_dir().unwrap_or_default();
    home.join(if cfg!(target_os = "macos") { "Library/Application Support" } else if cfg!(windows) { "AppData" } else { "" })
}

pub fn sources(root: &Path) -> Vec<Source> {
    let mut out = vec![];
    for (browser, path) in CHROMIUM {
        let base = root.join(path);
        let info: Value = read_json(&base.join("Local State")).unwrap_or_default();
        let mut found: Vec<(String, PathBuf)> = vec![];
        for name in folders(&base).into_iter().filter(|n| n == "Default" || n.starts_with("Profile ")) {
            let dir = base.join(&name);
            if has_chromium(&dir) {
                let shown = info["profile"]["info_cache"][&name]["name"].as_str().unwrap_or(&name).to_string();
                found.push((shown, dir));
            }
        }
        // Opera menyimpan semuanya langsung di foldernya.
        if found.is_empty() && has_chromium(&base) {
            found.push((String::new(), base));
        }
        add(&mut out, browser, found);
    }
    let base = root.join(FIREFOX);
    let found = folders(&base).into_iter().filter(|n| base.join(n).join("places.sqlite").is_file());
    let found = found.map(|n| (n.split_once('.').map_or(n.clone(), |(_, name)| name.to_string()), base.join(&n))).collect();
    add(&mut out, "Firefox", found);
    out
}

fn add(out: &mut Vec<Source>, browser: &'static str, found: Vec<(String, PathBuf)>) {
    let single = found.len() == 1;
    for (i, (name, dir)) in found.into_iter().enumerate() {
        out.push(Source { id: format!("{browser}-{i}"), browser, profile: if single { String::new() } else { name }, dir });
    }
}

fn has_chromium(dir: &Path) -> bool {
    dir.join("Bookmarks").is_file() || dir.join("History").is_file()
}

fn folders(base: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(base).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

#[derive(Debug, Default)]
pub struct Loot {
    pub bookmarks: Vec<Bookmark>,
    /// Alamat, judul, dan waktu kunjungan.
    pub visits: Vec<(String, String, i64)>,
}

/// Baca penanda dan riwayat 90 hari terakhir. Gagal hanya bila tidak ada yang bisa dibaca.
pub fn read(s: &Source) -> Result<Loot, String> {
    let locked = |_| format!("Data {} sedang terkunci. Tutup dulu {}, lalu coba lagi.", s.browser, s.browser);
    if s.browser == "Firefox" {
        return copy(&s.dir.join("places.sqlite")).and_then(|c| firefox(&c)).map_err(locked);
    }
    let bookmarks = read_json::<Value>(&s.dir.join("Bookmarks")).map(|v| chromium_bookmarks(&v)).unwrap_or_default();
    let file = s.dir.join("History");
    let visits = if file.is_file() { copy(&file).and_then(|c| chromium_visits(&c)) } else { Ok(vec![]) };
    match visits {
        Err(e) if bookmarks.is_empty() => Err(locked(e)),
        v => Ok(Loot { bookmarks, visits: v.unwrap_or_default() }),
    }
}

/// Salinan sementara yang lenyap setelah dibaca.
struct Copy {
    db: Option<Connection>,
    dir: PathBuf,
}

impl Drop for Copy {
    fn drop(&mut self) {
        self.db = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

type Failure = Box<dyn std::error::Error>;

fn copy(file: &Path) -> Result<Copy, Failure> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut out = Copy { db: None, dir: std::env::temp_dir().join(format!("lavora-impor-{}-{n}", std::process::id())) };
    // Folder yang sudah ada berarti buatan pihak lain, jadi tidak dipakai.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&out.dir)?;
    #[cfg(not(unix))]
    std::fs::create_dir(&out.dir)?;
    let to = out.dir.join("salinan");
    std::fs::copy(file, &to)?;
    // Perubahan terakhir Firefox masih ada di berkas pendampingnya.
    let side = |f: &Path| PathBuf::from(format!("{}-wal", f.display()));
    if side(file).is_file() {
        std::fs::copy(side(file), side(&to))?;
    }
    out.db = Some(Connection::open_with_flags(&to, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?);
    Ok(out)
}

fn rows<T>(c: &Copy, sql: &str, args: impl rusqlite::Params, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, Failure> {
    let db = c.db.as_ref().ok_or("salinan tertutup")?;
    // Satu baris yang rusak tidak menggagalkan sisanya.
    Ok(db.prepare(sql)?.query_map(args, f)?.flatten().collect())
}

/// Folder terdalam yang dipakai, karena Lavora hanya mengenal satu tingkat folder.
fn chromium_bookmarks(v: &Value) -> Vec<Bookmark> {
    fn walk(node: &Value, folder: &str, out: &mut Vec<Bookmark>) {
        for c in node["children"].as_array().into_iter().flatten() {
            let name = c["name"].as_str().unwrap_or_default().trim();
            match (c["type"].as_str(), c["url"].as_str()) {
                (Some("folder"), _) => walk(c, if name.is_empty() { folder } else { name }, out),
                (_, Some(url)) if is_web(url) => out.push(mark(url, name, folder)),
                _ => {}
            }
        }
    }
    let mut out = vec![];
    for root in ["bookmark_bar", "other", "synced"] {
        walk(&v["roots"][root], "", &mut out);
    }
    out
}

fn mark(url: &str, title: &str, folder: &str) -> Bookmark {
    Bookmark { id: 0, url: url.into(), title: if title.is_empty() { url } else { title }.into(), folder: folder.chars().take(80).collect() }
}

/// Chrome menghitung mikrodetik sejak tahun 1601.
const CHROME_EPOCH: i64 = 11_644_473_600_000;

fn chromium_visits(c: &Copy) -> Result<Vec<(String, String, i64)>, Failure> {
    let since = (now() - 90 * DAY + CHROME_EPOCH) * 1000;
    let sql = "SELECT u.url, u.title, v.visit_time FROM visits v JOIN urls u ON u.id = v.url
               WHERE u.hidden = 0 AND v.visit_time > ? ORDER BY v.visit_time DESC LIMIT ?";
    let all = rows(c, sql, [since, MOST], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? / 1000 - CHROME_EPOCH)))?;
    Ok(only_web(all))
}

fn firefox(c: &Copy) -> Result<Loot, Failure> {
    let since = (now() - 90 * DAY) * 1000;
    let sql = "SELECT p.url, coalesce(p.title, ''), v.visit_date FROM moz_historyvisits v JOIN moz_places p ON p.id = v.place_id
               WHERE p.hidden = 0 AND v.visit_date > ? ORDER BY v.visit_date DESC LIMIT ?";
    let visits = rows(c, sql, [since, MOST], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? / 1000)))?;
    // Folder bawaan Firefox punya guid yang berakhir dengan garis bawah.
    let sql = "SELECT p.url, coalesce(b.title, ''), CASE WHEN f.guid LIKE '%\\_\\_\\_\\_' ESCAPE '\\' THEN '' ELSE coalesce(f.title, '') END
               FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk JOIN moz_bookmarks f ON f.id = b.parent
               WHERE b.type = 1 AND b.title IS NOT NULL ORDER BY f.position, b.position";
    let marks = rows(c, sql, [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
    let bookmarks = marks.iter().filter(|m| is_web(&m.0)).map(|(u, t, f)| mark(u, t.trim(), f.trim())).collect();
    Ok(Loot { bookmarks, visits: only_web(visits) })
}

fn only_web(all: Vec<(String, String, i64)>) -> Vec<(String, String, i64)> {
    all.into_iter().filter(|v| is_web(&v.0) && v.0.len() < 2000).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chrome_dibaca_tanpa_mengubahnya() {
        let root = std::env::temp_dir().join(format!("lavora-sumber-{}", std::process::id()));
        let base = root.join(CHROMIUM[0].1);
        let dir = base.join("Profile 1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(base.join("Local State"), json!({ "profile": { "info_cache": { "Profile 1": { "name": "Kerja" } } } }).to_string()).unwrap();
        let leaf = |u: &str, n: &str| json!({ "type": "url", "url": u, "name": n });
        let marks = json!({ "roots": {
            "bookmark_bar": { "type": "folder", "name": "Bilah", "children": [
                leaf("https://a.id/", "A"), leaf("javascript:alert(1)", "Buruk"),
                { "type": "folder", "name": "Resep", "children": [leaf("https://b.id/", ""), { "type": "folder", "name": "Kue", "children": [leaf("https://c.id/", "C")] }] }
            ] },
            "other": { "children": [] }
        } });
        std::fs::write(dir.join("Bookmarks"), marks.to_string()).unwrap();
        let db = Connection::open(dir.join("History")).unwrap();
        let when = now() - 1000;
        let t = (when + CHROME_EPOCH) * 1000;
        db.execute_batch(&format!(
            "CREATE TABLE urls(id INTEGER PRIMARY KEY, url, title, hidden); CREATE TABLE visits(id INTEGER PRIMARY KEY, url, visit_time);
             INSERT INTO urls VALUES (1, 'https://a.id/', 'A', 0), (2, 'chrome://settings/', '', 0), (3, 'https://iklan.id/', '', 1);
             INSERT INTO visits(url, visit_time) VALUES (1, {t}), (1, 5), (2, {t}), (3, {t});"
        ))
        .unwrap();

        let all = sources(&root);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].browser, all[0].profile.as_str()), (CHROMIUM[0].0, ""), "satu profil tidak perlu disebut");
        let got = read(&all[0]).unwrap();
        assert_eq!(got.bookmarks.iter().map(|b| (b.title.as_str(), b.folder.as_str())).collect::<Vec<_>>(), [("A", ""), ("https://b.id/", "Resep"), ("C", "Kue")]);
        assert_eq!(got.visits.len(), 1, "yang lama, tersembunyi, dan halaman peramban dilewati");
        assert_eq!(got.visits[0].2, when);
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn firefox_dibaca() {
        let root = std::env::temp_dir().join(format!("lavora-rubah-{}", std::process::id()));
        let dir = root.join(FIREFOX).join("x1y2.default-release");
        std::fs::create_dir_all(&dir).unwrap();
        let db = Connection::open(dir.join("places.sqlite")).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        let t = now() * 1000;
        db.execute_batch(&format!(
            "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url, title, hidden); CREATE TABLE moz_historyvisits(place_id, visit_date);
             CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type, fk, parent, position, title, guid);
             INSERT INTO moz_places VALUES (1, 'https://a.id/', NULL, 0), (2, 'https://b.id/', 'B', 0);
             INSERT INTO moz_historyvisits VALUES (1, {t}), (2, {t});
             INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 0, 'toolbar', 'toolbar_____'), (2, 2, NULL, 1, 0, 'Resep', 'abc'), (3, 1, 1, 1, 1, 'A', 'd'), (4, 1, 2, 2, 0, 'B', 'e');"
        ))
        .unwrap();
        let all = sources(&root);
        let got = read(&all[0]).unwrap();
        assert_eq!(got.visits.len(), 2);
        let mut marks: Vec<_> = got.bookmarks.iter().map(|b| (b.title.as_str(), b.folder.as_str())).collect();
        marks.sort_unstable();
        assert_eq!(marks, [("A", ""), ("B", "Resep")]);
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
}
