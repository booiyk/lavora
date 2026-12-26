//! Dialog yang diharapkan situs dari sebuah peramban: alert, confirm, prompt, masuk HTTP, dan izin.
//! Unduhan yang dimulai juga dicatat di sini, supaya bisa dibatalkan.
//! Wry tidak menyediakannya, dan tanpa itu WKWebView diam saja. Metodenya ditambahkan ke delegasi milik Wry.
use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSSecureTextField, NSTextField, NSView};
use objc2_foundation::{
    NSPoint, NSRect, NSSize, NSString, NSURLAuthenticationChallenge, NSURLAuthenticationMethodDefault, NSURLAuthenticationMethodHTTPBasic,
    NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM, NSURLCredential, NSURLCredentialPersistence, NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{WKDownload, WKFrameInfo, WKMediaCaptureType, WKPermissionDecision, WKSecurityOrigin, WKWebView};
use crate::tanya;
use objc2::rc::Weak;
use std::cell::{Cell, RefCell};
use std::ffi::CStr;

type Alert = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &NSString, &WKFrameInfo, &DynBlock<dyn Fn()>);
type Confirm = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &NSString, &WKFrameInfo, &DynBlock<dyn Fn(Bool)>);
type Prompt = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &NSString, Option<&NSString>, &WKFrameInfo, &DynBlock<dyn Fn(*mut NSString)>);
type Challenge = unsafe extern "C-unwind" fn(
    &AnyObject, Sel, &WKWebView, &NSURLAuthenticationChallenge, &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
);

type Media = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &WKSecurityOrigin, &WKFrameInfo, WKMediaCaptureType, &DynBlock<dyn Fn(WKPermissionDecision)>);
type Location = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &WKSecurityOrigin, &WKFrameInfo, &DynBlock<dyn Fn(WKPermissionDecision)>);
type Became = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &AnyObject, &WKDownload);

thread_local! {
    /// Tab milik tiap webview. Pop-up tidak ada di sini karena tidak punya bilah sisi untuk bertanya.
    static TABS: RefCell<Vec<(Weak<WKWebView>, u32)>> = const { RefCell::new(vec![]) };
    /// Metode asli Wry untuk navigasi yang menjadi unduhan: dari tautan dan dari jawaban server.
    static BECAME: Cell<[Option<Became>; 2]> = const { Cell::new([None, None]) };
}

unsafe extern "C-unwind" fn became(this: &AnyObject, sel: Sel, v: &WKWebView, cause: &AnyObject, d: &WKDownload) {
    let from_response = sel == sel!(webView:navigationResponse:didBecomeDownload:);
    if let Some(original) = BECAME.get()[usize::from(from_response)] {
        // SAFETY: metode asli dipanggil dengan argumen yang persis sama.
        unsafe { original(this, sel, v, cause, d) };
    }
    super::macos_unduhan::download_started(Retained::from(d));
}

/// Sisipkan pencatatan unduhan tanpa mengubah perilaku Wry. Kelasnya dipakai bersama, jadi cukup sekali.
///
/// # Safety
/// `target` harus delegasi navigasi milik Wry.
unsafe fn watch_downloads(target: &AnyObject) {
    if BECAME.get()[1].is_some() {
        return;
    }
    let class = std::ptr::from_ref(target.class()).cast_mut();
    let swap = |s: Sel| {
        // SAFETY: tanda tangannya sama dengan metode yang digantikan.
        unsafe {
            let old = objc2::ffi::class_replaceMethod(class, s, std::mem::transmute::<Became, Imp>(became), c"v@:@@@".as_ptr());
            old.map(|i| std::mem::transmute::<Imp, Became>(i))
        }
    };
    BECAME.set([swap(sel!(webView:navigationAction:didBecomeDownload:)), swap(sel!(webView:navigationResponse:didBecomeDownload:))]);
}

/// Bentuk yang sama dengan `location.origin` di halaman.
pub fn origin_of(o: &WKSecurityOrigin) -> String {
    // SAFETY: pembacaan properti di utas utama.
    let (scheme, host, port) = unsafe { (o.protocol().to_string(), o.host().to_string(), o.port()) };
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host };
    match (scheme.as_str(), port) {
        (_, 0) | ("https", 443) | ("http", 80) => format!("{scheme}://{host}"),
        _ => format!("{scheme}://{host}:{port}"),
    }
}

/// Tanyakan di bilah sisi. WebKit menanyakannya sendiri bila halamannya tidak berada di sebuah tab.
fn ask_permission(view: &WKWebView, origin: &WKSecurityOrigin, kinds: Vec<i32>, done: &DynBlock<dyn Fn(WKPermissionDecision)>) {
    let tab = TABS.with_borrow(|all| all.iter().find(|t| t.0.load().is_some_and(|v| std::ptr::eq(&*v, view))).map(|t| t.1));
    let Some(tab) = tab.filter(|_| !kinds.is_empty()) else { return done.call((WKPermissionDecision::Prompt,)) };
    let done = done.copy();
    tanya::permission(tab, origin_of(origin), kinds, Box::new(move |yes| done.call((if yes { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny },))));
}

unsafe extern "C-unwind" fn media(_: &AnyObject, _: Sel, v: &WKWebView, origin: &WKSecurityOrigin, _: &WKFrameInfo, what: WKMediaCaptureType, done: &DynBlock<dyn Fn(WKPermissionDecision)>) {
    let kinds = match what {
        WKMediaCaptureType::Camera => vec![tanya::CAMERA],
        WKMediaCaptureType::Microphone => vec![tanya::MICROPHONE],
        WKMediaCaptureType::CameraAndMicrophone => vec![tanya::CAMERA, tanya::MICROPHONE],
        _ => vec![],
    };
    ask_permission(v, origin, kinds, done);
}

unsafe extern "C-unwind" fn location(_: &AnyObject, _: Sel, v: &WKWebView, origin: &WKSecurityOrigin, _: &WKFrameInfo, done: &DynBlock<dyn Fn(WKPermissionDecision)>) {
    ask_permission(v, origin, vec![tanya::LOCATION], done);
}

/// Tab mana saja yang memakai data yang sama, untuk pekerjaan yang tab asalnya sudah ditutup.
pub fn any_view(secret: bool) -> Option<Retained<WKWebView>> {
    // SAFETY: pembacaan properti di utas utama.
    let same = |v: &Retained<WKWebView>| unsafe { v.configuration().websiteDataStore().isPersistent() } != secret;
    TABS.with_borrow(|all| all.iter().rev().filter_map(|t| t.0.load()).find(same))
}

pub fn install(view: &WKWebView, tab: u32) {
    TABS.with_borrow_mut(|all| {
        all.retain(|t| t.0.load().is_some());
        all.push((Weak::from_retained(&Retained::from(view)), tab));
    });
    // SAFETY: tiap tanda tangan fungsi sama dengan yang diumumkan WKUIDelegate dan WKNavigationDelegate,
    // dan `Imp` hanyalah bentuk umum penunjuk fungsi Objective-C.
    unsafe {
        if let Some(d) = view.UIDelegate() {
            let o: &AnyObject = d.as_ref();
            add(o, sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:), std::mem::transmute::<Alert, Imp>(alert), c"v@:@@@@?");
            add(o, sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:), std::mem::transmute::<Confirm, Imp>(confirm), c"v@:@@@@?");
            add(
                o,
                sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
                std::mem::transmute::<Prompt, Imp>(prompt),
                c"v@:@@@@@?",
            );
            // Wry sudah menjawab permintaan kamera dan mikrofon, tetapi tidak memberitahukan jawaban pengguna. Jadi metodenya digantikan.
            let class = std::ptr::from_ref(o.class()).cast_mut();
            let s = sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:);
            objc2::ffi::class_replaceMethod(class, s, std::mem::transmute::<Media, Imp>(media), c"v@:@@@q@?".as_ptr());
            // Lokasi: nama resminya baru ada sejak macOS 27; sebelumnya metode yang sama belum diumumkan.
            for s in [sel!(webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:), sel!(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:)] {
                add(o, s, std::mem::transmute::<Location, Imp>(location), c"v@:@@@@?");
            }
            // WebKit mencatat metode yang tersedia saat delegasi dipasang, jadi pasang sekali lagi.
            view.setUIDelegate(None);
            view.setUIDelegate(Some(&d));
        }
        if let Some(d) = view.navigationDelegate() {
            watch_downloads(d.as_ref());
            add(d.as_ref(), sel!(webView:didReceiveAuthenticationChallenge:completionHandler:), std::mem::transmute::<Challenge, Imp>(challenge), c"v@:@@@?");
            view.setNavigationDelegate(None);
            view.setNavigationDelegate(Some(&d));
        }
    }
}

/// # Safety
/// `imp` harus cocok dengan tanda tangan `sel`.
unsafe fn add(target: &AnyObject, sel: Sel, imp: Imp, types: &CStr) {
    let class = std::ptr::from_ref(target.class()).cast_mut();
    // Mengembalikan false bila sudah pernah ditambahkan; itu tidak apa-apa.
    let _ = unsafe { objc2::ffi::class_addMethod(class, sel, imp, types.as_ptr()) };
}

fn who(frame: &WKFrameInfo) -> String {
    // SAFETY: pembacaan properti di utas utama.
    let host = unsafe { frame.securityOrigin().host() }.to_string();
    if host.is_empty() { "Halaman ini".into() } else { host }
}

fn panel(mtm: MainThreadMarker, title: &str, text: &str, buttons: &[&str], extra: Option<&NSView>) -> bool {
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(title));
    a.setInformativeText(&NSString::from_str(text));
    for b in buttons {
        a.addButtonWithTitle(&NSString::from_str(b));
    }
    a.setAccessoryView(extra);
    if let Some(e) = extra {
        a.layout();
        a.window().setInitialFirstResponder(Some(e));
    }
    a.runModal() == NSAlertFirstButtonReturn
}

fn field(y: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, y), NSSize::new(260.0, 24.0))
}

unsafe extern "C-unwind" fn alert(_: &AnyObject, _: Sel, _: &WKWebView, text: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
    if let Some(mtm) = MainThreadMarker::new() {
        panel(mtm, &who(frame), &text.to_string(), &["OK"], None);
    }
    done.call(());
}

unsafe extern "C-unwind" fn confirm(_: &AnyObject, _: Sel, _: &WKWebView, text: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
    let yes = MainThreadMarker::new().is_some_and(|mtm| panel(mtm, &who(frame), &text.to_string(), &["OK", "Batal"], None));
    done.call((Bool::new(yes),));
}

unsafe extern "C-unwind" fn prompt(
    _: &AnyObject, _: Sel, _: &WKWebView, text: &NSString, default: Option<&NSString>, frame: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>,
) {
    let answer = MainThreadMarker::new().and_then(|mtm| {
        let input = NSTextField::initWithFrame(NSTextField::alloc(mtm), field(0.0));
        if let Some(d) = default {
            input.setStringValue(d);
        }
        panel(mtm, &who(frame), &text.to_string(), &["OK", "Batal"], Some(&input)).then(|| input.stringValue())
    });
    done.call((answer.map_or(std::ptr::null_mut(), Retained::autorelease_ptr),));
}

unsafe extern "C-unwind" fn challenge(
    _: &AnyObject, _: Sel, _: &WKWebView, c: &NSURLAuthenticationChallenge, done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
) {
    let space = c.protectionSpace();
    let method = space.authenticationMethod();
    // SAFETY: konstanta teks yang selalu ada di Foundation.
    let ours = unsafe { [NSURLAuthenticationMethodDefault, NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM] };
    let Some(mtm) = MainThreadMarker::new().filter(|_| ours.iter().any(|m| method.isEqualToString(m))) else {
        // Sertifikat dan lainnya tetap diperiksa oleh sistem.
        return done.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, std::ptr::null_mut()));
    };
    let user = NSTextField::initWithFrame(NSTextField::alloc(mtm), field(32.0));
    let password = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), field(0.0));
    user.setPlaceholderString(Some(&NSString::from_str("Nama pengguna")));
    password.setPlaceholderString(Some(&NSString::from_str("Kata sandi")));
    let both = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 56.0)));
    both.addSubview(&user);
    both.addSubview(&password);
    let plain = !space.receivesCredentialSecurely();
    let text = match (c.previousFailureCount() > 0, plain) {
        (true, _) => "Nama pengguna atau kata sandi salah. Coba lagi.",
        (false, true) => "Situs ini meminta Anda masuk. Sambungannya tidak terenkripsi, jadi kata sandi bisa terbaca orang lain di jaringan yang sama.",
        (false, false) => "Situs ini meminta Anda masuk.",
    };
    if panel(mtm, &format!("Masuk ke {}", space.host()), text, &["Masuk", "Batal"], Some(&both)) {
        let credential = NSURLCredential::credentialWithUser_password_persistence(&user.stringValue(), &password.stringValue(), NSURLCredentialPersistence::ForSession);
        done.call((NSURLSessionAuthChallengeDisposition::UseCredential, Retained::autorelease_ptr(credential)));
    } else {
        done.call((NSURLSessionAuthChallengeDisposition::CancelAuthenticationChallenge, std::ptr::null_mut()));
    }
}
