//! Perintah dari antarmuka. Izinnya diperiksa dua kali: oleh Tauri lewat capabilities/, lalu dari label webview di sini.
use crate::db::Bookmark;
use crate::inti::{Inti, Win, post};
use crate::suggest::Suggestion;
use crate::urls::{NEW_TAB, host_of, internal_page, is_web};
use crate::{alat, bookmarks_html, db, impor, keys, menu, native, profil, terminal, updater};
use serde_json::{Value, json};
use tauri::{Manager, Webview};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Value>;
const DENIED: &str = "Permintaan ditolak";

#[tauri::command]
pub async fn shell(webview: Webview, name: String, arg: Value) -> Result<Value, String> {
    ask(&webview, "sisi-", name, arg, on_shell).await
}

#[tauri::command]
pub async fn page(webview: Webview, name: String, arg: Value) -> Result<Value, String> {
    ask(&webview, "dalam-", name, arg, on_page).await
}

async fn ask(view: &Webview, kind: &str, name: String, arg: Value, f: fn(&mut Inti, u32, &str, &Value, Reply)) -> Result<Value, String> {
    let win: u32 = view.label().strip_prefix(kind).and_then(|r| r.split('-').next()?.parse().ok()).ok_or(DENIED)?;
    let (tx, rx) = oneshot::channel();
    post(move |l| f(l, win, &name, &arg, tx));
    rx.await.map_err(|_| DENIED.into())
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &Value) -> u32 {
    v.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0)
}
fn row(a: &Value) -> Option<(Suggestion, bool)> {
    Some((serde_json::from_value(a["row"].clone()).ok()?, a["background"] == true))
}
fn may_open(url: &str) -> bool {
    is_web(url) || internal_page(url).is_some()
}

fn on_shell(l: &mut Inti, win: u32, name: &str, a: &Value, tx: Reply) {
    let mut out = Value::Null;
    match name {
        "ready" => out = l.state(win).unwrap_or_default(),
        "new-tab" => drop(l.open(win, NEW_TAB, false, None)),
        "activate" => l.activate(win, num(a)),
        "close" => l.close(win, num(a)),
        "move" => l.move_tab(win, num(&a["id"]), num(&a["to"]) as usize, a["group"].as_str()),
        "tab-menu" => menu::tab(l, win, num(a)),
        "mute" => toggle_mute(l, win, num(a)),
        "app-menu" => menu::app_popup(l, win, a["x"].as_f64().unwrap_or(0.0), a["y"].as_f64().unwrap_or(0.0)),
        "group" => l.set_group(win, num(&a["id"]), text(&a["name"])),
        "group-rename" => l.rename_group(win, text(&a["from"]), text(&a["to"])),
        "group-fold" => l.fold(win, text(a)),
        "group-menu" => menu::group(l, win, text(a)),
        "back" => l.history_step(win, true),
        "forward" => l.history_step(win, false),
        "reload" => l.reload(win),
        "stop" => l.stop(win),
        "zoom" => l.zoom(win, a.as_i64().unwrap_or(0)),
        "navigate" => l.navigate(win, text(a)),
        "insecure" => {
            alat::allow_http(&host_of(text(a)));
            l.navigate(win, text(a));
        }
        "trust" => l.trust(win),
        "site-name" => return l.site_name(win, tx),
        "site-forget" => l.forget_site(win, text(a).into()),
        "run" if keys::ALL.iter().any(|c| c.0 == text(a)) => run(l, win, text(a)),
        "translate" => l.translate(win, text(a)),
        "split-ratio" => l.split_ratio(win, a.as_f64().unwrap_or(0.5)),
        "split-swap" => l.split_swap(win),
        "split-end" => l.split_end(win),
        "keys" => out = keys::ALL.iter().map(|c| (c.0.to_string(), Value::from(keys::shown(c.0)))).collect::<serde_json::Map<_, _>>().into(),
        "profile-new" => out = new_profile(a),
        "choose" => {
            if let Some((s, background)) = row(a) {
                l.choose(win, &s, background);
            }
        }
        "open-page" => l.open_page(win, text(a)),
        "open-bookmark" => l.open_bookmark(win, text(&a["url"]), a["background"] == true),
        "star" => l.star(win),
        "suggest" => out = json!(l.suggest(win, text(a), 8)),
        "search-tabs" => out = json!(l.search_tabs(win, text(a))),
        "find-text" => return find(l, win, a, tx),
        "answer" => l.answer_external(win, num(&a["id"]), a["yes"] == true),
        #[cfg(not(windows))]
        "answer-ask" => l.answer_question(win, num(&a["id"]), text(&a["how"])),
        "bookmark-save" => save_bookmark(l, a),
        "bookmark-delete" => delete_bookmark(l, a),
        "bookmark-move" => move_bookmark(l, a),
        "bookmark-menu" => menu::bookmark(l, win, a.as_i64().unwrap_or(0)),
        "folders" => l.update_settings(a),
        "drag" => {
            if let Some(w) = l.win(win) {
                let _ = w.window.start_dragging();
            }
        }
        "maximize" => {
            if let Some(w) = l.win(win) {
                let _ = if w.window.is_maximized().unwrap_or(false) { w.window.unmaximize() } else { w.window.maximize() };
            }
        }
        "peek" => {
            if let Some(w) = l.win_mut(win) {
                w.peek = *a == true;
                w.layout();
            }
            l.push(win);
        }
        "compact" => l.update_settings(&json!({ "compact": a })),
        "allow-ads" => {
            let host = l.win(win).and_then(Win::current).map(|t| host_of(&t.url).trim_start_matches("www.").to_string()).unwrap_or_default();
            if !host.is_empty() {
                let mut list: Vec<String> = l.settings.value.allowed_sites.iter().filter(|h| **h != host).cloned().collect();
                if *a == true {
                    list.push(host);
                }
                l.update_settings(&json!({ "allowedSites": list }));
                // Aturan baru perlu disusun dulu sebelum halamannya dimuat ulang.
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    post(move |l| l.reload(win));
                });
            }
        }
        "sidebar-width" => l.resize_side(win, num(&a["width"]), a["done"] == true),
        "install-update" => updater::install(l),
        "focus-page" => {
            if let Some(w) = l.win(win) {
                w.focus_page();
            }
        }
        _ => return,
    }
    let _ = tx.send(out);
}

fn on_page(l: &mut Inti, win: u32, name: &str, a: &Value, tx: Reply) {
    let secret = l.win(win).is_some_and(|w| w.secret);
    let mut out = Value::Null;
    match name {
        "boot" => out = boot(l, win, secret),
        "start" => {
            let open = l.windows.iter().filter(|w| w.secret == secret).flat_map(|w| &w.tabs).filter(|t| t.page() != Some("tab-baru")).count();
            let sites = if secret { vec![] } else { l.db.top_sites(8, &l.settings.value.hidden_sites, db::now()).unwrap_or_default() };
            out = json!({ "sites": sites, "openTabs": open, "resume": if secret { 0 } else { l.session.offered().len() } });
        }
        "resume" => {
            let empty = l.win(win).filter(|w| w.on_start()).map(|w| w.active);
            let tabs = l.session.take_offered();
            let opened: Vec<u32> = tabs.iter().filter_map(|s| l.open_saved(win, s, false)).collect();
            if let Some(first) = opened.first() {
                l.activate(win, *first);
                if let Some(t) = empty {
                    l.close(win, t);
                }
            }
            l.everywhere();
        }
        "suggest" => out = json!(l.suggest(win, text(a), 6)),
        "choose" => {
            if let Some((s, background)) = row(a) {
                l.choose(win, &s, background);
            }
        }
        "navigate" => l.navigate(win, text(a)),
        "finish-setup" => {
            l.update_settings(&json!({ "onboarded": true }));
            let welcome = l.win(win).map(|w| w.active);
            l.open(win, NEW_TAB, false, None);
            if let Some(t) = welcome {
                l.close(win, t);
            }
        }
        "go" if may_open(text(a)) => l.go(win, text(a), false),
        "open" if may_open(text(&a["url"])) => {
            let after = l.win(win).map(|w| w.active);
            l.open(win, text(&a["url"]), a["background"] == true, after);
        }
        "tabs" => run(l, win, "cari-tab"),
        "settings" => {
            l.update_settings(a);
            out = json!(l.settings.value);
        }
        "history" => out = json!(l.db.history(text(&a["query"]), a["before"][0].as_i64().zip(a["before"][1].as_i64()), 100).unwrap_or_default()),
        "history-delete" => {
            let ids: Vec<i64> = a.as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
            let _ = l.db.delete_visits(&ids);
        }
        "bookmarks" => out = json!(l.db.bookmarks().unwrap_or_default()),
        "bookmark-save" => save_bookmark(l, a),
        "bookmark-delete" => delete_bookmark(l, a),
        "bookmark-move" => move_bookmark(l, a),
        "bookmark-import" => return import(l, win, tx),
        "import-sources" => {
            let root = impor::root(&l.app);
            std::thread::spawn(move || tx.send(json!(impor::sources(&root))));
            return;
        }
        "import-from" => return import_from(l, text(a).into(), tx),
        "keys" => {
            let all = keys::ALL.iter().map(|c| json!({ "cmd": c.0, "label": c.1, "accel": keys::shown(c.0), "own": l.settings.value.keys.contains_key(c.0) }));
            out = all.collect();
        }
        "key-listen" => key_listen(l, *a == true),
        "key-set" => {
            keys::listen(false);
            let changed = keys::changed(&l.settings.value.keys, text(&a["cmd"]), a["accel"].as_str());
            let ok = keys::valid(&changed);
            if ok {
                l.update_settings(&json!({ "keys": changed }));
            }
            menu::refresh(&l.app);
            out = ok.into();
        }
        "profiles" => out = json!({ "all": profil::list(), "here": profil::here(), "supported": profil::supported() }),
        "profile-new" => out = new_profile(a),
        "profile-open" => profil::launch(text(a), None),
        "profile-delete" => out = json!(profil::delete(&l.app, text(a))),
        "bookmark-export" => return export(l, win, tx),
        "downloads" => out = json!(l.downloads_view(secret)),
        "download-action" => out = json!(l.download_action(win, a["id"].as_i64().unwrap_or(0), text(&a["action"]), secret)),
        "downloads-clear" => clear_downloads(l),
        "download-folder" => {
            let Some(w) = l.win(win) else { return };
            l.app.dialog().file().set_title("Pilih folder unduhan").set_parent(&w.window).pick_folder(|dir| {
                if let Some(dir) = dir.and_then(|d| d.into_path().ok()) {
                    post(move |l| l.update_settings(&json!({ "downloadDir": dir.to_string_lossy() })));
                }
            });
        }
        "memory" => {
            let all = l.windows.iter().flat_map(|w| &w.tabs).filter(|t| is_web(&t.url));
            let (total, live) = all.fold((0, 0), |(n, a), t| (n + 1, a + u32::from(t.web.is_some())));
            out = json!({ "tabs": total, "live": live });
        }
        "rest-all" => l.rest_all(None),
        "shells" => out = json!(terminal::shells()),
        #[cfg(windows)]
        "permissions" => {
            let Some(w) = l.win(win) else { return };
            return native::permissions(&w.shell, Box::new(move |all| drop(tx.send(json!(all)))));
        }
        #[cfg(not(windows))]
        "permissions" => out = json!(l.permissions(l.win(win).is_some_and(|w| w.secret))),
        #[cfg(not(windows))]
        "permission-forget" => l.forget_permission(a["kind"].as_i64().unwrap_or(0) as i32, text(&a["origin"])),
        #[cfg(not(windows))]
        "passwords" => out = json!(l.db.passwords().unwrap_or_default()),
        #[cfg(not(windows))]
        "password-copy" => l.copy_password(win, a.as_i64().unwrap_or(0)),
        #[cfg(not(windows))]
        "password-delete" => _ = l.db.delete_password(a.as_i64().unwrap_or(0)),
        #[cfg(windows)]
        "permission-forget" => {
            let Some(w) = l.win(win) else { return };
            let kind = a["kind"].as_i64().unwrap_or(0) as i32;
            return native::forget_permission(&w.shell, kind, text(&a["origin"]), Box::new(move |()| drop(tx.send(Value::Null))));
        }
        "clear-data" => clear_data(l, win, a),
        "default-browser" => out = native::is_default_browser().into(),
        "set-default-browser" => native::set_default_browser(&l.app),
        "update" => out = json!(l.update),
        "update-check" => updater::check(l),
        "update-install" => _ = l.leave("Pasang versi baru sekarang?", "Pasang", updater::install),
        "open-release" => {
            if !updater::REPO.is_empty() {
                l.open(win, &format!("https://github.com/{}/releases", updater::REPO), false, None);
            }
        }
        _ => return,
    }
    let _ = tx.send(out);
}

fn boot(l: &Inti, win: u32, secret: bool) -> Value {
    json!({
        "settings": l.settings.value,
        "private": secret,
        "platform": std::env::consts::OS,
        "ownPasswords": native::OWN_PASSWORDS,
        "arch": std::env::consts::ARCH,
        "version": env!("CARGO_PKG_VERSION"),
        "engine": tauri::webview_version().unwrap_or_default(),
        "repo": updater::REPO,
        "report": report_url(),
        "around": l.win(win).map(Win::around),
        "profile": profil::name(),
        "update": l.update,
    })
}

/// Formulir masalah baru di GitHub. Yang sudah terisi hanya versi, sistem, dan mesin web; tidak ada data penjelajahan.
fn report_url() -> Option<String> {
    let (system, engine) = if cfg!(target_os = "macos") {
        ("Mac", "WebKit")
    } else if cfg!(windows) {
        ("Windows", "WebView2")
    } else {
        ("Linux", "WebKitGTK")
    };
    let body = format!(
        "**Apa yang terjadi?**\n\n\n**Apa yang seharusnya terjadi?**\n\n\n**Bagaimana cara mengulanginya?**\n\n\n---\nLavora {}, {system} ({}), {engine} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        tauri::webview_version().unwrap_or_default(),
    );
    let form = format!("https://github.com/{}/issues/new", updater::REPO);
    url::Url::parse_with_params(&form, [("body", body)]).ok().filter(|_| !updater::REPO.is_empty()).map(String::from)
}

fn save_bookmark(l: &mut Inti, a: &Value) {
    if let Ok(b) = serde_json::from_value::<Bookmark>(a.clone()) {
        l.save_bookmark(&b);
    }
}

pub fn delete_bookmark(l: &mut Inti, a: &Value) {
    let _ = l.db.delete_bookmark(a.as_i64().unwrap_or(0));
    l.everywhere();
}

/// Pindahkan sebelum penanda lain; `folder` ikut berubah bila diberikan.
fn move_bookmark(l: &mut Inti, a: &Value) {
    let id = a["id"].as_i64().unwrap_or(0);
    if let (Some(folder), Ok(Some(b))) = (a["folder"].as_str(), l.db.bookmark(id))
        && b.folder != folder
    {
        let _ = l.db.update_bookmark(&Bookmark { folder: folder.trim().chars().take(80).collect(), ..b });
    }
    let _ = l.db.move_bookmark(id, a["before"].as_i64());
    l.everywhere();
}

fn clear_downloads(l: &mut Inti) {
    let _ = l.db.clear_downloads();
    l.private_downloads.retain(|d| d.state == "progress");
    l.everywhere();
}

fn clear_data(l: &mut Inti, win: u32, a: &Value) {
    const HOUR: i64 = 3_600_000;
    if a["history"] == true {
        let since = match text(&a["range"]) {
            "all" => 0,
            "week" => db::now() - 7 * 24 * HOUR,
            "day" => db::now() - 24 * HOUR,
            _ => db::now() - HOUR,
        };
        let _ = l.db.clear_history(since);
        for w in &mut l.windows {
            w.closed.clear();
            for t in &mut w.tabs {
                (t.prior, t.later) = (vec![], vec![]);
            }
        }
        if since == 0 {
            l.session.take_offered();
        }
    }
    // Mesin web hanya menyediakan penghapusan menyeluruh untuk cookie, data situs, dan cache.
    if a["sites"] == true
        && let Some(w) = l.win(win)
        && let Err(e) = w.shell.clear_all_browsing_data()
    {
        eprintln!("data situs gagal dihapus: {e}");
    }
    if a["sites"] == true {
        for t in l.windows.iter_mut().flat_map(|w| &mut w.tabs) {
            t.rest = None;
        }
        let _ = l.db.clear_passwords();
    }
    if a["downloads"] == true {
        clear_downloads(l);
    }
    l.everywhere();
}

fn import(l: &Inti, win: u32, tx: Reply) {
    let Some(w) = l.win(win) else { return };
    let pick = l.app.dialog().file().set_title("Pilih berkas penanda").add_filter("Berkas penanda HTML", &["html", "htm"]).set_parent(&w.window);
    pick.pick_file(move |file| {
        let html = file.and_then(|f| f.into_path().ok()).and_then(|p| std::fs::read(p).ok());
        post(move |l| {
            let out = html.map(|h| {
                let items = bookmarks_html::parse(&String::from_utf8_lossy(&h));
                let added = l.db.add_bookmarks(&items).unwrap_or(0);
                l.everywhere();
                json!({ "found": items.len(), "added": added })
            });
            let _ = tx.send(json!(out));
        });
    });
}

/// Riwayat puluhan ribu baris dimasukkan sedikit demi sedikit, supaya jendela tidak macet.
fn import_from(l: &Inti, id: String, tx: Reply) {
    let root = impor::root(&l.app);
    std::thread::spawn(move || {
        let loot = impor::sources(&root).into_iter().find(|s| s.id == id).ok_or_else(|| "Peramban itu tidak lagi ditemukan.".to_string()).and_then(|s| impor::read(&s));
        let loot = match loot {
            Ok(l) => l,
            Err(e) => return drop(tx.send(json!({ "error": e }))),
        };
        let added = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        for part in loot.visits.chunks(500) {
            let (part, added) = (part.to_vec(), added.clone());
            post(move |l| {
                let n = l.db.import_visits(&part).unwrap_or(0);
                added.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
            });
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        post(move |l| {
            let marks = l.db.add_bookmarks(&loot.bookmarks).unwrap_or(0);
            l.everywhere();
            let _ = tx.send(json!({ "bookmarks": marks, "visits": added.load(std::sync::atomic::Ordering::Relaxed) }));
        });
    });
}

fn new_profile(a: &Value) -> Value {
    let id = profil::supported().then(|| profil::add(text(a))).flatten();
    if let Some(id) = &id {
        profil::launch(id, None);
    }
    json!(id)
}

/// Selama pengguna memilih tombol, pintasan lama dimatikan. Bila halamannya keburu ditutup, pintasan hidup lagi sendiri.
fn key_listen(l: &Inti, on: bool) {
    keys::listen(on);
    menu::refresh(&l.app);
    if on {
        tauri::async_runtime::spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(12)).await;
            post(|l| key_listen(l, false));
        });
    }
}

fn export(l: &Inti, win: u32, tx: Reply) {
    let Some(w) = l.win(win) else { return };
    let html = bookmarks_html::export(&l.db.bookmarks().unwrap_or_default());
    let save = l.app.dialog().file().set_file_name("penanda-lavora.html").add_filter("HTML", &["html"]).set_parent(&w.window);
    save.save_file(move |file| {
        let done = file.and_then(|f| f.into_path().ok()).map(|p| std::fs::write(p, html).is_ok());
        let _ = tx.send(json!(done));
    });
}

/// Sorot kemunculan berikutnya dan hitung semuanya. Balasannya jumlah temuan.
fn find(l: &Inti, win: u32, a: &Value, tx: Reply) {
    let Some(v) = l.win(win).and_then(Win::current).filter(|t| t.problem.is_none()).and_then(|t| t.web.as_ref()) else {
        let _ = tx.send(0.into());
        return;
    };
    let js = format!(
        "((q, back, fresh) => {{
          const s = getSelection();
          if (!q) {{ s?.removeAllRanges(); return 0 }}
          if (fresh && s?.rangeCount) s.collapseToStart();
          if (!window.find(q, false, back, true, false, true, false)) return 0;
          return Math.max(1, (document.body?.innerText ?? '').toLowerCase().split(q.toLowerCase()).length - 1);
        }})({}, {}, {})",
        a["text"], a["back"] == true, a["fresh"] == true
    );
    let tx = std::sync::Mutex::new(Some(tx));
    let _ = v.eval_with_callback(js, move |reply| {
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(json!(reply.parse::<u32>().unwrap_or(0)));
        }
    });
}

pub fn toggle_mute(l: &mut Inti, win: u32, tab: u32) {
    if let Some(t) = l.win(win).and_then(|w| w.tab(tab))
        && let Some(v) = &t.web
    {
        native::set_muted(v, !t.info.muted);
        l.look(win, tab);
    }
}

/// Perintah dari pintasan papan ketik dan menu. Nama perintahnya ada di keys.rs.
pub fn run(l: &mut Inti, win: u32, cmd: &str) {
    let Some(w) = l.win(win) else {
        // Di Mac aplikasi bisa hidup tanpa jendela.
        match cmd {
            "jendela-privat" => drop(l.open_window(true, None, &[])),
            "tutup-tab" | "tutup-jendela" => {}
            "tab-baru" | "jendela-baru" => drop(l.open_window(false, None, &[])),
            _ => {
                if let Some(id) = l.open_window(false, None, &[]) {
                    run(l, id, cmd);
                }
            }
        }
        return;
    };
    let active = w.active;
    let web = w.current().and_then(|t| t.web.clone());
    match cmd {
        "tab-baru" => drop(l.open(win, NEW_TAB, false, None)),
        "jendela-baru" => drop(l.open_window(false, None, &[])),
        "jendela-privat" => drop(l.open_window(true, None, &[])),
        "buka-lagi" => l.reopen(win, None),
        "alamat" => l.focus_address(win),
        "tutup-tab" => l.close(win, active),
        "tutup-jendela" => drop(w.window.close()),
        "cetak" => {
            if let Some(v) = web {
                let _ = v.print();
            }
        }
        "temukan" => {
            if web.is_some() {
                let _ = w.shell.set_focus();
                w.send("temukan", &());
            } else if let Some(v) = w.current().filter(|t| t.page() == Some("terminal")).and_then(|_| w.inner.get("terminal")) {
                let _ = v.set_focus();
                crate::web::send(v, "temukan", &());
            }
        }
        "laporkan" => {
            if let Some(form) = report_url() {
                l.open(win, &form, false, None);
            }
        }
        "muat-ulang" => l.reload(win),
        "perbesar" => l.zoom(win, 1),
        "perkecil" => l.zoom(win, -1),
        "ukuran-asli" => l.zoom(win, 0),
        "layar-penuh" => drop(w.window.set_fullscreen(!w.window.is_fullscreen().unwrap_or(false))),
        "alat-pengembang" => {
            if let Some(v) = web {
                if v.is_devtools_open() { v.close_devtools() } else { v.open_devtools() }
            }
        }
        "kembali" => l.history_step(win, true),
        "maju" => l.history_step(win, false),
        "hapus-data" => l.open_page(win, "lavora://pengaturan/#data"),
        "impor" => l.open_page(win, "lavora://penanda/#impor"),
        "tandai" => l.star(win),
        "ciutkan" => l.update_settings(&json!({ "compact": !l.settings.value.compact })),
        "kelompokkan" => l.group_by_site(win),
        "tidurkan" => l.rest_all(None),
        "belah" => l.toggle_split(win),
        "mode-baca" => l.read_mode(win),
        "mengambang" => l.float_video(win),
        "tangkap" => l.capture(win, false),
        "tangkap-semua" => l.capture(win, true),
        // Alamat halamannya dikirim ke Google, jadi pengguna ditanya dulu di bilah sisi.
        "terjemahkan" => {
            if web.is_some() {
                let _ = w.shell.set_focus();
                w.send("terjemahkan", &());
            }
        }
        "cari-tab" => {
            let _ = w.shell.set_focus();
            w.send("cari-tab", &());
        }
        "tab-berikut" => l.step(win, 1),
        "tab-sebelum" => l.step(win, -1),
        "sematkan" => {
            let pinned = w.current().is_some_and(|t| t.pinned);
            l.set_pinned(win, active, !pinned);
        }
        "duplikat" => l.duplicate(win, active),
        "periksa-pembaruan" => {
            l.open_page(win, "lavora://tentang/");
            updater::check(l);
        }
        "tab-9" => {
            if let Some(id) = w.tabs.last().map(|t| t.id) {
                l.activate(win, id);
            }
        }
        _ if cmd.starts_with("tab-") => {
            let i = cmd[4..].parse::<usize>().unwrap_or(0);
            if let Some(id) = w.tabs.get(i.wrapping_sub(1)).map(|t| t.id) {
                l.activate(win, id);
            }
        }
        page => l.open_page(win, &format!("lavora://{page}/")),
    }
}

impl Inti {
    fn resize_side(&mut self, win: u32, width: u32, done: bool) {
        use crate::settings::{SIDE_MAX, SIDE_MIN};
        let width = width.clamp(SIDE_MIN, SIDE_MAX);
        if done {
            return self.update_settings(&json!({ "sideWidth": width }));
        }
        if let Some(w) = self.win_mut(win) {
            w.set_side(width);
        }
    }
}

/// Jendela pop-up punya label sendiri dan tidak dikenal oleh keadaan utama.
pub fn close_popup(l: &Inti) -> bool {
    l.app.webview_windows().into_iter().find(|(name, w)| name.starts_with("popup-") && w.is_focused().unwrap_or(false)).is_some_and(|(_, w)| w.close().is_ok())
}
