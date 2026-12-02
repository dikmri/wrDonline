//! 世界を描く: 地面 → 地面の効果 → 死体・落とし物 → 足元の y で並べた生き物と木 → 空中の効果 →
//! 光（暗い所だけ）→ ブルーム → 数字と名前。最後に画面全体の色（痛い時の赤など）。

use wrd_shared::data::{ClassId, MinionId, MonsterId};
use wrd_shared::items::Rarity;
use wrd_shared::map::{Biome, Map, Tile, MAP_H, MAP_W};
use wrd_shared::proto::{flags, EntKind, ProjKind};

use crate::assets::{class_art, dir_row, minion_art, monster_art, Anim, Art, Assets};
use crate::fx::{col3, Light};
use crate::game::{proj_color, Act, Game, PX};
use crate::gfx::{mix, Blend, Canvas, Sprite, H, W};
use crate::terrain::{self, Prop};

const LW: i32 = W / 2;
const LH: i32 = H / 2;

pub struct View {
    pub cv: Canvas,
    light: Vec<[f32; 3]>,
    bloom: Vec<[f32; 3]>,
    bloom2: Vec<[f32; 3]>,
    pub ambient: [f32; 3],
    pub minimap: Sprite,
    vignette: Vec<u8>,
    props: Vec<Prop>,
    pub shake: (f32, f32),
    /// 段ごとにかかった時間（秒、足していく）: 地面・並べて描く・空中の効果・光・ブルーム・後処理
    pub prof: [f64; 6],
}

pub fn minimap_sprite(map: &Map) -> Sprite {
    let mut px = Vec::with_capacity((MAP_W * MAP_H) as usize);
    for y in 0..MAP_H {
        for x in 0..MAP_W {
            let c = match map.get(x, y) {
                Tile::Grass | Tile::GrassDark | Tile::Flowers | Tile::Bush => 0x3a7a3a,
                Tile::Tree => 0x1f4a24,
                Tile::Dirt => 0x8a6a40,
                Tile::Sand | Tile::Cactus => 0xc8b070,
                Tile::Water => 0x2a5aa0,
                Tile::Rock => 0x5a5a5a,
                Tile::Cobble => 0xa0a0a0,
                Tile::TownWall => 0xe0e0e0,
                Tile::DeadGrass => 0x5a5040,
                Tile::Grave => 0x707070,
                Tile::RuinWall | Tile::CaveWall => 0x202020,
                Tile::RuinFloor => 0x605a60,
                Tile::CaveFloor => 0x40343a,
            };
            px.push(0xff00_0000 | c);
        }
    }
    Sprite { w: MAP_W, h: MAP_H, px }
}

fn biome_ambient(b: Biome) -> [f32; 3] {
    match b {
        Biome::Town | Biome::Meadow => [1.0, 1.0, 1.0],
        Biome::Forest => [0.8, 0.9, 0.82],
        Biome::Graveyard => [0.5, 0.56, 0.78],
        Biome::Desert => [1.0, 0.95, 0.85],
        Biome::Cave => [0.3, 0.27, 0.36],
    }
}

impl View {
    pub fn new(map: &Map) -> View {
        let mut vignette = vec![0u8; (W * H) as usize];
        for y in 0..H {
            for x in 0..W {
                let dx = (x as f32 - W as f32 / 2.0) / (W as f32 / 2.0);
                let dy = (y as f32 - H as f32 / 2.0) / (H as f32 / 2.0);
                let d = (dx * dx + dy * dy).sqrt();
                vignette[(y * W + x) as usize] = (((d - 0.65).max(0.0) * 1.4).min(1.0) * 255.0) as u8;
            }
        }
        View {
            cv: Canvas::new(W, H),
            light: vec![[0.0; 3]; (LW * LH) as usize],
            bloom: vec![[0.0; 3]; ((W / 4) * (H / 4)) as usize],
            bloom2: vec![[0.0; 3]; ((W / 4) * (H / 4)) as usize],
            ambient: [1.0; 3],
            minimap: minimap_sprite(map),
            vignette,
            props: Vec::new(),
            shake: (0.0, 0.0),
            prof: [0.0; 6],
        }
    }

    pub fn draw(&mut self, a: &Assets, g: &mut Game, dt: f32) {
        let t = g.time as f32;
        // 揺れ: trauma の 2 乗（小さな揺れは目立たず、大きな揺れは強く）
        let s = g.trauma * g.trauma * 7.0;
        let n = |k: f32| (t * 37.0 + k).sin() * 0.6 + (t * 61.0 + k * 2.3).sin() * 0.4;
        self.shake = (n(0.0) * s, n(9.0) * s);
        let (vx, vy) = g.view_origin();
        let ox = (vx + self.shake.0).round() as i32;
        let oy = (vy + self.shake.1).round() as i32;
        let (oxf, oyf) = (ox as f32, oy as f32);
        let cv = &mut self.cv;
        cv.clear(0x101010);
        let mut mark = std::time::Instant::now();
        let mut prof = [0.0f64; 6];
        let mut lap = |k: usize, m: &mut std::time::Instant| {
            prof[k] += m.elapsed().as_secs_f64();
            *m = std::time::Instant::now();
        };
        terrain::draw_ground(cv, a, &g.map, ox, oy, t);
        g.fx.draw_ground(cv, oxf, oyf, t);

        // 死体（暗い血だまりと骨）
        for c in &g.corpses {
            let (x, y) = (c.x * PX - oxf, c.y * PX - oyf);
            let k = (1.0 - (c.t - 20.0).max(0.0) / 10.0).clamp(0.0, 1.0);
            let grow = (c.t * 3.0).min(1.0);
            cv.ellipse(x, y + 2.0, 11.0 * grow, 5.0 * grow, 0x3a0808, 0.55 * k);
            cv.fill_rect(x as i32 - 5, y as i32, 4, 2, 0xd8d0c0, k);
            cv.fill_rect(x as i32 + 2, y as i32 + 1, 3, 2, 0xc8c0b0, k);
        }

        // 落とし物（光の柱と名札）
        let mut lights: Vec<Light> = Vec::new();
        for l in &g.loot {
            let (x, y) = (l.x * PX - oxf, l.y * PX - oyf);
            // 落ちる時に跳ねる
            let hop = if l.t < 0.45 { ((l.t / 0.45) * std::f32::consts::PI).sin() * 18.0 } else { 0.0 };
            let c = if l.gold > 0 { 0xffd84a } else { l.rarity.color() };
            if l.gold == 0 && l.rarity >= Rarity::Magic {
                let h = match l.rarity {
                    Rarity::Unique => 140.0,
                    Rarity::Rare => 90.0,
                    _ => 40.0,
                };
                let pulse = 0.7 + 0.3 * (t * 3.0 + l.x).sin();
                for k in 0..4 {
                    let w = 6 - k;
                    cv.fill_rect(x as i32 - w / 2, (y - h) as i32, w, h as i32, c, 0.06 * pulse);
                }
                lights.push(Light { x: l.x * PX, y: l.y * PX, r: 60.0, color: col3(c).map(|v| v * 0.8) });
            }
            cv.glow(x, y - 4.0 - hop, 10.0, c, 0.5);
            let icon = if l.gold > 0 { "I_GoldCoin" } else { "I_Chest01" };
            if let Some(ic) = a.icons.get(icon) {
                cv.blit_scaled(ic, 0, 0, ic.w, ic.h, x - 8.0, y - 14.0 - hop, 17.0, 17.0, false, Blend::Normal);
            }
            if l.gold == 0 {
                let w = a.font.width(&l.name);
                let hover = g.hover_loot == Some(0);
                let _ = hover;
                cv.fill_rect(x as i32 - w / 2 - 3, y as i32 - 32, w + 6, 14, 0x000000, 0.7);
                cv.rect_outline(x as i32 - w / 2 - 3, y as i32 - 32, w + 6, 14, c, 0.5);
                a.font.draw(cv, x as i32 - w / 2, y as i32 - 31, &l.name, c, 1.0);
            }
        }

        lap(0, &mut mark);
        // 足元の y で並べる
        enum D {
            Prop(usize),
            Ent(u32),
            Me,
            Proj(u32),
        }
        self.props.clear();
        terrain::collect_props(&g.map, ox, oy, W, H, &mut self.props);
        let mut list: Vec<(f32, D)> = Vec::with_capacity(self.props.len() + g.ents.len() + 8);
        for (i, p) in self.props.iter().enumerate() {
            list.push((p.foot_y, D::Prop(i)));
        }
        for e in g.ents.values() {
            list.push((e.y * PX, D::Ent(e.id)));
        }
        list.push((g.me.y * PX, D::Me));
        for (id, p) in &g.projs {
            list.push((p.y * PX + 1.0, D::Proj(*id)));
        }
        list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut me_draw = None;
        for (_, d) in &list {
            match d {
                D::Prop(i) => terrain::draw_prop(cv, a, &g.map, &self.props[*i], ox, oy),
                D::Ent(id) => {
                    let e = &g.ents[id];
                    let (art, scale) = match e.kind {
                        EntKind::Player(c) => (Art::Lpc(class_art(c).into()), 1.0),
                        EntKind::Monster(m) => monster_art(m),
                        EntKind::Minion(m) => minion_art(m),
                    };
                    let elite = e.flags & flags::ELITE != 0;
                    let frozen = e.flags & flags::FROZEN != 0;
                    let windup = e.flags & flags::WINDUP != 0;
                    let mut tint = None;
                    if frozen {
                        tint = Some((0x9fe8ff, 0.55));
                    } else if matches!(e.kind, EntKind::Minion(MinionId::Skeleton)) {
                        tint = Some((0x9cff7a, 0.18));
                    }
                    let flash = if windup && (t * 20.0).sin() > 0.0 { 0.45f32.max(e.flash) } else { e.flash };
                    let x = e.x * PX - oxf + e.recoil.0;
                    let y = e.y * PX - oyf + e.recoil.1;
                    if elite {
                        // 強い敵のオーラ
                        cv.ellipse(x, y, 16.0 * scale, 6.0 * scale, 0x4060ff, 0.35 + 0.15 * (t * 5.0).sin());
                        cv.glow(x, y - 16.0 * scale, 26.0 * scale, 0x3050ff, 0.35);
                    }
                    if let EntKind::Monster(m) = e.kind
                        && m.is_boss()
                    {
                        cv.glow(x, y - 30.0, 60.0, 0xff3020, 0.25 + 0.1 * (t * 3.0).sin());
                    }
                    let fly = matches!(e.kind, EntKind::Monster(MonsterId::Bat | MonsterId::Ghost | MonsterId::Eyeball));
                    let z = if fly { 10.0 + (t * 6.0 + e.id as f32).sin() * 3.0 } else { 0.0 };
                    let moving = e.flags & flags::MOVING != 0;
                    draw_creature(cv, a, &art, scale, x, y, z, e.face, moving, e.walk_t, t + e.id as f32 * 0.37, e.act, flash, e.squash, e.dying, tint, 0.0);
                    // 頭の上: 名前・ライフ
                    if e.dying.is_none() {
                        match e.kind {
                            EntKind::Player(c) => {
                                if let Some((name, _, lv)) = g.names.get(id) {
                                    let s = format!("{name} Lv{lv}");
                                    let w = a.font.width(&s);
                                    a.font.draw_outlined(cv, x as i32 - w / 2, y as i32 - 66, &s, mix(c.color(), 0xffffff, 0.5), 0x000000, 1.0);
                                }
                                bar(cv, x, y - 52.0, 24.0, e.hp, e.hp_lag, 0x40e040);
                            }
                            EntKind::Monster(m) if !m.is_boss() => {
                                if e.hp < 0.999 || elite || g.hover == Some(*id) {
                                    let top = y - 46.0 * scale - z;
                                    bar(cv, x, top, if elite { 30.0 } else { 22.0 }, e.hp, e.hp_lag, if elite { 0x6080ff } else { 0xe03030 });
                                }
                            }
                            EntKind::Minion(_) => {
                                if e.hp < 0.999 {
                                    bar(cv, x, y - 46.0 * scale, 18.0, e.hp, e.hp_lag, 0x9cff7a);
                                }
                            }
                            _ => {}
                        }
                    }
                    if g.hover == Some(*id) || g.aim_target == Some(*id) {
                        // 狙っている敵の足元の輪
                        cv.ring(x, y, 14.0 * scale, 1.5, 0xff4040, 0.9, false, 0.45);
                    }
                }
                D::Me => {
                    let me = &g.me;
                    let mut z = 0.0;
                    if let Some(l) = &me.leap {
                        let k = l.t / l.dur;
                        z = (k * std::f32::consts::PI).sin() * l.height;
                    }
                    let x = me.x * PX - oxf;
                    let y = me.y * PX - oyf;
                    if me.buffed {
                        cv.glow(x, y - 20.0, 30.0, 0xff5a3c, 0.4);
                    }
                    let alpha_tint = if me.invuln && (t * 30.0).sin() > 0.3 { Some((0xffffff, 0.35)) } else { None };
                    let dying = if me.dead { Some(1.0) } else { None };
                    let mut act = me.act;
                    if me.whirl > 0.0 {
                        act = None;
                    }
                    let face = if me.whirl > 0.0 { t * 20.0 } else { me.face };
                    let art = Art::Lpc(class_art(g.sheet.class).into());
                    draw_creature(cv, a, &art, 1.0, x, y, z, face, me.moving, me.walk_t, t, act, me.flash, me.squash, dying, alpha_tint, 0.0);
                    me_draw = Some((x, y, z, face, act, dying));
                    // 暗い所だけ、自分のまわりを照らす
                    if self.ambient[0] < 0.9 {
                        lights.push(Light { x: me.x * PX, y: me.y * PX - 16.0, r: 150.0, color: [1.1, 0.95, 0.75] });
                    }
                }
                D::Proj(id) => {
                    let p = &g.projs[id];
                    let x = p.x * PX - oxf;
                    let y = p.y * PX - oyf - 14.0;
                    let c = proj_color(p.kind);
                    let ang = p.vy.atan2(p.vx);
                    let (ca, sa) = (ang.cos(), ang.sin());
                    // 地面の影
                    cv.ellipse(x, y + 14.0, 4.0, 2.0, 0x000000, 0.25);
                    match p.kind {
                        ProjKind::Arrow | ProjKind::TornadoArrow => {
                            cv.line(x - ca * 12.0, y - sa * 12.0, x, y, 1.0, 0x8a6a40, 1.0, false);
                            cv.line(x - ca * 3.0, y - sa * 3.0, x + ca * 2.0, y + sa * 2.0, 1.5, 0xffffff, 1.0, false);
                            cv.line(x - ca * 22.0, y - sa * 22.0, x - ca * 10.0, y - sa * 10.0, 1.0, c, 0.5, true);
                            if p.kind == ProjKind::TornadoArrow {
                                cv.glow(x, y, 14.0, 0x6ce06c, 0.7);
                                cv.ring(x, y, 6.0 + (t * 30.0).sin() * 2.0, 1.5, 0xd0ffd0, 0.8, true, 1.0);
                            }
                        }
                        ProjKind::Fireball => {
                            cv.glow(x, y, 22.0, c, 1.1);
                            cv.glow(x, y, 9.0, 0xffe0a0, 1.4);
                            cv.disc(x, y, 3.5, 0xffffff, 1.0);
                            lights.push(Light { x: p.x * PX, y: p.y * PX, r: 100.0, color: [1.6, 0.8, 0.3] });
                        }
                        ProjKind::BoneSpear => {
                            cv.line(x - ca * 26.0, y - sa * 26.0, x, y, 5.0, 0xb48cff, 0.35, true);
                            cv.line(x - ca * 16.0, y - sa * 16.0, x + ca * 4.0, y + sa * 4.0, 3.0, 0xe8e0d0, 1.0, false);
                            cv.line(x - ca * 2.0, y - sa * 2.0, x + ca * 6.0, y + sa * 6.0, 1.0, 0xffffff, 1.0, false);
                            lights.push(Light { x: p.x * PX, y: p.y * PX, r: 60.0, color: [0.7, 0.5, 1.0] });
                        }
                        ProjKind::BoneSpirit => {
                            let pulse = 1.0 + 0.2 * (t * 20.0).sin();
                            cv.glow(x, y, 18.0 * pulse, c, 1.0);
                            cv.disc(x, y, 5.0, 0xe8dcff, 1.0);
                            cv.fill_rect(x as i32 - 2, y as i32 - 1, 1, 2, 0x200040, 1.0);
                            cv.fill_rect(x as i32 + 1, y as i32 - 1, 1, 2, 0x200040, 1.0);
                            lights.push(Light { x: p.x * PX, y: p.y * PX, r: 80.0, color: [0.8, 0.5, 1.4] });
                        }
                        ProjKind::Trap => {
                            let yy = y + 10.0;
                            cv.disc(x, yy, 6.0, 0x3a3030, 1.0);
                            cv.ring(x, yy, 6.0, 1.0, 0x9a8070, 1.0, false, 1.0);
                            if (t * 8.0).sin() > 0.0 {
                                cv.glow(x, yy - 2.0, 8.0, 0xff3020, 1.4);
                            }
                            if p.vx == 0.0 && p.vy == 0.0 {
                                cv.ring(x, yy + 4.0, 1.4 * PX, 1.0, 0xff4020, 0.25, true, 0.55);
                            }
                        }
                        ProjKind::IceBolt | ProjKind::FireBolt | ProjKind::LightningBolt => {
                            cv.glow(x, y, 14.0, c, 1.0);
                            cv.disc(x, y, 3.0, 0xffffff, 1.0);
                            cv.line(x - ca * 14.0, y - sa * 14.0, x, y, 3.0, c, 0.5, true);
                            lights.push(Light { x: p.x * PX, y: p.y * PX, r: 60.0, color: col3(c).map(|v| v * 1.2) });
                        }
                        ProjKind::BossOrb => {
                            let pulse = 1.0 + 0.25 * (t * 14.0).sin();
                            cv.glow(x, y, 28.0 * pulse, c, 1.1);
                            cv.disc(x, y, 6.0, 0xffd0ff, 1.0);
                            lights.push(Light { x: p.x * PX, y: p.y * PX, r: 110.0, color: [1.2, 0.4, 1.6] });
                        }
                    }
                }
            }
        }

        lap(1, &mut mark);
        // 木や壁の後ろでも自分が見えるように、薄く上から重ねる
        if let Some((x, y, z, face, act, dying)) = me_draw {
            let art = Art::Lpc(class_art(g.sheet.class).into());
            draw_creature(cv, a, &art, 1.0, x, y, z, face, g.me.moving, g.me.walk_t, t, act, 0.0, 0.0, dying, None, 0.35);
        }
        g.fx.draw_air(cv, oxf, oyf, t);
        lights.extend(g.fx.lights.iter().copied());
        lap(2, &mut mark);

        // 光: 地方ごとの明るさ（ゆっくり変える）
        let target = biome_ambient(Map::biome_at(g.me.x, g.me.y));
        let k = (dt * 1.5).min(1.0);
        for i in 0..3 {
            self.ambient[i] += (target[i] - self.ambient[i]) * k;
        }
        if self.ambient.iter().any(|v| (v - 1.0).abs() > 0.02) || !lights.is_empty() && self.ambient[0] < 0.98 {
            self.light_pass(&lights, oxf, oyf);
        }
        lap(3, &mut mark);
        self.bloom_pass();
        lap(4, &mut mark);
        for k in 0..6 {
            self.prof[k] += prof[k];
        }

        // 数字
        g.fx.draw_numbers(&mut self.cv, &a.font, oxf, oyf);
    }

    /// 光の地図（半分の大きさ）を作り、画面に掛ける。光は暗い所ほど強く効く。
    fn light_pass(&mut self, lights: &[Light], oxf: f32, oyf: f32) {
        let amb = self.ambient;
        let dark = 1.0 - (amb[0] + amb[1] + amb[2]) / 3.0;
        let gain = (dark.max(0.0) * 1.8 + 0.1).min(1.2);
        for c in self.light.iter_mut() {
            *c = amb;
        }
        for l in lights {
            let (lx, ly) = ((l.x - oxf) / 2.0, (l.y - oyf) / 2.0);
            let r = l.r / 2.0;
            let x0 = (lx - r).floor().max(0.0) as i32;
            let x1 = ((lx + r).ceil() as i32).min(LW);
            let y0 = (ly - r).floor().max(0.0) as i32;
            let y1 = ((ly + r).ceil() as i32).min(LH);
            let inv = 1.0 / (r * r);
            let col = l.color.map(|v| v * gain * 0.6);
            for yy in y0..y1 {
                let dy2 = (yy as f32 + 0.5 - ly).powi(2);
                let row = (yy * LW) as usize;
                for xx in x0..x1 {
                    let d2 = ((xx as f32 + 0.5 - lx).powi(2) + dy2) * inv;
                    if d2 < 1.0 {
                        let f = (1.0 - d2) * (1.0 - d2);
                        let c = &mut self.light[row + xx as usize];
                        c[0] += col[0] * f;
                        c[1] += col[1] * f;
                        c[2] += col[2] * f;
                    }
                }
            }
        }
        // 整数の掛け算にして画面へ
        let cv = &mut self.cv;
        for ly in 0..LH {
            for lx in 0..LW {
                let m = self.light[(ly * LW + lx) as usize];
                let mul = m.map(|v| (v.min(1.5) * 256.0) as u32);
                let add = m.map(|v| ((v - 1.35).max(0.0) * 40.0).min(60.0) as u32);
                for dy in 0..2 {
                    let i = ((ly * 2 + dy) * W + lx * 2) as usize;
                    for p in &mut cv.px[i..i + 2] {
                        let c = *p;
                        let r = ((((c >> 16) & 255) * mul[0]) >> 8) + add[0];
                        let g = ((((c >> 8) & 255) * mul[1]) >> 8) + add[1];
                        let b = (((c & 255) * mul[2]) >> 8) + add[2];
                        *p = (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
                    }
                }
            }
        }
    }

    /// 明るい所をぼかして足す（光がにじむ）。1/4 の大きさで計算し、光のない所は飛ばすので軽い。
    fn bloom_pass(&mut self) {
        let cv = &mut self.cv;
        let (bw, bh) = (W / 4, H / 4);
        let mut any = false;
        for by in 0..bh {
            for bx in 0..bw {
                let mut acc = [0u32; 3];
                for yy in 0..4 {
                    let row = ((by * 4 + yy) * W + bx * 4) as usize;
                    for &p in &cv.px[row..row + 4] {
                        let r = (p >> 16) & 255;
                        let g = (p >> 8) & 255;
                        let b = p & 255;
                        let lum = (r * 77 + g * 150 + b * 29) >> 8;
                        if lum > 232 {
                            let k = (lum - 232) * 2;
                            acc[0] += r * k;
                            acc[1] += g * k;
                            acc[2] += b * k;
                        }
                    }
                }
                if acc[0] + acc[1] + acc[2] > 0 {
                    any = true;
                }
                self.bloom[(by * bw + bx) as usize] = acc.map(|v| v as f32 / (16.0 * 40.0));
            }
        }
        if !any {
            return;
        }
        for _ in 0..2 {
            for y in 0..bh {
                for x in 0..bw {
                    let mut s = [0.0f32; 3];
                    for d in -2..=2 {
                        let c = self.bloom[(y * bw + (x + d).clamp(0, bw - 1)) as usize];
                        s[0] += c[0];
                        s[1] += c[1];
                        s[2] += c[2];
                    }
                    self.bloom2[(y * bw + x) as usize] = s.map(|v| v / 5.0);
                }
            }
            for y in 0..bh {
                for x in 0..bw {
                    let mut s = [0.0f32; 3];
                    for d in -2..=2 {
                        let c = self.bloom2[((y + d).clamp(0, bh - 1) * bw + x) as usize];
                        s[0] += c[0];
                        s[1] += c[1];
                        s[2] += c[2];
                    }
                    self.bloom[(y * bw + x) as usize] = s.map(|v| v / 5.0);
                }
            }
        }
        for by in 0..bh {
            for bx in 0..bw {
                let b = self.bloom[(by * bw + bx) as usize];
                if b[0] + b[1] + b[2] < 1.5 {
                    continue;
                }
                let add = b.map(|v| v.min(255.0) as u32);
                for yy in 0..4 {
                    let i = ((by * 4 + yy) * W + bx * 4) as usize;
                    for p in &mut cv.px[i..i + 4] {
                        let c = *p;
                        let r = (((c >> 16) & 255) + add[0]).min(255);
                        let g = (((c >> 8) & 255) + add[1]).min(255);
                        let bb = ((c & 255) + add[2]).min(255);
                        *p = (r << 16) | (g << 8) | bb;
                    }
                }
            }
        }
    }

    /// 画面全体: 四隅を暗く・痛い時の赤・閃光・倒れた時の白黒。
    pub fn post(&mut self, g: &Game) {
        let mark = std::time::Instant::now();
        let low = 1.0 - (g.life / g.stats.max_life().max(1.0)).clamp(0.0, 1.0);
        let pulse = if low > 0.65 { (g.time as f32 * 6.0).sin() * 0.5 + 0.5 } else { 0.0 };
        let red = (g.hurt_vignette + pulse * (low - 0.65) * 2.0).min(1.0);
        let (fc, fa) = g.screen_flash;
        let gray = g.me.dead;
        let whole = gray || fa > 0.0;
        // 赤は 0..256 の整数で
        let red_k = (red * 0.9 * 256.0) as u32;
        let (fr, fg, fb) = ((fc >> 16) & 255, (fc >> 8) & 255, fc & 255);
        let fk = (fa * 0.6 * 256.0) as u32;
        for (i, p) in self.cv.px.iter_mut().enumerate() {
            let v = self.vignette[i] as u32;
            if v == 0 && !whole {
                continue;
            }
            let mut r = (*p >> 16) & 255;
            let mut gg = (*p >> 8) & 255;
            let mut b = *p & 255;
            if gray {
                let l = (r * 30 + gg * 55 + b * 15) / 100 * 7 / 10;
                (r, gg, b) = (l, l, l);
            }
            if v > 0 {
                // 暗く（最大 55%）
                let k = 256 - v * 141 / 255;
                r = r * k >> 8;
                gg = gg * k >> 8;
                b = b * k >> 8;
                if red_k > 0 {
                    let rk = v * red_k / 255;
                    r = (r * (256 - rk) + 0xb0 * rk) >> 8;
                    gg = gg * (256 - rk) >> 8;
                    b = b * (256 - rk) >> 8;
                }
            }
            if fk > 0 {
                r = (r * (256 - fk) + fr * fk) >> 8;
                gg = (gg * (256 - fk) + fg * fk) >> 8;
                b = (b * (256 - fk) + fb * fk) >> 8;
            }
            *p = (r << 16) | (gg << 8) | b;
        }
        self.prof[5] += mark.elapsed().as_secs_f64();
    }
}

fn bar(cv: &mut Canvas, x: f32, y: f32, w: f32, hp: f32, lag: f32, c: u32) {
    let x0 = (x - w / 2.0) as i32;
    let y0 = y as i32;
    cv.fill_rect(x0 - 1, y0 - 1, w as i32 + 2, 5, 0x000000, 0.8);
    cv.fill_rect(x0, y0, (w * lag) as i32, 3, 0xffe8a0, 0.9);
    cv.fill_rect(x0, y0, (w * hp) as i32, 3, c, 1.0);
    cv.fill_rect(x0, y0, (w * hp) as i32, 1, 0xffffff, 0.3);
}

/// 生き物を 1 つ描く。`x, y` は足元（画面）、`z` は浮いている高さ。
#[allow(clippy::too_many_arguments)]
pub fn draw_creature(
    cv: &mut Canvas,
    a: &Assets,
    art: &Art,
    scale: f32,
    x: f32,
    y: f32,
    z: f32,
    face: f32,
    moving: bool,
    walk_t: f32,
    time: f32,
    act: Option<(Act, f32, f32)>,
    flash: f32,
    squash: f32,
    dying: Option<f32>,
    tint: Option<(u32, f32)>,
    ghost: f32,
) {
    let row = dir_row(face);
    let (anim, row, frame, foot): (&Anim, i32, u32, f32) = match art {
        Art::Lpc(name) => {
            let Some(l) = a.lpc.get(name) else { return };
            if let Some(d) = dying {
                let n = l.hurt.count(0);
                ((&l.hurt), 0, ((d / 0.1) as u32).min(n.saturating_sub(1)), 61.0)
            } else if let Some((k, t, dur)) = act {
                let an = if k == Act::Attack { &l.attack } else { &l.cast };
                let n = an.count(row);
                let f = ((t / dur.max(0.05)) * n as f32) as u32;
                (an, row, f.min(n.saturating_sub(1)), if an.fw == 192 { 125.0 } else { 61.0 })
            } else if moving {
                let n = l.walk.count(row).max(2);
                (&l.walk, row, 1 + ((walk_t * 4.2) as u32 % (n - 1)), 61.0)
            } else {
                (&l.walk, row, 0, 61.0)
            }
        }
        Art::Sheet { walk, attack } => {
            let w = &a.sheets[walk];
            let an = match (act, attack) {
                (Some(_), Some(at)) if dying.is_none() => &a.sheets[at],
                _ => w,
            };
            let r = if an.rows() >= 4 { row } else { 0 };
            let n = an.count(r);
            let f = match act {
                Some((_, t, dur)) if !std::ptr::eq(an, w) => (((t / dur.max(0.05)) * n as f32) as u32).min(n.saturating_sub(1)),
                _ => (time * 8.0) as u32 % n.max(1),
            };
            (an, r, f, (w.foot as f32 - 2.0).max(an.fh as f32 * 0.5))
        }
    };
    let (sx, sy) = anim.rect(row, frame);
    let fw = anim.fw as f32;
    let fh = anim.fh as f32;
    // つぶれ・伸び（当たった時）
    let kx = scale * (1.0 + 0.16 * squash);
    let ky = scale * (1.0 - 0.14 * squash);
    let mut alpha = 1.0;
    let mut kyd = ky;
    if let Some(d) = dying {
        if matches!(art, Art::Sheet { .. }) {
            kyd = ky * (1.0 - d / 0.5).max(0.0);
            alpha = (1.0 - d / 0.5).max(0.0);
        } else {
            alpha = (1.0 - (d - 0.7) / 0.5).clamp(0.0, 1.0);
        }
    }
    if alpha <= 0.0 || kyd <= 0.0 {
        return;
    }
    // 影
    if ghost <= 0.0 {
        cv.ellipse(x, y, 11.0 * scale, 4.0 * scale, 0x000000, 0.3 * alpha);
    }
    let dw = fw * kx;
    let dh = fh * kyd;
    let dx = x - fw / 2.0 * kx;
    let dy = y - z - foot * kyd;
    let blend = if ghost > 0.0 {
        Blend::Alpha(ghost)
    } else if flash > 0.0 {
        Blend::Flash(flash.min(1.0))
    } else if let Some((c, k)) = tint {
        Blend::Tint(c, k)
    } else if alpha < 1.0 {
        Blend::Alpha(alpha)
    } else {
        Blend::Normal
    };
    cv.blit_scaled(&anim.sheet, sx, sy, anim.fw, anim.fh, dx, dy, dw, dh, false, blend);
}

/// タイトル画面の飾り: 職業の絵を大きく描く。
pub fn draw_class_preview(cv: &mut Canvas, a: &Assets, class: ClassId, t: f32) {
    let art = Art::Lpc(class_art(class).into());
    let phase = (t / 2.4) as u32 % 3;
    let local = t % 2.4;
    let (moving, act) = match phase {
        0 => (true, None),
        1 => (false, Some((if matches!(class, ClassId::Warrior | ClassId::Ranger) { Act::Attack } else { Act::Cast }, local % 0.8, 0.8))),
        _ => (false, None),
    };
    let face = match phase {
        0 => std::f32::consts::FRAC_PI_2,
        _ => 0.0,
    };
    draw_creature(cv, a, &art, 3.0, W as f32 / 2.0, H as f32 * 0.78, 0.0, face, moving, t * 1.5, t, act, 0.0, 0.0, None, None, 0.0);
}
