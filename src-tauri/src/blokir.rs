//! Pemblokir iklan dan pelacak. Selain menjaga privasi, permintaan yang tidak pernah dimuat tidak memakai memori.
use std::sync::LazyLock;

static LIST: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let all = include_str!("../../content/pelacak.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    #[cfg(feature = "uji")]
    let all = all.chain(["iklan-uji.localhost"]);
    all.collect()
});

#[cfg_attr(not(windows), allow(dead_code))]
pub fn domains() -> &'static [&'static str] {
    &LIST
}

fn under(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Untuk WebView2: blokir bila tujuannya ada di daftar dan dimuat oleh situs lain yang tidak dikecualikan.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn blocked(page: &str, target: &str, allowed: &[String]) -> bool {
    LIST.iter().any(|d| under(target, d) && !under(page, d)) && !allowed.iter().any(|a| under(page, a))
}

/// Untuk WebKit di Mac dan Linux: daftar yang sama dalam bentuk aturan yang dijalankan mesinnya sendiri.
#[cfg_attr(windows, allow(dead_code))]
pub fn rules(allowed: &[String]) -> String {
    let at = |d: &str| format!("^https?://([^/]+\\.)?{}[/:]", d.replace('.', "\\."));
    let mut all: Vec<serde_json::Value> = LIST
        .iter()
        .map(|d| serde_json::json!({ "trigger": { "url-filter": at(d), "load-type": ["third-party"] }, "action": { "type": "block" } }))
        .collect();
    if !allowed.is_empty() {
        let tops: Vec<String> = allowed.iter().map(|d| at(d)).collect();
        all.push(serde_json::json!({ "trigger": { "url-filter": ".*", "if-top-url": tops }, "action": { "type": "ignore-previous-rules" } }));
    }
    serde_json::Value::Array(all).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hanya_pihak_ketiga() {
        assert!(blocked("berita.id", "stats.g.doubleclick.net", &[]));
        assert!(!blocked("berita.id", "bukandoubleclick.net", &[]));
        assert!(!blocked("berita.id", "cdn.berita.id", &[]));
        assert!(!blocked("www.criteo.com", "static.criteo.com", &[]), "situsnya sendiri tetap bisa dibuka");
        assert!(!blocked("www.berita.id", "doubleclick.net", &["berita.id".into()]));
    }

    #[test]
    fn daftar_rapi() {
        assert!(LIST.len() > 100);
        assert!(LIST.iter().all(|d| d.contains('.') && !d.contains('/') && *d == d.to_lowercase()));
        assert!(serde_json::from_str::<Vec<serde_json::Value>>(&rules(&["a.id".into()])).unwrap().len() == LIST.len() + 1);
    }
}
