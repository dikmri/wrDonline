//! 能力値。パッシブツリー・装備・レベルから足し合わせる。

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum Stat {
    /// 最大ライフ（足し算）
    Life,
    /// 最大ライフ（% 増加）
    LifePct,
    Mana,
    LifeRegen,
    ManaRegen,
    Armor,
    /// 移動速度 % 増加
    MoveSpeed,
    AttackSpeed,
    CastSpeed,
    /// クリティカル率（% ポイント）
    CritChance,
    /// クリティカル倍率（% ポイント）
    CritMulti,
    /// 全ダメージ % 増加
    Damage,
    MeleeDamage,
    ProjDamage,
    SpellDamage,
    MinionDamage,
    MinionLife,
    FireDamage,
    ColdDamage,
    LightningDamage,
    PhysDamage,
    /// 範囲 % 増加
    Area,
    /// 攻撃が当たるたびにライフ回復
    LifeOnHit,
    /// クールダウン短縮 %
    Cdr,
    /// 追加の飛び道具の数
    ExtraProjectiles,
    /// 召喚上限 +
    MaxMinions,
    /// ダメージの何 % をライフ吸収
    LifeLeech,
    /// 被ダメージ軽減 %
    DamageTaken,
}

pub const STAT_COUNT: usize = Stat::DamageTaken as usize + 1;

impl Stat {
    pub fn all() -> [Stat; STAT_COUNT] {
        use Stat::*;
        [
            Life, LifePct, Mana, LifeRegen, ManaRegen, Armor, MoveSpeed, AttackSpeed, CastSpeed, CritChance, CritMulti, Damage,
            MeleeDamage, ProjDamage, SpellDamage, MinionDamage, MinionLife, FireDamage, ColdDamage, LightningDamage, PhysDamage,
            Area, LifeOnHit, Cdr, ExtraProjectiles, MaxMinions, LifeLeech, DamageTaken,
        ]
    }

    /// 表示用の文。`{}` に値が入る。
    pub fn describe(self, v: f32) -> String {
        use Stat::*;
        let n = if v.fract().abs() < 0.01 { format!("{}", v as i32) } else { format!("{v:.1}") };
        match self {
            Life => format!("最大ライフ +{n}"),
            LifePct => format!("最大ライフ +{n}%"),
            Mana => format!("最大マナ +{n}"),
            LifeRegen => format!("ライフ再生 毎秒 +{n}"),
            ManaRegen => format!("マナ再生 毎秒 +{n}"),
            Armor => format!("アーマー +{n}"),
            MoveSpeed => format!("移動速度 +{n}%"),
            AttackSpeed => format!("攻撃速度 +{n}%"),
            CastSpeed => format!("詠唱速度 +{n}%"),
            CritChance => format!("クリティカル率 +{n}%"),
            CritMulti => format!("クリティカル倍率 +{n}%"),
            Damage => format!("ダメージ +{n}%"),
            MeleeDamage => format!("近接ダメージ +{n}%"),
            ProjDamage => format!("飛び道具ダメージ +{n}%"),
            SpellDamage => format!("呪文ダメージ +{n}%"),
            MinionDamage => format!("召喚ダメージ +{n}%"),
            MinionLife => format!("召喚ライフ +{n}%"),
            FireDamage => format!("火ダメージ +{n}%"),
            ColdDamage => format!("冷気ダメージ +{n}%"),
            LightningDamage => format!("雷ダメージ +{n}%"),
            PhysDamage => format!("物理ダメージ +{n}%"),
            Area => format!("効果範囲 +{n}%"),
            LifeOnHit => format!("命中時ライフ +{n}"),
            Cdr => format!("クールダウン短縮 {n}%"),
            ExtraProjectiles => format!("飛び道具 +{n}"),
            MaxMinions => format!("召喚の上限 +{n}"),
            LifeLeech => format!("ライフ吸収 {n}%"),
            DamageTaken => format!("被ダメージ -{n}%"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mod {
    pub stat: Stat,
    pub value: f32,
}

impl Mod {
    pub const fn new(stat: Stat, value: f32) -> Mod {
        Mod { stat, value }
    }
}

/// 足し合わせた能力値。
#[derive(Clone, Debug, PartialEq)]
pub struct Stats(pub [f32; STAT_COUNT]);

impl Default for Stats {
    fn default() -> Self {
        Stats([0.0; STAT_COUNT])
    }
}

impl Stats {
    pub fn get(&self, s: Stat) -> f32 {
        self.0[s as usize]
    }
    pub fn add(&mut self, m: Mod) {
        self.0[m.stat as usize] += m.value;
    }
    pub fn add_all(&mut self, mods: &[Mod]) {
        for m in mods {
            self.add(*m);
        }
    }

    pub fn max_life(&self) -> f32 {
        self.get(Stat::Life) * (1.0 + self.get(Stat::LifePct) / 100.0)
    }
    pub fn max_mana(&self) -> f32 {
        self.get(Stat::Mana)
    }
    pub fn move_speed(&self) -> f32 {
        // タイル毎秒
        5.2 * (1.0 + self.get(Stat::MoveSpeed) / 100.0).clamp(0.5, 2.0)
    }
    pub fn crit_chance(&self) -> f32 {
        (5.0 + self.get(Stat::CritChance)).min(80.0) / 100.0
    }
    pub fn crit_multi(&self) -> f32 {
        (150.0 + self.get(Stat::CritMulti)) / 100.0
    }
    pub fn area(&self) -> f32 {
        1.0 + self.get(Stat::Area) / 100.0
    }
    /// 攻撃なら攻撃速度、呪文なら詠唱速度の倍率。
    pub fn speed(&self, attack: bool) -> f32 {
        let inc = if attack { self.get(Stat::AttackSpeed) } else { self.get(Stat::CastSpeed) };
        (1.0 + inc / 100.0).clamp(0.3, 3.0)
    }
    pub fn cooldown_mult(&self) -> f32 {
        (1.0 - self.get(Stat::Cdr) / 100.0).clamp(0.3, 1.0)
    }
    /// 受けるダメージの倍率（アーマーと軽減）。
    pub fn damage_taken_mult(&self, hit: f32) -> f32 {
        let armor = self.get(Stat::Armor).max(0.0);
        // PoE 風: 大きな一撃ほどアーマーが効きにくい
        let red = armor / (armor + 10.0 * hit.max(1.0));
        (1.0 - red.min(0.75)) * (1.0 - self.get(Stat::DamageTaken).min(60.0) / 100.0)
    }
}
