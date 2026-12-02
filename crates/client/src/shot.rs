//! 窓を開けずに、ひとり用の世界で自動で遊び、画面を PNG に書き出す。
//! 描画の速さも測る。見た目を確かめる時と、説明書の絵を作る時に使う。
//!
//! ```text
//! cargo run -p wrd-client --release -- --shot 出力先 [職業 0..3] [レベル] [x y] [秒]
//! ```

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kargui::Key;
use wrd_shared::data::ClassId;
use wrd_shared::proto::{EntKind, C2S, S2C};
use wrd_shared::PROTOCOL_VERSION;

use crate::assets::Assets;
use crate::audio::Audio;
use crate::game::{Game, PX};
use crate::gfx;
use crate::input::Input;
use crate::view::View;

fn save_png(cv: &gfx::Canvas, path: &std::path::Path) {
    // WRD_SHOT_SCALE=1 で 640×360 のまま（説明書の絵を小さくする）
    let k: u32 = std::env::var("WRD_SHOT_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let (w, h) = (cv.w as u32 * k, cv.h as u32 * k);
    let mut buf = vec![0u32; (w * h) as usize];
    gfx::upscale(cv, &mut buf, w, h, 1.0, 0, false);
    let mut rgb = Vec::with_capacity(buf.len() * 3);
    for p in buf {
        rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    let f = std::fs::File::create(path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&rgb).unwrap();
}

pub fn run(args: &[String]) {
    let out = PathBuf::from(args.first().cloned().unwrap_or_else(|| "shots".into()));
    let class = args.get(1).and_then(|v| v.parse::<usize>().ok()).and_then(|i| ClassId::ALL.get(i).copied()).unwrap_or(ClassId::Necromancer);
    let level: u32 = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(10);
    let tp: Option<(f32, f32)> = match (args.get(3).and_then(|v| v.parse().ok()), args.get(4).and_then(|v| v.parse().ok())) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let secs: f32 = args.get(5).and_then(|v| v.parse().ok()).unwrap_or(20.0);
    std::fs::create_dir_all(&out).unwrap();
    let assets = Assets::load();
    let mut audio = Audio::silent();
    let mut input = Input::new();
    let hello = C2S::Hello { version: PROTOCOL_VERSION, name: format!("shot{}", class as u8), class, secret: 1 };
    // WRD_SHOT_URL があれば本物のサーバーへつなぐ（通信の確かめ）
    let online = std::env::var("WRD_SHOT_URL").ok();
    let conn = match &online {
        Some(url) => crate::net::connect(url, hello, Box::new(|| {})),
        None => crate::net::solo(hello, 20261202, Box::new(|| {}), false),
    };
    let welcome = loop {
        match conn.rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(S2C::Welcome { id, seed, sheet, motd })) => break (id, seed, sheet, motd),
            Ok(Ok(_)) => {}
            other => panic!("Welcome が来ない: {other:?}"),
        }
    };
    let (id, seed, sheet, motd) = welcome;
    let mut g = Game::new(conn, online.is_some(), id, seed, *sheet);
    let _ = motd;
    let mut view = View::new(&g.map);
    g.send(C2S::Chat { text: format!("/lv {level}") });
    if let Some((x, y)) = tp {
        g.send(C2S::Chat { text: format!("/tp {x} {y}") });
    }
    let dt = 1.0 / 60.0;
    let frames = (secs / dt) as u32;
    let mut cost = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut slot_t = 0.0f32;
    let mut slot = 0usize;
    let mut shot = 0;
    let mut best = 0usize;
    let real = Instant::now();
    for f in 0..frames {
        // 本物の時間に合わせる（サーバーのスレッドが 20 回/秒で進むので）
        let want = Duration::from_secs_f32(f as f32 * dt);
        if let Some(wait) = want.checked_sub(real.elapsed()) {
            std::thread::sleep(wait);
        }
        input.begin(&[], |x, y| (x, y));
        bot(&mut g, &mut input, &mut slot, &mut slot_t, dt);
        let t0 = Instant::now();
        g.update(dt, &mut input, &mut audio);
        view.draw(&assets, &mut g, dt);
        view.post(&g);
        let mm = std::mem::replace(&mut view.minimap, gfx::Sprite { w: 0, h: 0, px: vec![] });
        crate::hud::draw(&mut view.cv, &assets, &mut g, &input, &mm);
        view.minimap = mm;
        let c = t0.elapsed();
        cost += c;
        worst = worst.max(c);
        // 2 秒ごと（と派手な瞬間）に保存
        // 一番にぎやかな瞬間（粒が多い時）を「代表の絵」として取っておく
        let busy = g.fx.ps.len() + g.fx.fx.len() * 10;
        if busy > best && f > 120 && !g.me.dead {
            best = busy;
            save_png(&view.cv, &out.join(format!("{:?}_best.png", class)));
        }
        let fx_busy = g.fx.ps.len() > 150;
        if (f > 0 && f % 120 == 0) || (fx_busy && f % 20 == 0 && shot < 60) {
            shot += 1;
            save_png(&view.cv, &out.join(format!("{:?}_{:03}.png", class, shot)));
        }
    }
    if online.is_some() {
        println!("通信: ping {:.0}ms、見えている生き物 {}、切断 {:?}", g.ping_ms, g.ents.len(), g.disconnected);
    }
    let n = frames.max(1);
    let p = view.prof.map(|v| v * 1000.0 / n as f64);
    println!("段ごと(ms): 地面 {:.2} 並べる {:.2} 効果 {:.2} 光 {:.2} ブルーム {:.2} 後処理 {:.2}", p[0], p[1], p[2], p[3], p[4], p[5]);
    println!(
        "{:?} Lv{level}: {} フレーム、1 フレームの計算 平均 {:.2}ms・最大 {:.2}ms（{:.0} fps 相当）、粒 {}、画像 {} 枚",
        class,
        n,
        cost.as_secs_f64() * 1000.0 / n as f64,
        worst.as_secs_f64() * 1000.0,
        n as f64 / cost.as_secs_f64(),
        g.fx.ps.len(),
        shot
    );
}

/// とても単純な自動操作: 一番近い敵を狙って技を順に使い、いなければ外へ歩く。
fn bot(g: &mut Game, input: &mut Input, slot: &mut usize, slot_t: &mut f32, dt: f32) {
    thread_local! {
        static STUCK: std::cell::Cell<(f32, f32, f32, f32)> = const { std::cell::Cell::new((0.0, 0.0, 0.0, 0.0)) };
    }
    // 動けていない時は、しばらく横へ逃げる
    let (lx, ly, still, wander) = STUCK.with(|s| s.get());
    let moved = (g.me.x - lx).abs() + (g.me.y - ly).abs() > 0.02;
    let still = if moved { 0.0 } else { still + dt };
    let wander = if still > 0.4 { 1.0 } else { (wander - dt).max(0.0) };
    STUCK.with(|s| s.set((g.me.x, g.me.y, still, wander)));
    input.keys.clear();
    input.mouse_down = [false; 3];
    if g.me.dead {
        input.pressed.push(Key::Enter);
        return;
    }
    let target = g
        .ents
        .values()
        .filter(|e| e.dying.is_none() && matches!(e.kind, EntKind::Monster(_)))
        .map(|e| (((e.x - g.me.x).powi(2) + (e.y - g.me.y).powi(2)).sqrt(), e.x, e.y))
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    *slot_t -= dt;
    if *slot_t <= 0.0 {
        *slot_t = 0.9;
        *slot = (*slot + 1) % 4;
        if g.sheet.slots[*slot].is_none() {
            *slot = 0;
        }
    }
    let (ox, oy) = g.view_origin();
    let melee = g.sheet.class == ClassId::Warrior;
    match target {
        Some((d, x, y)) if d < 10.0 => {
            input.mouse = (x * PX - ox, y * PX - oy - 10.0);
            match *slot {
                0 => input.mouse_down[0] = true,
                1 => input.mouse_down[1] = true,
                2 => {
                    input.keys.insert(Key::Q);
                }
                _ => {
                    input.keys.insert(Key::E);
                }
            }
            let (dx, dy) = (x - g.me.x, y - g.me.y);
            let want_close = if melee { d > 1.6 } else { d > 6.0 };
            let want_far = !melee && d < 3.0;
            if want_close || want_far {
                let s = if want_far { -1.0 } else { 1.0 };
                if dx * s > 0.3 {
                    input.keys.insert(Key::D);
                } else if dx * s < -0.3 {
                    input.keys.insert(Key::A);
                }
                if dy * s > 0.3 {
                    input.keys.insert(Key::S);
                } else if dy * s < -0.3 {
                    input.keys.insert(Key::W);
                }
            }
        }
        _ if wander > 0.0 => {
            let k = (g.time * 0.7) as i32 % 4;
            input.keys.insert([Key::A, Key::W, Key::D, Key::S][k as usize]);
        }
        _ => {
            // 地図の外側へ向かって歩く（町から出る）
            let (cx, cy) = wrd_shared::map::Map::center();
            let (dx, dy) = (g.me.x - cx, g.me.y - cy);
            let (dx, dy) = if dx.abs() + dy.abs() < 1.0 { (0.0, 1.0) } else { (dx, dy) };
            if dx > 0.3 {
                input.keys.insert(Key::D);
            } else if dx < -0.3 {
                input.keys.insert(Key::A);
            }
            if dy > 0.3 {
                input.keys.insert(Key::S);
            } else if dy < -0.3 {
                input.keys.insert(Key::W);
            }
            input.mouse = (320.0 + dx.signum() * 100.0, 180.0 + dy.signum() * 60.0);
        }
    }
}
