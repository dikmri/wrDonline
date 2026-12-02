//! 画面の上に重ねるもの: ライフとマナの玉・技の枠・経験値・小さな地図・ボスの体力・チャット・
//! そしてメニュー（キャラクター・技・パッシブツリー・操作説明）。マウスでもパッドでも動かせる。

use gilrs::Button;
use kargui::Key;
use wrd_shared::data::SkillId;
use wrd_shared::items::{Item, Slot};
use wrd_shared::map::Map;
use wrd_shared::proto::{EntKind, C2S};
use wrd_shared::stats::Stat;
use wrd_shared::tree::NodeKind;
use wrd_shared::xp_to_next;

use crate::assets::Assets;
use crate::audio::Audio;
use crate::game::{base_icon, skill_icon, Game, Panel, PX};
use crate::gfx::{mix, Blend, Canvas, Font, Sprite, H, W};
use crate::input::{Device, Input};

const ORB_R: f32 = 27.0;
const SLOT: i32 = 30;
const SLOT_Y: i32 = 324;

fn slot_x(i: usize) -> i32 {
    let total = 4 * SLOT + 3 * 4;
    W / 2 - total / 2 + i as i32 * (SLOT + 4)
}

// パネルの場所
const CP: (i32, i32, i32, i32) = (8, 8, 300, 306);
const SP: (i32, i32, i32, i32) = (332, 8, 300, 306);
const INV_X: i32 = CP.0 + 14;
const INV_Y: i32 = CP.1 + 140;
const CELL: i32 = 34;
const INV_COLS: i32 = 8;

/// マウスが HUD の上か（そこでは技を出さない）。
pub fn mouse_over_hud(g: &Game, m: (f32, f32)) -> bool {
    let (x, y) = (m.0 as i32, m.1 as i32);
    if y >= SLOT_Y - 6 && x >= slot_x(0) - 4 && x <= slot_x(3) + SLOT + 4 {
        return true;
    }
    let inr = |r: (i32, i32, i32, i32)| x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3;
    match g.panel {
        Panel::Character => inr(CP),
        Panel::Skills => inr(SP),
        Panel::Tree | Panel::Help => true,
        Panel::None => false,
    }
}

fn label(n: usize, pad: bool) -> &'static str {
    if pad {
        ["X", "Y", "B", "LB"][n]
    } else {
        ["左", "右", "Q", "E"][n]
    }
}

fn window(cv: &mut Canvas, f: &Font, r: (i32, i32, i32, i32), title: &str) {
    cv.fill_rect(r.0, r.1, r.2, r.3, 0x0c0a10, 0.88);
    cv.rect_outline(r.0, r.1, r.2, r.3, 0x8a7040, 1.0);
    cv.rect_outline(r.0 + 2, r.1 + 2, r.2 - 4, r.3 - 4, 0x3a2e20, 1.0);
    cv.fill_rect(r.0 + 3, r.1 + 3, r.2 - 6, 16, 0x2a1e14, 1.0);
    let w = f.width(title);
    f.draw_outlined(cv, r.0 + r.2 / 2 - w / 2, r.1 + 5, title, 0xffe0a0, 0x000000, 1.0);
}

fn orb(cv: &mut Canvas, cx: f32, cy: f32, frac: f32, c: u32, t: f32) {
    cv.disc(cx, cy, ORB_R + 3.0, 0x1a1410, 1.0);
    cv.ring(cx, cy, ORB_R + 2.0, 2.0, 0x8a7040, 1.0, false, 1.0);
    cv.disc(cx, cy, ORB_R, 0x080608, 1.0);
    // 液体の高さ（表面が揺れる）
    let level = cy + ORB_R - frac.clamp(0.0, 1.0) * ORB_R * 2.0;
    let x0 = (cx - ORB_R) as i32;
    let x1 = (cx + ORB_R) as i32;
    for x in x0..=x1 {
        let dx = x as f32 + 0.5 - cx;
        let half = (ORB_R * ORB_R - dx * dx).max(0.0).sqrt();
        let top = level + (dx * 0.2 + t * 3.0).sin() * 1.5;
        let ys = top.max(cy - half) as i32;
        let ye = (cy + half) as i32;
        for y in ys..ye {
            let k = (y as f32 - (cy - ORB_R)) / (ORB_R * 2.0);
            cv.put(x, y, mix(c, 0x000000, k * 0.5), 1.0);
        }
        if (top as i32) >= (cy - half) as i32 && frac > 0.02 {
            cv.put(x, top as i32, mix(c, 0xffffff, 0.5), 1.0);
        }
    }
    // つや
    cv.ellipse(cx - 9.0, cy - 12.0, 7.0, 4.0, 0xffffff, 0.18);
}

/// アイテムの説明（名前・種類・能力）を、場所 (x, y) の近くに描く。
pub fn item_tooltip(cv: &mut Canvas, f: &Font, it: &Item, x: i32, y: i32, extra: &str) {
    let mut lines: Vec<(String, u32)> = vec![(it.name.clone(), it.rarity.color()), (format!("{} ・ {}  (iLv {})", it.rarity.name_ja(), it.base.name_ja(), it.ilvl), 0xa0a0a0)];
    for m in it.base.implicit(it.ilvl) {
        lines.push((m.stat.describe(m.value), 0xd0d0d0));
    }
    for m in &it.mods {
        lines.push((m.stat.describe(m.value), 0x8fb0ff));
    }
    lines.push((format!("売値 {}G", it.value()), 0xffd84a));
    if !extra.is_empty() {
        lines.push((extra.to_string(), 0x909090));
    }
    tooltip(cv, f, &lines, x, y);
}

pub fn tooltip(cv: &mut Canvas, f: &Font, lines: &[(String, u32)], x: i32, y: i32) {
    let w = lines.iter().map(|l| f.width(&l.0)).max().unwrap_or(0) + 10;
    let h = lines.len() as i32 * 13 + 8;
    let x = x.min(W - w - 2).max(2);
    let y = y.min(H - h - 2).max(2);
    cv.fill_rect(x, y, w, h, 0x08060c, 0.94);
    cv.rect_outline(x, y, w, h, lines.first().map(|l| l.1).unwrap_or(0xffffff), 0.8);
    for (i, (s, c)) in lines.iter().enumerate() {
        f.draw(cv, x + 5, y + 4 + i as i32 * 13, s, *c, 1.0);
    }
}

fn icon(cv: &mut Canvas, a: &Assets, name: &str, x: i32, y: i32, size: i32, blend: Blend) {
    if let Some(s) = a.icons.get(name) {
        let s: &Sprite = s;
        cv.blit_scaled(s, 0, 0, s.w, s.h, x as f32, y as f32, size as f32, size as f32, false, blend);
    }
}

/// 文を幅 `w` で折り返す。
fn wrap(f: &Font, s: &str, w: i32) -> Vec<String> {
    let mut out = vec![String::new()];
    for ch in s.chars() {
        let cur = out.last_mut().unwrap();
        cur.push(ch);
        if f.width(cur) > w {
            let c = cur.pop().unwrap();
            out.push(c.to_string());
        }
    }
    out
}

pub fn draw(cv: &mut Canvas, a: &Assets, g: &mut Game, input: &Input, minimap: &Sprite) {
    let f = &a.font;
    let t = g.time as f32;
    let pad = input.device == Device::Pad;

    // ── 左上: 名前とレベル ──
    let s = &g.sheet;
    let head = format!("{}  Lv{} {}", s.name, s.level, s.class.name_ja());
    f.draw_outlined(cv, 6, 5, &head, mix(s.class.color(), 0xffffff, 0.5), 0x000000, 1.0);
    f.draw_outlined(cv, 6, 19, &format!("{} G", s.gold), 0xffd84a, 0x000000, 1.0);
    let mut yy = 33;
    let blink = (t * 4.0).sin() > -0.3;
    if s.passive_points > 0 && blink {
        f.draw_outlined(cv, 6, yy, &format!("パッシブ +{}  ({})", s.passive_points, if pad { "Back" } else { "P" }), 0x9fe8ff, 0x000000, 1.0);
        yy += 13;
    }
    if s.skill_points > 0 && blink {
        f.draw_outlined(cv, 6, yy, &format!("スキル +{}  ({})", s.skill_points, if pad { "Start→RB" } else { "K" }), 0x9fe8ff, 0x000000, 1.0);
        yy += 13;
    }
    if g.show_fps {
        let txt = if g.online { format!("{:.0} fps  ping {:.0}ms", g.fps, g.ping_ms) } else { format!("{:.0} fps  ひとり", g.fps) };
        f.draw_outlined(cv, 6, yy, &txt, 0xc0ffc0, 0x000000, 1.0);
    }

    // ── 右上: 小さな地図 ──
    let (mx0, my0, ms) = (W - 98, 4, 94);
    cv.fill_rect(mx0 - 2, my0 - 2, ms + 4, ms + 4, 0x000000, 0.7);
    cv.rect_outline(mx0 - 2, my0 - 2, ms + 4, ms + 4, 0x8a7040, 1.0);
    let span = 62.0; // 何タイル分見せるか
    let k = ms as f32 / span;
    let (cx, cy) = (g.me.x - span / 2.0, g.me.y - span / 2.0);
    for py in 0..ms {
        for px in 0..ms {
            let tx = (cx + px as f32 / k) as i32;
            let ty = (cy + py as f32 / k) as i32;
            if tx >= 0 && ty >= 0 && tx < minimap.w && ty < minimap.h {
                let c = minimap.px[(ty * minimap.w + tx) as usize] & 0xffffff;
                cv.put(mx0 + px, my0 + py, c, 0.8);
            }
        }
    }
    let dot = |cv: &mut Canvas, x: f32, y: f32, c: u32, s: i32| {
        let px = mx0 as f32 + (x - cx) * k;
        let py = my0 as f32 + (y - cy) * k;
        if px >= mx0 as f32 && py >= my0 as f32 && px < (mx0 + ms) as f32 && py < (my0 + ms) as f32 {
            cv.fill_rect(px as i32 - s / 2, py as i32 - s / 2, s, s, c, 1.0);
        }
    };
    for l in &g.loot {
        if l.gold == 0 && l.rarity >= wrd_shared::items::Rarity::Rare {
            dot(cv, l.x, l.y, l.rarity.color(), 2);
        }
    }
    for e in g.ents.values() {
        let (c, s) = match e.kind {
            EntKind::Monster(m) if m.is_boss() => (0xff2020, 5),
            EntKind::Monster(_) => (0xe04040, 2),
            EntKind::Player(_) => (0x40ff60, 3),
            EntKind::Minion(_) => (0x9cff7a, 1),
        };
        dot(cv, e.x, e.y, c, s);
    }
    // ボスの方角（地図の外なら端に矢印）
    for (b, bx, by) in wrd_shared::map::boss_spots() {
        let _ = b;
        let (dx, dy) = (bx - g.me.x, by - g.me.y);
        if dx.abs() > span / 2.0 || dy.abs() > span / 2.0 {
            let l = dx.abs().max(dy.abs());
            let (ex, ey) = (g.me.x + dx / l * span * 0.46, g.me.y + dy / l * span * 0.46);
            dot(cv, ex, ey, 0xff6020, 3);
        } else {
            dot(cv, bx, by, 0xff6020, 4);
        }
    }
    if (t * 4.0).sin() > -0.5 {
        dot(cv, g.me.x, g.me.y, 0xffffff, 3);
    }
    let zone = Map::biome_at(g.me.x, g.me.y).name_ja();
    let zw = f.width(zone);
    f.draw_outlined(cv, mx0 + ms / 2 - zw / 2, my0 + ms + 4, zone, 0xe8e0c0, 0x000000, 1.0);

    // ── 上: ボスか、狙っている敵 ──
    let boss = g.boss.as_ref().and_then(|(id, name)| g.ents.get(id).map(|e| (name.clone(), e.hp, e.hp_lag)));
    if let Some((name, hp, lag)) = boss {
        let w = 300;
        let x0 = W / 2 - w / 2;
        let nw = f.width(&name);
        f.draw_outlined(cv, W / 2 - nw / 2, 6, &name, 0xff7060, 0x000000, 1.0);
        cv.fill_rect(x0 - 2, 20, w + 4, 10, 0x000000, 0.85);
        cv.fill_rect(x0, 22, (w as f32 * lag) as i32, 6, 0xffe8a0, 1.0);
        cv.fill_rect(x0, 22, (w as f32 * hp) as i32, 6, 0xc01818, 1.0);
        cv.fill_rect(x0, 22, (w as f32 * hp) as i32, 2, 0xff6060, 1.0);
    } else if let Some(e) = g.hover.and_then(|id| g.ents.get(&id)) {
        if let EntKind::Monster(m) = e.kind {
            let elite = e.flags & wrd_shared::proto::flags::ELITE != 0;
            let name = format!("{}{}  Lv{}", if elite { "精鋭 " } else { "" }, m.def().name_ja, e.level);
            let nw = f.width(&name);
            f.draw_outlined(cv, W / 2 - nw / 2, 6, &name, if elite { 0x8fa8ff } else { 0xffffff }, 0x000000, 1.0);
            let w = 160;
            cv.fill_rect(W / 2 - w / 2 - 1, 20, w + 2, 6, 0x000000, 0.8);
            cv.fill_rect(W / 2 - w / 2, 21, (w as f32 * e.hp) as i32, 4, 0xc01818, 1.0);
        }
    }

    // ── 下: 玉・技・経験値 ──
    let ml = g.stats.max_life().max(1.0);
    let mm = g.stats.max_mana().max(1.0);
    orb(cv, ORB_R + 6.0, H as f32 - ORB_R - 6.0, g.life / ml, 0xc81a1a, t);
    orb(cv, W as f32 - ORB_R - 6.0, H as f32 - ORB_R - 6.0, g.mana / mm, 0x2250e0, t + 1.0);
    let lt = format!("{:.0}/{:.0}", g.life.max(0.0), ml);
    let mt = format!("{:.0}/{:.0}", g.mana.max(0.0), mm);
    f.draw_outlined(cv, (ORB_R + 6.0) as i32 - f.width(&lt) / 2, H - 22 - 26, &lt, 0xffd0d0, 0x000000, 1.0);
    f.draw_outlined(cv, W - (ORB_R + 6.0) as i32 - f.width(&mt) / 2, H - 22 - 26, &mt, 0xd0d8ff, 0x000000, 1.0);

    let need = xp_to_next(s.level).max(1) as f32;
    let xp = (s.xp as f32 / need).clamp(0.0, 1.0);
    let (bx0, bx1) = (70, W - 70);
    cv.fill_rect(bx0 - 1, SLOT_Y - 8, bx1 - bx0 + 2, 5, 0x000000, 0.8);
    cv.fill_rect(bx0, SLOT_Y - 7, ((bx1 - bx0) as f32 * xp) as i32, 3, 0xc8a0ff, 1.0);
    for k in 1..10 {
        cv.fill_rect(bx0 + (bx1 - bx0) * k / 10, SLOT_Y - 7, 1, 3, 0x000000, 0.6);
    }

    for i in 0..4 {
        let x = slot_x(i);
        cv.fill_rect(x - 1, SLOT_Y - 1, SLOT + 2, SLOT + 2, 0x000000, 0.9);
        cv.rect_outline(x - 2, SLOT_Y - 2, SLOT + 4, SLOT + 4, 0x8a7040, 1.0);
        if let Some(sk) = s.slots[i] {
            let def = sk.def();
            let no_mana = g.mana < def.mana && sk != SkillId::RaiseSkeleton;
            icon(cv, a, skill_icon(sk), x, SLOT_Y, SLOT, if no_mana { Blend::Tint(0x2040ff, 0.5) } else { Blend::Normal });
            let cd = g.me.cds.get(&sk).copied().unwrap_or(0.0);
            if cd > 0.0 && def.cooldown > 0.0 {
                let frac = (cd / (def.cooldown * g.stats.cooldown_mult())).clamp(0.0, 1.0);
                let h = (SLOT as f32 * frac) as i32;
                cv.fill_rect(x, SLOT_Y + SLOT - h, SLOT, h, 0x000000, 0.65);
                let txt = format!("{cd:.1}");
                f.draw_outlined(cv, x + SLOT / 2 - f.width(&txt) / 2, SLOT_Y + 9, &txt, 0xffffff, 0x000000, 1.0);
            } else if cd > -0.15 && def.cooldown > 0.0 {
                // 使えるようになった瞬間に光る
                cv.fill_rect(x, SLOT_Y, SLOT, SLOT, 0xffffff, 0.5);
            }
        }
        let lb = label(i, pad);
        f.draw_outlined(cv, x + 1, SLOT_Y + SLOT - 11, lb, 0xffe0a0, 0x000000, 1.0);
    }

    // ── チャット（左下） ──
    let typing = g.chat_input.is_some();
    let mut y = SLOT_Y - 26;
    if let Some(s) = &g.chat_input {
        cv.fill_rect(4, y, 300, 14, 0x000000, 0.75);
        cv.rect_outline(4, y, 300, 14, 0xffe0a0, 0.7);
        let caret = if (t * 3.0).sin() > 0.0 { "|" } else { "" };
        f.draw(cv, 8, y + 1, &format!("> {s}{caret}"), 0xffffff, 1.0);
        y -= 14;
    }
    for line in g.chat.iter().rev().take(if typing { 12 } else { 6 }) {
        let alpha = if typing { 1.0 } else { (1.0 - (line.t - 10.0) / 2.0).clamp(0.0, 1.0) };
        if alpha <= 0.0 {
            continue;
        }
        let w = f.width(&line.text);
        cv.fill_rect(4, y, w + 6, 13, 0x000000, 0.45 * alpha);
        f.draw(cv, 7, y, &line.text, line.color, alpha);
        y -= 13;
    }

    // ── 真ん中の知らせ ──
    let mut ty = 70;
    for tt in &g.toasts {
        let life = if tt.big { 3.5 } else { 2.2 };
        let a_ = (1.0 - (tt.t - life + 0.5).max(0.0) / 0.5).clamp(0.0, 1.0);
        let rise = (1.0 - (tt.t / 0.15).min(1.0)) * 8.0;
        if tt.big {
            let w = f.width(&tt.text) * 2;
            f.draw_big(cv, W / 2 - w / 2, ty + rise as i32, &tt.text, 2, tt.color, 0x000000, a_);
            ty += 28;
        } else {
            let w = f.width(&tt.text);
            f.draw_outlined(cv, W / 2 - w / 2, ty + rise as i32, &tt.text, tt.color, 0x000000, a_);
            ty += 15;
        }
    }

    if g.me.dead {
        let s = "倒れた……";
        let w = f.width(s) * 3;
        f.draw_big(cv, W / 2 - w / 2, H / 2 - 40, s, 3, 0xff4040, 0x000000, 1.0);
        let s2 = if pad { "Ⓐ で町へ戻る" } else { "Enter で町へ戻る" };
        let w2 = f.width(s2);
        f.draw_outlined(cv, W / 2 - w2 / 2, H / 2 + 4, s2, 0xffffff, 0x000000, 1.0);
    }

    // 最初の 12 秒だけ操作のヒント
    if g.time < 12.0 && g.panel == Panel::None {
        let s = if pad { "左スティック:移動  X/Y/B/LB:技  Ⓐ:拾う  Start:持ち物  Back:ツリー" } else { "WASD:移動  左/右クリック・Q・E:技  F:拾う  I:持ち物  K:技  P:ツリー  H:説明" };
        let w = f.width(s);
        let a_ = (1.0 - (g.time as f32 - 10.0) / 2.0).clamp(0.0, 1.0);
        cv.fill_rect(W / 2 - w / 2 - 4, 44, w + 8, 14, 0x000000, 0.6 * a_);
        f.draw(cv, W / 2 - w / 2, 45, s, 0xffffff, a_);
    }

    match g.panel {
        Panel::Character => character_panel(cv, a, g, input),
        Panel::Skills => skills_panel(cv, a, g, input),
        Panel::Tree => tree_panel(cv, a, g, input),
        Panel::Help => help_panel(cv, a, pad),
        Panel::None => {}
    }
    if let Some(e) = &g.disconnected {
        cv.fill_rect(0, H / 2 - 30, W, 60, 0x000000, 0.85);
        let s = format!("切断: {e}");
        let w = f.width(&s);
        f.draw_outlined(cv, W / 2 - w / 2, H / 2 - 14, &s, 0xff8080, 0x000000, 1.0);
        let s2 = "Esc でタイトルへ";
        f.draw_outlined(cv, W / 2 - f.width(s2) / 2, H / 2 + 2, s2, 0xffffff, 0x000000, 1.0);
    }
}

fn inv_cell(i: usize) -> (i32, i32) {
    (INV_X + (i as i32 % INV_COLS) * CELL, INV_Y + (i as i32 / INV_COLS) * CELL)
}

fn equip_cell(i: usize) -> (i32, i32) {
    (CP.0 + 14 + i as i32 * 56, CP.1 + 26)
}

fn character_panel(cv: &mut Canvas, a: &Assets, g: &Game, input: &Input) {
    let f = &a.font;
    window(cv, f, CP, "キャラクター");
    let s = &g.sheet;
    let m = (input.mouse.0 as i32, input.mouse.1 as i32);
    let pad = input.device == Device::Pad;
    let mut tip: Option<(&Item, i32, i32, &str)> = None;
    for (i, slot) in Slot::ALL.iter().enumerate() {
        let (x, y) = equip_cell(i);
        cv.fill_rect(x, y, CELL, CELL, 0x1a1420, 1.0);
        cv.rect_outline(x, y, CELL, CELL, 0x5a4a30, 1.0);
        let it = s.equipped.iter().find(|(sl, _)| sl == slot).map(|(_, it)| it);
        if let Some(it) = it {
            cv.fill_rect(x + 1, y + 1, CELL - 2, CELL - 2, it.rarity.color(), 0.15);
            icon(cv, a, base_icon(it.base), x + 1, y + 1, CELL - 2, Blend::Normal);
            if m.0 >= x && m.1 >= y && m.0 < x + CELL && m.1 < y + CELL && !pad {
                tip = Some((it, m.0 + 12, m.1 + 8, "クリックで外す"));
            }
        }
        let n = slot.name_ja();
        f.draw(cv, x + CELL / 2 - f.width(n) / 2, y + CELL + 2, n, 0xa09080, 1.0);
    }
    // 能力値
    let st = &g.stats;
    let lines = [
        format!("ライフ {:.0}  マナ {:.0}  アーマー {:.0}", st.max_life(), st.max_mana(), st.get(Stat::Armor)),
        format!("会心 {:.1}%  会心倍率 {:.0}%  移動 {:.1}", st.crit_chance() * 100.0, st.crit_multi() * 100.0, st.move_speed()),
        format!("与ダメ +{:.0}%  攻撃速度 +{:.0}%  詠唱 +{:.0}%", st.get(Stat::Damage), st.get(Stat::AttackSpeed), st.get(Stat::CastSpeed)),
    ];
    for (i, l) in lines.iter().enumerate() {
        f.draw(cv, CP.0 + 14, CP.1 + 78 + i as i32 * 13, l, 0xd8d0c0, 1.0);
    }
    f.draw(cv, INV_X, INV_Y - 14, &format!("持ち物 {}/40", s.inventory.len()), 0xffe0a0, 1.0);
    for i in 0..40 {
        let (x, y) = inv_cell(i);
        cv.fill_rect(x, y, CELL - 2, CELL - 2, 0x14101a, 1.0);
        cv.rect_outline(x, y, CELL - 2, CELL - 2, 0x3a3028, 1.0);
        if let Some(it) = s.inventory.get(i) {
            cv.fill_rect(x + 1, y + 1, CELL - 4, CELL - 4, it.rarity.color(), 0.18);
            icon(cv, a, base_icon(it.base), x + 1, y + 1, CELL - 4, Blend::Normal);
            let hovered = !pad && m.0 >= x && m.1 >= y && m.0 < x + CELL - 2 && m.1 < y + CELL - 2;
            if hovered || (pad && g.inv_sel == i) {
                tip = Some((it, x + CELL, y, if pad { "Ⓐ 装備  Ⓧ 売る" } else { "左クリック 装備 / 右クリック 売る" }));
            }
        }
        if pad && g.inv_sel == i {
            cv.rect_outline(x - 1, y - 1, CELL, CELL, 0xffe0a0, 1.0);
        }
    }
    if let Some((it, x, y, extra)) = tip {
        item_tooltip(cv, f, it, x, y, extra);
    }
}

fn skills_panel(cv: &mut Canvas, a: &Assets, g: &Game, input: &Input) {
    let f = &a.font;
    window(cv, f, SP, &format!("技（残りの点 {}）", g.sheet.skill_points));
    let pad = input.device == Device::Pad;
    for (i, sk) in g.sheet.class.skills().iter().enumerate() {
        let def = sk.def();
        let y = SP.1 + 24 + i as i32 * 56;
        let x = SP.0 + 8;
        let rank = g.sheet.rank(*sk);
        let sel = pad && g.skill_sel == i;
        cv.fill_rect(x, y, SP.2 - 16, 52, if sel { 0x2a2030 } else { 0x16121c }, 1.0);
        icon(cv, a, skill_icon(*sk), x + 3, y + 3, 30, if rank == 0 { Blend::Alpha(0.35) } else { Blend::Normal });
        let title = if rank == 0 { format!("{}  (Lv{} で習得)", def.name_ja, def.unlock) } else { format!("{}  ランク {}", def.name_ja, rank) };
        f.draw(cv, x + 38, y + 3, &title, if rank == 0 { 0x807060 } else { 0xffe0a0 }, 1.0);
        let info = format!("マナ {:.0}{}", def.mana, if def.cooldown > 0.0 { format!("  再使用 {:.1}秒", def.cooldown) } else { String::new() });
        f.draw(cv, x + 38, y + 16, &info, 0x9fb8ff, 1.0);
        for (k, line) in wrap(f, def.desc_ja, SP.2 - 60).iter().take(2).enumerate() {
            f.draw(cv, x + 38, y + 28 + k as i32 * 11, line, 0xb0a898, 1.0);
        }
        // 枠に入れるボタン
        for s in 0..4 {
            let bx = x + SP.2 - 16 - 4 * 18 - 22 + s as i32 * 18;
            let on = g.sheet.slots[s] == Some(*sk);
            cv.fill_rect(bx, y + 3, 16, 12, if on { 0x8a7040 } else { 0x2a2228 }, 1.0);
            let lb = label(s, pad);
            f.draw(cv, bx + 8 - f.width(lb) / 2, y + 3, lb, if on { 0xffffff } else { 0x9a8a7a }, 1.0);
        }
        if g.sheet.skill_points > 0 && rank > 0 {
            let bx = x + SP.2 - 16 - 20;
            cv.fill_rect(bx, y + 3, 16, 12, 0x2a8a3a, 1.0);
            f.draw(cv, bx + 5, y + 3, "+", 0xffffff, 1.0);
        }
    }
    if pad {
        f.draw(cv, SP.0 + 8, SP.1 + SP.3 - 14, "Ⓐ ランクを上げる  X/Y/B/LB その枠に入れる", 0x909090, 1.0);
    }
}

fn tree_scale() -> f32 {
    13.0
}

fn node_screen(g: &Game, x: f32, y: f32) -> (f32, f32) {
    let s = tree_scale();
    (W as f32 / 2.0 + (x - g.tree_cam.0) * s, H as f32 / 2.0 + (y - g.tree_cam.1) * s)
}

fn tree_panel(cv: &mut Canvas, a: &Assets, g: &Game, input: &Input) {
    let f = &a.font;
    cv.fill_rect(0, 0, W, H, 0x050308, 0.9);
    let t = g.time as f32;
    let alloc = &g.sheet.allocated;
    for &(p, q) in &g.tree.edges {
        let (Some(a1), Some(b1)) = (g.tree.nodes.get(p as usize), g.tree.nodes.get(q as usize)) else { continue };
        let (x0, y0) = node_screen(g, a1.x, a1.y);
        let (x1, y1) = node_screen(g, b1.x, b1.y);
        let both = alloc.contains(&p) && alloc.contains(&q);
        cv.line(x0, y0, x1, y1, if both { 2.0 } else { 1.0 }, if both { 0xffd870 } else { 0x40384a }, 1.0, false);
    }
    let pts = g.sheet.passive_points;
    let mut tip = None;
    let pad = input.device == Device::Pad;
    for n in &g.tree.nodes {
        let (x, y) = node_screen(g, n.x, n.y);
        if x < -20.0 || y < -20.0 || x > W as f32 + 20.0 || y > H as f32 + 20.0 {
            continue;
        }
        let r = match n.kind {
            NodeKind::Minor => 4.0,
            NodeKind::Notable => 7.0,
            NodeKind::Keystone => 10.0,
            NodeKind::Start(_) => 8.0,
        };
        let has = alloc.contains(&n.id);
        let can = !has && pts > 0 && g.tree.can_allocate(alloc, n.id);
        let base = match n.kind {
            NodeKind::Start(c) => c.color(),
            NodeKind::Keystone => 0xff9a40,
            NodeKind::Notable => 0x9fb8ff,
            NodeKind::Minor => 0xb0a890,
        };
        if has {
            cv.glow(x, y, r * 2.5, base, 0.6);
            cv.disc(x, y, r, base, 1.0);
            cv.ring(x, y, r, 1.5, 0xffe8a0, 1.0, false, 1.0);
        } else {
            cv.disc(x, y, r, 0x14101a, 1.0);
            cv.ring(x, y, r, 1.5, mix(base, 0x000000, 0.4), 1.0, false, 1.0);
            if can {
                cv.ring(x, y, r + 2.0 + (t * 5.0).sin(), 1.0, 0x9fe8ff, 0.9, true, 1.0);
            }
        }
        let hovered = if pad { g.tree_sel == Some(n.id) } else { (input.mouse.0 - x).powi(2) + (input.mouse.1 - y).powi(2) < (r + 3.0).powi(2) };
        if hovered {
            cv.ring(x, y, r + 4.0, 1.5, 0xffffff, 1.0, false, 1.0);
            let mut lines = vec![(n.name.to_string(), base)];
            for m in &n.mods {
                lines.push((m.stat.describe(m.value), 0xd0d0d0));
            }
            if can {
                lines.push((if pad { "Ⓐ で取る" } else { "クリックで取る" }.to_string(), 0x9fe8ff));
            }
            tip = Some((lines, x as i32 + 14, y as i32));
        }
    }
    let head = format!("パッシブツリー  残りの点 {pts}");
    f.draw_outlined(cv, 8, 6, &head, 0xffe0a0, 0x000000, 1.0);
    let help = if pad { "左スティック:選ぶ  右スティック:動かす  Ⓐ:取る  Ⓨ:振り直し  Back:閉じる" } else { "ドラッグ:動かす  クリック:取る  R:振り直し（ゴールド）  P/Esc:閉じる" };
    f.draw_outlined(cv, 8, H - 16, help, 0xa0a0a0, 0x000000, 1.0);
    if let Some((l, x, y)) = tip {
        tooltip(cv, f, &l, x, y);
    }
}

fn help_panel(cv: &mut Canvas, a: &Assets, pad: bool) {
    let f = &a.font;
    let r = (120, 30, 400, 290);
    window(cv, f, r, "操作");
    let lines: &[&str] = if pad {
        &[
            "左スティック  歩く",
            "右スティック  狙う（近くの敵に自動で合わせる）",
            "X / Y / B / LB  技 1〜4（押しっぱなしで続ける）",
            "RT / RB  技 1 / 技 2 の別のボタン",
            "Ⓐ  落とし物を拾う・倒れた時に町へ",
            "Start  キャラクター（LB/RB で技・ツリー）",
            "Back  パッシブツリー",
            "",
            "当たると振動します（キーボードの F9 で切替）",
        ]
    } else {
        &[
            "WASD / 矢印  歩く",
            "マウス  狙う",
            "左クリック / 右クリック  技 1 / 技 2",
            "Q / E（1 / 2）  技 3 / 技 4",
            "F / 落とし物をクリック  拾う",
            "I  キャラクターと持ち物    K  技（ランク・枠）",
            "P  パッシブツリー    H  この説明",
            "Enter  チャット（日本語入力できます）",
            "F3  FPS 表示    F11  全画面    Esc  閉じる",
            "",
            "町（真ん中）は安全。外へ行くほど敵が強い。",
            "4 方角の奥にボスがいます。",
        ]
    };
    for (i, l) in lines.iter().enumerate() {
        f.draw(cv, r.0 + 16, r.1 + 28 + i as i32 * 16, l, 0xe8e0d0, 1.0);
    }
}

/// メニューやチャットの入力。ゲームの操作より先に呼ぶ。戻り値は「タイトルへ戻る」。
pub fn handle(g: &mut Game, input: &mut Input, audio: &mut Audio) -> bool {
    // チャット
    if let Some(s) = g.chat_input.as_mut() {
        for t in &input.typed {
            for c in t.chars() {
                if !c.is_control() && s.chars().count() < 80 {
                    s.push(c);
                }
            }
        }
        if input.key_pressed(Key::Backspace) {
            s.pop();
        }
        if input.key_pressed(Key::Enter) {
            let text = std::mem::take(s);
            g.chat_input = None;
            if !text.trim().is_empty() {
                g.send(C2S::Chat { text });
            }
        } else if input.key_pressed(Key::Escape) {
            g.chat_input = None;
        }
        return false;
    }
    if g.disconnected.is_some() {
        return input.key_pressed(Key::Escape) || input.pad_pressed(Button::Start) || input.pad_pressed(Button::South);
    }
    let toggle = |g: &mut Game, p: Panel, audio: &mut Audio| {
        if g.panel == p {
            g.panel = Panel::None;
            audio.play("ui_close", 0.5);
        } else {
            g.panel = p;
            audio.play("ui_open", 0.5);
        }
    };
    if input.key_pressed(Key::Enter) && !g.me.dead {
        g.chat_input = Some(String::new());
        return false;
    }
    if input.key_pressed(Key::I) {
        toggle(g, Panel::Character, audio);
    }
    if input.key_pressed(Key::K) {
        toggle(g, Panel::Skills, audio);
    }
    if input.key_pressed(Key::P) {
        toggle(g, Panel::Tree, audio);
    }
    if input.key_pressed(Key::H) {
        toggle(g, Panel::Help, audio);
    }
    if input.key_pressed(Key::Escape) && g.panel != Panel::None {
        g.panel = Panel::None;
        audio.play("ui_close", 0.5);
    }
    if input.pad_pressed(Button::Start) {
        toggle(g, Panel::Character, audio);
    }
    if input.pad_pressed(Button::Select) {
        toggle(g, Panel::Tree, audio);
    }
    if g.panel != Panel::None {
        let order = [Panel::Character, Panel::Skills, Panel::Tree, Panel::Help];
        let cur = order.iter().position(|p| *p == g.panel).unwrap_or(0);
        if input.pad_pressed(Button::RightTrigger) {
            g.panel = order[(cur + 1) % 4];
            audio.play("ui_move", 0.4);
        }
        if input.pad_pressed(Button::LeftTrigger) {
            g.panel = order[(cur + 3) % 4];
            audio.play("ui_move", 0.4);
        }
        if input.pad_pressed(Button::East) && g.panel != Panel::Skills {
            g.panel = Panel::None;
            audio.play("ui_close", 0.5);
        }
    }
    match g.panel {
        Panel::Character => character_input(g, input, audio),
        Panel::Skills => skills_input(g, input, audio),
        Panel::Tree => tree_input(g, input, audio),
        _ => {}
    }
    false
}

fn dpad(input: &Input) -> (i32, i32) {
    let mut d = (0, 0);
    if input.pad_pressed(Button::DPadLeft) {
        d.0 -= 1;
    }
    if input.pad_pressed(Button::DPadRight) {
        d.0 += 1;
    }
    if input.pad_pressed(Button::DPadUp) {
        d.1 -= 1;
    }
    if input.pad_pressed(Button::DPadDown) {
        d.1 += 1;
    }
    d
}

fn character_input(g: &mut Game, input: &mut Input, audio: &mut Audio) {
    let m = (input.mouse.0 as i32, input.mouse.1 as i32);
    let n = g.sheet.inventory.len();
    let (dx, dy) = dpad(input);
    if dx != 0 || dy != 0 {
        let i = g.inv_sel as i32 + dx + dy * INV_COLS;
        g.inv_sel = i.clamp(0, 39) as usize;
        audio.play("ui_move", 0.3);
    }
    if input.pad_pressed(Button::South) && g.inv_sel < n {
        g.send(C2S::Equip { inv: g.inv_sel as u16 });
        audio.play("equip", 0.7);
    }
    if input.pad_pressed(Button::West) && g.inv_sel < n {
        g.send(C2S::Sell { inv: g.inv_sel as u16 });
        audio.play("coin", 0.6);
    }
    for i in 0..n {
        let (x, y) = inv_cell(i);
        if m.0 >= x && m.1 >= y && m.0 < x + CELL - 2 && m.1 < y + CELL - 2 {
            if input.mouse_pressed[0] {
                g.send(C2S::Equip { inv: i as u16 });
                audio.play("equip", 0.7);
            } else if input.mouse_pressed[1] {
                g.send(C2S::Sell { inv: i as u16 });
                audio.play("coin", 0.6);
            }
        }
    }
    for (i, slot) in Slot::ALL.iter().enumerate() {
        let (x, y) = equip_cell(i);
        if input.mouse_pressed[0] && m.0 >= x && m.1 >= y && m.0 < x + CELL && m.1 < y + CELL && g.sheet.equipped.iter().any(|(s, _)| s == slot) {
            g.send(C2S::Unequip { slot: *slot });
            audio.play("equip", 0.5);
        }
    }
}

fn skills_input(g: &mut Game, input: &mut Input, audio: &mut Audio) {
    let skills = g.sheet.class.skills();
    let (_, dy) = dpad(input);
    if dy != 0 {
        g.skill_sel = (g.skill_sel as i32 + dy).clamp(0, skills.len() as i32 - 1) as usize;
        audio.play("ui_move", 0.3);
    }
    let sel = skills[g.skill_sel.min(skills.len() - 1)];
    if input.pad_pressed(Button::South) && g.sheet.skill_points > 0 && g.sheet.rank(sel) > 0 {
        g.send(C2S::SkillUp { skill: sel });
        audio.play("powerup", 0.6);
    }
    let pad_slots = [Button::West, Button::North, Button::East, Button::LeftTrigger];
    for (s, b) in pad_slots.iter().enumerate() {
        // LB はタブの切り替えにも使うので、技の画面では使わない
        if s == 3 {
            continue;
        }
        if input.pad_pressed(*b) && g.sheet.rank(sel) > 0 {
            g.send(C2S::SetSlot { slot: s as u8, skill: Some(sel) });
            audio.play("ui_select", 0.5);
        }
    }
    let m = (input.mouse.0 as i32, input.mouse.1 as i32);
    if input.mouse_pressed[0] {
        for (i, sk) in skills.iter().enumerate() {
            let y = SP.1 + 24 + i as i32 * 56;
            let x = SP.0 + 8;
            for s in 0..4 {
                let bx = x + SP.2 - 16 - 4 * 18 - 22 + s as i32 * 18;
                if m.0 >= bx && m.0 < bx + 16 && m.1 >= y + 3 && m.1 < y + 15 && g.sheet.rank(*sk) > 0 {
                    g.send(C2S::SetSlot { slot: s as u8, skill: Some(*sk) });
                    audio.play("ui_select", 0.5);
                }
            }
            let bx = x + SP.2 - 16 - 20;
            if g.sheet.skill_points > 0 && m.0 >= bx && m.0 < bx + 16 && m.1 >= y + 3 && m.1 < y + 15 && g.sheet.rank(*sk) > 0 {
                g.send(C2S::SkillUp { skill: *sk });
                audio.play("powerup", 0.6);
            }
        }
    }
}

fn tree_input(g: &mut Game, input: &mut Input, audio: &mut Audio) {
    let s = tree_scale();
    // 動かす
    let ps = input.pad_state;
    g.tree_cam.0 += ps.rx * 0.25;
    g.tree_cam.1 += ps.ry * 0.25;
    if input.mouse_down[0] || input.mouse_down[2] {
        // ドラッグ（前のフレームとの差）
        if let Some(prev) = TREE_DRAG.with(|d| d.get()) {
            g.tree_cam.0 -= (input.mouse.0 - prev.0) / s;
            g.tree_cam.1 -= (input.mouse.1 - prev.1) / s;
        }
        TREE_DRAG.with(|d| d.set(Some(input.mouse)));
    } else {
        TREE_DRAG.with(|d| d.set(None));
    }
    // パッド: スティックの向きにある一番近い点へ
    if input.device == Device::Pad {
        if g.tree_sel.is_none() {
            g.tree_sel = Some(g.tree.start_of(g.sheet.class));
        }
        let (lx, ly) = (ps.lx, ps.ly);
        let d = dpad(input);
        let dir = if d != (0, 0) { Some((d.0 as f32, d.1 as f32)) } else if lx * lx + ly * ly > 0.5 && TREE_REPEAT.with(|r| r.get()) <= 0.0 { Some((lx, ly)) } else { None };
        TREE_REPEAT.with(|r| r.set((r.get() - 1.0 / 60.0).max(if lx * lx + ly * ly > 0.5 { -1.0 } else { 0.0 })));
        if let Some((dx, dy)) = dir {
            TREE_REPEAT.with(|r| r.set(0.22));
            let cur = &g.tree.nodes[g.tree_sel.unwrap() as usize];
            let (cx, cy) = (cur.x, cur.y);
            let l = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = (dx / l, dy / l);
            let mut best: Option<(f32, u16)> = None;
            for n in &g.tree.nodes {
                let (ex, ey) = (n.x - cx, n.y - cy);
                let dist = (ex * ex + ey * ey).sqrt();
                if dist < 0.01 {
                    continue;
                }
                let cos = (ex * ux + ey * uy) / dist;
                if cos < 0.5 {
                    continue;
                }
                let score = dist * (2.0 - cos);
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, n.id));
                }
            }
            if let Some((_, id)) = best {
                g.tree_sel = Some(id);
                audio.play("ui_move", 0.3);
            }
        }
        if let Some(id) = g.tree_sel {
            let n = &g.tree.nodes[id as usize];
            g.tree_cam.0 += (n.x - g.tree_cam.0) * 0.12;
            g.tree_cam.1 += (n.y - g.tree_cam.1) * 0.12;
            if input.pad_pressed(Button::South) {
                allocate(g, id, audio);
            }
        }
        if input.pad_pressed(Button::North) {
            g.send(C2S::Respec);
            audio.play("ui_confirm", 0.5);
        }
    }
    if input.key_pressed(Key::R) {
        g.send(C2S::Respec);
        audio.play("ui_confirm", 0.5);
    }
    if input.mouse_released[0] {
        // 少ししか動かしていなければクリック
        let m = input.mouse;
        let mut hit = None;
        for n in &g.tree.nodes {
            let (x, y) = node_screen(g, n.x, n.y);
            if (m.0 - x).powi(2) + (m.1 - y).powi(2) < 100.0 {
                hit = Some(n.id);
            }
        }
        if let Some(id) = hit {
            allocate(g, id, audio);
        }
    }
}

fn allocate(g: &mut Game, id: u16, audio: &mut Audio) {
    if g.sheet.allocated.contains(&id) {
        return;
    }
    if g.sheet.passive_points == 0 {
        audio.play("ui_error", 0.4);
        return;
    }
    if !g.tree.can_allocate(&g.sheet.allocated, id) {
        audio.play("ui_error", 0.4);
        return;
    }
    g.send(C2S::Allocate { node: id });
    audio.play("powerup", 0.6);
    let n = &g.tree.nodes[id as usize];
    let (x, y) = node_screen(g, n.x, n.y);
    let _ = (x, y, PX);
}

thread_local! {
    static TREE_DRAG: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
    static TREE_REPEAT: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}
