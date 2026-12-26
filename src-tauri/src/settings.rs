use crate::keys::{self, Changes};
use crate::urls::{Engine, is_engine};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const SIDE_MIN: u32 = 220;
pub const SIDE_MAX: u32 = 420;
pub const TERMINAL_MIN: u8 = 9;
pub const TERMINAL_MAX: u8 = 28;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub onboarded: bool,
    pub engine: String,
    /// system, light, atau dark
    pub theme: String,
    /// 'ikuti-jam' atau id foto; id yang tidak dikenal diperlakukan sebagai 'ikuti-jam' oleh antarmuka.
    pub scene: String,
    /// start (halaman tab baru) atau restore (tab terakhir)
    pub startup: String,
    pub auto_update: bool,
    /// Situs yang disembunyikan dari halaman tab baru.
    pub hidden_sites: Vec<String>,
    pub side_width: u32,
    pub bookmarks_open: bool,
    pub open_folders: Vec<String>,
    /// otomatis, hemat, atau mati (tab tidak pernah ditidurkan)
    pub memory: String,
    /// Situs yang tabnya tidak pernah ditidurkan.
    pub awake_sites: Vec<String>,
    pub block_ads: bool,
    /// Situs yang iklannya tidak diblokir.
    pub allowed_sites: Vec<String>,
    /// Windows: peringatan situs berbahaya dari SmartScreen.
    pub warn_unsafe: bool,
    /// Tawarkan menyimpan kata sandi: oleh WebView2 di Windows, oleh sandi.rs di Mac.
    pub passwords: bool,
    /// Situs yang kata sandinya tidak pernah ditawarkan untuk disimpan.
    pub never_save: Vec<String>,
    /// Kosong berarti folder unduhan sistem.
    pub download_dir: String,
    /// Bilah sisi hanya menampilkan ikon.
    pub compact: bool,
    /// Alamat http dicoba lewat https dulu.
    pub https_only: bool,
    pub spellcheck: bool,
    /// Mesin pencari tambahan milik pengguna.
    pub engines: Vec<Engine>,
    /// Pintasan yang diganti pengguna: perintah dan tombolnya.
    pub keys: Changes,
    /// Bahasa tujuan terjemahan.
    pub translate_to: String,
    /// Shell untuk terminal baru; kosong berarti bawaan sistem.
    pub terminal_shell: String,
    /// Ukuran huruf di terminal.
    pub terminal_size: u8,
    /// Nama font terminal; kosong berarti bawaan sistem.
    pub terminal_font: String,
    /// Susunan warna terminal; daftarnya di ui/shared/konsol.ts, dan yang tidak dikenal dianggap bawaan.
    pub terminal_colors: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            engine: "google".into(),
            theme: "system".into(),
            scene: "ikuti-jam".into(),
            startup: "start".into(),
            auto_update: true,
            hidden_sites: vec![],
            side_width: 268,
            bookmarks_open: true,
            open_folders: vec![],
            memory: "otomatis".into(),
            awake_sites: vec![],
            block_ads: true,
            allowed_sites: vec![],
            warn_unsafe: true,
            passwords: true,
            never_save: vec![],
            download_dir: String::new(),
            compact: false,
            https_only: false,
            spellcheck: true,
            engines: vec![],
            keys: Changes::new(),
            translate_to: "id".into(),
            terminal_shell: String::new(),
            terminal_size: 13,
            terminal_font: String::new(),
            terminal_colors: "lavora".into(),
        }
    }
}

impl Settings {
    pub fn options(&self) -> crate::native::Options {
        crate::native::Options { block: self.block_ads, allowed: self.allowed_sites.clone(), warn_unsafe: self.warn_unsafe, passwords: self.passwords, spelling: self.spellcheck }
    }

    fn valid(&self) -> bool {
        is_engine(&self.engine, &self.engines)
            && self.engines.len() <= 30
            && self.engines.iter().all(Engine::valid)
            && keys::valid(&self.keys)
            && (2..=6).contains(&self.translate_to.len())
            && self.translate_to.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            && crate::terminal::known(&self.terminal_shell)
            && (TERMINAL_MIN..=TERMINAL_MAX).contains(&self.terminal_size)
            && self.terminal_font.chars().count() <= 60
            && self.terminal_font.chars().all(|c| c.is_alphanumeric() || " -_.+()".contains(c))
            && (1..=24).contains(&self.terminal_colors.len())
            && self.terminal_colors.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
            && ["system", "light", "dark"].contains(&self.theme.as_str())
            && ["otomatis", "hemat", "mati"].contains(&self.memory.as_str())
            && ["start", "restore"].contains(&self.startup.as_str())
            && self.scene.len() < 40
            && (SIDE_MIN..=SIDE_MAX).contains(&self.side_width)
    }

    /// Terapkan tiap kunci yang sah; kunci asing dan nilai yang rusak diabaikan.
    pub fn patched(&self, patch: &Value) -> Self {
        let mut now = self.clone();
        // Mesin pencari buatan pengguna harus dikenal dulu sebelum bisa dipilih.
        let none = Map::new();
        let patch = patch.as_object().unwrap_or(&none);
        for (k, v) in patch.iter().filter(|(k, _)| *k == "engines").chain(patch.iter().filter(|(k, _)| *k != "engines")) {
            let Ok(Value::Object(mut all)) = serde_json::to_value(&now) else { continue };
            all.insert(k.clone(), v.clone());
            // Menghapus mesin yang sedang dipakai mengembalikan pilihannya ke bawaan.
            if k == "engines" && !v.as_array().is_some_and(|l| l.iter().any(|e| e["id"] == all["engine"])) && now.engine.starts_with("sendiri-") {
                all.insert("engine".into(), "google".into());
            }
            if let Ok(next) = serde_json::from_value::<Self>(Value::Object(all))
                && next.valid()
            {
                now = next;
            }
        }
        now
    }
}

pub struct Store {
    file: PathBuf,
    pub value: Settings,
}

impl Store {
    pub fn open(file: PathBuf) -> Self {
        let value = Settings::default().patched(&read_json(&file).unwrap_or_default());
        Self { file, value }
    }

    pub fn update(&mut self, patch: &Value) {
        self.value = self.value.patched(patch);
        write_json(&self.file, &self.value);
    }
}

pub fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Tulis ke berkas sementara lalu ganti namanya, supaya mati listrik tidak meninggalkan berkas setengah jadi.
pub fn write_json(file: &Path, value: &impl Serialize) {
    let tmp = file.with_extension("tmp");
    let done = serde_json::to_vec(value).map_err(std::io::Error::other).and_then(|b| std::fs::write(&tmp, b)).and_then(|()| std::fs::rename(&tmp, file));
    if let Err(e) = done {
        eprintln!("gagal menulis {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nilai_rusak_diabaikan() {
        let s = Settings::default().patched(&json!({
            "engine": "yahoo", "theme": "dark", "sideWidth": 9000, "autoUpdate": "ya", "asing": 1, "hiddenSites": ["a.id"], "startup": 3, "terminalFont": "x\"; }", "terminalColors": ""
        }));
        assert_eq!(s, Settings { theme: "dark".into(), hidden_sites: vec!["a.id".into()], ..Settings::default() });
        assert_eq!(s.patched(&json!(null)), s);
    }

    #[test]
    fn mesin_dan_pintasan_sendiri() {
        let mine = json!([{ "id": "sendiri-1", "name": "KBBI", "url": "https://kbbi.web.id/%s", "key": "kb" }]);
        let s = Settings::default().patched(&json!({ "engine": "sendiri-1", "engines": mine, "keys": { "cetak": "Ctrl+Alt+Q", "asing": "" } }));
        assert_eq!((s.engine.as_str(), s.engines.len(), s.keys.len()), ("sendiri-1", 1, 0));
        assert_eq!(s.patched(&json!({ "engines": [] })).engine, "google", "mesin yang dihapus tidak lagi dipakai");
    }

    #[test]
    fn berkas_rusak_kembali_ke_bawaan() {
        let f = std::env::temp_dir().join(format!("lavora-uji-{}.json", std::process::id()));
        std::fs::write(&f, "{rusak").unwrap();
        let mut s = Store::open(f.clone());
        assert_eq!(s.value, Settings::default());
        s.update(&json!({ "theme": "light" }));
        assert_eq!(Store::open(f.clone()).value.theme, "light");
        std::fs::remove_file(f).unwrap();
    }
}
