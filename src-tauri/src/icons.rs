use crate::db::Db;
use crate::inti::post;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::LazyLock;
use std::time::Duration;
use tauri::Webview;
use tauri::http::header::USER_AGENT;

const MAX: usize = 150_000;

/// Dipakai untuk ikon situs dan memeriksa penyebab halaman gagal; tanpa cookie.
pub fn client() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder().timeout(Duration::from_secs(8)).redirect(reqwest::redirect::Policy::limited(5)).build().unwrap_or_default()
    });
    &CLIENT
}

fn data_url(kind: &str, data: &[u8]) -> String {
    format!("data:{kind};base64,{}", STANDARD.encode(data))
}

pub fn cached(db: &Db, host: &str) -> Option<String> {
    db.icon(host).ok().flatten().map(|(_, data)| short(host, &data))
}

/// Alamat pendek yang dilayani protocol.rs. Gambarnya tidak ikut terkirim tiap kali bilah diperbarui.
fn short(host: &str, data: &[u8]) -> String {
    let mark = data.iter().fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(*b)));
    format!("/_/ikon?h={}&v={mark:x}", percent_encoding::utf8_percent_encode(host, percent_encoding::NON_ALPHANUMERIC))
}

/// Tanya halaman ikon mana yang ia tawarkan, lalu ambil yang pertama berhasil.
pub fn find(view: &Webview, win: u32, tab: u32, host: String) {
    const ASK: &str = "JSON.stringify([...document.querySelectorAll('link[rel~=icon i][href]')]
        .map((l) => [l.type.includes('svg') ? 64 : parseInt(l.sizes?.[0]) || 16, l.href])
        .sort((a, b) => Math.abs(a[0] - 40) - Math.abs(b[0] - 40)).map((x) => x[1])
        .concat(/^https?:$/.test(location.protocol) ? new URL('/favicon.ico', location.href).href : []).slice(0, 4))";
    let agent = crate::native::identity(view);
    let _ = view.eval_with_callback(ASK, move |reply| {
        let Ok(text) = serde_json::from_str::<String>(&reply) else { return };
        let urls: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
        let (host, agent) = (host.clone(), agent.clone());
        tauri::async_runtime::spawn(async move {
            for url in urls {
                if let Some(found) = fetch(&url, agent.as_deref()).await {
                    return post(move |l| save(l, win, tab, &host, found));
                }
            }
        });
    });
}

/// Sebagian situs, misalnya Wikipedia, menolak permintaan yang tidak menyebut perambannya.
async fn fetch(url: &str, agent: Option<&str>) -> Option<(String, Vec<u8>)> {
    if let Some(rest) = url.strip_prefix("data:image/") {
        let (kind, body) = rest.split_once(',')?;
        let data = if kind.ends_with(";base64") { STANDARD.decode(body).ok()? } else { percent_encoding::percent_decode_str(body).collect() };
        return (data.len() < MAX).then(|| (format!("image/{}", kind.split(';').next().unwrap_or_default()), data));
    }
    let ask = client().get(url);
    let ask = if let Some(a) = agent { ask.header(USER_AGENT, a) } else { ask };
    let mut res = ask.send().await.ok()?.error_for_status().ok()?;
    let kind = res.headers().get("content-type")?.to_str().ok()?.split(';').next()?.trim().to_ascii_lowercase();
    if !kind.starts_with("image/") || !kind.chars().all(|c| c.is_ascii_alphanumeric() || "/.+-".contains(c)) {
        return None;
    }
    let mut data = vec![];
    while let Some(part) = res.chunk().await.ok()? {
        data.extend_from_slice(&part);
        if data.len() > MAX {
            return None;
        }
    }
    (!data.is_empty()).then_some((kind, data))
}

fn save(l: &mut crate::inti::Inti, win: u32, tab: u32, host: &str, (kind, data): (String, Vec<u8>)) {
    let Some(w) = l.win_mut(win) else { return };
    let secret = w.secret;
    let Some(t) = w.tab_mut(tab).filter(|t| crate::urls::host_of(&t.url) == host) else { return };
    // Ikon dari jendela privat tidak pernah masuk ke basis data.
    t.icon = Some(if secret { data_url(&kind, &data) } else { short(host, &data) });
    if !secret {
        let _ = l.db.save_icon(host, &kind, &data);
    }
    l.push(win);
}
