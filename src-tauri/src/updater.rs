use crate::inti::{Inti, post};
use crate::db::now;
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// "pemilik/nama" di GitHub dan kunci publik rilis, diisi saat aplikasi dibuat.
pub const REPO: &str = match option_env!("LAVORA_REPO") { Some(r) => r, None if cfg!(feature = "uji") => "contoh/lavora", None => "" };
const PUBKEY: &str = match option_env!("LAVORA_PUBKEY") { Some(k) => k, None => "" };
const FOUR_HOURS: Duration = Duration::from_secs(4 * 3600);

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum UpdateState {
    Off { reason: &'static str },
    Idle { checked_at: Option<i64> },
    Checking,
    Downloading { version: String, percent: u64 },
    Ready { version: String },
    Error { message: &'static str },
}

static READY: Mutex<Option<(Update, Vec<u8>)>> = Mutex::new(None);

fn source() -> Option<(String, String)> {
    #[cfg(feature = "uji")]
    if let (Ok(url), Ok(key)) = (std::env::var("LAVORA_UPDATE_URL"), std::env::var("LAVORA_UPDATE_KEY")) {
        return Some((url, key));
    }
    (!REPO.is_empty() && !PUBKEY.is_empty()).then(|| (format!("https://github.com/{REPO}/releases/latest/download/latest.json"), PUBKEY.into()))
}

pub fn start(l: &mut Inti) {
    if source().is_none() {
        l.update = UpdateState::Off { reason: "Versi ini dirakit tanpa pembaruan otomatis. Untuk memperbaruinya, pasang berkas Lavora yang baru." };
        return;
    }
    let quick = cfg!(feature = "uji");
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(if quick { 1 } else { 10 })).await;
        loop {
            post(|l| {
                if l.settings.value.auto_update {
                    check(l);
                }
            });
            tokio::time::sleep(FOUR_HOURS).await;
        }
    });
}

fn set(state: UpdateState) {
    post(move |l| {
        l.update = state;
        l.everywhere();
    });
}

pub fn check(l: &mut Inti) {
    let Some((url, key)) = source() else { return };
    if matches!(l.update, UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Ready { .. }) {
        return;
    }
    l.update = UpdateState::Checking;
    l.everywhere();
    let app = l.app.clone();
    tauri::async_runtime::spawn(async move {
        set(match fetch(&app, &url, &key).await {
            Ok(Some(version)) => UpdateState::Ready { version },
            Ok(None) => UpdateState::Idle { checked_at: Some(now()) },
            Err(e) => {
                eprintln!("pembaruan: {e}");
                UpdateState::Error { message: explain(&e) }
            }
        });
    });
}

/// Unduh versi baru dan periksa tanda tangannya. Pemasangan menunggu pengguna.
async fn fetch(app: &AppHandle, url: &str, key: &str) -> Result<Option<String>, Error> {
    let updater = app.updater_builder().endpoints(vec![url.parse()?])?.pubkey(key).timeout(Duration::from_secs(600)).build()?;
    let Some(update) = updater.check().await? else { return Ok(None) };
    let version = update.version.clone();
    set(UpdateState::Downloading { version: version.clone(), percent: 0 });
    let (mut got, mut shown) = (0, 0);
    let bytes = update
        .download(
            |part, total| {
                got += part as u64;
                let percent = total.filter(|t| *t > 0).map_or(0, |t| got * 100 / t);
                if percent >= shown + 5 {
                    shown = percent;
                    set(UpdateState::Downloading { version: version.clone(), percent });
                }
            },
            || {},
        )
        .await?;
    *READY.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, bytes));
    Ok(Some(version))
}

/// Pasang lalu buka lagi. Di Windows pemasang menutup dan membuka Lavora sendiri.
pub fn install(l: &mut Inti) {
    let Some((update, bytes)) = READY.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    l.save_session();
    l.session.frozen = true;
    let app = l.app.clone();
    std::thread::spawn(move || match update.install(&bytes) {
        Ok(()) => app.restart(),
        Err(e) => {
            eprintln!("pemasangan gagal: {e}");
            set(UpdateState::Error { message: "Pembaruan gagal dipasang. Unduh versi baru dari halaman unduhan." });
        }
    });
}

/// Pembaruan yang sudah siap dipasang diam-diam saat Lavora ditutup.
pub fn install_on_exit() {
    if let Some((update, bytes)) = READY.lock().unwrap_or_else(|e| e.into_inner()).take()
        && !cfg!(feature = "uji")
        && let Err(e) = update.restart_after_install(false).install(bytes)
    {
        eprintln!("pemasangan gagal: {e}");
    }
}

fn explain(e: &Error) -> &'static str {
    match e {
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion => "Berkas pembaruan tidak lolos pemeriksaan keaslian, jadi tidak dipasang.",
        Error::ReleaseNotFound => "Belum ada rilis yang dipublikasikan.",
        Error::Reqwest(_) | Error::Network(_) => "Server pembaruan tidak terjangkau. Periksa koneksi internet, lalu coba lagi.",
        _ => "Pembaruan gagal diperiksa. Coba lagi nanti.",
    }
}
