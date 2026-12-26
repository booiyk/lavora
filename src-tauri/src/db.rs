use crate::suggest::{Candidate, Kind};
use crate::urls::{host_of, origin_of, within};
use rusqlite::{Connection, OptionalExtension, Result, ToSql, params, params_from_iter};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HISTORY_DAYS: i64 = 365;
const DAY: i64 = 86_400_000;

const SCHEMA: &str = "
  PRAGMA journal_mode = WAL;
  PRAGMA synchronous = NORMAL;
  PRAGMA foreign_keys = ON;
  CREATE TABLE IF NOT EXISTS pages (
    id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, host TEXT NOT NULL, title TEXT NOT NULL DEFAULT ''
  );
  CREATE TABLE IF NOT EXISTS visits (
    id INTEGER PRIMARY KEY, page INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE, at INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS visits_at ON visits(at);
  CREATE INDEX IF NOT EXISTS visits_page ON visits(page);
  CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, folder TEXT NOT NULL DEFAULT '',
    pos REAL NOT NULL, UNIQUE(url, folder)
  );
  CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY, url TEXT NOT NULL, path TEXT NOT NULL, name TEXT NOT NULL,
    received INTEGER NOT NULL, state TEXT NOT NULL, started INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS zoom (host TEXT PRIMARY KEY, level REAL NOT NULL);
  CREATE TABLE IF NOT EXISTS permissions (origin TEXT NOT NULL, kind INTEGER NOT NULL, allowed INTEGER NOT NULL, PRIMARY KEY(origin, kind));
  CREATE TABLE IF NOT EXISTS passwords (
    id INTEGER PRIMARY KEY, origin TEXT NOT NULL, user TEXT NOT NULL, secret BLOB NOT NULL, at INTEGER NOT NULL, UNIQUE(origin, user)
  );
  CREATE TABLE IF NOT EXISTS icons (host TEXT PRIMARY KEY, type TEXT NOT NULL, data BLOB NOT NULL, at INTEGER NOT NULL);
";

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn like(s: &str) -> String {
    let mut out = String::from("%");
    for c in s.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    #[serde(default)]
    pub id: i64,
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub folder: String,
}

#[derive(Serialize)]
pub struct Visit {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub at: i64,
}

#[derive(Clone, Serialize)]
pub struct Download {
    pub id: i64,
    pub url: String,
    pub path: String,
    pub name: String,
    pub received: i64,
    /// progress, done, atau failed
    pub state: String,
    pub started: i64,
}

#[derive(Debug, Serialize)]
pub struct Site {
    pub url: String,
    pub title: String,
    pub host: String,
}

pub struct Db(Connection);

impl Db {
    pub fn open(file: &Path) -> Result<Self> {
        Self::init(Connection::open(file)?)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(c: Connection) -> Result<Self> {
        c.execute_batch(SCHEMA)?;
        Ok(Self(c))
    }

    fn run(&self, sql: &str, args: impl rusqlite::Params) -> Result<usize> {
        self.0.prepare_cached(sql)?.execute(args)
    }

    fn all<T>(&self, sql: &str, args: impl rusqlite::Params, f: impl FnMut(&rusqlite::Row) -> Result<T>) -> Result<Vec<T>> {
        self.0.prepare_cached(sql)?.query_map(args, f)?.collect()
    }

    fn tx(&self, work: impl FnOnce() -> Result<()>) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        work()?;
        tx.commit()
    }

    // Riwayat

    pub fn visit(&self, url: &str, title: &str, at: i64) -> Result<()> {
        self.run(
            "INSERT INTO pages(url, host, title) VALUES (?, ?, ?)
             ON CONFLICT(url) DO UPDATE SET title = CASE WHEN excluded.title = '' THEN title ELSE excluded.title END",
            params![url, host_of(url), title],
        )?;
        self.run("INSERT INTO visits(page, at) SELECT id, ? FROM pages WHERE url = ?", params![at, url])?;
        Ok(())
    }

    pub fn set_title(&self, url: &str, title: &str) -> Result<()> {
        self.run("UPDATE pages SET title = ? WHERE url = ?", params![title, url]).map(drop)
    }

    /// Riwayat dari peramban lain. Kunjungan yang sudah pernah diimpor dilewati.
    pub fn import_visits(&self, items: &[(String, String, i64)]) -> Result<i64> {
        let mut added = 0;
        self.tx(|| {
            for (url, title, at) in items {
                self.run(
                    "INSERT INTO pages(url, host, title) VALUES (?, ?, ?) ON CONFLICT(url) DO UPDATE SET title = excluded.title WHERE title = ''",
                    params![url, host_of(url), title],
                )?;
                added += self.run(
                    "INSERT INTO visits(page, at) SELECT id, ?1 FROM pages WHERE url = ?2 AND NOT EXISTS (SELECT 1 FROM visits WHERE page = pages.id AND at = ?1)",
                    params![at, url],
                )? as i64;
            }
            Ok(())
        })?;
        Ok(added)
    }

    /// Terbaru dulu. `before` berisi waktu dan nomor kunjungan terakhir yang sudah tampil.
    pub fn history(&self, query: &str, before: Option<(i64, i64)>, limit: i64) -> Result<Vec<Visit>> {
        let mut cond = vec![];
        let mut args: Vec<Box<dyn ToSql>> = vec![];
        for w in query.split_whitespace() {
            cond.push(r"(p.title LIKE ? ESCAPE '\' OR p.url LIKE ? ESCAPE '\')");
            args.push(Box::new(like(w)));
            args.push(Box::new(like(w)));
        }
        if let Some((at, id)) = before {
            cond.push("(v.at, v.id) < (?, ?)");
            args.push(Box::new(at));
            args.push(Box::new(id));
        }
        args.push(Box::new(limit));
        let filter = if cond.is_empty() { String::new() } else { format!("WHERE {}", cond.join(" AND ")) };
        self.all(
            &format!("SELECT v.id, p.url, p.title, v.at FROM visits v JOIN pages p ON p.id = v.page {filter} ORDER BY v.at DESC, v.id DESC LIMIT ?"),
            params_from_iter(args),
            |r| Ok(Visit { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, at: r.get(3)? }),
        )
    }

    pub fn delete_visits(&self, ids: &[i64]) -> Result<()> {
        self.tx(|| {
            for id in ids {
                self.run("DELETE FROM visits WHERE id = ?", [id])?;
            }
            self.drop_orphans()
        })
    }

    pub fn clear_history(&self, since: i64) -> Result<()> {
        self.tx(|| {
            self.run("DELETE FROM visits WHERE at >= ?", [since])?;
            self.drop_orphans()
        })
    }

    pub fn prune(&self, now: i64) -> Result<()> {
        self.tx(|| {
            self.run("DELETE FROM visits WHERE at < ?", [now - HISTORY_DAYS * DAY])?;
            self.drop_orphans()
        })
    }

    /// Ikon situs ikut membocorkan riwayat, jadi dihapus bersama halamannya.
    fn drop_orphans(&self) -> Result<()> {
        self.run("DELETE FROM pages WHERE NOT EXISTS (SELECT 1 FROM visits WHERE page = pages.id)", [])?;
        self.run("DELETE FROM zoom WHERE host NOT IN (SELECT host FROM pages)", [])?;
        self.run(
            "DELETE FROM icons WHERE host NOT IN (SELECT host FROM pages)
             AND NOT EXISTS (SELECT 1 FROM bookmarks WHERE url LIKE 'http%://' || icons.host || '%')",
            [],
        )?;
        Ok(())
    }

    pub fn candidates(&self, tokens: &[String]) -> Result<Vec<Candidate>> {
        let cond = |t: &str, u: &str| {
            if tokens.is_empty() {
                return String::new();
            }
            let one = format!(r"({t} LIKE ? ESCAPE '\' OR {u} LIKE ? ESCAPE '\')");
            format!("WHERE {}", vec![one; tokens.len()].join(" AND "))
        };
        let args: Vec<String> = tokens.iter().flat_map(|t| [like(t), like(t)]).collect();
        let mut out = self.all(
            &format!("SELECT url, title FROM bookmarks {} LIMIT 60", cond("title", "url")),
            params_from_iter(&args),
            |r| Ok(Candidate { url: r.get(0)?, title: r.get(1)?, ..Candidate::new(Kind::Bookmark) }),
        )?;
        out.extend(self.all(
            &format!(
                "SELECT p.url, p.title, count(*) visits, max(v.at) last FROM pages p JOIN visits v ON v.page = p.id
                 {} GROUP BY p.id ORDER BY visits DESC, last DESC LIMIT 60",
                cond("p.title", "p.url")
            ),
            params_from_iter(&args),
            |r| Ok(Candidate { url: r.get(0)?, title: r.get(1)?, visits: r.get(2)?, last: r.get(3)?, ..Candidate::new(Kind::History) }),
        )?);
        Ok(out)
    }

    /// Halaman teratas tiap situs yang paling sering dibuka dalam 30 hari.
    pub fn top_sites(&self, limit: usize, hidden: &[String], now: i64) -> Result<Vec<Site>> {
        let rows = self.all(
            "SELECT url, title, host FROM (
               SELECT p.url, p.title, p.host, count(*) n, sum(count(*)) OVER (PARTITION BY p.host) hits,
                      row_number() OVER (PARTITION BY p.host ORDER BY count(*) DESC, length(p.url)) r
               FROM pages p JOIN visits v ON v.page = p.id WHERE v.at > ? GROUP BY p.id
             ) WHERE r = 1 ORDER BY hits DESC LIMIT ?",
            params![now - 30 * DAY, (limit + hidden.len()) as i64],
            |r| Ok(Site { url: r.get(0)?, title: r.get(1)?, host: r.get(2)? }),
        )?;
        Ok(rows.into_iter().filter(|s| !hidden.contains(&s.host)).take(limit).collect())
    }

    // Penanda

    fn bookmark_row(r: &rusqlite::Row) -> Result<Bookmark> {
        Ok(Bookmark { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, folder: r.get(3)? })
    }

    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        self.all("SELECT id, url, title, folder FROM bookmarks ORDER BY pos", [], Self::bookmark_row)
    }

    pub fn bookmark(&self, id: i64) -> Result<Option<Bookmark>> {
        self.0.query_row("SELECT id, url, title, folder FROM bookmarks WHERE id = ?", [id], Self::bookmark_row).optional()
    }

    pub fn bookmark_for(&self, url: &str) -> Result<Option<Bookmark>> {
        self.0
            .query_row("SELECT id, url, title, folder FROM bookmarks WHERE url = ? ORDER BY pos LIMIT 1", [url], Self::bookmark_row)
            .optional()
    }

    pub fn add_bookmark(&self, url: &str, title: &str, folder: &str) -> Result<Bookmark> {
        self.run(
            "INSERT INTO bookmarks(url, title, folder, pos) VALUES (?, ?, ?, (SELECT coalesce(max(pos), 0) + 1 FROM bookmarks))
             ON CONFLICT(url, folder) DO UPDATE SET title = excluded.title",
            [url, title, folder],
        )?;
        self.0.query_row("SELECT id, url, title, folder FROM bookmarks WHERE url = ? AND folder = ?", [url, folder], Self::bookmark_row)
    }

    /// Mengembalikan jumlah penanda yang benar-benar baru.
    pub fn add_bookmarks(&self, items: &[Bookmark]) -> Result<i64> {
        let count = || self.0.query_row("SELECT count(*) FROM bookmarks", [], |r| r.get::<_, i64>(0));
        let before = count()?;
        self.tx(|| items.iter().try_for_each(|b| self.add_bookmark(&b.url, &b.title, &b.folder).map(drop)))?;
        Ok(count()? - before)
    }

    pub fn update_bookmark(&self, b: &Bookmark) -> Result<()> {
        self.tx(|| {
            self.run("DELETE FROM bookmarks WHERE url = ? AND folder = ? AND id <> ?", params![b.url, b.folder, b.id])?;
            self.run("UPDATE bookmarks SET url = ?, title = ?, folder = ? WHERE id = ?", params![b.url, b.title, b.folder, b.id])?;
            Ok(())
        })
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        self.run("DELETE FROM bookmarks WHERE id = ?", [id]).map(drop)
    }

    /// Pindahkan penanda ke depan penanda lain, atau ke akhir bila `before` kosong.
    pub fn move_bookmark(&self, id: i64, before: Option<i64>) -> Result<()> {
        let mut order: Vec<i64> = self.bookmarks()?.iter().map(|b| b.id).filter(|x| *x != id).collect();
        let at = before.and_then(|b| order.iter().position(|x| *x == b)).unwrap_or(order.len());
        order.insert(at, id);
        self.tx(|| {
            for (i, x) in order.iter().enumerate() {
                self.run("UPDATE bookmarks SET pos = ? WHERE id = ?", params![i as i64 + 1, x])?;
            }
            Ok(())
        })
    }

    // Unduhan

    pub fn downloads(&self) -> Result<Vec<Download>> {
        self.all("SELECT id, url, path, name, received, state, started FROM downloads ORDER BY id DESC LIMIT 200", [], |r| {
            Ok(Download {
                id: r.get(0)?, url: r.get(1)?, path: r.get(2)?, name: r.get(3)?, received: r.get(4)?, state: r.get(5)?, started: r.get(6)?,
            })
        })
    }

    pub fn add_download(&self, d: &Download) -> Result<i64> {
        self.run(
            "INSERT INTO downloads(url, path, name, received, state, started) VALUES (?, ?, ?, ?, ?, ?)",
            params![d.url, d.path, d.name, d.received, d.state, d.started],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn save_download(&self, d: &Download) -> Result<()> {
        self.run(
            "UPDATE downloads SET path = ?, name = ?, received = ?, state = ? WHERE id = ?",
            params![d.path, d.name, d.received, d.state, d.id],
        )
        .map(drop)
    }

    pub fn delete_download(&self, id: i64) -> Result<()> {
        self.run("DELETE FROM downloads WHERE id = ?", [id]).map(drop)
    }

    pub fn clear_downloads(&self) -> Result<()> {
        self.run("DELETE FROM downloads WHERE state <> 'progress'", []).map(drop)
    }

    /// Unduhan yang terputus karena aplikasi ditutup tidak bisa dilanjutkan.
    pub fn fail_interrupted(&self) -> Result<()> {
        self.run("UPDATE downloads SET state = 'failed' WHERE state = 'progress'", []).map(drop)
    }

    // Ukuran halaman per situs

    pub fn zoom(&self, host: &str) -> f64 {
        self.0.query_row("SELECT level FROM zoom WHERE host = ?", [host], |r| r.get(0)).unwrap_or(1.0)
    }

    pub fn save_zoom(&self, host: &str, level: f64) -> Result<()> {
        if (level - 1.0).abs() < 0.01 {
            return self.run("DELETE FROM zoom WHERE host = ?", [host]).map(drop);
        }
        self.run("INSERT OR REPLACE INTO zoom(host, level) VALUES (?, ?)", params![host, level]).map(drop)
    }

    // Data satu situs, termasuk subdomainnya

    /// Semua asal (skema, nama, dan porta) milik `site` yang pernah dikunjungi.
    pub fn origins(&self, site: &str) -> Result<Vec<String>> {
        let urls = self.all("SELECT url FROM pages WHERE url LIKE '%' || ? || '%'", [site], |r| r.get::<_, String>(0))?;
        let mut all: Vec<String> = urls.iter().filter(|u| within(&host_of(u), site)).filter_map(|u| origin_of(u)).collect();
        all.sort();
        all.dedup();
        Ok(all)
    }

    /// Lupakan ukuran halaman dan izinnya.
    pub fn forget_site(&self, site: &str) -> Result<()> {
        for (table, key) in [("zoom", "host"), ("permissions", "origin")] {
            for name in self.all(&format!("SELECT DISTINCT {key} FROM {table}"), [], |r| r.get::<_, String>(0))? {
                if within(&if key == "host" { name.clone() } else { host_of(&name) }, site) {
                    self.run(&format!("DELETE FROM {table} WHERE {key} = ?"), [name])?;
                }
            }
        }
        Ok(())
    }

    // Izin situs. Di Windows WebView2 yang menyimpannya.

    #[cfg(not(windows))]
    pub fn permissions(&self) -> Result<Vec<crate::native::Permission>> {
        self.all("SELECT origin, kind, allowed FROM permissions ORDER BY origin, kind", [], |r| {
            Ok(crate::native::Permission { origin: r.get(0)?, kind: r.get(1)?, allowed: r.get(2)? })
        })
    }

    #[cfg(not(windows))]
    pub fn save_permission(&self, p: &crate::native::Permission) -> Result<()> {
        self.run("INSERT OR REPLACE INTO permissions(origin, kind, allowed) VALUES (?, ?, ?)", params![p.origin, p.kind, p.allowed]).map(drop)
    }

    #[cfg(not(windows))]
    pub fn forget_permission(&self, kind: i32, origin: &str) -> Result<()> {
        self.run("DELETE FROM permissions WHERE kind = ? AND origin = ?", params![kind, origin]).map(drop)
    }

    // Kata sandi, selalu dalam keadaan terkunci; lihat sandi.rs.

    #[cfg(not(windows))]
    pub fn passwords(&self) -> Result<Vec<crate::sandi::Saved>> {
        self.all("SELECT id, origin, user FROM passwords ORDER BY origin, user", [], |r| Ok(crate::sandi::Saved { id: r.get(0)?, origin: r.get(1)?, user: r.get(2)? }))
    }

    /// Yang terakhir disimpan lebih dulu.
    #[cfg(not(windows))]
    pub fn password_users(&self, origin: &str) -> Result<Vec<String>> {
        self.all("SELECT user FROM passwords WHERE origin = ? ORDER BY at DESC", [origin], |r| r.get(0))
    }

    #[cfg(not(windows))]
    pub fn password(&self, origin: &str, user: &str) -> Result<Option<Vec<u8>>> {
        self.0.query_row("SELECT secret FROM passwords WHERE origin = ? AND user = ?", [origin, user], |r| r.get(0)).optional()
    }

    #[cfg(not(windows))]
    pub fn password_by_id(&self, id: i64) -> Result<Option<(String, String, Vec<u8>)>> {
        self.0.query_row("SELECT origin, user, secret FROM passwords WHERE id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()
    }

    #[cfg(not(windows))]
    pub fn save_password(&self, origin: &str, user: &str, secret: &[u8]) -> Result<()> {
        self.run(
            "INSERT INTO passwords(origin, user, secret, at) VALUES (?, ?, ?, ?) ON CONFLICT(origin, user) DO UPDATE SET secret = excluded.secret, at = excluded.at",
            params![origin, user, secret, now()],
        ).map(drop)
    }

    #[cfg(not(windows))]
    pub fn delete_password(&self, id: i64) -> Result<()> {
        self.run("DELETE FROM passwords WHERE id = ?", [id]).map(drop)
    }

    pub fn clear_passwords(&self) -> Result<()> {
        self.run("DELETE FROM passwords", []).map(drop)
    }

    // Ikon situs

    pub fn icon(&self, host: &str) -> Result<Option<(String, Vec<u8>)>> {
        self.0.query_row("SELECT type, data FROM icons WHERE host = ?", [host], |r| Ok((r.get(0)?, r.get(1)?))).optional()
    }

    pub fn save_icon(&self, host: &str, kind: &str, data: &[u8]) -> Result<()> {
        self.run("INSERT OR REPLACE INTO icons(host, type, data, at) VALUES (?, ?, ?, ?)", params![host, kind, data, now()]).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(url: &str, title: &str, folder: &str) -> Bookmark {
        Bookmark { id: 0, url: url.into(), title: title.into(), folder: folder.into() }
    }

    #[test]
    fn melupakan_satu_situs() {
        let db = Db::memory();
        for url in ["https://toko.id/a", "https://toko.id/b", "http://toko.id:8080/", "https://akun.toko.id/", "https://bukantoko.id/"] {
            db.visit(url, "", 1).unwrap();
        }
        let mut all = db.origins("toko.id").unwrap();
        all.sort();
        assert_eq!(all, ["http://toko.id:8080", "https://akun.toko.id", "https://toko.id"]);

        for host in ["toko.id", "akun.toko.id", "bukantoko.id"] {
            db.save_zoom(host, 1.5).unwrap();
        }
        #[cfg(not(windows))]
        for origin in ["https://akun.toko.id", "https://bukantoko.id"] {
            db.save_permission(&crate::native::Permission { kind: 2, origin: origin.into(), allowed: true }).unwrap();
        }
        db.forget_site("toko.id").unwrap();
        assert_eq!([db.zoom("toko.id"), db.zoom("akun.toko.id"), db.zoom("bukantoko.id")], [1.0, 1.0, 1.5]);
        #[cfg(not(windows))]
        assert_eq!(db.permissions().unwrap().iter().map(|p| p.origin.as_str()).collect::<Vec<_>>(), ["https://bukantoko.id"]);
    }

    #[cfg(not(windows))]
    #[test]
    fn izin_dan_kata_sandi() {
        let db = Db::memory();
        let p = |kind, origin: &str, allowed| crate::native::Permission { kind, origin: origin.into(), allowed };
        db.save_permission(&p(2, "https://a.id", true)).unwrap();
        db.save_permission(&p(3, "https://a.id", true)).unwrap();
        db.save_permission(&p(2, "https://a.id", false)).unwrap();
        let all = db.permissions().unwrap();
        assert_eq!(all.len(), 2, "jawaban baru menggantikan yang lama");
        assert!(all.iter().any(|x| x.kind == 2 && !x.allowed));
        db.forget_permission(2, "https://a.id").unwrap();
        assert_eq!(db.permissions().unwrap().len(), 1);

        db.save_password("https://a.id", "budi", b"1").unwrap();
        db.save_password("https://a.id", "budi", b"2").unwrap();
        db.save_password("https://a.id", "ani", b"3").unwrap();
        db.save_password("https://b.id", "budi", b"4").unwrap();
        assert_eq!(db.password("https://a.id", "budi").unwrap().as_deref(), Some(&b"2"[..]));
        assert_eq!(db.password("https://c.id", "budi").unwrap(), None);
        assert_eq!(db.password_users("https://a.id").unwrap().len(), 2);
        let saved = db.passwords().unwrap();
        assert_eq!(saved.len(), 3);
        db.delete_password(saved[0].id).unwrap();
        assert!(db.password_by_id(saved[0].id).unwrap().is_none());
        db.clear_passwords().unwrap();
        assert!(db.passwords().unwrap().is_empty());
    }

    #[test]
    fn riwayat_dicari_dan_dihapus() {
        let db = Db::memory();
        db.visit("https://a.id/", "Kopi Gayo", 1000).unwrap();
        db.visit("https://b.id/x_y", "Teh", 2000).unwrap();
        db.visit("https://a.id/", "", 3000).unwrap();
        assert_eq!(db.history("", None, 10).unwrap().len(), 3);
        assert_eq!(db.history("kopi a.id", None, 10).unwrap().len(), 2, "judul kosong tidak menimpa judul lama");
        assert_eq!(db.history("x_y", None, 10).unwrap().len(), 1);
        assert_eq!(db.history("xzy", None, 10).unwrap().len(), 0, "garis bawah bukan wildcard");
        let first = &db.history("", None, 1).unwrap()[0];
        assert_eq!(db.history("", Some((first.at, first.id)), 10).unwrap().len(), 2);
        db.save_icon("a.id", "image/png", b"x").unwrap();
        db.clear_history(2500).unwrap();
        assert!(db.icon("a.id").unwrap().is_some());
        db.clear_history(0).unwrap();
        assert!(db.history("", None, 10).unwrap().is_empty());
        assert!(db.icon("a.id").unwrap().is_none(), "ikon ikut terhapus");
    }

    #[test]
    fn impor_menyatu_dengan_riwayat() {
        let db = Db::memory();
        db.visit("https://a.id/", "A", 2000).unwrap();
        let old = [("https://b.id/".into(), "B".into(), 1000), ("https://a.id/".into(), "Lain".into(), 1500)];
        assert_eq!(db.import_visits(&old).unwrap(), 2);
        assert_eq!(db.import_visits(&old).unwrap(), 0, "impor kedua tidak menggandakan");
        let list = db.history("", None, 9).unwrap();
        assert_eq!(list.iter().map(|v| (v.at, v.title.as_str())).collect::<Vec<_>>(), [(2000, "A"), (1500, "A"), (1000, "B")], "urut waktu, judul lama tetap");
    }

    #[test]
    fn ukuran_per_situs() {
        let db = Db::memory();
        db.visit("https://a.id/", "A", 1000).unwrap();
        assert_eq!(db.zoom("a.id"), 1.0);
        db.save_zoom("a.id", 1.5).unwrap();
        assert_eq!(db.zoom("a.id"), 1.5);
        db.clear_history(0).unwrap();
        assert_eq!(db.zoom("a.id"), 1.0, "ikut terhapus bersama riwayatnya");
    }

    #[test]
    fn riwayat_lama_dibuang() {
        let db = Db::memory();
        db.visit("https://lama.id/", "", 0).unwrap();
        db.visit("https://baru.id/", "", 400 * DAY).unwrap();
        db.prune(400 * DAY).unwrap();
        assert_eq!(db.history("", None, 9).unwrap().iter().map(|v| v.url.as_str()).collect::<Vec<_>>(), ["https://baru.id/"]);
    }

    #[test]
    fn situs_sering() {
        let db = Db::memory();
        for i in 0..3 {
            db.visit("https://a.id/", "A", 1000 + i).unwrap();
        }
        db.visit("https://a.id/lain", "A2", 1000).unwrap();
        db.visit("https://b.id/", "B", 1000).unwrap();
        let hosts = |hidden: &[String]| db.top_sites(8, hidden, 2000).unwrap().into_iter().map(|s| s.url).collect::<Vec<_>>();
        assert_eq!(hosts(&[]), ["https://a.id/", "https://b.id/"]);
        assert_eq!(hosts(&["a.id".into()]), ["https://b.id/"]);
    }

    #[test]
    fn penanda_diurutkan_dan_digabung() {
        let db = Db::memory();
        let a = db.add_bookmark("https://a.id/", "A", "").unwrap();
        let b = db.add_bookmark("https://b.id/", "B", "").unwrap();
        let c = db.add_bookmark("https://c.id/", "C", "Kerja").unwrap();
        db.move_bookmark(c.id, Some(a.id)).unwrap();
        let order = || db.bookmarks().unwrap().iter().map(|x| x.title.clone()).collect::<String>();
        assert_eq!(order(), "CAB");
        db.move_bookmark(a.id, None).unwrap();
        assert_eq!(order(), "CBA");
        assert_eq!(db.add_bookmarks(&[mark("https://a.id/", "A baru", ""), mark("https://d.id/", "D", "")]).unwrap(), 1);
        db.update_bookmark(&Bookmark { id: b.id, ..mark("https://a.id/", "Gabung", "") }).unwrap();
        assert_eq!(db.bookmarks().unwrap().iter().filter(|x| x.url == "https://a.id/").count(), 1);
    }

    #[test]
    fn unduhan_terputus_ditandai() {
        let db = Db::memory();
        let mut d = Download { id: 0, url: "u".into(), path: "p".into(), name: "n".into(), received: 0, state: "progress".into(), started: 1 };
        d.id = db.add_download(&d).unwrap();
        db.clear_downloads().unwrap();
        assert_eq!(db.downloads().unwrap().len(), 1, "yang berjalan tidak ikut dibersihkan");
        db.fail_interrupted().unwrap();
        assert_eq!(db.downloads().unwrap()[0].state, "failed");
    }
}
