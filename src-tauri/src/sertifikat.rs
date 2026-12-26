//! Sertifikat yang tidak dijamin siapa pun, seperti buatan router dan NAS sendiri.
//! Pengguna bisa mengizinkannya: hanya yang persis dilihatnya, di alamat itu, sampai Lavora ditutup.
use crate::urls::is_local;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard};
use url::Url;

#[derive(Default)]
struct Book {
    /// Yang terakhir dilihat di tiap nama dan porta.
    seen: HashMap<(String, u16), Vec<u8>>,
    /// Satu perangkat bisa memakai beberapa porta dengan sertifikat yang sama, jadi portanya tidak ikut dicatat.
    allowed: HashSet<(String, Vec<u8>)>,
}

/// Dibaca dari dalam peristiwa mesin web, saat keadaan utama mungkin sedang dipakai.
fn book() -> MutexGuard<'static, Book> {
    static BOOK: LazyLock<Mutex<Book>> = LazyLock::new(Mutex::default);
    BOOK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Alamat angka, nama tanpa titik, dan akhiran yang tidak pernah didaftarkan di internet.
/// Situs lain tidak pernah dikecualikan, karena cookie dan kata sandinya bisa dicuri lewat sertifikat palsu.
fn own(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    is_local(host) || !host.contains('.') || [".local", ".lan", ".home", ".home.arpa", ".internal", ".localdomain"].iter().any(|end| host.ends_with(end))
}

fn place(url: &str) -> Option<(String, u16)> {
    let u = Url::parse(url).ok()?;
    Some((u.host_str().filter(|h| own(h))?.into(), u.port_or_known_default()?))
}

/// Catat sertifikat yang dipakai sebuah alamat. `true` bila pengguna sudah mengizinkan yang persis ini.
pub fn check(url: &str, proof: impl FnOnce() -> Option<Vec<u8>>) -> bool {
    let Some((at, proof)) = place(url).and_then(|p| Some((p, proof()?))) else { return false };
    let mut b = book();
    let known = b.allowed.contains(&(at.0.clone(), proof.clone()));
    b.seen.insert(at, proof);
    known
}

/// Sudahkah alamat ini memperlihatkan sertifikatnya? Selalu `false` untuk alamat di luar jaringan sendiri.
pub fn seen(url: &str) -> bool {
    place(url).is_some_and(|p| book().seen.contains_key(&p))
}

/// Izinkan sertifikat yang terakhir dilihat di alamat ini.
pub fn allow(url: &str) -> Option<Vec<u8>> {
    let at = place(url)?;
    let mut b = book();
    let proof = b.seen.get(&at)?.clone();
    b.allowed.insert((at.0, proof.clone()));
    Some(proof)
}

/// Situs yang terbuka hanya karena izin pengguna, jadi pemiliknya tidak bisa dipastikan.
pub fn excepted(url: &str) -> bool {
    place(url).is_some_and(|p| book().allowed.iter().any(|a| a.0 == p.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hanya_jaringan_sendiri() {
        for url in ["https://192.168.1.1/", "https://10.0.0.2:5001/a", "https://[fe80::1]/", "https://localhost:8443", "https://nas/", "https://nas.local/", "https://NAS.Local.:5001/", "https://router.lan/", "https://pi.home.arpa/", "wss://nas/ws"] {
            assert!(place(url).is_some(), "{url}");
        }
        for url in ["https://bank.co.id/", "https://192.168.1.1.contoh.id/", "https://nas.local.contoh.id/", "https://nas.contoh/", "https://contohlocal.id/", "https://mail.google.com./", "lavora://", "bukan alamat"] {
            assert!(place(url).is_none(), "{url}");
        }
    }

    #[test]
    fn hanya_yang_dilihat() {
        let proof = |text: &str| Some(text.as_bytes().to_vec());
        let url = "https://10.9.8.7:5001/masuk";
        assert_eq!(allow(url), None, "belum ada yang dilihat");
        assert!(!check(url, || proof("a")) && seen(url) && !excepted(url));
        assert_eq!(allow(url), proof("a"));
        assert!(check(url, || proof("a")) && excepted(url));
        assert!(check("https://10.9.8.7/", || proof("a")), "porta lain, perangkat yang sama");
        assert!(!check(url, || proof("b")), "sertifikat lain");
        assert!(check(url, || proof("a")), "izin yang lama tetap ada");
        assert!(!check("https://10.9.8.8:5001/", || proof("a")), "perangkat lain");
        assert!(!check("https://contoh.id/", || proof("a")) && !seen("https://contoh.id/"));
        assert_eq!(allow("https://contoh.id/"), None);
    }
}
