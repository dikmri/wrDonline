//! wrD Online のサーバー。
//!
//! 1 つのポートで、WebSocket（ゲームの通信）と普通の HTTP（無料ホストの死活確認用）の両方を受ける。
//! 無料のホスト（Render・Koyeb・Fly.io など）は HTTP(S) の 1 ポートしか開けないことが多いので、
//! この形にしておくとどこへでも置ける。TLS はホスト側が付けてくれる（wss://）。
//!
//! 環境変数:
//! - `PORT`（既定 8080）: 待ち受けるポート（多くのホストがこの名前で渡してくる）
//! - `WRD_SEED`（既定 20261202）: 世界の種
//! - `WRD_SAVE_DIR`（既定 ./saves）: キャラクターを保存する場所

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use wrd_server::{FileStore, World};
use wrd_shared::proto::{decode, encode, C2S, S2C};
use wrd_shared::TICK_HZ;

enum In {
    Join { conn: u64, hello: C2S, tx: mpsc::UnboundedSender<Vec<u8>> },
    Msg { conn: u64, msg: C2S },
    Leave { conn: u64 },
}

fn log(s: &str) {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    println!("{t} {s}");
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let seed: u64 = std::env::var("WRD_SEED").ok().and_then(|p| p.parse().ok()).unwrap_or(20261202);
    let save_dir = std::env::var("WRD_SAVE_DIR").unwrap_or_else(|_| "saves".into());
    let listener = TcpListener::bind(("0.0.0.0", port)).await.expect("bind");
    log(&format!("wrD Online server: port={port} seed={seed} saves={save_dir}"));

    let (in_tx, in_rx) = mpsc::unbounded_channel::<In>();
    let online = Arc::new(AtomicUsize::new(0));
    tokio::spawn(game_loop(seed, save_dir, in_rx, online.clone()));

    let mut next_conn = 0u64;
    loop {
        let Ok((stream, addr)) = listener.accept().await else { continue };
        let _ = stream.set_nodelay(true);
        next_conn += 1;
        let conn = next_conn;
        let in_tx = in_tx.clone();
        let online = online.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_conn(conn, stream, in_tx, online).await {
                log(&format!("conn {conn} {addr}: {e}"));
            }
        });
    }
}

async fn handle_conn(conn: u64, stream: TcpStream, in_tx: mpsc::UnboundedSender<In>, online: Arc<AtomicUsize>) -> Result<(), String> {
    // 最初の数バイトを覗いて、WebSocket への切り替えか普通の HTTP かを見分ける
    let mut buf = [0u8; 2048];
    let n = tokio::time::timeout(Duration::from_secs(10), stream.peek(&mut buf)).await.map_err(|_| "timeout")?.map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
    if !head.contains("upgrade: websocket") {
        let mut stream = stream;
        let body = format!("wrD Online server OK\nplayers online: {}\n", online.load(Ordering::Relaxed));
        let resp = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\naccess-control-allow-origin: *\r\nconnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        return Ok(());
    }
    let ws = tokio_tungstenite::accept_async(stream).await.map_err(|e| e.to_string())?;
    let (mut sink, mut source) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    // 送る係
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if sink.send(Message::Binary(b.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let mut joined = false;
    let mut tx_opt = Some(tx);
    // 受ける係（ここ）
    loop {
        let next = tokio::time::timeout(Duration::from_secs(60), source.next()).await;
        let Ok(Some(Ok(m))) = next else { break };
        let bytes = match m {
            Message::Binary(b) => b.to_vec(),
            Message::Close(_) => break,
            _ => continue,
        };
        if bytes.len() > 4096 {
            break;
        }
        let Some(msg) = decode::<C2S>(&bytes) else { continue };
        if !joined {
            if let C2S::Hello { .. } = msg
                && let Some(tx) = tx_opt.take()
            {
                joined = true;
                online.fetch_add(1, Ordering::Relaxed);
                let _ = in_tx.send(In::Join { conn, hello: msg, tx });
            }
            continue;
        }
        let _ = in_tx.send(In::Msg { conn, msg });
    }
    if joined {
        online.fetch_sub(1, Ordering::Relaxed);
        let _ = in_tx.send(In::Leave { conn });
    }
    drop(tx_opt);
    writer.abort();
    Ok(())
}

async fn game_loop(seed: u64, save_dir: String, mut rx: mpsc::UnboundedReceiver<In>, _online: Arc<AtomicUsize>) {
    let mut world = World::new(seed, Box::new(FileStore(save_dir.into())));
    let mut conns: HashMap<u64, (u32, mpsc::UnboundedSender<Vec<u8>>)> = HashMap::new();
    let mut by_player: HashMap<u32, u64> = HashMap::new();
    let mut interval = tokio::time::interval(Duration::from_micros(1_000_000 / TICK_HZ as u64));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stats_timer = 0u32;
    // 止める合図（Ctrl+C か、ホストからの SIGTERM）が来たら全員を保存して終わる
    let stop = async {
        #[cfg(unix)]
        {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
    };
    tokio::pin!(stop);
    loop {
        tokio::select! {
            _ = &mut stop => {
                world.save_all();
                log("stopping: saved all players");
                return;
            }
            _ = interval.tick() => {
                world.tick();
                for (pid, msgs) in world.take_outgoing() {
                    if let Some(c) = by_player.get(&pid)
                        && let Some((_, tx)) = conns.get(c)
                    {
                        for m in msgs {
                            let _ = tx.send(encode(&m));
                        }
                    }
                }
                stats_timer += 1;
                if stats_timer % (TICK_HZ * 300) == 0 {
                    world.save_all();
                    log(&format!("players={}", world.player_count()));
                }
            }
            Some(ev) = rx.recv() => match ev {
                In::Join { conn, hello, tx } => match world.join(&hello) {
                    Ok(pid) => {
                        if let C2S::Hello { name, class, .. } = &hello {
                            log(&format!("join conn={conn} pid={pid} name={name:?} class={class:?}"));
                        }
                        conns.insert(conn, (pid, tx));
                        by_player.insert(pid, conn);
                    }
                    Err(reason) => {
                        let _ = tx.send(encode(&S2C::Rejected { reason }));
                    }
                },
                In::Msg { conn, msg } => {
                    if let Some((pid, _)) = conns.get(&conn) {
                        world.handle(*pid, msg);
                    }
                }
                In::Leave { conn } => {
                    if let Some((pid, _)) = conns.remove(&conn) {
                        by_player.remove(&pid);
                        world.leave(pid);
                        log(&format!("leave conn={conn} pid={pid}"));
                    }
                }
            }
        }
    }
}
