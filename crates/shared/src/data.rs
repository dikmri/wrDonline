//! 職業・スキル・モンスターの表。数値はサーバーとクライアントの両方が見る。

use crate::map::Biome;
use crate::stats::{Mod, Stat};
use serde::{Deserialize, Serialize};

// ───────────────────────── 職業 ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum ClassId {
    Warrior,
    Ranger,
    Sorceress,
    Necromancer,
}

impl ClassId {
    pub const ALL: [ClassId; 4] = [ClassId::Warrior, ClassId::Ranger, ClassId::Sorceress, ClassId::Necromancer];

    pub fn name_ja(self) -> &'static str {
        match self {
            ClassId::Warrior => "ウォリアー",
            ClassId::Ranger => "レンジャー",
            ClassId::Sorceress => "ソーサレス",
            ClassId::Necromancer => "ネクロマンサー",
        }
    }

    pub fn blurb_ja(self) -> &'static str {
        match self {
            ClassId::Warrior => "大剣で薙ぎ払い、跳びかかって地を砕く。硬くて強い近接職。",
            ClassId::Ranger => "矢の雨と罠で群れを溶かす。素早い飛び道具の職。",
            ClassId::Sorceress => "火球・氷・雷・隕石。派手な元素魔法の職。",
            ClassId::Necromancer => "骨の槍と死体爆破、骸骨の軍勢を従える召喚の職。",
        }
    }

    /// レベル 1 の能力値（ツリーのはじまりの点の分は含まない）。
    pub fn base_mods(self) -> Vec<Mod> {
        use Stat::*;
        let (life, mana, armor) = match self {
            ClassId::Warrior => (120.0, 50.0, 30.0),
            ClassId::Ranger => (95.0, 60.0, 12.0),
            ClassId::Sorceress => (80.0, 90.0, 5.0),
            ClassId::Necromancer => (85.0, 85.0, 8.0),
        };
        vec![
            Mod::new(Life, life),
            Mod::new(Mana, mana),
            Mod::new(Armor, armor),
            Mod::new(LifeRegen, 1.0),
            Mod::new(ManaRegen, 4.0),
        ]
    }

    /// レベルが 1 上がるごとに増える分。
    pub fn per_level(self) -> Vec<Mod> {
        use Stat::*;
        match self {
            ClassId::Warrior => vec![Mod::new(Life, 14.0), Mod::new(Mana, 4.0), Mod::new(Armor, 4.0)],
            ClassId::Ranger => vec![Mod::new(Life, 11.0), Mod::new(Mana, 5.0), Mod::new(Armor, 2.0)],
            ClassId::Sorceress => vec![Mod::new(Life, 9.0), Mod::new(Mana, 8.0), Mod::new(Armor, 1.0)],
            ClassId::Necromancer => vec![Mod::new(Life, 10.0), Mod::new(Mana, 7.0), Mod::new(Armor, 1.0)],
        }
    }

    pub fn skills(self) -> &'static [SkillId] {
        use SkillId::*;
        match self {
            ClassId::Warrior => &[Cleave, LeapSlam, GroundSlam, WarCry, Whirlwind],
            ClassId::Ranger => &[SplitArrow, Dash, ExplosiveTrap, RainOfArrows, TornadoShot],
            ClassId::Sorceress => &[Fireball, FrostNova, ChainLightning, Teleport, Meteor],
            ClassId::Necromancer => &[BoneSpear, RaiseSkeleton, BoneSpirit, CorpseExplosion, SummonGolem],
        }
    }

    /// テーマ色（UI と効果に使う）。0xRRGGBB
    pub fn color(self) -> u32 {
        match self {
            ClassId::Warrior => 0xff5a3c,
            ClassId::Ranger => 0x6ce06c,
            ClassId::Sorceress => 0x5ab4ff,
            ClassId::Necromancer => 0xb46cff,
        }
    }
}

// ───────────────────────── スキル ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum SkillId {
    // ウォリアー
    Cleave,
    LeapSlam,
    GroundSlam,
    WarCry,
    Whirlwind,
    // レンジャー
    SplitArrow,
    Dash,
    ExplosiveTrap,
    RainOfArrows,
    TornadoShot,
    // ソーサレス
    Fireball,
    FrostNova,
    ChainLightning,
    Teleport,
    Meteor,
    // ネクロマンサー
    BoneSpear,
    RaiseSkeleton,
    BoneSpirit,
    CorpseExplosion,
    SummonGolem,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum Elem {
    Phys,
    Fire,
    Cold,
    Lightning,
    /// 骨（ネクロ）。物理として扱うが色が違う。
    Bone,
}

impl Elem {
    pub fn color(self) -> u32 {
        match self {
            Elem::Phys => 0xffffff,
            Elem::Fire => 0xff8a2a,
            Elem::Cold => 0x7fd8ff,
            Elem::Lightning => 0xfff27a,
            Elem::Bone => 0xe8dcff,
        }
    }
    pub fn stat(self) -> Stat {
        match self {
            Elem::Phys | Elem::Bone => Stat::PhysDamage,
            Elem::Fire => Stat::FireDamage,
            Elem::Cold => Stat::ColdDamage,
            Elem::Lightning => Stat::LightningDamage,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    Melee,
    Projectile,
    Spell,
    Area,
    Minion,
    Movement,
}

pub struct SkillDef {
    pub id: SkillId,
    pub name_ja: &'static str,
    pub desc_ja: &'static str,
    pub unlock: u32,
    pub mana: f32,
    /// 秒
    pub cooldown: f32,
    /// 動けなくなる時間（秒、速度で縮む）
    pub lock: f32,
    /// ランク 1 の基本ダメージ（最小, 最大）
    pub dmg: (f32, f32),
    pub elem: Elem,
    pub tags: &'static [Tag],
    /// 届く距離（タイル）
    pub range: f32,
    /// 攻撃（攻撃速度が効く）か呪文か
    pub attack: bool,
}

impl SkillId {
    pub fn def(self) -> &'static SkillDef {
        &SKILLS[self as usize]
    }

    pub fn all() -> impl Iterator<Item = SkillId> {
        ClassId::ALL.iter().flat_map(|c| c.skills().iter().copied())
    }

    pub fn from_u8(v: u8) -> Option<SkillId> {
        SkillId::all().find(|s| *s as u8 == v)
    }

    /// ランク `rank`（1 から）のダメージ。
    pub fn damage_at(self, rank: u32, level: u32) -> (f32, f32) {
        let d = self.def();
        let m = 1.0 + 0.16 * (rank.max(1) - 1) as f32 + 0.06 * level.saturating_sub(1) as f32;
        (d.dmg.0 * m, d.dmg.1 * m)
    }

    pub fn has(self, t: Tag) -> bool {
        self.def().tags.contains(&t)
    }
}

use Tag::*;

pub static SKILLS: [SkillDef; 20] = [
    SkillDef { id: SkillId::Cleave, name_ja: "クリーブ", desc_ja: "前方を大きく薙ぎ払う。複数の敵に当たる。", unlock: 1, mana: 0.0, cooldown: 0.0, lock: 0.42, dmg: (9.0, 14.0), elem: Elem::Phys, tags: &[Melee, Area], range: 2.2, attack: true },
    SkillDef { id: SkillId::LeapSlam, name_ja: "リープスラム", desc_ja: "狙った場所へ跳び、着地で周りを叩き潰す。", unlock: 2, mana: 10.0, cooldown: 2.5, lock: 0.55, dmg: (16.0, 24.0), elem: Elem::Phys, tags: &[Melee, Area, Movement], range: 7.0, attack: true },
    SkillDef { id: SkillId::GroundSlam, name_ja: "グラウンドスラム", desc_ja: "大地を割り、前方へ衝撃波を走らせて敵を気絶させる。", unlock: 4, mana: 12.0, cooldown: 1.2, lock: 0.6, dmg: (20.0, 30.0), elem: Elem::Phys, tags: &[Melee, Area], range: 5.0, attack: true },
    SkillDef { id: SkillId::WarCry, name_ja: "ウォークライ", desc_ja: "雄叫びで周りの敵を吹き飛ばし、しばらく与ダメージが増える。", unlock: 6, mana: 15.0, cooldown: 8.0, lock: 0.35, dmg: (10.0, 14.0), elem: Elem::Phys, tags: &[Area], range: 4.5, attack: true },
    SkillDef { id: SkillId::Whirlwind, name_ja: "ワールウィンド", desc_ja: "押し続ける間、回転しながら進み周りを斬り続ける。", unlock: 9, mana: 5.0, cooldown: 0.0, lock: 0.0, dmg: (8.0, 12.0), elem: Elem::Phys, tags: &[Melee, Area], range: 1.8, attack: true },
    SkillDef { id: SkillId::SplitArrow, name_ja: "スプリットアロー", desc_ja: "扇状に何本もの矢を放つ。", unlock: 1, mana: 0.0, cooldown: 0.0, lock: 0.38, dmg: (6.0, 10.0), elem: Elem::Phys, tags: &[Projectile], range: 12.0, attack: true },
    SkillDef { id: SkillId::Dash, name_ja: "ダッシュ", desc_ja: "狙った方向へ素早く飛び退く。その間は無敵。", unlock: 2, mana: 6.0, cooldown: 1.8, lock: 0.18, dmg: (0.0, 0.0), elem: Elem::Phys, tags: &[Movement], range: 5.0, attack: true },
    SkillDef { id: SkillId::ExplosiveTrap, name_ja: "エクスプローシブトラップ", desc_ja: "罠を投げる。敵が近づくと大爆発し、さらに小爆発が続く。", unlock: 4, mana: 12.0, cooldown: 1.5, lock: 0.3, dmg: (22.0, 34.0), elem: Elem::Fire, tags: &[Area], range: 8.0, attack: true },
    SkillDef { id: SkillId::RainOfArrows, name_ja: "レインオブアロー", desc_ja: "狙った場所に矢の雨を降らせる。", unlock: 6, mana: 16.0, cooldown: 1.0, lock: 0.45, dmg: (7.0, 11.0), elem: Elem::Phys, tags: &[Projectile, Area], range: 11.0, attack: true },
    SkillDef { id: SkillId::TornadoShot, name_ja: "トルネードショット", desc_ja: "狙った場所で弾け、四方八方へ矢が飛び散る。", unlock: 9, mana: 14.0, cooldown: 0.0, lock: 0.42, dmg: (12.0, 18.0), elem: Elem::Phys, tags: &[Projectile], range: 12.0, attack: true },
    SkillDef { id: SkillId::Fireball, name_ja: "ファイアボール", desc_ja: "爆発する火の玉を放つ。", unlock: 1, mana: 4.0, cooldown: 0.0, lock: 0.4, dmg: (9.0, 15.0), elem: Elem::Fire, tags: &[Spell, Projectile, Area], range: 12.0, attack: false },
    SkillDef { id: SkillId::FrostNova, name_ja: "フロストノヴァ", desc_ja: "周りの敵を凍らせ、動きを止める。", unlock: 2, mana: 12.0, cooldown: 3.0, lock: 0.35, dmg: (12.0, 18.0), elem: Elem::Cold, tags: &[Spell, Area], range: 4.0, attack: false },
    SkillDef { id: SkillId::ChainLightning, name_ja: "チェインライトニング", desc_ja: "敵から敵へ連鎖する稲妻。", unlock: 4, mana: 10.0, cooldown: 0.0, lock: 0.38, dmg: (5.0, 28.0), elem: Elem::Lightning, tags: &[Spell], range: 9.0, attack: false },
    SkillDef { id: SkillId::Teleport, name_ja: "テレポート", desc_ja: "狙った場所へ瞬間移動し、着地で雷を放つ。", unlock: 6, mana: 14.0, cooldown: 2.0, lock: 0.2, dmg: (8.0, 16.0), elem: Elem::Lightning, tags: &[Spell, Movement, Area], range: 9.0, attack: false },
    SkillDef { id: SkillId::Meteor, name_ja: "メテオ", desc_ja: "空から巨大な隕石を落とす。燃える地面が残る。", unlock: 9, mana: 30.0, cooldown: 4.0, lock: 0.6, dmg: (60.0, 90.0), elem: Elem::Fire, tags: &[Spell, Area], range: 12.0, attack: false },
    SkillDef { id: SkillId::BoneSpear, name_ja: "ボーンスピア", desc_ja: "敵を貫く骨の槍を放つ。", unlock: 1, mana: 5.0, cooldown: 0.0, lock: 0.38, dmg: (10.0, 16.0), elem: Elem::Bone, tags: &[Spell, Projectile], range: 14.0, attack: false },
    SkillDef { id: SkillId::RaiseSkeleton, name_ja: "レイズスケルトン", desc_ja: "骸骨の戦士を呼び出す。近くに死体があればそこから蘇らせ、マナがいらない。", unlock: 1, mana: 14.0, cooldown: 0.4, lock: 0.35, dmg: (6.0, 10.0), elem: Elem::Phys, tags: &[Spell, Minion], range: 9.0, attack: false },
    SkillDef { id: SkillId::BoneSpirit, name_ja: "ボーンスピリット", desc_ja: "敵を追いかけて爆ぜる霊を放つ。", unlock: 4, mana: 9.0, cooldown: 0.0, lock: 0.35, dmg: (22.0, 30.0), elem: Elem::Bone, tags: &[Spell, Projectile], range: 14.0, attack: false },
    SkillDef { id: SkillId::CorpseExplosion, name_ja: "コープスエクスプロージョン", desc_ja: "狙った場所の死体をすべて爆発させる。威力は死体の主の最大ライフに比例。", unlock: 6, mana: 12.0, cooldown: 0.3, lock: 0.32, dmg: (14.0, 20.0), elem: Elem::Fire, tags: &[Spell, Area], range: 11.0, attack: false },
    SkillDef { id: SkillId::SummonGolem, name_ja: "サモンゴーレム", desc_ja: "血と骨のゴーレムを呼ぶ。殴るたびに主人を癒す。", unlock: 9, mana: 30.0, cooldown: 10.0, lock: 0.5, dmg: (25.0, 40.0), elem: Elem::Phys, tags: &[Spell, Minion], range: 4.0, attack: false },
];

// ───────────────────────── モンスター ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum MonsterId {
    Slime,
    Bat,
    Goblin,
    Skeleton,
    SkeletonMage,
    Zombie,
    Ghost,
    Boarman,
    Eyeball,
    Snake,
    Mummy,
    FireImp,
    CaveTroll,
    Shaman,
    // ボス
    BoneLord,
    TreantKing,
    SandWyrm,
    AbyssDemon,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brain {
    /// 近づいて殴る
    Melee,
    /// 距離を取って撃つ
    Ranged,
    /// ためてから突進
    Charger,
    /// ボス（いくつかの技を順に使う）
    Boss,
}

pub struct MonsterDef {
    pub id: MonsterId,
    pub name_ja: &'static str,
    pub life: f32,
    pub dmg: f32,
    pub speed: f32,
    pub radius: f32,
    pub brain: Brain,
    pub elem: Elem,
    pub xp: f32,
    /// 攻撃の間隔（秒）
    pub attack_cd: f32,
    pub attack_range: f32,
}

impl MonsterId {
    pub fn def(self) -> &'static MonsterDef {
        &MONSTERS[self as usize]
    }
    pub fn is_boss(self) -> bool {
        matches!(self, MonsterId::BoneLord | MonsterId::TreantKing | MonsterId::SandWyrm | MonsterId::AbyssDemon)
    }
}

pub static MONSTERS: [MonsterDef; 18] = [
    MonsterDef { id: MonsterId::Slime, name_ja: "スライム", life: 22.0, dmg: 4.0, speed: 2.2, radius: 0.35, brain: Brain::Melee, elem: Elem::Phys, xp: 6.0, attack_cd: 1.1, attack_range: 0.9 },
    MonsterDef { id: MonsterId::Bat, name_ja: "コウモリ", life: 14.0, dmg: 3.0, speed: 4.2, radius: 0.3, brain: Brain::Melee, elem: Elem::Phys, xp: 5.0, attack_cd: 0.9, attack_range: 0.8 },
    MonsterDef { id: MonsterId::Goblin, name_ja: "ゴブリン", life: 30.0, dmg: 6.0, speed: 3.2, radius: 0.38, brain: Brain::Melee, elem: Elem::Phys, xp: 9.0, attack_cd: 1.0, attack_range: 1.0 },
    MonsterDef { id: MonsterId::Skeleton, name_ja: "スケルトン", life: 34.0, dmg: 7.0, speed: 2.8, radius: 0.38, brain: Brain::Melee, elem: Elem::Phys, xp: 10.0, attack_cd: 1.1, attack_range: 1.0 },
    MonsterDef { id: MonsterId::SkeletonMage, name_ja: "骸骨魔導士", life: 26.0, dmg: 8.0, speed: 2.4, radius: 0.38, brain: Brain::Ranged, elem: Elem::Cold, xp: 12.0, attack_cd: 2.0, attack_range: 7.0 },
    MonsterDef { id: MonsterId::Zombie, name_ja: "ゾンビ", life: 55.0, dmg: 10.0, speed: 1.6, radius: 0.42, brain: Brain::Melee, elem: Elem::Phys, xp: 12.0, attack_cd: 1.5, attack_range: 1.0 },
    MonsterDef { id: MonsterId::Ghost, name_ja: "ゴースト", life: 28.0, dmg: 8.0, speed: 3.0, radius: 0.35, brain: Brain::Ranged, elem: Elem::Cold, xp: 12.0, attack_cd: 2.2, attack_range: 6.0 },
    MonsterDef { id: MonsterId::Boarman, name_ja: "ボアマン", life: 32.0, dmg: 8.0, speed: 4.4, radius: 0.4, brain: Brain::Charger, elem: Elem::Phys, xp: 11.0, attack_cd: 1.6, attack_range: 1.0 },
    MonsterDef { id: MonsterId::Eyeball, name_ja: "イビルアイ", life: 30.0, dmg: 9.0, speed: 2.6, radius: 0.4, brain: Brain::Ranged, elem: Elem::Lightning, xp: 12.0, attack_cd: 1.9, attack_range: 6.5 },
    MonsterDef { id: MonsterId::Snake, name_ja: "サンドスネーク", life: 44.0, dmg: 11.0, speed: 2.8, radius: 0.42, brain: Brain::Charger, elem: Elem::Phys, xp: 14.0, attack_cd: 1.4, attack_range: 1.1 },
    MonsterDef { id: MonsterId::Mummy, name_ja: "マミー", life: 70.0, dmg: 13.0, speed: 1.8, radius: 0.42, brain: Brain::Melee, elem: Elem::Phys, xp: 16.0, attack_cd: 1.5, attack_range: 1.1 },
    MonsterDef { id: MonsterId::FireImp, name_ja: "ファイアインプ", life: 34.0, dmg: 12.0, speed: 3.2, radius: 0.35, brain: Brain::Ranged, elem: Elem::Fire, xp: 15.0, attack_cd: 1.8, attack_range: 7.0 },
    MonsterDef { id: MonsterId::CaveTroll, name_ja: "洞窟トロール", life: 120.0, dmg: 18.0, speed: 2.2, radius: 0.6, brain: Brain::Charger, elem: Elem::Phys, xp: 26.0, attack_cd: 1.8, attack_range: 1.3 },
    MonsterDef { id: MonsterId::Shaman, name_ja: "オークシャーマン", life: 40.0, dmg: 12.0, speed: 2.6, radius: 0.4, brain: Brain::Ranged, elem: Elem::Lightning, xp: 16.0, attack_cd: 1.9, attack_range: 7.0 },
    MonsterDef { id: MonsterId::BoneLord, name_ja: "骨の王 グリムボーン", life: 1600.0, dmg: 22.0, speed: 2.4, radius: 0.9, brain: Brain::Boss, elem: Elem::Cold, xp: 600.0, attack_cd: 1.2, attack_range: 1.6 },
    MonsterDef { id: MonsterId::TreantKing, name_ja: "森の主 オークハート", life: 1300.0, dmg: 18.0, speed: 2.0, radius: 1.0, brain: Brain::Boss, elem: Elem::Phys, xp: 450.0, attack_cd: 1.3, attack_range: 1.8 },
    MonsterDef { id: MonsterId::SandWyrm, name_ja: "砂竜 デザートファング", life: 2000.0, dmg: 26.0, speed: 2.8, radius: 1.0, brain: Brain::Boss, elem: Elem::Fire, xp: 800.0, attack_cd: 1.2, attack_range: 1.8 },
    MonsterDef { id: MonsterId::AbyssDemon, name_ja: "奈落の魔王 ゼル=ヴァゴス", life: 2800.0, dmg: 32.0, speed: 2.6, radius: 1.1, brain: Brain::Boss, elem: Elem::Fire, xp: 1200.0, attack_cd: 1.1, attack_range: 2.0 },
];

/// その地方に出るモンスター。
pub fn spawn_table(b: Biome) -> &'static [MonsterId] {
    use MonsterId::*;
    match b {
        Biome::Town => &[],
        Biome::Meadow => &[Slime, Slime, Bat, Goblin],
        Biome::Forest => &[Boarman, Eyeball, Goblin, Shaman, Bat],
        Biome::Graveyard => &[Skeleton, Skeleton, SkeletonMage, Zombie, Ghost],
        Biome::Desert => &[Snake, Mummy, FireImp, Skeleton],
        Biome::Cave => &[CaveTroll, FireImp, Eyeball, Bat, Shaman],
    }
}

pub fn boss_of(b: Biome) -> Option<MonsterId> {
    match b {
        Biome::Graveyard => Some(MonsterId::BoneLord),
        Biome::Forest => Some(MonsterId::TreantKing),
        Biome::Desert => Some(MonsterId::SandWyrm),
        Biome::Cave => Some(MonsterId::AbyssDemon),
        _ => None,
    }
}

/// レベルによる敵の強さの倍率（ライフ, ダメージ）。
pub fn monster_scale(level: u32) -> (f32, f32) {
    let l = level.max(1) as f32 - 1.0;
    (1.0 + 0.22 * l + 0.012 * l * l, 1.0 + 0.14 * l + 0.004 * l * l)
}

// ───────────────────────── 召喚 ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
#[repr(u8)]
pub enum MinionId {
    Skeleton,
    Golem,
}

/// 召喚の基本ライフ。
pub fn minion_life(m: MinionId, level: u32) -> f32 {
    let l = level as f32;
    match m {
        MinionId::Skeleton => 40.0 + 12.0 * l,
        MinionId::Golem => 160.0 + 30.0 * l,
    }
}
