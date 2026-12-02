//! 世界の地図。種から作るので、サーバーとクライアントは種だけ分け合えばよい。
//!
//! 町が真ん中にあり、そこから離れるほど敵が強くなる。方角で景色が変わる:
//! 北は墓地、東は森、南は砂漠、西は洞窟。

use crate::rng::{fbm, hash2};
use serde::{Deserialize, Serialize};

pub const MAP_W: i32 = 200;
pub const MAP_H: i32 = 200;
pub const TOWN_R: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum Tile {
    Grass,
    GrassDark,
    Flowers,
    Dirt,
    Sand,
    Water,
    Tree,
    Rock,
    Cobble,
    TownWall,
    DeadGrass,
    Grave,
    RuinWall,
    RuinFloor,
    CaveFloor,
    CaveWall,
    Cactus,
    Bush,
}

impl Tile {
    /// 歩いて通れないか。
    pub fn blocks_move(self) -> bool {
        matches!(
            self,
            Tile::Water | Tile::Tree | Tile::Rock | Tile::TownWall | Tile::Grave | Tile::RuinWall | Tile::CaveWall | Tile::Cactus
        )
    }
    /// 飛び道具を止めるか（水は越える）。
    pub fn blocks_shot(self) -> bool {
        matches!(self, Tile::Tree | Tile::Rock | Tile::TownWall | Tile::RuinWall | Tile::CaveWall)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
pub enum Biome {
    Town,
    Meadow,
    Graveyard,
    Forest,
    Desert,
    Cave,
}

impl Biome {
    pub fn name_ja(self) -> &'static str {
        match self {
            Biome::Town => "はじまりの町",
            Biome::Meadow => "風の草原",
            Biome::Graveyard => "嘆きの墓地",
            Biome::Forest => "深緑の森",
            Biome::Desert => "灼熱の砂漠",
            Biome::Cave => "奈落の洞窟",
        }
    }
}

pub struct Map {
    pub seed: u64,
    pub w: i32,
    pub h: i32,
    pub tiles: Vec<Tile>,
}

/// ボスがいる場所（地図の端の 4 方角）。
pub fn boss_spots() -> [(Biome, f32, f32); 4] {
    let c = MAP_W as f32 / 2.0;
    [
        (Biome::Graveyard, c, c - 86.0),
        (Biome::Forest, c + 86.0, c),
        (Biome::Desert, c, c + 86.0),
        (Biome::Cave, c - 86.0, c),
    ]
}

impl Map {
    pub fn center() -> (f32, f32) {
        (MAP_W as f32 / 2.0, MAP_H as f32 / 2.0)
    }

    pub fn biome_at(x: f32, y: f32) -> Biome {
        let (cx, cy) = Self::center();
        let dx = x - cx;
        let dy = y - cy;
        let r = (dx * dx + dy * dy).sqrt();
        if r < TOWN_R + 0.5 {
            return Biome::Town;
        }
        if r < 36.0 {
            return Biome::Meadow;
        }
        // 方角で分ける（境目は少し揺らす）
        let ang = dy.atan2(dx) + (fbm(77, x * 0.05, y * 0.05, 2) - 0.5) * 0.6;
        let a = ang.to_degrees();
        if (-135.0..-45.0).contains(&a) {
            Biome::Graveyard
        } else if (-45.0..45.0).contains(&a) {
            Biome::Forest
        } else if (45.0..135.0).contains(&a) {
            Biome::Desert
        } else {
            Biome::Cave
        }
    }

    /// その場所の敵の強さ（レベル）。
    pub fn zone_level(x: f32, y: f32) -> u32 {
        let (cx, cy) = Self::center();
        let r = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        let base = match Self::biome_at(x, y) {
            Biome::Town => return 0,
            Biome::Meadow => 0.0,
            Biome::Forest => 2.0,
            Biome::Graveyard => 4.0,
            Biome::Desert => 6.0,
            Biome::Cave => 8.0,
        };
        (1.0 + base + ((r - TOWN_R).max(0.0) / 4.2)).min(40.0) as u32
    }

    pub fn is_safe(x: f32, y: f32) -> bool {
        Self::biome_at(x, y) == Biome::Town
    }

    pub fn generate(seed: u64) -> Map {
        let (cx, cy) = Self::center();
        let mut tiles = vec![Tile::Grass; (MAP_W * MAP_H) as usize];
        for y in 0..MAP_H {
            for x in 0..MAP_W {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let dx = fx - cx;
                let dy = fy - cy;
                let r = (dx * dx + dy * dy).sqrt();
                let n1 = fbm(seed, fx * 0.08, fy * 0.08, 4);
                let n2 = fbm(seed ^ 0xABCD, fx * 0.15, fy * 0.15, 3);
                let h = hash2(seed ^ 0x55, x, y);
                let t = match Self::biome_at(fx, fy) {
                    Biome::Town => {
                        if (TOWN_R - 1.0..TOWN_R + 0.5).contains(&r) {
                            Tile::TownWall
                        } else {
                            Tile::Cobble
                        }
                    }
                    Biome::Meadow => {
                        if n1 > 0.68 {
                            Tile::Water
                        } else if n2 > 0.72 && h < 0.5 {
                            Tile::Tree
                        } else if h < 0.012 {
                            Tile::Rock
                        } else if n2 < 0.28 {
                            Tile::Flowers
                        } else if n1 < 0.35 {
                            Tile::GrassDark
                        } else {
                            Tile::Grass
                        }
                    }
                    Biome::Forest => {
                        if n1 > 0.70 {
                            Tile::Water
                        } else if n2 > 0.52 && h < 0.75 {
                            Tile::Tree
                        } else if h < 0.03 {
                            Tile::Bush
                        } else if n2 < 0.3 {
                            Tile::Grass
                        } else {
                            Tile::GrassDark
                        }
                    }
                    Biome::Graveyard => {
                        if n2 > 0.68 && h < 0.5 {
                            Tile::RuinWall
                        } else if h < 0.035 {
                            Tile::Grave
                        } else if n1 > 0.62 {
                            Tile::RuinFloor
                        } else {
                            Tile::DeadGrass
                        }
                    }
                    Biome::Desert => {
                        if h < 0.015 {
                            Tile::Cactus
                        } else if n2 > 0.74 {
                            Tile::Rock
                        } else if n1 < 0.3 {
                            Tile::Dirt
                        } else {
                            Tile::Sand
                        }
                    }
                    Biome::Cave => {
                        let cave = fbm(seed ^ 0x777, fx * 0.11, fy * 0.11, 4);
                        if cave < 0.43 { Tile::CaveWall } else { Tile::CaveFloor }
                    }
                };
                tiles[(y * MAP_W + x) as usize] = t;
            }
        }
        let mut m = Map { seed, w: MAP_W, h: MAP_H, tiles };
        m.carve_roads();
        m.carve_boss_arenas();
        // 町の門（4 方向）
        for (gx, gy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for k in -1..=1 {
                for d in 9..14 {
                    let x = cx as i32 + gx * d + if gx == 0 { k } else { 0 };
                    let y = cy as i32 + gy * d + if gy == 0 { k } else { 0 };
                    m.set(x, y, if d <= 11 { Tile::Cobble } else { Tile::Dirt });
                }
            }
        }
        // 外周は通れない
        for y in 0..MAP_H {
            for x in 0..MAP_W {
                if x < 2 || y < 2 || x >= MAP_W - 2 || y >= MAP_H - 2 {
                    let b = Self::biome_at(x as f32, y as f32);
                    m.set(x, y, if b == Biome::Cave { Tile::CaveWall } else { Tile::Water });
                }
            }
        }
        m
    }

    /// 町から 4 方向へ、少しうねる道を通す（どこへでも歩いて行けるように）。
    fn carve_roads(&mut self) {
        let (cx, cy) = Self::center();
        for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let mut x = cx;
            let mut y = cy;
            for step in 0..92 {
                let wob = (fbm(self.seed ^ 0x1234, x * 0.04, y * 0.04, 2) - 0.5) * 1.2;
                x += dx + dy * wob;
                y += dy + dx * wob;
                let r = 1 + (step > 30) as i32;
                for oy in -r..=r {
                    for ox in -r..=r {
                        let tx = x as i32 + ox;
                        let ty = y as i32 + oy;
                        let cur = self.get(tx, ty);
                        if cur == Tile::Cobble {
                            continue;
                        }
                        let b = Self::biome_at(tx as f32, ty as f32);
                        let floor = match b {
                            Biome::Cave => Tile::CaveFloor,
                            Biome::Graveyard => Tile::RuinFloor,
                            Biome::Desert => Tile::Sand,
                            Biome::Town => Tile::Cobble,
                            _ => Tile::Dirt,
                        };
                        if cur == Tile::TownWall && step < 14 {
                            self.set(tx, ty, Tile::Cobble);
                        } else if cur != Tile::TownWall {
                            self.set(tx, ty, floor);
                        }
                    }
                }
            }
        }
    }

    fn carve_boss_arenas(&mut self) {
        for (b, bx, by) in boss_spots() {
            let floor = match b {
                Biome::Cave => Tile::CaveFloor,
                Biome::Graveyard => Tile::RuinFloor,
                Biome::Desert => Tile::Sand,
                _ => Tile::GrassDark,
            };
            for y in -9..=9 {
                for x in -9..=9 {
                    if x * x + y * y <= 81 {
                        self.set(bx as i32 + x, by as i32 + y, floor);
                    }
                }
            }
        }
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Tile {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return Tile::Water;
        }
        self.tiles[(y * self.w + x) as usize]
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, t: Tile) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.tiles[(y * self.w + x) as usize] = t;
        }
    }

    pub fn blocked(&self, x: f32, y: f32) -> bool {
        self.get(x.floor() as i32, y.floor() as i32).blocks_move()
    }

    /// 半径 `r` の円が壁に当たるか。
    pub fn circle_blocked(&self, x: f32, y: f32, r: f32) -> bool {
        let x0 = (x - r).floor() as i32;
        let x1 = (x + r).floor() as i32;
        let y0 = (y - r).floor() as i32;
        let y1 = (y + r).floor() as i32;
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                if !self.get(tx, ty).blocks_move() {
                    continue;
                }
                // 円と四角の一番近い点
                let nx = x.clamp(tx as f32, tx as f32 + 1.0);
                let ny = y.clamp(ty as f32, ty as f32 + 1.0);
                if (nx - x).powi(2) + (ny - y).powi(2) < r * r {
                    return true;
                }
            }
        }
        false
    }

    /// 壁に沿って滑るように動かす。動いた後の位置を返す。
    pub fn slide(&self, x: f32, y: f32, dx: f32, dy: f32, r: f32) -> (f32, f32) {
        // 大きく動く時は分けて動かし、壁を抜けないようにする
        let steps = ((dx.abs().max(dy.abs())) / 0.25).ceil().max(1.0) as i32;
        let sx = dx / steps as f32;
        let sy = dy / steps as f32;
        let (mut px, mut py) = (x, y);
        for _ in 0..steps {
            if !self.circle_blocked(px + sx, py, r) {
                px += sx;
            }
            if !self.circle_blocked(px, py + sy, r) {
                py += sy;
            }
        }
        (px, py)
    }

    /// 二点の間を飛び道具が通れるか。
    pub fn line_clear(&self, ax: f32, ay: f32, bx: f32, by: f32) -> bool {
        let d = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
        let n = (d / 0.3).ceil().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = ax + (bx - ax) * t;
            let y = ay + (by - ay) * t;
            if self.get(x.floor() as i32, y.floor() as i32).blocks_shot() {
                return false;
            }
        }
        true
    }

    /// 生まれる場所（町の真ん中）。
    pub fn spawn_point(&self) -> (f32, f32) {
        let (cx, cy) = Self::center();
        (cx + 0.5, cy + 2.5)
    }

    /// 近くの通れる場所を探す。
    pub fn nearest_open(&self, x: f32, y: f32) -> (f32, f32) {
        for r in 0..20 {
            for oy in -r..=r {
                for ox in -r..=r {
                    let px = x + ox as f32;
                    let py = y + oy as f32;
                    if !self.circle_blocked(px, py, 0.4) {
                        return (px, py);
                    }
                }
            }
        }
        self.spawn_point()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_map() {
        let a = Map::generate(42);
        let b = Map::generate(42);
        assert!(a.tiles == b.tiles);
    }

    #[test]
    fn spawn_is_open_and_safe() {
        let m = Map::generate(7);
        let (x, y) = m.spawn_point();
        assert!(!m.circle_blocked(x, y, 0.4));
        assert!(Map::is_safe(x, y));
    }

    #[test]
    fn bosses_are_reachable_along_roads() {
        let m = Map::generate(7);
        for (_, bx, by) in boss_spots() {
            assert!(!m.blocked(bx, by));
        }
    }
}
