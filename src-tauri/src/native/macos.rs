use super::{Info, Options, Reply, Shot, Trail, ask};
use crate::blokir;
use crate::inti::run;
use crate::urls::{host_of, within};
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, NSObjectProtocol, Sel};
use objc2::{msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply, NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSBundle, NSData, NSDictionary, NSError, NSString, NSURL};
use objc2_web_kit::{
    WKBackForwardListItem, WKContentRuleList, WKContentRuleListStore, WKMediaCaptureState, WKMediaPlaybackState, WKWebView, WKWebViewConfiguration, WKWebsiteDataRecord,
    WKWebsiteDataStore,
};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use tauri::{AppHandle, Webview, Window};

/// Lewat metode WebKit yang belum diumumkan, tetapi dipakai banyak peramban Mac. Bila suatu saat hilang, tombolnya diam saja.
pub const CAN_MUTE: bool = true;

fn has(v: &WKWebView, s: Sel) -> bool {
    v.respondsToSelector(s)
}

/// Keluar lewat Dock, atau karena Mac dimatikan, tidak melewati menu Lavora. Tao tidak menanyakannya,
/// jadi metodenya ditambahkan ke delegasi aplikasinya.
pub fn watch_quit() {
    unsafe extern "C-unwind" fn may_quit(_: &AnyObject, _: Sel, _: &AnyObject) -> NSApplicationTerminateReply {
        let free = Arc::new(AtomicBool::new(false));
        let answer = free.clone();
        run(Box::new(move |l| answer.store(l.quit(), Ordering::Relaxed)));
        if free.load(Ordering::Relaxed) { NSApplicationTerminateReply::TerminateNow } else { NSApplicationTerminateReply::TerminateCancel }
    }
    let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
    if let Some(d) = app.and_then(|a| a.delegate()) {
        let imp: unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply = may_quit;
        // SAFETY: tanda tangannya sama dengan yang diumumkan NSApplicationDelegate; balasannya bilangan seukuran NSUInteger.
        unsafe { super::macos_dialog::add(d.as_ref(), sel!(applicationShouldTerminate:), std::mem::transmute::<_, Imp>(imp), c"Q@:@") };
    }
}

/// WKWebView tidak menyebut dirinya Safari, sehingga banyak situs menganggapnya tidak didukung.
/// Mesinnya memang milik Safari di Mac ini, jadi versinya dibaca dari sana.
pub fn user_agent() -> Option<String> {
    static UA: LazyLock<String> = LazyLock::new(|| {
        let version = NSBundle::bundleWithPath(&NSString::from_str("/Applications/Safari.app"))
            .and_then(|b| b.objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString")))
            .and_then(|v| v.downcast::<NSString>().ok())
            .map_or_else(|| "18.0".to_string(), |v| v.to_string());
        let short: Vec<&str> = version.split('.').take(2).collect();
        format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{} Safari/605.1.15", short.join("."))
    });
    Some(UA.clone())
}

pub fn identity(_view: &Webview) -> Option<String> {
    user_agent()
}

pub fn web(v: &tauri::webview::PlatformWebview) -> &WKWebView {
    // SAFETY: Tauri menyerahkan penunjuk WKWebView yang hidup selama closure ini berjalan di utas utama.
    unsafe { &*v.inner().cast::<WKWebView>() }
}

pub fn attach(view: &Webview, win: u32, tab: Option<u32>) {
    if let Some(tab) = tab {
        ask(view, move |v| {
            // Bawaan Mac membiarkan situs membuka jendela tanpa ketukan pengguna, tidak seperti WebKit di Linux.
            // SAFETY: dipanggil di utas utama.
            unsafe {
                web(&v).configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false);
                web(&v).setAllowsBackForwardNavigationGestures(true);
                web(&v).setAllowsMagnification(true);
            }
            super::macos_dialog::install(web(&v), win, tab);
            super::macos_sandi::install_passwords(web(&v), tab);
            super::macos_kabar::install_notices(web(&v), tab);
        });
        apply(view);
    }
}

pub fn info(view: &Webview) -> Option<Info> {
    ask(view, |v| {
        let v = web(&v);
        // SAFETY: pembacaan properti biasa di utas utama.
        unsafe {
            Info {
                url: v.URL().and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default(),
                can_back: v.canGoBack(),
                can_forward: v.canGoForward(),
                loading: Some(v.isLoading()),
                audible: has(v, sel!(_isPlayingAudio)) && msg_send![v, _isPlayingAudio],
                // Bit pertama berarti suaranya dibisukan.
                muted: has(v, sel!(_mediaMutedState)) && { let state: usize = msg_send![v, _mediaMutedState]; state & 1 == 1 },
            }
        }
    })
}

pub fn go(view: &Webview, back: bool) {
    // SAFETY: dipanggil di utas utama.
    ask(view, move |v| unsafe { drop(if back { web(&v).goBack() } else { web(&v).goForward() }) });
}

pub fn stop(view: &Webview) {
    // SAFETY: dipanggil di utas utama.
    ask(view, |v| unsafe { web(&v).stopLoading() });
}

pub fn set_muted(view: &Webview, muted: bool) {
    ask(view, move |v| {
        let v = web(&v);
        if has(v, sel!(_setPageMuted:)) {
            // SAFETY: metodenya ada, dan argumennya bilangan seukuran NSUInteger.
            unsafe { msg_send![v, _setPageMuted: usize::from(muted)] }
        }
    });
}

/// Kembalikan halaman yang diperbesar dengan cubitan.
pub fn unpinch(view: &Webview) {
    // SAFETY: dipanggil di utas utama.
    ask(view, |v| unsafe { web(&v).setMagnification(1.0) });
}

/// Halaman inikah yang sedang menerima ketikan?
pub fn focused(view: &Webview) -> bool {
    ask(view, |v| {
        let v = web(&v);
        let first = v.window().and_then(|w| w.firstResponder()).and_then(|r| r.downcast::<NSView>().ok());
        first.is_some_and(|f| f.isDescendantOf(v))
    })
    .unwrap_or(false)
}

/// Yang terlihat menjadi PNG; seluruh halaman menjadi satu lembar PDF, karena WKWebView hanya menggambar bagian yang tampil.
pub fn capture(view: &Webview, whole: bool, done: Reply<Shot>) {
    ask(view, move |v| {
        let once = Cell::new(Some(done));
        let give = move |shot: Shot| {
            if let Some(done) = once.take() {
                done(shot);
            }
        };
        // SAFETY: WebKit menyalin bloknya dan memanggilnya sekali di utas utama, dengan penunjuk yang sah atau nol.
        unsafe {
            if whole {
                let block = RcBlock::new(move |data: *mut NSData, _: *mut NSError| give(data.as_ref().map(|d| (d.to_vec(), "pdf"))));
                return web(&v).createPDFWithConfiguration_completionHandler(None, &block);
            }
            let block = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
                let png = image.as_ref().and_then(|i| i.TIFFRepresentation()).and_then(|t| NSBitmapImageRep::imageRepWithData(&t));
                let png = png.and_then(|b| b.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()));
                give(png.map(|d| (d.to_vec(), "png")));
            });
            web(&v).takeSnapshotWithConfiguration_completionHandler(None, &block);
        }
    });
}

pub fn watch_window(_window: &Window, _win: u32) {}

pub fn paint_title_bar(_window: &Window, _color: [u8; 3], _dark: bool) {}

thread_local! {
    static PRIVATE: RefCell<Option<Retained<WKWebsiteDataStore>>> = const { RefCell::new(None) };
}

/// Semua tab privat berbagi satu penyimpanan sementara, supaya masuk ke sebuah situs berlaku di tab lain.
pub fn private_configuration() -> Retained<WKWebViewConfiguration> {
    let mtm = MainThreadMarker::new().expect("webview hanya dibuat di utas utama");
    // SAFETY: objek konfigurasi baru di utas utama.
    unsafe {
        let store = PRIVATE.with_borrow_mut(|s| s.get_or_insert_with(|| WKWebsiteDataStore::nonPersistentDataStore(mtm)).clone());
        let config = WKWebViewConfiguration::new(mtm);
        config.setWebsiteDataStore(&store);
        config
    }
}

/// Penyimpanan sementara lenyap bersama pemakai terakhirnya.
pub fn forget_private() {
    PRIVATE.with_borrow_mut(|s| *s = None);
}

/// Nama situs yang menaungi sebuah halaman menurut WebKit, misalnya google.com untuk mail.google.com.
pub fn site_of(view: &Webview, url: &str, done: Reply<String>) {
    let host = host_of(url);
    site_data(view, move |_, all| {
        // SAFETY: pembacaan properti di utas utama.
        let names = all.iter().map(|r| unsafe { r.displayName() }.to_string()).filter(|n| within(&host, n));
        done(names.max_by_key(String::len).unwrap_or(host.clone()));
    });
}

pub fn forget_site(view: &Webview, site: &str, _origins: Vec<String>, done: Reply<()>) {
    let site = site.to_string();
    site_data(view, move |store, all| {
        let once = Cell::new(Some(done));
        let finished = RcBlock::new(move || {
            if let Some(done) = once.take() {
                done(());
            }
        });
        // SAFETY: dipanggil di utas utama; WebKit menyalin bloknya.
        unsafe {
            let ours: Vec<_> = all.iter().filter(|r| within(&r.displayName().to_string(), &site)).cloned().collect();
            let types = WKWebsiteDataStore::allWebsiteDataTypes(MainThreadMarker::new_unchecked());
            store.removeDataOfTypes_forDataRecords_completionHandler(&types, &NSArray::from_retained_slice(&ours), &finished);
        }
    });
}

fn site_data(view: &Webview, then: impl FnOnce(&WKWebsiteDataStore, Vec<Retained<WKWebsiteDataRecord>>) + Send + 'static) {
    ask(view, move |v| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: seluruhnya di utas utama, dan WebKit memanggil baliknya di utas yang sama dengan daftar yang sah.
        unsafe {
            let store = web(&v).configuration().websiteDataStore();
            let (same, once) = (store.clone(), Cell::new(Some(then)));
            let got = RcBlock::new(move |all: NonNull<NSArray<WKWebsiteDataRecord>>| {
                if let Some(then) = once.take() {
                    then(&same, all.as_ref().to_vec());
                }
            });
            store.fetchDataRecordsOfTypes_completionHandler(&WKWebsiteDataStore::allWebsiteDataTypes(mtm), &got);
        }
    });
}

pub fn is_default_browser() -> bool {
    let me = NSBundle::mainBundle().bundleURL();
    NSURL::URLWithString(&NSString::from_str("https://example.com"))
        .and_then(|u| NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&u))
        .is_some_and(|app| app.path() == me.path())
}

/// macOS sendiri yang meminta persetujuan pengguna.
pub fn set_default_browser(_app: &AppHandle) {
    let me = NSBundle::mainBundle().bundleURL();
    let done = RcBlock::new(|_: *mut NSError| crate::inti::post(|l| l.refresh_pages()));
    for scheme in ["http", "https"] {
        NSWorkspace::sharedWorkspace().setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(&me, &NSString::from_str(scheme), Some(&done));
    }
}

thread_local! {
    static RULES: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
    static TURN: Cell<u32> = const { Cell::new(0) };
}

pub fn trail(view: &Webview, done: Reply<Trail>) {
    ask(view, move |v| {
        let v = web(&v);
        let url = |i: Retained<WKBackForwardListItem>| {
            // SAFETY: pembacaan properti di utas utama.
            unsafe { i.URL() }.absoluteString().map(|s| s.to_string())
        };
        // SAFETY: pembacaan properti di utas utama.
        let t = unsafe {
            let list = v.backForwardList();
            Trail {
                back: list.backList().iter().filter_map(url).collect(),
                forward: list.forwardList().iter().filter_map(url).collect(),
                busy: v.cameraCaptureState() != WKMediaCaptureState::None || v.microphoneCaptureState() != WKMediaCaptureState::None,
            }
        };
        let once = Cell::new(Some((t, done)));
        let block = RcBlock::new(move |state: WKMediaPlaybackState| {
            if let Some((t, done)) = once.take() {
                done(Trail { busy: t.busy || state == WKMediaPlaybackState::Playing, ..t });
            }
        });
        // SAFETY: WebKit menyalin bloknya dan memanggilnya sekali di utas utama.
        unsafe { v.requestMediaPlaybackStateWithCompletionHandler(&block) };
    });
}

/// WebKit sendiri yang menangguhkan halaman yang tidak terlihat.
pub fn background(_view: &Webview, _hidden: bool) {}
pub fn suspend(_view: &Webview) {}
pub fn resume(_view: &Webview) {}

pub fn memory_low() -> bool {
    unsafe extern "C" {
        fn sysctlbyname(name: *const std::ffi::c_char, old: *mut std::ffi::c_void, size: *mut usize, new: *mut std::ffi::c_void, new_size: usize) -> i32;
    }
    // 1 normal, 2 peringatan, 4 genting.
    let (mut level, mut size) = (1i32, size_of::<i32>());
    // SAFETY: `size` berisi ukuran `level`, dan nilainya tidak diubah.
    let ok = unsafe { sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0) } == 0;
    ok && level >= 2
}

/// Susun aturan pemblokir, lalu pasang di semua webview yang sudah ada.
pub fn configure(_app: &AppHandle, o: &Options) {
    // WebKit membaca pilihan ini dari pengaturan aplikasi saat halaman dibuat.
    objc2_foundation::NSUserDefaults::standardUserDefaults().setBool_forKey(o.spelling, objc2_foundation::ns_string!("WebContinuousSpellCheckingEnabled"));
    let turn = TURN.get() + 1;
    TURN.set(turn);
    // SAFETY: seluruhnya di utas utama, dan WebKit memanggil baliknya di utas yang sama.
    let store = MainThreadMarker::new().filter(|_| o.block).and_then(|m| unsafe { WKContentRuleListStore::defaultStore(m) });
    let Some(store) = store else {
        RULES.set(None);
        return crate::inti::post(crate::inti::Inti::reapply);
    };
    let done = RcBlock::new(move |list: *mut WKContentRuleList, e: *mut NSError| {
        // SAFETY: WebKit menyerahkan penunjuk yang sah atau nol.
        let (list, e) = unsafe { (Retained::retain(list), e.as_ref()) };
        if let Some(e) = e {
            eprintln!("aturan pemblokir gagal disusun: {}", e.localizedDescription());
        }
        // Hasil lama yang datang terlambat tidak boleh menimpa yang baru.
        if list.is_some() && turn == TURN.get() {
            RULES.set(list);
            crate::inti::post(crate::inti::Inti::reapply);
        }
    });
    let (name, rules) = (NSString::from_str("lavora"), NSString::from_str(&blokir::rules(&o.allowed)));
    // SAFETY: argumennya hidup selama panggilan.
    unsafe { store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&name), Some(&rules), Some(&done)) };
}

pub fn apply(view: &Webview) {
    ask(view, |v| {
        // SAFETY: dipanggil di utas utama.
        unsafe {
            let c = web(&v).configuration().userContentController();
            c.removeAllContentRuleLists();
            RULES.with_borrow(|r| {
                if let Some(r) = r {
                    c.addContentRuleList(r);
                }
            });
        }
    });
}

/// Gerakan jari yang diizinkan: geser untuk kembali atau maju, dan cubit.
#[cfg(feature = "uji")]
pub fn gestures(view: &Webview) -> Vec<bool> {
    // SAFETY: pembacaan properti di utas utama.
    ask(view, |v| unsafe { vec![web(&v).allowsBackForwardNavigationGestures(), web(&v).allowsMagnification()] }).unwrap_or_default()
}

/// Geser memakai jalan yang juga dipakai uji milik WebKit sendiri; hanya bekerja bila gerakannya diizinkan.
#[cfg(feature = "uji")]
pub fn gesture(view: &Webview, kind: &str) -> bool {
    let kind = kind.to_string();
    ask(view, move |v| {
        let v = web(&v);
        // SAFETY: metode tersembunyinya diperiksa dulu, tidak menerima argumen, dan mengembalikan BOOL.
        unsafe {
            match kind.as_str() {
                "cubit" => v.setMagnification(2.0),
                "geser" if !has(v, sel!(_beginBackSwipeForTesting)) => return false,
                "geser" => {
                    let begun: bool = msg_send![v, _beginBackSwipeForTesting];
                    return begun && msg_send![v, _completeBackSwipeForTesting];
                }
                _ => return false,
            }
        }
        true
    })
    .unwrap_or(false)
}
