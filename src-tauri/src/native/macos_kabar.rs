//! Notifikasi situs lewat Pusat Notifikasi macOS.
use super::macos::web;
use super::macos_sandi::listen;
use super::{Notice, Reply, ask};
use crate::notifikasi;
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use objc2_web_kit::{WKContentWorld, WKUserScript, WKUserScriptInjectionTime, WKWebView};
use std::sync::Mutex;
use tauri::Webview;

pub const OWN_NOTICES: bool = true;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "LavoraPenerimaKabar"]
    struct Desk;

    unsafe impl NSObjectProtocol for Desk {}

    unsafe impl UNUserNotificationCenterDelegate for Desk {
        /// Tanpa ini macOS tidak menampilkannya selama Lavora berada di depan.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, _: &UNUserNotificationCenter, n: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            let quiet = n.request().content().interruptionLevel() == UNNotificationInterruptionLevel::Passive;
            let full = UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List | UNNotificationPresentationOptions::Sound;
            done.call((if quiet { UNNotificationPresentationOptions::List } else { full },));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn opened(&self, _: &UNUserNotificationCenter, r: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            notifikasi::clicked(&r.notification().request().identifier().to_string());
            done.call(());
        }
    }
);

/// macOS menghentikan program yang memintanya dari luar paket .app.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    let app = NSBundle::mainBundle().bundlePath().hasSuffix(ns_string!(".app"));
    app.then(UNUserNotificationCenter::currentNotificationCenter)
}

/// macOS memanggil baliknya dari utas lain, dan tipenya tidak menjamin hanya sekali.
fn once<T>(done: Reply<T>) -> impl Fn(T) {
    let done = Mutex::new(Some(done));
    move |x| {
        if let Some(done) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            done(x);
        }
    }
}

pub fn install_notices(view: &WKWebView, tab: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: dipanggil di utas utama.
    let page = unsafe { WKContentWorld::pageWorld(mtm) };
    listen(view, tab, notifikasi::EAR, &page, notifikasi::heard);
}

/// Jalankan skrip di tiap halaman berikutnya, sebelum skrip situsnya.
pub fn add_script(view: &Webview, js: &str) {
    let js = js.to_string();
    ask(view, move |v| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: panggilan biasa di utas utama.
        unsafe {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(WKUserScript::alloc(mtm), &NSString::from_str(&js), WKUserScriptInjectionTime::AtDocumentStart, true);
            web(&v).configuration().userContentController().addUserScript(&script);
        }
    });
}

/// Dipasang saat Lavora mulai, karena notifikasi lama yang diklik bisa menjadi sebab Lavora dibuka.
pub fn watch_notices() {
    let Some(center) = center() else { return };
    // SAFETY: `init` milik NSObject.
    let desk: Retained<Desk> = unsafe { msg_send![Desk::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*desk)));
    // Sisa uji sebelumnya.
    #[cfg(feature = "uji")]
    center.removeAllDeliveredNotifications();
    // Pusat Notifikasi tidak memegangnya, dan ia dibutuhkan sampai Lavora berhenti.
    std::mem::forget(desk);
}

/// Tanyakan izin macOS. Setelah pertama kali, macOS langsung mengulang jawaban lamanya.
pub fn allow_notices(done: Reply<bool>) {
    let Some(center) = center() else { return done(false) };
    let done = once(done);
    let what = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
    // Di komputer uji tidak ada yang bisa menjawabnya. LAVORA_UJI_DIALOG menampilkan pertanyaan aslinya.
    #[cfg(feature = "uji")]
    let what = if std::env::var_os("LAVORA_UJI_DIALOG").is_some() { what } else { what | UNAuthorizationOptions::Provisional };
    center.requestAuthorizationWithOptions_completionHandler(what, &RcBlock::new(move |ok: Bool, _: *mut NSError| done(ok.as_bool())));
}

pub fn show_notice(n: Notice, done: Reply<bool>) {
    let Some(center) = center() else { return done(false) };
    let c = UNMutableNotificationContent::new();
    c.setTitle(&NSString::from_str(&n.title));
    c.setSubtitle(&NSString::from_str(&n.from));
    c.setBody(&NSString::from_str(&n.body));
    c.setThreadIdentifier(&NSString::from_str(&n.from));
    if n.sound {
        c.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    if n.quiet {
        c.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
    }
    let r = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&n.key), &c, None);
    let done = once(done);
    center.addNotificationRequest_withCompletionHandler(&r, Some(&RcBlock::new(move |e: *mut NSError| {
        // SAFETY: macOS menyerahkan penunjuk yang sah atau nol.
        if let Some(e) = unsafe { e.as_ref() } {
            eprintln!("notifikasi gagal ditampilkan: {e}");
        }
        done(e.is_null());
    })));
}

pub fn withdraw_notice(key: &str) {
    if let Some(center) = center() {
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[NSString::from_str(key)]));
    }
}

/// Isi Pusat Notifikasi yang berasal dari Lavora.
#[cfg(feature = "uji")]
pub fn notices(done: Reply<Vec<Notice>>) {
    let Some(center) = center() else { return done(vec![]) };
    let done = once(done);
    center.getDeliveredNotificationsWithCompletionHandler(&RcBlock::new(move |all: std::ptr::NonNull<NSArray<UNNotification>>| {
        // SAFETY: macOS menyerahkan penunjuk yang sah selama panggilan ini.
        let all = unsafe { all.as_ref() };
        done(all.iter().map(|n| {
            let (r, c) = (n.request(), n.request().content());
            let quiet = c.interruptionLevel() == UNNotificationInterruptionLevel::Passive;
            // SAFETY: tulisan yang kosong dikembalikan macOS sebagai nol, berlawanan dengan tipenya.
            let body: Option<Retained<NSString>> = unsafe { msg_send![&c, body] };
            Notice { key: r.identifier().to_string(), title: c.title().to_string(), from: c.subtitle().to_string(), body: body.map_or(String::new(), |b| b.to_string()), sound: c.sound().is_some(), quiet }
        }).collect());
    }));
}
