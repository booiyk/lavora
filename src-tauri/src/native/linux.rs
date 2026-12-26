//! WebKitGTK. Dipakai untuk pengembangan dan uji otomatis; Lavora dirilis untuk Mac dan Windows.
use super::{Heard, Info, Notice, Options, Progress, Reply, Shot, Steer, Trail, ask};
use crate::blokir;
use crate::inti::post;
use crate::keys::{self, Mods};
use crate::urls::{host_of, origin_of, within};
use crate::{commands, notifikasi, sandi, sertifikat, tanya, terminal, web};
use gtk::gdk::ModifierType;
use gtk::gio::TlsCertificate;
use gtk::glib::Propagation;
use gtk::prelude::*;
use tauri::{AppHandle, Webview, Window};
use gtk::glib::translate::{ToGlibPtr, from_glib_full};
use std::cell::{Cell, RefCell};
use webkit2gtk::{
    BackForwardListExt, BackForwardListItemExt, Download, DownloadExt, GeolocationPermissionRequest, MediaCaptureState, NetworkError, PermissionRequestExt, PolicyError, SettingsExt, SnapshotOptions, SnapshotRegion, URIResponseExt, UserContentInjectedFrames, UserContentManagerExt,
    UserMediaPermissionRequest, UserMediaPermissionRequestExt, UserScript, UserScriptInjectionTime,
    WebContextExt, WebView, WebViewExt, WebsiteData, WebsiteDataManager, WebsiteDataManagerExt, WebsiteDataManagerExtManual, WebsiteDataTypes, ffi,
};

type Filter = *mut ffi::WebKitUserContentFilter;
thread_local! {
    static DOWNLOADS: RefCell<Vec<Download>> = const { RefCell::new(vec![]) };
    static CONTEXTS: RefCell<Vec<webkit2gtk::WebContext>> = const { RefCell::new(vec![]) };
    static FILTER: Cell<Filter> = const { Cell::new(std::ptr::null_mut()) };
    static TURN: Cell<u32> = const { Cell::new(0) };
}

pub const CAN_MUTE: bool = true;

pub fn user_agent() -> Option<String> {
    None
}

/// Nama peramban yang dikirim halaman. Tidak ditanyakan ke halamannya, yang bisa mengarang isinya.
pub fn identity(view: &Webview) -> Option<String> {
    ask(view, |v| WebViewExt::settings(&v.inner())?.user_agent().map(String::from))?
}

/// Mac tidak mengabarkan kegagalan. Uji bisa meniru keadaan itu di Linux.
pub fn attach(view: &Webview, win: u32, tab: Option<u32>) {
    ask(view, |v| watch_downloads(&v.inner()));
    let Some(tab) = tab else { return };
    apply(view);
    ask(view, move |v| {
        let v: WebView = v.inner();
        watch_permissions(&v, tab);
        if OWN_PASSWORDS {
            install_passwords(&v, tab);
        }
        if OWN_NOTICES {
            listen(&v, tab, notifikasi::EAR, None, notifikasi::heard);
        }
        if let Some(s) = WebViewExt::settings(&v) {
            s.set_enable_page_cache(false);
            s.set_enable_back_forward_navigation_gestures(true);
        }
        v.connect_load_failed(move |_, _, url, e| {
            // Bukan galat jaringan berarti navigasi dialihkan, misalnya menjadi unduhan.
            if !e.matches(PolicyError::FrameLoadInterruptedByPolicyChange) && !e.matches(NetworkError::Cancelled) && !e.is::<webkit2gtk::PluginError>() {
                web::diagnose(win, tab, url.to_string());
            }
            true
        });
        v.connect_load_failed_with_tls_errors(move |_, url, cert, _| {
            let url = url.to_string();
            sertifikat::check(&url, || cert.certificate_pem().map(|p| p.as_bytes().to_vec()));
            post(move |l| l.failed(win, tab, "load", "sertifikat", "SERTIFIKAT_TIDAK_SAH".into(), url));
            true
        });
        v.connect_web_process_terminated(move |v, reason| {
            let (url, reason) = (v.uri().unwrap_or_default().to_string(), format!("{reason:?}"));
            post(move |l| l.failed(win, tab, "crash", "henti", reason, url));
        });
        v.connect_focus_in_event(move |_, _| {
            post(move |l| l.pane_focused(win, tab));
            Propagation::Proceed
        });
        v.connect_enter_fullscreen(move |_| {
            post(move |l| l.theatre(win, tab, true));
            false
        });
        v.connect_leave_fullscreen(move |_| {
            post(move |l| l.theatre(win, tab, false));
            false
        });
    });
}

pub fn trust(view: &Webview, url: &str, proof: Vec<u8>) {
    let host = host_of(url);
    ask(view, move |v| {
        if let (Some(c), Ok(cert)) = (v.inner().web_context(), TlsCertificate::from_pem(&String::from_utf8_lossy(&proof))) {
            c.allow_tls_certificate_for_host(&cert, &host);
        }
    });
}

pub fn info(view: &Webview) -> Option<Info> {
    ask(view, |v| {
        let v = v.inner();
        Info {
            url: v.uri().unwrap_or_default().to_string(),
            can_back: v.can_go_back(),
            can_forward: v.can_go_forward(),
            loading: Some(v.is_loading()),
            audible: v.is_playing_audio(),
            muted: v.is_muted(),
        }
    })
}

pub fn go(view: &Webview, back: bool) {
    ask(view, move |v| if back { v.inner().go_back() } else { v.inner().go_forward() });
}

pub fn stop(view: &Webview) {
    ask(view, |v| v.inner().stop_loading());
}

pub fn set_muted(view: &Webview, muted: bool) {
    ask(view, move |v| v.inner().set_is_muted(muted));
}

pub fn watch_window(window: &Window, win: u32) {
    let Ok(w) = window.gtk_window() else { return };
    w.connect_key_press_event(move |_, e| {
        let state = e.state();
        let mods = Mods {
            ctrl: state.contains(ModifierType::CONTROL_MASK),
            shift: state.contains(ModifierType::SHIFT_MASK),
            alt: state.contains(ModifierType::MOD1_MASK),
        };
        let name = e.keyval().to_lower().name().unwrap_or_default().to_lowercase();
        let key = match name.as_str() {
            "iso_left_tab" => "tab",
            "page_down" | "kp_page_down" => "pagedown",
            "page_up" | "kp_page_up" => "pageup",
            "comma" => ",",
            "equal" => "=",
            "plus" | "kp_add" => "+",
            "minus" | "kp_subtract" => "-",
            "grave" => "`",
            k => k,
        };
        match keys::command(key, mods, terminal::FOCUSED.load(std::sync::atomic::Ordering::Relaxed)) {
            Some(cmd) => {
                post(move |l| commands::run(l, win, cmd));
                Propagation::Stop
            }
            None => Propagation::Proceed,
        }
    });
}

pub fn paint_title_bar(_window: &Window, _color: [u8; 3], _dark: bool) {}

pub fn forget_private() {}

pub fn is_default_browser() -> bool {
    false
}

pub fn set_default_browser(_app: &AppHandle) {}

fn watch_downloads(v: &WebView) {
    let Some(context) = v.context() else { return };
    if CONTEXTS.with_borrow(|all| all.contains(&context)) {
        return;
    }
    context.connect_download_started(|_, d| {
        DOWNLOADS.with_borrow_mut(|all| all.push(d.clone()));
        d.connect_finished(|d| DOWNLOADS.with_borrow_mut(|all| all.retain(|x| x != d)));
    });
    CONTEXTS.with_borrow_mut(|all| all.push(context));
}

fn download<T>(path: &str, f: impl FnOnce(&Download) -> T) -> Option<T> {
    let d = DOWNLOADS.with_borrow(|all| all.iter().find(|d| d.destination().is_some_and(|x| x.strip_prefix("file://").unwrap_or(&x) == path)).cloned())?;
    Some(f(&d))
}

pub fn progress(_url: &str, path: &str) -> Option<Progress> {
    download(path, |d| Progress {
        received: d.received_data_length() as i64,
        total: d.response().map_or(0, |r| r.content_length() as i64),
        ..Default::default()
    })
}

pub fn steer(_url: &str, path: &str, how: Steer) -> bool {
    how == Steer::Cancel && download(path, Download::cancel).is_some()
}

pub fn trail(view: &Webview, done: Reply<Trail>) {
    let got = ask(view, |v| {
        let v = v.inner();
        let urls = |l: Vec<webkit2gtk::BackForwardListItem>| l.iter().filter_map(|i| i.uri()).map(String::from).collect::<Vec<_>>();
        let list = v.back_forward_list();
        // WebKit mengurutkan keduanya dari yang terdekat dengan halaman sekarang.
        let mut back = list.as_ref().map(|l| urls(l.back_list())).unwrap_or_default();
        back.reverse();
        let capturing = [v.camera_capture_state(), v.microphone_capture_state(), v.display_capture_state()].iter().any(|s| *s != MediaCaptureState::None);
        Trail { back, forward: list.map(|l| urls(l.forward_list())).unwrap_or_default(), busy: capturing || v.is_playing_audio() }
    });
    done(got.unwrap_or(Trail { busy: true, ..Default::default() }));
}

pub fn capture(view: &Webview, whole: bool, done: Reply<Shot>) {
    let done = Cell::new(Some(done));
    ask(view, move |v| {
        let region = if whole { SnapshotRegion::FullDocument } else { SnapshotRegion::Visible };
        v.inner().snapshot(region, SnapshotOptions::NONE, gtk::gio::Cancellable::NONE, move |r| {
            let mut png = vec![];
            let ok = r.is_ok_and(|s| s.write_to_png(&mut png).is_ok());
            if let Some(done) = done.take() {
                done(ok.then_some((png, "png")));
            }
        });
    });
}

pub fn background(_view: &Webview, _hidden: bool) {}
pub fn suspend(_view: &Webview) {}
pub fn resume(_view: &Webview) {}

pub fn memory_low() -> bool {
    #[cfg(feature = "uji")]
    if std::env::var_os("LAVORA_UJI_SEMPIT").is_some() {
        return true;
    }
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let read = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok());
    matches!((read("MemAvailable:"), read("MemTotal:")), (Some(free), Some(all)) if free * 10 < all)
}

/// Susun aturan pemblokir, lalu pasang di semua webview yang sudah ada.
pub fn configure(app: &AppHandle, o: &Options) {
    let turn = TURN.get() + 1;
    TURN.set(turn);
    if !o.block {
        FILTER.set(std::ptr::null_mut());
        return post(crate::inti::Inti::reapply);
    }
    use tauri::Manager;
    let Ok(dir) = app.path().app_cache_dir() else { return };
    let dir = dir.join("aturan");
    let _ = std::fs::create_dir_all(&dir);
    unsafe extern "C" fn done(store: *mut gtk::glib::gobject_ffi::GObject, result: *mut gtk::gio::ffi::GAsyncResult, turn: gtk::glib::ffi::gpointer) {
        let mut error = std::ptr::null_mut();
        // SAFETY: `store` adalah objek yang memulai penyimpanan ini.
        let f = unsafe { ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error) };
        if !error.is_null() {
            // SAFETY: kepemilikan galat diserahkan kepada kita.
            eprintln!("aturan pemblokir gagal disusun: {}", unsafe { from_glib_full::<_, gtk::glib::Error>(error) });
        }
        // Hasil lama yang datang terlambat tidak boleh menimpa yang baru.
        if !f.is_null() && turn as usize == TURN.get() as usize {
            FILTER.set(f);
            post(crate::inti::Inti::reapply);
        }
    }
    let rules = gtk::glib::Bytes::from_owned(blokir::rules(&o.allowed).into_bytes());
    // SAFETY: argumennya hidup selama panggilan; WebKit menyalin yang ia perlukan dan memegang `store` sampai selesai.
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(dir.to_string_lossy().as_ref().to_glib_none().0);
        ffi::webkit_user_content_filter_store_save(store, "lavora".to_glib_none().0, rules.to_glib_none().0, std::ptr::null_mut(), Some(done), turn as usize as _);
    }
}

pub fn apply(view: &Webview) {
    ask(view, |v| {
        let Some(m) = v.inner().user_content_manager() else { return };
        m.remove_all_filters();
        let f = FILTER.get();
        if !f.is_null() {
            // SAFETY: filter dipegang selama aplikasi hidup, dan `m` objek yang sah.
            unsafe { ffi::webkit_user_content_manager_add_filter(m.to_glib_none().0, f) };
        }
    });
}

/// Penyimpan kata sandi milik Lavora ditujukan untuk Mac. Di sini ia hanya ada untuk uji, dengan kunci tetap.
pub const OWN_PASSWORDS: bool = cfg!(feature = "uji");
const APART: &str = "lavora";

/// Dengarkan pesan dari skrip. Dunia skrip yang kosong berarti dunia milik halamannya.
fn listen(v: &WebView, tab: u32, name: &str, world: Option<&str>, heard: Heard) {
    let Some(m) = v.user_content_manager() else { return };
    let view = v.downgrade();
    m.connect_script_message_received(Some(name), move |_, r| {
        if let (Some(v), Some(text)) = (view.upgrade(), r.js_value()) {
            heard(tab, v.uri().and_then(|u| origin_of(&u)).unwrap_or_default(), &text.to_string());
        }
    });
    // SAFETY: teksnya hidup selama panggilan.
    unsafe {
        match world {
            Some(world) => ffi::webkit_user_content_manager_register_script_message_handler_in_world(m.to_glib_none().0, name.to_glib_none().0, world.to_glib_none().0),
            None => ffi::webkit_user_content_manager_register_script_message_handler(m.to_glib_none().0, name.to_glib_none().0),
        };
    }
}

/// Pasang skrip kata sandi di dunia skrip yang tidak terlihat oleh halamannya.
fn install_passwords(v: &WebView, tab: u32) {
    let Some(m) = v.user_content_manager() else { return };
    listen(v, tab, sandi::EAR, Some(APART), sandi::heard);
    m.add_script(&UserScript::for_world(sandi::SCRIPT, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, APART, &[], &[]));
}

pub fn run_apart(view: &Webview, js: String) {
    ask(view, move |v| {
        let nothing: *mut std::ffi::c_void = std::ptr::null_mut();
        // SAFETY: skripnya disalin WebKit sebelum panggilan ini selesai, dan hasilnya tidak diminta.
        unsafe { ffi::webkit_web_view_evaluate_javascript(v.inner().to_glib_none().0, js.to_glib_none().0, -1, APART.to_glib_none().0, std::ptr::null(), nothing.cast(), None, nothing.cast()) };
    });
}

/// Nama situs yang menaungi sebuah halaman menurut WebKit, misalnya google.com untuk mail.google.com.
pub fn site_of(view: &Webview, url: &str, done: Reply<String>) {
    let host = host_of(url);
    site_data(view, move |_, all| {
        let names = all.iter().filter_map(WebsiteData::name).map(String::from).filter(|n| within(&host, n));
        done(names.max_by_key(String::len).unwrap_or(host.clone()));
    });
}

pub fn forget_site(view: &Webview, site: &str, _origins: Vec<String>, done: Reply<()>) {
    let site = site.to_string();
    site_data(view, move |m, all| {
        let ours: Vec<&WebsiteData> = all.iter().filter(|d| d.name().is_some_and(|n| within(&n, &site))).collect();
        m.remove(WebsiteDataTypes::ALL, &ours, gtk::gio::Cancellable::NONE, move |_| done(()));
    });
}

fn site_data(view: &Webview, then: impl FnOnce(&WebsiteDataManager, Vec<WebsiteData>) + Send + 'static) {
    ask(view, move |v| {
        let Some(m) = v.inner().website_data_manager() else { return };
        let data = m.clone();
        m.fetch(WebsiteDataTypes::ALL, gtk::gio::Cancellable::NONE, move |all| then(&data, all.unwrap_or_default()));
    });
}

/// Jalankan skrip di tiap halaman berikutnya, sebelum skrip situsnya.
pub fn add_script(view: &Webview, js: &str) {
    let js = js.to_string();
    ask(view, move |v| {
        if let Some(m) = v.inner().user_content_manager() {
            m.add_script(&UserScript::new(&js, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, &[], &[]));
        }
    });
}

/// Notifikasi situs ditujukan untuk Mac. Di sini ia hanya dicatat untuk uji, tidak ditampilkan.
pub const OWN_NOTICES: bool = cfg!(feature = "uji");
thread_local!(static NOTICES: RefCell<Vec<Notice>> = const { RefCell::new(vec![]) });

pub fn allow_notices(done: Reply<bool>) {
    done(OWN_NOTICES);
}

pub fn show_notice(n: Notice, done: Reply<bool>) {
    withdraw_notice(&n.key);
    NOTICES.with_borrow_mut(|all| all.push(n));
    done(OWN_NOTICES);
}

pub fn withdraw_notice(key: &str) {
    NOTICES.with_borrow_mut(|all| all.retain(|n| n.key != key));
}

#[cfg(feature = "uji")]
pub fn notices(done: Reply<Vec<Notice>>) {
    done(NOTICES.with_borrow(Vec::clone));
}

pub fn vault_key() -> Result<[u8; 32], String> {
    if OWN_PASSWORDS { Ok([7; 32]) } else { Err("hanya tersedia di Mac".into()) }
}

pub fn confirm_owner(_why: &str, done: Reply<bool>) {
    done(OWN_PASSWORDS);
}

pub fn copy_secret(text: &str) {
    let board = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
    board.set_text(text);
    let mine = text.to_string();
    gtk::glib::timeout_add_seconds_local_once(60, move || {
        if board.wait_for_text().is_some_and(|now| now == mine) {
            board.set_text("");
        }
    });
}

/// Situs meminta kamera, mikrofon, atau lokasi.
fn watch_permissions(v: &WebView, tab: u32) {
    v.connect_permission_request(move |v, r| {
        let kinds = if r.is::<GeolocationPermissionRequest>() {
            vec![tanya::LOCATION]
        } else if let Some(m) = r.downcast_ref::<UserMediaPermissionRequest>() {
            [(m.is_for_audio_device(), tanya::MICROPHONE), (m.is_for_video_device(), tanya::CAMERA)].iter().filter(|k| k.0).map(|k| k.1).collect()
        } else {
            vec![]
        };
        let origin = v.uri().and_then(|u| u.parse::<tauri::Url>().ok()).map(|u| u.origin().ascii_serialization());
        let Some(origin) = origin.filter(|_| !kinds.is_empty()) else { return false };
        let r = r.clone();
        tanya::permission(tab, origin, kinds, Box::new(move |yes| if yes { r.allow() } else { r.deny() }));
        true
    });
}

/// Gerakan jari yang diizinkan. WebKitGTK selalu menerima cubitan, jadi yang dilaporkan hanya geser untuk kembali.
#[cfg(feature = "uji")]
pub fn gestures(view: &Webview) -> Vec<bool> {
    ask(view, |v| WebViewExt::settings(&v.inner()).map(|s| s.enables_back_forward_navigation_gestures())).flatten().into_iter().collect()
}

/// Layar maya tidak punya papan sentuh.
#[cfg(feature = "uji")]
pub fn gesture(_view: &Webview, _kind: &str) -> bool {
    false
}
