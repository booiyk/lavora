use super::{Info, Options, Permission, Progress, Reply, Shot, Steer, Trail, ask};
use crate::blokir;
use crate::commands;
use crate::inti::post;
use crate::keys::{self, Mods};
use crate::urls::{host_of, is_web, within};
use crate::{sertifikat, web};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tauri::webview::PlatformWebview;
use tauri::{AppHandle, Webview, Window};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler, ContentLoadingEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, ProcessFailedEventHandler, take_pwstr, CallDevToolsProtocolMethodCompletedHandler, DownloadStartingEventHandler,
    GetNonDefaultPermissionSettingsCompletedHandler, PermissionRequestedEventHandler, SetPermissionStateCompletedHandler, TrySuspendCompletedHandler,
    WebResourceRequestedEventHandler, FocusChangedEventHandler, GetCookiesCompletedHandler, ServerCertificateErrorDetectedEventHandler,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::core::{BOOL, HSTRING, Interface, PWSTR, Result, w};

thread_local! {
    static OPTIONS: RefCell<Options> = RefCell::default();
    static DOWNLOADS: RefCell<Vec<ICoreWebView2DownloadOperation>> = const { RefCell::new(vec![]) };
}

pub const CAN_MUTE: bool = true;

pub fn user_agent() -> Option<String> {
    None
}

/// Nama peramban yang dikirim halaman. Tidak ditanyakan ke halamannya, yang bisa mengarang isinya.
pub fn identity(view: &Webview) -> Option<String> {
    ask(view, |v| {
        let mut text = PWSTR::null();
        // SAFETY: panggilan COM pada objek hidup; `take_pwstr` membebaskan teks yang dialokasikan WebView2.
        unsafe {
            core(&v).ok()?.Settings().ok()?.cast::<ICoreWebView2Settings2>().ok()?.UserAgent(&mut text).ok()?;
            Some(take_pwstr(text))
        }
    })?
}

fn core(v: &PlatformWebview) -> Result<ICoreWebView2> {
    // SAFETY: controller hidup selama closure Tauri berjalan.
    unsafe { v.controller().CoreWebView2() }
}

/// Baca satu nilai BOOL dari antarmuka COM.
fn flag(get: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut b = BOOL::default();
    get(&mut b).is_ok() && b.as_bool()
}

pub fn attach(view: &Webview, win: u32, tab: Option<u32>) {
    let terminal = view.label().ends_with("-terminal");
    let done = ask(view, move |v| -> Result<()> {
        let mut token = 0;
        // SAFETY: seluruhnya panggilan COM pada objek hidup, di utas yang memilikinya.
        unsafe {
            v.controller().add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let (mut kind, mut code) = (COREWEBVIEW2_KEY_EVENT_KIND::default(), 0);
                    args.KeyEventKind(&mut kind)?;
                    args.VirtualKey(&mut code)?;
                    if (kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN)
                        && let Some(cmd) = keys::command(&key_name(code), mods(), terminal)
                    {
                        args.SetHandled(true)?;
                        post(move |l| {
                            let win = tab.map_or(win, |t| l.home(win, t));
                            commands::run(l, win, cmd);
                        });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let core = core(&v)?;
            if let Ok(core) = core.cast::<ICoreWebView2_4>() {
                core.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            let d = args.DownloadOperation()?;
                            DOWNLOADS.with_borrow_mut(|all| all.push(d));
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            }
            apply_options(&core)?;
            let Some(tab) = tab else { return Ok(()) };
            if let Ok(s) = core.Settings()?.cast::<ICoreWebView2Settings6>() {
                s.SetIsSwipeNavigationEnabled(true)?;
                s.SetIsPinchZoomEnabled(true)?;
            }
            v.controller().add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    #[cfg(feature = "uji")]
                    eprintln!("fokus diterima tab {tab}");
                    post(move |l| l.pane_focused(win, tab));
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    if let Some(args) = args
                        && args.PermissionKind(&mut kind).is_ok()
                        && [COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE].contains(&kind)
                    {
                        post(move |l| {
                            if let Some(t) = l.tab_mut(win, tab) {
                                t.capturing = true;
                            }
                        });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            watch_requests(&core)?;
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, _args| {
                    #[cfg(feature = "uji")]
                    if let Some(args) = _args {
                        let (mut id, mut uri) = (0, PWSTR::null());
                        args.NavigationId(&mut id)?;
                        args.Uri(&mut uri)?;
                        eprintln!("muat tab {tab}: mulai {id} {}", take_pwstr(uri));
                    }
                    post(move |l| l.navigation_started(win, tab));
                    Ok(())
                })),
                &mut token,
            )?;
            // Navigasi yang berakhir di halaman galat milik WebView2.
            let error_page = Rc::new(Cell::new(None));
            let seen = error_page.clone();
            core.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |core, args| {
                    let (Some(core), Some(args)) = (core, args) else { return Ok(()) };
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    #[cfg(feature = "uji")]
                    eprintln!("muat tab {tab}: isi {id}");
                    if flag(|b| args.IsErrorPage(b)) {
                        seen.set(Some(id));
                    } else {
                        let url = source(&core);
                        post(move |l| l.page_started(win, tab, &url));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |core, args| {
                    #[cfg(feature = "uji")]
                    if let Some(args) = &args {
                        let (mut status, mut id) = (COREWEBVIEW2_WEB_ERROR_STATUS::default(), 0);
                        args.WebErrorStatus(&mut status)?;
                        args.NavigationId(&mut id)?;
                        eprintln!("muat tab {tab}: selesai {id} berhasil {} galat {}", flag(|b| args.IsSuccess(b)), status.0);
                    }
                    let (Some(core), Some(args)) = (core, args) else { return Ok(()) };
                    if flag(|b| args.IsSuccess(b)) {
                        // Alamat yang dibuka sekali lagi berjudul sama, sedangkan WebView2 hanya mengabarkan judul yang berubah.
                        let mut text = PWSTR::null();
                        core.DocumentTitle(&mut text)?;
                        let title = take_pwstr(text);
                        post(move |l| l.title_changed(win, tab, &title));
                    } else {
                        let (mut status, mut id) = (COREWEBVIEW2_WEB_ERROR_STATUS::default(), 0);
                        args.WebErrorStatus(&mut status)?;
                        args.NavigationId(&mut id)?;
                        failed(win, tab, status, source(&core), error_page.get() == Some(id));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            if let Ok(core) = core.cast::<ICoreWebView2_14>() {
                core.add_ServerCertificateErrorDetected(
                    &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut text = PWSTR::null();
                        args.RequestUri(&mut text)?;
                        let url = take_pwstr(text);
                        let known = sertifikat::check(&url, || {
                            args.ServerCertificate().ok()?.ToPemEncoding(&mut text).ok()?;
                            Some(take_pwstr(text).into_bytes())
                        });
                        #[cfg(feature = "uji")]
                        {
                            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                            args.ErrorStatus(&mut status)?;
                            eprintln!("muat tab {tab}: sertifikat {url} galat {} dikenal {known}", status.0);
                        }
                        if known {
                            return args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW);
                        }
                        // Menurut dokumentasinya halaman bisa sudah tercatat gagal sebelum sertifikatnya terlihat di sini.
                        post(move |l| {
                            let win = l.home(win, tab);
                            l.push(win);
                        });
                        Ok(())
                    })),
                    &mut token,
                )?;
            }
            core.add_ContainsFullScreenElementChanged(
                &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
                    if let Some(core) = core {
                        let on = flag(|b| core.ContainsFullScreenElement(b));
                        post(move |l| l.theatre(win, tab, on));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |core, args| {
                    if let (Some(core), Some(args)) = (core, args) {
                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                        args.ProcessFailedKind(&mut kind)?;
                        if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                            let url = source(&core);
                            post(move |l| l.failed(win, tab, "crash", "henti", "PROSES_BERHENTI".into(), url));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    });
    if let Some(Err(e)) = done {
        eprintln!("peristiwa WebView2 gagal dipasang: {e}");
    }
}

fn source(core: &ICoreWebView2) -> String {
    let mut p = PWSTR::null();
    // SAFETY: `take_pwstr` membebaskan teks yang dialokasikan WebView2.
    unsafe { if core.Source(&mut p).is_ok() { take_pwstr(p) } else { String::new() } }
}

fn failed(win: u32, tab: u32, status: COREWEBVIEW2_WEB_ERROR_STATUS, url: String, error_page: bool) {
    let cause = match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED | COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED => return,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "nama",
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => "putus",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "lambat",
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => "tolak",
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => "sertifikat",
        // Navigasi yang menjadi unduhan, yang dihentikan, dan halaman 404 milik situs juga tercatat gagal,
        // padahal halamannya tetap tampil.
        _ if !error_page => return,
        _ => "lain",
    };
    if is_web(&url) {
        let at = url.clone();
        post(move |l| l.failed(win, tab, "load", cause, format!("WEBVIEW2_{}", status.0), at));
        if cause == "lain" {
            web::diagnose(win, tab, url);
        }
    }
}

fn mods() -> Mods {
    // SAFETY: hanya membaca keadaan papan ketik.
    let down = |k: u16| unsafe { GetKeyState(i32::from(k)) } < 0;
    Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) }
}

fn key_name(code: u32) -> String {
    match code {
        0x30..=0x39 | 0x41..=0x5a => char::from(code as u8).to_ascii_lowercase().to_string(),
        0x60..=0x69 => (code - 0x60).to_string(),
        0x70..=0x7b => format!("f{}", code - 0x6f),
        0x09 => "tab".into(),
        0x21 => "pageup".into(),
        0x22 => "pagedown".into(),
        0x25 => "left".into(),
        0x27 => "right".into(),
        0x2e => "delete".into(),
        0x6b | 0xbb => "+".into(),
        0x6d | 0xbd => "-".into(),
        0xbc => ",".into(),
        0xc0 => "`".into(),
        _ => String::new(),
    }
}

pub fn info(view: &Webview) -> Option<Info> {
    ask(view, |v| {
        let core = core(&v).ok()?;
        // SAFETY: pembacaan properti COM pada objek hidup.
        unsafe {
            let audio = core.cast::<ICoreWebView2_8>().ok();
            Some(Info {
                url: source(&core),
                can_back: flag(|b| core.CanGoBack(b)),
                can_forward: flag(|b| core.CanGoForward(b)),
                loading: None,
                audible: audio.as_ref().is_some_and(|a| flag(|b| a.IsDocumentPlayingAudio(b))),
                muted: audio.as_ref().is_some_and(|a| flag(|b| a.IsMuted(b))),
            })
        }
    })
    .flatten()
}

pub fn go(view: &Webview, back: bool) {
    // SAFETY: panggilan COM pada objek hidup.
    ask(view, move |v| core(&v).and_then(|c| unsafe { if back { c.GoBack() } else { c.GoForward() } }).is_ok());
}

pub fn stop(view: &Webview) {
    // SAFETY: panggilan COM pada objek hidup.
    ask(view, |v| core(&v).and_then(|c| unsafe { c.Stop() }).is_ok());
}

pub fn set_muted(view: &Webview, muted: bool) {
    // SAFETY: panggilan COM pada objek hidup.
    ask(view, move |v| core(&v).and_then(|c| c.cast::<ICoreWebView2_8>()).and_then(|c| unsafe { c.SetIsMuted(muted) }).is_ok());
}

/// Kembalikan halaman yang diperbesar dengan cubitan.
pub fn unpinch(view: &Webview) {
    ask(view, |v| core(&v).map(|c| devtools(&c, "Emulation.setPageScaleFactor", &serde_json::json!({ "pageScaleFactor": 1 }), |_| {})).is_ok());
}

pub fn watch_window(_window: &Window, _win: u32) {}

/// Samakan warna bilah judul dengan bilah sisi. Windows 10 mengabaikan warnanya dan hanya memakai terang atau gelap.
pub fn paint_title_bar(window: &Window, [r, g, b]: [u8; 3], dark: bool) {
    let Ok(hwnd) = window.hwnd() else { return };
    let color = u32::from_le_bytes([r, g, b, 0]);
    let text: u32 = if dark { 0x00f0_eee8 } else { 0x002c_281c };
    for (attribute, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark)), (DWMWA_CAPTION_COLOR, color), (DWMWA_TEXT_COLOR, text)] {
        // SAFETY: ketiga atribut memang bernilai 32 bit.
        let _ = unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), 4) };
    }
}

pub fn forget_private() {}

pub fn is_default_browser() -> bool {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 128];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: `size` berisi ukuran `buf` dalam bita.
    let got = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice"),
            w!("ProgId"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    got == ERROR_SUCCESS && String::from_utf16_lossy(&buf).trim_end_matches('\0') == "LavoraHTML"
}

/// Windows 10 ke atas hanya mengizinkan pengguna sendiri yang mengubahnya di Setelan.
pub fn set_default_browser(app: &AppHandle) {
    use tauri_plugin_opener::OpenerExt;
    let app = app.clone();
    std::thread::spawn(move || app.opener().open_url("ms-settings:defaultapps?registeredAppUser=Lavora", None::<String>));
}

/// Saring permintaan ke domain iklan dan pelacak. Hanya alamat yang cocok yang sampai ke sini, jadi yang lain tidak melambat.
fn unwanted(core: &ICoreWebView2, url: &str) -> bool {
    OPTIONS.with_borrow(|o| o.block && blokir::blocked(&host_of(&source(core)), &host_of(url), &o.allowed))
}

unsafe fn watch_requests(core: &ICoreWebView2) -> Result<()> {
    let mut token = 0;
    // Cara lama hanya mengabarkan halaman utama, padahal kebanyakan iklan dimuat di bingkai milik situs lain.
    let every_frame = core.cast::<ICoreWebView2_22>();
    // Membatalkan bingkainya saja tidak cukup: WebView2 boleh mengirim permintaannya sambil menunggu jawaban.
    let frames = Rc::new(RefCell::new(Vec::<String>::new()));
    let cancelled = frames.clone();
    // SAFETY: panggilan COM pada objek hidup, di utas yang memilikinya.
    unsafe {
        for d in blokir::domains() {
            // Saringan kasar saja; bintang sesudah nama mencakup nomor porta. Yang memutuskan `unwanted`.
            let at = HSTRING::from(format!("*://*{d}*/*"));
            match &every_frame {
                Ok(c) => c.AddWebResourceRequestedFilterWithRequestSourceKinds(&at, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT)?,
                Err(_) => core.AddWebResourceRequestedFilter(&at, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
            }
        }
        // Bingkai yang isinya sendiri milik jaringan iklan.
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |core, args| {
                let (Some(core), Some(args)) = (core, args) else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                #[cfg(feature = "uji")]
                {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    eprintln!("bingkai: mulai {id} {}", uri.chars().take(160).collect::<String>());
                }
                if unwanted(&core, &uri) {
                    args.SetCancel(true)?;
                    let mut all = cancelled.borrow_mut();
                    all.truncate(30);
                    all.insert(0, uri);
                }
                Ok(())
            })),
            &mut token,
        )?;
        #[cfg(feature = "uji")]
        core.add_FrameNavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let (mut status, mut id) = (COREWEBVIEW2_WEB_ERROR_STATUS::default(), 0);
                    args.WebErrorStatus(&mut status)?;
                    args.NavigationId(&mut id)?;
                    eprintln!("bingkai: selesai {id} berhasil {} galat {}", flag(|b| args.IsSuccess(b)), status.0);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |core, args| {
                let (Some(core), Some(args)) = (core, args) else { return Ok(()) };
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut context)?;
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                // Halaman utama boleh dibuka, misalnya saat iklannya sendiri diklik.
                let frame = || {
                    let mut all = frames.borrow_mut();
                    all.iter().position(|f| *f == uri).map(|i| all.remove(i)).is_some()
                };
                #[cfg(feature = "uji")]
                if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    eprintln!("dokumen diminta: {uri}, bingkai yang dibatalkan: {}", frames.borrow().join(" "));
                }
                if (context != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT || frame()) && unwanted(&core, &uri) {
                    #[cfg(feature = "uji")]
                    eprintln!("diblokir: {}", uri.chars().take(160).collect::<String>());
                    let environment = core.cast::<ICoreWebView2_2>()?.Environment()?;
                    args.SetResponse(&environment.CreateWebResourceResponse(None, 403, w!("Diblokir"), w!(""))?)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

unsafe fn apply_options(core: &ICoreWebView2) -> Result<()> {
    let o = OPTIONS.with_borrow(Clone::clone);
    // SAFETY: panggilan COM pada objek hidup.
    unsafe {
        let settings = core.Settings()?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings8>() {
            s.SetIsReputationCheckingRequired(o.warn_unsafe)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
            s.SetIsPasswordAutosaveEnabled(o.passwords)?;
            s.SetIsGeneralAutofillEnabled(o.passwords)?;
        }
    }
    Ok(())
}

pub fn configure(_app: &AppHandle, o: &Options) {
    OPTIONS.set(o.clone());
    post(crate::inti::Inti::reapply);
}

pub fn apply(view: &Webview) {
    // SAFETY: dipanggil di utas utama.
    ask(view, |v| core(&v).and_then(|c| unsafe { apply_options(&c) }).is_ok());
}

/// Tab yang tidak terlihat diminta melepas cache-nya; skripnya tetap berjalan.
pub fn background(view: &Webview, hidden: bool) {
    let level = if hidden { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    // SAFETY: panggilan COM pada objek hidup.
    ask(view, move |v| core(&v).and_then(|c| c.cast::<ICoreWebView2_19>()).and_then(|c| unsafe { c.SetMemoryUsageTargetLevel(level) }).is_ok());
}

/// Hentikan sementara seluruh prosesnya. WebView2 membangunkannya sendiri begitu ditampilkan.
pub fn suspend(view: &Webview) {
    ask(view, |v| {
        // SAFETY: panggilan COM pada objek hidup.
        core(&v).and_then(|c| c.cast::<ICoreWebView2_3>()).and_then(|c| unsafe { c.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())))) }).is_ok()
    });
}

pub fn resume(view: &Webview) {
    // SAFETY: panggilan COM pada objek hidup.
    ask(view, |v| core(&v).and_then(|c| c.cast::<ICoreWebView2_3>()).and_then(|c| unsafe { c.Resume() }).is_ok());
}

pub fn trail(view: &Webview, done: Reply<Trail>) {
    #[derive(serde::Deserialize)]
    struct Entry {
        url: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct History {
        current_index: usize,
        entries: Vec<Entry>,
    }
    let busy = info(view).is_none_or(|i| i.audible && !i.muted);
    ask(view, move |v| {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, json| {
            let mut t = Trail { busy, ..Default::default() };
            match serde_json::from_str::<History>(&json) {
                Ok(h) => {
                    let mut urls: Vec<String> = h.entries.into_iter().map(|e| e.url).collect();
                    t.forward = urls.split_off((h.current_index + 1).min(urls.len()));
                    urls.pop();
                    t.back = urls;
                }
                Err(_) => t.busy = true,
            }
            done(t);
            Ok(())
        }));
        // SAFETY: panggilan COM pada objek hidup.
        core(&v).and_then(|c| unsafe { c.CallDevToolsProtocolMethod(w!("Page.getNavigationHistory"), w!("{}"), &handler) }).is_ok()
    });
}

/// Panggil protokol alat pengembang; balasannya teks JSON.
fn devtools(core: &ICoreWebView2, method: &str, args: &serde_json::Value, done: impl FnOnce(String) + 'static) {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, json| {
        done(json);
        Ok(())
    }));
    // SAFETY: panggilan COM pada objek hidup; teksnya disalin sebelum fungsi ini kembali.
    if let Err(e) = unsafe { core.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(args.to_string()), &handler) } {
        eprintln!("{method} gagal: {e}");
    }
}

/// ExecuteScript tidak dianggap ketukan pengguna, padahal video mengambang memerlukannya.
pub fn act(view: &Webview, js: &str, done: impl Fn(String) + Send + 'static) {
    let args = serde_json::json!({ "expression": js, "userGesture": true, "returnByValue": true });
    ask(view, move |v| {
        if let Ok(c) = core(&v) {
            devtools(&c, "Runtime.evaluate", &args, done);
        }
    });
}

pub fn capture(view: &Webview, whole: bool, done: Reply<Shot>) {
    use base64::Engine;
    use serde_json::{Value, json};
    let save = move |reply: String| {
        let data = serde_json::from_str::<Value>(&reply).ok().and_then(|v| base64::engine::general_purpose::STANDARD.decode(v["data"].as_str()?).ok());
        done(data.filter(|d| !d.is_empty()).map(|d| (d, "png")));
    };
    ask(view, move |v| {
        let Ok(c) = core(&v) else { return save(String::new()) };
        if !whole {
            return devtools(&c, "Page.captureScreenshot", &json!({ "format": "png" }), save);
        }
        let again = c.clone();
        devtools(&c, "Page.getLayoutMetrics", &json!({}), move |reply| {
            let size = serde_json::from_str::<Value>(&reply).unwrap_or_default()["cssContentSize"].clone();
            // Chromium tidak bisa menggambar lebih tinggi dari 16384 titik.
            let height = size["height"].as_f64().unwrap_or(1.0).min(16_000.0);
            let clip = json!({ "x": 0, "y": 0, "width": size["width"], "height": height, "scale": 1 });
            devtools(&again, "Page.captureScreenshot", &json!({ "format": "png", "captureBeyondViewport": true, "clip": clip }), save);
        });
    });
}

pub fn memory_low() -> bool {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `dwLength` sudah berisi ukuran strukturnya.
    unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.dwMemoryLoad >= 88
}

fn download<T>(path: &str, f: impl FnOnce(&ICoreWebView2DownloadOperation) -> Result<T>) -> Option<T> {
    let same = |d: &ICoreWebView2DownloadOperation| {
        let mut p = PWSTR::null();
        // SAFETY: `take_pwstr` membebaskan teks yang dialokasikan WebView2.
        unsafe { d.ResultFilePath(&mut p).is_ok() && take_pwstr(p).eq_ignore_ascii_case(path) }
    };
    let running = |d: &ICoreWebView2DownloadOperation| {
        let mut s = COREWEBVIEW2_DOWNLOAD_STATE::default();
        // SAFETY: pembacaan properti COM.
        unsafe { d.State(&mut s) }.is_ok() && s != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED
    };
    let d = DOWNLOADS.with_borrow_mut(|all| {
        all.retain(running);
        all.iter().rev().find(|d| same(d)).cloned()
    })?;
    f(&d).ok()
}

pub fn progress(_url: &str, path: &str) -> Option<Progress> {
    download(path, |d| {
        let (mut received, mut total, mut state, mut why) = (0, 0, COREWEBVIEW2_DOWNLOAD_STATE::default(), COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default());
        // SAFETY: pembacaan properti COM pada objek hidup.
        unsafe {
            d.BytesReceived(&mut received)?;
            d.TotalBytesToReceive(&mut total)?;
            d.State(&mut state)?;
            d.InterruptReason(&mut why)?;
        }
        let paused = state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED;
        Ok(Progress { received, total: total.max(0), paused, can_pause: true })
    })
}

pub fn steer(_url: &str, path: &str, how: Steer) -> bool {
    // SAFETY: panggilan COM pada objek hidup.
    download(path, |d| unsafe {
        match how {
            Steer::Cancel => d.Cancel(),
            Steer::Pause => d.Pause(),
            Steer::Resume => d.Resume(),
        }
    })
    .is_some()
}

/// WebView2 memutus unduhan yang webview asalnya ditutup. Webview itu dikosongkan, lalu disimpan sampai unduhannya selesai.
pub fn hold(view: &Webview) -> bool {
    let _ = view.hide();
    ask(view, |v| {
        let Ok(c) = core(&v) else { return };
        let page = c.clone();
        // Tanpa skrip, halaman yang sudah ditutup pengguna tidak bisa lagi bertanya "tinggalkan situs ini?".
        devtools(&c, "Emulation.setScriptExecutionDisabled", &serde_json::json!({ "value": true }), move |_| {
            // SAFETY: panggilan COM pada objek hidup.
            let _ = unsafe { page.Navigate(w!("about:blank")) };
        });
    })
    .is_some()
}

/// Semua cookie yang terkirim ke `url`, atau seluruhnya bila kosong. Tiap cookie datang bersama nama domainnya.
fn cookies(core: &ICoreWebView2, url: &str, then: impl FnOnce(&ICoreWebView2CookieManager, Vec<(String, ICoreWebView2Cookie)>) + 'static) -> Result<()> {
    // SAFETY: panggilan COM pada objek hidup; `take_pwstr` membebaskan teks yang dialokasikan WebView2.
    unsafe {
        let jar = core.cast::<ICoreWebView2_2>()?.CookieManager()?;
        let same = jar.clone();
        let handler = GetCookiesCompletedHandler::create(Box::new(move |_, list| {
            let (mut all, mut n) = (vec![], 0);
            if let Some(list) = list {
                list.Count(&mut n)?;
                for i in 0..n {
                    let (cookie, mut domain) = (list.GetValueAtIndex(i)?, PWSTR::null());
                    cookie.Domain(&mut domain)?;
                    all.push((take_pwstr(domain).trim_start_matches('.').to_string(), cookie));
                }
            }
            then(&same, all);
            Ok(())
        }));
        jar.GetCookies(&HSTRING::from(url), &handler)
    }
}

/// Nama situs yang menaungi sebuah halaman. WebView2 tidak menyebutkannya, tetapi cookie dengan domain terluas menunjukkannya:
/// Chromium menolak cookie yang domainnya milik umum, seperti co.id.
pub fn site_of(view: &Webview, url: &str, done: Reply<String>) {
    let (url, host) = (url.to_string(), host_of(url));
    ask(view, move |v| {
        core(&v).and_then(|c| {
            cookies(&c, &url, move |_, all| {
                let names = all.into_iter().map(|c| c.0).filter(|d| within(&host, d));
                done(names.min_by_key(String::len).unwrap_or(host.clone()));
            })
        })
    });
}

/// Cookie dihapus menurut domainnya, sedangkan data lain hanya bisa dihapus per asal.
pub fn forget_site(view: &Webview, site: &str, mut origins: Vec<String>, done: Reply<()>) {
    let site = site.to_string();
    ask(view, move |v| {
        let Ok(c) = core(&v) else { return done(()) };
        let page = c.clone();
        let _ = cookies(&c, "", move |jar, all| {
            for (domain, cookie) in all.into_iter().filter(|c| within(&c.0, &site)) {
                // SAFETY: panggilan COM pada objek hidup.
                let _ = unsafe { jar.DeleteCookie(&cookie) };
                origins.extend([format!("https://{domain}"), format!("http://{domain}")]);
            }
            origins.sort();
            origins.dedup();
            let left = Rc::new((Cell::new(origins.len()), Cell::new(Some(done))));
            for origin in &origins {
                let left = left.clone();
                devtools(&page, "Storage.clearDataForOrigin", &serde_json::json!({ "origin": origin, "storageTypes": "all" }), move |_| {
                    left.0.set(left.0.get() - 1);
                    if left.0.get() == 0
                        && let Some(done) = left.1.take()
                    {
                        done(());
                    }
                });
            }
        });
    });
}

/// WebView2 menyimpan kata sandi sendiri.
pub const OWN_PASSWORDS: bool = false;

fn profile(v: &PlatformWebview) -> Result<ICoreWebView2Profile4> {
    // SAFETY: panggilan COM pada objek hidup.
    unsafe { core(v)?.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

pub fn permissions(view: &Webview, done: Reply<Vec<Permission>>) {
    ask(view, move |v| -> Result<()> {
        let handler = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
            let mut all = vec![];
            if let Some(list) = list {
                let mut n = 0;
                // SAFETY: pembacaan koleksi COM yang diserahkan kepada kita.
                unsafe {
                    list.Count(&mut n)?;
                    for i in 0..n {
                        let p = list.GetValueAtIndex(i)?;
                        let (mut kind, mut state, mut origin) = (COREWEBVIEW2_PERMISSION_KIND::default(), COREWEBVIEW2_PERMISSION_STATE::default(), PWSTR::null());
                        p.PermissionKind(&mut kind)?;
                        p.PermissionState(&mut state)?;
                        p.PermissionOrigin(&mut origin)?;
                        all.push(Permission { kind: kind.0, origin: take_pwstr(origin), allowed: state == COREWEBVIEW2_PERMISSION_STATE_ALLOW });
                    }
                }
            }
            done(all);
            Ok(())
        }));
        // SAFETY: panggilan COM pada objek hidup.
        unsafe { profile(&v)?.GetNonDefaultPermissionSettings(&handler) }
    });
}

/// Kembalikan ke "tanyakan lagi".
pub fn forget_permission(view: &Webview, kind: i32, origin: &str, done: Reply<()>) {
    set_permission(view, kind, origin, COREWEBVIEW2_PERMISSION_STATE_DEFAULT, done);
}

#[cfg(feature = "uji")]
pub fn allow_permission(view: &Webview, kind: i32, origin: &str, done: Reply<()>) {
    set_permission(view, kind, origin, COREWEBVIEW2_PERMISSION_STATE_ALLOW, done);
}

fn set_permission(view: &Webview, kind: i32, origin: &str, state: COREWEBVIEW2_PERMISSION_STATE, done: Reply<()>) {
    let origin = HSTRING::from(origin);
    ask(view, move |v| -> Result<()> {
        let handler = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
            done(());
            Ok(())
        }));
        // SAFETY: panggilan COM pada objek hidup.
        unsafe { profile(&v)?.SetPermissionState(COREWEBVIEW2_PERMISSION_KIND(kind), &origin, state, &handler) }
    });
}

/// Gerakan jari yang diizinkan: geser untuk kembali atau maju, dan cubit.
#[cfg(feature = "uji")]
pub fn gestures(view: &Webview) -> Vec<bool> {
    ask(view, |v| -> Result<Vec<bool>> {
        // SAFETY: pembacaan properti COM pada objek hidup.
        unsafe {
            let s = core(&v)?.Settings()?;
            let (swipe, pinch) = (s.cast::<ICoreWebView2Settings6>()?, s.cast::<ICoreWebView2Settings5>()?);
            Ok(vec![flag(|b| swipe.IsSwipeNavigationEnabled(b)), flag(|b| pinch.IsPinchZoomEnabled(b))])
        }
    })
    .and_then(Result::ok)
    .unwrap_or_default()
}

/// Jari buatan melewati jalan yang sama dengan jari sungguhan di papan sentuh.
#[cfg(feature = "uji")]
pub fn gesture(view: &Webview, kind: &str) -> bool {
    use serde_json::json;
    let (method, args) = match kind {
        "cubit" => ("Input.synthesizePinchGesture", json!({ "x": 300, "y": 300, "scaleFactor": 2, "gestureSourceType": "mouse" })),
        // Papan sentuh mengirim geseran mendatar sebagai roda. Roda tiruan ini mengaku sebagai roda tetikus.
        "geser" => ("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": 300, "y": 300, "deltaX": -450, "deltaY": 0 })),
        _ => return false,
    };
    ask(view, move |v| core(&v).map(|c| devtools(&c, method, &args, move |r| eprintln!("{method}: {r}"))).is_ok()).unwrap_or(false)
}
