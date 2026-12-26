//! Unduhan di WKWebView: kemajuan, batal, jeda, dan lanjut.
//! WebKit tidak punya jeda. Yang ada adalah pembatalan yang mengembalikan data untuk melanjutkan, dan unduhan baru dari data itu.
//! Unduhan lanjutan tidak lagi membawa alamat asalnya, sedangkan delegasi Wry menganggap alamat itu selalu ada dan akan
//! menghentikan aplikasi. Karena itu unduhan lanjutan memakai delegasi milik Lavora sendiri, dan unduhan biasa juga beralih
//! ke sana setelah tujuannya dipilih.
use super::macos_dialog::{add, vouch};
use super::{Progress, Steer};
use crate::downloads::partial;
use crate::inti::post;
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSProgressReporting, NSString, NSURL, NSURLAuthenticationChallenge, NSURLCredential, NSURLResponse, NSURLSessionAuthChallengeDisposition, ns_string,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

enum Run {
    Going,
    /// Sudah diminta berhenti, tetapi data lanjutannya belum tiba.
    Stopping,
    Paused(Retained<NSData>),
}

struct Fetch {
    d: Retained<WKDownload>,
    secret: bool,
    /// Seperti yang tercatat di daftar unduhan. Kosong sampai tujuannya dipilih.
    url: String,
    path: PathBuf,
    run: Run,
    /// Server bisa mengirim sisanya saja.
    partial: bool,
    received: i64,
    total: i64,
}

type Finished = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKDownload);
type Failed = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKDownload, &NSError, Option<&NSData>);
type Decide = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKDownload, &NSURLResponse, &NSString, &DynBlock<dyn Fn(*mut NSURL)>);
type Answer = DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>;
type Challenged = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKDownload, &NSURLAuthenticationChallenge, &Answer);

thread_local! {
    static ALL: RefCell<Vec<Fetch>> = const { RefCell::new(vec![]) };
    /// Unduhan yang tujuannya sedang dipilih; Wry tidak menyebutkannya kepada Lavora.
    static CHOOSING: RefCell<Option<Retained<WKDownload>>> = const { RefCell::new(None) };
    static DECIDE: Cell<Option<Decide>> = const { Cell::new(None) };
    static MINE: RefCell<Option<Retained<Continued>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LavoraUnduhanLanjutan"]
    struct Continued;

    unsafe impl NSObjectProtocol for Continued {}

    unsafe impl WKDownloadDelegate for Continued {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        unsafe fn decide(&self, d: &WKDownload, _r: &NSURLResponse, _name: &NSString, done: &DynBlock<dyn Fn(*mut NSURL)>) {
            // Tujuannya sudah ada di data lanjutan; bila tetap ditanya, jawabannya sama.
            let path = with(d, |f| partial(&f.path).to_string_lossy().into_owned());
            let url = path.map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p)));
            done.call((url.map_or(std::ptr::null_mut(), Retained::autorelease_ptr),));
        }

        #[unsafe(method(download:didReceiveAuthenticationChallenge:completionHandler:))]
        unsafe fn challenged(&self, _d: &WKDownload, c: &NSURLAuthenticationChallenge, done: &Answer) {
            done.call(vouch(c));
        }

        #[unsafe(method(downloadDidFinish:))]
        unsafe fn finished(&self, d: &WKDownload) {
            ended(d, true);
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        unsafe fn failed(&self, d: &WKDownload, _e: &NSError, _data: Option<&NSData>) {
            ended(d, false);
        }
    }
);

fn mine() -> Retained<Continued> {
    let mtm = MainThreadMarker::new().expect("unduhan hanya diurus di utas utama");
    MINE.with_borrow_mut(|m| {
        m.get_or_insert_with(|| {
            let new = Continued::alloc(mtm).set_ivars(());
            // SAFETY: `init` milik NSObject.
            unsafe { msg_send![super(new), init] }
        })
        .clone()
    })
}

fn with<T>(d: &WKDownload, f: impl FnOnce(&mut Fetch) -> T) -> Option<T> {
    ALL.with_borrow_mut(|all| all.iter_mut().find(|x| std::ptr::eq(&*x.d, d)).map(f))
}

fn at<T>(path: &str, f: impl FnOnce(&mut Fetch) -> T) -> Option<T> {
    ALL.with_borrow_mut(|all| all.iter_mut().find(|x| x.path == Path::new(path)).map(f))
}

fn forget(path: &Path) {
    ALL.with_borrow_mut(|all| all.retain(|x| x.path != path));
}

fn ended(d: &WKDownload, success: bool) {
    let Some((secret, url, path, going)) = with(d, |f| (f.secret, f.url.clone(), f.path.clone(), matches!(f.run, Run::Going))) else { return };
    // Jeda adalah pembatalan di mata WebKit; unduhannya sendiri belum berakhir.
    if !going {
        return;
    }
    ALL.with_borrow_mut(|all| all.retain(|x| !std::ptr::eq(&*x.d, d)));
    // Kosong berarti gagal sebelum tujuannya dipilih, jadi belum pernah tercatat.
    if !path.as_os_str().is_empty() {
        post(move |l| l.download_finished(secret, &url, Some(path), success));
    }
}

// Pengganti kabar milik Wry, yang hanya menyebut alamat: dua unduhan dari alamat yang sama akan tertukar.
unsafe extern "C-unwind" fn finished(_this: &AnyObject, _sel: Sel, d: &WKDownload) {
    ended(d, true);
}

unsafe extern "C-unwind" fn failed(_this: &AnyObject, _sel: Sel, d: &WKDownload, _e: &NSError, _data: Option<&NSData>) {
    ended(d, false);
}

/// Unduhan memeriksa sertifikat situsnya sekali lagi.
unsafe extern "C-unwind" fn challenged(_this: &AnyObject, _sel: Sel, _d: &WKDownload, c: &NSURLAuthenticationChallenge, done: &Answer) {
    done.call(vouch(c));
}

/// Dipanggil dari delegasi navigasi; lihat macos_dialog.rs.
pub fn download_started(d: Retained<WKDownload>) {
    // SAFETY: delegasinya baru dipasang Wry, dan tanda tangan metodenya sama dengan yang diumumkan WKDownloadDelegate.
    unsafe {
        if DECIDE.get().is_none()
            && let Some(delegate) = d.delegate()
        {
            let target: &AnyObject = delegate.as_ref();
            let class = std::ptr::from_ref(target.class()).cast_mut();
            let s = sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:);
            let old = objc2::ffi::class_replaceMethod(class, s, std::mem::transmute::<Decide, Imp>(decide), c"v@:@@@@?".as_ptr());
            DECIDE.set(old.map(|i| std::mem::transmute::<Imp, Decide>(i)));
            objc2::ffi::class_replaceMethod(class, sel!(downloadDidFinish:), std::mem::transmute::<Finished, Imp>(finished), c"v@:@".as_ptr());
            let s = sel!(download:didFailWithError:resumeData:);
            objc2::ffi::class_replaceMethod(class, s, std::mem::transmute::<Failed, Imp>(failed), c"v@:@@@".as_ptr());
            add(target, sel!(download:didReceiveAuthenticationChallenge:completionHandler:), std::mem::transmute::<Challenged, Imp>(challenged), c"v@:@@@?");
            // WebKit mencatat metode yang tersedia saat delegasi dipasang, jadi pasang sekali lagi.
            d.setDelegate(None);
            d.setDelegate(Some(&delegate));
        }
    }
    ALL.with_borrow_mut(|all| {
        // Yang dijeda juga tercatat batal, tetapi masih akan dilanjutkan.
        all.retain(|f| !matches!(f.run, Run::Going) || !(f.d.progress().isFinished() || f.d.progress().isCancelled()));
        all.push(Fetch { d, secret: false, url: String::new(), path: PathBuf::new(), run: Run::Going, partial: false, received: 0, total: 0 });
    });
}

unsafe extern "C-unwind" fn decide(this: &AnyObject, sel: Sel, d: &WKDownload, r: &NSURLResponse, name: &NSString, done: &DynBlock<dyn Fn(*mut NSURL)>) {
    let partial = r.downcast_ref::<NSHTTPURLResponse>().is_some_and(resumable);
    with(d, |f| f.partial = partial);
    CHOOSING.set(Some(Retained::from(d)));
    if let Some(original) = DECIDE.get() {
        // SAFETY: metode asli dipanggil dengan argumen yang persis sama.
        unsafe { original(this, sel, d, r, name, done) };
    }
    CHOOSING.set(None);
}

/// Syarat dari sistem: server melayani potongan berkas, dan bisa memastikan berkasnya belum berubah.
fn resumable(r: &NSHTTPURLResponse) -> bool {
    let header = |name: &NSString| r.valueForHTTPHeaderField(name).map(|v| v.to_string());
    header(ns_string!("Accept-Ranges")).is_some_and(|v| v.contains("bytes")) && (header(ns_string!("ETag")).is_some() || header(ns_string!("Last-Modified")).is_some())
}

/// Tujuan sebuah unduhan baru saja dipilih; dipanggil dari dalam `decide`.
pub fn destined(secret: bool, url: &str, path: &Path) {
    let Some(d) = CHOOSING.with_borrow(Clone::clone) else { return };
    with(&d, |f| (f.secret, f.url, f.path) = (secret, url.into(), path.into()));
    // Delegasi milik Wry hilang bersama webview-nya, dan akhir unduhannya tidak pernah terdengar. Penggantinya dipasang
    // setelah `decide` selesai, karena WebKit masih memakai yang lama.
    let path = path.to_string_lossy().into_owned();
    post(move |_| {
        // SAFETY: dipanggil di utas utama, dan delegasinya hidup selama aplikasi berjalan.
        at(&path, |f| unsafe { f.d.setDelegate(Some(ProtocolObject::from_ref(&*mine()))) });
    });
}

pub fn progress(_url: &str, path: &str) -> Option<Progress> {
    at(path, |f| {
        let paused = !matches!(f.run, Run::Going);
        if !paused {
            let p = f.d.progress();
            f.received = f.received.max(p.completedUnitCount());
            f.total = f.total.max(p.totalUnitCount());
        }
        Progress { received: f.received, total: f.total, paused, can_pause: f.partial }
    })
}

pub fn steer(_url: &str, path: &str, how: Steer) -> bool {
    match how {
        Steer::Pause => pause(path),
        Steer::Resume => resume(path),
        Steer::Cancel => {
            let Some((d, paused)) = at(path, |f| (f.d.clone(), !matches!(f.run, Run::Going))) else { return false };
            forget(Path::new(path));
            // WebKit meninggalkan berkas yang belum lengkap.
            let (left, path) = (partial(Path::new(path)), path.to_string());
            if paused {
                let _ = std::fs::remove_file(left);
            } else {
                let done = RcBlock::new(move |_: *mut NSData| {
                    // Nama yang sama bisa sudah dipakai unduhan berikutnya.
                    if at(&path, |_| ()).is_none() {
                        let _ = std::fs::remove_file(&left);
                    }
                });
                // SAFETY: dipanggil di utas utama; WebKit menyalin bloknya.
                unsafe { d.cancel(Some(&done)) };
            }
            true
        }
    }
}

fn pause(path: &str) -> bool {
    // Baca kemajuannya sekali lagi, karena setelah ini angkanya tidak bergerak.
    if !progress("", path).is_some_and(|p| p.can_pause && !p.paused) {
        return false;
    }
    let Some(d) = at(path, |f| {
        f.run = Run::Stopping;
        f.d.clone()
    }) else { return false };
    let path = path.to_string();
    let done = RcBlock::new(move |data: *mut NSData| {
        // SAFETY: WebKit menyerahkan penunjuk yang sah atau nol.
        let data = unsafe { Retained::retain(data) }.filter(|d| usable(&d.to_vec()));
        let Some(data) = data else {
            // Servernya ternyata tidak bisa melanjutkan, jadi unduhan ini sudah berakhir.
            let Some((secret, url)) = at(&path, |f| (f.secret, f.url.clone())) else { return };
            forget(Path::new(&path));
            let path = PathBuf::from(&path);
            return post(move |l| {
                l.download_finished(secret, &url, Some(path), false);
                if let Some(win) = l.last_window() {
                    l.toast(win, "download", "Situs ini tidak bisa melanjutkan unduhan yang dijeda. Pilih Coba lagi untuk mulai dari awal.", Some("lavora://unduhan/"));
                }
            });
        };
        at(&path, |f| f.run = Run::Paused(data));
        post(|l| l.refresh_pages());
    });
    // SAFETY: dipanggil di utas utama; WebKit menyalin bloknya.
    unsafe { d.cancel(Some(&done)) };
    true
}

/// Tanpa kunci ini WebKit melempar pengecualian yang menghentikan aplikasi.
fn usable(data: &[u8]) -> bool {
    const KEY: &[u8] = b"NSURLSessionResumeInfoLocalPath";
    data.windows(KEY.len()).any(|w| w == KEY)
}

fn resume(path: &str) -> bool {
    let ready = at(path, |f| if let Run::Paused(data) = &f.run { Some((f.d.clone(), data.clone(), f.secret)) } else { None }).flatten();
    let Some((old, data, secret)) = ready else { return false };
    // SAFETY: dipanggil di utas utama.
    let Some(view) = (unsafe { old.webView() }).or_else(|| super::macos_dialog::any_view(secret)) else { return false };
    let path = path.to_string();
    let done = RcBlock::new(move |new: NonNull<WKDownload>| {
        // SAFETY: WebKit menyerahkan unduhan yang sah.
        let Some(new) = (unsafe { Retained::retain(new.as_ptr()) }) else { return };
        // SAFETY: delegasinya hidup selama aplikasi berjalan.
        unsafe { new.setDelegate(Some(ProtocolObject::from_ref(&*mine()))) };
        // Dibatalkan pengguna sebelum sempat berlanjut.
        if at(&path, |f| (f.d, f.run) = (new.clone(), Run::Going)).is_none() {
            // SAFETY: dipanggil di utas utama.
            unsafe { new.cancel(None) };
        }
        post(|l| l.refresh_pages());
    });
    // SAFETY: datanya sudah diperiksa saat dijeda, dan WebKit menyalin bloknya.
    unsafe { view.resumeDownloadFromResumeData_completionHandler(&data, &done) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_lanjutan() {
        assert!(usable(b"bplist00..NSURLSessionResumeInfoLocalPath.."));
        assert!(!usable(b"") && !usable(b"bplist00"));
    }
}
