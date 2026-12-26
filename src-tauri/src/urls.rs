use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::LazyLock;
use url::Url;

/// Nama halaman internal dan judulnya. Alamatnya `lavora://<nama>/`.
pub const PAGES: [(&str, &str); 9] = [
    ("tab-baru", "Tab baru"),
    ("selamat-datang", "Selamat datang"),
    ("riwayat", "Riwayat"),
    ("penanda", "Penanda"),
    ("unduhan", "Unduhan"),
    ("terminal", "Terminal"),
    ("pengaturan", "Pengaturan"),
    ("privasi", "Privasi"),
    ("tentang", "Tentang Lavora"),
];
pub const NEW_TAB: &str = "lavora://tab-baru/";

const ENGINES: [(&str, &str, &str); 5] = [
    ("google", "Google", "https://www.google.com/search?q="),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("brave", "Brave Search", "https://search.brave.com/search?q="),
    ("bing", "Bing", "https://www.bing.com/search?q="),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q="),
];

/// Mesin pencari yang ditambahkan pengguna. `%s` di alamatnya diganti dengan kata pencarian.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Kata pendek di depan pencarian, misalnya "yt lagu daerah". Boleh kosong.
    pub key: String,
}

impl Engine {
    pub fn valid(&self) -> bool {
        self.id.starts_with("sendiri-")
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 40
            && is_web(&self.url)
            && self.url.contains("%s")
            && !self.key.contains(char::is_whitespace)
            && self.key.len() <= 20
            && Url::parse(&self.url.replace("%s", "a")).is_ok_and(|u| u.host_str().is_some_and(|h| h != "a"))
    }
}

pub fn is_engine(id: &str, own: &[Engine]) -> bool {
    ENGINES.iter().any(|e| e.0 == id) || own.iter().any(|e| e.id == id)
}

/// Sama dengan encodeURIComponent.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// Nama mesin pencari dan alamat hasilnya.
fn search_url(engine: &str, own: &[Engine], query: &str) -> (String, String) {
    let query = utf8_percent_encode(query, COMPONENT).to_string();
    if let Some(e) = own.iter().find(|e| e.id == engine) {
        return (e.name.clone(), e.url.replace("%s", &query));
    }
    let e = ENGINES.iter().find(|e| e.0 == engine).unwrap_or(&ENGINES[0]);
    (e.1.into(), format!("{}{query}", e.2))
}

pub struct Parsed {
    pub search: bool,
    /// Kata yang dicari dan nama mesin pencarinya; kosong bila yang diketik sebuah alamat.
    pub query: String,
    pub engine: String,
    pub url: String,
    /// Skema tidak diketik pengguna; https dipilihkan oleh Lavora.
    pub assumed_https: bool,
}

fn re(s: &str) -> Regex {
    Regex::new(s).unwrap()
}
static PARTS: LazyLock<Regex> = LazyLock::new(|| re(r"^(\[[^\]]+\]|[^/?#:]+)(:\d{1,5})?([/?#].*)?$"));
static HOST: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:[\p{L}\p{N}_](?:[\p{L}\p{N}_-]*[\p{L}\p{N}])?\.)+(?:\p{L}{2,}|xn--[a-z0-9-]+)\.?$"));
static FILE_LIKE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\.(?:js|ts|py|rs|md|txt|json|css|jpg|png|pdf|docx?|xlsx?)$"));
static BARE_HOST: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^[a-z0-9-]+$"));

pub fn is_local(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.parse::<Ipv4Addr>().is_ok() || (host.starts_with('[') && host.ends_with(']'))
}

pub fn parse_input(raw: &str, engine: &str, own: &[Engine]) -> Parsed {
    let text = raw.trim();
    let find = |engine: &str, query: &str| {
        let (name, url) = search_url(engine, own, query);
        Parsed { search: true, query: query.into(), engine: name, url, assumed_https: false }
    };
    let search = || find(engine, text);
    let as_url = |url: String, assumed_https| Parsed { search: false, query: String::new(), engine: String::new(), url, assumed_https };
    if let Some((key, query)) = text.split_once(char::is_whitespace)
        && let Some(e) = own.iter().find(|e| !e.key.is_empty() && e.key.eq_ignore_ascii_case(key))
    {
        return find(&e.id, query.trim());
    }
    if text.is_empty() {
        return as_url(NEW_TAB.into(), false);
    }
    let lower = text.to_ascii_lowercase();
    if ["http:", "https:", "lavora:"].iter().any(|s| lower.starts_with(s)) {
        return Url::parse(text).map_or_else(|_| search(), |u| as_url(u.into(), false));
    }
    if text.contains(char::is_whitespace) {
        return search();
    }
    let build = |scheme: &str| Url::parse(&format!("{scheme}://{text}")).map_or_else(|_| search(), |u| as_url(u.into(), scheme == "https"));
    let Some(m) = PARTS.captures(text) else { return search() };
    let (host, port, rest) = (&m[1], m.get(2), m.get(3).map(|r| r.as_str()));
    let local = is_local(host);
    if !local && !HOST.is_match(host) {
        // "nas:8080" atau "router/" jelas alamat jaringan lokal.
        return if (port.is_some() || rest == Some("/")) && BARE_HOST.is_match(host) { build("http") } else { search() };
    }
    // "catatan.md" lebih mungkin nama berkas yang dicari daripada situs Moldova.
    if !local && port.is_none() && rest.is_none() && FILE_LIKE.is_match(host) {
        return search();
    }
    build(if local { "http" } else { "https" })
}

pub fn internal_page(url: &str) -> Option<&'static str> {
    let host = url.strip_prefix("lavora://")?.split(['/', '?', '#']).next()?;
    PAGES.iter().find(|p| p.0 == host).map(|p| p.0)
}

pub fn page_title(page: &str) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| p.1)
}

pub fn host_of(url: &str) -> String {
    Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default()
}

/// Skema, nama, dan porta, seperti `location.origin` di halaman.
pub fn origin_of(url: &str) -> Option<String> {
    Url::parse(url).ok().map(|u| u.origin().ascii_serialization())
}

/// Apakah `host` adalah `site` itu sendiri atau subdomainnya.
pub fn within(host: &str, site: &str) -> bool {
    !site.is_empty() && host.strip_suffix(site).is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
}

/// Nama situs yang mudah dibaca: "mail.google.com" menjadi "Google", "www.tokopedia.co.id" menjadi "Tokopedia".
pub fn brand(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host.into();
    }
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 1 && ["co", "com", "go", "ac", "or", "web", "sch", "net", "org", "my", "desa"].contains(&parts[parts.len() - 1]) {
        parts.pop();
    }
    let name = parts.last().copied().unwrap_or(host);
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Bentuk ringkas untuk daftar: tanpa skema, www, dan garis miring penutup.
pub fn pretty_url(url: &str) -> &str {
    let s = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).map_or(url, |s| s.strip_prefix("www.").unwrap_or(s));
    s.strip_suffix('/').unwrap_or(s)
}

/// Halaman web biasa: boleh masuk riwayat, penanda, dan sesi tersimpan.
pub fn is_web(url: &str) -> bool {
    let l = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// Apakah tautan boleh ditawarkan untuk dibuka aplikasi lain (tetap dengan konfirmasi).
pub fn is_external_allowed(url: &Url) -> bool {
    const BLOCKED: [&str; 24] = [
        "http", "https", "javascript", "data", "file", "vbscript", "blob", "about", "chrome", "edge", "devtools", "lavora", "tauri",
        "ipc", "view-source", "ms-msdt", "search-ms", "search", "ms-officecmd", "ms-cxh", "ms-cxh-full", "shell", "hcp", "mhtml",
    ];
    !BLOCKED.contains(&url.scheme())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_situs() {
        for (host, name) in [("mail.google.com", "Google"), ("www.tokopedia.co.id", "Tokopedia"), ("detik.com", "Detik"), ("localhost", "Localhost"), ("127.0.0.1", "127.0.0.1")] {
            assert_eq!(brand(host), name);
        }
    }

    #[test]
    fn dalam_satu_situs() {
        assert!(within("mail.google.com", "google.com") && within("google.com", "google.com"));
        assert!(!within("bukangoogle.com", "google.com") && !within("google.com", "mail.google.com"));
        assert!(!within("", "") && !within("a.id", ""));
    }

    fn go(s: &str) -> String {
        let p = parse_input(s, "duckduckgo", &[]);
        if p.search { format!("cari:{}", p.url) } else { p.url }
    }

    #[test]
    fn alamat_dikenali() {
        for (i, want) in [
            ("tokopedia.com", "https://tokopedia.com/"),
            ("  Kompas.com/tekno ", "https://kompas.com/tekno"),
            ("localhost:3000", "http://localhost:3000/"),
            ("192.168.1.1", "http://192.168.1.1/"),
            ("[::1]:80/x", "http://[::1]/x"),
            ("nas:8080", "http://nas:8080/"),
            ("router/", "http://router/"),
            ("http://a.id", "http://a.id/"),
            ("lavora://riwayat/", "lavora://riwayat/"),
            ("", NEW_TAB),
        ] {
            assert_eq!(go(i), want, "{i}");
        }
        assert!(parse_input("a.id", "google", &[]).assumed_https);
        assert!(!parse_input("https://a.id", "google", &[]).assumed_https);
    }

    #[test]
    fn selain_itu_dicari() {
        for i in ["resep rendang", "catatan.md", "kopi", "apa itu a.id", "javascript:alert(1)", "file:///etc/passwd", "1+1", "data:text/html,x"] {
            assert!(go(i).starts_with("cari:"), "{i} -> {}", go(i));
        }
        assert_eq!(go("kopi & teh"), "cari:https://duckduckgo.com/?q=kopi%20%26%20teh");
    }

    #[test]
    fn mesin_sendiri() {
        let own = [Engine { id: "sendiri-1".into(), name: "KBBI".into(), url: "https://kbbi.web.id/%s".into(), key: "kb".into() }];
        assert!(own[0].valid() && is_engine("sendiri-1", &own));
        assert_eq!(parse_input("rindu", "sendiri-1", &own).url, "https://kbbi.web.id/rindu");
        let p = parse_input("KB rindu dendam", "google", &own);
        assert_eq!((p.url.as_str(), p.query.as_str(), p.engine.as_str()), ("https://kbbi.web.id/rindu%20dendam", "rindu dendam", "KBBI"));
        assert!(parse_input("kb", "google", &own).url.contains("google"), "kata kuncinya saja tetap dicari biasa");
        for url in ["https://a.id/", "javascript:%s", "https://%s", "ftp://a.id/%s"] {
            assert!(!Engine { url: url.into(), ..own[0].clone() }.valid(), "{url}");
        }
    }

    #[test]
    fn halaman_internal() {
        assert_eq!(internal_page("lavora://pengaturan/#data"), Some("pengaturan"));
        assert_eq!(internal_page("lavora://shell/"), None);
        assert_eq!(internal_page("https://riwayat/"), None);
    }

    #[test]
    fn skema_luar() {
        let ok = |s: &str| is_external_allowed(&Url::parse(s).unwrap());
        assert!(ok("mailto:a@b.id") && ok("zoommtg://x"));
        assert!(!ok("file:///x") && !ok("javascript:1") && !ok("ms-msdt:/id") && !ok("lavora://riwayat"));
    }

    #[test]
    fn bentuk_ringkas() {
        assert_eq!(pretty_url("https://www.a.id/"), "a.id");
        assert!(is_web("HTTPS://a.id") && !is_web("ftp://a.id") && !is_web("é"));
    }
}
