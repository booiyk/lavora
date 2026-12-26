//! Pintu uji otomatis: satu baris JSON masuk, satu baris JSON keluar. Hanya ada pada build dengan fitur `uji`.
use crate::inti::{Inti, post};
use crate::{commands, menu};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use tauri::Manager;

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
        "command" => {
            commands::run(l, win, text);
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
