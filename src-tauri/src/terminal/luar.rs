//! Jendela Terminal bawaan sistem yang menampilkan sesi yang sama dengan tab di Lavora.
//! Lavora membuka Terminal yang menjalankan `lavora --sambung …`. Proses kecil itu hanya meneruskan ketikan dan
//! keluaran lewat sambungan lokal. Kuncinya acak dan disimpan di folder yang hanya bisa dibaca pemilik akun ini.
use super::{Session, Who, get, hold};
use std::io::{Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::net::{TcpListener as Listener, TcpStream as Stream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

/// Kembalikan layar dari mode yang mungkin ditinggalkan program: layar kedua, tetikus, tempel, dan kursor.
pub const RESTORE: &[u8] = b"\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\x1b[?1006l\x1b[?2004l\x1b[?9001l\x1b[?1l\x1b>\x1b[?25h\x1b[0m";
const CLEAR: &[u8] = b"\x1b[H\x1b[2J\x1b[3J";
const KEY: usize = 64;

pub struct Link {
    id: u64,
    stream: Stream,
}

impl Link {
    pub fn cut(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Folder berisi kunci dan alamat sambungannya.
static DOOR: Mutex<Option<PathBuf>> = Mutex::new(None);
static LINKS: AtomicU64 = AtomicU64::new(1);

fn secret() -> std::io::Result<String> {
    let mut raw = [0u8; KEY / 2];
    getrandom::fill(&mut raw).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

/// Pintunya baru dibuka saat pertama kali diperlukan. Balasannya folder tempat kunci dan alamatnya.
fn door() -> std::io::Result<PathBuf> {
    let mut door = hold(&DOOR);
    if let Some(d) = &*door {
        return Ok(d.clone());
    }
    let key = secret()?;
    let dir = std::env::temp_dir().join(format!("lavora-{}", &secret()?[..12]));
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&dir)?;
    #[cfg(windows)]
    std::fs::create_dir(&dir)?;
    #[cfg(unix)]
    let listener = Listener::bind(dir.join("s"))?;
    #[cfg(windows)]
    let listener = Listener::bind("127.0.0.1:0")?;
    #[cfg(windows)]
    std::fs::write(dir.join("s"), listener.local_addr()?.port().to_string())?;
    std::fs::write(dir.join("kunci"), &key)?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let key = key.clone();
            std::thread::spawn(move || serve(stream, &key));
        }
    });
    *door = Some(dir.clone());
    Ok(dir)
}

pub fn shut() {
    // Folder ini dibuat oleh `door`, jadi isinya hanya milik kita.
    if let Some(d) = hold(&DOOR).take() {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn connect(dir: &Path) -> std::io::Result<Stream> {
    #[cfg(unix)]
    return Stream::connect(dir.join("s"));
    #[cfg(windows)]
    {
        let port: u16 = std::fs::read_to_string(dir.join("s"))?.parse().map_err(std::io::Error::other)?;
        let s = Stream::connect(("127.0.0.1", port))?;
        s.set_nodelay(true)?;
        Ok(s)
    }
}

fn number(b: &[u8]) -> u32 {
    b.iter().fold(0, |n, b| n << 8 | u32::from(*b))
}

/// Ukuran dari klien: kolom lalu baris, masing-masing dua bita.
fn cells(b: &[u8]) -> (u16, u16) {
    (number(&b[..2]) as u16, number(&b[2..4]) as u16)
}

/// Kotak masuk: `i` ketikan dan `u` ukuran, diikuti panjang dan isinya.
fn unpack(from: &mut impl Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let len = number(&head[1..]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("kiriman terlalu besar"));
    }
    let mut body = vec![0; len];
    from.read_exact(&mut body)?;
    Ok((head[0], body))
}

fn pack(to: &mut impl Write, kind: u8, body: &[u8]) -> std::io::Result<()> {
    let mut all = vec![kind];
    all.extend((body.len() as u32).to_be_bytes());
    all.extend(body);
    to.write_all(&all)
}

fn serve(mut stream: Stream, key: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    // Kunci, nomor sesi, lalu ukuran jendela.
    let mut hello = [0; KEY + 8];
    if stream.read_exact(&mut hello).is_err() || &hello[..KEY] != key.as_bytes() {
        return;
    }
    let _ = stream.set_read_timeout(None);
    let Some(s) = get(number(&hello[KEY..KEY + 4])) else { return };
    let (Ok(keep), Ok(out)) = (stream.try_clone(), stream.try_clone()) else { return };
    let id = LINKS.fetch_add(1, Ordering::Relaxed);
    {
        let mut st = hold(&s.state);
        // Satu jendela luar saja: dua jendela dengan ukuran berbeda tidak bisa menampilkan sesi yang sama dengan rapi.
        if let Some(old) = st.outside.replace(Link { id, stream: keep }) {
            old.cut();
        }
        st.typing_outside = true;
    }
    s.resize(Who::Outside, cells(&hello[KEY + 4..]));
    s.bump();
    let me = s.clone();
    std::thread::spawn(move || follow(&me, id, out));
    while let Ok((kind, body)) = unpack(&mut stream) {
        match kind {
            b'i' => s.write(Who::Outside, &body),
            b'u' if body.len() == 4 => s.resize(Who::Outside, cells(&body)),
            _ => break,
        }
    }
    leave(&s, Some(id));
}

/// Kirim keluaran sesi ke jendela luar sampai salah satunya selesai.
fn follow(s: &Session, id: u64, mut out: Stream) {
    let (mut from, mut rev) = (None, 0);
    loop {
        let (piece, now) = tauri::async_runtime::block_on(s.read(from, rev));
        let (ours, ended) = {
            let st = hold(&s.state);
            (st.outside.as_ref().is_some_and(|l| l.id == id), st.ended.is_some() && piece.next == st.buf.end())
        };
        if !ours {
            return;
        }
        let clear: &[u8] = if piece.reset.is_some() { &[RESTORE, CLEAR].concat() } else { &[] };
        if out.write_all(&[clear, &piece.bytes].concat()).is_err() {
            return leave(s, Some(id));
        }
        (from, rev) = (Some(piece.next), now);
        if ended {
            return farewell(s, "Shell sudah selesai.");
        }
    }
}

/// Lepaskan jendela luar; ukuran kembali mengikuti halaman di Lavora. `id` kosong berarti siapa pun yang tersambung.
fn leave(s: &Session, id: Option<u64>) {
    let mut st = hold(&s.state);
    if st.outside.as_ref().is_some_and(|l| id.is_none_or(|id| l.id == id)) {
        if let Some(l) = st.outside.take() {
            l.cut();
        }
        st.typing_outside = false;
        let here = st.here;
        s.apply(&mut st, here);
        drop(st);
        s.bump();
    }
}

fn farewell(s: &Session, text: &str) {
    let link = hold(&s.state).outside.as_ref().and_then(|l| l.stream.try_clone().ok());
    if let Some(mut out) = link {
        let _ = out.write_all(&[RESTORE, b"\r\n", text.as_bytes(), b"\r\n"].concat());
    }
    leave(s, None);
}

pub fn detach(s: &Session) {
    farewell(s, "Sesi ini tetap terbuka di Lavora.");
}

/// Buka jendela Terminal bawaan yang tersambung ke sesi ini.
pub fn open(s: &Arc<Session>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Terminal tidak bisa dibuka: {e}");
    let dir = door().map_err(failed)?;
    let exe = std::env::current_exe().map_err(failed)?;
    let (cols, rows) = hold(&s.state).size;
    window(&dir, &exe, s.id, cols, rows).map_err(failed)
}

/// Berkas .command dibuka oleh Terminal, atau oleh iTerm bila pengguna memilihnya sebagai bawaan.
#[cfg(target_os = "macos")]
fn window(dir: &Path, exe: &Path, id: u32, cols: u16, rows: u16) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
    let file = dir.join(format!("Lavora {id}.command"));
    std::fs::write(&file, format!("#!/bin/sh\nrm -f \"$0\"\nclear\nexec {} --sambung {} {id} {cols} {rows}\n", quote(exe), quote(dir)))?;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700))?;
    let done = std::process::Command::new("/usr/bin/open").arg(&file).status()?;
    if done.success() { Ok(()) } else { Err(std::io::Error::other("perintah open gagal")) }
}

#[cfg(windows)]
fn window(dir: &Path, exe: &Path, id: u32, cols: u16, rows: u16) -> std::io::Result<()> {
    // Jendela konsolnya dibuat oleh proses itu sendiri, lihat `layar::enter`.
    let mut c = std::process::Command::new(exe).arg("--sambung").arg(dir).args([id.to_string(), cols.to_string(), rows.to_string()]).spawn()?;
    std::thread::spawn(move || c.wait());
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn window(dir: &Path, exe: &Path, id: u32, cols: u16, rows: u16) -> std::io::Result<()> {
    let args = [exe.display().to_string(), "--sambung".into(), dir.display().to_string(), id.to_string(), cols.to_string(), rows.to_string()];
    let try_one = |name: &str| std::process::Command::new(name).arg("-e").args(&args).spawn();
    let mut c = try_one("x-terminal-emulator").or_else(|_| try_one("xterm"))?;
    std::thread::spawn(move || c.wait());
    Ok(())
}

/// Proses yang berjalan di dalam jendela Terminal: `lavora --sambung <folder> <sesi> <kolom> <baris>`.
pub fn client(args: &[String]) -> i32 {
    let [dir, id, cols, rows] = args else { return 2 };
    let (Ok(id), Ok(cols), Ok(rows)) = (id.parse::<u32>(), cols.parse(), rows.parse()) else { return 2 };
    let Some(screen) = layar::Screen::enter() else { return 1 };
    screen.fit(cols, rows);
    let done = attach(Path::new(dir), id, &screen);
    screen.leave();
    if let Err(e) = done {
        eprintln!("Sesi ini tidak bisa dibuka lagi: {e}");
        return 1;
    }
    0
}

fn attach(dir: &Path, id: u32, screen: &layar::Screen) -> std::io::Result<()> {
    let key = std::fs::read(dir.join("kunci"))?;
    let mut stream = connect(dir)?;
    let mut size = screen.size();
    let mut hello = key;
    hello.extend(id.to_be_bytes());
    hello.extend(bytes(size));
    stream.write_all(&hello)?;
    let to = Arc::new(Mutex::new(stream.try_clone()?));
    let typed = to.clone();
    let mut keys = screen.keys();
    std::thread::spawn(move || {
        while let Some(data) = keys.next() {
            if pack(&mut *hold(&typed), b'i', &data).is_err() {
                break;
            }
        }
    });
    let watch = screen.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let now = watch.size();
            if now != size {
                size = now;
                if pack(&mut *hold(&to), b'u', &bytes(size)).is_err() {
                    break;
                }
            }
        }
    });
    let mut buf = vec![0; 64 << 10];
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(n) => screen.show(&buf[..n]),
        }
    }
}

fn bytes((cols, rows): (u16, u16)) -> [u8; 4] {
    let (c, r) = (cols.to_be_bytes(), rows.to_be_bytes());
    [c[0], c[1], r[0], r[1]]
}

/// Layar dan papan ketik jendela Terminal, dalam mode mentah supaya Ctrl+C pun sampai ke shell.
#[cfg(unix)]
mod layar {
    use std::io::{Read, Write};

    #[derive(Clone)]
    pub struct Screen {
        before: libc::termios,
    }

    impl Screen {
        pub fn enter() -> Option<Self> {
            // SAFETY: `termios` diisi oleh tcgetattr sebelum dibaca.
            unsafe {
                let mut before = std::mem::zeroed();
                if libc::tcgetattr(0, &mut before) != 0 {
                    return None;
                }
                let mut raw = before;
                libc::cfmakeraw(&mut raw);
                libc::tcsetattr(0, libc::TCSANOW, &raw);
                Some(Self { before })
            }
        }

        /// Minta jendela seukuran layar di Lavora. Terminal yang tidak mengenalnya mengabaikan ini.
        pub fn fit(&self, cols: u16, rows: u16) {
            if cols >= 40 && rows >= 10 {
                self.show(format!("\x1b[8;{rows};{cols}t").as_bytes());
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }

        pub fn size(&self) -> (u16, u16) {
            // SAFETY: `winsize` cukup besar untuk TIOCGWINSZ.
            let w = unsafe {
                let mut w: libc::winsize = std::mem::zeroed();
                libc::ioctl(1, libc::TIOCGWINSZ, &mut w);
                w
            };
            if w.ws_col == 0 { (80, 24) } else { (w.ws_col, w.ws_row) }
        }

        pub fn show(&self, data: &[u8]) {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(data).and_then(|()| out.flush());
        }

        pub fn keys(&self) -> Keys {
            Keys
        }

        pub fn leave(&self) {
            // SAFETY: mengembalikan pengaturan yang dibaca di `enter`.
            unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &self.before) };
        }
    }

    pub struct Keys;
    impl Iterator for Keys {
        type Item = Vec<u8>;
        fn next(&mut self) -> Option<Vec<u8>> {
            let mut buf = vec![0; 16 << 10];
            let n = std::io::stdin().lock().read(&mut buf).ok().filter(|n| *n > 0)?;
            buf.truncate(n);
            Some(buf)
        }
    }
}

#[cfg(windows)]
mod layar {
    use std::fs::{File, OpenOptions};
    use std::os::windows::io::AsRawHandle;
    use std::sync::Arc;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Console::{
        AllocConsole, CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        ENABLE_WRAP_AT_EOL_OUTPUT, FreeConsole, GetConsoleScreenBufferInfo, ReadConsoleW, SetConsoleMode, SetConsoleOutputCP, SetConsoleTitleW, WriteConsoleW,
    };
    use windows::core::w;

    #[derive(Clone)]
    pub struct Screen {
        input: Arc<File>,
        output: Arc<File>,
        /// Huruf yang terpotong di ujung kiriman.
        rest: Arc<std::sync::Mutex<Vec<u8>>>,
    }

    fn handle(f: &File) -> HANDLE {
        HANDLE(f.as_raw_handle())
    }

    impl Screen {
        /// Lavora adalah aplikasi berjendela, jadi konsolnya diminta sendiri. Windows membukanya di Windows Terminal
        /// bila itu terminal bawaan pengguna.
        pub fn enter() -> Option<Self> {
            // SAFETY: panggilan konsol biasa pada gagang yang hidup selama `Screen`.
            unsafe {
                let _ = FreeConsole();
                AllocConsole().ok()?;
                let _ = SetConsoleTitleW(w!("Lavora"));
                let _ = SetConsoleOutputCP(65001);
                let open = |name: &str| OpenOptions::new().read(true).write(true).open(name).ok().map(Arc::new);
                let s = Self { input: open("CONIN$")?, output: open("CONOUT$")?, rest: Arc::default() };
                SetConsoleMode(handle(&s.input), ENABLE_VIRTUAL_TERMINAL_INPUT).ok()?;
                let all: CONSOLE_MODE = ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
                if SetConsoleMode(handle(&s.output), all | DISABLE_NEWLINE_AUTO_RETURN).is_err() {
                    let _ = SetConsoleMode(handle(&s.output), all);
                }
                Some(s)
            }
        }

        pub fn fit(&self, _: u16, _: u16) {}

        pub fn size(&self) -> (u16, u16) {
            let mut i = CONSOLE_SCREEN_BUFFER_INFO::default();
            // SAFETY: `i` cukup besar untuk jawabannya.
            if unsafe { GetConsoleScreenBufferInfo(handle(&self.output), &mut i) }.is_err() {
                return (80, 24);
            }
            let r = i.srWindow;
            ((r.Right - r.Left + 1).max(2) as u16, (r.Bottom - r.Top + 1).max(1) as u16)
        }

        pub fn show(&self, data: &[u8]) {
            let mut rest = super::hold(&self.rest);
            rest.extend(data);
            let whole = match std::str::from_utf8(&rest) {
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                _ => rest.len(),
            };
            let text: Vec<u16> = String::from_utf8_lossy(&rest[..whole]).encode_utf16().collect();
            rest.drain(..whole);
            for part in text.chunks(8000) {
                // SAFETY: irisan hidup selama pemanggilan.
                let _ = unsafe { WriteConsoleW(handle(&self.output), part, None, None) };
            }
        }

        pub fn keys(&self) -> Keys {
            Keys { input: self.input.clone(), half: None }
        }

        pub fn leave(&self) {
            std::thread::sleep(std::time::Duration::from_millis(1200));
        }
    }

    pub struct Keys {
        input: Arc<File>,
        half: Option<u16>,
    }
    impl Iterator for Keys {
        type Item = Vec<u8>;
        fn next(&mut self) -> Option<Vec<u8>> {
            let mut buf = [0u16; 4096];
            let mut n = 0;
            // SAFETY: panjang yang dikirim sama dengan panjang penyangganya.
            unsafe { ReadConsoleW(handle(&self.input), buf.as_mut_ptr().cast(), buf.len() as u32, &mut n, None) }.ok()?;
            let mut all: Vec<u16> = self.half.take().into_iter().chain(buf[..n as usize].iter().copied()).collect();
            // Emoji terdiri dari dua bagian yang bisa tiba terpisah.
            if all.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
                self.half = all.pop();
            }
            Some(String::from_utf16_lossy(&all).into_bytes())
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn read_until(s: &mut Stream, what: &str) -> String {
        let (mut all, mut buf) = (vec![], [0; 4096]);
        while !String::from_utf8_lossy(&all).contains(what) {
            let n = s.read(&mut buf).unwrap_or(0);
            assert!(n > 0, "{what:?} tidak muncul di {:?}", String::from_utf8_lossy(&all));
            all.extend(&buf[..n]);
        }
        String::from_utf8_lossy(&all).into()
    }

    fn knock(key: &[u8], id: u32) -> Stream {
        let dir = door().unwrap();
        let mut c = connect(&dir).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        c.write_all(&[key, &id.to_be_bytes(), &bytes((70, 18))].concat()).unwrap();
        c
    }

    pub fn two_screens(s: &Arc<Session>) {
        let dir = door().unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&dir).unwrap().permissions()) & 0o777, 0o700);
        let key = std::fs::read(dir.join("kunci")).unwrap();
        // Tanpa kunci yang benar tidak ada satu bita pun yang keluar.
        assert_eq!(knock(&[b'0'; KEY], s.id).read(&mut [0; 9]).unwrap_or(0), 0);
        assert!(hold(&s.state).outside.is_none());

        s.write(Who::Here, b"echo dari-lavora\r");
        let mut c = knock(&key, s.id);
        read_until(&mut c, "dari-lavora");
        assert_eq!(hold(&s.state).size, (70, 18), "ukuran mengikuti jendela luar");
        pack(&mut c, b'i', b"echo dari-luar\r").unwrap();
        read_until(&mut c, "dari-luar");
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !String::from_utf8_lossy(&hold(&s.state).buf.since(None, (1, 1)).bytes).contains("dari-luar") {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        pack(&mut c, b'u', &bytes((60, 15))).unwrap();
        let sized = |want: (u16, u16)| {
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while hold(&s.state).size != want {
                assert!(std::time::Instant::now() < end, "{:?}", hold(&s.state).size);
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        sized((60, 15));
        // Menutup jendela luar mengembalikan ukuran Lavora, dan shell-nya tetap hidup.
        drop(c);
        sized((90, 20));
        assert!(hold(&s.state).ended.is_none() && hold(&s.state).outside.is_none());
        // Memutus dari Lavora mengabari jendela luar.
        let mut c = knock(&key, s.id);
        sized((70, 18));
        detach(s);
        read_until(&mut c, "tetap terbuka di Lavora");
        sized((90, 20));
        shut();
        assert!(!dir.exists());
    }

    /// Jendela konsol sungguhan. Menukar konsol milik proses ujinya, jadi hanya dijalankan bila diminta.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn jendela_konsol() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Console::{COORD, INPUT_RECORD, KEY_EVENT, ReadConsoleOutputCharacterW, WriteConsoleInputW};
        let (_, s) = crate::terminal::tests::begin();
        let args = [door().unwrap().display().to_string(), s.id.to_string(), "90".into(), "20".into()];
        std::thread::spawn(move || client(&args));
        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + Duration::from_secs(15);
            while !ok() {
                assert!(std::time::Instant::now() < end, "{what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        wait("jendela tersambung", &|| hold(&s.state).outside.is_some());
        std::thread::sleep(Duration::from_millis(700));
        let open = |name: &str| std::fs::OpenOptions::new().read(true).write(true).open(name).unwrap();
        let (input, output) = (open("CONIN$"), open("CONOUT$"));
        let keys: Vec<INPUT_RECORD> = "set /a 6*7\r"
            .encode_utf16()
            .map(|c| {
                let mut r = INPUT_RECORD { EventType: KEY_EVENT as u16, ..Default::default() };
                r.Event.KeyEvent.bKeyDown = true.into();
                r.Event.KeyEvent.wRepeatCount = 1;
                r.Event.KeyEvent.uChar.UnicodeChar = c;
                r
            })
            .collect();
        let mut n = 0;
        // SAFETY: gagang dan irisannya hidup selama pemanggilan.
        unsafe { WriteConsoleInputW(HANDLE(input.as_raw_handle()), &keys, &mut n) }.unwrap();
        wait("ketikan sampai ke shell", &|| String::from_utf8_lossy(&hold(&s.state).buf.since(None, (1, 1)).bytes).contains("42"));
        wait("keluaran tampil di jendela", &|| {
            let mut text = vec![0u16; 4000];
            let mut n = 0;
            // SAFETY: seperti di atas.
            let _ = unsafe { ReadConsoleOutputCharacterW(HANDLE(output.as_raw_handle()), &mut text, COORD::default(), &mut n) };
            String::from_utf16_lossy(&text).contains("42")
        });
        std::thread::sleep(Duration::from_millis(std::env::var("LAVORA_UJI_TAHAN").ok().and_then(|t| t.parse().ok()).unwrap_or(0)));
        detach(&s);
    }
}
