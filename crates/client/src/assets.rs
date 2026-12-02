//! 絵と文字を読む。どの生き物がどの絵を使うかもここで決める。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use wrd_shared::data::{ClassId, MinionId, MonsterId};

use crate::gfx::{Font, Sprite};

/// 1 つのアニメ（横にコマ、縦に向き）。
pub struct Anim {
    pub sheet: Sprite,
    pub fw: i32,
    pub fh: i32,
    pub counts: Vec<u32>,
    /// 足元の高さ（コマの上から、下向きの行で一番下の色のある所）
    pub foot: i32,
}

impl Anim {
    pub fn new(sheet: Sprite, fw: i32, fh: i32) -> Anim {
        let counts = sheet.count_frames(fw, fh);
        let row = if sheet.h / fh >= 4 { 2 } else { 0 };
        let mut foot = fh - 1;
        'y: for y in (0..fh).rev() {
            for x in 0..sheet.w.min(fw * 3) {
                if sheet.px[((row * fh + y) * sheet.w + x) as usize] >> 24 > 40 {
                    foot = y;
                    break 'y;
                }
            }
        }
        Anim { sheet, fw, fh, counts, foot }
    }
    pub fn rows(&self) -> i32 {
        self.sheet.h / self.fh
    }
    pub fn count(&self, row: i32) -> u32 {
        self.counts.get(row as usize).copied().unwrap_or(1)
    }
    /// (sx, sy) of frame
    pub fn rect(&self, row: i32, frame: u32) -> (i32, i32) {
        let row = row.min(self.rows() - 1).max(0);
        let f = frame % self.count(row).max(1);
        (f as i32 * self.fw, row * self.fh)
    }
}

/// LPC の人型（歩き・攻撃・詠唱・倒れる）。縦の並びは 上・左・下・右。
pub struct Lpc {
    pub walk: Anim,
    pub attack: Anim,
    pub cast: Anim,
    pub hurt: Anim,
}

/// 生き物の絵の種類。
pub enum Art {
    Lpc(String),
    /// 普通のコマ割り（縦に向き 上・左・下・右）
    Sheet { walk: String, attack: Option<String> },
}

pub struct Assets {
    pub dir: PathBuf,
    pub lpc: HashMap<String, Lpc>,
    pub sheets: HashMap<String, Anim>,
    pub terrain: Sprite,
    pub tiles: HashMap<String, Sprite>,
    pub icons: HashMap<String, Sprite>,
    pub font: Font,
}

pub fn find_assets_dir() -> PathBuf {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::var("WRD_ASSETS") {
        cands.push(d.into());
    }
    cands.push(PathBuf::from("assets"));
    if let Ok(exe) = std::env::current_exe() {
        let mut p = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            if let Some(d) = &p {
                cands.push(d.join("assets"));
                p = d.parent().map(Path::to_path_buf);
            }
        }
    }
    cands.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    cands.into_iter().find(|p| p.join("font/k8x12.bdf").exists()).expect("assets/ が見つからない（WRD_ASSETS で場所を指定できる）")
}

impl Assets {
    pub fn load() -> Assets {
        let dir = find_assets_dir();
        let mut lpc = HashMap::new();
        for name in [
            "warrior", "ranger", "sorceress", "necromancer", "skeleton", "skeleton_mage", "zombie", "goblin", "shaman", "troll", "boarman", "mummy", "bonelord",
            "demon",
        ] {
            let ld = |a: &str| Sprite::load(&dir.join(format!("chars/{name}/{a}.png")));
            let mk = |s: Sprite| {
                let f = if s.h >= 768 { 192 } else { 64 };
                Anim::new(s, f, f)
            };
            lpc.insert(name.to_string(), Lpc { walk: mk(ld("walk")), attack: mk(ld("attack")), cast: mk(ld("cast")), hurt: mk(ld("hurt")) });
        }
        let mut sheets = HashMap::new();
        for (n, f) in [
            ("bat", 64), ("slime", 64), ("ghost", 64), ("eyeball", 64), ("snake", 64), ("big_worm", 64), ("small_worm", 64), ("man_eater_flower", 128),
            ("bee", 32), ("pumpking", 64), ("imp_walk", 64), ("imp_attack", 64), ("golem-walk", 64), ("golem-atk", 64), ("golem-die", 64),
        ] {
            sheets.insert(n.to_string(), Anim::new(Sprite::load(&dir.join(format!("sprites/{n}.png"))), f, f));
        }
        let mut tiles = HashMap::new();
        for n in ["castlewalls", "castlefloors", "castlefloors_outside", "dungeon", "treetop", "trunk", "house", "cement", "build_atlas", "obj_misk_atlas"] {
            tiles.insert(n.to_string(), Sprite::load(&dir.join(format!("tiles/{n}.png"))));
        }
        let mut icons = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(dir.join("icons")) {
            for e in rd.flatten() {
                let p = e.path();
                if let Some(stem) = p.file_stem() {
                    icons.insert(stem.to_string_lossy().to_string(), Sprite::load(&p));
                }
            }
        }
        Assets {
            terrain: Sprite::load(&dir.join("tiles/terrain_atlas.png")),
            font: Font::load_bdf(&dir.join("font/k8x12.bdf")),
            lpc,
            sheets,
            tiles,
            icons,
            dir,
        }
    }
}

pub fn class_art(c: ClassId) -> &'static str {
    match c {
        ClassId::Warrior => "warrior",
        ClassId::Ranger => "ranger",
        ClassId::Sorceress => "sorceress",
        ClassId::Necromancer => "necromancer",
    }
}

/// モンスターの絵と大きさ（倍率）。
pub fn monster_art(m: MonsterId) -> (Art, f32) {
    use MonsterId::*;
    let l = |s: &str| Art::Lpc(s.into());
    let s = |w: &str| Art::Sheet { walk: w.into(), attack: None };
    match m {
        Slime => (s("slime"), 1.0),
        Bat => (s("bat"), 1.0),
        Goblin => (l("goblin"), 0.85),
        Skeleton => (l("skeleton"), 1.0),
        SkeletonMage => (l("skeleton_mage"), 1.0),
        Zombie => (l("zombie"), 1.0),
        Ghost => (s("ghost"), 1.0),
        Boarman => (l("boarman"), 1.0),
        Eyeball => (s("eyeball"), 1.0),
        Snake => (s("snake"), 1.0),
        Mummy => (l("mummy"), 1.0),
        FireImp => (Art::Sheet { walk: "imp_walk".into(), attack: Some("imp_attack".into()) }, 1.0),
        CaveTroll => (l("troll"), 1.3),
        Shaman => (l("shaman"), 1.0),
        BoneLord => (l("bonelord"), 2.0),
        TreantKing => (s("man_eater_flower"), 1.7),
        SandWyrm => (s("big_worm"), 2.4),
        AbyssDemon => (l("demon"), 2.2),
    }
}

pub fn minion_art(m: MinionId) -> (Art, f32) {
    match m {
        MinionId::Skeleton => (Art::Lpc("skeleton".into()), 1.0),
        MinionId::Golem => (Art::Sheet { walk: "golem-walk".into(), attack: Some("golem-atk".into()) }, 1.15),
    }
}

/// 向き（ラジアン、y は下向き）→ LPC の行（0 上, 1 左, 2 下, 3 右）。
pub fn dir_row(face: f32) -> i32 {
    let a = face.to_degrees().rem_euclid(360.0);
    if !(45.0..315.0).contains(&a) {
        3
    } else if a < 135.0 {
        2
    } else if a < 225.0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::dir_row;

    #[test]
    fn facing_to_lpc_row() {
        assert_eq!(dir_row(0.0), 3); // 右
        assert_eq!(dir_row(std::f32::consts::FRAC_PI_2), 2); // 下
        assert_eq!(dir_row(std::f32::consts::PI), 1); // 左
        assert_eq!(dir_row(-std::f32::consts::FRAC_PI_2), 0); // 上
    }
}
