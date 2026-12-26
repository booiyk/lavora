//! Terminal. Shell-nya milik komputer ini dan hidup di sini, bukan di halamannya: ia tetap berjalan saat tabnya
//! tidak dilihat, dan jendela Terminal bawaan sistem bisa menyambung ke sesi yang sama (lihat luar.rs).
mod luar;
mod shell;

use crate::inti::{Inti, post};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::Webview;
use tauri::ipc::Response;
use tokio::sync::watch;

pub use luar::client;
pub use shell::{all as shells, known};

/// Keluaran yang diingat untuk tiap sesi. Yang lebih lama sudah tidak bisa digulir lagi.
const KEEP: usize = 1 << 20;
const CUT: usize = KEEP / 4;
/// Sekali kirim ke halaman, supaya keluaran deras tidak membuatnya macet.
const CHUNK: usize = 256 << 10;

static SESSIONS: Mutex<Option<HashMap<u32, Arc<Session>>>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(1);
/// Terminal sedang diketiki, jadi Ctrl+W dan kawan-kawannya milik shell.
pub static FOCUSED: AtomicBool = AtomicBool::new(false);

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Siapa yang terakhir mengetik. Hanya dia yang boleh menjawab pertanyaan dari program di dalam terminal;
/// kalau keduanya menjawab, jawaban kedua muncul sebagai ketikan aneh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Here,
    Outside,
}

/// Mode layar yang dinyalakan program, judul yang dipasangnya, dan folder yang disebutkannya.
#[derive(Default)]
struct Trace {
    modes: BTreeMap<u16, bool>,
    title: Option<String>,
    folder: Option<PathBuf>,
}

impl vte::Perform for Trace {
    fn csi_dispatch(&mut self, params: &vte::Params, inter: &[u8], _: bool, action: char) {
        if inter == b"?" && (action == 'h' || action == 'l') {
            for p in params.iter().filter_map(|p| p.first()) {
                if self.modes.len() < 64 || self.modes.contains_key(p) {
                    self.modes.insert(*p, action == 'h');
                }
            }
        }
    }
    fn esc_dispatch(&mut self, inter: &[u8], _: bool, byte: u8) {
        if inter.is_empty() && byte == b'c' {
            self.modes.clear();
        }
    }
    fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
        if let [b"0" | b"2", rest @ ..] = params {
            let text = String::from_utf8_lossy(&rest.join(&b';')).chars().filter(|c| !c.is_control()).take(200).collect::<String>();
            self.title = Some(text.trim().into());
        } else if let [b"9", b"9", rest @ ..] = params {
            self.folder = shell::told(&String::from_utf8_lossy(&rest.join(&b';')));
        }
    }
}

/// Keluaran terakhir, didahului potret layar dari halaman bila ada.
#[derive(Default)]
struct Buffer {
    start: u64,
    data: VecDeque<u8>,
    dropped: Trace,
    parser: vte::Parser,
    shot: Option<Shot>,
}

struct Shot {
    text: Vec<u8>,
    size: (u16, u16),
}

struct Piece {
    /// Layar harus dikosongkan dulu, lalu diisi pada ukuran ini.
    reset: Option<(u16, u16)>,
    bytes: Vec<u8>,
    next: u64,
}

impl Buffer {
    fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }

    fn drop_until(&mut self, at: u64) {
        let n = (at.saturating_sub(self.start) as usize).min(self.data.len());
        let old: Vec<u8> = self.data.drain(..n).collect();
        self.parser.advance(&mut self.dropped, &old);
        self.start += n as u64;
    }

    fn push(&mut self, new: &[u8]) {
        self.data.extend(new);
        if self.data.len() > KEEP {
            // Potong di ujung baris supaya tidak ada perintah layar yang terbelah.
            let n = self.data.len() - KEEP + CUT;
            let n = self.data.iter().skip(n).take(CUT).position(|b| *b == b'\n').map_or(n, |i| n + i + 1);
            self.drop_until(self.start + n as u64);
            self.shot = None;
        }
    }

    fn keep(&mut self, at: u64, shot: Shot) {
        if at >= self.start && at <= self.end() {
            self.drop_until(at);
            self.shot = Some(shot);
        }
    }

    fn since(&self, from: Option<u64>, size: (u16, u16)) -> Piece {
        if let Some(from) = from.filter(|f| *f >= self.start && *f <= self.end()) {
            let bytes: Vec<u8> = self.data.iter().skip((from - self.start) as usize).take(CHUNK).copied().collect();
            return Piece { reset: None, next: from + bytes.len() as u64, bytes };
        }
        let mut bytes = self.shot.as_ref().map(|s| s.text.clone()).unwrap_or_default();
        for (mode, on) in &self.dropped.modes {
            // Mode ini memindahkan kursor atau menukar layar; potretnya sudah memuat keduanya.
            let moves = [3, 6, 47, 1047, 1048, 1049].contains(mode);
            if !moves || (self.shot.is_none() && *on && *mode != 3) {
                bytes.extend(format!("\x1b[?{mode}{}", if *on { 'h' } else { 'l' }).bytes());
            }
        }
        bytes.extend(&self.data);
        Piece { reset: Some(self.shot.as_ref().map_or(size, |s| s.size)), bytes, next: self.end() }
    }
}

struct Pty {
    master: Box<dyn MasterPty + Send>,
    input: Sender<Vec<u8>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: Option<u32>,
}

#[derive(Default)]
struct State {
    buf: Buffer,
    /// Ukuran yang berlaku, dan ukuran yang diinginkan halaman di Lavora.
    size: (u16, u16),
    here: (u16, u16),
    outside: Option<luar::Link>,
    typing_outside: bool,
    begun: bool,
    /// Folder tempat shell-nya terakhir terlihat, atau tempat ia akan dimulai.
    folder: Option<PathBuf>,
    pty: Option<Pty>,
    ended: Option<u32>,
}

pub struct Session {
    pub id: u32,
    shell: shell::Shell,
    state: Mutex<State>,
    changed: watch::Sender<u64>,
}

impl Session {
    fn bump(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    fn start(self: &Arc<Self>, st: &mut State) -> Result<(), String> {
        let said = |e: anyhow::Error| e.to_string();
        let pair = native_pty_system().openpty(pty_size(st.size)).map_err(said)?;
        let mut cmd = shell::command(&self.shell, st.folder.as_deref());
        for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("LAVORA_")) {
            cmd.env_remove(name);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Lavora");
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        // Aplikasi yang dibuka dari Dock tidak membawa pengaturan bahasa, padahal huruf non-ASCII memerlukannya.
        if cfg!(unix) && ["LANG", "LC_ALL", "LC_CTYPE"].iter().all(|n| std::env::var_os(n).is_none()) {
            cmd.env("LC_CTYPE", if cfg!(target_os = "macos") { "UTF-8" } else { "C.UTF-8" });
        }
        let mut child = pair.slave.spawn_command(cmd).map_err(said)?;
        drop(pair.slave);
        let mut out = pair.master.try_clone_reader().map_err(said)?;
        let mut into = pair.master.take_writer().map_err(said)?;
        let (input, typed) = channel::<Vec<u8>>();
        st.pty = Some(Pty { master: pair.master, input, killer: child.clone_killer(), pid: child.process_id() });

        std::thread::spawn(move || {
            for data in typed {
                if into.write_all(&data).and_then(|()| into.flush()).is_err() {
                    break;
                }
            }
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let (mut parser, mut trace, mut buf) = (vte::Parser::new(), Trace::default(), vec![0; 64 << 10]);
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                hold(&me.state).buf.push(&buf[..n]);
                me.bump();
                parser.advance(&mut trace, &buf[..n]);
                // Di Mac dan Linux foldernya ditanyakan langsung ke sistem; sebutan dari program bisa berasal dari komputer lain lewat ssh.
                if let Some(dir) = trace.folder.take().filter(|_| cfg!(windows)) {
                    hold(&me.state).folder = Some(dir);
                }
                if let Some(title) = trace.title.take() {
                    let id = me.id;
                    post(move |l| l.terminal_titled(id, &title));
                }
            }
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let code = child.wait().map_or(1, |s| s.exit_code());
            // Beri waktu keluaran terakhirnya sampai.
            std::thread::sleep(Duration::from_millis(120));
            let pty = {
                let mut st = hold(&me.state);
                st.ended = Some(code);
                st.pty.take()
            };
            me.bump();
            if code == 0 {
                let id = me.id;
                post(move |l| l.terminal_ended(id));
            }
            // Di Windows ini menunggu sisa keluaran dibaca, jadi jangan sambil memegang kunci.
            drop(pty);
        });
        Ok(())
    }

    /// Ukuran jendela Terminal di luar menang selama ia tersambung, karena hanya halaman Lavora yang bisa menyesuaikan diri.
    fn resize(self: &Arc<Self>, who: Who, size: (u16, u16)) {
        let size = (size.0.clamp(2, 1000), size.1.clamp(1, 500));
        let mut st = hold(&self.state);
        match who {
            Who::Here => {
                st.here = size;
                if st.outside.is_none() {
                    self.apply(&mut st, size);
                }
                if !st.begun {
                    st.begun = true;
                    if let Err(e) = self.start(&mut st) {
                        st.buf.push(format!("{} tidak bisa dijalankan: {e}\r\n", self.shell.name).as_bytes());
                        st.ended = Some(1);
                    }
                    self.bump();
                }
            }
            Who::Outside => self.apply(&mut st, size),
        }
    }

    fn apply(&self, st: &mut State, size: (u16, u16)) {
        if st.size == size {
            return;
        }
        st.size = size;
        if let Some(p) = &st.pty {
            let _ = p.master.resize(pty_size(size));
        }
        self.bump();
    }

    fn write(&self, who: Who, data: &[u8]) {
        let mut st = hold(&self.state);
        let mine = st.typing_outside == (who == Who::Outside);
        if !is_reply(data) {
            st.typing_outside = who == Who::Outside;
        } else if !mine {
            return;
        }
        if let Some(p) = &st.pty {
            let _ = p.input.send(data.to_vec());
        }
    }

    fn restart(self: &Arc<Self>) {
        let mut st = hold(&self.state);
        if st.ended.take().is_none() {
            return;
        }
        // Program yang mati mendadak bisa meninggalkan layar penuh atau tetikusnya.
        st.buf.push(luar::RESTORE);
        st.buf.push(b"\r\n");
        if let Err(e) = self.start(&mut st) {
            st.buf.push(format!("{e}\r\n").as_bytes());
            st.ended = Some(1);
        }
        self.bump();
    }

    fn folder(&self) -> Option<PathBuf> {
        let mut st = hold(&self.state);
        if let Some(dir) = st.pty.as_ref().and_then(|p| p.pid).and_then(shell::folder) {
            st.folder = Some(dir);
        }
        st.folder.clone()
    }

    fn busy(&self) -> bool {
        let st = hold(&self.state);
        st.pty.as_ref().is_some_and(|p| shell::busy(p.master.as_ref(), p.pid))
    }

    fn end(&self) {
        let mut st = hold(&self.state);
        if let Some(link) = st.outside.take() {
            link.cut();
        }
        if let Some(mut p) = st.pty.take() {
            st.ended.get_or_insert(0);
            drop(st);
            let _ = p.killer.kill();
            std::thread::spawn(move || drop(p));
        }
        self.bump();
    }

    /// Tunggu sampai ada yang berubah sejak `rev`, paling lama 25 detik.
    async fn read(&self, from: Option<u64>, rev: u64) -> (Piece, u64) {
        let mut wait = self.changed.subscribe();
        if *wait.borrow() == rev && from.is_some_and(|f| f == hold(&self.state).buf.end()) {
            let _ = tokio::time::timeout(Duration::from_secs(25), wait.changed()).await;
        }
        let rev = *wait.borrow();
        let st = hold(&self.state);
        (st.buf.since(from, st.size), rev)
    }
}


fn pty_size((cols, rows): (u16, u16)) -> PtySize {
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

/// Jawaban otomatis dari layar terminal (letak kursor, jenis terminal, warna, fokus), bukan ketikan pengguna.
fn is_reply(data: &[u8]) -> bool {
    static REPLY: std::sync::LazyLock<regex::bytes::Regex> = std::sync::LazyLock::new(|| {
        regex::bytes::Regex::new(r"^(?:\x1b\[[?>=]?[\d;]*[cnR]|\x1b\[\?[\d;]+\$y|\x1b\](?:4|10|11|12);[^\x07\x1b]*(?:\x07|\x1b\\)|\x1bP[^\x1b]*\x1b\\|\x1b\[[IO])+$").expect("pola tetap")
    });
    REPLY.is_match(data)
}

fn get(id: u32) -> Option<Arc<Session>> {
    hold(&SESSIONS).as_ref()?.get(&id).cloned()
}

/// Nomor sesi di alamat `lavora://terminal/#7`.
pub fn id_of(url: &str) -> Option<u32> {
    url.strip_prefix("lavora://terminal/#")?.parse().ok()
}

pub fn alive(url: &str) -> bool {
    id_of(url).and_then(get).is_some()
}

/// Siapkan sesi baru. Shell-nya baru berjalan setelah halamannya tahu ukuran layar. Balasannya alamat dan namanya.
pub fn reserve(shell: &str, folder: Option<PathBuf>) -> (String, String) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let shell = shell::find(shell);
    let name = shell.name.clone();
    let state = State { size: (80, 24), here: (80, 24), folder, ..Default::default() };
    let s = Session { id, shell, state: Mutex::new(state), changed: watch::Sender::new(1) };
    hold(&SESSIONS).get_or_insert_default().insert(id, Arc::new(s));
    (format!("lavora://terminal/#{id}"), name)
}

/// Alamat yang diingat untuk terminal ini: shell dan foldernya. Isinya sendiri tidak bisa dihidupkan lagi.
pub fn remembered(url: &str) -> String {
    let Some(id) = id_of(url) else { return url.into() };
    let Some(s) = get(id) else { return "lavora://terminal/".into() };
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    q.append_pair("shell", &s.shell.id);
    if let Some(dir) = s.folder().as_ref().and_then(|d| d.to_str()) {
        q.append_pair("di", dir);
    }
    format!("lavora://terminal/?{}", q.finish())
}

/// Kebalikan dari `remembered`.
pub fn wanted(url: &str) -> (String, Option<PathBuf>) {
    let Ok(u) = url::Url::parse(url) else { return Default::default() };
    let get = |name: &str| u.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    (get("shell").filter(|s| known(s)).unwrap_or_default(), get("di").and_then(|d| shell::told(&d)))
}

/// Ada shell yang pindah folder sejak terakhir ditanyakan.
pub fn moved() -> bool {
    static LAST: Mutex<Vec<(u32, Option<PathBuf>)>> = Mutex::new(vec![]);
    let all: Vec<Arc<Session>> = hold(&SESSIONS).iter().flat_map(|m| m.values().cloned()).collect();
    let mut now: Vec<_> = all.iter().map(|s| (s.id, s.folder())).collect();
    now.sort();
    let mut last = hold(&LAST);
    let changed = *last != now;
    *last = now;
    changed
}

pub fn close(url: &str) {
    let gone = id_of(url).and_then(|id| hold(&SESSIONS).as_mut()?.remove(&id));
    if let Some(s) = gone {
        s.end();
    }
}

pub fn close_all() {
    let all = hold(&SESSIONS).take().unwrap_or_default();
    all.values().for_each(|s| s.end());
    luar::shut();
}

pub fn busy(url: &str) -> bool {
    id_of(url).and_then(get).is_some_and(|s| s.busy())
}

pub fn any_busy() -> bool {
    let all: Vec<Arc<Session>> = hold(&SESSIONS).iter().flat_map(|m| m.values().cloned()).collect();
    all.iter().any(|s| s.busy())
}

/// Judul yang layak tampil di bilah: Windows memasang jalur lengkap programnya, yang tidak berguna bagi pengguna.
fn tidy(title: &str, shell: &str) -> String {
    let path = title.trim_start_matches("Administrator: ");
    if title.is_empty() || path.to_lowercase().ends_with(".exe") { shell.into() } else { title.into() }
}

impl Inti {
    fn terminal_tab(&self, id: u32) -> Option<(u32, u32)> {
        self.windows.iter().find_map(|w| Some((w.id, w.tabs.iter().find(|t| id_of(&t.url) == Some(id))?.id)))
    }

    fn terminal_titled(&mut self, id: u32, title: &str) {
        let (Some((win, tab)), Some(s)) = (self.terminal_tab(id), get(id)) else { return };
        let title = tidy(title, &s.shell.name);
        if let Some(t) = self.tab_mut(win, tab)
            && t.title != title
        {
            t.title = title;
            self.push(win);
        }
    }

    /// Shell ditutup baik-baik, misalnya dengan `exit`: tabnya ikut tertutup.
    fn terminal_ended(&mut self, id: u32) {
        if let Some((win, tab)) = self.terminal_tab(id) {
            self.close_now(win, tab);
        }
    }

    /// Terminal baru di jendela ini. `shell` kosong berarti pilihan di Pengaturan. Tanpa `folder`, ia mulai di folder
    /// yang sama dengan terminal yang sedang tampil.
    pub fn open_terminal(&mut self, win: u32, shell: &str, folder: Option<PathBuf>) {
        let beside = || get(id_of(&self.win(win)?.current()?.url)?)?.folder();
        let (url, name) = reserve(if shell.is_empty() { &self.settings.value.terminal_shell } else { shell }, folder.or_else(beside));
        let Some(w) = self.win_mut(win) else { return };
        let id = w.active;
        if w.on_start()
            && let Some(t) = w.tab_mut(id)
        {
            (t.url, t.title) = (url, name);
            return self.activate(win, id);
        }
        let Some(new) = self.open(win, &url, false, Some(id)) else { return };
        if let Some(t) = self.tab_mut(win, new) {
            t.title = name;
        }
        self.push(win);
    }
}

/// Perintah halaman terminal. Hanya `dalam-<jendela>-terminal` yang boleh memakainya; lihat capabilities/terminal.json.
#[tauri::command]
pub async fn terminal(webview: Webview, name: String, id: u32, data: Value) -> Result<Response, String> {
    let win = webview.label().strip_prefix("dalam-").and_then(|l| l.strip_suffix("-terminal")?.parse::<u32>().ok()).ok_or("Permintaan ditolak")?;
    if name == "here" {
        let (tx, rx) = tokio::sync::oneshot::channel();
        post(move |l| {
            let at = l.win(win).and_then(|w| [w.current(), w.partner()].into_iter().flatten().find_map(|t| id_of(&t.url)));
            let _ = tx.send(at);
        });
        let id = rx.await.ok().flatten().unwrap_or(0);
        let s = get(id);
        return Ok(answer(json!({ "id": id, "begun": s.as_ref().is_some_and(|s| hold(&s.state).begun), "shell": s.map(|s| s.shell.name.clone()) })));
    }
    if name == "shells" {
        return Ok(answer(json!(shells())));
    }
    if name == "new" {
        let shell = data.as_str().unwrap_or_default().to_string();
        post(move |l| l.open_terminal(win, &shell, None));
        return Ok(answer(Value::Null));
    }
    if name == "new-in" {
        use tauri_plugin_dialog::DialogExt;
        post(move |l| {
            let Some(w) = l.win(win) else { return };
            l.app.dialog().file().set_title("Pilih folder untuk terminal").set_parent(&w.window).pick_folder(move |dir| {
                if let Some(dir) = dir.and_then(|d| d.into_path().ok()) {
                    post(move |l| l.open_terminal(win, "", Some(dir)));
                }
            });
        });
        return Ok(answer(Value::Null));
    }
    if name == "blur" {
        FOCUSED.store(false, Ordering::Relaxed);
        return Ok(answer(Value::Null));
    }
    let s = get(id).ok_or("Sesi ini sudah ditutup")?;
    let cells = || Some((data["cols"].as_u64()?.try_into().ok()?, data["rows"].as_u64()?.try_into().ok()?));
    let mut out = Value::Null;
    match name.as_str() {
        "read" => {
            let (p, rev) = s.read(data["from"].as_u64(), data["rev"].as_u64().unwrap_or(0)).await;
            return Ok(Response::new(frame(&s, &p, rev)));
        }
        "write" => s.write(Who::Here, data.as_str().unwrap_or_default().as_bytes()),
        "size" => {
            if let Some(size) = cells() {
                s.resize(Who::Here, size);
            }
        }
        "keep" => {
            if let (Some(size), Some(at), Some(text)) = (cells(), data["at"].as_u64(), data["text"].as_str().filter(|t| t.len() < 8 << 20)) {
                hold(&s.state).buf.keep(at, Shot { text: text.into(), size });
            }
        }
        "focus" => {
            FOCUSED.store(true, Ordering::Relaxed);
            hold(&s.state).typing_outside = false;
            post(move |l| {
                if let Some((win, tab)) = l.terminal_tab(id) {
                    l.pane_focused(win, tab);
                }
            });
        }
        "outside" => out = json!(luar::open(&s).err()),
        "inside" => luar::detach(&s),
        "restart" => s.restart(),
        _ => return Err("Permintaan ditolak".into()),
    }
    Ok(answer(out))
}

fn answer(v: Value) -> Response {
    Response::new(v.to_string())
}

/// 32 bita keterangan lalu keluarannya; urutannya sama dengan pembacanya di ui/pages/terminal.ts.
fn frame(s: &Session, p: &Piece, rev: u64) -> Vec<u8> {
    let st = hold(&s.state);
    let shot = p.reset.unwrap_or_default();
    let flags = u32::from(p.reset.is_some()) | u32::from(st.outside.is_some()) << 1 | u32::from(st.ended.is_some()) << 2;
    let mut out = Vec::with_capacity(32 + p.bytes.len());
    out.extend((p.next as f64).to_le_bytes());
    out.extend((rev as f64).to_le_bytes());
    for n in [st.size.0, st.size.1, shot.0, shot.1] {
        out.extend(n.to_le_bytes());
    }
    out.extend(flags.to_le_bytes());
    out.extend(st.ended.unwrap_or(0).to_le_bytes());
    out.extend(&p.bytes);
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Instant;

    fn all(b: &Buffer, from: Option<u64>) -> (bool, String) {
        let p = b.since(from, (80, 24));
        (p.reset.is_some(), String::from_utf8_lossy(&p.bytes).into())
    }

    #[test]
    fn keluaran_lama_dibuang_tetapi_modenya_diingat() {
        let mut b = Buffer::default();
        b.push(b"\x1b[?2004h\x1b[?1049h\x1b[?25l");
        assert_eq!(all(&b, Some(0)), (false, "\x1b[?2004h\x1b[?1049h\x1b[?25l".into()));
        for _ in 0..200 {
            b.push(&[b"0123456789".repeat(1000), b"\r\n".to_vec()].concat());
        }
        assert!(b.data.len() <= KEEP && b.end() > KEEP as u64);
        let (reset, text) = all(&b, Some(0));
        assert!(reset, "yang tertinggal terlalu jauh mulai dari awal");
        assert!(text.starts_with("\x1b[?25l\x1b[?1049h\x1b[?2004h0123"), "{:?}", &text[..60]);
    }

    #[test]
    fn potret_menggantikan_keluaran_lama() {
        let mut b = Buffer::default();
        b.push(b"\x1b[?1049h\x1b[?1006hlama");
        let at = b.end();
        b.push(b"baru");
        b.keep(at, Shot { text: b"potret".to_vec(), size: (100, 30) });
        assert_eq!(all(&b, None), (true, "potret\x1b[?1006hbaru".into()));
        assert_eq!(b.since(None, (80, 24)).reset, Some((100, 30)));
        assert_eq!(all(&b, Some(at)), (false, "baru".into()));
        b.keep(at + 99, Shot { text: vec![], size: (1, 1) });
        assert_eq!(all(&b, None).1, "potret\x1b[?1006hbaru", "potret dari luar rentang diabaikan");
    }

    #[test]
    fn jawaban_dan_ketikan() {
        for r in ["\x1b[?1;2c", "\x1b[12;40R", "\x1b]11;rgb:ffff/ffff/ffff\x07", "\x1b[I", "\x1b[>0;276;0c\x1b[1;1R"] {
            assert!(is_reply(r.as_bytes()), "{r:?}");
        }
        for t in ["a", "\r", "\x1b[A", "\x03", "\x1b[200~x\x1b[201~", ""] {
            assert!(!is_reply(t.as_bytes()), "{t:?}");
        }
    }

    #[test]
    fn judul() {
        assert_eq!(tidy("C:\\Windows\\System32\\cmd.exe", "Command Prompt"), "Command Prompt");
        assert_eq!(tidy("", "zsh"), "zsh");
        assert_eq!(tidy("vim catatan.txt", "zsh"), "vim catatan.txt");
        assert_eq!((id_of("lavora://terminal/#12"), id_of("lavora://terminal/"), id_of("https://a.id/#1")), (Some(12), None, None));
    }

    fn wait(s: &Session, what: &str) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let text = all(&hold(&s.state).buf, None).1;
            if text.contains(what) {
                return text;
            }
            assert!(Instant::now() < end, "{what:?} tidak muncul di {text:?}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// Wine baru menyambungkan cmd ke ConPTY bila konsolnya disebut terang-terangan.
    fn wine() -> bool {
        std::env::var_os("LAVORA_UJI_WINE").is_some()
    }

    pub fn begin() -> (String, Arc<Session>) {
        begin_in(None)
    }

    pub fn begin_in(folder: Option<PathBuf>) -> (String, Arc<Session>) {
        let (url, _) = reserve(if cfg!(windows) { "cmd" } else { "sh" }, folder);
        let id = id_of(&url).unwrap();
        if wine() {
            let mut all = hold(&SESSIONS);
            let s = Arc::get_mut(all.as_mut().unwrap().get_mut(&id).unwrap()).unwrap();
            s.shell.args = vec!["/c".into(), "cmd.exe <CONIN$ >CONOUT$ 2>&1".into()];
        }
        let s = get(id).unwrap();
        s.resize(Who::Here, (90, 20));
        // ConPTY menanyakan letak kursor dan menunggu jawabannya.
        if cfg!(windows) && !wine() {
            s.write(Who::Here, b"\x1b[1;1R");
        }
        std::thread::sleep(Duration::from_millis(900));
        (url, s)
    }

    /// Shell sungguhan: mengetik, mengubah ukuran, lalu keluar. Di Windows memakai ConPTY.
    #[test]
    fn shell_sungguhan() {
        let (url, s) = begin();
        let (math, sum) = if cfg!(windows) { ("set /a 6*7", "42") } else { ("echo a$((6*7))b", "a42b") };
        s.write(Who::Here, format!("{math}\r").as_bytes());
        wait(&s, sum);
        assert_eq!(s.busy(), wine(), "shell yang menunggu ketikan tidak sibuk");
        if cfg!(unix) {
            s.resize(Who::Here, (101, 33));
            s.write(Who::Here, b"stty size; echo $TERM_PROGRAM\r");
            wait(&s, "33 101");
            wait(&s, "Lavora");
            s.write(Who::Here, b"sleep 30\r");
            let end = Instant::now() + Duration::from_secs(5);
            while !s.busy() {
                assert!(Instant::now() < end, "sleep terlihat sibuk");
                std::thread::sleep(Duration::from_millis(30));
            }
            s.write(Who::Here, b"\x03");
            std::thread::sleep(Duration::from_millis(300));
        }
        s.write(Who::Here, format!("exit 3\r").as_bytes());
        let end = Instant::now() + Duration::from_secs(20);
        while hold(&s.state).ended != Some(3) {
            assert!(Instant::now() < end, "kode keluar: {:?}", hold(&s.state).ended);
            std::thread::sleep(Duration::from_millis(30));
        }
        close(&url);
        assert!(!alive(&url));
    }

    #[test]
    fn folder_diingat() {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!("lavora folder & uji {}", std::process::id()));
        let sub = root.join("dalam");
        std::fs::create_dir_all(&sub).unwrap();
        // Bentuk panjang `\\?\C:\` tidak dipakai shell mana pun.
        let plain = |p: &std::path::Path| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"));
        let (root, sub) = (plain(&root), plain(&sub));
        let (url, s) = begin_in(Some(root.clone()));
        assert_eq!(s.folder(), Some(root.clone()), "mulai di folder yang diminta");
        s.write(Who::Here, b"cd dalam\r");
        // Wine tidak meneruskan kode folder dari cmd.
        if !wine() {
            let end = Instant::now() + Duration::from_secs(10);
            while s.folder().as_ref() != Some(&sub) {
                assert!(Instant::now() < end, "{:?} bukan {sub:?}", s.folder());
                std::thread::sleep(Duration::from_millis(30));
            }
            let (shell, dir) = wanted(&remembered(&url));
            assert_eq!((shell.as_str(), dir), (s.shell.id.as_str(), Some(sub)));
        }
        close(&url);
        assert_eq!(remembered(&url), "lavora://terminal/");
        std::thread::sleep(Duration::from_millis(200));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_yang_disebutkan() {
        let heard = |data: &[u8]| {
            let mut t = Trace::default();
            vte::Parser::new().advance(&mut t, data);
            t.folder
        };
        assert_eq!(heard(b"\x1b]9;9;C:\\Kerja;baru\x1b\\"), Some("C:\\Kerja;baru".into()));
        assert_eq!(heard(b"\x1b]9;9;\"C:/Kerja\"\x07"), Some("C:/Kerja".into()));
        assert_eq!(heard(b"\x1b]9;9;/home/ani\x1b\\"), Some("/home/ani".into()));
        for bad in ["\\\\jahat\\bagi", "//jahat/bagi", "relatif", "", "C:"] {
            assert_eq!(shell::told(bad), None, "{bad}");
        }
        let odd = "lavora://terminal/?shell=wsl-Ubuntu+24&di=%2Fhome%2Fa%26b";
        assert_eq!(wanted(odd), ("wsl-Ubuntu 24".into(), Some("/home/a&b".into())));
        assert_eq!((wanted("lavora://terminal/"), remembered(odd)), (Default::default(), odd.to_string()));
    }

    /// Dua layar di satu sesi, lewat sambungan yang sama dengan yang dipakai Terminal bawaan.
    #[test]
    fn tersambung_dari_luar() {
        let (url, s) = begin();
        luar::tests::two_screens(&s);
        close(&url);
    }
}
