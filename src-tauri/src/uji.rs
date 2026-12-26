//! Pintu uji otomatis: satu baris JSON masuk, satu baris JSON keluar. Hanya ada pada build dengan fitur `uji`.
use crate::inti::{Inti, Win, post};
use crate::{commands, menu, native};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use tauri::Manager;

type Answer = Box<dyn FnOnce(bool) + Send>;
thread_local!(static QUESTION: RefCell<Option<(Value, Answer)>> = const { RefCell::new(None) });

/// Dialog milik sistem hanya bisa dijawab dengan tetikus sungguhan di Mac dan Windows, jadi selama uji pertanyaannya
/// dititipkan di sini. LAVORA_UJI_DIALOG menampilkan dialog aslinya.
pub fn question(title: &str, text: &str, then: Answer) -> Option<Answer> {
    if std::env::var_os("LAVORA_UJI_DIALOG").is_some() {
        return Some(then);
    }
    QUESTION.set(Some((json!({ "title": title, "text": text }), then)));
    None
}

pub fn start() {
    let Ok(port) = std::env::var("LAVORA_UJI_PORT") else { return };
    let Ok(server) = TcpListener::bind(format!("127.0.0.1:{port}")) else { return };
    std::thread::spawn(move || {
        for c in server.incoming().flatten() {
            std::thread::spawn(move || serve(c));
        }
    });
}

fn serve(c: TcpStream) {
    let Ok(mut out) = c.try_clone() else { return };
    for line in BufReader::new(c).lines().map_while(Result::ok) {
        let ask: Value = serde_json::from_str(&line).unwrap_or_default();
        let (tx, rx) = channel();
        post(move |l| answer(l, &ask, tx));
        let reply = rx.recv_timeout(Duration::from_secs(12)).unwrap_or_else(|_| json!({ "error": "tidak ada balasan" }));
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

fn answer(l: &mut Inti, q: &Value, tx: Sender<Value>) {
    let win = q["win"].as_u64().map_or(l.last_window().unwrap_or(0), |w| w as u32);
    let text = q["arg"].as_str().unwrap_or_default();
    let out = match q["op"].as_str().unwrap_or_default() {
        "eval" => match l.app.webviews().get(q["label"].as_str().unwrap_or_default()) {
            Some(v) => {
                let _ = v.eval_with_callback(text, move |r| drop(tx.send(json!({ "ok": serde_json::from_str::<Value>(&r).unwrap_or(Value::Null) }))));
                return;
            }
            None => json!({ "error": "webview tidak ada" }),
        },
        "state" => json!({ "ok": l.state(win) }),
        "windows" => json!({ "ok": l.windows.iter().map(|w| w.id).collect::<Vec<_>>() }),
        "views" => json!({ "ok": views(l) }),
        "question" => json!({ "ok": QUESTION.with_borrow(|q| q.as_ref().map(|q| q.0.clone())) }),
        "answer" => {
            let open = QUESTION.take();
            let found = open.is_some();
            if let Some((_, then)) = open {
                then(q["arg"] == true);
            }
            json!({ "ok": found })
        }
        "gestures" => json!({ "ok": l.app.webviews().values().map(|v| (v.label().to_string(), json!(native::gestures(v)))).collect::<serde_json::Map<_, _>>() }),
        // Jari di papan sentuh atau layar sentuh, ditiru sedekat mungkin dengan yang asli.
        "gesture" => match l.win(win).and_then(Win::current).and_then(|t| t.web.as_ref()) {
            Some(v) => json!({ "ok": native::gesture(v, text) }),
            None => json!({ "error": "tidak ada situs" }),
        },
        // Situs yang sudah diizinkan menampilkan notifikasi, tanpa melewati pertanyaannya.
        #[cfg(not(windows))]
        "notice-allow" => {
            let _ = l.db.save_permission(&native::Permission { kind: crate::tanya::NOTICE, origin: text.into(), allowed: true });
            l.spread_notices();
            json!({ "ok": true })
        }
        #[cfg(windows)]
        "notice-allow" => {
            if let Some(w) = l.win(win) {
                native::allow_permission(&w.shell, 4, text, Box::new(move |()| drop(tx.send(json!({ "ok": true })))));
            }
            return;
        }
        #[cfg(not(windows))]
        "notices" => {
            native::notices(Box::new(move |all| drop(tx.send(json!({ "ok": all })))));
            return;
        }
        #[cfg(not(windows))]
        "notice-click" => {
            let title = text.to_string();
            native::notices(Box::new(move |all| {
                let key = all.into_iter().find(|n| n.title == title).map(|n| n.key);
                key.iter().for_each(|k| crate::notifikasi::clicked(k));
                let _ = tx.send(json!({ "ok": key.is_some() }));
            }));
            return;
        }
        "command" => {
            commands::run(l, win, text);
            json!({ "ok": true })
        }
        // Keluar lewat Dock, yang tidak melewati menu Lavora. Seperti aslinya, perintahnya datang di sela pekerjaan Tao.
        #[cfg(target_os = "macos")]
        "terminate" => {
            use objc2::{MainThreadMarker, msg_send, runtime::AnyObject, sel};
            if let Some(app) = MainThreadMarker::new().map(objc2_app_kit::NSApplication::sharedApplication) {
                // SAFETY: `terminate:` menerima pengirim apa pun, juga yang kosong.
                let () = unsafe { msg_send![&app, performSelector: sel!(terminate:), withObject: None::<&AnyObject>, afterDelay: 0.0f64] };
            }
            json!({ "ok": true })
        }
        "menu" => {
            menu::clicked(l, text);
            json!({ "ok": true })
        }
        _ => json!({ "error": "tidak dikenal" }),
    };
    let _ = tx.send(out);
}

fn views(l: &Inti) -> Vec<Value> {
    l.app.webviews()
        .values()
        .map(|v| {
            let (p, s) = (v.position().unwrap_or_default(), v.size().unwrap_or_default());
            json!({ "label": v.label(), "url": v.url().map(|u| u.to_string()).unwrap_or_default(), "x": p.x, "y": p.y, "w": s.width, "h": s.height, "shown": l.windows.iter().any(|w| w.shows(v.label())) })
        })
        .collect()
}
