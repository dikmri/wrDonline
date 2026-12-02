//! サーバーとのやりとり。どちらも「送る口」と「受け取る口」を持つだけなので、ゲームの側は
//! オンラインか一人用かを気にしない。
//!
//! - オンライン: WebSocket（ws:// か wss://）。別のスレッドで送受信する
//! - 一人用: サーバーと同じ `World` を別のスレッドで動かす（通信なし）

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use wrd_server::{FileStore, World};
use wrd_shared::proto::{decode, encode, C2S, S2C};
use wrd_shared::TICK_DT;

/// 届いた時に画面を起こす合図（kargui の Waker か、試験では何もしない）
pub type Waker = Box<dyn Fn() + Send + 'static>;

pub struct Conn {
    pub tx: Sender<C2S>,
    pub rx: Receiver<Result<S2C, String>>,
}

impl Conn {
    pub fn send(&self, m: C2S) {
        let _ = self.tx.send(m);
    }
}

/// サーバーへつなぐ（終わるまで待たない。結果は rx に来る）。
pub fn connect(url: &str, hello: C2S, waker: Waker) -> Conn {
    let (tx, out_rx) = mpsc::channel::<C2S>();
    let (in_tx, rx) = mpsc::channel::<Result<S2C, String>>();
    let url = url.to_string();
    std::thread::Builder::new()
        .name("net".into())
        .spawn(move || {
            let res = tungstenite::connect(url.as_str());
            let (mut ws, _) = match res {
                Ok(v) => v,
                Err(e) => {
                    let _ = in_tx.send(Err(format!("つながらない: {e}")));
                    waker();
                    return;
                }
            };
            // 読むのを少しだけ待つ形にして、送るのと交互に回す
            match ws.get_mut() {
                tungstenite::stream::MaybeTlsStream::Plain(s) => {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(4)));
                    let _ = s.set_nodelay(true);
                }
                tungstenite::stream::MaybeTlsStream::Rustls(s) => {
                    let _ = s.get_mut().set_read_timeout(Some(Duration::from_millis(4)));
                    let _ = s.get_mut().set_nodelay(true);
                }
                _ => {}
            }
            let _ = ws.send(tungstenite::Message::Binary(encode(&hello).into()));
            let mut last_ping = Instant::now();
            loop {
                let mut sent = false;
                while let Ok(m) = out_rx.try_recv() {
                    if ws.write(tungstenite::Message::Binary(encode(&m).into())).is_err() {
                        let _ = in_tx.send(Err("切れた".into()));
                        waker();
                        return;
                    }
                    sent = true;
                }
                if sent {
                    let _ = ws.flush();
                }
                if last_ping.elapsed() > Duration::from_secs(15) {
                    last_ping = Instant::now();
                    let _ = ws.send(tungstenite::Message::Ping(Vec::new().into()));
                }
                match ws.read() {
                    Ok(tungstenite::Message::Binary(b)) => {
                        if let Some(m) = decode::<S2C>(&b) {
                            let _ = in_tx.send(Ok(m));
                            waker();
                        }
                    }
                    Ok(tungstenite::Message::Close(_)) => {
                        let _ = in_tx.send(Err("サーバーが切った".into()));
                        waker();
                        return;
                    }
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(e) => {
                        let _ = in_tx.send(Err(format!("切れた: {e}")));
                        waker();
                        return;
                    }
                }
                // ゲームが閉じたら終わる
                if let Err(mpsc::TryRecvError::Disconnected) = out_rx.try_recv().map(|m| {
                    let _ = ws.send(tungstenite::Message::Binary(encode(&m).into()));
                }) {
                    let _ = ws.close(None);
                    return;
                }
            }
        })
        .unwrap();
    Conn { tx, rx }
}

/// 一人用。サーバーと同じ World を動かす（保存は ./saves-solo）。
pub fn solo(hello: C2S, seed: u64, waker: Waker, persist: bool) -> Conn {
    let (tx, out_rx) = mpsc::channel::<C2S>();
    let (in_tx, rx) = mpsc::channel::<Result<S2C, String>>();
    std::thread::Builder::new()
        .name("solo-world".into())
        .spawn(move || {
            let dir = std::env::var("WRD_SAVE_DIR").unwrap_or_else(|_| "saves-solo".into());
            let store: Box<dyn wrd_server::Store> = if persist { Box::new(FileStore(dir.into())) } else { Box::new(wrd_server::NoStore) };
            let mut w = World::new(seed, store);
            w.cheats = true;
            let id = match w.join(&hello) {
                Ok(id) => id,
                Err(e) => {
                    let _ = in_tx.send(Ok(S2C::Rejected { reason: e }));
                    waker();
                    return;
                }
            };
            let step = Duration::from_secs_f32(TICK_DT);
            let mut next = Instant::now();
            loop {
                loop {
                    match out_rx.try_recv() {
                        Ok(m) => w.handle(id, m),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            w.leave(id);
                            return;
                        }
                    }
                }
                w.tick();
                for (_, msgs) in w.take_outgoing() {
                    for m in msgs {
                        let _ = in_tx.send(Ok(m));
                    }
                }
                waker();
                next += step;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
        })
        .unwrap();
    Conn { tx, rx }
}
