//! ゲームの状態と、その進め方。
//!
//! - 自分のキャラクターはクライアントが先に動かす（予測）。サーバーは確かめて、ずれが大きい時だけ戻す
//! - 他のものはサーバーの絵（スナップショット）を 0.1 秒遅れで滑らかにつなぐ（補間）
//! - 技を押した瞬間に、自分の側だけで動き・音・光を出す（サーバーの返事を待たない）
//! - 当たった時はヒットストップ・画面の揺れ・白い点滅・振動・重ねた音で「手応え」を作る

use std::collections::{HashMap, VecDeque};

use gilrs::Button;
use kargui::Key;
use wrd_shared::data::{ClassId, Elem, MonsterId, SkillId, Tag};
use wrd_shared::items::Rarity;
use wrd_shared::map::{Biome, Map};
use wrd_shared::proto::{flags, u8_to_face, EntKind, Event, FxKind as NetFx, ProjKind, Sheet, C2S, S2C};
use wrd_shared::stats::Stats;
use wrd_shared::tree::Tree;
use wrd_shared::{sheet_stats, TICK_DT};

use crate::audio::Audio;
use crate::fx::{FxKind, Fxs, PKind};
use crate::gfx::{mix, H, W};
use crate::input::{Device, Input};
use crate::net::Conn;

/// 1 タイルの大きさ（画面のピクセル）
pub const PX: f32 = 32.0;
const PLAYER_R: f32 = 0.35;
/// 他のものを何秒遅れで見せるか
const INTERP_DELAY: f64 = 0.1;

#[derive(Clone, Copy)]
pub struct Snap {
    pub t: f64,
    pub x: f32,
    pub y: f32,
    pub face: f32,
    pub flags: u8,
    pub hp: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Attack,
    Cast,
}

pub struct Ent {
    pub id: u32,
    pub kind: EntKind,
    pub snaps: VecDeque<Snap>,
    pub x: f32,
    pub y: f32,
    pub face: f32,
    pub flags: u8,
    pub hp: f32,
    /// ゆっくり減る方のライフ（受けた量が見えるように）
    pub hp_lag: f32,
    pub level: u8,
    pub seen: f64,
    pub walk_t: f32,
    pub act: Option<(Act, f32, f32)>,
    pub flash: f32,
    pub squash: f32,
    pub recoil: (f32, f32),
    pub dying: Option<f32>,
    pub born: f32,
}

pub struct Proj {
    pub kind: ProjKind,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub t: f32,
    pub target: u32,
    /// 罠が止まる時刻
    pub stop_at: f32,
}

pub struct LootDrop {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub rarity: Rarity,
    pub name: String,
    pub gold: u32,
    pub t: f32,
}

pub struct Corpse {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub t: f32,
}

pub struct Leap {
    pub sx: f32,
    pub sy: f32,
    pub tx: f32,
    pub ty: f32,
    pub t: f32,
    pub dur: f32,
    pub height: f32,
    pub slam: bool,
}

pub struct Me {
    pub x: f32,
    pub y: f32,
    pub face: f32,
    pub moving: bool,
    pub lock: f32,
    pub act: Option<(Act, f32, f32)>,
    pub cds: HashMap<SkillId, f32>,
    pub leap: Option<Leap>,
    pub dead: bool,
    pub whirl: f32,
    pub walk_t: f32,
    pub flash: f32,
    pub squash: f32,
    pub step: f32,
    pub buffed: bool,
    pub invuln: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    None,
    Character,
    Skills,
    Tree,
    Help,
}

pub struct ChatLine {
    pub text: String,
    pub color: u32,
    pub t: f32,
}

pub struct Toast {
    pub text: String,
    pub color: u32,
    pub t: f32,
    pub big: bool,
}

pub struct Game {
    pub conn: Conn,
    pub online: bool,
    pub my_id: u32,
    pub map: Map,
    pub tree: Tree,
    pub sheet: Sheet,
    pub stats: Stats,
    pub life: f32,
    pub mana: f32,
    pub ents: HashMap<u32, Ent>,
    pub projs: HashMap<u32, Proj>,
    pub loot: Vec<LootDrop>,
    pub corpses: Vec<Corpse>,
    pub names: HashMap<u32, (String, ClassId, u32)>,
    pub me: Me,
    pub fx: Fxs,
    /// 実時間（秒）
    pub time: f64,
    /// 補間で見せる時刻
    pub render_t: f64,
    pub last_snap_t: f64,
    pub cam: (f32, f32),
    pub trauma: f32,
    pub hitstop: f32,
    pub slowmo: f32,
    pub slow_scale: f32,
    pub zoom_punch: f32,
    pub aberration: f32,
    pub screen_flash: (u32, f32),
    pub hurt_vignette: f32,
    pub chat: Vec<ChatLine>,
    pub chat_input: Option<String>,
    pub toasts: Vec<Toast>,
    pub panel: Panel,
    pub seq: u16,
    pub boss: Option<(u32, String)>,
    pub zone: (Biome, f32),
    pub move_timer: f32,
    pub aim: (f32, f32),
    pub aim_target: Option<u32>,
    pub ping_ms: f32,
    pub ping_t: f64,
    pub disconnected: Option<String>,
    pub tree_cam: (f32, f32),
    pub tree_sel: Option<u16>,
    pub inv_sel: usize,
    pub skill_sel: usize,
    pub hover: Option<u32>,
    pub hover_loot: Option<usize>,
    pub last_err: f64,
    pub first_snapshot: bool,
    pub fps: f32,
    pub show_fps: bool,
}

pub fn skill_icon(s: SkillId) -> &'static str {
    use SkillId::*;
    match s {
        Cleave => "S_Sword05",
        LeapSlam => "S_Earth03",
        GroundSlam => "S_Earth06",
        WarCry => "S_Buff04",
        Whirlwind => "S_Wind03",
        SplitArrow => "S_Bow05",
        Dash => "S_Wind01",
        ExplosiveTrap => "S_Fire03",
        RainOfArrows => "S_Bow10",
        TornadoShot => "S_Wind06",
        Fireball => "S_Fire01",
        FrostNova => "S_Ice03",
        ChainLightning => "S_Thunder02",
        Teleport => "S_Magic03",
        Meteor => "S_Fire07",
        BoneSpear => "S_Shadow03",
        RaiseSkeleton => "S_Shadow07",
        BoneSpirit => "S_Shadow11",
        CorpseExplosion => "S_Poison05",
        SummonGolem => "S_Earth01",
    }
}

pub fn base_icon(b: wrd_shared::items::Base) -> &'static str {
    use wrd_shared::items::Base::*;
    match b {
        Sword => "W_Sword010",
        Axe => "W_Axe006",
        Bow => "W_Bow05",
        Staff => "W_Staff04",
        Wand => "W_Staff02",
        Scythe => "W_Spear010",
        Plate => "A_Armour02",
        Leather => "A_Armor04",
        Robe => "A_Clothing01",
        Helmet => "C_Elm03",
        Hood => "C_Hat01",
        Ring => "Ac_Ring01",
        Amulet => "Ac_Necklace03",
    }
}

/// どの技が地面を狙うか（パッドの時、狙いの先を地面に置く）
fn ground_target(s: SkillId) -> bool {
    use SkillId::*;
    matches!(s, LeapSlam | ExplosiveTrap | RainOfArrows | TornadoShot | Teleport | Meteor | CorpseExplosion | RaiseSkeleton | Dash)
}

/// 自分の時は先に見せるので、サーバーからの同じ効果は出さない
fn predicted(k: NetFx) -> bool {
    matches!(k, NetFx::Cleave | NetFx::Whirl | NetFx::GroundSlam | NetFx::WarCry | NetFx::FrostNova | NetFx::DashTrail | NetFx::TeleportOut | NetFx::TeleportIn | NetFx::LeapLand)
}

impl Ent {
    fn new(id: u32, kind: EntKind, t: f64) -> Ent {
        Ent {
            id,
            kind,
            snaps: VecDeque::new(),
            x: 0.0,
            y: 0.0,
            face: 0.0,
            flags: 0,
            hp: 1.0,
            hp_lag: 1.0,
            level: 1,
            seen: t,
            walk_t: 0.0,
            act: None,
            flash: 0.0,
            squash: 0.0,
            recoil: (0.0, 0.0),
            dying: None,
            born: 0.0,
        }
    }

    fn sample(&mut self, rt: f64) {
        if self.snaps.is_empty() {
            return;
        }
        while self.snaps.len() > 2 && self.snaps[1].t <= rt {
            self.snaps.pop_front();
        }
        let a = self.snaps[0];
        let (x, y, face, fl, hp) = if self.snaps.len() >= 2 && rt >= a.t {
            let b = self.snaps[1];
            let k = ((rt - a.t) / (b.t - a.t).max(0.001)).clamp(0.0, 1.0) as f32;
            // 大きく跳んだ時（ワープ）は補間しない
            if (b.x - a.x).abs() + (b.y - a.y).abs() > 4.0 {
                (b.x, b.y, b.face, b.flags, b.hp)
            } else {
                let mut df = b.face - a.face;
                if df > std::f32::consts::PI {
                    df -= std::f32::consts::TAU;
                } else if df < -std::f32::consts::PI {
                    df += std::f32::consts::TAU;
                }
                (a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k, a.face + df * k, if k > 0.5 { b.flags } else { a.flags }, b.hp)
            }
        } else {
            let l = *self.snaps.back().unwrap();
            (l.x, l.y, l.face, l.flags, l.hp)
        };
        let moved = ((x - self.x).powi(2) + (y - self.y).powi(2)).sqrt();
        self.walk_t += moved;
        // 攻撃の始まり
        if fl & flags::ATTACKING != 0 && self.flags & flags::ATTACKING == 0 && self.act.is_none() {
            let cast = matches!(self.kind, EntKind::Player(ClassId::Sorceress | ClassId::Necromancer));
            self.act = Some((if cast { Act::Cast } else { Act::Attack }, 0.0, 0.4));
        }
        if let EntKind::Monster(_) = self.kind
            && fl & flags::WINDUP != 0
            && self.flags & flags::WINDUP == 0
        {
            self.act = Some((Act::Attack, 0.0, 0.6));
        }
        self.x = x;
        self.y = y;
        self.face = face;
        self.flags = fl;
        self.hp = hp;
    }
}

impl Game {
    pub fn new(conn: Conn, online: bool, my_id: u32, seed: u64, sheet: Sheet) -> Game {
        let map = Map::generate(seed);
        let tree = Tree::build();
        let stats = sheet_stats(&sheet, &tree);
        let (sx, sy) = map.spawn_point();
        let tree_cam = tree.nodes.get(tree.start_of(sheet.class) as usize).map(|n| (n.x, n.y)).unwrap_or((0.0, 0.0));
        Game {
            conn,
            online,
            my_id,
            life: sheet.life,
            mana: sheet.mana,
            stats,
            sheet,
            tree,
            ents: HashMap::new(),
            projs: HashMap::new(),
            loot: Vec::new(),
            corpses: Vec::new(),
            names: HashMap::new(),
            me: Me {
                x: sx,
                y: sy,
                face: std::f32::consts::FRAC_PI_2,
                moving: false,
                lock: 0.0,
                act: None,
                cds: HashMap::new(),
                leap: None,
                dead: false,
                whirl: 0.0,
                walk_t: 0.0,
                flash: 0.0,
                squash: 0.0,
                step: 0.0,
                buffed: false,
                invuln: false,
            },
            fx: Fxs::new(),
            time: 0.0,
            render_t: 0.0,
            last_snap_t: 0.0,
            cam: (sx * PX, sy * PX),
            map,
            trauma: 0.0,
            hitstop: 0.0,
            slowmo: 0.0,
            slow_scale: 1.0,
            zoom_punch: 0.0,
            aberration: 0.0,
            screen_flash: (0xffffff, 0.0),
            hurt_vignette: 0.0,
            chat: Vec::new(),
            chat_input: None,
            toasts: Vec::new(),
            panel: Panel::None,
            seq: 0,
            boss: None,
            zone: (Biome::Town, 0.0),
            move_timer: 0.0,
            aim: (sx, sy + 1.0),
            aim_target: None,
            ping_ms: 0.0,
            ping_t: 0.0,
            disconnected: None,
            tree_cam,
            tree_sel: None,
            inv_sel: 0,
            skill_sel: 0,
            hover: None,
            hover_loot: None,
            last_err: -10.0,
            first_snapshot: true,
            fps: 60.0,
            show_fps: false,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, color: u32, big: bool) {
        self.toasts.push(Toast { text: text.into(), color, t: 0.0, big });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn chat_line(&mut self, text: impl Into<String>, color: u32) {
        self.chat.push(ChatLine { text: text.into(), color, t: 0.0 });
        if self.chat.len() > 50 {
            self.chat.remove(0);
        }
    }

    fn err(&mut self, audio: &mut Audio, text: &str) {
        if self.time - self.last_err > 0.6 {
            self.last_err = self.time;
            self.toast(text, 0xff7060, false);
            audio.play("ui_error", 0.5);
        }
    }

    /// 生き物の今の位置（タイル）。自分なら予測した位置。
    pub fn pos_of(&self, id: u32) -> Option<(f32, f32)> {
        if id == self.my_id {
            return Some((self.me.x, self.me.y));
        }
        self.ents.get(&id).map(|e| (e.x, e.y))
    }

    /// 自分からの距離で音を小さくし、画面の左右で振り分ける。
    pub fn sound_at(&self, audio: &mut Audio, name: &str, vol: f32, x: f32, y: f32) {
        let d = ((x - self.me.x).powi(2) + (y - self.me.y).powi(2)).sqrt();
        let v = vol * (1.0 - d / 22.0).clamp(0.12, 1.0);
        let pan = ((x - self.me.x) / 10.0).clamp(-0.7, 0.7);
        audio.play_ex(name, v, 1.0, pan);
    }

    pub fn add_trauma(&mut self, t: f32) {
        self.trauma = (self.trauma + t).min(1.0);
    }

    // ───────────────────────── 受け取る ─────────────────────────

    pub fn receive(&mut self, audio: &mut Audio, input: &mut Input) {
        loop {
            let m = match self.conn.rx.try_recv() {
                Ok(Ok(m)) => m,
                Ok(Err(e)) => {
                    self.disconnected = Some(e);
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if self.disconnected.is_none() {
                        self.disconnected = Some("つながりが切れた".into());
                    }
                    break;
                }
            };
            match m {
                S2C::Snapshot { ents, .. } => self.on_snapshot(ents),
                S2C::Events(evs) => {
                    for e in evs {
                        self.on_event(e, audio, input);
                    }
                }
                S2C::Sheet(s) => self.on_sheet(*s, audio),
                S2C::Vitals { life, mana } => {
                    self.life = life;
                    self.mana = mana;
                }
                S2C::Chat { from, text, system } => {
                    if system {
                        self.chat_line(text, 0xffd870);
                    } else {
                        self.chat_line(format!("{from}: {text}"), 0xffffff);
                        audio.play("ui_move", 0.3);
                    }
                }
                S2C::Pong { t } => {
                    let now = (self.time * 1000.0) as u32;
                    self.ping_ms = now.wrapping_sub(t) as f32;
                }
                S2C::Rejected { reason } => self.disconnected = Some(reason),
                S2C::Welcome { .. } => {}
            }
        }
    }

    fn on_sheet(&mut self, s: Sheet, audio: &mut Audio) {
        let new_skills: Vec<SkillId> = s.ranks.iter().filter(|(k, r)| *r > 0 && self.sheet.rank(*k) == 0).map(|(k, _)| *k).collect();
        self.sheet = s;
        self.stats = sheet_stats(&self.sheet, &self.tree);
        for k in new_skills {
            self.toast(format!("新しい技: {}", k.def().name_ja), 0x9fe8ff, true);
            audio.play("powerup", 0.6);
        }
    }

    fn on_snapshot(&mut self, ents: Vec<wrd_shared::proto::EntState>) {
        let t = self.time;
        if self.first_snapshot {
            self.render_t = t - INTERP_DELAY;
        }
        self.last_snap_t = t;
        for e in ents {
            if e.id == self.my_id {
                let dead = e.flags & flags::DEAD != 0;
                if dead && !self.me.dead {
                    self.me.act = None;
                }
                self.me.dead = dead;
                self.me.buffed = e.flags & flags::BUFFED != 0;
                self.me.invuln = e.flags & flags::INVULN != 0;
                // 最初の 1 回か、ずれが大きい時だけサーバーに合わせる
                let d = (e.x - self.me.x).abs() + (e.y - self.me.y).abs();
                if self.first_snapshot || (d > 6.0 && self.me.leap.is_none()) {
                    self.me.x = e.x;
                    self.me.y = e.y;
                    self.cam = (e.x * PX, e.y * PX);
                }
                self.first_snapshot = false;
                continue;
            }
            let ent = self.ents.entry(e.id).or_insert_with(|| {
                let mut n = Ent::new(e.id, e.kind, t);
                n.x = e.x;
                n.y = e.y;
                n.born = 0.0;
                n
            });
            if ent.dying.is_some() {
                continue;
            }
            ent.kind = e.kind;
            ent.level = e.level;
            ent.seen = t;
            ent.snaps.push_back(Snap { t, x: e.x, y: e.y, face: u8_to_face(e.face), flags: e.flags, hp: e.hp as f32 / 255.0 });
            while ent.snaps.len() > 12 {
                ent.snaps.pop_front();
            }
        }
    }

    fn ent_pos_px(&self, id: u32) -> Option<(f32, f32)> {
        self.pos_of(id).map(|(x, y)| (x * PX, y * PX))
    }

    fn on_event(&mut self, e: Event, audio: &mut Audio, input: &mut Input) {
        match e {
            Event::Hit { target, src, amount, crit, elem, kill } => self.on_hit(target, src, amount, crit, elem, kill, audio, input),
            Event::Died { id, x, y, corpse } => {
                let boss = matches!(self.ents.get(&id).map(|e| e.kind), Some(EntKind::Monster(m)) if m.is_boss());
                if let Some(en) = self.ents.get_mut(&id) {
                    en.dying = Some(0.0);
                    en.x = x;
                    en.y = y;
                    en.flash = 1.0;
                }
                if corpse != 0 {
                    self.corpses.push(Corpse { id: corpse, x, y, t: 0.0 });
                }
                let (px, py) = (x * PX, y * PX);
                if id == self.my_id {
                    self.me.dead = true;
                    audio.play("death", 0.9);
                    audio.duck(0.3, 1.5);
                    self.slowmo = 0.8;
                    self.slow_scale = 0.3;
                    self.screen_flash = (0xff2020, 0.6);
                    input.rumble(1.0, 0.6, 500);
                } else if boss {
                    // ボス撃破: 長い止め・閃光・スローモーション
                    self.hitstop = self.hitstop.max(0.33);
                    self.slowmo = 1.2;
                    self.slow_scale = 0.3;
                    self.screen_flash = (0xffffff, 1.0);
                    self.zoom_punch = 0.12;
                    self.aberration = 1.0;
                    self.add_trauma(1.0);
                    for k in 0..3 {
                        let a = k as f32 * 2.1;
                        self.fx.explosion(px + a.cos() * 20.0, py + a.sin() * 12.0, 70.0, 0xffa040);
                    }
                    self.fx.add(FxKind::Pillar { w: 60.0 }, px, py, 2.5, 0xfff0a0);
                    audio.play("explosion_big", 1.0);
                    audio.play("thump_big", 1.0);
                    audio.duck(0.25, 2.0);
                    input.rumble(1.0, 1.0, 500);
                } else {
                    let near = self.pos_of(id).is_some();
                    let c = match self.ents.get(&id).map(|e| e.kind) {
                        Some(EntKind::Monster(MonsterId::Slime)) => 0x60e060,
                        Some(EntKind::Monster(MonsterId::Skeleton | MonsterId::SkeletonMage)) | Some(EntKind::Minion(_)) => 0xe8e0d0,
                        Some(EntKind::Monster(MonsterId::Ghost)) => 0x9fd0ff,
                        _ => 0x9a1a1a,
                    };
                    self.fx.burst(PKind::Chunk, px, py - 12.0, 12, (60.0, 200.0), (0.4, 0.9), c, 2.0, None, 500.0);
                    self.fx.burst(PKind::Glow, px, py - 12.0, 6, (20.0, 80.0), (0.2, 0.5), 0xffffff, 1.5, None, -20.0);
                    self.fx.add(FxKind::Ring { r: 20.0, thick: 3.0, squash: 0.6 }, px, py, 0.25, 0xffffff);
                    if near {
                        let s = if c == 0x60e060 { "slime_die" } else { "monster_die" };
                        self.sound_at(audio, s, 0.55, x, y);
                    }
                }
            }
            Event::CorpseGone { corpse } => self.corpses.retain(|c| c.id != corpse),
            Event::Proj { id, owner, kind, x, y, vx, vy, life, target } => {
                // サーバーで生まれてから届くまでの分だけ先へ進める
                let ahead = if self.online { (self.ping_ms / 2000.0).clamp(0.0, 0.15) } else { 0.0 };
                let stop_at = if kind == ProjKind::Trap { (life - 4.0).max(0.0) } else { f32::MAX };
                let mut p = Proj { kind, x, y, vx, vy, life, t: 0.0, target, stop_at };
                step_proj(&mut p, ahead);
                if owner != self.my_id {
                    match kind {
                        ProjKind::Arrow | ProjKind::TornadoArrow => self.sound_at(audio, "bow", 0.35, x, y),
                        ProjKind::Fireball => self.sound_at(audio, "fire_cast", 0.4, x, y),
                        ProjKind::BoneSpear | ProjKind::BoneSpirit => self.sound_at(audio, "bone_cast", 0.4, x, y),
                        ProjKind::Trap => {}
                        _ => self.sound_at(audio, "enemy_shot", 0.5, x, y),
                    }
                    // 敵の弾が出る所に小さな光
                    if matches!(kind, ProjKind::IceBolt | ProjKind::FireBolt | ProjKind::LightningBolt | ProjKind::BossOrb) {
                        self.fx.add(FxKind::Flash { r: 12.0 }, x * PX, y * PX - 14.0, 0.1, proj_color(kind));
                    }
                }
                self.projs.insert(id, p);
            }
            Event::ProjEnd { id, x, y } => {
                if let Some(p) = self.projs.remove(&id) {
                    let (px, py) = (x * PX, y * PX - 12.0);
                    let c = proj_color(p.kind);
                    match p.kind {
                        ProjKind::Arrow | ProjKind::TornadoArrow => self.fx.burst(PKind::Spark, px, py, 4, (60.0, 160.0), (0.08, 0.18), 0xffe0b0, 1.0, None, 0.0),
                        ProjKind::BoneSpear => {
                            self.fx.burst(PKind::Chunk, px, py, 6, (60.0, 160.0), (0.3, 0.6), 0xe8e0d0, 2.0, None, 400.0);
                        }
                        ProjKind::Trap | ProjKind::Fireball | ProjKind::BoneSpirit => {}
                        _ => {
                            self.fx.add(FxKind::Flash { r: 16.0 }, px, py, 0.12, c);
                            self.fx.burst(PKind::Spark, px, py, 8, (80.0, 220.0), (0.1, 0.25), c, 1.0, None, 0.0);
                        }
                    }
                }
            }
            Event::Fx { kind, owner, x, y, tx, ty, size } => {
                if owner == self.my_id && predicted(kind) {
                    return;
                }
                self.net_fx(kind, owner, x, y, tx, ty, size, audio, input);
            }
            Event::Chain { owner, pts } => {
                let pts: Vec<(f32, f32)> = pts.into_iter().map(|(x, y)| (x * PX, y * PX)).collect();
                if let Some(&(x, y)) = pts.last() {
                    self.sound_at(audio, "lightning", 0.75, x / PX, y / PX);
                }
                let seed = owner.wrapping_mul(2654435761) ^ (self.time * 1000.0) as u32;
                for &(x, y) in pts.iter().skip(1) {
                    self.fx.add(FxKind::Flash { r: 14.0 }, x, y - 14.0, 0.12, 0xfff27a);
                    self.fx.burst(PKind::Spark, x, y - 14.0, 8, (150.0, 400.0), (0.05, 0.15), 0xfff8c0, 1.0, None, 0.0);
                }
                self.fx.add(FxKind::Bolt { pts, seed }, 0.0, 0.0, 0.28, 0x8fb8ff);
                if owner == self.my_id {
                    self.aberration = self.aberration.max(0.4);
                }
            }
            Event::Telegraph { x, y, radius, delay } => {
                self.fx.add(FxKind::Telegraph { r: radius * PX }, x * PX, y * PX, delay, 0xff3030);
            }
            Event::Ground { x, y, radius, time, elem } => {
                self.fx.add(FxKind::Ground { r: radius * PX, elem }, x * PX, y * PX, time, elem.color());
            }
            Event::Loot { id, x, y, rarity, name, gold } => {
                let s = if gold > 0 {
                    "coin"
                } else {
                    match rarity {
                        Rarity::Normal => "drop_normal",
                        Rarity::Magic => "drop_magic",
                        Rarity::Rare => "drop_rare",
                        Rarity::Unique => "drop_unique",
                    }
                };
                self.sound_at(audio, s, if rarity >= Rarity::Rare { 0.9 } else { 0.5 }, x, y);
                if rarity >= Rarity::Rare && gold == 0 {
                    self.fx.add(FxKind::Ring { r: 26.0, thick: 3.0, squash: 0.5 }, x * PX, y * PX, 0.5, rarity.color());
                    input.rumble(0.0, 0.3, 80);
                }
                self.loot.push(LootDrop { id, x, y, rarity, name, gold, t: 0.0 });
            }
            Event::LootGone { id, by } => {
                if let Some(k) = self.loot.iter().position(|l| l.id == id) {
                    let l = self.loot.remove(k);
                    if by == self.my_id {
                        if l.gold > 0 {
                            audio.play("coin", 0.5);
                            self.fx.text_pop(l.x * PX, l.y * PX, &format!("+{}G", l.gold), 0xffd84a);
                        } else {
                            audio.play("pickup", 0.7);
                            self.fx.text_pop(l.x * PX, l.y * PX, &l.name, l.rarity.color());
                        }
                    }
                }
            }
            Event::LevelUp { id, level } => {
                if let Some((px, py)) = self.ent_pos_px(id) {
                    self.fx.add(FxKind::Pillar { w: 36.0 }, px, py, 1.6, 0xffe27a);
                    self.fx.add(FxKind::Ring { r: 60.0, thick: 6.0, squash: 0.55 }, px, py, 0.6, 0xffe27a);
                    self.fx.burst(PKind::Glow, px, py - 20.0, 30, (30.0, 140.0), (0.6, 1.4), 0xfff0a0, 2.0, None, -60.0);
                }
                if let Some(n) = self.names.get_mut(&id) {
                    n.2 = level;
                }
                if id == self.my_id {
                    audio.play("levelup", 1.0);
                    audio.duck(0.35, 1.2);
                    self.toast(format!("レベル {level}！"), 0xffe27a, true);
                    self.screen_flash = (0xfff0c0, 0.35);
                    input.rumble(0.3, 0.6, 250);
                } else if let Some((x, y)) = self.pos_of(id) {
                    self.sound_at(audio, "levelup", 0.5, x, y);
                }
            }
            Event::PlayerInfo { id, name, class, level } => {
                self.names.insert(id, (name, class, level));
            }
            Event::PlayerLeft { id } => {
                self.names.remove(&id);
                self.ents.remove(&id);
            }
            Event::CastFailed { seq: _, reason } => {
                self.err(audio, &reason);
            }
            Event::Teleported { id, x, y } => {
                if id == self.my_id {
                    self.me.x = x;
                    self.me.y = y;
                    self.me.leap = None;
                }
            }
            Event::BossSpawned { id, name } => {
                self.boss = Some((id, name.clone()));
                audio.play("boss_roar", 1.0);
                self.add_trauma(0.6);
                self.toast(format!("{name} が現れた！"), 0xff5050, true);
                input.rumble(0.8, 0.2, 400);
            }
            Event::BossKilled { id, name, by } => {
                if self.boss.as_ref().is_some_and(|b| b.0 == id) {
                    self.boss = None;
                }
                self.toast(format!("{by} が {name} を倒した！"), 0xffe27a, true);
            }
            Event::Respawned { id, x, y } => {
                if id == self.my_id {
                    self.me.x = x;
                    self.me.y = y;
                    self.me.dead = false;
                    self.me.leap = None;
                    self.cam = (x * PX, y * PX);
                    self.fx.add(FxKind::Pillar { w: 30.0 }, x * PX, y * PX, 1.0, 0x9fe8ff);
                    audio.play("teleport", 0.7);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_hit(&mut self, target: u32, src: u32, amount: u32, crit: bool, elem: Elem, kill: bool, audio: &mut Audio, input: &mut Input) {
        let Some((tx, ty)) = self.pos_of(target) else { return };
        let (sx, sy) = self.pos_of(src).unwrap_or((tx, ty - 0.01));
        let dir = (ty - sy).atan2(tx - sx);
        let (px, py) = (tx * PX, ty * PX);
        let mine = src == self.my_id;
        let my_minion = !mine && matches!(self.ents.get(&src).map(|e| e.kind), Some(EntKind::Minion(_)));
        let on_me = target == self.my_id;
        let boss_target = matches!(self.ents.get(&target).map(|e| e.kind), Some(EntKind::Monster(m)) if m.is_boss());
        let heavy = if amount > 80 { 1.5 } else { 1.0 };
        self.fx.hit_spark(px, py, dir, elem, crit, heavy);
        let num_color = if on_me {
            0xff4a4a
        } else if crit {
            0xffe23a
        } else if mine {
            mix(elem.color(), 0xffffff, 0.6)
        } else {
            0xb8b8b8
        };
        self.fx.number(px, py, amount, num_color, crit);
        // 当たった相手: 白く光り、つぶれ、少し後ろへ
        if let Some(e) = self.ents.get_mut(&target) {
            e.flash = 1.0;
            e.squash = 1.0;
            e.recoil = (dir.cos() * 3.0, dir.sin() * 3.0);
        }
        if on_me {
            self.me.flash = 1.0;
            self.me.squash = 1.0;
            // 痛い時: 揺れ・赤・振動・短い止め
            let frac = amount as f32 / self.stats.max_life().max(1.0);
            self.add_trauma(0.25 + frac * 1.5);
            self.hurt_vignette = (self.hurt_vignette + 0.2 + frac * 1.5).min(0.8);
            self.hitstop = self.hitstop.max(0.04 + frac * 0.2);
            audio.play("player_hurt", 0.8);
            audio.play("thump", 0.6);
            input.rumble(0.4 + frac * 2.0, 0.3, 180);
            return;
        }
        if mine {
            // 自分の当たり: 重ねた音（パシッ＋胴＋ドン）、ヒットストップ、揺れ、振動
            let pitch = if crit { 0.92 } else { 1.0 };
            let body = match elem {
                Elem::Phys => {
                    if matches!(self.sheet.class, ClassId::Warrior) {
                        "hit_metal"
                    } else {
                        "hit"
                    }
                }
                Elem::Bone => "bone",
                Elem::Fire => "hit",
                Elem::Cold => "ice",
                Elem::Lightning => "hit",
            };
            audio.play_ex("snap", 0.5, 1.0, 0.0);
            audio.play_ex(body, 0.75, pitch, 0.0);
            audio.play_ex("thump", if crit { 0.9 } else { 0.55 }, pitch, 0.0);
            if crit {
                audio.play("crit", 0.85);
                self.hitstop = self.hitstop.max(0.1);
                self.add_trauma(0.3);
                self.zoom_punch = self.zoom_punch.max(0.03);
                self.aberration = self.aberration.max(0.5);
                input.rumble(0.45, 0.6, 120);
            } else {
                self.hitstop = self.hitstop.max(0.05 * heavy);
                self.add_trauma(0.08 * heavy);
                input.rumble(0.0, 0.35, 60);
            }
            if boss_target {
                self.add_trauma(0.05);
            }
            if kill {
                audio.play_ex("thump", 0.6, 0.8, 0.0);
                if crit {
                    // クリティカルで倒した: 少しの間スローに（Dead Cells）
                    self.slowmo = 0.25;
                    self.slow_scale = 0.35;
                }
            }
        } else if my_minion {
            self.sound_at(audio, "hit_punch", 0.35, tx, ty);
        } else {
            self.sound_at(audio, "hit", 0.3, tx, ty);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn net_fx(&mut self, kind: NetFx, owner: u32, x: f32, y: f32, tx: f32, ty: f32, size: f32, audio: &mut Audio, input: &mut Input) {
        let (px, py) = (x * PX, y * PX);
        let (qx, qy) = (tx * PX, ty * PX);
        let r = size * PX;
        let ang = (qy - py).atan2(qx - px);
        let mine = owner == self.my_id;
        let near = ((x - self.me.x).powi(2) + (y - self.me.y).powi(2)).sqrt() < 12.0;
        match kind {
            NetFx::Cleave => {
                self.fx.add(FxKind::Slash { ang, r: r * 0.8, width: 10.0 }, px, py - 14.0, 0.18, 0xffe8c0);
                self.sound_at(audio, "swing_heavy", 0.5, x, y);
            }
            NetFx::Whirl => {
                self.fx.add(FxKind::Slash { ang: self.time as f32 * 9.0, r: r * 0.7, width: 8.0 }, px, py - 14.0, 0.2, 0xffe8c0);
                self.sound_at(audio, "swing", 0.35, x, y);
            }
            NetFx::LeapLand => {
                self.slam_fx(px, py, r);
                self.sound_at(audio, "slam", 0.8, x, y);
                if near {
                    self.add_trauma(0.3);
                }
            }
            NetFx::GroundSlam => {
                self.ground_slam_fx(px, py, ang, r);
                self.sound_at(audio, "slam", 0.8, x, y);
            }
            NetFx::WarCry => {
                self.warcry_fx(px, py, r);
                self.sound_at(audio, "warcry", 0.7, x, y);
            }
            NetFx::FrostNova => {
                self.fx.nova(px, py, r, 0x7fd8ff, 24);
                self.sound_at(audio, "ice", 0.7, x, y);
            }
            NetFx::TeleportOut => {
                self.fx.add(FxKind::Flash { r: 20.0 }, px, py - 16.0, 0.15, 0x9fb8ff);
                self.fx.burst(PKind::Spark, px, py - 16.0, 14, (60.0, 200.0), (0.15, 0.3), 0x9fb8ff, 1.0, None, 0.0);
                self.sound_at(audio, "teleport", 0.5, x, y);
            }
            NetFx::TeleportIn => {
                self.fx.nova(px, py, r, 0xfff27a, 12);
                self.fx.add(FxKind::Flash { r: 30.0 }, px, py - 16.0, 0.15, 0xffffff);
            }
            NetFx::MeteorFall => {
                self.fx.add(FxKind::Meteor { r }, px, py, 0.75, 0xff6a10);
                self.sound_at(audio, "fire_loop", 0.5, x, y);
            }
            NetFx::MeteorImpact => {
                self.fx.explosion(px, py, r, 0xff7a20);
                self.fx.add(FxKind::Ring { r: r * 1.6, thick: 8.0, squash: 0.6 }, px, py, 0.45, 0xffd080);
                for k in 0..6 {
                    self.fx.add(FxKind::Fissure { ang: k as f32 * 1.05 + 0.3, len: r * 1.1 }, px, py, 1.2, 0);
                }
                self.sound_at(audio, "explosion_big", 1.0, x, y);
                if near {
                    audio.play("thump_big", if mine { 1.0 } else { 0.5 });
                    self.add_trauma(if mine { 0.7 } else { 0.4 });
                    self.zoom_punch = self.zoom_punch.max(if mine { 0.06 } else { 0.03 });
                    self.screen_flash = (0xffd080, if mine { 0.5 } else { 0.25 });
                    self.aberration = self.aberration.max(0.8);
                    if mine {
                        self.hitstop = self.hitstop.max(0.08);
                        input.rumble(1.0, 0.5, 300);
                    }
                }
            }
            NetFx::Explosion | NetFx::SmallExplosion => {
                let small = kind == NetFx::SmallExplosion;
                self.fx.explosion(px, py, r.max(20.0), 0xff8a2a);
                self.sound_at(audio, if small { "explosion_small" } else { "explosion" }, if small { 0.5 } else { 0.8 }, x, y);
                if near {
                    self.add_trauma(if small { 0.1 } else { 0.25 });
                    if mine {
                        audio.play("thump", 0.6);
                        input.rumble(0.5, 0.2, 120);
                    }
                }
            }
            NetFx::CorpseBoom => {
                self.fx.explosion(px, py, r, 0xff4a2a);
                self.fx.burst(PKind::Chunk, px, py - 8.0, 18, (100.0, 300.0), (0.4, 0.9), 0x8a1010, 2.0, None, 500.0);
                self.fx.burst(PKind::Chunk, px, py - 8.0, 10, (100.0, 260.0), (0.4, 0.9), 0xe8e0d0, 2.0, None, 500.0);
                self.sound_at(audio, "explosion", 0.8, x, y);
                self.sound_at(audio, "bone", 0.6, x, y);
                if near {
                    self.add_trauma(0.25);
                    if mine {
                        audio.play("thump", 0.7);
                        input.rumble(0.6, 0.3, 140);
                    }
                }
            }
            NetFx::RaiseDead => {
                self.fx.add(FxKind::Circle { r: 24.0 }, px, py, 0.8, 0x9cff7a);
                self.fx.burst(PKind::Glow, px, py, 18, (10.0, 50.0), (0.5, 1.0), 0x9cff7a, 1.5, None, -120.0);
                self.fx.burst(PKind::Chunk, px, py, 8, (40.0, 120.0), (0.3, 0.6), 0x3a2a20, 2.0, None, 400.0);
                self.sound_at(audio, "summon", 0.6, x, y);
            }
            NetFx::DashTrail => {
                self.dash_fx(px, py, qx, qy);
                self.sound_at(audio, "dash", 0.5, x, y);
            }
            NetFx::ArrowRain => {
                self.arrow_rain_fx(qx, qy, r);
                self.sound_at(audio, "arrow", 0.6, tx, ty);
            }
            NetFx::LevelUp => {}
            NetFx::Heal => {
                self.fx.burst(PKind::Glow, px, py - 16.0, 10, (10.0, 40.0), (0.4, 0.8), 0x6cff8a, 1.5, None, -80.0);
            }
            NetFx::MonsterSlash => {
                self.fx.add(FxKind::Slash { ang, r: 22.0, width: 6.0 }, px, py - 12.0, 0.15, 0xff8080);
                self.sound_at(audio, "monster_attack", 0.5, x, y);
            }
            NetFx::BossSlam => {
                self.slam_fx(px, py, r);
                self.fx.add(FxKind::Ring { r: r * 1.3, thick: 8.0, squash: 0.6 }, px, py, 0.5, 0xff5050);
                self.sound_at(audio, "slam", 1.0, x, y);
                audio.play("thump_big", 0.7);
                if near {
                    self.add_trauma(0.6);
                    input.rumble(0.9, 0.2, 250);
                }
            }
            NetFx::BossNova => {
                self.fx.nova(px, py, r, 0xc060ff, 32);
                self.fx.add(FxKind::Flash { r: 40.0 }, px, py - 20.0, 0.2, 0xd080ff);
                self.sound_at(audio, "spell", 0.9, x, y);
                if near {
                    self.add_trauma(0.4);
                }
            }
            NetFx::Spawn => {
                self.fx.add(FxKind::Portal { r: 26.0 }, px, py, 0.8, 0xff6040);
                self.fx.add(FxKind::Circle { r: 30.0 }, px, py, 0.8, 0xff6040);
                self.sound_at(audio, "summon", 0.6, x, y);
            }
            NetFx::Portal => {
                self.fx.add(FxKind::Portal { r: 30.0 }, px, py, 1.0, 0x9fb8ff);
            }
            NetFx::BoneBurst => {
                self.fx.add(FxKind::Flash { r: r * 0.8 }, px, py - 10.0, 0.12, 0xd8c8ff);
                self.fx.nova(px, py, r, 0xb48cff, 14);
                self.fx.burst(PKind::Chunk, px, py - 10.0, 12, (80.0, 240.0), (0.3, 0.7), 0xe8e0d0, 2.0, None, 450.0);
                self.sound_at(audio, "bone", 0.7, x, y);
                if mine {
                    audio.play("thump", 0.5);
                }
            }
        }
    }

    // ───────── 技の見た目（自分のは先に出す、他人のはサーバーから） ─────────

    fn slam_fx(&mut self, px: f32, py: f32, r: f32) {
        self.fx.add(FxKind::Flash { r: r * 0.6 }, px, py - 6.0, 0.08, 0xffffff);
        self.fx.add(FxKind::Ring { r, thick: 7.0, squash: 0.6 }, px, py, 0.35, 0xffe0b0);
        self.fx.add(FxKind::Ring { r: r * 0.6, thick: 3.0, squash: 0.6 }, px, py, 0.25, 0xffffff);
        self.fx.add(FxKind::Scorch { r: r * 0.5 }, px, py, 4.0, 0);
        for k in 0..5 {
            self.fx.add(FxKind::Fissure { ang: k as f32 * 1.26 + 0.4, len: r * 0.9 }, px, py, 1.0, 0);
        }
        self.fx.burst(PKind::Chunk, px, py - 4.0, 18, (80.0, 260.0), (0.4, 0.9), 0x6a5040, 2.0, None, 600.0);
        self.fx.burst(PKind::Spark, px, py - 4.0, 16, (150.0, 380.0), (0.1, 0.25), 0xffe0b0, 1.0, None, 0.0);
        for _ in 0..8 {
            let a = self.fx.rng.range(0.0, std::f32::consts::TAU);
            let vx = a.cos() * 60.0;
            let vy = a.sin() * 30.0;
            self.fx.particle(PKind::Smoke, px + a.cos() * r * 0.5, py + a.sin() * r * 0.3, 4.0, vx, vy, 10.0, 0.8, 0x8a7a6a, 9.0, 2.0, -5.0);
        }
    }

    fn ground_slam_fx(&mut self, px: f32, py: f32, ang: f32, r: f32) {
        self.fx.add(FxKind::Flash { r: 30.0 }, px, py - 6.0, 0.08, 0xffffff);
        for k in -2i32..=2 {
            self.fx.add(FxKind::Fissure { ang: ang + k as f32 * 0.22, len: r * (1.0 - k.abs() as f32 * 0.12) }, px, py, 1.2, 0);
        }
        // 前へ走る衝撃波（粒を少しずつ遅らせて出す）
        for i in 1..10 {
            let d = r * i as f32 / 10.0;
            let (x, y) = (px + ang.cos() * d, py + ang.sin() * d * 0.8);
            let spread = 6.0 + i as f32 * 2.0;
            for _ in 0..3 {
                let ox = self.fx.rng.range(-spread, spread);
                let oy = self.fx.rng.range(-spread, spread) * 0.6;
                let vz = 80.0 + i as f32 * 20.0;
                self.fx.particle(PKind::Chunk, x + ox, y + oy, 0.0, 0.0, 0.0, vz, 0.6, 0x6a5040, 3.0, 0.0, 600.0);
            }
            self.fx.particle(PKind::Smoke, x, y, 2.0, ang.cos() * 30.0, ang.sin() * 20.0, 6.0, 0.7, 0x7a6a5a, 10.0, 2.0, -6.0);
        }
        self.fx.add(FxKind::Ring { r: r * 0.5, thick: 5.0, squash: 0.6 }, px, py, 0.3, 0xffe0b0);
    }

    fn warcry_fx(&mut self, px: f32, py: f32, r: f32) {
        for k in 0..3 {
            self.fx.add(FxKind::Ring { r: r * (0.6 + 0.25 * k as f32), thick: 5.0, squash: 0.6 }, px, py, 0.35 + 0.1 * k as f32, 0xff5a3c);
        }
        self.fx.add(FxKind::Flash { r: 36.0 }, px, py - 20.0, 0.12, 0xff8060);
        self.fx.burst(PKind::Glow, px, py - 20.0, 20, (80.0, 220.0), (0.3, 0.6), 0xff5a3c, 2.0, None, 0.0);
    }

    fn dash_fx(&mut self, ax: f32, ay: f32, bx: f32, by: f32) {
        for i in 0..10 {
            let t = i as f32 / 10.0;
            let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
            self.fx.particle(PKind::Glow, x, y, 14.0, 0.0, 0.0, 0.0, 0.2 + t * 0.2, 0x6ce06c, 3.0, 0.0, 0.0);
            self.fx.particle(PKind::Smoke, x, y, 2.0, 0.0, 0.0, 5.0, 0.4, 0x9a8a7a, 6.0, 0.0, -5.0);
        }
        self.fx.burst(PKind::Spark, bx, by - 14.0, 8, (80.0, 200.0), (0.1, 0.2), 0xd0ffd0, 1.0, None, 0.0);
    }

    fn arrow_rain_fx(&mut self, qx: f32, qy: f32, r: f32) {
        for _ in 0..46 {
            let a = self.fx.rng.range(0.0, std::f32::consts::TAU);
            let d = self.fx.rng.range(0.0, r).sqrt() * r.sqrt();
            let z = self.fx.rng.range(160.0, 900.0);
            let life = z / 700.0;
            self.fx.particle(PKind::Spark, qx + a.cos() * d - z * 0.1, qy + a.sin() * d * 0.6, z, 70.0, 0.0, -700.0, life, 0xfff0d0, 1.0, 0.0, 0.0);
        }
        self.fx.add(FxKind::Circle { r }, qx, qy, 1.3, 0x6ce06c);
    }

    // ───────────────────────── 進める ─────────────────────────

    /// 1 フレーム進める。`dt` は実時間。
    pub fn update(&mut self, dt: f32, input: &mut Input, audio: &mut Audio) {
        self.time += dt as f64;
        if self.time - self.ping_t > 2.0 && self.online {
            self.ping_t = self.time;
            self.conn.send(C2S::Ping { t: (self.time * 1000.0) as u32 });
        }
        self.receive(audio, input);

        // スロー・ヒットストップ
        if self.slowmo > 0.0 {
            self.slowmo -= dt;
        } else {
            self.slow_scale += (1.0 - self.slow_scale) * (dt * 8.0).min(1.0);
        }
        let sdt = dt * self.slow_scale;
        let stopped = self.hitstop > 0.0;
        if stopped {
            self.hitstop -= dt;
        }
        let wdt = if stopped { 0.0 } else { sdt };

        // 補間の時刻を、届いた絵の 0.1 秒後ろに保つ
        let target = self.last_snap_t - INTERP_DELAY;
        self.render_t += wdt as f64;
        if !stopped {
            let gap = target - self.render_t;
            if gap.abs() > 0.5 {
                self.render_t = target;
            } else {
                self.render_t += gap * (dt as f64 * 4.0).min(1.0);
            }
        }
        let rt = self.render_t;
        let now = self.time;
        let mut gone = Vec::new();
        for e in self.ents.values_mut() {
            if let Some(d) = e.dying.as_mut() {
                *d += sdt;
                if *d > 1.2 {
                    gone.push(e.id);
                }
            } else {
                e.sample(rt);
                if now - e.seen > 1.0 {
                    gone.push(e.id);
                }
            }
            e.born += sdt;
            e.flash = (e.flash - dt * 14.0).max(0.0);
            e.squash = (e.squash - dt * 6.0).max(0.0);
            e.recoil.0 *= (1.0 - dt * 14.0).max(0.0);
            e.recoil.1 *= (1.0 - dt * 14.0).max(0.0);
            e.hp_lag = if e.hp_lag > e.hp { (e.hp_lag - dt * 0.6).max(e.hp) } else { e.hp };
            if let Some((_, t, d)) = e.act.as_mut() {
                *t += wdt;
                if *t > *d {
                    e.act = None;
                }
            }
        }
        for id in gone {
            self.ents.remove(&id);
        }

        // 飛び道具
        let ids: Vec<u32> = self.projs.keys().copied().collect();
        for id in ids {
            let target = self.projs[&id].target;
            let tpos = if target != 0 { self.ents.get(&target).map(|e| (e.x, e.y)) } else { None };
            let p = self.projs.get_mut(&id).unwrap();
            if p.kind == ProjKind::BoneSpirit
                && let Some((tx, ty)) = tpos
            {
                let (dx, dy) = (tx - p.x, ty - p.y);
                let d = (dx * dx + dy * dy).sqrt().max(0.01);
                let sp = (p.vx * p.vx + p.vy * p.vy).sqrt().max(1.0);
                p.vx += (dx / d * sp - p.vx) * (6.0 * wdt).min(1.0);
                p.vy += (dy / d * sp - p.vy) * (6.0 * wdt).min(1.0);
            }
            step_proj(p, wdt);
            if p.life < -0.3 {
                self.projs.remove(&id);
            }
        }
        // 尾を引く粒
        let mut trails = Vec::new();
        for p in self.projs.values() {
            trails.push((p.kind, p.x * PX, p.y * PX, p.vx, p.vy));
        }
        for (k, x, y, vx, vy) in trails {
            let c = proj_color(k);
            match k {
                ProjKind::Fireball | ProjKind::FireBolt => {
                    if self.fx.rng.chance(0.8) {
                        let v = self.fx.rng.range(-20.0, 20.0);
                        self.fx.particle(PKind::Glow, x, y, 14.0, -vx * 3.0 + v, -vy * 3.0 + v, 10.0, 0.3, c, 2.0, 2.0, -40.0);
                    }
                    if self.fx.rng.chance(0.3) {
                        self.fx.particle(PKind::Smoke, x, y, 14.0, 0.0, 0.0, 20.0, 0.5, 0x302020, 4.0, 1.0, -20.0);
                    }
                }
                ProjKind::BoneSpirit | ProjKind::BossOrb | ProjKind::IceBolt | ProjKind::LightningBolt => {
                    if self.fx.rng.chance(0.7) {
                        let v = self.fx.rng.range(-30.0, 30.0);
                        self.fx.particle(PKind::Glow, x, y, 14.0, v, v, 0.0, 0.35, c, 1.5, 3.0, 0.0);
                    }
                }
                ProjKind::BoneSpear => {
                    if self.fx.rng.chance(0.5) {
                        self.fx.particle(PKind::Dot, x, y, 14.0, -vx * 2.0, -vy * 2.0, 0.0, 0.25, 0xd8c8ff, 1.0, 2.0, 0.0);
                    }
                }
                _ => {}
            }
        }

        for l in &mut self.loot {
            l.t += sdt;
        }
        for c in &mut self.corpses {
            c.t += sdt;
        }
        self.fx.update(sdt);
        self.fx.lights.clear();

        // 揺れなどを戻す
        self.trauma = (self.trauma - dt * 2.2).max(0.0);
        self.zoom_punch = (self.zoom_punch - dt * 0.5).max(0.0) * (1.0 - dt * 8.0).max(0.0);
        self.aberration = (self.aberration - dt * 4.0).max(0.0);
        self.screen_flash.1 = (self.screen_flash.1 - dt * 3.0).max(0.0);
        self.hurt_vignette = (self.hurt_vignette - dt * 1.2).max(0.0);
        self.me.flash = (self.me.flash - dt * 14.0).max(0.0);
        self.me.squash = (self.me.squash - dt * 6.0).max(0.0);
        for t in &mut self.toasts {
            t.t += dt;
        }
        self.toasts.retain(|t| t.t < if t.big { 3.5 } else { 2.2 });
        for c in &mut self.chat {
            c.t += dt;
        }

        self.update_me(dt, wdt, input, audio);

        // 地方の名前と曲
        let b = Map::biome_at(self.me.x, self.me.y);
        if b != self.zone.0 {
            self.zone = (b, 0.0);
            self.toast(format!("{}  (Lv {})", b.name_ja(), Map::zone_level(self.me.x, self.me.y)), 0xe8e0c0, true);
        }
        self.zone.1 += dt;
        let music = if self.boss.as_ref().is_some_and(|(id, _)| self.ents.contains_key(id)) {
            "boss"
        } else {
            match b {
                Biome::Town => "town",
                Biome::Graveyard | Biome::Cave => "dungeon",
                _ => "field",
            }
        };
        let dir = audio_dir(audio);
        audio.music(&dir, music);

        // カメラ: 自分を追い、狙う方へ少し先を見る
        let (ax, ay) = ((self.aim.0 - self.me.x).clamp(-6.0, 6.0), (self.aim.1 - self.me.y).clamp(-4.0, 4.0));
        let look = if self.panel == Panel::None { 0.18 } else { 0.0 };
        let (cx, cy) = ((self.me.x + ax * look) * PX, (self.me.y + ay * look) * PX - 8.0);
        let k = (dt * 10.0).min(1.0);
        self.cam.0 += (cx - self.cam.0) * k;
        self.cam.1 += (cy - self.cam.1) * k;
    }

    fn update_me(&mut self, dt: f32, wdt: f32, input: &mut Input, audio: &mut Audio) {
        for v in self.me.cds.values_mut() {
            *v -= wdt;
        }
        self.me.lock = (self.me.lock - wdt).max(0.0);
        self.me.whirl = (self.me.whirl - wdt).max(0.0);
        if let Some((_, t, d)) = self.me.act.as_mut() {
            *t += wdt;
            if *t > *d {
                self.me.act = None;
            }
        }
        // 予測のマナ回復（サーバーの値が来たら上書きされる）
        let regen = if Map::is_safe(self.me.x, self.me.y) { 6.0 } else { 1.0 };
        self.mana = (self.mana + self.stats.get(wrd_shared::stats::Stat::ManaRegen) * regen * wdt).min(self.stats.max_mana());

        // 跳躍
        if let Some(l) = self.me.leap.as_mut() {
            l.t += wdt;
            let k = (l.t / l.dur).min(1.0);
            self.me.x = l.sx + (l.tx - l.sx) * k;
            self.me.y = l.sy + (l.ty - l.sy) * k;
            if k >= 1.0 {
                let (x, y, slam) = (l.tx, l.ty, l.slam);
                self.me.leap = None;
                if slam {
                    let r = 2.4 * self.stats.area() * PX;
                    self.slam_fx(x * PX, y * PX, r);
                    audio.play("slam", 1.0);
                    audio.play("thump_big", 0.9);
                    self.add_trauma(0.5);
                    self.zoom_punch = 0.05;
                    self.hitstop = self.hitstop.max(0.06);
                    input.rumble(0.9, 0.3, 200);
                }
            }
        }

        // 狙う所
        let (mx, my) = input.mouse;
        let pad = input.device == Device::Pad;
        let mut aim_dir: Option<(f32, f32)> = None;
        if pad {
            let s = input.pad_state;
            if s.rx * s.rx + s.ry * s.ry > 0.04 {
                aim_dir = Some((s.rx, s.ry));
            } else if s.lx * s.lx + s.ly * s.ly > 0.04 {
                aim_dir = Some((s.lx, s.ly));
            }
            let (dx, dy) = aim_dir.unwrap_or((self.me.face.cos(), self.me.face.sin()));
            let l = (dx * dx + dy * dy).sqrt().max(0.001);
            let dist = 4.0;
            self.aim = (self.me.x + dx / l * dist, self.me.y + dy / l * dist);
            // エイムアシスト: 向きから 30° 以内で一番近い敵
            self.aim_target = self.assist(dx / l, dy / l, 12.0, 30f32.to_radians());
        } else {
            let (wx, wy) = self.screen_to_world(mx, my);
            self.aim = (wx, wy);
            self.aim_target = None;
        }
        // マウスの下の敵・落とし物
        self.hover = None;
        self.hover_loot = None;
        if !pad {
            let (wx, wy) = self.aim;
            let mut best = 1.0f32;
            for e in self.ents.values() {
                if e.dying.is_some() || !matches!(e.kind, EntKind::Monster(_)) {
                    continue;
                }
                let d = (e.x - wx).powi(2) + (e.y - 0.5 - wy).powi(2);
                if d < best {
                    best = d;
                    self.hover = Some(e.id);
                }
            }
        } else {
            self.hover = self.aim_target;
        }

        let typing = self.chat_input.is_some();
        let menu = self.panel != Panel::None;
        if self.me.dead {
            self.me.moving = false;
            let want = (!typing && (input.key_pressed(Key::Enter) || input.key_pressed(Key::Space))) || input.pad_pressed(Button::South) || input.pad_pressed(Button::Start);
            if want {
                self.conn.send(C2S::Respawn);
            }
            self.send_move(dt);
            return;
        }

        // 歩く
        let (mut vx, mut vy) = (0.0f32, 0.0f32);
        if !typing && !(menu && self.panel == Panel::Tree) {
            if input.key(Key::W) || input.key(Key::Up) {
                vy -= 1.0;
            }
            if input.key(Key::S) || input.key(Key::Down) {
                vy += 1.0;
            }
            if input.key(Key::A) || input.key(Key::Left) {
                vx -= 1.0;
            }
            if input.key(Key::D) || input.key(Key::Right) {
                vx += 1.0;
            }
        }
        let l = (vx * vx + vy * vy).sqrt();
        if l > 0.0 {
            vx /= l;
            vy /= l;
        }
        if !menu || self.panel == Panel::Character || self.panel == Panel::Skills {
            let s = input.pad_state;
            if s.lx.abs() + s.ly.abs() > 0.0 {
                vx = s.lx;
                vy = s.ly;
            }
        }
        let whirling = self.me.whirl > 0.0;
        let can_move = (self.me.lock <= 0.0 || whirling) && self.me.leap.is_none();
        let speed = self.stats.move_speed() * if whirling { 0.6 } else { 1.0 } * if self.me.buffed { 1.0 } else { 1.0 };
        self.me.moving = false;
        if can_move && (vx != 0.0 || vy != 0.0) {
            let (nx, ny) = self.map.slide(self.me.x, self.me.y, vx * speed * wdt, vy * speed * wdt, PLAYER_R);
            let moved = ((nx - self.me.x).powi(2) + (ny - self.me.y).powi(2)).sqrt();
            self.me.x = nx;
            self.me.y = ny;
            self.me.walk_t += moved;
            self.me.moving = moved > 0.0001;
            if self.me.lock <= 0.0 && !whirling {
                self.me.face = vy.atan2(vx);
            }
            self.me.step += moved;
            if self.me.step > 1.1 {
                self.me.step = 0.0;
                audio.play_ex("step", 0.18, 1.0, 0.0);
            }
        }
        if !pad && !self.me.moving && self.me.lock <= 0.0 && !menu {
            // 止まっている時は狙う方を向く
            let (dx, dy) = (self.aim.0 - self.me.x, self.aim.1 - self.me.y);
            if dx * dx + dy * dy > 0.04 {
                self.me.face = dy.atan2(dx);
            }
        }

        // 技
        if !typing {
            let over_ui = crate::hud::mouse_over_hud(self, input.mouse);
            let mut want: [bool; 4] = [false; 4];
            if !menu {
                if !over_ui {
                    want[0] |= input.mouse_down[0];
                    want[1] |= input.mouse_down[1];
                }
                want[2] |= input.key(Key::Q) || input.key(Key::Num1);
                want[3] |= input.key(Key::E) || input.key(Key::Num2);
                want[0] |= input.pad(Button::West) || input.pad_state.rt > 0.5;
                want[1] |= input.pad(Button::North) || input.pad(Button::RightTrigger);
                want[2] |= input.pad(Button::East);
                want[3] |= input.pad_state.lt > 0.5 || input.pad(Button::LeftTrigger);
            }
            if !menu {
                // 1 と 2 は Q と E と同じ、3 と 4 は 左クリックと右クリック
                want[0] |= input.key(Key::Num3);
                want[1] |= input.key(Key::Num4);
            }
            for (slot, w) in want.iter().enumerate() {
                if *w {
                    self.try_cast(slot, input, audio);
                    break;
                }
            }
            // 拾う
            let pick = input.key_pressed(Key::F) || input.pad_pressed(Button::South) || (input.mouse_pressed[0] && self.hover_loot_at(input.mouse).is_some());
            if pick {
                self.pickup_nearest(input.mouse, pad);
            }
        }
        self.send_move(dt);
    }

    fn send_move(&mut self, dt: f32) {
        self.move_timer -= dt;
        if self.move_timer <= 0.0 {
            self.move_timer = TICK_DT;
            self.conn.send(C2S::Move { x: self.me.x, y: self.me.y, face: self.me.face, moving: self.me.moving });
        }
    }

    /// エイムアシスト: 向き (dx, dy) から角 `cone` 以内、距離 `range` 以内で一番よい敵。
    fn assist(&self, dx: f32, dy: f32, range: f32, cone: f32) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for e in self.ents.values() {
            if e.dying.is_some() || !matches!(e.kind, EntKind::Monster(_)) {
                continue;
            }
            let (ex, ey) = (e.x - self.me.x, e.y - self.me.y);
            let d = (ex * ex + ey * ey).sqrt();
            if d > range || d < 0.01 {
                continue;
            }
            let cos = (ex * dx + ey * dy) / d;
            let ang = cos.clamp(-1.0, 1.0).acos();
            if ang > cone {
                continue;
            }
            // 近くて向きに合うものほどよい
            let score = d * (1.0 + ang * 2.0);
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, e.id));
            }
        }
        best.map(|b| b.1)
    }

    pub fn screen_to_world(&self, sx: f32, sy: f32) -> (f32, f32) {
        let (ox, oy) = self.view_origin();
        ((sx + ox) / PX, (sy + oy) / PX)
    }

    /// 画面の左上の世界の位置（ピクセル、揺れを含まない）
    pub fn view_origin(&self) -> (f32, f32) {
        (self.cam.0 - W as f32 / 2.0, self.cam.1 - H as f32 / 2.0)
    }

    fn hover_loot_at(&self, m: (f32, f32)) -> Option<usize> {
        let (ox, oy) = self.view_origin();
        self.loot.iter().position(|l| {
            let (x, y) = (l.x * PX - ox, l.y * PX - oy);
            (m.0 - x).abs() < 40.0 && (m.1 - (y - 18.0)).abs() < 10.0 && l.gold == 0
        })
    }

    fn pickup_nearest(&mut self, m: (f32, f32), pad: bool) {
        let pick = if !pad {
            self.hover_loot_at(m).or_else(|| self.nearest_loot(2.5))
        } else {
            self.nearest_loot(2.5)
        };
        if let Some(k) = pick {
            let l = &self.loot[k];
            let d = ((l.x - self.me.x).powi(2) + (l.y - self.me.y).powi(2)).sqrt();
            if d <= 2.5 {
                self.conn.send(C2S::Pickup { loot: l.id });
            } else {
                self.toast("もっと近づいて拾う", 0xc0c0c0, false);
            }
        }
    }

    pub fn nearest_loot(&self, r: f32) -> Option<usize> {
        let mut best = None;
        let mut bd = r * r;
        for (i, l) in self.loot.iter().enumerate() {
            let d = (l.x - self.me.x).powi(2) + (l.y - self.me.y).powi(2);
            if d <= bd {
                bd = d;
                best = Some(i);
            }
        }
        best
    }

    fn try_cast(&mut self, slot: usize, input: &mut Input, audio: &mut Audio) {
        let Some(skill) = self.sheet.slots[slot] else { return };
        let def = skill.def();
        if self.me.leap.is_some() {
            return;
        }
        if skill == SkillId::Whirlwind {
            if self.me.whirl > 0.05 || self.me.lock > 0.0 {
                return;
            }
        } else if self.me.lock > 0.0 {
            return;
        }
        if self.me.cds.get(&skill).copied().unwrap_or(0.0) > 0.0 {
            return;
        }
        let in_town = Map::is_safe(self.me.x, self.me.y);
        if in_town && !skill.has(Tag::Movement) {
            self.err(audio, "町の中では戦えない");
            return;
        }
        let corpse_near = |g: &Game, x: f32, y: f32, r: f32| g.corpses.iter().any(|c| (c.x - x).powi(2) + (c.y - y).powi(2) < r * r);
        // 狙い
        let (mut tx, mut ty) = self.aim;
        if let Some(id) = self.aim_target
            && let Some(e) = self.ents.get(&id)
        {
            tx = e.x;
            ty = e.y;
        } else if input.device == Device::Pad && ground_target(skill) {
            // 地面の技: 向いている方の、届く距離の 6 割の所
            let (dx, dy) = (self.aim.0 - self.me.x, self.aim.1 - self.me.y);
            let l = (dx * dx + dy * dy).sqrt().max(0.001);
            let d = def.range * 0.6;
            tx = self.me.x + dx / l * d;
            ty = self.me.y + dy / l * d;
        }
        let mut cost = def.mana;
        if skill == SkillId::RaiseSkeleton && corpse_near(self, tx, ty, 5.0) {
            cost = 0.0;
        }
        if self.mana < cost {
            self.err(audio, "マナが足りない");
            return;
        }
        if skill == SkillId::CorpseExplosion && !corpse_near(self, tx, ty, 3.5) {
            self.err(audio, "近くに死体がない");
            return;
        }
        let (dx, dy) = (tx - self.me.x, ty - self.me.y);
        let d = (dx * dx + dy * dy).sqrt().max(0.001);
        let ang = dy.atan2(dx);
        let (ux, uy) = (dx / d, dy / d);
        let reach = d.min(def.range);
        let (gx, gy) = (self.me.x + ux * reach, self.me.y + uy * reach);

        self.seq = self.seq.wrapping_add(1);
        self.conn.send(C2S::Cast { seq: self.seq, skill, x: self.me.x, y: self.me.y, tx, ty });
        // ここから先は自分の側だけの「先に見せる」もの
        let speed = self.stats.speed(def.attack);
        let lock = def.lock / speed;
        self.me.lock = lock;
        self.me.face = ang;
        self.mana -= cost;
        if def.cooldown > 0.0 {
            self.me.cds.insert(skill, def.cooldown * self.stats.cooldown_mult());
        }
        let act = if def.attack { Act::Attack } else { Act::Cast };
        self.me.act = Some((act, 0.0, lock.max(0.25)));
        let (px, py) = (self.me.x * PX, self.me.y * PX);
        let area = self.stats.area();
        let c = self.sheet.class.color();
        use SkillId::*;
        match skill {
            Cleave => {
                let r = 2.3 * area * PX;
                self.fx.add(FxKind::Slash { ang, r: r * 0.8, width: 12.0 }, px, py - 14.0, 0.18, 0xfff0d0);
                self.fx.add(FxKind::Slash { ang: ang + 0.15, r: r * 0.6, width: 6.0 }, px, py - 14.0, 0.14, c);
                audio.play("swing_heavy", 0.75);
            }
            Whirlwind => {
                self.me.whirl = 0.22;
                self.me.lock = 0.0;
                self.me.act = Some((Act::Attack, 0.0, 0.22));
                let r = 1.9 * area * PX;
                self.fx.add(FxKind::Slash { ang: self.time as f32 * 11.0, r, width: 10.0 }, px, py - 14.0, 0.2, 0xfff0d0);
                self.fx.add(FxKind::Ring { r, thick: 3.0, squash: 0.6 }, px, py, 0.2, c);
                audio.play_ex("swing", 0.5, 1.0 + (self.seq % 3) as f32 * 0.06, 0.0);
            }
            LeapSlam => {
                let (lx, ly) = if self.map.circle_blocked(gx, gy, PLAYER_R) { self.map.nearest_open(gx, gy) } else { (gx, gy) };
                self.me.leap = Some(Leap { sx: self.me.x, sy: self.me.y, tx: lx, ty: ly, t: 0.0, dur: 0.36, height: 40.0 + reach * 4.0, slam: true });
                self.me.lock = lock.max(0.4);
                audio.play("jump", 0.7);
            }
            GroundSlam => {
                let r = 5.0 * area * PX;
                self.ground_slam_fx(px, py, ang, r);
                audio.play("slam", 1.0);
                audio.play("thump_big", 0.8);
                self.add_trauma(0.4);
                self.hitstop = self.hitstop.max(0.05);
                input.rumble(0.8, 0.2, 160);
            }
            WarCry => {
                self.warcry_fx(px, py, 4.5 * area * PX);
                audio.play("warcry", 0.9);
                self.add_trauma(0.3);
                self.zoom_punch = 0.03;
                input.rumble(0.5, 0.5, 200);
            }
            SplitArrow | TornadoShot => {
                audio.play("bow", 0.7);
                self.fx.add(FxKind::Flash { r: 10.0 }, px + ux * 14.0, py - 16.0 + uy * 10.0, 0.06, 0xfff0d0);
            }
            RainOfArrows => {
                audio.play("bow", 0.7);
                self.fx.burst(PKind::Spark, px, py - 20.0, 10, (200.0, 400.0), (0.15, 0.3), 0xfff0d0, 1.0, Some((-std::f32::consts::FRAC_PI_2, 0.3)), 0.0);
            }
            Dash => {
                let mut nx = self.me.x;
                let mut ny = self.me.y;
                for i in 1..=20 {
                    let f = i as f32 / 20.0 * reach;
                    let (cx, cy) = (self.me.x + ux * f, self.me.y + uy * f);
                    if self.map.circle_blocked(cx, cy, PLAYER_R) {
                        break;
                    }
                    nx = cx;
                    ny = cy;
                }
                self.dash_fx(px, py, nx * PX, ny * PX);
                self.me.leap = Some(Leap { sx: self.me.x, sy: self.me.y, tx: nx, ty: ny, t: 0.0, dur: 0.15, height: 0.0, slam: false });
                audio.play("dash", 0.8);
                input.rumble(0.0, 0.3, 80);
            }
            ExplosiveTrap => audio.play("swing", 0.5),
            Fireball => {
                audio.play("fire_cast", 0.7);
                self.fx.add(FxKind::Flash { r: 14.0 }, px + ux * 14.0, py - 16.0 + uy * 10.0, 0.08, 0xff8a2a);
            }
            FrostNova => {
                let r = 3.6 * area * PX;
                self.fx.nova(px, py, r, 0x7fd8ff, 24);
                self.fx.burst(PKind::Chunk, px, py - 8.0, 16, (100.0, 260.0), (0.3, 0.6), 0xd8f8ff, 2.0, None, 300.0);
                audio.play("ice", 0.9);
                self.add_trauma(0.15);
                input.rumble(0.2, 0.4, 100);
            }
            ChainLightning => audio.play("spell", 0.4),
            Teleport => {
                let (lx, ly) = if self.map.circle_blocked(gx, gy, PLAYER_R) { self.map.nearest_open(gx, gy) } else { (gx, gy) };
                self.fx.add(FxKind::Flash { r: 20.0 }, px, py - 16.0, 0.15, 0x9fb8ff);
                self.fx.burst(PKind::Spark, px, py - 16.0, 14, (60.0, 200.0), (0.15, 0.3), 0x9fb8ff, 1.0, None, 0.0);
                self.me.x = lx;
                self.me.y = ly;
                let (qx, qy) = (lx * PX, ly * PX);
                self.fx.nova(qx, qy, 2.4 * area * PX, 0xfff27a, 12);
                self.fx.add(FxKind::Flash { r: 30.0 }, qx, qy - 16.0, 0.15, 0xffffff);
                audio.play("teleport", 0.8);
                audio.play("lightning", 0.5);
                self.aberration = 0.6;
            }
            Meteor => audio.play("fire_cast", 0.8),
            BoneSpear => {
                audio.play("bone_cast", 0.8);
                self.fx.add(FxKind::Flash { r: 12.0 }, px + ux * 14.0, py - 16.0 + uy * 10.0, 0.08, 0xd8c8ff);
            }
            BoneSpirit => audio.play("spell", 0.6),
            RaiseSkeleton => {
                audio.play("bone_cast", 0.5);
                self.fx.add(FxKind::Circle { r: 20.0 }, px, py, 0.5, 0x9cff7a);
            }
            CorpseExplosion => {
                audio.play("spell", 0.5);
                self.fx.add(FxKind::Circle { r: 3.5 * PX * 0.6 }, gx * PX, gy * PX, 0.4, 0xff6040);
            }
            SummonGolem => {
                audio.play("summon", 0.7);
                self.fx.add(FxKind::Circle { r: 28.0 }, px + ux * 48.0, py + uy * 48.0, 1.0, 0xff4040);
            }
        }
        // 詠唱の手元の光
        if !def.attack {
            self.fx.add(FxKind::Circle { r: 16.0 }, px, py, lock.max(0.25), c);
        }
    }

    pub fn send(&self, m: C2S) {
        self.conn.send(m);
    }
}

fn audio_dir(_a: &Audio) -> std::path::PathBuf {
    crate::assets::find_assets_dir()
}

pub fn step_proj(p: &mut Proj, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    p.t += dt;
    p.life -= dt;
    if p.kind == ProjKind::Trap && p.t >= p.stop_at {
        p.vx = 0.0;
        p.vy = 0.0;
    }
    p.x += p.vx * dt;
    p.y += p.vy * dt;
}

pub fn proj_color(k: ProjKind) -> u32 {
    match k {
        ProjKind::Arrow | ProjKind::TornadoArrow => 0xfff0d0,
        ProjKind::Fireball | ProjKind::FireBolt => 0xff8a2a,
        ProjKind::BoneSpear => 0xe8dcff,
        ProjKind::BoneSpirit => 0xb48cff,
        ProjKind::Trap => 0xff6a3a,
        ProjKind::IceBolt => 0x7fd8ff,
        ProjKind::LightningBolt => 0xfff27a,
        ProjKind::BossOrb => 0xd060ff,
    }
}
