//! Bilah menu Mac dan menu klik kanan. Setiap butir memakai id yang sama dengan perintah papan ketik,
//! atau `tab:<jendela>:<tab>:<tindakan>` dan `penanda:<jendela>:<id>:<tindakan>`.
use crate::commands;
use crate::inti::{Inti, Win};
use crate::urls::NEW_TAB;
use crate::{keys, profil, terminal};
use tauri::menu::{CheckMenuItemBuilder, ContextMenu, Menu, MenuBuilder, MenuItem, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, LogicalPosition, Window, Wry};

type Result<T> = tauri::Result<T>;

fn item(app: &AppHandle, id: impl Into<String>, label: &str, key: &str, enabled: bool) -> Result<MenuItem<Wry>> {
    let b = MenuItemBuilder::with_id(id.into(), label.replace('&', "&&")).enabled(enabled);
    if key.is_empty() { b.build(app) } else { b.accelerator(key).build(app) }
}

/// Butir yang menjalankan perintah, lengkap dengan pintasan yang sedang berlaku.
fn command(app: &AppHandle, id: &str, label: &str, enabled: bool) -> Result<MenuItem<Wry>> {
    item(app, id, label, &keys::shown(id), enabled)
}

/// Pintasan di bilah menu Mac ditulis ulang setelah diganti di Pengaturan. Sistem lain membacanya langsung dari keys.rs.
pub fn refresh(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if let Err(e) = bar(app).and_then(|m| app.set_menu(m)) {
        eprintln!("bilah menu gagal dibuat: {e}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

pub fn clicked(l: &mut Inti, id: &str) {
    // Nama kelompok boleh berisi titik dua, jadi bagian terakhir dibiarkan utuh.
    let part: Vec<&str> = id.splitn(4, ':').collect();
    match part.as_slice() {
        ["tab", win, tab, action] => {
            if let (Ok(w), Ok(t)) = (win.parse(), tab.parse()) {
                on_tab(l, w, t, action);
            }
        }
        ["penanda", win, id, action] => {
            if let (Ok(w), Ok(b)) = (win.parse(), id.parse()) {
                on_bookmark(l, w, b, action);
            }
        }
        ["kelompok", win, _, action] => {
            if let Ok(w) = win.parse() {
                on_group(l, w, action);
            }
        }
        ["profil", id] => profil::launch(id),
        ["profil-baru", win] => {
            if let Some(w) = win.parse().ok().and_then(|w| l.win(w)) {
                let _ = w.shell.set_focus();
                w.send("profil", &());
            }
        }
        ["keluar"] if terminal::any_busy() => {
            let win = l.last_window().unwrap_or(0);
            l.ask_busy(win, "Keluar dari Lavora?", "Keluar", |l| l.app.exit(0));
        }
        ["keluar"] => l.app.exit(0),
        ["tutup-tab" | "tutup-jendela"] if commands::close_popup(l) => {}
        [cmd] => {
            let win = l.last_window().unwrap_or(0);
            commands::run(l, win, cmd);
        }
        _ => {}
    }
}

/// Menu menunggu pilihan pengguna, jadi dibuka setelah keadaan aplikasi dilepas.
fn popup(l: &mut Inti, win: u32, menu: Result<Menu<Wry>>, at: Option<(f64, f64)>) {
    let Some(window) = l.win(win).map(|w| w.window.clone()) else { return };
    match menu {
        Ok(menu) => l.after.push(Box::new(move || show(&menu, window, at))),
        Err(e) => eprintln!("menu gagal dibuat: {e}"),
    }
}

fn show(menu: &Menu<Wry>, window: Window, at: Option<(f64, f64)>) {
    let _ = match at {
        Some((x, y)) => menu.popup_at(window, LogicalPosition::new(x, y)),
        None => menu.popup(window),
    };
}

pub fn app_popup(l: &mut Inti, win: u32, x: f64, y: f64) {
    let zoom = l.win(win).and_then(Win::current).map_or(100, |t| (t.zoom * 100.0).round() as i64);
    let web = l.win(win).and_then(Win::current).is_some_and(|t| t.web.is_some());
    let term = l.win(win).and_then(Win::current).is_some_and(|t| t.page() == Some("terminal"));
    let a = &l.app;
    let build = || {
        let zooms = SubmenuBuilder::new(a, format!("Zoom ({zoom}%)"))
            .item(&command(a, "perbesar", "Perbesar", web)?)
            .item(&command(a, "perkecil", "Perkecil", web)?)
            .item(&command(a, "ukuran-asli", "Ukuran asli", web)?)
            .build()?;
        let mut profiles = SubmenuBuilder::new(a, "Profil");
        let others = profil::list().into_iter().map(|p| (p.id, p.name));
        for (id, name) in std::iter::once((String::new(), "Utama".to_string())).chain(others) {
            let open = id == profil::here();
            profiles = profiles.item(&CheckMenuItemBuilder::with_id(format!("profil:{id}"), name.replace('&', "&&")).checked(open).enabled(!open).build(a)?);
        }
        profiles = profiles.separator().item(&item(a, format!("profil-baru:{win}"), "Profil baru…", "", profil::supported())?);
        MenuBuilder::new(a)
            .item(&command(a, "tab-baru", "Tab baru", true)?)
            .item(&command(a, "jendela-baru", "Jendela baru", true)?)
            .item(&command(a, "jendela-privat", "Jendela privat baru", true)?)
            .item(&command(a, "buka-lagi", "Buka lagi tab yang ditutup", l.win(win).is_some_and(|w| !w.closed.is_empty()))?)
            .separator()
            .item(&command(a, "ciutkan", if l.settings.value.compact { "Lebarkan bilah" } else { "Ciutkan bilah" }, true)?)
            .item(&command(a, "kelompokkan", "Kelompokkan tab menurut situs", true)?)
            .item(&command(a, "tidurkan", "Tidurkan semua tab lain", true)?)
            .separator()
            .item(&command(a, "penanda", "Kelola penanda", true)?)
            .item(&command(a, "temukan", "Temukan di halaman…", web || term)?)
            .item(&zooms)
            .item(&command(a, "cetak", "Cetak…", web)?)
            .item(&command(a, "alat-pengembang", "Alat pengembang", web)?)
            .item(&command(a, "terminal", "Terminal", true)?)
            .separator()
            .item(&profiles.build()?)
            .item(&command(a, "privasi", "Privasi", true)?)
            .item(&command(a, "tentang", "Tentang Lavora", true)?)
            .separator()
            .item(&command(a, "keluar", "Keluar dari Lavora", true)?)
            .build()
    };
    let m = build();
    popup(l, win, m, Some((x, y)));
}

pub fn tab(l: &mut Inti, win: u32, id: u32) {
    let Some(w) = l.win(win) else { return };
    let Some(i) = w.tabs.iter().position(|t| t.id == id) else { return };
    let (t, a) = (&w.tabs[i], &l.app);
    let on = |action: &str| format!("tab:{win}:{id}:{action}");
    let build = || {
        let mut m = MenuBuilder::new(a)
            .item(&item(a, on("sebelah"), "Tab baru di bawahnya", "", true)?)
            .item(&item(a, on("muat"), "Muat ulang", "", t.web.is_some())?)
            .item(&item(a, on("duplikat"), "Duplikat", "", t.page() != Some("tab-baru"))?)
            .item(&item(a, on("sematkan"), if t.pinned { "Lepas sematan" } else { "Sematkan" }, "", true)?);
        let mut groups = SubmenuBuilder::new(a, "Kelompok").item(&item(a, on("kelompok-baru"), "Kelompok baru…", "", true)?);
        let mut names: Vec<&String> = w.tabs.iter().map(|x| &x.group).filter(|g| !g.is_empty() && **g != t.group).collect();
        names.dedup();
        for name in names {
            groups = groups.item(&item(a, on(&format!("ke:{name}")), &name.replace('&', "&&"), "", true)?);
        }
        if !t.group.is_empty() {
            groups = groups.item(&item(a, on("ke:"), "Keluarkan dari kelompok", "", true)?);
        }
        m = m.item(&groups.separator().item(&command(a, "kelompokkan", "Kelompokkan semua menurut situs", true)?).build()?);
        let beside = w.seen(id) && w.partner().is_some();
        m = m.item(&item(a, on("belah"), if beside { "Kembali ke satu halaman" } else { "Tampilkan berdampingan" }, "", beside || w.tabs.len() > 1 || t.page().is_none())?);
        let mut there = SubmenuBuilder::new(a, "Pindahkan ke jendela").item(&item(a, on("pindah:"), "Jendela baru", "", w.tabs.len() > 1)?);
        for x in l.windows.iter().filter(|x| x.id != win && x.secret == w.secret) {
            let name = x.current().map(|t| t.shown_title()).unwrap_or_default();
            there = there.item(&item(a, on(&format!("pindah:{}", x.id)), &name.chars().take(48).collect::<String>(), "", true)?);
        }
        m = m.item(&there.build()?);
        if t.page().is_none() {
            let awake = l.kept_awake(&t.url);
            m = m.item(&item(a, on("terjaga"), if awake { "Izinkan situs ini tidur" } else { "Jangan tidurkan situs ini" }, "", true)?);
        }
        if crate::native::CAN_MUTE {
            m = m.item(&item(a, on("bisu"), if t.info.muted { "Bunyikan" } else { "Bisukan" }, "", t.web.is_some())?);
        }
        m.separator()
            .item(&item(a, on("tutup"), "Tutup tab", "", true)?)
            .item(&item(a, on("tutup-lain"), "Tutup tab lain", "", w.tabs.iter().any(|x| x.id != id && !x.pinned))?)
            .item(&item(a, on("tutup-bawah"), "Tutup tab di bawahnya", "", w.tabs[i + 1..].iter().any(|x| !x.pinned))?)
            .item(&command(a, "buka-lagi", "Buka lagi tab yang ditutup", !w.closed.is_empty())?)
            .build()
    };
    let m = build();
    popup(l, win, m, None);
}

fn on_tab(l: &mut Inti, win: u32, id: u32, action: &str) {
    match action {
        "sebelah" => drop(l.open(win, NEW_TAB, false, Some(id))),
        "muat" => {
            l.activate(win, id);
            l.reload(win);
        }
        "duplikat" => l.duplicate(win, id),
        "sematkan" => {
            let pinned = l.win(win).and_then(|w| w.tab(id)).is_some_and(|t| t.pinned);
            l.set_pinned(win, id, !pinned);
        }
        "bisu" => commands::toggle_mute(l, win, id),
        "terjaga" => {
            if let Some(url) = l.win(win).and_then(|w| w.tab(id)).map(|t| t.url.clone()) {
                l.toggle_awake(&url);
            }
        }
        "kelompok-baru" => {
            if let Some(w) = l.win(win) {
                let _ = w.shell.set_focus();
                w.send("kelompok", &serde_json::json!({ "id": id }));
            }
        }
        "belah" => {
            if l.win(win).is_some_and(|w| w.active == id || (w.seen(id) && w.partner().is_some())) {
                l.toggle_split(win);
            } else {
                l.split_with(win, id);
            }
        }
        _ if action.starts_with("pindah:") => l.move_to(win, id, action[7..].parse().ok()),
        _ if action.starts_with("ke:") => l.set_group(win, id, &action[3..]),
        "tutup" => l.close(win, id),
        "tutup-lain" => l.close_others(win, id, false),
        "tutup-bawah" => l.close_others(win, id, true),
        _ => {}
    }
}

pub fn group(l: &mut Inti, win: u32, name: &str) {
    let a = &l.app;
    let on = |action: &str| format!("kelompok:{win}:0:{action}:{name}");
    let build = || {
        MenuBuilder::new(a)
            .item(&item(a, on("nama"), "Ganti nama…", "", true)?)
            .item(&item(a, on("tidur"), "Tidurkan tab di kelompok ini", "", true)?)
            .item(&item(a, on("bubar"), "Bubarkan kelompok", "", true)?)
            .separator()
            .item(&item(a, on("tutup"), "Tutup semua tabnya", "", true)?)
            .build()
    };
    let m = build();
    popup(l, win, m, None);
}

fn on_group(l: &mut Inti, win: u32, action: &str) {
    let Some((action, name)) = action.split_once(':') else { return };
    match action {
        "nama" => {
            if let Some(w) = l.win(win) {
                let _ = w.shell.set_focus();
                w.send("kelompok", &serde_json::json!({ "name": name }));
            }
        }
        "tidur" => l.rest_all(Some((win, name))),
        "bubar" => l.rename_group(win, name, ""),
        "tutup" => l.close_group(win, name),
        _ => {}
    }
}

pub fn bookmark(l: &mut Inti, win: u32, id: i64) {
    let a = &l.app;
    let on = |action: &str| format!("penanda:{win}:{id}:{action}");
    let build = || {
        MenuBuilder::new(a)
            .item(&item(a, on("buka"), "Buka di tab baru", "", true)?)
            .item(&item(a, on("privat"), "Buka di jendela privat", "", true)?)
            .separator()
            .item(&item(a, on("sunting"), "Sunting…", "", true)?)
            .item(&item(a, on("hapus"), "Hapus", "", true)?)
            .separator()
            .item(&command(a, "penanda", "Kelola penanda", true)?)
            .build()
    };
    let m = build();
    popup(l, win, m, None);
}

fn on_bookmark(l: &mut Inti, win: u32, id: i64, action: &str) {
    let Ok(Some(b)) = l.db.bookmark(id) else { return };
    match action {
        "buka" => drop(l.open(win, &b.url, false, None)),
        "privat" => drop(l.open_window(true, None, &[b.url])),
        "sunting" => l.edit_bookmark(win, &b, false),
        "hapus" => commands::delete_bookmark(l, &id.into()),
        _ => {}
    }
}

#[cfg(target_os = "macos")]
pub fn bar(a: &AppHandle) -> Result<Menu<Wry>> {
    use tauri::menu::PredefinedMenuItem as P;
    let i = |id: &str, label: &str| command(a, id, label, true);
    let app = SubmenuBuilder::new(a, "Lavora")
        .item(&i("tentang", "Tentang Lavora")?)
        .item(&i("periksa-pembaruan", "Periksa pembaruan…")?)
        .separator()
        .item(&i("pengaturan", "Pengaturan…")?)
        .separator()
        .item(&P::services(a, Some("Layanan"))?)
        .separator()
        .item(&P::hide(a, Some("Sembunyikan Lavora"))?)
        .item(&P::hide_others(a, Some("Sembunyikan yang lain"))?)
        .item(&P::show_all(a, Some("Tampilkan semua"))?)
        .separator()
        .item(&item(a, "keluar", "Keluar dari Lavora", "Cmd+Q", true)?)
        .build()?;
    let file = SubmenuBuilder::new(a, "Berkas")
        .item(&i("tab-baru", "Tab baru")?)
        .item(&i("jendela-baru", "Jendela baru")?)
        .item(&i("jendela-privat", "Jendela privat baru")?)
        .item(&i("buka-lagi", "Buka lagi tab yang ditutup")?)
        .separator()
        .item(&i("alamat", "Buka alamat…")?)
        .item(&i("cetak", "Cetak…")?)
        .separator()
        .item(&i("tutup-tab", "Tutup tab")?)
        .item(&i("tutup-jendela", "Tutup jendela")?)
        .build()?;
    let edit = SubmenuBuilder::new(a, "Edit")
        .item(&P::undo(a, Some("Urungkan"))?)
        .item(&P::redo(a, Some("Ulangi"))?)
        .separator()
        .item(&P::cut(a, Some("Potong"))?)
        .item(&P::copy(a, Some("Salin"))?)
        .item(&P::paste(a, Some("Tempel"))?)
        .item(&P::select_all(a, Some("Pilih semua"))?)
        .separator()
        .item(&i("temukan", "Temukan di halaman…")?)
        .build()?;
    let view = SubmenuBuilder::new(a, "Tampilan")
        .item(&i("muat-ulang", "Muat ulang")?)
        .separator()
        .item(&i("perbesar", "Perbesar")?)
        .item(&i("perkecil", "Perkecil")?)
        .item(&i("ukuran-asli", "Ukuran asli")?)
        .separator()
        .item(&i("belah", "Dua halaman berdampingan")?)
        .item(&i("mode-baca", "Mode baca")?)
        .item(&i("mengambang", "Video mengambang")?)
        .item(&i("tangkap", "Tangkap layar")?)
        .item(&i("tangkap-semua", "Simpan seluruh halaman sebagai PDF")?)
        .item(&i("terjemahkan", "Terjemahkan…")?)
        .separator()
        .item(&P::fullscreen(a, Some("Layar penuh"))?)
        .item(&i("terminal", "Terminal")?)
        .item(&i("alat-pengembang", "Alat pengembang")?)
        .build()?;
    let history = SubmenuBuilder::new(a, "Riwayat")
        .item(&i("kembali", "Kembali")?)
        .item(&i("maju", "Maju")?)
        .separator()
        .item(&i("riwayat", "Tampilkan riwayat")?)
        .item(&i("unduhan", "Tampilkan unduhan")?)
        .item(&i("hapus-data", "Hapus data penjelajahan…")?)
        .build()?;
    let bookmarks = SubmenuBuilder::new(a, "Penanda")
        .item(&i("tandai", "Tandai halaman ini")?)
        .item(&i("penanda", "Kelola penanda")?)
        .item(&i("impor", "Impor penanda…")?)
        .build()?;
    let mut tabs = SubmenuBuilder::new(a, "Tab")
        .item(&i("cari-tab", "Cari tab…")?)
        .item(&i("ciutkan", "Ciutkan atau lebarkan bilah")?)
        .item(&i("kelompokkan", "Kelompokkan tab menurut situs")?)
        .item(&i("tidurkan", "Tidurkan semua tab lain")?)
        .item(&i("tab-berikut", "Tab berikutnya")?)
        .item(&i("tab-sebelum", "Tab sebelumnya")?)
        .separator()
        .item(&i("sematkan", "Sematkan atau lepas tab")?)
        .item(&i("duplikat", "Duplikat tab")?)
        .separator();
    for n in 1..=9 {
        let label = if n == 9 { "Tab terakhir".to_string() } else { format!("Tab ke-{n}") };
        tabs = tabs.item(&item(a, format!("tab-{n}"), &label, &format!("Cmd+{n}"), true)?);
    }
    let window = SubmenuBuilder::new(a, "Jendela").item(&P::minimize(a, Some("Ciutkan"))?).item(&P::maximize(a, Some("Zum"))?).build()?;
    let help = SubmenuBuilder::new(a, "Bantuan").item(&i("tentang", "Catatan perubahan")?).item(&i("privasi", "Privasi")?).build()?;
    MenuBuilder::new(a).items(&[&app, &file, &edit, &view, &history, &bookmarks, &tabs.build()?, &window, &help]).build()
}
