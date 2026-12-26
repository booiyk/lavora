//! Berkas "Netscape Bookmark" yang diekspor dan diimpor Chrome, Edge, Firefox, dan Safari.
use crate::db::Bookmark;
use crate::urls::is_web;
use regex::{Captures, Regex};
use std::sync::LazyLock;

static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<h3[^>]*>(.*?)</h3>|<a\s+([^>]*)>(.*?)</a>|(<dl[^>]*>)|(</dl>)").unwrap());
static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)href\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&(#x[0-9a-f]+|#\d+|[a-z]+);").unwrap());
/// Folder bawaan peramban lain tidak perlu ikut menjadi folder di Lavora.
static ROOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(bookmarks( bar| menu| toolbar)?|favou?rites( bar)?|other bookmarks|bilah bookmark|bookmark lain|bilah favorit)$").unwrap()
});

fn decode(s: &str) -> String {
    ENTITY
        .replace_all(s, |c: &Captures| {
            let e = c[1].to_lowercase();
            let code = e.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16).ok()).or_else(|| e.strip_prefix('#').map(|d| d.parse().ok()));
            let named = match e.as_str() { "amp" => "&", "lt" => "<", "gt" => ">", "quot" => "\"", "apos" => "'", "nbsp" => " ", _ => "" };
            match code {
                Some(n) => n.and_then(char::from_u32).filter(|c| *c != '\0').map(String::from),
                None => (!named.is_empty()).then(|| named.to_string()),
            }
            .unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

fn text(s: &str) -> String {
    decode(&TAG.replace_all(s, "")).trim().to_string()
}

/// Hanya tautan http(s) yang diambil; bookmarklet `javascript:` dilewati.
pub fn parse(html: &str) -> Vec<Bookmark> {
    let mut out = vec![];
    let mut stack: Vec<String> = vec![];
    let mut pending = String::new();
    for m in TOKEN.captures_iter(html) {
        if let Some(name) = m.get(1) {
            pending = text(name.as_str());
        } else if let (Some(attrs), Some(body)) = (m.get(2), m.get(3)) {
            let url = HREF.captures(attrs.as_str()).and_then(|h| h.get(1).or(h.get(2))).map(|u| decode(u.as_str()).trim().to_string()).unwrap_or_default();
            if is_web(&url) {
                let title = Some(text(body.as_str())).filter(|t| !t.is_empty()).unwrap_or_else(|| url.clone());
                let folder = stack.iter().rev().find(|f| !f.is_empty() && !ROOT.is_match(f)).cloned().unwrap_or_default();
                out.push(Bookmark { id: 0, url, title, folder });
            }
        } else if m.get(4).is_some() {
            stack.push(std::mem::take(&mut pending));
        } else {
            stack.pop();
        }
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn export(items: &[Bookmark]) -> String {
    let link = |b: &Bookmark| format!("<DT><A HREF=\"{}\">{}</A>\n", esc(&b.url), esc(&b.title));
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    out.extend(items.iter().filter(|b| b.folder.is_empty()).map(link));
    let mut folders: Vec<&str> = vec![];
    for b in items {
        if !b.folder.is_empty() && !folders.contains(&b.folder.as_str()) {
            folders.push(&b.folder);
        }
    }
    for f in folders {
        out += &format!("<DT><H3>{}</H3>\n<DL><p>\n", esc(f));
        out.extend(items.iter().filter(|b| b.folder == f).map(link));
        out += "</DL><p>\n";
    }
    out + "</DL><p>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ekspor_chrome() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><p>
          <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bilah bookmark</H3><DL><p>
            <DT><A HREF="https://a.id/?x=1&amp;y=2" ADD_DATE="1">Satu &amp; <b>dua</b> &#39;x&#x27;</A>
            <DT><A HREF="javascript:alert(1)">Jahat</A>
            <DT><H3>Kerja</H3><DL><p><DT><A HREF='https://b.id/'></A></DL><p>
          </DL><p></DL>"#;
        let got = parse(html);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].url.as_str(), got[0].title.as_str(), got[0].folder.as_str()), ("https://a.id/?x=1&y=2", "Satu & dua 'x'", ""));
        assert_eq!((got[1].title.as_str(), got[1].folder.as_str()), ("https://b.id/", "Kerja"));
    }

    #[test]
    fn ekspor_lalu_impor_tetap_sama() {
        let b = |t: &str, f: &str| Bookmark { id: 0, url: format!("https://a.id/?q={t}&z"), title: format!("<{t}> \"&\""), folder: f.into() };
        let items = vec![b("1", ""), b("2", "Kerja & rumah"), b("3", "Kerja & rumah")];
        assert_eq!(parse(&export(&items)), items);
    }
}
