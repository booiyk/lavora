//! Pembuatan jendela dan webview. Tiga jenis webview dibedakan dari labelnya:
//! `sisi-*` (bilah sisi), `dalam-*` (halaman lavora://), dan `web-*`/`popup-*` (situs, tanpa izin apa pun).
use crate::inti::{Tab, post};
use crate::session::Bounds;
use crate::urls::{host_of, is_external_allowed, is_web};
use crate::{downloads, hemat, native};
use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tauri::webview::{Color, NewWindowFeatures, NewWindowResponse, PageLoadEvent, PermissionResponse, WebviewBuilder};
use tauri::window::WindowBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl, WebviewWindowBuilder, Window, Wry};

static NEXT: AtomicU32 = AtomicU32::new(1);

/// Panggil penerima peristiwa di antarmuka Lavora.
pub fn send(view: &Webview, name: &str, data: &impl Serialize) {
    if let (Ok(n), Ok(d)) = (serde_json::to_string(name), serde_json::to_string(data)) {
        let _ = view.eval(format!("window.lavoraPeristiwa?.({n},{d})"));
    }
}

/// `lavora://pengaturan/#data` dilayani dari `lavora://localhost/pengaturan#data`,
/// karena WebView2 hanya mengenal satu host per skema.
fn internal_url(path: &str) -> WebviewUrl {
    WebviewUrl::CustomProtocol(format!("lavora://localhost/{path}").parse().expect("alamat internal selalu sah"))
}

fn is_internal(u: &Url) -> bool {
    u.scheme() == "lavora" || u.host_str() == Some("lavora.localhost")
}

pub fn window(app: &AppHandle, id: u32, secret: bool, at: Option<Bounds>, cascade: Option<Bounds>, maximized: bool) -> tauri::Result<Window> {
    let mut b = WindowBuilder::new(app, format!("jendela-{id}"))
        .title("Lavora")
        .min_inner_size(640.0, 420.0)
        .visible(false)
        .maximized(maximized)
        .background_color(if secret { Color(0x17, 0x20, 0x24, 255) } else { Color(0xe6, 0xec, 0xee, 255) });
    b = match (at, cascade) {
        (Some(b0), _) => b.position(b0.x, b0.y).inner_size(b0.width.max(640.0), b0.height.max(420.0)),
        (None, Some(c)) => b.position(c.x + 26.0, c.y + 26.0).inner_size(c.width, c.height),
        _ => {
            let (w, h) = app.primary_monitor()?.map_or((1280.0, 840.0), |m| {
                let s = m.scale_factor();
                (f64::from(m.size().width) / s - 60.0, f64::from(m.size().height) / s - 90.0)
            });
            b.inner_size(w.min(1320.0), h.min(860.0)).center()
        }
    };
    #[cfg(target_os = "macos")]
    {
        b = b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    }
    b.build()
}

const HIDDEN: (LogicalPosition<f64>, LogicalSize<f64>) = (LogicalPosition::new(0.0, 0.0), LogicalSize::new(300.0, 600.0));

/// Pengaturan yang harus sama di semua webview, karena di Windows semuanya berbagi satu proses peramban.
/// Tanpa argumen sendiri, wry mengizinkan situs memutar suara tanpa diminta.
/// Demi memori: tidak ada halaman lama atau proses cadangan yang disimpan, dan tab dari situs yang sama berbagi proses.
fn common(b: WebviewBuilder<Wry>) -> WebviewBuilder<Wry> {
    #[cfg(windows)]
    let b = {
        // Geseran dua jari di papan sentuh dikenali oleh `SWIPE`, jadi yang bawaan dimatikan supaya tidak mundur dua kali.
        const ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,BackForwardCache,SpareRendererForSitePerProcess,TouchpadOverscrollHistoryNavigation --process-per-site";
        #[cfg(feature = "uji")]
        let more = std::env::var("LAVORA_UJI_ARGUMEN").unwrap_or_default();
        #[cfg(not(feature = "uji"))]
        let more = "";
        b.additional_browser_args(&format!("{ARGS} {more}"))
    };
    #[cfg(target_os = "macos")]
    let b = match crate::profil::store() {
        Some(id) => b.profile_identifier(id),
        None => b,
    };
    // Tauri mengambil alih seret-lepas di Windows; situs membutuhkannya untuk unggah berkas.
    b.disable_drag_drop_handler()
}

pub fn shell(window: &Window, id: u32, color: Color) -> tauri::Result<Webview> {
    let b = common(WebviewBuilder::new(format!("sisi-{id}"), internal_url("sisi")))
        // WebKitGTK menyerahkan unduhan dari semua tab kepada webview yang pertama dibuat.
        .on_download(|v, e| downloads::event(v.label(), false, e))
        .background_color(color)
        .accept_first_mouse(true)
        .browser_accelerator_keys(false)
        .on_navigation(|u| is_internal(u) && u.path() == "/sisi")
        .on_new_window(|_, _| NewWindowResponse::Deny);
    window.add_child(b, HIDDEN.0, HIDDEN.1)
}

pub fn inner(window: &Window, win: u32, page: &'static str, url: &str, color: Color, _secret: bool) -> tauri::Result<Webview> {
    let path = url.split_once('#').map_or(page.to_string(), |(_, hash)| format!("{page}#{hash}"));
    let b = common(WebviewBuilder::new(format!("dalam-{win}-{page}"), internal_url(&path)))
        .background_color(color)
        .focused(false)
        .browser_accelerator_keys(false)
        .on_navigation(move |u| is_internal(u) && u.path().trim_start_matches('/') == page)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    window.add_child(b, HIDDEN.0, HIDDEN.1)
}

/// Geser dua jari di papan sentuh. WebKit mengenalinya sendiri, kecuali di tab yang baru bangun karena riwayatnya masih kosong.
/// Satu gerakan adalah deretan peristiwa roda yang rapat. Selama isinya masih bisa digulir, geseran bukan perintah.
/// Yang mengalir sejak halamannya mulai tampil adalah sisa geseran yang membawanya ke sini, jadi dianggap sudah terpakai.
/// Halaman yang sibuk baru menerima peristiwanya belakangan, jadi jeda dihitung hanya selagi halamannya sempat menggambar.
const SWIPE: &str = "let x = 0, y = 0, last = performance.now(), spent = true, fine = false, still = false, timer;
        const wait = () => {
          still = false;
          clearTimeout(timer);
          const mine = timer = setTimeout(() => requestAnimationFrame(() => { still ||= mine === timer }), 200);
        };
        requestAnimationFrame(wait);
        const holds = (el, left) => {
          if (!(el instanceof Element)) return false;
          const style = getComputedStyle(el), scrolls = el === document.scrollingElement || /auto|scroll/.test(style.overflowX);
          if (style.overscrollBehaviorX !== 'auto' && (scrolls || el === document.body)) return true;
          const room = el.scrollWidth - el.clientWidth;
          if (!scrolls || room < 2) return false;
          const at = style.direction === 'rtl' ? el.scrollLeft + room : el.scrollLeft;
          return left ? at > 1 : at < room - 1;
        };
        addEventListener('wheel', (e) => {
          if (!e.isTrusted) return;
          if (still && e.timeStamp - last > 200) { x = y = 0; spent = fine = false }
          last = e.timeStamp;
          wait();
          x += e.deltaX; y += Math.abs(e.deltaY);
          // Roda tetikus bergerak per 120, papan sentuh tidak.
          fine ||= e.wheelDeltaX % 120 !== 0;
          spent ||= e.ctrlKey || e.shiftKey || (Math.abs(e.deltaX) > Math.abs(e.deltaY) && e.composedPath().some((el) => holds(el, e.deltaX < 0)));
          if (spent || !(fine || NOTCHED) || Math.abs(x) < Math.min(400, innerWidth * .3) || y * 2 > Math.abs(x)) return;
          spent = true;
          const left = x < 0;
          // Situs yang memakai gerakan ini untuk dirinya sendiri menolaknya dulu.
          setTimeout(() => { if (!e.defaultPrevented) { quiet = Date.now() + 500; location.href = token + (left ? ':<' : ':>') } });
        }, { passive: true });";

/// Ctrl/Cmd+klik dan klik tengah membuka tab di latar. Kata kuncinya acak dan hanya ada di dalam
/// penutup skrip ini, jadi situs tidak bisa memakainya untuk membanjiri tab. `beyond`: riwayat tabnya melewati titik tidur.
fn signals(token: &str, beyond: bool) -> String {
    let mac = cfg!(target_os = "macos");
    format!(
        "(() => {{ let quiet = 0; const token = '{token}'; {}
        const go = (e) => {{
          if (!e.isTrusted || e.defaultPrevented || !(e.button === 1 || (e.button === 0 && {}))) return;
          const a = e.composedPath().find((x) => x instanceof HTMLAnchorElement && /^https?:/.test(x.href));
          if (!a) return;
          e.preventDefault();
          quiet = Date.now() + 500;
          location.href = token + ':' + encodeURIComponent(a.href) + '|' + encodeURIComponent((a.innerText || a.title || '').trim().slice(0, 120));
        }};
        addEventListener('click', go); addEventListener('auxclick', go);
        {} }})()",
        // Chromium bertanya 'tinggalkan situs ini?' sebelum tahu bahwa halamannya tidak benar-benar ditinggalkan.
        // Pendengar ini harus dipasang sebelum milik situs, karena di sini urutan pemasanganlah yang menentukan.
        if cfg!(windows) { "addEventListener('beforeunload', (e) => { if (Date.now() < quiet) e.stopImmediatePropagation() }, true);" } else { "" },
        if mac { "e.metaKey" } else { "e.ctrlKey" },
        // Uji di Linux hanya punya roda tetikus.
        if beyond || cfg!(windows) { SWIPE.replace("NOTCHED", if cfg!(target_os = "linux") { "true" } else { "false" }) } else { String::new() }
    )
}

/// WebView2 meneruskan pop-up tanpa ketukan pengguna; WebKit menolaknya sendiri, di Mac setelah diminta oleh `native::attach`.
#[cfg(windows)]
const POPUP_GUARD: &str = "(() => { const open = window.open; window.open = function () { return navigator.userActivation.isActive ? open.apply(this, arguments) : null } })()";

fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let r = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("lavora-latar-{:x}{:x}", r(), r())
}

fn base(label: String, url: &str, secret: bool) -> WebviewBuilder<Wry> {
    #[allow(unused_mut)]
    let mut b = common(WebviewBuilder::new(label, WebviewUrl::External(url.parse().unwrap_or_else(|_| "about:blank".parse().unwrap()))))
        .incognito(secret)
        .focused(false)
        .devtools(true)
        .on_permission_request(|_, _| PermissionResponse::Default)
        .on_download(move |v, e| downloads::event(v.label(), secret, e));
    if let Some(ua) = native::user_agent() {
        b = b.user_agent(&ua);
    }
    #[cfg(windows)]
    {
        b = b.initialization_script_for_all_frames(POPUP_GUARD);
    }
    b
}

pub fn site(window: &Window, win: u32, t: &Tab, secret: bool, scripts: Vec<String>, spelling: bool) -> tauri::Result<Webview> {
    let (tab, url, token) = (t.id, t.url.as_str(), token());
    let beyond = !t.prior.is_empty() || !t.later.is_empty();
    let app = window.app_handle().clone();
    #[allow(unused_mut)]
    let mut b = base(format!("web-{win}-{tab}-{}", NEXT.fetch_add(1, Ordering::Relaxed)), url, secret)
        .initialization_script(signals(&token, beyond))
        .initialization_script(hemat::WATCH)
        .on_navigation(move |u| navigation(u, win, tab, &token))
        .on_new_window(move |u, f| new_window(&app, win, tab, secret, &u, f))
        .on_document_title_changed(move |_, title| post(move |l| l.title_changed(win, tab, &title)))
        .on_page_load(move |_, p| {
            let url = p.url().to_string();
            match p.event() {
                // WebView2 juga mengabarkan halaman galatnya sendiri; yang asli dipilah di native/windows.rs.
                PageLoadEvent::Started if cfg!(windows) => {}
                PageLoadEvent::Started => post(move |l| l.page_started(win, tab, &url)),
                PageLoadEvent::Finished => post(move |l| l.page_finished(win, tab)),
            }
        });
    for js in scripts {
        b = b.initialization_script(js);
    }
    if !spelling {
        b = b.initialization_script_for_all_frames("addEventListener('DOMContentLoaded', () => { document.documentElement.spellcheck = false })");
    }
    #[cfg(target_os = "macos")]
    if secret {
        b = b.with_webview_configuration(native::private_configuration());
    }
    window.add_child(b, HIDDEN.0, HIDDEN.1)
}

fn navigation(u: &Url, win: u32, tab: u32, token: &str) -> bool {
    if let Some(target) = u.as_str().strip_prefix(token).and_then(|t| t.strip_prefix(':')) {
        if let "<" | ">" = target {
            let back = target == "<";
            post(move |l| l.swiped(win, tab, back));
            return false;
        }
        let (target, name) = target.split_once('|').unwrap_or((target, ""));
        let plain = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned();
        let (target, name) = (plain(target), plain(name));
        if is_web(&target) {
            post(move |l| {
                let win = l.home(win, tab);
                // Judul sementara; tab yang belum dimuat tetap bisa dikenali dari teks tautannya.
                if let Some(id) = l.open(win, &target, true, Some(tab))
                    && let Some(t) = l.tab_mut(win, id)
                {
                    t.title = name.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            });
        }
        return false;
    }
    match u.scheme() {
        "http" | "https" => {
            if is_internal(u) {
                return false; // situs tidak boleh membuka halaman internal
            }
            // WebKit juga mengabarkan navigasi bingkai di dalam halaman, jadi di sana ditangani saat halamannya mulai tampil.
            if cfg!(windows) && crate::alat::upgrade(u.as_str()).is_some() {
                let url = u.to_string();
                post(move |l| l.secure(win, tab, &url));
                return false;
            }
            true
        }
        "about" | "blob" | "data" | "javascript" => true,
        _ => {
            if is_external_allowed(u) {
                let url = u.to_string();
                post(move |l| l.ask_external(win, tab, url));
            }
            false
        }
    }
}

fn new_window(app: &AppHandle, win: u32, tab: u32, secret: bool, url: &Url, f: NewWindowFeatures) -> NewWindowResponse<Wry> {
    let target = url.to_string();
    // Jendela berukuran khusus, misalnya masuk dengan akun Google, tetap terhubung dengan pembukanya.
    if f.size().is_some() && (is_web(&target) || target == "about:blank") {
        match popup(app, secret, &target, f) {
            Ok(window) => return NewWindowResponse::Create { window },
            Err(e) => eprintln!("pop-up gagal dibuat: {e}"),
        }
    }
    if is_web(&target) && !is_internal(url) {
        post(move |l| _ = l.open(l.home(win, tab), &target, false, Some(tab)));
    } else if is_external_allowed(url) {
        post(move |l| l.ask_external(win, tab, target));
    }
    NewWindowResponse::Deny
}

fn popup(app: &AppHandle, secret: bool, url: &str, f: NewWindowFeatures) -> tauri::Result<tauri::WebviewWindow> {
    let label = format!("popup-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let mut b = WebviewWindowBuilder::new(app, label, WebviewUrl::External("about:blank".parse().unwrap()))
        .title(host_of(url))
        .incognito(secret)
        .window_features(f)
        .on_navigation(|u| matches!(u.scheme(), "http" | "https" | "about" | "blob" | "data") && !is_internal(u))
        .on_new_window(|u, _| {
            let u = u.to_string();
            post(move |l| {
                if let Some(w) = l.last_window() {
                    l.open(w, &u, false, None);
                }
            });
            NewWindowResponse::Deny
        })
        // Pop-up tidak punya kolom alamat, jadi nama situsnya selalu tampil di judul.
        .on_page_load(|w, p| {
            let _ = w.set_title(p.url().host_str().unwrap_or("Lavora"));
        })
        .on_download(move |v, e| downloads::event(v.label(), secret, e));
    if let Some(ua) = native::user_agent() {
        b = b.user_agent(&ua);
    }
    b.build()
}

/// Hanya WKWebView yang mengabarkannya lewat Tauri.
#[cfg(target_os = "macos")]
pub fn process_ended(v: &Webview) {
    let id: Vec<u32> = v.label().split('-').filter_map(|p| p.parse().ok()).collect();
    if let (true, [win, tab, ..]) = (v.label().starts_with("web-"), id.as_slice()) {
        let (win, tab) = (*win, *tab);
        post(move |l| {
            if let Some(url) = l.tab_mut(win, tab).map(|t| t.url.clone()) {
                l.failed(win, tab, "crash", "henti", "PROSES_BERHENTI".into(), url);
            }
        });
    } else {
        let _ = v.reload();
    }
}

/// Cari tahu mengapa sebuah alamat tidak terbuka, supaya pesannya bisa ditindaklanjuti.
pub fn diagnose(win: u32, tab: u32, url: String) {
    post(move |l| {
        let Some(turn) = l.tab_mut(win, tab).map(|t| t.turn) else { return };
        tauri::async_runtime::spawn(async move {
            let (cause, detail) = cause(&url).await;
            post(move |l| {
                // Pemeriksaannya bisa makan beberapa detik, dan sementara itu tabnya mungkin sudah menuju alamat lain.
                if l.tab_mut(win, tab).is_some_and(|t| t.turn == turn) {
                    l.failed(win, tab, "load", cause, detail, url);
                }
            });
        });
    });
}

async fn cause(url: &str) -> (&'static str, String) {
    let Ok(u) = url.parse::<Url>() else { return ("lain", String::new()) };
    let (host, port) = (u.host_str().unwrap_or_default().trim_matches(['[', ']']).to_string(), u.port_or_known_default().unwrap_or(443));
    let limit = Duration::from_secs(8);
    let found = tokio::time::timeout(limit, tokio::net::lookup_host((host.as_str(), port))).await;
    let Ok(Ok(mut found)) = found else {
        return if online() { ("nama", "DNS_TIDAK_DITEMUKAN".into()) } else { ("putus", "TIDAK_ADA_JARINGAN".into()) };
    };
    let Some(at) = found.next() else { return ("nama", "DNS_KOSONG".into()) };
    match tokio::time::timeout(limit, tokio::net::TcpStream::connect(at)).await {
        Err(_) => return ("lambat", "WAKTU_HABIS".into()),
        Ok(Err(e)) => return (if online() { "tolak" } else { "putus" }, e.to_string()),
        Ok(Ok(_)) => {}
    }
    match crate::icons::client().head(u).timeout(limit).send().await {
        Err(e) if format!("{e:?}").contains("ertificate") => ("sertifikat", "SERTIFIKAT_TIDAK_SAH".into()),
        Err(e) if e.is_timeout() => ("lambat", "WAKTU_HABIS".into()),
        _ => ("lain", "SAMBUNGAN_TERPUTUS".into()),
    }
}

/// Ada rute ke luar? `connect` pada UDP tidak mengirim apa pun.
fn online() -> bool {
    ["8.8.8.8:53", "[2001:4860:4860::8888]:53"].iter().any(|to| {
        std::net::UdpSocket::bind(if to.starts_with('[') { "[::]:0" } else { "0.0.0.0:0" }).and_then(|s| s.connect(to)).is_ok()
    })
}
