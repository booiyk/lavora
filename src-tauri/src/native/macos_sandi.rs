//! Yang dibutuhkan penyimpan kata sandi dari macOS: skrip terpisah di tiap situs, Keychain, Touch ID, dan papan klip.
use super::{Heard, Reply, ask};
use super::macos::web;
use super::macos_dialog::origin_of;
use crate::sandi;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSError, NSString, ns_string};
use objc2_local_authentication::{LAContext, LAPolicy};
use objc2_web_kit::{WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView};
use security_framework::passwords::{get_generic_password, set_generic_password};
use tauri::Webview;

pub const OWN_PASSWORDS: bool = true;

const SERVICE: &str = "Lavora";
const ACCOUNT: &str = "Kunci kata sandi";
/// errSecItemNotFound
const MISSING: i32 = -25300;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LavoraPendengar"]
    #[ivars = (u32, Heard)]
    struct Ear;

    unsafe impl NSObjectProtocol for Ear {}

    unsafe impl WKScriptMessageHandler for Ear {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        unsafe fn received(&self, _c: &WKUserContentController, m: &WKScriptMessage) {
            // SAFETY: pembacaan properti di utas utama.
            let (frame, body) = unsafe { (m.frameInfo(), m.body()) };
            // SAFETY: pembacaan properti di utas utama.
            let (main, origin) = unsafe { (frame.isMainFrame(), frame.securityOrigin()) };
            if let Some(text) = body.downcast_ref::<NSString>().filter(|_| main) {
                let (tab, heard) = *self.ivars();
                heard(tab, origin_of(&origin), &text.to_string());
            }
        }
    }
);

/// Dunia skrip yang tidak terlihat oleh halamannya.
fn apart(mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    // SAFETY: dipanggil di utas utama.
    unsafe { WKContentWorld::worldWithName(ns_string!("lavora"), mtm) }
}

/// Dengarkan pesan dari skrip di sebuah dunia skrip. Hanya bingkai utama yang didengar.
pub fn listen(view: &WKWebView, tab: u32, name: &str, world: &WKContentWorld, heard: Heard) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let ear = Ear::alloc(mtm).set_ivars((tab, heard));
    // SAFETY: `init` milik NSObject; sisanya panggilan biasa di utas utama. Pengendali isi memegang pendengarnya.
    unsafe {
        let ear: Retained<Ear> = msg_send![super(ear), init];
        view.configuration().userContentController().addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*ear), world, &NSString::from_str(name));
    }
}

pub fn install_passwords(view: &WKWebView, tab: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    listen(view, tab, sandi::EAR, &apart(mtm), sandi::heard);
    // SAFETY: panggilan biasa di utas utama.
    unsafe {
        view.configuration().userContentController().addUserScript(&WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm), &NSString::from_str(sandi::SCRIPT), WKUserScriptInjectionTime::AtDocumentStart, true, &apart(mtm),
        ));
    }
}

pub fn run_apart(view: &Webview, js: String) {
    ask(view, move |v| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: dipanggil di utas utama; hasilnya tidak diminta.
        unsafe { web(&v).evaluateJavaScript_inFrame_inContentWorld_completionHandler(&NSString::from_str(&js), None, &apart(mtm), None) };
    });
}

/// Kunci untuk semua kata sandi, dibuat saat pertama kali dibutuhkan. Bisa menunggu jawaban pengguna.
pub fn vault_key() -> Result<[u8; 32], String> {
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(key) => key.try_into().map_err(|_| "kunci di Keychain rusak".into()),
        Err(e) if e.code() == MISSING => {
            let mut key = [0; 32];
            getrandom::fill(&mut key).map_err(|e| e.to_string())?;
            set_generic_password(SERVICE, ACCOUNT, &key).map_err(|e| e.to_string())?;
            Ok(key)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Touch ID atau kata sandi Mac. Mac yang memang tidak dikunci tidak punya apa pun untuk ditanyakan.
pub fn confirm_owner(why: &str, done: Reply<bool>) {
    // SAFETY: konteks baru, dipakai sekali.
    unsafe {
        let c = LAContext::new();
        if c.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication).is_err() {
            return done(true);
        }
        let once = std::sync::Mutex::new(Some(done));
        // Konteksnya ikut dipegang, karena jawabannya hilang bila ia dibuang lebih dulu.
        let keep = c.clone();
        let reply = RcBlock::new(move |yes: Bool, _: *mut NSError| {
            let _ = &keep;
            if let Some(done) = once.lock().unwrap_or_else(|e| e.into_inner()).take() {
                done(yes.as_bool());
            }
        });
        c.evaluatePolicy_localizedReason_reply(LAPolicy::DeviceOwnerAuthentication, &NSString::from_str(why), &reply);
    }
}

/// Ditandai rahasia supaya pencatat papan klip melewatinya, dan dihapus setelah satu menit bila belum diganti.
pub fn copy_secret(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: konstanta teks yang selalu ada di AppKit.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    board.setString_forType(ns_string!(""), ns_string!("org.nspasteboard.ConcealedType"));
    let mine = board.changeCount();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        crate::inti::post(move |_| {
            let board = NSPasteboard::generalPasteboard();
            if board.changeCount() == mine {
                board.clearContents();
            }
        });
    });
}
