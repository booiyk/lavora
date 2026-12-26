use crate::settings::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub icon: Option<String>,
    pub group: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindow {
    pub bounds: Option<Bounds>,
    pub maximized: bool,
    pub active: Option<usize>,
    pub tabs: Vec<SavedTab>,
    pub folded: Vec<String>,
    /// Dua tab yang berdampingan, menurut urutannya di `tabs`, dan pembagian lebarnya.
    pub pair: Option<(usize, usize, f64)>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    windows: Vec<SavedWindow>,
    offered: Vec<SavedTab>,
}

pub struct Session {
    file: PathBuf,
    previous: Vec<SavedWindow>,
    /// Jendela sedang menutup satu per satu; jangan timpa sesi dengan daftar yang makin kosong.
    pub frozen: bool,
    pub dirty: bool,
}

impl Session {
    pub fn open(file: PathBuf) -> Self {
        let data: File = read_json(&file).unwrap_or_default();
        let mut s = Self { file, previous: data.windows, frozen: false, dirty: false };
        // Tawaran sesi lalu yang belum dijawab tetap berlaku bila sesi terakhir kosong.
        if s.offered().is_empty() && !data.offered.is_empty() {
            match s.previous.first_mut() {
                Some(w) => w.tabs.extend(data.offered),
                None => s.previous.push(SavedWindow { tabs: data.offered, ..Default::default() }),
            }
        }
        s
    }

    pub fn previous(&self) -> &[SavedWindow] {
        &self.previous
    }

    /// Tab dari sesi terakhir yang bisa ditawarkan di halaman tab baru.
    pub fn offered(&self) -> Vec<SavedTab> {
        self.previous.iter().flat_map(|w| &w.tabs).filter(|t| !t.pinned).cloned().collect()
    }

    pub fn take_offered(&mut self) -> Vec<SavedTab> {
        let tabs = self.offered();
        self.previous.clear();
        self.dirty = true;
        tabs
    }

    pub fn save(&mut self, windows: Vec<SavedWindow>) {
        self.dirty = false;
        write_json(&self.file, &File { windows, offered: self.offered() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tawaran_bertahan_sampai_dijawab() {
        let f = std::env::temp_dir().join(format!("lavora-sesi-{}.json", std::process::id()));
        let tab = |u: &str, pinned| SavedTab { url: u.into(), pinned, ..Default::default() };
        let win = |tabs| SavedWindow { tabs, ..Default::default() };
        Session::open(f.clone()).save(vec![win(vec![tab("a", true), tab("b", false)])]);

        // Dibuka lalu ditutup tanpa menjelajah: tawarannya tidak hilang.
        let mut s = Session::open(f.clone());
        assert_eq!(s.offered(), [tab("b", false)]);
        s.save(vec![win(vec![tab("a", true)])]);
        let mut s = Session::open(f.clone());
        assert_eq!(s.offered(), [tab("b", false)]);
        assert_eq!(s.take_offered().len(), 1);
        s.save(vec![]);
        assert!(Session::open(f.clone()).offered().is_empty());
        std::fs::remove_file(f).unwrap();
    }
}
