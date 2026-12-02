//! 地面の描き方。LPC のタイル素材は「3×6 マスの塊」で 1 種類の地面を表す:
//!
//! ```text
//! (0,0) 小さな島     (1,0)-(2,1) 内側の角（真ん中に穴のある 2×2）
//! (0,2)-(2,4) 3×3 のふち付きの広がり（角・辺・真ん中）
//! (0,5)-(2,5) 塗りつぶしの柄 3 種
//! ```
//!
//! 1 マスを 16×16 の 4 つに割り、それぞれ「縦の隣・横の隣・斜めの隣が同じ地面か」で
//! 角・辺・内側の角・真ん中のどれを使うかを決める（RPG ツクールの A2 と同じ考え方）。

use wrd_shared::map::{Map, Tile};
use wrd_shared::rng::hash2;

use crate::assets::Assets;
use crate::gfx::{Blend, Canvas, Sprite};

pub const TS: i32 = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    Dirt,
    DarkDirt,
    Sand,
    Stone,
    Grass,
    Flowers,
    Cobble,
    Water,
}

impl Ground {
    /// 重なりの順（大きいほど上）
    fn z(self) -> u8 {
        match self {
            Ground::Dirt => 0,
            Ground::DarkDirt => 1,
            Ground::Sand => 2,
            Ground::Stone => 3,
            Ground::Cobble => 4,
            Ground::Grass => 5,
            Ground::Flowers => 6,
            Ground::Water => 7,
        }
    }
    /// 素材の中の塊の左上と、塗りつぶしの柄があるか。
    fn block(self) -> (Src, i32, i32, bool) {
        match self {
            Ground::Dirt => (Src::Atlas, 480, 0, true),
            Ground::DarkDirt => (Src::Atlas, 576, 0, true),
            Ground::Sand => (Src::Atlas, 0, 288, true),
            Ground::Stone => (Src::Atlas, 576, 192, true),
            Ground::Grass => (Src::Atlas, 672, 0, true),
            Ground::Flowers => (Src::Atlas, 672, 192, true),
            Ground::Cobble => (Src::Cement, 0, 0, true),
            Ground::Water => (Src::Atlas, 288, 288, false),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Src {
    Atlas,
    Cement,
}

pub fn ground_of(t: Tile) -> Ground {
    match t {
        Tile::Grass | Tile::GrassDark | Tile::Tree | Tile::Bush => Ground::Grass,
        Tile::Flowers => Ground::Flowers,
        Tile::Dirt => Ground::Dirt,
        Tile::Sand | Tile::Cactus => Ground::Sand,
        Tile::Water => Ground::Water,
        Tile::Rock => Ground::Dirt,
        Tile::Cobble | Tile::TownWall => Ground::Cobble,
        Tile::DeadGrass | Tile::Grave => Ground::Dirt,
        Tile::RuinFloor | Tile::RuinWall => Ground::Stone,
        Tile::CaveFloor | Tile::CaveWall => Ground::DarkDirt,
    }
}

fn src<'a>(a: &'a Assets, s: Src) -> &'a Sprite {
    match s {
        Src::Atlas => &a.terrain,
        Src::Cement => &a.tiles["cement"],
    }
}

/// 1 マスの塗りつぶし（柄はマスごとに決まった乱数で選ぶ）。
fn draw_fill(cv: &mut Canvas, a: &Assets, g: Ground, tx: i32, ty: i32, dx: i32, dy: i32, seed: u64) {
    if g == Ground::Cobble {
        // 町の石畳（明るい石。3 種を混ぜる）
        const V: [(i32, i32); 3] = [(32, 0), (32, 32), (64, 32)];
        let (sx, sy) = V[(hash2(seed ^ 5, tx, ty) * 3.0) as usize % 3];
        cv.blit(&a.tiles["castlefloors_outside"], sx, sy, TS, TS, dx, dy, Blend::Normal);
        return;
    }
    let (s, bx, by, has_fill) = g.block();
    let sp = src(a, s);
    if has_fill {
        let v = (hash2(seed, tx, ty) * 3.0) as i32 % 3;
        // たまに真ん中の柄も混ぜて単調にならないように
        if hash2(seed ^ 9, tx, ty) < 0.35 {
            cv.blit(sp, bx + TS, by + TS * 3, TS, TS, dx, dy, Blend::Normal);
        } else {
            cv.blit(sp, bx + v * TS, by + TS * 5, TS, TS, dx, dy, Blend::Normal);
        }
    } else {
        cv.blit(sp, bx + TS, by + TS * 3, TS, TS, dx, dy, Blend::Normal);
    }
}

/// 4 つの小さなマスで、ふちを付けて描く。`same(dx, dy)` は隣が同じ（か上の）地面か。
#[allow(clippy::too_many_arguments)]
fn draw_auto(cv: &mut Canvas, a: &Assets, g: Ground, dx: i32, dy: i32, same: impl Fn(i32, i32) -> bool, tx: i32, ty: i32, seed: u64) {
    let all = (-1..=1).all(|oy| (-1..=1).all(|ox| same(ox, oy)));
    if all {
        draw_fill(cv, a, g, tx, ty, dx, dy, seed);
        return;
    }
    let (s, bx, by, _) = g.block();
    let sp = src(a, s);
    const Q: i32 = TS / 2;
    for qy in 0..2 {
        for qx in 0..2 {
            let vx = if qx == 0 { -1 } else { 1 };
            let vy = if qy == 0 { -1 } else { 1 };
            let v = same(0, vy);
            let h = same(vx, 0);
            let d = same(vx, vy);
            let (sx, sy) = if v && h && d {
                (bx + TS + qx * Q, by + TS * 3 + qy * Q)
            } else if v && h {
                // 内側の角: 2×2 の真ん中の穴の、反対側の角
                (bx + TS + Q + (1 - qx) * Q, by + Q + (1 - qy) * Q)
            } else if !v && !h {
                (bx + if qx == 1 { TS * 2 } else { 0 } + qx * Q, by + if qy == 1 { TS * 4 } else { TS * 2 } + qy * Q)
            } else if !v {
                (bx + TS + qx * Q, by + if qy == 1 { TS * 4 } else { TS * 2 } + qy * Q)
            } else {
                (bx + if qx == 1 { TS * 2 } else { 0 } + qx * Q, by + TS * 3 + qy * Q)
            };
            cv.blit(sp, sx, sy, Q, Q, dx + qx * Q, dy + qy * Q, Blend::Normal);
        }
    }
}

/// 地面を描く（オブジェクトと壁は別）。`ox, oy` は画面の左上の世界の位置（ピクセル）。
pub fn draw_ground(cv: &mut Canvas, a: &Assets, map: &Map, ox: i32, oy: i32, time: f32) {
    let tx0 = ox.div_euclid(TS) - 1;
    let ty0 = oy.div_euclid(TS) - 1;
    let tx1 = (ox + cv.w).div_euclid(TS) + 1;
    let ty1 = (oy + cv.h).div_euclid(TS) + 1;
    let seed = map.seed;
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let dx = tx * TS - ox;
            let dy = ty * TS - oy;
            let g = ground_of(map.get(tx, ty));
            // 下に敷く地面: 周りで一番下のもの
            let mut low = g;
            for oy2 in -1..=1 {
                for ox2 in -1..=1 {
                    let n = ground_of(map.get(tx + ox2, ty + oy2));
                    if n.z() < low.z() && n != Ground::Water {
                        low = n;
                    }
                }
            }
            if g == Ground::Water && low == Ground::Water {
                low = Ground::Grass;
            }
            if low != g {
                draw_fill(cv, a, low, tx, ty, dx, dy, seed);
            }
            let gz = g.z();
            if g == Ground::Cobble {
                draw_fill(cv, a, g, tx, ty, dx, dy, seed);
                continue;
            }
            draw_auto(
                cv,
                a,
                g,
                dx,
                dy,
                |ddx, ddy| {
                    let n = ground_of(map.get(tx + ddx, ty + ddy));
                    n == g || (n.z() > gz && n != Ground::Water && g != Ground::Water)
                },
                tx,
                ty,
                seed,
            );
            // 水のきらめき
            if g == Ground::Water {
                let h = hash2(seed ^ 77, tx, ty);
                let ph = (time * 1.3 + h * 6.28).sin();
                if ph > 0.6 {
                    let x = dx + (h * 24.0) as i32 + 4;
                    let y = dy + ((h * 97.0) % 20.0) as i32 + 6;
                    cv.fill_rect(x, y, 4, 1, 0xbfefff, (ph - 0.6) * 1.8);
                }
            }
        }
    }
}

/// 立っているもの（木・岩・墓・壁）。y で並べるため、足元の y と描く関数の情報を返す。
#[derive(Clone, Copy)]
pub struct Prop {
    pub foot_y: f32,
    pub kind: PropKind,
    pub x: i32,
    pub y: i32,
    pub var: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PropKind {
    Pine,
    Oak,
    Bush,
    Rock,
    Grave,
    Cactus,
    WallTown,
    WallRuin,
    WallCave,
}

pub fn collect_props(map: &Map, ox: i32, oy: i32, w: i32, h: i32, out: &mut Vec<Prop>) {
    let tx0 = ox.div_euclid(TS) - 2;
    let ty0 = oy.div_euclid(TS) - 1;
    let tx1 = (ox + w).div_euclid(TS) + 2;
    let ty1 = (oy + h).div_euclid(TS) + 4;
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let t = map.get(tx, ty);
            let var = (hash2(map.seed ^ 31, tx, ty) * 1000.0) as u32;
            let kind = match t {
                Tile::Tree => {
                    if wrd_shared::map::Map::biome_at(tx as f32, ty as f32) == wrd_shared::map::Biome::Forest || var % 3 == 0 {
                        PropKind::Pine
                    } else {
                        PropKind::Oak
                    }
                }
                Tile::Bush => PropKind::Bush,
                Tile::Rock => PropKind::Rock,
                Tile::Grave => PropKind::Grave,
                Tile::Cactus => PropKind::Cactus,
                Tile::TownWall => PropKind::WallTown,
                Tile::RuinWall => PropKind::WallRuin,
                Tile::CaveWall => PropKind::WallCave,
                _ => continue,
            };
            out.push(Prop { foot_y: ((ty + 1) * TS) as f32, kind, x: tx, y: ty, var });
        }
    }
}

const WALL_H: i32 = 26;

pub fn draw_prop(cv: &mut Canvas, a: &Assets, map: &Map, p: &Prop, ox: i32, oy: i32) {
    let dx = p.x * TS - ox;
    let dy = p.y * TS - oy;
    let at = &a.terrain;
    match p.kind {
        PropKind::Pine => {
            let v = (p.var % 2) as i32;
            cv.ellipse((dx + 16) as f32, (dy + 28) as f32, 18.0, 6.0, 0x000000, 0.25);
            cv.blit(at, 768 + v * 96, 480, 96, 112, dx - 32, dy - 80, Blend::Normal);
        }
        PropKind::Oak => {
            cv.ellipse((dx + 16) as f32, (dy + 28) as f32, 20.0, 6.0, 0x000000, 0.25);
            if p.var % 2 == 0 {
                cv.blit(at, 928, 896, 96, 128, dx - 32, dy - 96, Blend::Normal);
            } else {
                cv.blit(at, 864, 928, 64, 96, dx - 16, dy - 64, Blend::Normal);
            }
        }
        PropKind::Bush => cv.blit(at, 288, 448, 32, 32, dx, dy, Blend::Normal),
        PropKind::Rock => {
            let desert = Map::biome_at(p.x as f32, p.y as f32) == wrd_shared::map::Biome::Desert;
            cv.ellipse((dx + 16) as f32, (dy + 26) as f32, 20.0, 6.0, 0x000000, 0.2);
            if desert {
                let k = (p.var % 2) as i32;
                cv.blit(at, 832 + k * 64, 672, 64, 64, dx - 16, dy - 36, Blend::Normal);
            } else if p.var % 3 == 0 {
                cv.blit(at, 992, 672, 32, 64, dx, dy - 34, Blend::Normal);
            } else {
                cv.blit(at, 864, 736, 64, 64, dx - 16, dy - 34, Blend::Normal);
            }
        }
        PropKind::Grave => {
            let k = (p.var % 3) as i32;
            cv.blit(at, 448 + k * 32, 672, 32, 64, dx, dy - 32, Blend::Normal);
        }
        PropKind::Cactus => cv.blit(at, 352, 448, 32, 64, dx, dy - 32, Blend::Normal),
        PropKind::WallTown | PropKind::WallRuin | PropKind::WallCave => {
            let below = map.get(p.x, p.y + 1);
            let is_wall = |t: Tile| matches!(t, Tile::TownWall | Tile::RuinWall | Tile::CaveWall);
            let (front, top) = match p.kind {
                PropKind::WallTown => ((&a.tiles["castlewalls"], 0, 224), (&a.tiles["castlefloors_outside"], 0, 0)),
                PropKind::WallRuin => ((&a.tiles["dungeon"], 0, 32), (at, 640, 832)),
                _ => ((at, 0, 96), (at, 768, 160)),
            };
            // 正面（下が壁でない時だけ見える）
            if !is_wall(below) {
                cv.blit(front.0, front.1 + (p.var % 2) as i32 * 32, front.2, TS, WALL_H, dx, dy + TS - WALL_H, Blend::Normal);
                cv.fill_rect(dx, dy + TS - 2, TS, 2, 0x000000, 0.35);
            }
            // 上の面（少し持ち上げる）
            cv.blit(top.0, top.1, top.2, TS, TS, dx, dy - WALL_H + if is_wall(below) { 0 } else { 0 }, Blend::Normal);
            cv.fill_rect(dx, dy - WALL_H, TS, TS, 0x000000, if p.kind == PropKind::WallCave { 0.35 } else { 0.15 });
            // 上の面のふち（明るい線）
            if !is_wall(map.get(p.x, p.y - 1)) {
                cv.fill_rect(dx, dy - WALL_H, TS, 1, 0xffffff, 0.25);
            }
        }
    }
}
