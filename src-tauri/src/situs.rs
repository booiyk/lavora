//! Menghapus yang tersimpan tentang satu situs saja: cookie, data, izin, dan ukuran halamannya.
use crate::hemat::Rest;
use crate::inti::{Inti, Win, post};
use crate::native::{self, Trail};
use crate::urls::{host_of, origin_of, within};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

impl Inti {
    /// Nama situs yang menaungi tab ini, misalnya google.com untuk mail.google.com.
    /// Jendela privat tidak menawarkannya, karena datanya hilang sendiri saat ditutup.
    pub fn site_name(&self, win: u32, tx: oneshot::Sender<Value>) {
        if let Some(t) = self.win(win).filter(|w| !w.secret).and_then(Win::current)
            && let Some(v) = &t.web
        {
            native::site_of(v, &t.url, Box::new(move |site| drop(tx.send(json!(site)))));
        }
    }

    pub fn forget_site(&mut self, win: u32, site: String) {
        if !self.win(win).filter(|w| !w.secret).and_then(Win::current).is_some_and(|t| within(&host_of(&t.url), &site)) {
            return;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        for t in self.tabs_of(&site) {
            t.rest = None::<Rest>;
            if let Some(v) = &t.web {
                let (tx, id) = (tx.clone(), t.id);
                native::trail(v, Box::new(move |trail| drop(tx.send((id, trail)))));
            }
        }
        drop(tx);
        tauri::async_runtime::spawn(async move {
            let mut trails = vec![];
            // Halaman yang macet tidak menjawab; riwayatnya tidak ditunggu.
            let all = async {
                while let Some(t) = rx.recv().await {
                    trails.push(t);
                }
            };
            let _ = tokio::time::timeout(Duration::from_secs(2), all).await;
            post(move |l| l.forget_closed(win, site, trails));
        });
    }

    fn tabs_of(&mut self, site: &str) -> impl Iterator<Item = &mut crate::inti::Tab> {
        self.windows.iter_mut().filter(|w| !w.secret).flat_map(|w| &mut w.tabs).filter(move |t| within(&host_of(&t.url), site))
    }

    /// Semua halamannya ditutup dulu, karena halaman yang masih hidup bisa menulis datanya lagi.
    fn forget_closed(&mut self, win: u32, site: String, trails: Vec<(u32, Trail)>) {
        let mut origins = self.db.origins(&site).unwrap_or_default();
        for (id, trail) in trails {
            origins.extend(trail.back.iter().chain(&trail.forward).filter(|u| within(&host_of(u), &site)).filter_map(|u| origin_of(u)));
            if let Some(t) = self.tabs_of(&site).find(|t| t.id == id) {
                t.remember(trail);
            }
        }
        origins.extend(self.tabs_of(&site).filter_map(|t| origin_of(&t.url)));
        origins.sort();
        origins.dedup();
        for id in self.tabs_of(&site).map(|t| t.id).collect::<Vec<_>>() {
            self.unload(self.home(win, id), id);
        }
        let Some(shell) = self.win(win).or(self.windows.first()).map(|w| w.shell.clone()) else { return };
        native::forget_site(&shell, &site.clone(), origins, Box::new(move |()| post(move |l| l.site_forgotten(win, &site))));
    }

    fn site_forgotten(&mut self, win: u32, site: &str) {
        let _ = self.db.forget_site(site);
        #[cfg(windows)]
        self.forget_permissions(win, site);
        #[cfg(not(windows))]
        self.spread_notices();
        self.tabs_of(site).for_each(|t| t.zoom = 1.0);
        for w in self.windows.iter().filter(|w| !w.secret).map(|w| w.id).collect::<Vec<_>>() {
            let shown: Vec<u32> = self.win(w).iter().flat_map(|w| [w.current(), w.partner()]).flatten().filter(|t| t.asleep()).map(|t| t.id).collect();
            for id in shown {
                self.wake(w, id);
            }
            if let Some(w) = self.win_mut(w) {
                w.layout();
            }
        }
        self.toast(win, "check", &format!("Data {site} sudah dihapus"), None);
        self.everywhere();
    }
    /// Di Windows izin disimpan oleh WebView2.
    #[cfg(windows)]
    fn forget_permissions(&self, win: u32, site: &str) {
        let Some(shell) = self.win(win).map(|w| w.shell.clone()) else { return };
        let site = site.to_string();
        native::permissions(
            &shell.clone(),
            Box::new(move |all| {
                for p in all.into_iter().filter(|p| within(&host_of(&p.origin), &site)) {
                    native::forget_permission(&shell, p.kind, &p.origin, Box::new(|()| post(|l| l.refresh_pages())));
                }
            }),
        );
    }
}
