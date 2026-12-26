use crate::urls::{Engine, host_of, parse_input, pretty_url};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Search,
    Url,
    Tab,
    Bookmark,
    History,
    Closed,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub kind: Kind,
    pub title: String,
    pub url: String,
    pub visits: i64,
    pub last: i64,
    /// Nomor tab, atau nomor tab yang ditutup.
    pub id: Option<u32>,
}

impl Candidate {
    pub fn new(kind: Kind) -> Self {
        Self { kind, title: String::new(), url: String::new(), visits: 0, last: 0, id: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Suggestion {
    pub kind: Kind,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// Nama mesin pencari yang akan dipakai.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine: String,
}

#[derive(Debug, Serialize)]
pub struct Reply {
    pub rows: Vec<Suggestion>,
    pub complete: Option<String>,
}

pub fn normalize(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

pub fn tokenize(query: &str) -> Vec<String> {
    normalize(query).split_whitespace().take(8).map(String::from).collect()
}

fn word_start(text: &str, t: &str) -> bool {
    text.match_indices(t).any(|(i, _)| text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
}

fn bare_host(url: &str) -> String {
    let h = host_of(url);
    h.strip_prefix("www.").map(String::from).unwrap_or(h)
}

/// Skor kecocokan; `None` berarti tidak cocok. Setiap kata harus ada di judul atau alamat.
pub fn score(c: &Candidate, tokens: &[String], now: i64) -> Option<f64> {
    let title = normalize(&c.title);
    let url = normalize(pretty_url(&c.url));
    let host = normalize(&bare_host(&c.url));
    let mut total = 0.0;
    for t in tokens {
        let by_host = if host.starts_with(t.as_str()) { 60 } else if host.contains(&format!(".{t}")) { 44 } else { 0 };
        let by_title = if title.starts_with(t.as_str()) { 48 } else if word_start(&title, t) { 38 } else if title.contains(t.as_str()) { 18 } else { 0 };
        let best = match by_host.max(by_title) {
            0 if word_start(&url, t) => 20,
            0 if url.contains(t.as_str()) => 10,
            0 => return None,
            n => n,
        };
        total += f64::from(best);
    }
    total /= tokens.len().max(1) as f64;
    total += ((1.0 + c.visits as f64).log2() * 5.0).min(24.0);
    if c.last > 0 {
        total += 14.0 * (-((now - c.last) as f64) / (14.0 * 86_400_000.0)).exp();
    }
    Some(total + match c.kind { Kind::Tab => 26.0, Kind::Bookmark => 16.0, Kind::Closed => 6.0, _ => 0.0 })
}

fn key(url: &str) -> String {
    pretty_url(url).split('#').next().unwrap_or_default().to_lowercase()
}

pub fn rank(candidates: Vec<Candidate>, query: &str, limit: usize, now: i64) -> Vec<Suggestion> {
    let tokens = tokenize(query);
    let mut scored: Vec<(f64, Candidate)> = candidates
        .into_iter()
        .filter_map(|c| Some((if tokens.is_empty() { 1.0 } else { score(&c, &tokens, now)? }, c)))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Halaman yang sudah terbuka cukup muncul sebagai tab. Dua tab dengan alamat sama tetap dua tujuan berbeda.
    let mut seen: HashSet<String> = scored.iter().filter(|(_, c)| c.kind == Kind::Tab).map(|(_, c)| key(&c.url)).collect();
    scored
        .into_iter()
        .filter(|(_, c)| c.kind == Kind::Tab || seen.insert(key(&c.url)))
        .take(limit)
        .map(|(_, c)| Suggestion { title: if c.title.is_empty() { pretty_url(&c.url).into() } else { c.title }, kind: c.kind, url: c.url, id: c.id, engine: String::new() })
        .collect()
}

/// Lengkapi ketikan menjadi situs yang pernah dibuka: "git" menjadi "github.com". Porta dan skemanya ikut.
fn complete_host(typed: &str, found: &[Suggestion]) -> Option<(String, String)> {
    let t = typed.to_lowercase();
    if t.chars().count() < 2 || t.contains(|c: char| c.is_whitespace() || "/:?".contains(c)) {
        return None;
    }
    found.iter().take(4).filter(|r| r.kind != Kind::Closed).find_map(|r| {
        let u = url::Url::parse(&r.url).ok()?;
        let mut name = bare_host(&r.url);
        if !name.starts_with(&t) || name == t {
            return None;
        }
        if let Some(port) = u.port() {
            name = format!("{name}:{port}");
        }
        Some((format!("{}://{name}/", u.scheme()), name))
    })
}

/// Saran seluruhnya dari data di perangkat; ketikan tidak dikirim ke mana pun sebelum Enter.
pub fn suggest(candidates: Vec<Candidate>, query: &str, engine: &str, own: &[Engine], limit: usize, now: i64) -> Reply {
    let text = query.trim();
    if text.is_empty() {
        return Reply { rows: vec![], complete: None };
    }
    let mut found = rank(candidates, text, limit, now);
    let parsed = parse_input(text, engine, own);
    let complete = if parsed.search { complete_host(query, &found) } else { None };
    let mut rows = vec![];
    if let Some((url, host)) = &complete {
        rows.push(Suggestion { kind: Kind::Url, title: host.clone(), url: url.clone(), id: None, engine: String::new() });
        // Situs yang sudah dilengkapi di baris pertama tidak perlu diulang.
        found.retain(|r| r.kind == Kind::Tab || pretty_url(&r.url) != host);
    }
    let (kind, title) = if parsed.search { (Kind::Search, parsed.query) } else { (Kind::Url, text.into()) };
    rows.push(Suggestion { kind, title, url: parsed.url, id: None, engine: parsed.engine });
    rows.extend(found);
    rows.truncate(limit + 1);
    Reply { rows, complete: complete.map(|(_, host)| host) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(kind: Kind, title: &str, url: &str) -> Candidate {
        Candidate { title: title.into(), url: url.into(), ..Candidate::new(kind) }
    }

    #[test]
    fn semua_kata_harus_cocok_dan_aksen_diabaikan() {
        let list = || vec![c(Kind::History, "Café Résumé", "https://a.id/"), c(Kind::History, "Kopi", "https://b.id/")];
        assert_eq!(rank(list(), "resume cafe", 9, 0).len(), 1);
        assert_eq!(rank(list(), "cafe kopi", 9, 0).len(), 0);
    }

    #[test]
    fn tab_didahulukan_dan_alamat_kembar_digabung() {
        let r = rank(
            vec![
                Candidate { visits: 500, ..c(Kind::History, "Git", "https://github.com/") },
                c(Kind::Tab, "Git", "https://github.com/"),
                c(Kind::Tab, "Git", "https://github.com/#x"),
            ],
            "git", 9, 0,
        );
        assert_eq!(r.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Tab, Kind::Tab]);
    }

    #[test]
    fn nama_situs_dilengkapi() {
        let list = || vec![c(Kind::History, "GitHub", "https://www.github.com/")];
        let r = suggest(list(), "git", "google", &[], 7, 0);
        assert_eq!(r.complete.as_deref(), Some("github.com"));
        assert_eq!(r.rows.len(), 2, "situs yang sama tidak diulang: {:?}", r.rows);
        let local = suggest(vec![c(Kind::History, "Uji", "http://lokal.test:8080/a")], "lok", "google", &[], 7, 0);
        assert_eq!((local.complete.as_deref(), local.rows[0].url.as_str()), (Some("lokal.test:8080"), "http://lokal.test:8080/"));
        assert_eq!(suggest(list(), "git hub", "google", &[], 7, 0).complete, None);
        assert_eq!(suggest(list(), "kompas.com", "google", &[], 7, 0).rows[0].kind, Kind::Url);
    }
}
