//! 派手な効果。全部プログラムで描く（足し算の光・粒・輪・稲妻）。
//!
//! 調べたことから決めたこと（docs/research-game-feel.md）:
//! - 爆発は「閃光 → 火球 → 黒煙 → 消える」の 4 段（桜井政博「ヒットマーク」「閃光・爆発・煙」）
//! - ヒットマークは明るい色と暗い色の両方を入れ、いくつかの要素を重ねる
//! - 粒は寿命を短く・速くし、出す時間と場所を少しずつずらすと多く見える
//! - ヒットストップ中も効果は動かし続ける（世界は止めるが、粒と光は止めない）

use wrd_shared::data::Elem;
use wrd_shared::rng::Rng;

use crate::gfx::{mix, Canvas};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PKind {
    Dot,
    /// 速さの向きに伸びる光の線
    Spark,
    /// 黒い煙（重ね）
    Smoke,
    /// 小さな四角いかけら（重ね）
    Chunk,
    /// 光る点（足し算・ふわっと）
    Glow,
}

#[derive(Clone, Copy)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub life: f32,
    pub max: f32,
    pub color: u32,
    pub size: f32,
    pub kind: PKind,
    pub drag: f32,
    pub grav: f32,
}

#[derive(Clone, PartialEq)]
pub enum FxKind {
    /// 斬撃の弧
    Slash { ang: f32, r: f32, width: f32 },
    /// 広がる輪
    Ring { r: f32, thick: f32, squash: f32 },
    /// 丸い閃光
    Flash { r: f32 },
    /// 火球（足し算の大きな光、だんだん小さく赤く）
    Fireball { r: f32 },
    /// 稲妻
    Bolt { pts: Vec<(f32, f32)>, seed: u32 },
    /// 地面の予告（赤い円が満ちていく）
    Telegraph { r: f32 },
    /// 燃える地面・凍った地面
    Ground { r: f32, elem: Elem },
    /// 焦げ跡・ひび（重ね、ゆっくり消える）
    Scorch { r: f32 },
    /// 落ちてくる隕石
    Meteor { r: f32 },
    /// 光の柱（レベルアップ）
    Pillar { w: f32 },
    /// 魔法陣
    Circle { r: f32 },
    /// 地割れ（向きと長さ）
    Fissure { ang: f32, len: f32 },
    /// 渦（召喚の門）
    Portal { r: f32 },
}

#[derive(Clone)]
pub struct Fx {
    pub kind: FxKind,
    pub x: f32,
    pub y: f32,
    pub t: f32,
    pub dur: f32,
    pub color: u32,
}

pub struct DmgNum {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub t: f32,
    pub text: String,
    pub color: u32,
    pub crit: bool,
    pub big: i32,
}

#[derive(Clone, Copy)]
pub struct Light {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub color: [f32; 3],
}

pub struct Fxs {
    pub ps: Vec<Particle>,
    pub fx: Vec<Fx>,
    pub nums: Vec<DmgNum>,
    pub lights: Vec<Light>,
    pub rng: Rng,
}

pub fn col3(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

impl Fxs {
    pub fn new() -> Fxs {
        Fxs { ps: Vec::with_capacity(4096), fx: Vec::new(), nums: Vec::new(), lights: Vec::new(), rng: Rng::new(99) }
    }

    pub fn add(&mut self, kind: FxKind, x: f32, y: f32, dur: f32, color: u32) {
        self.fx.push(Fx { kind, x, y, t: 0.0, dur, color });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn particle(&mut self, kind: PKind, x: f32, y: f32, z: f32, vx: f32, vy: f32, vz: f32, life: f32, color: u32, size: f32, drag: f32, grav: f32) {
        if self.ps.len() > 6000 {
            return;
        }
        self.ps.push(Particle { x, y, z, vx, vy, vz, life, max: life, color, size, kind, drag, grav });
    }

    /// 放射状に粒を出す。`dir` があればその向きの扇に。
    #[allow(clippy::too_many_arguments)]
    pub fn burst(&mut self, kind: PKind, x: f32, y: f32, n: usize, speed: (f32, f32), life: (f32, f32), color: u32, size: f32, dir: Option<(f32, f32)>, grav: f32) {
        for _ in 0..n {
            let a = match dir {
                Some((d, spread)) => d + self.rng.range(-spread, spread),
                None => self.rng.range(0.0, std::f32::consts::TAU),
            };
            let s = self.rng.range(speed.0, speed.1);
            let l = self.rng.range(life.0, life.1);
            let vz = if grav > 0.0 { self.rng.range(20.0, 120.0) } else { 0.0 };
            let ox = self.rng.range(-2.0, 2.0);
            let oy = self.rng.range(-2.0, 2.0);
            let z = self.rng.range(4.0, 14.0);
            let sz = size * self.rng.range(0.7, 1.3);
            self.particle(kind, x + ox, y + oy, z, a.cos() * s, a.sin() * s * 0.85, vz, l, color, sz, 4.0, grav);
        }
    }

    pub fn number(&mut self, x: f32, y: f32, amount: u32, color: u32, crit: bool) {
        let vx = self.rng.range(-30.0, 30.0);
        self.nums.push(DmgNum {
            x: x + self.rng.range(-4.0, 4.0),
            y: y - 30.0,
            vx,
            vy: if crit { -150.0 } else { -110.0 },
            t: 0.0,
            text: if crit { format!("{amount}!") } else { amount.to_string() },
            color,
            crit,
            big: if crit { 2 } else { 1 },
        });
    }

    pub fn text_pop(&mut self, x: f32, y: f32, text: &str, color: u32) {
        self.nums.push(DmgNum { x, y: y - 40.0, vx: 0.0, vy: -50.0, t: 0.0, text: text.into(), color, crit: false, big: 1 });
    }

    // ───────── よく使う組み合わせ ─────────

    /// 当たった時の火花。明るい芯・色の付いた火花・暗いかけら（明と暗を両方）。
    pub fn hit_spark(&mut self, x: f32, y: f32, dir: f32, elem: Elem, crit: bool, heavy: f32) {
        let c = elem.color();
        let k = if crit { 1.8 } else { 1.0 } * heavy;
        self.add(FxKind::Flash { r: 10.0 * k }, x, y - 12.0, 0.07, 0xffffff);
        self.burst(PKind::Spark, x, y - 12.0, (8.0 * k) as usize, (180.0, 420.0 * k), (0.08, 0.22), 0xffffff, 1.0, Some((dir, 0.8)), 0.0);
        self.burst(PKind::Spark, x, y - 12.0, (6.0 * k) as usize, (120.0, 300.0), (0.12, 0.3), c, 1.0, Some((dir, 1.2)), 0.0);
        match elem {
            Elem::Fire => self.burst(PKind::Glow, x, y - 12.0, (6.0 * k) as usize, (30.0, 120.0), (0.2, 0.5), 0xff7a20, 2.0, None, -30.0),
            Elem::Cold => self.burst(PKind::Chunk, x, y - 12.0, (6.0 * k) as usize, (60.0, 180.0), (0.25, 0.5), 0xbff4ff, 2.0, Some((dir, 1.0)), 300.0),
            Elem::Lightning => self.burst(PKind::Spark, x, y - 12.0, (8.0 * k) as usize, (200.0, 500.0), (0.05, 0.15), 0xfff8a0, 1.0, None, 0.0),
            Elem::Bone => self.burst(PKind::Chunk, x, y - 12.0, (7.0 * k) as usize, (80.0, 220.0), (0.3, 0.6), 0xe8e0d0, 2.0, Some((dir, 0.9)), 400.0),
            Elem::Phys => self.burst(PKind::Chunk, x, y - 10.0, (4.0 * k) as usize, (60.0, 160.0), (0.3, 0.6), 0x7a1010, 2.0, Some((dir, 0.7)), 400.0),
        }
        if crit {
            self.add(FxKind::Ring { r: 22.0, thick: 3.0, squash: 1.0 }, x, y - 12.0, 0.18, c);
            self.add(FxKind::Slash { ang: dir + 1.57, r: 18.0, width: 3.0 }, x, y - 12.0, 0.1, 0xffffff);
        }
    }

    /// 爆発（閃光 → 火球 → 黒煙 → 消える）。
    pub fn explosion(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.add(FxKind::Flash { r: r * 1.2 }, x, y - 8.0, 0.08, 0xffffff);
        self.add(FxKind::Fireball { r: r * 0.9 }, x, y - 8.0, 0.35, c);
        self.add(FxKind::Ring { r: r * 1.15, thick: 4.0, squash: 0.6 }, x, y, 0.3, mix(c, 0xffffff, 0.4));
        self.add(FxKind::Scorch { r: r * 0.7 }, x, y, 6.0, 0x000000);
        self.burst(PKind::Spark, x, y - 8.0, 26, (150.0, 420.0), (0.15, 0.4), 0xffe0a0, 1.0, None, 0.0);
        self.burst(PKind::Glow, x, y - 8.0, 18, (40.0, 160.0), (0.3, 0.7), c, 3.0, None, -40.0);
        self.burst(PKind::Chunk, x, y - 4.0, 10, (80.0, 220.0), (0.4, 0.8), 0x3a2a20, 2.0, None, 500.0);
        // 黒煙は少し遅れて
        for i in 0..10 {
            let a = self.rng.range(0.0, std::f32::consts::TAU);
            let d = self.rng.range(0.0, r * 0.5);
            let l = self.rng.range(0.6, 1.1);
            let vx = self.rng.range(-15.0, 15.0);
            let sz = self.rng.range(8.0, 14.0);
            self.particle(PKind::Smoke, x + a.cos() * d, y + a.sin() * d * 0.6, 10.0 + i as f32, vx, -6.0, 26.0, l, 0x2a2422, sz, 1.5, -10.0);
        }
    }

    pub fn nova(&mut self, x: f32, y: f32, r: f32, c: u32, shards: u32) {
        self.add(FxKind::Ring { r, thick: 6.0, squash: 0.65 }, x, y, 0.32, c);
        self.add(FxKind::Ring { r: r * 0.7, thick: 3.0, squash: 0.65 }, x, y, 0.25, 0xffffff);
        self.add(FxKind::Flash { r: r * 0.5 }, x, y - 6.0, 0.1, mix(c, 0xffffff, 0.6));
        for k in 0..shards {
            let a = k as f32 / shards as f32 * std::f32::consts::TAU + self.rng.range(-0.1, 0.1);
            let s = r / 0.3 * self.rng.range(0.7, 1.0);
            self.particle(PKind::Spark, x, y - 6.0, 6.0, a.cos() * s, a.sin() * s * 0.65, 0.0, 0.3, c, 1.5, 3.0, 0.0);
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.ps.retain_mut(|p| {
            p.life -= dt;
            let d = (1.0 - p.drag * dt).max(0.0);
            p.vx *= d;
            p.vy *= d;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vz -= p.grav * dt;
            p.z += p.vz * dt;
            if p.z < 0.0 && p.grav > 0.0 {
                // 地面で跳ねて止まる
                p.z = 0.0;
                p.vz = -p.vz * 0.3;
                p.vx *= 0.5;
                p.vy *= 0.5;
            }
            p.life > 0.0
        });
        self.fx.retain_mut(|f| {
            f.t += dt;
            f.t < f.dur
        });
        self.nums.retain_mut(|n| {
            n.t += dt;
            n.vy += 320.0 * dt;
            n.x += n.vx * dt;
            n.y += n.vy * dt;
            n.t < if n.crit { 1.1 } else { 0.8 }
        });
    }

    /// 地面に描くもの（予告・焦げ跡・燃える地面・魔法陣）。
    pub fn draw_ground(&mut self, cv: &mut Canvas, ox: f32, oy: f32, time: f32) {
        let mut lights = Vec::new();
        for f in &self.fx {
            let x = f.x - ox;
            let y = f.y - oy;
            let p = f.t / f.dur;
            match &f.kind {
                FxKind::Telegraph { r } => {
                    // 外の輪と、満ちていく中身。最後に白く点滅
                    let pulse = if p > 0.8 { ((time * 40.0).sin() * 0.5 + 0.5) * 0.5 } else { 0.0 };
                    cv.ellipse(x, y, r * p, r * p * 0.6, 0xff2a2a, 0.22 + pulse);
                    cv.ring(x, y, *r, 2.0, 0xff4040, 0.9, false, 0.6);
                    cv.ring(x, y, *r, 4.0, 0xff2020, 0.6, true, 0.6);
                }
                FxKind::Scorch { r } => {
                    let a = (1.0 - p).min(0.5);
                    cv.ellipse(x, y, *r, r * 0.6, 0x1a1210, a * 0.7);
                }
                FxKind::Ground { r, elem } => {
                    let a = (1.0 - p).min(1.0) * 0.5;
                    let c = elem.color();
                    cv.ellipse(x, y, *r, r * 0.6, mix(c, 0x000000, 0.5), a * 0.6);
                    for k in 0..8 {
                        let ang = k as f32 * 0.8 + time * 0.5;
                        let rr = r * (0.3 + 0.6 * ((time * 1.7 + k as f32).sin() * 0.5 + 0.5));
                        cv.glow(x + ang.cos() * rr, y + ang.sin() * rr * 0.6 - 4.0, 10.0, c, 0.6 * a);
                    }
                    lights.push(Light { x: f.x, y: f.y, r: r * 1.5, color: col3(c) });
                }
                FxKind::Circle { r } => {
                    let a = if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 };
                    let rr = r * (0.8 + 0.2 * p);
                    cv.ring(x, y, rr, 2.0, f.color, a, true, 0.55);
                    cv.ring(x, y, rr * 0.7, 1.5, f.color, a * 0.8, true, 0.55);
                    for k in 0..6 {
                        let ang = k as f32 / 6.0 * std::f32::consts::TAU + time * 2.0;
                        let (ax, ay) = (x + ang.cos() * rr, y + ang.sin() * rr * 0.55);
                        let ang2 = ang + 2.09;
                        let (bx, by) = (x + ang2.cos() * rr, y + ang2.sin() * rr * 0.55);
                        cv.line(ax, ay, bx, by, 1.0, f.color, a * 0.7, true);
                    }
                }
                FxKind::Fissure { ang, len } => {
                    let a = (1.0 - p).min(1.0);
                    let mut px = x;
                    let mut py = y;
                    let n = 10;
                    let mut s = 7u32;
                    for i in 0..n {
                        let t = (i + 1) as f32 / n as f32;
                        if t > (p * 4.0).min(1.0) {
                            break;
                        }
                        s = s.wrapping_mul(1103515245).wrapping_add(12345);
                        let j = ((s >> 16) % 100) as f32 / 100.0 - 0.5;
                        let nx = x + ang.cos() * len * t + (-ang.sin()) * j * 10.0;
                        let ny = y + ang.sin() * len * t * 0.8 + ang.cos() * j * 6.0;
                        cv.line(px, py, nx, ny, 3.0, 0x140c08, a * 0.8, false);
                        cv.line(px, py - 1.0, nx, ny - 1.0, 1.0, 0xffa040, a * 0.6, true);
                        px = nx;
                        py = ny;
                    }
                }
                _ => {}
            }
        }
        self.lights.extend(lights);
    }

    /// 空中に描くもの（足し算の光・粒）。
    pub fn draw_air(&mut self, cv: &mut Canvas, ox: f32, oy: f32, time: f32) {
        // 重ねる粒（煙・かけら）を先に
        for p in &self.ps {
            let x = p.x - ox;
            let y = p.y - oy - p.z;
            let k = (p.life / p.max).clamp(0.0, 1.0);
            match p.kind {
                PKind::Smoke => {
                    let r = p.size * (1.6 - k * 0.6);
                    cv.disc(x, y, r, p.color, 0.45 * k);
                }
                PKind::Chunk => {
                    let s = p.size.max(1.0) as i32;
                    cv.fill_rect(x as i32, y as i32, s, s, p.color, 1.0);
                    cv.fill_rect(x as i32, (p.y - oy) as i32, s, 1, 0x000000, 0.25);
                }
                _ => {}
            }
        }
        let mut lights = Vec::new();
        for p in &self.ps {
            let x = p.x - ox;
            let y = p.y - oy - p.z;
            let k = (p.life / p.max).clamp(0.0, 1.0);
            match p.kind {
                PKind::Spark => {
                    let l = 0.022;
                    cv.line(x, y, x - p.vx * l, y - p.vy * l + p.vz * l, p.size, p.color, k * 1.3, true);
                }
                PKind::Dot => cv.add(x as i32, y as i32, p.color, k * 1.5),
                PKind::Glow => {
                    cv.glow(x, y, p.size * 2.5, p.color, k * 0.9);
                    cv.add(x as i32, y as i32, 0xffffff, k);
                }
                _ => {}
            }
        }
        for f in &self.fx {
            let x = f.x - ox;
            let y = f.y - oy;
            let p = (f.t / f.dur).clamp(0.0, 1.0);
            let c = f.color;
            match &f.kind {
                FxKind::Slash { ang, r, width } => {
                    // 素早く掃く三日月。先が細く根元が太い
                    let sweep = 2.6;
                    let head = -sweep / 2.0 + sweep * (p * 1.6).min(1.0);
                    let tail = head - 1.6;
                    let n = 24;
                    for i in 0..n {
                        let t = i as f32 / n as f32;
                        let a0 = tail + (head - tail) * t;
                        if a0 < -sweep / 2.0 {
                            continue;
                        }
                        let a = ang + a0;
                        let w = width * t * (1.0 - p * 0.6);
                        let (px, py) = (x + a.cos() * r, y + a.sin() * r * 0.75);
                        cv.glow(px, py, w * 2.5 + 2.0, c, 0.5 * t);
                        cv.line(x + a.cos() * (r - w), y + a.sin() * (r - w) * 0.75, px, py, 1.5, 0xffffff, t * (1.0 - p), true);
                    }
                }
                FxKind::Ring { r, thick, squash } => {
                    let e = 1.0 - (1.0 - p).powi(3);
                    cv.ring(x, y, r * e, thick * (1.0 - p) + 0.5, c, (1.0 - p) * 1.2, true, *squash);
                }
                FxKind::Flash { r } => {
                    cv.glow(x, y, r * (1.0 + p * 0.5), 0xffffff, (1.0 - p) * 1.2);
                    cv.disc(x, y, r * 0.35 * (1.0 - p), 0xffffff, 1.0 - p);
                    lights.push(Light { x: f.x, y: f.y, r: (r * 2.5).min(120.0), color: [1.2 * (1.0 - p); 3] });
                }
                FxKind::Fireball { r } => {
                    let rr = r * (0.6 + 0.6 * p.sqrt());
                    let cc = mix(mix(0xffffff, c, (p * 2.0).min(1.0)), 0x401000, (p - 0.5).max(0.0) * 1.5);
                    cv.glow(x, y, rr * 1.4, cc, (1.0 - p) * 1.6);
                    cv.disc(x, y, rr * 0.5 * (1.0 - p), mix(0xfff0c0, c, p), (1.0 - p) * 0.9);
                    lights.push(Light { x: f.x, y: f.y, r: (r * 3.0).min(160.0), color: col3(c).map(|v| v * 1.6 * (1.0 - p)) });
                }
                FxKind::Bolt { pts, seed } => {
                    // 2 フレームごとに形を変えて、ビリビリさせる
                    let mut s = seed.wrapping_add((time * 30.0) as u32 * 7919);
                    let a = (1.0 - p) * 1.5;
                    for w in pts.windows(2) {
                        let (x0, y0) = (w[0].0 - ox, w[0].1 - oy - 14.0);
                        let (x1, y1) = (w[1].0 - ox, w[1].1 - oy - 14.0);
                        let seg = 6;
                        let mut px = x0;
                        let mut py = y0;
                        for i in 1..=seg {
                            let t = i as f32 / seg as f32;
                            s = s.wrapping_mul(1103515245).wrapping_add(12345);
                            let jx = if i == seg { 0.0 } else { ((s >> 16) % 17) as f32 - 8.0 };
                            s = s.wrapping_mul(1103515245).wrapping_add(12345);
                            let jy = if i == seg { 0.0 } else { ((s >> 16) % 17) as f32 - 8.0 };
                            let nx = x0 + (x1 - x0) * t + jx;
                            let ny = y0 + (y1 - y0) * t + jy;
                            cv.line(px, py, nx, ny, 3.0, c, a * 0.5, true);
                            cv.line(px, py, nx, ny, 1.0, 0xffffff, a, true);
                            px = nx;
                            py = ny;
                        }
                        cv.glow(x1, y1, 16.0, c, a);
                        lights.push(Light { x: w[1].0, y: w[1].1, r: 90.0, color: col3(c).map(|v| v * 1.6 * (1.0 - p)) });
                    }
                }
                FxKind::Meteor { r } => {
                    // 空から斜めに落ちる
                    let h = (1.0 - p) * 260.0;
                    let mx = x + h * 0.45;
                    let my = y - h;
                    for k in 0..10 {
                        let t = k as f32 / 10.0;
                        cv.glow(mx + t * 30.0, my - t * 60.0, 14.0 * (1.0 - t) + 4.0, 0xff6a10, (1.0 - t) * 0.8);
                    }
                    cv.glow(mx, my, r * 0.35 + 10.0, 0xffd080, 1.5);
                    cv.disc(mx, my, 7.0, 0x3a1a10, 1.0);
                    cv.disc(mx - 2.0, my - 2.0, 4.0, 0xffa040, 0.8);
                    lights.push(Light { x: f.x + h * 0.45, y: f.y - h, r: 140.0, color: [2.0, 1.0, 0.3] });
                }
                FxKind::Pillar { w } => {
                    let a = if p < 0.15 { p / 0.15 } else { 1.0 - (p - 0.15) / 0.85 };
                    let ww = w * (1.0 - p * 0.5);
                    for k in 0..8 {
                        let t = k as f32 / 8.0;
                        cv.fill_rect((x - ww * (1.0 - t) / 2.0) as i32, (y - 220.0) as i32, (ww * (1.0 - t)).max(1.0) as i32, 220, c, a * 0.12);
                    }
                    cv.glow(x, y, 40.0, c, a);
                    lights.push(Light { x: f.x, y: f.y, r: 160.0, color: col3(c).map(|v| v * 1.5 * a) });
                }
                FxKind::Portal { r } => {
                    let a = if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 };
                    for k in 0..3 {
                        cv.ring(x, y, r * (0.4 + k as f32 * 0.3) * (1.0 + 0.1 * (time * 6.0 + k as f32).sin()), 2.0, c, a, true, 0.55);
                    }
                    cv.glow(x, y - 6.0, *r, c, a * 0.8);
                }
                _ => {}
            }
        }
        self.lights.extend(lights);
    }

    pub fn draw_numbers(&self, cv: &mut Canvas, font: &crate::gfx::Font, ox: f32, oy: f32) {
        for n in &self.nums {
            let life = if n.crit { 1.1 } else { 0.8 };
            let a = (1.0 - (n.t - life + 0.25).max(0.0) / 0.25).clamp(0.0, 1.0);
            // 出た瞬間に大きく、すぐ落ち着く
            let pop = if n.t < 0.08 { n.big + 1 } else { n.big };
            let w = font.width(&n.text) * pop;
            let shake = if n.crit && n.t < 0.3 { ((n.t * 90.0).sin() * 2.0) as i32 } else { 0 };
            let x = (n.x - ox) as i32 - w / 2 + shake;
            let y = (n.y - oy) as i32;
            if pop > 1 {
                font.draw_big(cv, x, y, &n.text, pop, n.color, 0x200808, a);
            } else {
                font.draw_outlined(cv, x, y, &n.text, n.color, 0x000000, a);
            }
        }
    }
}
