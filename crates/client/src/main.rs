//! wrD Online のクライアント。
//!
//! 窓と入力は kargui。タイトル画面は kargui の部品（文字入力・ラジオボタン・ボタン）で作り、
//! ゲームの画面は kargui の `Surface`（自分で描いたピクセルを見せる面）に 640×360 の絵を
//! 整数倍で広げて出す。

mod assets;
mod audio;
mod fx;
mod game;
mod gfx;
mod hud;
mod input;
mod net;
mod shot;
mod terrain;
mod view;

use std::path::PathBuf;
use std::time::Instant;

use gilrs::Button;
use kargui::{IRect, Key, Rect, Size, Surface, Ui};
use wrd_shared::data::ClassId;
use wrd_shared::map::Map;
use wrd_shared::proto::{C2S, S2C};
use wrd_shared::PROTOCOL_VERSION;

use assets::Assets;
use audio::Audio;
use game::Game;
use gfx::{Canvas, H, W};
use input::Input;
use view::View;

const DEFAULT_SEED: u64 = 20261202;

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Config {
    name: String,
    class: u8,
    url: String,
    /// 名前を守る合言葉（初めて起動した時に作る）。他の人に同じ名前を使われないように
    secret: u64,
    rumble: Option<bool>,
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wrd-online").join("config.json")
}

fn load_config() -> Config {
    let mut c: Config = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if c.secret == 0 {
        // 時刻・プロセス番号・アドレスを混ぜた乱数
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1) as u64;
        let mut r = wrd_shared::rng::Rng::new(t ^ (std::process::id() as u64) << 32 ^ (&c as *const Config as u64));
        c.secret = r.next_u64() | 1;
    }
    if c.url.is_empty() {
        c.url = std::env::var("WRD_SERVER").unwrap_or_else(|_| "ws://localhost:8080".into());
    }
    if c.name.is_empty() {
        c.name = "ぼうけんしゃ".into();
    }
    c
}

fn save_config(c: &Config) {
    let p = config_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let _ = std::fs::write(p, s);
    }
}

enum Screen {
    Title,
    Connecting { conn: net::Conn, online: bool, since: Instant },
    Playing { game: Box<Game>, view: Box<View> },
}

struct App {
    screen: Screen,
    surface: Surface,
    assets: Assets,
    audio: Audio,
    input: Input,
    cfg: Config,
    class: ClassId,
    status: String,
    last: Option<Instant>,
    title_t: f32,
    title_cv: Canvas,
    title_map: Map,
    title_fx: fx::Fxs,
    want_focus: bool,
    frames: u32,
    fps_t: f32,
    /// 設定とひとり用の記録を書くか（試験では書かない）
    persist: bool,
    /// まだゲームに渡していない入力（時刻が進まない回に来た分も取っておく）
    pending: Vec<kargui::SurfaceEvent>,
}

impl App {
    fn start(&mut self, ui: &mut Ui, online: bool) {
        self.cfg.class = self.class as u8;
        if self.persist {
            save_config(&self.cfg);
        }
        let hello = C2S::Hello { version: PROTOCOL_VERSION, name: self.cfg.name.trim().to_string(), class: self.class, secret: self.cfg.secret };
        let w = ui.waker();
        let waker: net::Waker = Box::new(move || w.wake());
        let conn = if online { net::connect(self.cfg.url.trim(), hello, waker) } else { net::solo(hello, DEFAULT_SEED, waker, self.persist) };
        self.status = if online { format!("{} へつないでいます……", self.cfg.url) } else { "ひとり用の世界を作っています……".into() };
        self.audio.play("ui_confirm", 0.7);
        self.screen = Screen::Connecting { conn, online, since: Instant::now() };
    }

    fn title(&mut self, ui: &mut Ui, dt: f32, step: bool) {
        let mut go: Option<bool> = None;
        let class_before = self.class;
        ui.set_padding(0.0, 0.0);
        ui.row(|ui| {
            ui.column(|ui| {
                ui.heading("wrD Online");
                ui.label("Rust と kargui で作った、無料で遊べる MMO アクション RPG").wrap();
                ui.label("名前（12 文字まで）");
                ui.text_input(&mut self.cfg.name).label("名前");
                ui.label("職業");
                ui.radio_group(
                    &mut self.class,
                    &[(ClassId::Warrior, "ウォリアー"), (ClassId::Ranger, "レンジャー"), (ClassId::Sorceress, "ソーサレス"), (ClassId::Necromancer, "ネクロマンサー")],
                );
                ui.label(self.class.blurb_ja()).wrap();
                ui.label("サーバー（ws:// か wss://）");
                ui.text_input(&mut self.cfg.url).label("サーバー");
                ui.row(|ui| {
                    if ui.button("オンラインで遊ぶ").clicked() {
                        go = Some(true);
                    }
                    if ui.button("ひとりで遊ぶ").clicked() {
                        go = Some(false);
                    }
                });
                ui.label("同じ名前で入ると続きから遊べます（前の職業のまま）。").wrap();
                ui.label("パッド: LB/RB 職業・Start ひとりで・Back オンライン").wrap();
                if !self.status.is_empty() {
                    ui.label(self.status.clone()).wrap();
                }
            })
            .width(Size::Fixed(320.0))
            .padding(16.0, 16.0);
            let v = ui.surface(&self.surface).label("職業の見本");
            let px = v.pixel_size();
            if step {
                self.title_t += dt;
                draw_title_scene(&mut self.title_cv, &self.assets, &self.title_map, &mut self.title_fx, self.class, self.title_t, dt);
            }
            if let Some((w, h)) = px
                && w > 0
                && h > 0
            {
                let cv = &self.title_cv;
                self.surface.update(w, h, &[IRect::new(0, 0, w as i32, h as i32)], |out| gfx::upscale(cv, out, w, h, 1.0, 0, false));
            }
        })
        .height(Size::Fill(1.0));
        if step {
            self.input.begin(&[], |x, y| (x, y));
            let classes = ClassId::ALL;
            let i = classes.iter().position(|c| *c == self.class).unwrap_or(0);
            if self.input.pad_pressed(Button::RightTrigger) || self.input.pad_pressed(Button::DPadRight) {
                self.class = classes[(i + 1) % 4];
            }
            if self.input.pad_pressed(Button::LeftTrigger) || self.input.pad_pressed(Button::DPadLeft) {
                self.class = classes[(i + 3) % 4];
            }
            if self.input.pad_pressed(Button::Start) {
                go = Some(false);
            }
            if self.input.pad_pressed(Button::Select) {
                go = Some(true);
            }
        }
        if self.class != class_before {
            self.audio.play("ui_select", 0.6);
            let c = self.class.color();
            self.title_fx.add(fx::FxKind::Pillar { w: 50.0 }, W as f32 / 2.0, H as f32 * 0.78, 1.0, c);
            self.title_fx.add(fx::FxKind::Ring { r: 80.0, thick: 6.0, squash: 0.5 }, W as f32 / 2.0, H as f32 * 0.78, 0.5, c);
            self.title_fx.burst(fx::PKind::Glow, W as f32 / 2.0, H as f32 * 0.6, 30, (40.0, 200.0), (0.5, 1.0), c, 2.0, None, -40.0);
        }
        if let Some(online) = go {
            if self.cfg.name.trim().is_empty() {
                self.status = "名前を入れてください".into();
            } else {
                self.start(ui, online);
            }
        }
    }
}

/// タイトルの背景: 町のまわりをゆっくり流し、選んだ職業を大きく描く。
fn draw_title_scene(cv: &mut Canvas, a: &Assets, map: &Map, f: &mut fx::Fxs, class: ClassId, t: f32, dt: f32) {
    let (cx, cy) = Map::center();
    let ox = (cx * game::PX + (t * 0.08).sin() * 200.0 - W as f32 / 2.0) as i32;
    let oy = (cy * game::PX + 120.0 - H as f32 / 2.0) as i32;
    cv.clear(0);
    terrain::draw_ground(cv, a, map, ox, oy, t);
    let mut props = Vec::new();
    terrain::collect_props(map, ox, oy, W, H, &mut props);
    props.sort_by(|a, b| a.foot_y.partial_cmp(&b.foot_y).unwrap());
    for p in &props {
        terrain::draw_prop(cv, a, map, p, ox, oy);
    }
    cv.fill_rect(0, 0, W, H, 0x000000, 0.45);
    // 足元の魔法陣と光
    let c = class.color();
    let (px, py) = (W as f32 / 2.0, H as f32 * 0.78);
    cv.ring(px, py, 70.0, 2.0, c, 0.8, true, 0.4);
    cv.ring(px, py, 52.0, 1.0, c, 0.6, true, 0.4);
    cv.glow(px, py - 60.0, 120.0, c, 0.35);
    if f.rng.chance(dt * 30.0) {
        let x = px + f.rng.range(-90.0, 90.0);
        f.particle(fx::PKind::Glow, x, py, 0.0, 0.0, 0.0, 60.0, 1.6, c, 1.5, 0.0, -10.0);
    }
    f.update(dt);
    f.draw_ground(cv, 0.0, 0.0, t);
    view::draw_class_preview(cv, a, class, t);
    f.draw_air(cv, 0.0, 0.0, t);
    f.lights.clear();
    let name = class.name_ja();
    let w = a.font.width(name) * 2;
    a.font.draw_big(cv, W / 2 - w / 2, 20, name, 2, mix_light(c), 0x000000, 1.0);
}

fn mix_light(c: u32) -> u32 {
    gfx::mix(c, 0xffffff, 0.4)
}

impl kargui::App for App {
    fn view(&mut self, ui: &mut Ui) {
        let now = ui.now();
        let (dt, step) = match self.last {
            Some(l) if now > l => ((now - l).as_secs_f32().min(0.1), true),
            Some(_) => (0.0, false),
            None => (1.0 / 60.0, true),
        };
        if step {
            self.last = Some(now);
        }
        if ui.shortcut(Key::F11, kargui::Mods::NONE) {
            let fs = ui.is_fullscreen();
            ui.set_fullscreen(!fs);
        }
        ui.request_frame();

        // 繋がるのを待つ
        if let Screen::Connecting { conn, online, since } = &self.screen {
            let mut next: Option<Screen> = None;
            let mut back: Option<String> = None;
            loop {
                match conn.rx.try_recv() {
                    Ok(Ok(S2C::Welcome { id, seed, sheet, motd })) => {
                        let Screen::Connecting { conn, online, .. } = std::mem::replace(&mut self.screen, Screen::Title) else { unreachable!() };
                        let mut g = Game::new(conn, online, id, seed, *sheet);
                        if !motd.is_empty() {
                            g.chat_line(motd, 0xffd870);
                        }
                        let v = View::new(&g.map);
                        self.audio.play("teleport", 0.6);
                        next = Some(Screen::Playing { game: Box::new(g), view: Box::new(v) });
                        self.want_focus = true;
                        self.status.clear();
                        break;
                    }
                    Ok(Ok(S2C::Rejected { reason })) => {
                        back = Some(reason);
                        break;
                    }
                    Ok(Err(e)) => {
                        back = Some(e);
                        break;
                    }
                    Ok(Ok(_)) => {}
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        if since.elapsed().as_secs() > 12 {
                            back = Some(if *online { "返事がない（サーバーが眠っているなら少し待ってもう一度）".into() } else { "世界が作れなかった".into() });
                        }
                        break;
                    }
                    Err(_) => {
                        back = Some("つながりが切れた".into());
                        break;
                    }
                }
            }
            if let Some(s) = next {
                self.screen = s;
            } else if let Some(r) = back {
                self.status = r;
                self.audio.play("ui_error", 0.6);
                self.screen = Screen::Title;
            }
        }

        match &mut self.screen {
            Screen::Title | Screen::Connecting { .. } => {
                self.audio.music(&self.assets.dir, "town");
                self.title(ui, dt, step);
            }
            Screen::Playing { game, view } => {
                ui.set_padding(0.0, 0.0);
                let typing = game.chat_input.is_some();
                let caret = typing.then(|| Rect::new(20.0, 300.0, 1.0, 14.0));
                let mut v = ui.surface(&self.surface).label("ゲーム画面").ime(caret);
                if self.want_focus {
                    v = v.focus();
                    self.want_focus = false;
                }
                self.pending.extend(v.events().iter().cloned());
                let lsize = v.size();
                let psize = v.pixel_size();
                drop(v);
                if step {
                    let (lw, lh) = lsize.unwrap_or((W as f32, H as f32));
                    let events = std::mem::take(&mut self.pending);
                    self.input.begin(&events, |x, y| gfx::to_canvas(x, y, lw, lh));
                    if self.input.key_pressed(Key::F3) {
                        game.show_fps = !game.show_fps;
                    }
                    if self.input.key_pressed(Key::F9) {
                        self.input.rumble_on = !self.input.rumble_on;
                        self.cfg.rumble = Some(self.input.rumble_on);
                        game.toast(if self.input.rumble_on { "振動 オン" } else { "振動 オフ" }, 0xffffff, false);
                        self.input.rumble(0.3, 0.3, 120);
                    }
                    let to_title = hud::handle(game, &mut self.input, &mut self.audio);
                    if to_title {
                        self.screen = Screen::Title;
                        self.status = "タイトルへ戻った".into();
                        return;
                    }
                    game.update(dt, &mut self.input, &mut self.audio);
                    self.frames += 1;
                    self.fps_t += dt;
                    if self.fps_t >= 0.5 {
                        game.fps = self.frames as f32 / self.fps_t;
                        self.frames = 0;
                        self.fps_t = 0.0;
                    }
                    view.draw(&self.assets, game, dt);
                    view.post(game);
                    let mm = std::mem::replace(&mut view.minimap, gfx::Sprite { w: 0, h: 0, px: vec![] });
                    hud::draw(&mut view.cv, &self.assets, game, &self.input, &mm);
                    view.minimap = mm;
                    if let Some((w, h)) = psize
                        && w > 0
                        && h > 0
                    {
                        let zoom = 1.0 + game.zoom_punch;
                        let ab = (game.aberration * 3.0).round() as i32;
                        let cv = &view.cv;
                        self.surface.update(w, h, &[IRect::new(0, 0, w as i32, h as i32)], |out| gfx::upscale(cv, out, w, h, zoom, ab, false));
                    }
                }
            }
        }
    }
}

fn make_app(audio_on: bool, cfg: Config) -> App {
    let assets = Assets::load();
    let audio = if audio_on { Audio::new(&assets.dir) } else { Audio::silent() };
    let class = ClassId::ALL.get(cfg.class as usize).copied().unwrap_or(ClassId::Necromancer);
    let mut input = Input::new();
    input.rumble_on = cfg.rumble.unwrap_or(true);
    let title_map = Map::generate(DEFAULT_SEED);
    App {
        screen: Screen::Title,
        surface: Surface::new(),
        assets,
        audio,
        input,
        cfg,
        class,
        status: String::new(),
        last: None,
        title_t: 0.0,
        title_cv: Canvas::new(W, H),
        title_map,
        title_fx: fx::Fxs::new(),
        want_focus: false,
        frames: 0,
        fps_t: 0.0,
        persist: audio_on,
        pending: Vec::new(),
    }
}

/// kargui の試験用の画面で、本物の窓と同じ描き方の絵を PNG にする（タイトル → ひとりで遊ぶ → 数秒 → ツリー）。
/// 説明書に載せるので、半分の大きさ（640×360）に縮めて保存する。
fn ui_shot(dir: &std::path::Path) {
    use kargui::test::Harness;
    std::fs::create_dir_all(dir).unwrap();
    let cfg = Config { name: "見本".into(), class: ClassId::Necromancer as u8, url: "ws://localhost:8080".into(), secret: 7, rumble: Some(false) };
    let mut h = Harness::with_size(make_app(false, cfg), 1280.0, 720.0, 1.0);
    for _ in 0..30 {
        h.wait(std::time::Duration::from_millis(16));
    }
    save_half(&h.render(), &dir.join("ui_title.png"));
    h.click("ひとりで遊ぶ");
    for i in 0..400 {
        // ひとり用のサーバーは別のスレッドで本物の時間で進むので、少し待つ
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.wait(std::time::Duration::from_millis(16));
        if i == 200 {
            save_half(&h.render(), &dir.join("ui_game.png"));
            h.press(Key::P);
        }
    }
    save_half(&h.render(), &dir.join("ui_tree.png"));
    println!("保存: {}", dir.display());
}

fn save_half(img: &kargui::test::Image, path: &std::path::Path) {
    let (w, h) = (img.width / 2, img.height / 2);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.rgb(x * 2 + dx, y * 2 + dy);
                acc[0] += (p >> 16) & 255;
                acc[1] += (p >> 8) & 255;
                acc[2] += p & 255;
            }
            rgb.extend(acc.map(|v| (v / 4) as u8));
        }
    }
    let f = std::fs::File::create(path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&rgb).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--shot") => return shot::run(&args[1..]),
        Some("--ui-shot") => return ui_shot(std::path::Path::new(args.get(1).map(String::as_str).unwrap_or("shots"))),
        _ => {}
    }
    let cfg = load_config();
    let app = make_app(true, cfg);
    let mut opts = kargui::Options::new("wrD Online");
    opts.size = (1280.0, 760.0);
    opts.min_size = Some((660.0, 400.0));
    opts.full_rate = true;
    if let Err(e) = kargui::run(opts, app) {
        eprintln!("窓を開けなかった: {e}");
    }
}
