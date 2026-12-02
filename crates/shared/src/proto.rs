//! 通信のメッセージ。WebSocket のバイナリフレーム 1 つに 1 メッセージを postcard で詰める。
//!
//! 流れ:
//! 1. クライアント → `Hello`（名前・職業・合言葉）
//! 2. サーバー → `Welcome`（自分の id・地図の種・キャラクターの全情報）
//! 3. 以後、クライアントは 20 回/秒 `Move`、技を使うたび `Cast`。
//!    サーバーは 20 回/秒 `Snapshot`（近くのものだけ）と `Events`（当たり・死・ドロップなど）を送る。

use crate::data::{ClassId, Elem, MinionId, MonsterId, SkillId};
use crate::items::{Item, Rarity, Slot};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum C2S {
    Hello { version: u32, name: String, class: ClassId, secret: u64 },
    /// 自分の位置（クライアントが動かし、サーバーが確かめる）
    Move { x: f32, y: f32, face: f32, moving: bool },
    /// 技を使う。`seq` はクライアントの通し番号（飛び道具の id に使う）
    Cast { seq: u16, skill: SkillId, x: f32, y: f32, tx: f32, ty: f32 },
    /// 技を外す・付ける（4 つの枠）
    SetSlot { slot: u8, skill: Option<SkillId> },
    SkillUp { skill: SkillId },
    Allocate { node: u16 },
    /// 全部の点を戻す（ゴールドがかかる）
    Respec,
    Pickup { loot: u32 },
    Equip { inv: u16 },
    Unequip { slot: Slot },
    Sell { inv: u16 },
    Respawn,
    Chat { text: String },
    Ping { t: u32 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum S2C {
    Welcome { id: u32, seed: u64, sheet: Box<Sheet>, motd: String },
    Rejected { reason: String },
    Snapshot { tick: u32, ents: Vec<EntState> },
    Events(Vec<Event>),
    /// 自分のキャラクターが変わった時（レベル・装備・ツリーなど）
    Sheet(Box<Sheet>),
    Chat { from: String, text: String, system: bool },
    Pong { t: u32 },
    /// 自分のライフとマナ（毎 tick。Sheet より小さい）
    Vitals { life: f32, mana: f32 },
}

/// 自分のキャラクターの全情報。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub class: ClassId,
    pub level: u32,
    pub xp: u64,
    pub gold: u32,
    pub passive_points: u32,
    pub skill_points: u32,
    pub allocated: Vec<u16>,
    /// 技ごとのランク（0 はまだ使えない）
    pub ranks: Vec<(SkillId, u32)>,
    pub slots: [Option<SkillId>; 4],
    pub equipped: Vec<(Slot, Item)>,
    pub inventory: Vec<Item>,
    pub life: f32,
    pub mana: f32,
}

impl Sheet {
    pub fn rank(&self, s: SkillId) -> u32 {
        self.ranks.iter().find(|r| r.0 == s).map(|r| r.1).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum EntKind {
    Player(ClassId),
    Monster(MonsterId),
    Minion(MinionId),
}

/// 1 つの生き物の今の様子。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct EntState {
    pub id: u32,
    pub kind: EntKind,
    pub x: f32,
    pub y: f32,
    /// 向き（0..256 で 1 周）
    pub face: u8,
    /// ライフの割合（0..255）
    pub hp: u8,
    pub flags: u8,
    pub level: u8,
}

pub mod flags {
    pub const MOVING: u8 = 1;
    pub const ATTACKING: u8 = 2;
    pub const FROZEN: u8 = 4;
    pub const ELITE: u8 = 8;
    pub const INVULN: u8 = 16;
    pub const DEAD: u8 = 32;
    pub const BUFFED: u8 = 64;
    pub const WINDUP: u8 = 128;
}

pub fn face_to_u8(a: f32) -> u8 {
    ((a / std::f32::consts::TAU).rem_euclid(1.0) * 256.0) as u8
}
pub fn u8_to_face(v: u8) -> f32 {
    v as f32 / 256.0 * std::f32::consts::TAU
}

/// 飛び道具の種類（見た目と音が変わる）
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ProjKind {
    Arrow,
    Fireball,
    BoneSpear,
    BoneSpirit,
    TornadoArrow,
    Trap,
    /// 敵の飛び道具
    IceBolt,
    FireBolt,
    LightningBolt,
    BossOrb,
}

/// 技の見た目（他の人の技を見せる・自分の技を確かめるため）
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FxKind {
    Cleave,
    LeapLand,
    GroundSlam,
    WarCry,
    Whirl,
    FrostNova,
    TeleportOut,
    TeleportIn,
    MeteorFall,
    MeteorImpact,
    Explosion,
    SmallExplosion,
    CorpseBoom,
    RaiseDead,
    DashTrail,
    ArrowRain,
    LevelUp,
    Heal,
    MonsterSlash,
    BossSlam,
    BossNova,
    Spawn,
    Portal,
    BoneBurst,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Event {
    Hit { target: u32, src: u32, amount: u32, crit: bool, elem: Elem, kill: bool },
    /// 何かが死んだ（死体を残す。ネクロの材料）
    Died { id: u32, x: f32, y: f32, corpse: u32 },
    CorpseGone { corpse: u32 },
    Proj { id: u32, owner: u32, kind: ProjKind, x: f32, y: f32, vx: f32, vy: f32, life: f32, target: u32 },
    ProjEnd { id: u32, x: f32, y: f32 },
    Fx { kind: FxKind, owner: u32, x: f32, y: f32, tx: f32, ty: f32, size: f32 },
    /// チェインライトニングの通り道
    Chain { owner: u32, pts: Vec<(f32, f32)> },
    /// 地面の予告（敵の大技）。`delay` 秒後に当たる
    Telegraph { x: f32, y: f32, radius: f32, delay: f32 },
    /// 燃える地面など
    Ground { x: f32, y: f32, radius: f32, time: f32, elem: Elem },
    Loot { id: u32, x: f32, y: f32, rarity: Rarity, name: String, gold: u32 },
    LootGone { id: u32, by: u32 },
    LevelUp { id: u32, level: u32 },
    PlayerInfo { id: u32, name: String, class: ClassId, level: u32 },
    PlayerLeft { id: u32 },
    /// 自分が技を使えなかった（マナ不足など）
    CastFailed { seq: u16, reason: String },
    /// サーバーが自分の位置を直した（ワープ・押し戻し）
    Teleported { id: u32, x: f32, y: f32 },
    BossSpawned { id: u32, name: String },
    BossKilled { id: u32, name: String, by: String },
    Respawned { id: u32, x: f32, y: f32 },
}

pub fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_stdvec(v).expect("encode")
}

pub fn decode<'a, T: Deserialize<'a>>(b: &'a [u8]) -> Option<T> {
    postcard::from_bytes(b).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let m = C2S::Cast { seq: 3, skill: SkillId::BoneSpear, x: 1.0, y: 2.0, tx: 3.0, ty: 4.0 };
        let b = encode(&m);
        assert_eq!(decode::<C2S>(&b), Some(m));
        let e = S2C::Events(vec![Event::Hit { target: 1, src: 2, amount: 30, crit: true, elem: Elem::Fire, kill: false }]);
        assert_eq!(decode::<S2C>(&encode(&e)), Some(e));
    }

    #[test]
    fn snapshot_is_small() {
        let s = EntState { id: 1000, kind: EntKind::Monster(MonsterId::Skeleton), x: 100.5, y: 99.25, face: 3, hp: 255, flags: 0, level: 7 };
        // 1 体あたり 20 バイトくらいに収まる
        assert!(encode(&s).len() <= 20, "{}", encode(&s).len());
    }
}
