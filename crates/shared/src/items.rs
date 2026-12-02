//! アイテム。Diablo 風にレア度があり、レアほど接辞（ランダムな能力）が多い。

use crate::data::ClassId;
use crate::rng::Rng;
use crate::stats::{Mod, Stat};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
}

impl Rarity {
    pub fn color(self) -> u32 {
        match self {
            Rarity::Normal => 0xe6e6e6,
            Rarity::Magic => 0x6f8cff,
            Rarity::Rare => 0xffe25a,
            Rarity::Unique => 0xff8a1e,
        }
    }
    pub fn name_ja(self) -> &'static str {
        match self {
            Rarity::Normal => "ノーマル",
            Rarity::Magic => "マジック",
            Rarity::Rare => "レア",
            Rarity::Unique => "ユニーク",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum Slot {
    Weapon,
    Body,
    Helm,
    Ring,
    Amulet,
}

impl Slot {
    pub const ALL: [Slot; 5] = [Slot::Weapon, Slot::Helm, Slot::Body, Slot::Ring, Slot::Amulet];
    pub fn name_ja(self) -> &'static str {
        match self {
            Slot::Weapon => "武器",
            Slot::Body => "鎧",
            Slot::Helm => "兜",
            Slot::Ring => "指輪",
            Slot::Amulet => "首飾り",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum Base {
    Sword,
    Axe,
    Bow,
    Staff,
    Wand,
    Scythe,
    Plate,
    Leather,
    Robe,
    Helmet,
    Hood,
    Ring,
    Amulet,
}

impl Base {
    pub fn slot(self) -> Slot {
        match self {
            Base::Sword | Base::Axe | Base::Bow | Base::Staff | Base::Wand | Base::Scythe => Slot::Weapon,
            Base::Plate | Base::Leather | Base::Robe => Slot::Body,
            Base::Helmet | Base::Hood => Slot::Helm,
            Base::Ring => Slot::Ring,
            Base::Amulet => Slot::Amulet,
        }
    }
    pub fn name_ja(self) -> &'static str {
        match self {
            Base::Sword => "剣",
            Base::Axe => "斧",
            Base::Bow => "弓",
            Base::Staff => "杖",
            Base::Wand => "ワンド",
            Base::Scythe => "大鎌",
            Base::Plate => "板金鎧",
            Base::Leather => "革鎧",
            Base::Robe => "ローブ",
            Base::Helmet => "兜",
            Base::Hood => "フード",
            Base::Ring => "指輪",
            Base::Amulet => "首飾り",
        }
    }
    /// 素の能力（アイテムレベルで伸びる）。
    pub fn implicit(self, ilvl: u32) -> Vec<Mod> {
        use Stat::*;
        let l = ilvl as f32;
        match self {
            Base::Sword => vec![Mod::new(MeleeDamage, 10.0 + l * 1.5)],
            Base::Axe => vec![Mod::new(PhysDamage, 12.0 + l * 1.6)],
            Base::Bow => vec![Mod::new(ProjDamage, 10.0 + l * 1.5)],
            Base::Staff => vec![Mod::new(SpellDamage, 12.0 + l * 1.5)],
            Base::Wand => vec![Mod::new(CastSpeed, 5.0 + l * 0.3)],
            Base::Scythe => vec![Mod::new(MinionDamage, 12.0 + l * 1.6)],
            Base::Plate => vec![Mod::new(Armor, 30.0 + l * 6.0)],
            Base::Leather => vec![Mod::new(Armor, 15.0 + l * 3.0), Mod::new(MoveSpeed, 3.0)],
            Base::Robe => vec![Mod::new(Mana, 15.0 + l * 2.0)],
            Base::Helmet => vec![Mod::new(Armor, 15.0 + l * 3.0)],
            Base::Hood => vec![Mod::new(CritChance, 1.0 + l * 0.05)],
            Base::Ring => vec![Mod::new(Life, 8.0 + l * 1.0)],
            Base::Amulet => vec![Mod::new(Damage, 4.0 + l * 0.4)],
        }
    }
    /// その職業によく出るもの
    pub fn for_class(c: ClassId) -> &'static [Base] {
        match c {
            ClassId::Warrior => &[Base::Sword, Base::Axe, Base::Plate, Base::Helmet],
            ClassId::Ranger => &[Base::Bow, Base::Leather, Base::Hood],
            ClassId::Sorceress => &[Base::Staff, Base::Wand, Base::Robe, Base::Hood],
            ClassId::Necromancer => &[Base::Scythe, Base::Wand, Base::Robe, Base::Hood],
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub base: Base,
    pub rarity: Rarity,
    pub ilvl: u32,
    pub name: String,
    pub mods: Vec<Mod>,
}

impl Item {
    pub fn all_mods(&self) -> Vec<Mod> {
        let mut v = self.base.implicit(self.ilvl);
        v.extend(self.mods.iter().copied());
        v
    }

    /// 店に売った時のゴールド。
    pub fn value(&self) -> u32 {
        let r = match self.rarity {
            Rarity::Normal => 1,
            Rarity::Magic => 3,
            Rarity::Rare => 8,
            Rarity::Unique => 25,
        };
        (r * (5 + self.ilvl * 2)) as u32
    }

    /// 落とすアイテムを作る。`luck` は 0 が普通、ボスは大きい。
    pub fn roll(rng: &mut Rng, ilvl: u32, class_hint: Option<ClassId>, luck: f32) -> Item {
        use Stat::*;
        let bases_all = [
            Base::Sword, Base::Axe, Base::Bow, Base::Staff, Base::Wand, Base::Scythe, Base::Plate, Base::Leather, Base::Robe,
            Base::Helmet, Base::Hood, Base::Ring, Base::Amulet,
        ];
        let base = match class_hint {
            Some(c) if rng.chance(0.6) => *rng.pick(Base::for_class(c)),
            _ => *rng.pick(&bases_all),
        };
        let r = rng.f32() / (1.0 + luck);
        let rarity = if r < 0.015 {
            Rarity::Unique
        } else if r < 0.12 {
            Rarity::Rare
        } else if r < 0.45 {
            Rarity::Magic
        } else {
            Rarity::Normal
        };
        let n_mods = match rarity {
            Rarity::Normal => 0,
            Rarity::Magic => 1 + rng.below(2),
            Rarity::Rare => 3 + rng.below(2),
            Rarity::Unique => 5,
        };
        let pool: [(Stat, f32); 20] = [
            (Life, 10.0), (LifePct, 4.0), (Mana, 8.0), (Armor, 15.0), (MoveSpeed, 3.0), (AttackSpeed, 4.0), (CastSpeed, 4.0),
            (CritChance, 1.5), (CritMulti, 10.0), (Damage, 6.0), (MeleeDamage, 10.0), (ProjDamage, 10.0), (SpellDamage, 10.0),
            (MinionDamage, 12.0), (FireDamage, 12.0), (ColdDamage, 12.0), (LightningDamage, 12.0), (LifeOnHit, 2.0),
            (LifeRegen, 1.5), (ManaRegen, 1.5),
        ];
        let mut mods: Vec<Mod> = Vec::new();
        while mods.len() < n_mods as usize {
            let (s, v) = *rng.pick(&pool);
            if mods.iter().any(|m| m.stat == s) {
                continue;
            }
            let scale = 1.0 + ilvl as f32 * 0.08;
            let mut val = v * scale * rng.range(0.7, 1.3);
            if rarity == Rarity::Unique {
                val *= 1.6;
            }
            if matches!(s, MoveSpeed | CritChance) {
                val = val.min(v * 4.0);
            }
            mods.push(Mod::new(s, (val * 10.0).round() / 10.0));
        }
        let name = match rarity {
            Rarity::Normal => base.name_ja().to_string(),
            Rarity::Magic => format!("{}{}", rng.pick(&PREFIX), base.name_ja()),
            Rarity::Rare => format!("{}{}「{}」", rng.pick(&PREFIX), base.name_ja(), rng.pick(&RARE_NAMES)),
            Rarity::Unique => rng.pick(&UNIQUE_NAMES).to_string(),
        };
        Item { base, rarity, ilvl, name, mods }
    }
}

const PREFIX: [&str; 12] =
    ["鋭い", "燃える", "凍てつく", "轟く", "頑丈な", "素早い", "呪われた", "聖なる", "古びた", "輝く", "血塗られた", "影の"];
const RARE_NAMES: [&str; 10] = ["破滅の牙", "星喰い", "嵐の囁き", "黄昏の誓い", "骨砕き", "月影", "紅蓮", "深淵の目", "暁の翼", "鉄の意志"];
const UNIQUE_NAMES: [&str; 8] =
    ["魔剣ドゥームブリンガー", "冥王の大鎌", "世界樹の長弓", "星界の杖", "竜鱗の鎧", "死者の王冠", "不死鳥の指輪", "虚無の首飾り"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_have_right_mod_count() {
        let mut rng = Rng::new(1);
        for _ in 0..500 {
            let it = Item::roll(&mut rng, 10, None, 0.0);
            let n = it.mods.len();
            match it.rarity {
                Rarity::Normal => assert_eq!(n, 0),
                Rarity::Magic => assert!((1..=2).contains(&n)),
                Rarity::Rare => assert!((3..=4).contains(&n)),
                Rarity::Unique => assert_eq!(n, 5),
            }
        }
    }
}
