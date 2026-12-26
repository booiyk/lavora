//! Shell yang terpasang di komputer ini, dan apakah ia sedang menjalankan sesuatu.
use portable_pty::{CommandBuilder, MasterPty};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Shell {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub program: PathBuf,
    #[serde(skip)]
    pub args: Vec<String>,
}

/// Semua shell; yang pertama adalah bawaan sistem.
#[cfg(unix)]
pub fn all() -> Vec<Shell> {
    let mine = std::env::var("SHELL").unwrap_or_default();
    let list = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let mut out: Vec<Shell> = vec![];
    for path in std::iter::once(mine.as_str()).chain(list.lines().map(str::trim)).chain(["/bin/zsh", "/bin/bash", "/bin/sh"]) {
        let path = PathBuf::from(path);
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        // tmux dan kawan-kawannya kadang ikut terdaftar, tetapi bukan shell.
        if !path.is_absolute() || !path.exists() || !name.ends_with("sh") || name.starts_with("git-") || out.iter().any(|s| s.id == name) {
            continue;
        }
        // Shell login membaca ~/.zprofile dan kawan-kawannya, sama seperti Terminal di Mac.
        out.push(Shell { id: name.clone(), name, program: path, args: vec!["-l".into()] });
    }
    out
}

#[cfg(windows)]
pub fn all() -> Vec<Shell> {
    let dir = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let programs = dir("ProgramFiles");
    let system = dir("SystemRoot").join("System32");
    let on_path = |exe: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).map(|d| d.join(exe)).find(|p| p.is_file());
    let mut out = vec![];
    let mut add = |id: &str, name: &str, program: Option<PathBuf>, args: &[&str]| {
        if let Some(program) = program.filter(|p| p.is_file()) {
            out.push(Shell { id: id.into(), name: name.into(), program, args: args.iter().map(|a| (*a).into()).collect() });
        }
    };
    let seven = programs.join("PowerShell").join("7").join("pwsh.exe");
    add("pwsh", "PowerShell 7", if seven.is_file() { Some(seven) } else { on_path("pwsh.exe") }, &["-NoLogo"]);
    add("powershell", "Windows PowerShell", Some(system.join("WindowsPowerShell").join("v1.0").join("powershell.exe")), &["-NoLogo"]);
    add("cmd", "Command Prompt", Some(system.join("cmd.exe")), &[]);
    add("git-bash", "Git Bash", Some(programs.join("Git").join("bin").join("bash.exe")), &["-i", "-l"]);
    for name in linux() {
        add(&format!("wsl-{name}"), &name, Some(system.join("wsl.exe")), &["-d", &name, "--cd", "~"]);
    }
    out
}

/// Distro Linux yang terpasang lewat WSL.
#[cfg(windows)]
fn linux() -> Vec<String> {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW};
    use windows::core::{PCWSTR, PWSTR, w};
    let mut out = vec![];
    let mut root = HKEY::default();
    // SAFETY: semua penyangga hidup selama pemanggilan, dan ukurannya dikirim dalam satuan yang diminta tiap fungsi.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Lxss"), None, KEY_READ, &mut root).is_err() {
            return out;
        }
        for i in 0..32 {
            let mut key = [0u16; 128];
            let mut len = key.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(key.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            let mut value = [0u16; 128];
            let mut size = size_of_val(&value) as u32;
            if RegGetValueW(root, PCWSTR(key.as_ptr()), w!("DistributionName"), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr().cast()), Some(&mut size)).is_ok() {
                let name = String::from_utf16_lossy(&value).trim_end_matches('\0').to_string();
                // Milik Docker sendiri, tidak punya shell untuk dipakai.
                if !name.is_empty() && !name.starts_with("docker-desktop") {
                    out.push(name);
                }
            }
        }
        let _ = RegCloseKey(root);
    }
    out
}

pub fn known(id: &str) -> bool {
    id.is_empty() || (id.len() <= 140 && !id.chars().any(char::is_control))
}

pub fn find(id: &str) -> Shell {
    let mut all = all();
    let at = all.iter().position(|s| s.id == id).unwrap_or(0);
    if all.is_empty() {
        let program = PathBuf::from(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" });
        return Shell { id: "sh".into(), name: "Terminal".into(), program, args: vec![] };
    }
    all.swap_remove(at)
}

/// Perintah untuk menjalankan shell di `dir`, atau di folder rumah bila folder itu tidak ada.
pub fn command(shell: &Shell, dir: Option<&Path>) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(&shell.program);
    let linux = shell.id.starts_with("wsl-");
    if linux {
        // `--cd` menerima folder Linux maupun folder Windows.
        let start = dir.map_or("~".into(), |d| d.to_string_lossy().into_owned());
        cmd.args(shell.args.iter().map(|a| if a == "~" { &start } else { a }));
    } else {
        cmd.args(&shell.args);
        if let Some(d) = dir.filter(|d| d.is_absolute() && d.is_dir()) {
            cmd.cwd(d);
        }
    }
    if cfg!(windows) {
        report(shell, &mut cmd);
    }
    cmd
}

/// Windows tidak bisa ditanya sebuah shell sedang di folder mana, jadi shell-nya diminta menyebutkannya tiap kali
/// menampilkan prompt, dengan kode yang sama dengan yang dipakai Windows Terminal (OSC 9;9).
fn report(shell: &Shell, cmd: &mut CommandBuilder) {
    const BASH: &str = r#"printf '\033]9;9;%s\033\\' "$(pwd -W 2>/dev/null || pwd)""#;
    match shell.id.as_str() {
        "cmd" => {
            let own = std::env::var("PROMPT").unwrap_or_else(|_| "$P$G".into());
            cmd.env("PROMPT", format!("$e]9;9;$P$e\\{own}"));
        }
        // Prompt milik pengguna dipanggil lebih dulu, supaya ia masih melihat hasil perintah terakhir.
        "pwsh" | "powershell" => cmd.args([
            "-NoExit",
            "-Command",
            "$global:LavoraPrompt = $function:prompt; function global:prompt { $p = (& $global:LavoraPrompt) -join ''; $l = $ExecutionContext.SessionState.Path.CurrentLocation; if ($l.Provider.Name -eq 'FileSystem') { $e = [char]27; $p = $e + ']9;9;' + $l.ProviderPath + $e + '\\' + $p }; $p }",
        ]),
        "git-bash" => {
            cmd.env("PROMPT_COMMAND", BASH);
            // Tanpa ini bash selalu pindah ke folder rumah.
            cmd.env("CHERE_INVOKING", "1");
        }
        _ => {
            cmd.env("PROMPT_COMMAND", BASH);
            let own = std::env::var("WSLENV").map_or(String::new(), |v| v + ":");
            cmd.env("WSLENV", own + "PROMPT_COMMAND");
        }
    }
}

/// Folder yang disebutkan shell. Folder jaringan diabaikan: memeriksanya saja sudah mengirim nama akun ke komputer lain.
pub fn told(text: &str) -> Option<PathBuf> {
    let text = text.trim_matches('"');
    let drive = matches!(text.as_bytes(), [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic());
    let linux = text.starts_with('/') && !text.starts_with("//");
    (text.len() < 2000 && !text.chars().any(char::is_control) && (drive || linux)).then(|| text.into())
}

/// Folder tempat proses ini sedang berada.
#[cfg(target_os = "linux")]
pub fn folder(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "macos")]
pub fn folder(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    // SAFETY: struktur ini hanya berisi angka, dan ukurannya dikirim bersama penunjuknya.
    let (info, n, size) = unsafe {
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = size_of_val(&info) as i32;
        let n = libc::proc_pidinfo(pid as i32, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size);
        (info, n, size)
    };
    let path: Vec<u8> = info.pvi_cdir.vip_path.as_flattened().iter().map(|c| *c as u8).take_while(|b| *b != 0).collect();
    (n == size && !path.is_empty()).then(|| std::ffi::OsString::from_vec(path).into())
}

#[cfg(windows)]
pub fn folder(_: u32) -> Option<PathBuf> {
    None
}

/// Ada program lain yang sedang berjalan di depan shell-nya.
#[cfg(unix)]
pub fn busy(master: &(dyn MasterPty + Send), pid: Option<u32>) -> bool {
    master.process_group_leader().zip(pid).is_some_and(|(front, shell)| front != shell as i32)
}

#[cfg(windows)]
pub fn busy(_: &(dyn MasterPty + Send), pid: Option<u32>) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let Some(pid) = pid else { return false };
    let mut found = false;
    // SAFETY: `dwSize` diisi sebelum dipakai, dan gagangnya ditutup di akhir.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut p).is_ok();
        while more {
            let name = String::from_utf16_lossy(&p.szExeFile);
            found |= p.th32ParentProcessID == pid && !name.to_lowercase().starts_with("conhost.exe");
            more = Process32NextW(list, &mut p).is_ok();
        }
        let _ = CloseHandle(list);
    }
    found
}
