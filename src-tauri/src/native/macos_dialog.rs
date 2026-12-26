//! Dialog yang diharapkan situs dari sebuah peramban: alert, confirm, prompt, masuk HTTP, dan izin.
//! Unduhan yang dimulai juga dicatat di sini, supaya bisa dibatalkan.
//! Wry tidak menyediakannya, dan tanpa itu WKWebView diam saja. Metodenya ditambahkan ke delegasi milik Wry.
use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSSecureTextField, NSTextField, NSView};
use objc2_foundation::{
    NSError, NSHTTPURLResponse, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLAuthenticationChallenge, NSURLAuthenticationMethodDefault, NSURLAuthenticationMethodHTTPBasic,
    NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM, NSURLAuthenticationMethodServerTrust, NSURLCredential, NSURLCredentialPersistence, NSURLErrorFailingURLErrorKey, NSURLSessionAuthChallengeDisposition,
};
use objc2_security::{SecCertificate, SecTrust};
use objc2_web_kit::{WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigationResponse, WKNavigationResponsePolicy, WKPermissionDecision, WKSecurityOrigin, WKWebView};
use crate::inti::post;
use crate::{sertifikat, tanya, web};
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
type Failed = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, *mut AnyObject, &NSError);
type Decided = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &WKNavigationResponse, &DynBlock<dyn Fn(WKNavigationResponsePolicy)>);

thread_local! {
    /// Jendela dan tab milik tiap webview. Pop-up tidak ada di sini karena tidak punya bilah sisi untuk bertanya.
    static TABS: RefCell<Vec<(Weak<WKWebView>, u32, u32)>> = const { RefCell::new(vec![]) };
    /// Metode asli Wry untuk navigasi yang menjadi unduhan: dari tautan dan dari jawaban server.
    static BECAME: Cell<[Option<Became>; 2]> = const { Cell::new([None, None]) };
    /// Metode asli Wry untuk jawaban server.
    static DECIDED: Cell<Option<Decided>> = const { Cell::new(None) };
}

unsafe extern "C-unwind" fn became(this: &AnyObject, sel: Sel, v: &WKWebView, cause: &AnyObject, d: &WKDownload) {
    let from_response = sel == sel!(webView:navigationResponse:didBecomeDownload:);
    if let Some(original) = BECAME.get()[usize::from(from_response)] {
        // SAFETY: metode asli dipanggil dengan argumen yang persis sama.
        unsafe { original(this, sel, v, cause, d) };
    }
    super::macos_unduhan::download_started(Retained::from(d));
}

/// Jawaban tanpa isi (204 dan 205) tidak mengganti halaman yang sedang tampil. WebKit di macOS 15 menggantinya dengan halaman kosong.
unsafe extern "C-unwind" fn decided(this: &AnyObject, sel: Sel, v: &WKWebView, r: &WKNavigationResponse, done: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
    // SAFETY: pembacaan properti di utas utama.
    if unsafe { r.response() }.downcast_ref::<NSHTTPURLResponse>().is_some_and(|r| matches!(r.statusCode(), 204 | 205)) {
        return done.call((WKNavigationResponsePolicy::Cancel,));
    }
    if let Some(original) = DECIDED.get() {
        // SAFETY: metode asli dipanggil dengan argumen yang persis sama.
        unsafe { original(this, sel, v, r, done) };
    }
}

/// Sisipkan pencatatan unduhan dan jawaban tanpa isi tanpa mengubah perilaku Wry. Kelasnya dipakai bersama, jadi cukup sekali.
///
/// # Safety
/// `target` harus delegasi navigasi milik Wry.
unsafe fn watch_responses(target: &AnyObject) {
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
    // SAFETY: tanda tangannya sama dengan metode yang digantikan.
    unsafe {
        let s = sel!(webView:decidePolicyForNavigationResponse:decisionHandler:);
        let old = objc2::ffi::class_replaceMethod(class, s, std::mem::transmute::<Decided, Imp>(decided), c"v@:@@@?".as_ptr());
        DECIDED.set(old.map(|i| std::mem::transmute::<Imp, Decided>(i)));
    }
}

/// Nama situs seperti tertulis di sebuah alamat; IPv6 memakai kurung siku.
fn in_url(host: &NSString) -> String {
    let host = host.to_string();
    if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host }
}

/// Bentuk yang sama dengan `location.origin` di halaman.
pub fn origin_of(o: &WKSecurityOrigin) -> String {
    // SAFETY: pembacaan properti di utas utama.
    let (scheme, host, port) = unsafe { (o.protocol().to_string(), in_url(&o.host()), o.port()) };
    match (scheme.as_str(), port) {
        (_, 0) | ("https", 443) | ("http", 80) => format!("{scheme}://{host}"),
        _ => format!("{scheme}://{host}:{port}"),
    }
}

/// Jendela dan tab yang menampilkan sebuah webview.
fn place(view: &WKWebView) -> Option<(u32, u32)> {
    TABS.with_borrow(|all| all.iter().find(|t| t.0.load().is_some_and(|v| std::ptr::eq(&*v, view))).map(|t| (t.1, t.2)))
}

/// Halaman yang tidak jadi terbuka, dengan sebabnya menurut macOS.
unsafe extern "C-unwind" fn load_failed(_: &AnyObject, _: Sel, v: &WKWebView, _: *mut AnyObject, e: &NSError) {
    // SAFETY: konstanta teks yang selalu ada di Foundation.
    let url = e.userInfo().objectForKey(unsafe { NSURLErrorFailingURLErrorKey }).and_then(|u| u.downcast::<NSURL>().ok());
    let (Some((win, tab)), Some(url)) = (place(v), url.and_then(|u| u.absoluteString())) else { return };
    let (url, code) = (url.to_string(), e.code());
    #[cfg(feature = "uji")]
    eprintln!("muat tab {tab}: gagal {url} {} {code}", e.domain());
    let cause = match (e.domain().to_string().as_str(), code) {
        // Dihentikan atau disusul alamat lain, menjadi unduhan, dan media yang diputar tanpa halaman.
        ("NSURLErrorDomain", -999) | ("WebKitErrorDomain", 102 | 204) => return,
        ("NSURLErrorDomain", -1003 | -1006) => "nama",
        ("NSURLErrorDomain", -1009) => "putus",
        ("NSURLErrorDomain", -1004) => "tolak",
        ("NSURLErrorDomain", -1001) => "lambat",
        ("NSURLErrorDomain", -1204..=-1201) => "sertifikat",
        // Juga dipakai untuk sambungan yang putus sebelum sertifikatnya terlihat.
        ("NSURLErrorDomain", -1200) if sertifikat::seen(&url) => "sertifikat",
        _ => return web::diagnose(win, tab, url),
    };
    post(move |l| l.failed(win, tab, "load", cause, format!("NSURL_{code}"), url));
}

/// Tanyakan di bilah sisi. WebKit menanyakannya sendiri bila halamannya tidak berada di sebuah tab.
fn ask_permission(view: &WKWebView, origin: &WKSecurityOrigin, kinds: Vec<i32>, done: &DynBlock<dyn Fn(WKPermissionDecision)>) {
    let Some((_, tab)) = place(view).filter(|_| !kinds.is_empty()) else { return done.call((WKPermissionDecision::Prompt,)) };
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

pub fn install(view: &WKWebView, win: u32, tab: u32) {
    TABS.with_borrow_mut(|all| {
        all.retain(|t| t.0.load().is_some());
        all.push((Weak::from_retained(&Retained::from(view)), win, tab));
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
            watch_responses(d.as_ref());
            add(d.as_ref(), sel!(webView:didReceiveAuthenticationChallenge:completionHandler:), std::mem::transmute::<Challenge, Imp>(challenge), c"v@:@@@?");
            add(d.as_ref(), sel!(webView:didFailProvisionalNavigation:withError:), std::mem::transmute::<Failed, Imp>(load_failed), c"v@:@@@");
            view.setNavigationDelegate(None);
            view.setNavigationDelegate(Some(&d));
        }
    }
}

/// # Safety
/// `imp` harus cocok dengan tanda tangan `sel`.
pub unsafe fn add(target: &AnyObject, sel: Sel, imp: Imp, types: &CStr) {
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

/// Jawaban untuk sertifikat sebuah situs: sistem yang memeriksanya, kecuali pengguna sudah mengizinkan yang persis ini.
pub fn vouch(c: &NSURLAuthenticationChallenge) -> (NSURLSessionAuthChallengeDisposition, *mut NSURLCredential) {
    let space = c.protectionSpace();
    // SAFETY: konstanta teks yang selalu ada di Foundation.
    if space.authenticationMethod().isEqualToString(unsafe { NSURLAuthenticationMethodServerTrust }) {
        // SAFETY: tanda tangannya sama dengan yang diumumkan Foundation, dan rantainya hanya berisi sertifikat.
        let trust: Option<Retained<SecTrust>> = unsafe { msg_send![&space, serverTrust] };
        let proof = || Some(unsafe { trust.as_ref()?.certificate_chain()?.cast_unchecked::<SecCertificate>().get(0)?.data() }.to_vec());
        let url = format!("https://{}:{}", in_url(&space.host()), space.port());
        let known = sertifikat::check(&url, proof);
        #[cfg(feature = "uji")]
        eprintln!("sertifikat {url} terbaca {} dikenal {known}", sertifikat::seen(&url));
        if let (true, Some(trust)) = (known, &trust) {
            // SAFETY: tanda tangannya sama dengan yang diumumkan Foundation.
            let own: Retained<NSURLCredential> = unsafe { msg_send![NSURLCredential::class(), credentialForTrust: &**trust] };
            return (NSURLSessionAuthChallengeDisposition::UseCredential, Retained::autorelease_ptr(own));
        }
    }
    (NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, std::ptr::null_mut())
}

unsafe extern "C-unwind" fn challenge(
    _: &AnyObject, _: Sel, _: &WKWebView, c: &NSURLAuthenticationChallenge, done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
) {
    let space = c.protectionSpace();
    let method = space.authenticationMethod();
    // SAFETY: konstanta teks yang selalu ada di Foundation.
    let ours = unsafe { [NSURLAuthenticationMethodDefault, NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM] };
    let Some(mtm) = MainThreadMarker::new().filter(|_| ours.iter().any(|m| method.isEqualToString(m))) else {
        return done.call(vouch(c));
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
