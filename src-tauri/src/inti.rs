//! Seluruh keadaan Lavora. Hanya disentuh di utas utama, lewat antrean `post`, jadi tidak ada kunci
//! yang bisa saling menunggu antara perintah antarmuka dan peristiwa dari mesin web.
use crate::db::{self, Bookmark, Db, Download};
use crate::session::{Bounds, SavedTab, SavedWindow, Session};
use crate::settings::Store;
use crate::suggest::{self, Candidate, Kind, Reply, Suggestion};
use crate::updater::UpdateState;
use crate::urls::{self, NEW_TAB, host_of, internal_page, is_web};
use crate::belah::Pair;
use crate::{alat, downloads, hemat, icons, keys, native, sertifikat, terminal, web};
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;
use tauri::webview::Color;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Rect, Theme, Webview, Window, WindowEvent};

type Job = Box<dyn FnOnce(&mut Inti) + Send>;

/// Sudah menerima pekerjaan sebelum `start`. macOS 15 mengirim alamat yang diklik di aplikasi lain sebelum Lavora siap.
static QUEUE: LazyLock<(Sender<Job>, Mutex<Option<Receiver<Job>>>)> = LazyLock::new(|| {
    let (tx, rx) = channel();
    (tx, Mutex::new(Some(rx)))
});
thread_local! {
    static INTI: RefCell<Option<Inti>> = const { RefCell::new(None) };
    static LATER: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
}

/// Lebar bilah yang diciutkan. Di Mac harus memuat tombol jendela.
const RAIL: u32 = if cfg!(target_os = "macos") { 80 } else { 60 };

/// Jalankan pekerjaan di utas utama setelah peristiwa yang sedang berlangsung selesai.
/// Membuat webview dari dalam peristiwa WebView2 akan macet, jadi semua callback lewat sini.
pub fn post(job: impl FnOnce(&mut Inti) + Send + 'static) {
    let _ = QUEUE.0.send(Box::new(job));
}

/// Hanya dari utas utama. Bila keadaan sedang dipakai, pekerjaan ditunda sampai pemakainya selesai.
pub fn run(job: Job) {
    let mut next = Some(job);
    while let Some(job) = next {
        let after = INTI.with(|c| match c.try_borrow_mut() {
            Ok(mut g) => {
                let inti = g.as_mut()?;
                job(inti);
                Some(std::mem::take(&mut inti.after))
            }
            Err(_) => {
                LATER.with(|l| l.borrow_mut().push_back(job));
                None
            }
        });
        let Some(after) = after else { return };
        after.into_iter().for_each(|f| f());
        next = LATER.with(|l| l.borrow_mut().pop_front());
    }
}

/// `first` mendahului pekerjaan yang sudah menunggu.
pub fn start(app: AppHandle, inti: Inti, first: impl FnOnce(&mut Inti) + Send + 'static) {
    INTI.with(|c| *c.borrow_mut() = Some(inti));
    let Some(rx) = QUEUE.1.lock().unwrap().take() else { return };
    std::thread::spawn(move || {
        for job in std::iter::once(Box::new(first) as Job).chain(rx) {
            if app.run_on_main_thread(move || run(job)).is_err() {
                break;
            }
        }
    });
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// load atau crash
    pub kind: &'static str,
    /// putus, nama, tolak, lambat, sertifikat, henti, atau lain
    pub cause: &'static str,
    pub detail: String,
    pub url: String,
    pub can_try_http: bool,
}

impl Problem {
    /// Bisakah pengguna tetap membukanya? Hanya bila sertifikatnya terlihat, dan alamatnya di jaringan sendiri.
    fn can_trust(&self) -> bool {
        self.cause == "sertifikat" && sertifikat::seen(&self.url)
    }

    fn state(&self) -> Value {
        let mut s = json!(self);
        s["canTrust"] = self.can_trust().into();
        s
    }
}

/// Yang tampil di sebuah tab sebelum alamat lain diminta; kosong bila belum ada yang tampil.
#[derive(Default)]
pub struct Shown {
    url: String,
    title: String,
    icon: Option<String>,
    problem: Option<Problem>,
}

pub struct Tab {
    pub id: u32,
    pub title: String,
    pub url: String,
    pub icon: Option<String>,
    pub pinned: bool,
    pub loading: bool,
    pub problem: Option<Problem>,
    /// Kosong berarti halaman internal, atau tab tidur yang belum memakai memori.
    pub web: Option<Webview>,
    pub zoom: f64,
    pub opener: Option<u32>,
    pub info: native::Info,
    pub assumed_https: bool,
    /// Situs yang baru saja dialihkan ke https; bila ia kembali ke http, situsnya memang tidak mendukung https.
    pub upgraded: String,
    /// Terisi selama alamat yang diminta belum mulai tampil.
    pub waiting: Option<Shown>,
    /// Halaman yang masih ada di balik pesan gagal.
    pub behind: Option<Shown>,
    /// Bertambah tiap kali tab ini menuju alamat lain.
    pub turn: u32,
    pub recorded: String,
    /// Nama kelompoknya di bilah sisi; kosong berarti tidak berkelompok.
    pub group: String,
    /// Terakhir kali tab ini dilihat atau dibuka.
    pub seen: Instant,
    /// Sedang ditanya apakah boleh tidur, dan kapan terakhir kali ia menolak.
    pub asking: Option<Instant>,
    pub retry: Option<Instant>,
    pub suspended: bool,
    /// Memakai kamera atau mikrofon sejak halamannya dibuka.
    pub capturing: bool,
    /// Situs dan nama pengguna yang baru diketik, untuk situs yang menanyakan kata sandi di halaman berikutnya.
    #[cfg(not(windows))]
    pub login: Option<(String, String)>,
    pub rest: Option<hemat::Rest>,
    /// Riwayat maju-mundur dari sebelum tab ini tidur.
    pub prior: Vec<String>,
    pub later: Vec<String>,
}

impl Tab {
    fn new(id: u32, url: &str) -> Self {
        Self {
            id, title: String::new(), url: url.into(), icon: None, pinned: false, loading: false, problem: None, web: None, zoom: 1.0,
            opener: None, info: native::Info::default(), assumed_https: false, upgraded: String::new(), waiting: None, behind: None, turn: 0, recorded: String::new(),
            group: String::new(), seen: Instant::now(), asking: None, retry: None, suspended: false, capturing: false, #[cfg(not(windows))] login: None, rest: None, prior: vec![], later: vec![],
        }
    }

    pub fn page(&self) -> Option<&'static str> {
        internal_page(&self.url)
    }

    /// Tab ini menuju alamat lain. Yang masih tampil diingat, juga bila permintaan sebelumnya belum sempat terbuka.
    fn ask_for(&mut self, url: &str) {
        let shown = Shown {
            url: std::mem::replace(&mut self.url, url.into()),
            title: std::mem::take(&mut self.title),
            icon: self.icon.take(),
            problem: self.problem.take(),
        };
        self.waiting.get_or_insert(shown);
        self.turn += 1;
        self.loading = true;
    }

    /// Alamat yang diminta tidak jadi terbuka, jadi tabnya kembali ke halaman yang masih tampil.
    fn give_up(&mut self) {
        self.loading = false;
        if let Some(s) = self.waiting.take() {
            self.show(s);
        }
    }

    fn show(&mut self, s: Shown) {
        if !s.url.is_empty() {
            (self.url, self.title, self.icon, self.problem) = (s.url, s.title, s.icon, s.problem);
        }
    }

    pub fn shown_title(&self) -> String {
        match self.page() {
            Some("terminal") if !self.title.is_empty() => self.title.clone(),
            Some(p) => urls::page_title(p).into(),
            None if self.title.is_empty() => urls::pretty_url(&self.url).into(),
            None => self.title.clone(),
        }
    }

    fn worth_saving(&self) -> bool {
        self.page().map_or_else(|| is_web(&self.url), |p| p != "tab-baru" && p != "selamat-datang")
    }

    fn saved(&self) -> SavedTab {
        // Shell tidak bisa dihidupkan lagi, jadi terminal yang dibuka kembali memulai sesi baru di folder yang sama.
        let url = if self.page() == Some("terminal") { terminal::remembered(&self.url) } else { self.url.clone() };
        SavedTab { url, title: self.title.clone(), pinned: self.pinned, icon: self.icon.clone(), group: self.group.clone() }
    }

    fn state(&self) -> Value {
        json!({
            "id": self.id, "title": self.shown_title(), "url": self.url, "icon": if self.page().is_some() { None } else { self.icon.as_ref() },
            "loading": self.loading, "audible": self.info.audible, "muted": self.info.muted, "pinned": self.pinned,
            "page": self.page(), "problem": self.problem.as_ref().map(Problem::state), "asleep": self.asleep(), "group": self.group,
        })
    }
}

/// Kalimat dialog tentang hal yang akan ikut berhenti; kosong berarti tidak ada yang perlu ditanyakan.
fn at_stake(terminal: bool, files: &[Download]) -> String {
    let mut text = vec![];
    if terminal {
        text.push("Masih ada program yang berjalan di terminal. Program itu akan ikut dihentikan.".to_string());
    }
    match files {
        [] => {}
        [d] => text.push(format!("\"{}\" belum selesai diunduh. Unduhannya akan dihentikan dan harus diulang dari awal.", d.name)),
        all => text.push(format!("{} unduhan belum selesai. Semuanya akan dihentikan dan harus diulang dari awal.", all.len())),
    }
    text.join("\n\n")
}

/// Unduhan yang terputus tidak bisa dilanjutkan nanti, dan sisanya bisa dikira berkas jadi.
fn stop(all: &[Download]) {
    for d in all {
        native::steer(&d.url, &d.path, native::Steer::Cancel);
    }
    #[cfg(target_os = "macos")]
    downloads::sweep(all);
}

pub struct ClosedTab {
    pub id: u32,
    pub at: i64,
    pub saved: SavedTab,
}

pub struct Win {
    pub id: u32,
    pub window: Window,
    pub shell: Webview,
    pub secret: bool,
    pub tabs: Vec<Tab>,
    pub active: u32,
    pub closed: Vec<ClosedTab>,
    /// Satu webview per halaman internal, dipakai bersama oleh semua tab di jendela ini.
    pub inner: HashMap<&'static str, Webview>,
    /// Kapan tiap halaman internal terakhir ditinggalkan.
    pub left: HashMap<&'static str, Instant>,
    /// Kelompok tab yang dilipat.
    pub folded: Vec<String>,
    pub focused: bool,
    /// Video layar penuh: halaman menutupi bilah sisi.
    pub theatre: bool,
    external: Option<(u32, String)>,
    /// Pertanyaan izin atau kata sandi yang sedang tampil di bilah sisi.
    #[cfg(not(windows))]
    pub asked: Option<u32>,
    placed: HashMap<String, (f64, f64, f64, f64)>,
    pushing: bool,
    side_width: u32,
    pub compact: bool,
    /// Bilah yang diciutkan sedang dilebarkan sebentar, misalnya untuk mengetik alamat.
    pub peek: bool,
    pub pair: Option<Pair>,
    /// Sisa jendela di kiri dan kanan halaman tab baru, supaya fotonya menyambung dengan bilah.
    around: (f64, f64),
    /// Terang atau gelapnya latar jendela, yang tampak di celah antara dua halaman.
    tinted: Option<bool>,
    /// Pengguna sudah setuju menghentikan program di terminal.
    sure: bool,
}

impl Win {
    pub fn tab(&self, id: u32) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    pub fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn current(&self) -> Option<&Tab> {
        self.tab(self.active)
    }
    pub fn on_start(&self) -> bool {
        self.current().is_some_and(|t| t.page() == Some("tab-baru"))
    }
    /// Webview yang sedang mengisi area halaman.
    pub fn view(&self) -> Option<&Webview> {
        self.view_of(self.current()?)
    }
    pub fn view_of<'a>(&'a self, t: &'a Tab) -> Option<&'a Webview> {
        t.page().map_or(t.web.as_ref(), |p| self.inner.get(p))
    }
    fn size(&self) -> (f64, f64) {
        let scale = self.window.scale_factor().unwrap_or(1.0);
        self.window.inner_size().map_or((1200.0, 800.0), |s| (f64::from(s.width) / scale, f64::from(s.height) / scale))
    }

    pub fn send(&self, name: &str, data: &impl Serialize) {
        web::send(&self.shell, name, data);
    }

    fn place(&mut self, view: &Webview, at: Option<(f64, f64, f64, f64)>) {
        let last = self.placed.get(view.label()).copied();
        // Lebar nol menandai webview yang disembunyikan.
        let now = at.unwrap_or_default();
        if last == Some(now) {
            return;
        }
        if at.is_some() {
            let _ = view.set_bounds(Rect { position: LogicalPosition::new(now.0, now.1).into(), size: LogicalSize::new(now.2, now.3).into() });
            if last.is_none_or(|l| l.2 == 0.0) {
                let _ = view.show();
                native::background(view, false);
            }
        } else {
            let _ = view.hide();
            native::background(view, true);
        }
        self.placed.insert(view.label().into(), now);
    }

    #[cfg(feature = "uji")]
    pub fn shows(&self, label: &str) -> bool {
        self.placed.get(label).is_some_and(|r| r.2 > 0.0)
    }

    pub fn forget_place(&mut self, v: &Webview) {
        self.placed.remove(v.label());
    }

    /// Lupakan dan tutup sebuah webview.
    pub fn forget(&mut self, v: &Webview) {
        self.forget_place(v);
        let _ = v.close();
    }

    pub fn side(&self) -> u32 {
        if self.compact && !self.peek { RAIL } else { self.side_width }
    }

    pub fn set_side(&mut self, width: u32) {
        self.side_width = width;
        self.layout();
    }

    pub fn layout(&mut self) {
        let (w, h) = self.size();
        if w < 1.0 || h < 1.0 {
            return; // jendela diciutkan
        }
        let side = if self.theatre { 0.0 } else { f64::from(self.side()).min(w - 200.0).max(0.0) };
        if self.pair.is_some_and(|p| self.tab(p.left).is_none() || self.tab(p.right).is_none()) {
            self.pair = None;
        }
        let panes = self.panes(side, w);
        let shell = self.shell.clone();
        // Webview tidak pernah saling menutupi: bilah sisi melebar hanya saat ia menampilkan pesan galat.
        let shell_at = if self.theatre && !panes.is_empty() { None } else { Some((0.0, 0.0, if panes.is_empty() { w } else { side }, h)) };
        self.place(&shell, shell_at);
        for (v, x, width) in &panes {
            self.place(v, Some((*x, 0.0, *width, h)));
        }
        if let Some((v, x, width)) = panes.iter().find(|p| p.0.label().ends_with("-tab-baru")) {
            let around = (*x, w - x - width);
            if around != self.around {
                self.around = around;
                web::send(v, "sekitar", &around);
            }
        }
        let rest: Vec<Webview> = self.tabs.iter().filter_map(|t| t.web.clone()).chain(self.inner.values().cloned()).collect();
        for v in rest.iter().filter(|v| panes.iter().all(|p| p.0.label() != v.label())) {
            self.place(v, None);
        }
    }

    pub fn around(&self) -> (f64, f64) {
        self.around
    }

    pub fn focus_page(&self) {
        let target = if self.current().is_some_and(|t| t.problem.is_some()) { Some(&self.shell) } else { self.view() };
        if let Some(v) = target {
            let _ = v.set_focus();
        }
    }

    fn security(&self) -> &'static str {
        match self.current() {
            Some(t) if t.problem.is_some() => "error",
            Some(t) if t.url.starts_with("https:") => if sertifikat::excepted(&t.url) { "unverified" } else { "secure" },
            Some(t) if is_web(&t.url) && !urls::is_local(&host_of(&t.url)) => "insecure",
            _ => "internal",
        }
    }

    fn saved(&self) -> SavedWindow {
        let scale = self.window.scale_factor().unwrap_or(1.0);
        let (width, height) = self.size();
        let bounds = self.window.outer_position().ok().map(|p| Bounds { x: f64::from(p.x) / scale, y: f64::from(p.y) / scale, width, height });
        let tabs: Vec<&Tab> = self.tabs.iter().filter(|t| t.worth_saving()).collect();
        let at = |id: u32| tabs.iter().position(|t| t.id == id);
        SavedWindow {
            maximized: self.window.is_maximized().unwrap_or(false),
            folded: self.folded.clone(),
            bounds,
            active: at(self.active),
            pair: self.pair.and_then(|p| Some((at(p.left)?, at(p.right)?, p.ratio))),
            tabs: tabs.iter().map(|t| t.saved()).collect(),
        }
    }
}

pub struct Inti {
    pub app: AppHandle,
    pub db: Db,
    pub settings: Store,
    pub session: Session,
    pub windows: Vec<Win>,
    pub update: UpdateState,
    /// Unduhan dari jendela privat; id negatif, tidak pernah ditulis ke disk.
    pub private_downloads: Vec<Download>,
    #[cfg(not(windows))]
    pub private_permissions: Vec<native::Permission>,
    #[cfg(not(windows))]
    pub questions: Vec<crate::tanya::Question>,
    /// Notifikasi situs yang terakhir ditampilkan.
    #[cfg(not(windows))]
    pub notices: Vec<crate::notifikasi::Sent>,
    /// Unduhan yang berjalan dan tab asalnya, supaya tab itu tidak ditidurkan.
    pub fetching: Vec<(String, u32)>,
    /// Webview dari tab yang sudah ditutup tetapi unduhannya belum selesai, dengan nomor tabnya.
    pub limbo: Vec<(u32, Webview)>,
    /// Dijalankan setelah keadaan dilepas, untuk hal yang menunggu pengguna seperti menu.
    pub after: Vec<Box<dyn FnOnce()>>,
    next: u32,
    ticks: u32,
}

impl Inti {
    pub fn new(app: AppHandle, db: Db, settings: Store, session: Session) -> Self {
        Self {
            app, db, settings, session, windows: vec![], update: UpdateState::Idle { checked_at: None }, private_downloads: vec![],
            #[cfg(not(windows))]
            private_permissions: vec![],
            #[cfg(not(windows))]
            questions: vec![],
            #[cfg(not(windows))]
            notices: vec![],
            fetching: vec![], limbo: vec![], after: vec![], next: 1, ticks: 0,
        }
    }

    pub fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    pub fn win(&self, id: u32) -> Option<&Win> {
        self.windows.iter().find(|w| w.id == id)
    }
    pub fn win_mut(&mut self, id: u32) -> Option<&mut Win> {
        self.windows.iter_mut().find(|w| w.id == id)
    }
    pub fn tab_mut(&mut self, win: u32, tab: u32) -> Option<&mut Tab> {
        let win = self.home(win, tab);
        self.win_mut(win)?.tab_mut(tab)
    }
    /// Jendela yang terakhir dipakai ada di urutan terakhir.
    pub fn last_window(&self) -> Option<u32> {
        self.windows.last().map(|w| w.id)
    }

    // Tampilan

    pub fn dark(&self, secret: bool) -> bool {
        secret
            || match self.settings.value.theme.as_str() {
                "dark" => true,
                "light" => false,
                _ => self.windows.first().is_some_and(|w| w.window.theme().is_ok_and(|t| t == Theme::Dark)),
            }
    }

    pub fn state(&self, win: u32) -> Option<Value> {
        let w = self.win(win)?;
        let t = w.current();
        let url = t.map_or("", |t| t.url.as_str());
        Some(json!({
            "tabs": w.tabs.iter().map(Tab::state).collect::<Vec<_>>(),
            "active": w.active,
            "canBack": t.is_some_and(|t| t.info.can_back || t.behind.is_some() || !t.prior.is_empty()),
            "canForward": t.is_some_and(|t| t.info.can_forward || !t.later.is_empty()),
            "security": w.security(),
            "bookmarked": is_web(url) && self.db.bookmark_for(url).is_ok_and(|b| b.is_some()),
            "zoom": t.map_or(100, |t| (t.zoom * 100.0).round() as i64),
            "private": w.secret,
            "platform": std::env::consts::OS,
            "canMute": native::CAN_MUTE,
            "folded": w.folded,
            "fullscreen": w.window.is_fullscreen().unwrap_or(false),
            "settings": self.settings.value,
            "bookmarks": self.db.bookmarks().unwrap_or_default(),
            "downloads": self.downloads(w.secret).iter().filter(|d| d.state == "progress").count(),
            "update": self.update,
            "width": w.size().0,
            "side": w.side(),
            "pair": w.pair.map(|p| json!({ "left": p.left, "right": p.right, "ratio": p.ratio })),
            "profile": crate::profil::name(),
            "blockable": is_web(url),
        }))
    }

    pub fn push(&mut self, win: u32) {
        if let Some(w) = self.win_mut(win)
            && !std::mem::replace(&mut w.pushing, true)
        {
            post(move |l| l.flush(win));
        }
    }

    pub fn push_all(&mut self) {
        for id in self.windows.iter().map(|w| w.id).collect::<Vec<_>>() {
            self.push(id);
        }
    }

    fn flush(&mut self, win: u32) {
        let (side, compact) = (self.settings.value.side_width, self.settings.value.compact);
        let Some(w) = self.win_mut(win) else { return };
        w.pushing = false;
        (w.side_width, w.compact) = (side, compact);
        w.layout();
        let app = crate::profil::title();
        let title = w.current().map_or(app.clone(), |t| format!("{} - {app}", t.shown_title()));
        let _ = w.window.set_title(&title);
        let (secret, on_start) = (w.secret, w.on_start() && !w.secret);
        if !secret {
            self.session.dirty = true;
        }
        let dark = self.dark(secret);
        self.tint(win);
        let state = self.state(win);
        #[cfg(not(windows))]
        self.show_question(win);
        if let Some(w) = self.win(win) {
            w.send("state", &state);
            native::paint_title_bar(&w.window, if on_start { [0x1f, 0x2f, 0x35] } else if dark { [0x17, 0x20, 0x24] } else { [0xe6, 0xec, 0xee] }, on_start || dark);
        }
    }

    /// Beri tahu halaman internal bahwa data atau pengaturannya berubah.
    pub fn refresh_pages(&self) {
        for v in self.windows.iter().flat_map(|w| w.inner.values()) {
            web::send(v, "refresh", &());
        }
    }

    pub fn everywhere(&mut self) {
        self.push_all();
        self.refresh_pages();
    }

    pub fn update_settings(&mut self, patch: &Value) {
        let before = self.settings.value.clone();
        self.settings.update(patch);
        if before.options() != self.settings.value.options() {
            native::configure(&self.app, &self.settings.value.options());
        }
        self.spread_settings();
        if before.keys != self.settings.value.keys {
            crate::menu::refresh(&self.app);
        }
        if before.theme != self.settings.value.theme {
            self.apply_theme();
        }
        self.everywhere();
    }

    /// Teruskan pengaturan yang dibaca dari luar keadaan utama.
    pub fn spread_settings(&self) {
        let s = &self.settings.value;
        downloads::set_dir(&s.download_dir);
        alat::set_https_only(s.https_only);
        keys::set(&s.keys);
    }

    /// Kabar singkat di bilah sisi. `open` adalah halaman yang dibuka saat kabarnya diklik.
    pub fn toast(&self, win: u32, icon: &str, text: &str, open: Option<&str>) {
        if let Some(w) = self.win(win) {
            w.send("kabar", &json!({ "icon": icon, "text": text, "open": open }));
        }
    }

    /// Pasang pengaturan mesin web di semua webview yang sudah ada.
    pub fn reapply(&mut self) {
        for w in &self.windows {
            for v in w.tabs.iter().filter_map(|t| t.web.as_ref()) {
                native::apply(v);
            }
            native::apply(&w.shell);
        }
    }

    pub fn apply_theme(&self) {
        self.app.set_theme(match self.settings.value.theme.as_str() {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        });
    }

    // Jendela

    pub fn open_window(&mut self, secret: bool, restore: Option<SavedWindow>, first: &[String]) -> Option<u32> {
        self.session.frozen = false;
        let id = self.id();
        let cascade = self.windows.last().and_then(|w| w.saved().bounds);
        let restore = restore.unwrap_or_default();
        let window = match web::window(&self.app, id, secret, visible(&self.app, restore.bounds), cascade, restore.maximized) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("jendela gagal dibuat: {e}");
                return None;
            }
        };
        let shell = web::shell(&window, id, self.background(secret)).inspect_err(|e| eprintln!("bilah sisi gagal dibuat: {e}")).ok()?;
        native::attach(&shell, id, None);
        native::watch_window(&window, id);
        window.on_window_event(move |e| {
            let e = e.clone();
            match e {
                // Ukuran diterapkan saat itu juga supaya halaman tidak tertinggal saat jendela ditarik.
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => run(Box::new(move |l| {
                    if let Some(w) = l.win_mut(id) {
                        w.layout();
                    }
                    l.push(id);
                })),
                WindowEvent::Focused(yes) => post(move |l| l.focused(id, yes)),
                WindowEvent::ThemeChanged(_) => post(Inti::push_all),
                WindowEvent::CloseRequested { api, .. } => {
                    let hold = Arc::new(AtomicBool::new(false));
                    let answer = hold.clone();
                    run(Box::new(move |l| answer.store(l.closing(id), Ordering::Relaxed)));
                    if hold.load(Ordering::Relaxed) {
                        api.prevent_close();
                    }
                }
                WindowEvent::Destroyed => post(move |l| l.closed(id)),
                _ => {}
            }
        });
        self.windows.push(Win {
            id, window, shell, secret, tabs: vec![], active: 0, closed: vec![], inner: HashMap::new(), left: HashMap::new(), folded: restore.folded.clone(), focused: true, theatre: false,
            external: None, #[cfg(not(windows))] asked: None, placed: HashMap::new(), pushing: false, side_width: self.settings.value.side_width,
            compact: self.settings.value.compact, peek: false, pair: None, around: (0.0, 0.0), tinted: None, sure: false,
        });
        self.tint(id);
        for s in &restore.tabs {
            let tab = self.asleep(s);
            self.win_mut(id)?.tabs.push(tab);
        }
        let w = self.win_mut(id)?;
        w.pair = restore.pair.and_then(|(l, r, ratio)| Some(Pair { left: w.tabs.get(l)?.id, right: w.tabs.get(r).filter(|_| l != r)?.id, ratio: ratio.clamp(0.2, 0.8) }));
        for url in first {
            self.open(id, url, false, None);
        }
        if first.is_empty() {
            match restore.active.and_then(|i| self.win(id)?.tabs.get(i).map(|t| t.id)) {
                Some(t) => self.activate(id, t),
                None => drop(self.open(id, NEW_TAB, false, None)),
            }
        }
        let w = self.win_mut(id)?;
        w.layout();
        let _ = w.window.show();
        let _ = w.window.set_focus();
        Some(id)
    }

    fn tint(&mut self, win: u32) {
        let Some(secret) = self.win(win).map(|w| w.secret) else { return };
        let (dark, color) = (self.dark(secret), self.background(secret));
        if let Some(w) = self.win_mut(win).filter(|w| w.tinted != Some(dark)) {
            w.tinted = Some(dark);
            let _ = w.window.set_background_color(Some(color));
        }
    }

    pub fn background(&self, secret: bool) -> Color {
        if self.dark(secret) { Color(0x17, 0x20, 0x24, 255) } else { Color(0xe6, 0xec, 0xee, 255) }
    }

    fn focused(&mut self, id: u32, yes: bool) {
        let Some(i) = self.windows.iter().position(|w| w.id == id) else { return };
        self.windows[i].focused = yes;
        self.windows[i].send("fokus", &yes);
        if yes {
            let w = self.windows.remove(i);
            self.windows.push(w);
        }
    }

    fn running(&self) -> Vec<Download> {
        self.downloads(true).into_iter().filter(|d| d.state == "progress").collect()
    }

    /// Unduhan yang berhenti bila jendela ini ditutup. Selain itu unduhan tidak bergantung pada jendelanya.
    fn ended_by(&self, id: u32) -> Vec<Download> {
        let Some(secret) = self.win(id).map(|w| w.secret) else { return vec![] };
        let last = !self.windows.iter().any(|w| w.id != id);
        let last_secret = secret && !self.windows.iter().any(|w| w.id != id && w.secret);
        // Di Mac Lavora tetap berjalan tanpa jendela.
        let ends = |d: &Download| if d.id < 0 { last_secret } else { last && !cfg!(target_os = "macos") };
        self.running().into_iter().filter(ends).collect()
    }

    /// Balasannya `true` bila jendela harus tetap terbuka sampai pengguna menjawab.
    fn closing(&mut self, id: u32) -> bool {
        let Some(w) = self.win(id) else { return false };
        let ended = self.ended_by(id);
        let text = at_stake(w.tabs.iter().any(|t| terminal::busy(&t.url)), &ended);
        if !w.sure && !text.is_empty() {
            self.confirm(id, "Tutup jendela ini?", &text, "Tutup", move |l| {
                if let Some(w) = l.win_mut(id) {
                    w.sure = true;
                    let _ = w.window.close();
                }
            });
            return true;
        }
        stop(&ended);
        self.hand_over(id);
        let normal = self.windows.iter().filter(|w| !w.secret).count();
        if normal == 1 && self.win(id).is_some_and(|w| !w.secret) {
            self.save_session();
            self.session.frozen = true;
        }
        false
    }

    fn closed(&mut self, id: u32) {
        for t in self.win(id).iter().flat_map(|w| &w.tabs) {
            terminal::close(&t.url);
        }
        self.windows.retain(|w| w.id != id);
        if !self.windows.iter().any(|w| w.secret) {
            self.private_downloads.clear();
            #[cfg(not(windows))]
            self.private_permissions.clear();
            native::forget_private();
        }
        #[cfg(not(windows))]
        self.prune_questions();
    }

    pub fn save_session(&mut self) {
        if !self.session.frozen {
            let list = self.windows.iter().filter(|w| !w.secret).map(Win::saved).collect();
            self.session.save(list);
        }
    }

    /// Simpan selagi semua jendela masih ada; setelah ini penutupannya tidak mengubah sesi.
    pub fn quitting(&mut self) {
        if !self.windows.is_empty() {
            self.save_session();
        }
        self.session.frozen = true;
        stop(&self.running());
    }

    /// Jalankan `then`, yang menutup Lavora, setelah pengguna setuju menghentikan yang masih berjalan.
    /// Balasannya `true` bila tidak ada yang perlu ditanyakan.
    pub fn leave(&mut self, title: &str, yes: &str, then: impl FnOnce(&mut Inti) + Send + 'static) -> bool {
        let text = at_stake(terminal::any_busy(), &self.running());
        if text.is_empty() {
            then(self);
            return true;
        }
        self.confirm(self.last_window().unwrap_or(0), title, &text, yes, then);
        false
    }

    pub fn quit(&mut self) -> bool {
        self.leave("Keluar dari Lavora?", "Keluar", |l| l.app.exit(0))
    }

    /// Alamat dari aplikasi lain atau dari baris perintah.
    pub fn open_outside(&mut self, urls: &[String]) {
        let Some(w) = self.windows.iter().rev().find(|w| !w.secret) else {
            self.open_window(false, None, urls);
            return;
        };
        let id = w.id;
        // Tab baru yang tampil sendirian belum dipakai. Alamatnya dibuka di situ, supaya tidak ada tab kosong yang tertinggal.
        let blank = w.on_start() && w.tabs.iter().filter(|t| !t.pinned).map(|t| t.id).eq([w.active]);
        for (i, u) in urls.iter().enumerate() {
            if blank && i == 0 {
                self.go(id, u, false);
            } else {
                self.open(id, u, false, None);
            }
        }
        if let Some(w) = self.win(id) {
            let _ = w.window.unminimize();
            let _ = w.window.set_focus();
        }
    }

    // Tab

    fn asleep(&mut self, s: &SavedTab) -> Tab {
        Tab { title: s.title.clone(), icon: s.icon.clone(), pinned: s.pinned, group: s.group.clone(), ..Tab::new(self.id(), &s.url) }
    }

    pub fn open(&mut self, win: u32, url: &str, background: bool, after: Option<u32>) -> Option<u32> {
        if !is_web(url) && internal_page(url).is_none() && url != "about:blank" {
            return None;
        }
        let icon = if background { icons::cached(&self.db, &host_of(url)) } else { None };
        let tab = Tab { opener: after, icon, ..Tab::new(self.id(), url) };
        let id = tab.id;
        self.win_mut(win)?.insert(tab, after);
        if background {
            if !self.full() {
                self.wake(win, id);
            }
        } else {
            self.activate(win, id);
        }
        self.push(win);
        Some(id)
    }

    /// Siapkan webview untuk tab yang belum punya.
    pub fn wake(&mut self, win: u32, id: u32) {
        let secret = self.win(win).is_some_and(|w| w.secret);
        let color = self.background(secret);
        #[cfg(windows)]
        let mut scripts = vec![];
        #[cfg(not(windows))]
        let mut scripts = self.notice_scripts(secret);
        let saved_zoom = self.win(win).and_then(|w| w.tab(id)).map(|t| self.db.zoom(&host_of(&t.url)));
        let spelling = self.settings.value.spellcheck;
        let shell = self.settings.value.terminal_shell.clone();
        let Some(w) = self.win_mut(win) else { return };
        let Some(i) = w.tabs.iter().position(|t| t.id == id) else { return };
        if w.tabs[i].page() == Some("terminal") && !terminal::alive(&w.tabs[i].url) {
            let (own, folder) = terminal::wanted(&w.tabs[i].url);
            (w.tabs[i].url, w.tabs[i].title) = terminal::reserve(if own.is_empty() { &shell } else { &own }, folder);
        }
        if let Some(page) = w.tabs[i].page() {
            let url = w.tabs[i].url.clone();
            if let Some(v) = w.inner.get(page) {
                if page == "terminal" {
                    web::send(v, "lompat", &());
                } else if page != "tab-baru" && url.contains('#') {
                    web::send(v, "lompat", &url.split('#').nth(1));
                }
            } else {
                match web::inner(&w.window, win, page, &url, color, w.secret) {
                    Ok(v) => {
                        native::attach(&v, win, None);
                        w.inner.insert(page, v);
                    }
                    Err(e) => eprintln!("halaman {page} gagal dibuat: {e}"),
                }
            }
        } else if w.tabs[i].web.is_none() {
            let host = host_of(&w.tabs[i].url);
            if !w.secret || w.tabs[i].zoom == 1.0 {
                w.tabs[i].zoom = saved_zoom.unwrap_or(1.0);
            }
            if let Some(better) = alat::upgrade(&w.tabs[i].url) {
                (w.tabs[i].url, w.tabs[i].assumed_https, w.tabs[i].upgraded) = (better, true, host);
            }
            let rest = w.tabs[i].rest.take().and_then(|r| r.script());
            #[cfg(feature = "uji")]
            eprintln!("bangun tab {id}: {}", if rest.is_some() { "dengan keadaan lama" } else { "dari awal" });
            scripts.extend(rest);
            match web::site(&w.window, win, &w.tabs[i], w.secret, scripts, spelling) {
                Ok(v) => {
                    native::attach(&v, win, Some(id));
                    let t = &mut w.tabs[i];
                    t.loading = true;
                    t.waiting = Some(Shown::default());
                    t.web = Some(v);
                }
                Err(e) => eprintln!("tab gagal dibuat: {e}"),
            }
        }
    }

    pub fn open_saved(&mut self, win: u32, s: &SavedTab, activate: bool) -> Option<u32> {
        let tab = self.asleep(s);
        let id = tab.id;
        let w = self.win_mut(win)?;
        let at = if tab.pinned { w.tabs.iter().filter(|t| t.pinned).count() } else { w.tabs.len() };
        w.tabs.insert(at, tab);
        if activate {
            self.activate(win, id);
        }
        self.push(win);
        Some(id)
    }

    pub fn activate(&mut self, win: u32, id: u32) {
        let Some(w) = self.win_mut(win) else { return };
        if w.tab(id).is_none() {
            return;
        }
        let before = std::mem::replace(&mut w.active, id);
        let partner = w.partner().map(|t| t.id);
        for t in [Some(before), Some(id), partner, w.pair.and_then(|p| p.other(before))].into_iter().flatten() {
            if let Some(t) = w.tab_mut(t) {
                t.seen = Instant::now();
                (t.suspended, t.retry) = (false, None);
            }
        }
        w.theatre = false;
        self.wake(win, id);
        if let Some(p) = partner {
            self.wake(win, p);
        }
        let Some(w) = self.win_mut(win) else { return };
        w.layout();
        if w.on_start()
            && let Some(v) = w.view()
        {
            web::send(v, "tampil", &());
        }
        w.focus_page();
        self.push(win);
    }

    pub fn activate_anywhere(&mut self, tab: u32) {
        if let Some(w) = self.windows.iter().find(|w| w.tab(tab).is_some()) {
            let id = w.id;
            let _ = w.window.unminimize();
            let _ = w.window.set_focus();
            self.activate(id, tab);
        }
    }

    pub fn step(&mut self, win: u32, by: isize) {
        let Some(w) = self.win(win) else { return };
        let at = w.tabs.iter().position(|t| t.id == w.active).unwrap_or(0) as isize;
        let id = w.tabs[(at + by).rem_euclid(w.tabs.len() as isize) as usize].id;
        self.activate(win, id);
    }

    /// `then` dijalankan hanya bila pengguna setuju.
    fn confirm(&self, win: u32, title: &str, text: &str, yes: &str, then: impl FnOnce(&mut Inti) + Send + 'static) {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let done: Box<dyn FnOnce(bool) + Send> = Box::new(|ok| {
            if ok {
                post(then);
            }
        });
        #[cfg(feature = "uji")]
        let Some(done) = crate::uji::question(title, text, done) else { return };
        let mut ask = self.app.dialog().message(text).title(title).kind(MessageDialogKind::Warning);
        // Di Mac Lavora bisa berjalan tanpa jendela.
        if let Some(w) = self.win(win) {
            ask = ask.parent(&w.window);
        }
        ask.buttons(MessageDialogButtons::OkCancelCustom(yes.into(), "Batal".into())).show(done);
    }

    pub fn close(&mut self, win: u32, id: u32) {
        let Some(w) = self.win(win) else { return };
        let Some(t) = w.tab(id) else { return };
        let busy = terminal::busy(&t.url);
        // Tab terakhir membawa jendelanya, jadi pertanyaannya harus muncul selagi tabnya masih ada.
        let text = at_stake(busy, &if w.tabs.len() == 1 { self.ended_by(win) } else { vec![] });
        if text.is_empty() {
            return self.close_now(win, id);
        }
        self.confirm(win, if busy { "Tutup terminal ini?" } else { "Tutup jendela ini?" }, &text, "Tutup", move |l| {
            let win = l.home(win, id);
            if let Some(w) = l.win_mut(win).filter(|w| w.tabs.len() == 1) {
                w.sure = true;
            }
            l.close_now(win, id);
        });
    }

    pub fn close_now(&mut self, win: u32, id: u32) {
        let new_id = self.id();
        let Some(w) = self.win_mut(win) else { return };
        let Some(t) = w.tab(id) else { return };
        let saved = (!w.secret && t.worth_saving()).then(|| t.saved());
        terminal::close(&t.url);
        self.unload(win, id);
        let Some(w) = self.win_mut(win) else { return };
        if let Some(saved) = saved {
            w.closed.insert(0, ClosedTab { id: new_id, at: db::now(), saved });
            w.closed.truncate(30);
        }
        self.take_out(win, id);
    }

    /// Keluarkan tab dari daftarnya dan pilih tab berikutnya. Jendela yang menjadi kosong ditutup.
    pub fn take_out(&mut self, win: u32, id: u32) -> Option<Tab> {
        let w = self.win_mut(win)?;
        let i = w.tabs.iter().position(|t| t.id == id)?;
        let t = w.tabs.remove(i);
        let partner = w.pair.and_then(|p| p.other(id));
        if partner.is_some() {
            w.pair = None;
        }
        if w.tabs.is_empty() {
            let _ = w.window.close();
            return Some(t);
        }
        if w.active == id {
            // Kembali ke tab pembuka, kecuali tetangganya dibuka dari halaman yang sama.
            let beside = &w.tabs[i.min(w.tabs.len() - 1)];
            let opener = t.opener.filter(|o| beside.opener != t.opener && w.tab(*o).is_some());
            let next = partner.or(opener).unwrap_or(beside.id);
            self.activate(win, next);
        } else if partner.is_some() {
            w.layout();
        }
        self.push(win);
        Some(t)
    }

    pub fn close_others(&mut self, win: u32, id: u32, only_below: bool) {
        let Some(w) = self.win(win) else { return };
        let from = w.tabs.iter().position(|t| t.id == id).unwrap_or(0);
        let gone: Vec<u32> = w.tabs.iter().enumerate().filter(|(i, t)| t.id != id && !t.pinned && (!only_below || *i > from)).map(|(_, t)| t.id).collect();
        for t in gone {
            self.close(win, t);
        }
    }

    pub fn reopen(&mut self, win: u32, closed: Option<u32>) {
        let Some(w) = self.win_mut(win) else { return };
        let Some(i) = closed.map_or((!w.closed.is_empty()).then_some(0), |c| w.closed.iter().position(|x| x.id == c)) else { return };
        let c = w.closed.remove(i);
        self.open_saved(win, &c.saved, true);
    }

    pub fn duplicate(&mut self, win: u32, id: u32) {
        let Some(s) = self.win(win).and_then(|w| w.tab(id)).map(Tab::saved) else { return };
        let copy = Tab { opener: Some(id), ..self.asleep(&SavedTab { pinned: false, ..s }) };
        let new = copy.id;
        if let Some(w) = self.win_mut(win) {
            w.insert(copy, Some(id));
        }
        self.activate(win, new);
    }

    pub fn set_pinned(&mut self, win: u32, id: u32, pinned: bool) {
        let Some(w) = self.win_mut(win) else { return };
        if let Some(t) = w.tab_mut(id) {
            t.pinned = pinned;
        }
        w.regroup();
        self.push(win);
    }

    /// `group` kosong berarti keluar dari kelompok; `None` berarti tetap.
    pub fn move_tab(&mut self, win: u32, id: u32, to: usize, group: Option<&str>) {
        let Some(w) = self.win_mut(win) else { return };
        let Some(i) = w.tabs.iter().position(|t| t.id == id) else { return };
        let mut t = w.tabs.remove(i);
        if let Some(g) = group {
            t.group = g.into();
        }
        let pins = w.tabs.iter().filter(|t| t.pinned).count();
        let at = if t.pinned { to.min(pins) } else { to.clamp(pins, w.tabs.len()) };
        w.tabs.insert(at, t);
        w.regroup();
        self.push(win);
    }

    // Kelompok

    pub fn set_group(&mut self, win: u32, id: u32, name: &str) {
        let name: String = name.trim().chars().take(40).collect();
        let Some(w) = self.win_mut(win) else { return };
        if let Some(t) = w.tab_mut(id) {
            t.pinned = false;
            t.group = name;
        }
        w.regroup();
        self.push(win);
    }

    /// Ganti nama kelompok; nama kosong membubarkannya.
    pub fn rename_group(&mut self, win: u32, from: &str, to: &str) {
        let to: String = to.trim().chars().take(40).collect();
        let Some(w) = self.win_mut(win) else { return };
        for t in w.tabs.iter_mut().filter(|t| t.group == from) {
            t.group.clone_from(&to);
        }
        for g in w.folded.iter_mut().filter(|g| *g == from) {
            g.clone_from(&to);
        }
        w.regroup();
        self.push(win);
    }

    pub fn fold(&mut self, win: u32, name: &str) {
        let Some(w) = self.win_mut(win) else { return };
        match w.folded.iter().position(|g| g == name) {
            Some(i) => drop(w.folded.remove(i)),
            None => w.folded.push(name.into()),
        }
        self.push(win);
    }

    /// Satukan tab lepas yang situsnya sama; situs yang tabnya cuma satu dibiarkan.
    pub fn group_by_site(&mut self, win: u32) {
        let Some(w) = self.win_mut(win) else { return };
        let name = |t: &Tab| (!t.pinned && is_web(&t.url)).then(|| urls::brand(&host_of(&t.url)));
        let all: Vec<Option<String>> = w.tabs.iter().map(name).collect();
        for (t, n) in w.tabs.iter_mut().zip(&all) {
            if let Some(n) = n
                && t.group.is_empty()
                && all.iter().flatten().filter(|x| *x == n).count() > 1
            {
                t.group.clone_from(n);
            }
        }
        w.regroup();
        self.push(win);
    }

    pub fn close_group(&mut self, win: u32, name: &str) {
        let ids: Vec<u32> = self.win(win).map(|w| w.tabs.iter().filter(|t| t.group == name).map(|t| t.id).collect()).unwrap_or_default();
        for id in ids {
            self.close(win, id);
        }
    }

    // Navigasi

    pub fn navigate(&mut self, win: u32, text: &str) {
        let p = urls::parse_input(text, &self.settings.value.engine, &self.settings.value.engines);
        self.go(win, &p.url, p.assumed_https);
    }

    /// Buka alamat di tab aktif.
    pub fn go(&mut self, win: u32, url: &str, assumed_https: bool) {
        if internal_page(url).is_some() {
            return self.open_page(win, url);
        }
        if !is_web(url) {
            return;
        }
        let better = alat::upgrade(url);
        let host = host_of(url);
        let (url, assumed_https) = better.as_deref().map_or((url, assumed_https), |u| (u, true));
        let Some(w) = self.win_mut(win) else { return };
        let id = w.active;
        let Some(t) = w.tab_mut(id) else { return };
        t.upgraded = if better.is_some() { host } else { String::new() };
        t.assumed_https = assumed_https;
        t.ask_for(url);
        if let (Some(v), Ok(u)) = (&t.web, url.parse()) {
            let _ = v.navigate(u);
        }
        self.activate(win, id);
    }

    /// Buka halaman internal; pakai tab yang sudah menampilkannya bila ada.
    pub fn open_page(&mut self, win: u32, url: &str) {
        let Some(page) = internal_page(url) else { return };
        let Some(w) = self.win_mut(win) else { return };
        if page == "terminal" {
            // Tiap terminal punya tab sendiri: kembali ke yang terakhir dipakai, atau buka yang baru.
            let last = w.tabs.iter().filter(|t| t.page() == Some(page)).max_by_key(|t| t.seen).map(|t| t.id);
            return match last.filter(|_| w.current().is_some_and(|t| t.page() != Some(page))) {
                Some(id) => self.activate(win, id),
                None => self.open_terminal(win, "", None),
            };
        }
        if page != "tab-baru"
            && let Some(t) = w.tabs.iter_mut().find(|t| t.page() == Some(page))
        {
            t.url = url.into();
            let id = t.id;
            return self.activate(win, id);
        }
        let id = w.active;
        if w.on_start()
            && let Some(t) = w.tab_mut(id)
        {
            t.url = url.into();
            return self.activate(win, id);
        }
        self.open(win, url, false, Some(id));
    }

    /// Penanda dari bilah sisi: pindah ke tab yang sudah membukanya, atau buka yang baru.
    pub fn open_bookmark(&mut self, win: u32, url: &str, background: bool) {
        let Some(w) = self.win(win) else { return };
        if background {
            self.open(win, url, true, None);
        } else if let Some(t) = w.tabs.iter().find(|t| t.url == url).map(|t| t.id) {
            self.activate(win, t);
        } else if w.on_start() {
            self.go(win, url, false);
        } else {
            self.open(win, url, false, None);
        }
    }

    pub fn reload(&mut self, win: u32) {
        let Some(w) = self.win_mut(win) else { return };
        let id = w.active;
        let Some(t) = w.tab_mut(id) else { return };
        let Some(v) = &t.web else { return };
        if t.problem.is_some() {
            if let Ok(u) = t.url.parse() {
                let _ = v.navigate(u);
            }
            t.ask_for(&t.url.clone());
        } else {
            let _ = v.reload();
            t.turn += 1;
            t.loading = true;
        }
        w.layout();
        self.push(win);
    }

    /// Pengguna memastikan bahwa perangkat dengan sertifikat buatan sendiri ini miliknya.
    pub fn trust(&mut self, win: u32) {
        let Some(t) = self.win(win).and_then(Win::current) else { return };
        let (Some(v), Some(p)) = (&t.web, t.problem.as_ref().filter(|p| p.can_trust())) else { return };
        if let Some(proof) = sertifikat::allow(&p.url) {
            native::trust(v, &p.url, proof);
        }
        self.reload(win);
    }

    pub fn stop(&mut self, win: u32) {
        let Some(w) = self.win_mut(win) else { return };
        let id = w.active;
        if let Some(t) = w.tab_mut(id)
            && let Some(v) = &t.web
        {
            native::stop(v);
            t.turn += 1;
            t.give_up();
            w.layout();
            self.push(win);
        }
    }

    pub fn history_step(&mut self, win: u32, back: bool) {
        if let Some(w) = self.win_mut(win) {
            let id = w.active;
            if let Some(t) = w.tab_mut(id)
                && let Some(v) = &t.web
            {
                t.problem = None;
                t.turn += 1;
                if let Some(s) = t.behind.take().filter(|_| back) {
                    t.show(s);
                    w.layout();
                } else if if back { t.info.can_back } else { t.info.can_forward } {
                    native::go(v, back);
                } else {
                    native::trail(v, Box::new(move |trail| post(move |l| l.step_over(win, id, back, trail))));
                }
            }
        }
        self.push(win);
    }

    /// Geseran dua jari di papan sentuh, menurut skrip di halamannya.
    pub fn swiped(&mut self, win: u32, id: u32, back: bool) {
        let win = self.home(win, id);
        let Some(v) = self.tab_mut(win, id).and_then(|t| t.web.as_ref()) else { return };
        let Some(i) = native::info(v) else { return };
        if !if back { i.can_back } else { i.can_forward } {
            native::trail(v, Box::new(move |trail| post(move |l| l.step_over(win, id, back, trail))));
        } else if cfg!(windows) {
            // Di Mac riwayat webview-nya sendiri sudah ditangani WebKit, lengkap dengan geserannya.
            native::go(v, back);
        }
    }

    pub fn zoom(&mut self, win: u32, direction: i64) {
        const STEPS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];
        let Some(w) = self.win_mut(win) else { return };
        let id = w.active;
        let Some(t) = w.tab_mut(id) else { return };
        if t.page() == Some("terminal") {
            use crate::settings::{TERMINAL_MAX, TERMINAL_MIN};
            let now = i64::from(self.settings.value.terminal_size);
            let size = if direction == 0 { 13 } else { (now + direction).clamp(TERMINAL_MIN.into(), TERMINAL_MAX.into()) };
            return self.update_settings(&json!({ "terminalSize": size }));
        }
        let Some(v) = &t.web else { return };
        if direction == 0 {
            native::unpinch(v);
        }
        t.zoom = match direction {
            0 => 1.0,
            d if d > 0 => STEPS.into_iter().find(|z| *z > t.zoom + 0.01).unwrap_or(t.zoom),
            _ => STEPS.into_iter().rev().find(|z| *z < t.zoom - 0.01).unwrap_or(t.zoom),
        };
        let (level, host, secret) = (t.zoom, host_of(&t.url), w.secret);
        // Ukuran berlaku untuk seluruh situs, jadi tab lain dari situs yang sama ikut berubah.
        for w in self.windows.iter_mut().filter(|w| w.secret == secret) {
            for t in w.tabs.iter_mut().filter(|t| t.id == id || (!host.is_empty() && host_of(&t.url) == host)) {
                t.zoom = level;
                let _ = t.web.as_ref().map(|v| v.set_zoom(level));
            }
        }
        if !secret && !host.is_empty() {
            let _ = self.db.save_zoom(&host, level);
        }
        self.push(win);
    }

    pub fn focus_address(&mut self, win: u32) {
        let Some(w) = self.win(win) else { return };
        if w.on_start()
            && let Some(v) = w.view()
        {
            let _ = v.set_focus();
            web::send(v, "fokus", &());
        } else {
            let _ = w.shell.set_focus();
            w.send("alamat", &());
        }
    }

    // Peristiwa dari situs

    /// Dokumen baru mulai tampil.
    pub fn page_started(&mut self, win: u32, id: u32, url: &str) {
        let win = self.home(win, id);
        let secret = self.win(win).is_some_and(|w| w.secret);
        let level = self.db.zoom(&host_of(url));
        #[cfg(not(windows))]
        self.asker_left(id);
        let Some(t) = self.tab_mut(win, id) else { return };
        if t.web.is_none() || !(is_web(url) || url == "about:blank") {
            return;
        }
        if alat::upgrade(url).is_some() {
            return self.secure(win, id, url);
        }
        let Some(t) = self.tab_mut(win, id) else { return };
        t.upgraded.clear();
        if !secret || host_of(&t.url) != host_of(url) {
            t.zoom = level;
        }
        let same_host = host_of(&t.url) == host_of(url) && t.icon.is_some();
        t.problem = None;
        t.turn += 1;
        (t.waiting, t.behind) = (None, None);
        t.capturing = false;
        t.loading = true;
        if t.url != url {
            t.title.clear();
        }
        t.url = url.into();
        let _ = t.web.as_ref().map(|v| v.set_zoom(t.zoom));
        if !same_host {
            t.icon = None;
            t.capturing = false;
        }
        if !same_host && !secret {
            let icon = icons::cached(&self.db, &host_of(url));
            if let Some(t) = self.tab_mut(win, id) {
                t.icon = icon;
            }
        }
        if let Some(w) = self.win_mut(win) {
            w.theatre = false;
        }
        self.record(win, id);
        self.push(win);
    }

    /// Hanya WebView2 yang mengabarkannya; mesin lain dibaca lewat `look`.
    #[cfg(windows)]
    pub fn navigation_started(&mut self, win: u32, id: u32) {
        let win = self.home(win, id);
        if let Some(t) = self.tab_mut(win, id) {
            t.loading = true;
            t.turn += 1;
        }
        self.push(win);
    }

    pub fn page_finished(&mut self, win: u32, id: u32) {
        let win = self.home(win, id);
        let Some(t) = self.tab_mut(win, id) else { return };
        t.loading = false;
        let (web, host) = (t.web.clone(), host_of(&t.url));
        if t.problem.is_none()
            && let Some(v) = web
        {
            icons::find(&v, win, id, host);
        }
        self.push(win);
    }

    pub fn title_changed(&mut self, win: u32, id: u32, title: &str) {
        let win = self.home(win, id);
        // Aplikasi satu halaman mengganti alamat lalu judulnya; judul baru bukan milik alamat lama.
        self.look(win, id);
        let secret = self.win(win).is_none_or(|w| w.secret);
        let Some(t) = self.tab_mut(win, id) else { return };
        if t.web.is_none() || t.problem.is_some() || t.waiting.is_some() {
            return;
        }
        t.title = title.trim().chars().take(300).collect();
        let (url, title) = (t.url.clone(), t.title.clone());
        if !secret && is_web(&url) && !title.is_empty() {
            let _ = self.db.set_title(&url, &title);
        }
        self.push(win);
    }

    fn record(&mut self, win: u32, id: u32) {
        if self.win(win).is_none_or(|w| w.secret) {
            return;
        }
        let Some(t) = self.tab_mut(win, id) else { return };
        if !is_web(&t.url) || t.recorded == t.url {
            return;
        }
        t.recorded = t.url.clone();
        let (url, title) = (t.url.clone(), t.title.clone());
        let _ = self.db.visit(&url, &title, db::now());
    }

    pub fn failed(&mut self, win: u32, id: u32, kind: &'static str, cause: &'static str, detail: String, url: String) {
        let win = self.home(win, id);
        let Some(t) = self.tab_mut(win, id) else { return };
        let can_try_http = kind == "load" && t.assumed_https && url.starts_with("https:");
        t.ask_for(&url);
        // WebView2 punya halaman galat sendiri di riwayatnya; WebKit tetap di halaman yang terakhir terbuka.
        if let Some(s) = t.waiting.take().filter(|s| cfg!(not(windows)) && kind == "load" && !s.url.is_empty() && s.problem.is_none()) {
            t.behind = Some(s);
        }
        t.problem = Some(Problem { kind, cause, detail, url, can_try_http });
        t.loading = false;
        self.push(win);
    }

    /// Navigasi berubah menjadi unduhan, jadi alamatnya tidak akan pernah tampil.
    pub fn became_download(&mut self, win: u32, id: u32) {
        let win = self.home(win, id);
        let Some(t) = self.tab_mut(win, id) else { return };
        t.give_up();
        // Tab yang dibuka hanya untuk mengunduh tidak punya isi.
        if t.recorded.is_empty()
            && self.win(win).is_some_and(|w| w.tabs.len() > 1)
        {
            self.close(win, id);
        }
        self.push(win);
    }

    /// Di Mac WebKit membuka jendela layar penuhnya sendiri.
    #[cfg(not(target_os = "macos"))]
    pub fn theatre(&mut self, win: u32, id: u32, on: bool) {
        let win = self.home(win, id);
        if let Some(w) = self.win_mut(win)
            && w.active == id
        {
            w.theatre = on;
            let _ = w.window.set_fullscreen(on);
            w.layout();
        }
        self.push(win);
    }

    pub fn ask_external(&mut self, win: u32, tab: u32, url: String) {
        let win = self.home(win, tab);
        let id = self.id();
        let Some(w) = self.win_mut(win) else { return };
        // Satu pertanyaan dalam satu waktu, dan hanya dari tab yang sedang dilihat.
        if w.external.is_some() || w.active != tab {
            return;
        }
        let from = w.tab(tab).map(|t| host_of(&t.url)).unwrap_or_default();
        w.send("luar", &json!({ "id": id, "from": from, "url": url }));
        w.external = Some((id, url));
    }

    pub fn answer_external(&mut self, win: u32, id: u32, yes: bool) {
        let Some(w) = self.win_mut(win) else { return };
        if w.external.as_ref().is_some_and(|e| e.0 == id)
            && let Some((_, url)) = w.external.take()
            && yes
        {
            self.open_with_system(url);
        }
    }

    pub fn open_with_system(&self, url: String) {
        use tauri_plugin_opener::OpenerExt;
        let app = self.app.clone();
        std::thread::spawn(move || app.opener().open_url(url, None::<String>));
    }

    /// Baca hal yang tidak dikabarkan mesin web: tombol maju-mundur, alamat aplikasi satu halaman, suara.
    pub fn poll(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        let slow = self.ticks.is_multiple_of(5);
        for i in 0..self.windows.len() {
            let w = &self.windows[i];
            let win = w.id;
            let ids: Vec<u32> = w.tabs.iter().filter(|t| t.web.is_some() && (slow || (w.focused && w.seen(t.id)) || t.waiting.is_some())).map(|t| t.id).collect();
            // Mac tidak mengabarkan halaman mana yang baru diklik.
            #[cfg(target_os = "macos")]
            self.refocus(win);
            for id in ids {
                self.look(win, id);
            }
        }
        if slow {
            self.tidy();
            self.measure_downloads();
            // `|` dan bukan `||`: foldernya selalu dicatat, juga bila sesinya memang akan disimpan.
            if self.session.dirty | terminal::moved() {
                self.save_session();
            }
        }
    }

    pub fn look(&mut self, win: u32, id: u32) {
        let win = self.home(win, id);
        let Some(t) = self.tab_mut(win, id) else { return };
        let Some(now) = t.web.as_ref().and_then(native::info) else { return };
        if t.problem.is_some() {
            return;
        }
        let mut changed = now != t.info;
        t.info = now;
        // Menjelajah ke halaman lain setelah bangun menghapus jalur majunya, seperti di peramban mana pun.
        if t.info.can_back {
            t.later.clear();
        }
        if let Some(loading) = t.info.loading {
            changed |= t.loading != loading;
            t.loading = loading;
        }
        if t.waiting.is_none() && t.info.url != t.url && is_web(&t.info.url) && !t.loading && host_of(&t.info.url) == host_of(&t.url) {
            let moved = t.info.url.split('#').next() != t.url.split('#').next();
            t.url.clone_from(&t.info.url);
            changed = true;
            if moved {
                self.record(win, id);
            }
        }
        if changed {
            self.push(win);
        }
    }

    // Saran

    fn tab_candidates(&self, win: u32, include_active: bool) -> Vec<Candidate> {
        let Some(me) = self.win(win) else { return vec![] };
        self.windows
            .iter()
            .filter(|w| w.secret == me.secret)
            .flat_map(|w| &w.tabs)
            .filter(|t| (include_active || t.id != me.active) && t.page() != Some("tab-baru"))
            .map(|t| Candidate { title: t.shown_title(), url: t.url.clone(), id: Some(t.id), ..Candidate::new(Kind::Tab) })
            .collect()
    }

    fn closed_candidates(&self, win: u32) -> Vec<Candidate> {
        self.win(win).map_or(vec![], |w| {
            w.closed.iter().map(|c| Candidate { title: c.saved.title.clone(), url: c.saved.url.clone(), id: Some(c.id), last: c.at, ..Candidate::new(Kind::Closed) }).collect()
        })
    }

    pub fn suggest(&self, win: u32, query: &str, limit: usize) -> Reply {
        let mut all = self.tab_candidates(win, false);
        all.extend(self.db.candidates(&suggest::tokenize(query)).unwrap_or_default());
        all.extend(self.closed_candidates(win));
        suggest::suggest(all, query, &self.settings.value.engine, &self.settings.value.engines, limit, db::now())
    }

    /// Isi pencarian tab: tab terbuka dulu, lalu yang baru ditutup, penanda, dan riwayat.
    pub fn search_tabs(&self, win: u32, query: &str) -> Vec<Suggestion> {
        let now = db::now();
        let text = query.trim();
        let mut rows = suggest::rank(self.tab_candidates(win, true), text, 60, now);
        let mut others = self.closed_candidates(win);
        if text.is_empty() {
            rows.extend(suggest::rank(others, "", 5, now));
            return rows;
        }
        others.extend(self.db.candidates(&suggest::tokenize(text)).unwrap_or_default());
        others.extend(urls::PAGES[2..].iter().map(|(id, title)| Candidate { title: (*title).into(), url: format!("lavora://{id}/"), ..Candidate::new(Kind::Bookmark) }));
        // Halaman yang tabnya masih terbuka cukup muncul sekali, sebagai tab.
        others.retain(|c| !rows.iter().any(|r| urls::pretty_url(&r.url) == urls::pretty_url(&c.url)));
        rows.extend(suggest::rank(others, text, 8, now));
        rows
    }

    pub fn choose(&mut self, win: u32, s: &Suggestion, background: bool) {
        match (s.kind, s.id) {
            (Kind::Tab, Some(id)) => {
                // Tab baru yang masih kosong tidak perlu ditinggalkan saat pindah ke tab lain.
                let empty = self.win(win).filter(|w| w.on_start() && w.active != id && w.tabs.len() > 1).map(|w| w.active);
                // Di layar yang dibelah, tab yang dipilih mengisi tempat halaman tab baru itu.
                if let (Some(e), Some(w)) = (empty, self.win_mut(win))
                    && w.tab(id).is_some()
                    && let Some(p) = &mut w.pair
                    && p.other(e).is_some_and(|o| o != id)
                {
                    *(if p.left == e { &mut p.left } else { &mut p.right }) = id;
                }
                self.activate_anywhere(id);
                if let Some(t) = empty {
                    self.close(win, t);
                }
            }
            (Kind::Closed, Some(id)) => {
                let empty = self.win(win).filter(|w| w.on_start()).map(|w| w.active);
                self.reopen(win, Some(id));
                if let Some(t) = empty {
                    self.close(win, t);
                }
            }
            _ if background => {
                let after = self.win(win).map(|w| w.active);
                self.open(win, &s.url, true, after);
            }
            _ => {
                let assumed = s.kind == Kind::Url && urls::parse_input(&s.title, "google", &[]).assumed_https;
                self.go(win, &s.url, assumed);
            }
        }
    }

    // Penanda

    pub fn save_bookmark(&mut self, b: &Bookmark) {
        if !is_web(&b.url) {
            return;
        }
        let title = if b.title.trim().is_empty() { b.url.as_str() } else { b.title.trim() };
        let clean = Bookmark { id: b.id, url: b.url.clone(), title: title.into(), folder: b.folder.trim().chars().take(80).collect() };
        let _ = if clean.id > 0 { self.db.update_bookmark(&clean) } else { self.db.add_bookmark(&clean.url, &clean.title, &clean.folder).map(drop) };
        self.everywhere();
    }

    /// Tandai halaman aktif, atau buka penyuntingnya bila sudah ditandai.
    pub fn star(&mut self, win: u32) {
        let Some((url, title)) = self.win(win).and_then(Win::current).filter(|t| is_web(&t.url)).map(|t| (t.url.clone(), t.shown_title())) else { return };
        let existing = self.db.bookmark_for(&url).ok().flatten();
        let is_new = existing.is_none();
        let Some(b) = existing.or_else(|| self.db.add_bookmark(&url, &title, "").ok()) else { return };
        self.edit_bookmark(win, &b, is_new);
        self.everywhere();
    }

    pub fn edit_bookmark(&self, win: u32, b: &Bookmark, is_new: bool) {
        if let Some(w) = self.win(win) {
            let _ = w.shell.set_focus();
            w.send("sunting", &json!({ "bookmark": b, "isNew": is_new }));
        }
    }
}

impl Win {
    fn insert(&mut self, t: Tab, after: Option<u32>) {
        let Some(mut i) = after.and_then(|a| self.tabs.iter().position(|x| x.id == a)).map(|i| i + 1) else {
            return self.tabs.push(t);
        };
        // Tab dari halaman yang sama berurutan, bukan terbalik.
        while self.tabs.get(i).is_some_and(|x| x.opener == after || x.pinned) {
            i += 1;
        }
        let group = after.and_then(|a| self.tab(a)).map(|x| x.group.clone()).unwrap_or_default();
        self.tabs.insert(i, Tab { group, ..t });
        self.regroup();
    }

    /// Yang tersemat di depan, lalu anggota sebuah kelompok selalu berurutan mulai dari anggota pertamanya.
    pub fn regroup(&mut self) {
        let mut order: Vec<String> = vec![];
        for t in &mut self.tabs {
            if t.pinned {
                t.group.clear();
            } else if !t.group.is_empty() && !order.contains(&t.group) {
                order.push(t.group.clone());
            }
        }
        let mut rest = std::mem::take(&mut self.tabs);
        rest.sort_by_key(|t| !t.pinned);
        while !rest.is_empty() {
            let t = rest.remove(0);
            let group = t.group.clone();
            self.tabs.push(t);
            if !group.is_empty() {
                let (same, other): (Vec<Tab>, Vec<Tab>) = rest.into_iter().partition(|t| t.group == group);
                self.tabs.extend(same);
                rest = other;
            }
        }
        self.folded.retain(|g| order.contains(g));
    }
}

/// Kembalikan posisi lama hanya bila masih terlihat di monitor yang sekarang terpasang.
fn visible(app: &AppHandle, saved: Option<Bounds>) -> Option<Bounds> {
    let b = saved?;
    let seen = app.available_monitors().ok()?.iter().any(|m| {
        let s = m.scale_factor();
        let (x, y) = (f64::from(m.position().x) / s, f64::from(m.position().y) / s);
        let (w, h) = (f64::from(m.size().width) / s, f64::from(m.size().height) / s);
        b.x + 80.0 < x + w && b.x + b.width - 80.0 > x && b.y >= y - 10.0 && b.y + 60.0 < y + h
    });
    seen.then_some(b)
}

/// Titik awal aplikasi: pulihkan sesi, atau sambut pengguna baru.
pub fn launch(l: &mut Inti, urls: &[String]) {
    if !l.settings.value.onboarded {
        let mut first = vec!["lavora://selamat-datang/".to_string()];
        first.extend_from_slice(urls);
        l.open_window(false, None, &first);
    } else if l.settings.value.startup == "restore" && l.session.previous().iter().any(|w| !w.tabs.is_empty()) {
        let saved: Vec<SavedWindow> = l.session.previous().iter().filter(|w| !w.tabs.is_empty()).cloned().collect();
        l.session.take_offered();
        for s in saved {
            l.open_window(false, Some(s), &[]);
        }
        if !urls.is_empty() {
            l.open_outside(urls);
        }
    } else {
        let previous = l.session.previous();
        let restore = previous.first().map(|w| SavedWindow {
            active: None,
            pair: None,
            tabs: previous.iter().flat_map(|w| &w.tabs).filter(|t| t.pinned).cloned().collect(),
            ..w.clone()
        });
        l.open_window(false, restore, urls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pertanyaan_sebelum_menutup() {
        let d = |name: &str| Download { id: 1, url: String::new(), path: String::new(), name: name.into(), received: 0, state: "progress".into(), started: 0 };
        assert_eq!(at_stake(false, &[]), "", "tidak ada yang perlu ditanyakan");
        assert!(at_stake(false, &[d("a.pdf")]).starts_with("\"a.pdf\" belum selesai diunduh."));
        let both = at_stake(true, &[d("a.pdf"), d("b.zip")]);
        assert!(both.contains("terminal") && both.contains("2 unduhan") && !both.contains("a.pdf"), "{both}");
    }
}
