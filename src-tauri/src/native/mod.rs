//! Hal yang tidak disediakan Tauri dan harus ditanyakan langsung ke mesin web atau sistem operasinya.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_dialog;
#[cfg(target_os = "macos")]
mod macos_kabar;
#[cfg(target_os = "macos")]
mod macos_sandi;
#[cfg(target_os = "macos")]
mod macos_unduhan;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use {macos::*, macos_kabar::*, macos_sandi::*, macos_unduhan::*};
#[cfg(windows)]
pub use windows::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub url: String,
    pub can_back: bool,
    pub can_forward: bool,
    /// Kosong bila mesin web hanya mengabarkannya lewat peristiwa.
    pub loading: Option<bool>,
    pub audible: bool,
    pub muted: bool,
}

/// Riwayat sebuah webview menurut mesinnya, dan apakah ia sedang memakai kamera, mikrofon, atau memutar suara.
#[derive(Clone, Debug, Default)]
pub struct Trail {
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub busy: bool,
}
pub type Reply<T> = Box<dyn FnOnce(T) + Send>;
/// Penerima pesan dari skrip di halaman: tabnya, asalnya menurut mesin web, dan isinya.
#[cfg(not(windows))]
pub type Heard = fn(u32, String, &str);

/// Kemajuan unduhan menurut mesin web. `total` nol berarti ukurannya tidak diberitahukan situs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub received: i64,
    pub total: i64,
    pub paused: bool,
    pub can_pause: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Steer {
    Cancel,
    Pause,
    Resume,
}

/// Gambar halaman dan jenis berkasnya; kosong bila mesin web tidak bisa membuatnya.
pub type Shot = Option<(Vec<u8>, &'static str)>;

/// Jalankan skrip seolah-olah dari ketukan pengguna. WebKit sudah menganggapnya begitu.
#[cfg(not(windows))]
pub fn act(view: &tauri::Webview, js: &str, done: impl Fn(String) + Send + 'static) {
    let _ = view.eval_with_callback(js, done);
}

/// Hanya di Mac tujuan sebuah unduhan perlu diingat supaya unduhannya bisa dikenali lagi.
#[cfg(not(target_os = "macos"))]
pub fn destined(_secret: bool, _url: &str, _path: &std::path::Path) {}

/// Hanya WebView2 yang memutus unduhan bila webview asalnya ditutup.
#[cfg(not(windows))]
pub fn hold(_view: &tauri::Webview) -> bool {
    false
}

/// Di Mac dan Windows izinnya diperiksa Lavora tiap kali sebuah sertifikat ditolak; WebKitGTK mengingatnya sendiri.
#[cfg(not(target_os = "linux"))]
pub fn trust(_view: &tauri::Webview, _url: &str, _proof: Vec<u8>) {}

/// WebKitGTK tidak menyediakan caranya.
#[cfg(target_os = "linux")]
pub fn unpinch(_view: &tauri::Webview) {}

/// Izin yang pernah dijawab pengguna untuk sebuah situs.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Permission {
    pub kind: i32,
    pub origin: String,
    pub allowed: bool,
}

/// Notifikasi sebuah situs. Yang kuncinya sama menggantikan yang lama.
#[cfg(not(windows))]
#[derive(Clone, Debug, serde::Serialize)]
pub struct Notice {
    pub key: String,
    pub title: String,
    /// Nama situsnya.
    pub from: String,
    pub body: String,
    pub sound: bool,
    /// Hanya memperbarui yang sudah tampil, tanpa muncul lagi di layar.
    pub quiet: bool,
}

/// Pengaturan yang dijalankan oleh mesin web.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub block: bool,
    /// Situs yang dikecualikan dari pemblokiran.
    pub allowed: Vec<String>,
    pub warn_unsafe: bool,
    pub passwords: bool,
    pub spelling: bool,
}

/// Jalankan `f` pada webview asli dan kembalikan hasilnya. Hanya dari utas utama, tempat Tauri memanggilnya langsung.
fn ask<T: Send + 'static>(view: &tauri::Webview, f: impl FnOnce(tauri::webview::PlatformWebview) -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    view.with_webview(move |v| drop(tx.send(f(v)))).ok()?;
    rx.try_recv().ok()
}
