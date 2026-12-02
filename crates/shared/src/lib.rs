//! wrD Online のサーバーとクライアントが分け合うもの。
//!
//! - [`proto`]: 通信のメッセージ（postcard で詰めて WebSocket のバイナリで送る）
//! - [`map`]: 種から同じ地図を作る（地図そのものは送らない）
//! - [`data`]: 職業・スキル・モンスターの表
//! - [`tree`]: パッシブスキルツリー
//! - [`items`]: アイテムと接辞
//! - [`stats`]: 能力値の計算

pub mod data;
pub mod items;
pub mod map;
pub mod proto;
pub mod rng;
pub mod stats;
pub mod tree;

/// サーバーが 1 秒に進める回数。
pub const TICK_HZ: u32 = 20;
/// 1 回の時間（秒）。
pub const TICK_DT: f32 = 1.0 / TICK_HZ as f32;
/// 通信の版。合わないクライアントは断る。
pub const PROTOCOL_VERSION: u32 = 4;
/// 上がれるレベルの上限。
pub const MAX_LEVEL: u32 = 50;

/// レベル `lv` から次へ上がるのに要る経験値。
pub fn xp_to_next(lv: u32) -> u64 {
    let l = lv as f64;
    (40.0 * l.powf(1.75) + 60.0 * l) as u64
}

/// 二点の距離の 2 乗。
#[inline]
pub fn dist2(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy
}

/// キャラクターの能力値（職業の基本 + レベル + ツリー + 装備）。サーバーとクライアントで同じ計算。
pub fn sheet_stats(s: &proto::Sheet, tree: &tree::Tree) -> stats::Stats {
    let mut st = stats::Stats::default();
    st.add_all(&s.class.base_mods());
    for _ in 1..s.level {
        st.add_all(&s.class.per_level());
    }
    st.add_all(&tree.mods_of(&s.allocated));
    for (_, it) in &s.equipped {
        st.add_all(&it.all_mods());
    }
    st
}
