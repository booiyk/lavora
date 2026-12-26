#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alat;
mod belah;
mod blokir;
mod bookmarks_html;
mod commands;
mod db;
mod downloads;
mod hemat;
mod icons;
mod impor;
mod inti;
mod keys;
mod menu;
mod native;
#[cfg(not(windows))]
mod notifikasi;
mod profil;
mod protocol;
#[cfg(not(windows))]
mod sandi;
mod sertifikat;
mod session;
mod settings;
mod situs;
mod suggest;
#[cfg(not(windows))]
mod tanya;
mod terminal;
mod updater;
mod urls;
#[cfg(feature = "uji")]
mod uji;
mod web;

use inti::{Inti, post, run};
use std::time::Duration;
use tauri::{App, Manager, RunEvent};

fn web_urls(args: impl IntoIterator<Item = String>) -> Vec<String> {
    args.into_iter().filter(|a| urls::is_web(a)).collect()
}

fn main() {
    // Dijalankan di dalam jendela Terminal bawaan, bukan sebagai peramban.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--sambung") {
        std::process::exit(terminal::client(&args[2..]));
    }
    #[allow(deprecated)] // ring cukup di sini dan bisa dirakit silang; aws-lc tidak
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut context = tauri::generate_context!();
    profil::identify(&mut context.config_mut().identifier);
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.on_web_content_process_terminate(web::process_ended);
    let app = builder
        // Peluncuran kedua hanya meneruskan alamatnya ke Lavora yang sudah berjalan.
        .plugin(tauri_plugin_single_instance::init(|_, args, _| {
            #[cfg(not(windows))]
            if notifikasi::passed(&args) {
                return;
            }
            let urls = web_urls(args.into_iter().skip(1));
            post(move |l| {
                if urls.is_empty() {
                    l.open_window(false, None, &[]);
                } else {
                    l.open_outside(&urls);
                }
            });
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("lavora", protocol::serve)
        .invoke_handler(tauri::generate_handler![commands::shell, commands::page, terminal::terminal])
        .on_menu_event(|_, e| {
            let id = e.id().0.clone();
            post(move |l| menu::clicked(l, &id));
        })
        .setup(|app| setup(app))
        .build(context)
        .expect("Lavora gagal dibuka");
    app.run(|_app, event| match event {
        // Di Mac aplikasi tetap hidup setelah jendela terakhir ditutup.
        #[cfg(target_os = "macos")]
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { has_visible_windows: false, .. } => post(|l| _ = l.open_window(false, None, &[])),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let urls = web_urls(urls.into_iter().map(String::from));
            post(move |l| {
                if !urls.is_empty() {
                    l.open_outside(&urls);
                }
            });
        }
        RunEvent::ExitRequested { .. } => run(Box::new(Inti::quitting)),
        RunEvent::Exit => {
            run(Box::new(Inti::quitting));
            terminal::close_all();
            updater::install_on_exit();
        }
        _ => {}
    });
}

fn setup(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    // Uji tidak boleh menyentuh data Lavora yang sungguhan dipakai di komputer ini.
    #[cfg(feature = "uji")]
    let dir = std::env::var("LAVORA_UJI_DATA").map_or(dir, |d| match profil::asked() {
        id if id.is_empty() => d.into(),
        id => format!("{d}.{id}").into(),
    });
    std::fs::create_dir_all(&dir)?;
    profil::open(&dir);
    let db = db::Db::open(&dir.join("lavora.db"))?;
    #[cfg(target_os = "macos")]
    downloads::sweep(&db.downloads()?);
    db.fail_interrupted()?;
    let settings = settings::Store::open(dir.join("pengaturan.json"));
    let session = session::Session::open(dir.join("sesi.json"));
    let handle = app.handle().clone();
    keys::set(&settings.value.keys);
    menu::refresh(&handle);
    #[cfg(target_os = "macos")]
    native::watch_quit();
    inti::start(handle.clone(), Inti::new(handle, db, settings, session));
    let urls = web_urls(std::env::args().skip(1));
    post(move |l| {
        l.apply_theme();
        native::configure(&l.app, &l.settings.value.options());
        l.spread_settings();
        inti::launch(l, &urls);
        updater::start(l);
    });
    #[cfg(target_os = "macos")]
    native::watch_notices();
    #[cfg(not(windows))]
    notifikasi::passed(&std::env::args().collect::<Vec<_>>());
    #[cfg(feature = "uji")]
    uji::start();
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(Duration::from_secs(20)).await;
        post(|l| drop(l.db.prune(db::now())));
    });
    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            post(Inti::poll);
        }
    });
    Ok(())
}
