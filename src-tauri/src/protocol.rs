use crate::inti::Inti;
use crate::urls::PAGES;
use tauri::http::{Response, header};
use tauri::{AppHandle, UriSchemeContext, UriSchemeResponder, Wry, http};

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; \
  connect-src ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Melayani antarmuka Lavora yang tertanam di dalam aplikasi. Situs web selalu ditolak.
pub fn serve(ctx: UriSchemeContext<'_, Wry>, req: http::Request<Vec<u8>>, reply: UriSchemeResponder) {
    let trusted = ctx.webview_label().starts_with("sisi-") || ctx.webview_label().starts_with("dalam-");
    let path = req.uri().path().trim_start_matches('/').to_string();
    if !trusted {
        return reply.respond(empty(403));
    }
    if path == "_/ikon" {
        let host = req.uri().query().and_then(|q| q.split('&').next()?.strip_prefix("h=")).unwrap_or_default();
        let host = percent_encoding::percent_decode_str(host).decode_utf8_lossy().into_owned();
        return crate::inti::post(move |l: &mut Inti| {
            reply.respond(l.db.icon(&host).ok().flatten().map_or_else(|| empty(404), |(kind, data)| ok(&kind, data)));
        });
    }
    if path.starts_with("_/") {
        return reply.respond(asset(ctx.app_handle(), &path));
    }
    // Tema dipasang sejak HTML pertama supaya halaman tidak berkedip dari terang ke gelap.
    let app = ctx.app_handle().clone();
    let win = ctx.webview_label().split('-').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
    crate::inti::post(move |l: &mut Inti| {
        let theme = if l.win(win).is_some_and(|w| w.secret) { "dark" } else { l.settings.value.theme.as_str() };
        let mut page = asset(&app, &path);
        let html = String::from_utf8_lossy(page.body()).replacen("<html", &format!("<html data-tema=\"{theme}\""), 1);
        *page.body_mut() = html.into_bytes();
        reply.respond(page);
    });
}

fn asset(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let file = match path.strip_prefix("_/") {
        Some(f) => f.to_string(),
        None if path == "sisi" || PAGES.iter().any(|p| p.0 == path) => format!("{path}.html"),
        None => return empty(404),
    };
    match app.asset_resolver().get(file) {
        Some(a) => ok(&a.mime_type, a.bytes),
        None => empty(404),
    }
}

fn ok(kind: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_SECURITY_POLICY, CSP)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(body)
        .unwrap_or_else(|_| empty(500))
}

fn empty(status: u16) -> Response<Vec<u8>> {
    let mut r = Response::new(vec![]);
    *r.status_mut() = http::StatusCode::from_u16(status).unwrap_or_default();
    r
}
