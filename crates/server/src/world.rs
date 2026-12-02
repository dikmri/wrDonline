//! 世界のシミュレーション。通信から切り離してあるので、サーバーでもクライアントの
//! 一人用モードでも、同じコードがそのまま動く。
//!
//! 使い方: `join` で入れ、`handle` で受けたメッセージを渡し、`tick` を 1/20 秒ごとに呼び、
//! `take_outgoing` で各プレイヤーへ送るメッセージを取り出す。

use std::collections::{HashMap, HashSet};

use wrd_shared::data::{
    boss_of, minion_life, monster_scale, spawn_table, Brain, ClassId, Elem, MinionId, MonsterId, SkillId, Tag,
};
use wrd_shared::items::{Base, Item, Rarity, Slot};
use wrd_shared::map::{boss_spots, Biome, Map};
use wrd_shared::proto::{flags, face_to_u8, EntKind, EntState, Event, FxKind, ProjKind, Sheet, C2S, S2C};
use wrd_shared::rng::Rng;
use wrd_shared::stats::{Stat, Stats};
use wrd_shared::tree::Tree;
use wrd_shared::{dist2, xp_to_next, MAX_LEVEL, PROTOCOL_VERSION, TICK_DT};

/// 近くのものだけを送る距離（タイル）。
const AOI: f32 = 26.0;
const PLAYER_R: f32 = 0.35;
const MAX_INV: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Team {
    Players,
    Monsters,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SavedChar {
    pub secret: u64,
    pub sheet: Sheet,
}

/// 保存の係（サーバーはファイル、一人用はメモリなど）。
pub trait Store: Send {
    fn load(&mut self, name: &str) -> Option<SavedChar>;
    fn save(&mut self, name: &str, c: &SavedChar);
}

/// 何も覚えない保存。
pub struct NoStore;
impl Store for NoStore {
    fn load(&mut self, _: &str) -> Option<SavedChar> {
        None
    }
    fn save(&mut self, _: &str, _: &SavedChar) {}
}

/// `dir/<名前>.json` に書く保存。
pub struct FileStore(pub std::path::PathBuf);
impl FileStore {
    fn path(&self, name: &str) -> std::path::PathBuf {
        // 名前をそのままファイル名にしないよう、16 進にする
        let hex: String = name.bytes().map(|b| format!("{b:02x}")).collect();
        self.0.join(format!("{hex}.json"))
    }
}
impl Store for FileStore {
    fn load(&mut self, name: &str) -> Option<SavedChar> {
        let s = std::fs::read_to_string(self.path(name)).ok()?;
        serde_json::from_str(&s).ok()
    }
    fn save(&mut self, name: &str, c: &SavedChar) {
        let _ = std::fs::create_dir_all(&self.0);
        if let Ok(s) = serde_json::to_string(c) {
            let tmp = self.path(name).with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, self.path(name));
            }
        }
    }
}

struct Player {
    id: u32,
    secret: u64,
    sheet: Sheet,
    stats: Stats,
    x: f32,
    y: f32,
    face: f32,
    moving: bool,
    life: f32,
    mana: f32,
    cooldowns: HashMap<SkillId, f32>,
    lock: f32,
    dead: bool,
    invuln: f32,
    warcry: f32,
    /// 移動技の後しばらく、クライアントの位置を広く受け入れる
    slack: f32,
    last_move: f64,
    sheet_dirty: bool,
    save_timer: f32,
    out: Vec<S2C>,
    attacking: f32,
    whirl_tick: f32,
}

struct Monster {
    id: u32,
    kind: MonsterId,
    level: u32,
    x: f32,
    y: f32,
    face: f32,
    hp: f32,
    max_hp: f32,
    dmg: f32,
    elite: bool,
    target: Option<u32>,
    cd: f32,
    windup: f32,
    frozen: f32,
    stun: f32,
    charge: f32,
    charge_dir: (f32, f32),
    knock: (f32, f32),
    moving: bool,
    boss_timer: f32,
    boss_step: u32,
    home: (f32, f32),
    idle: f32,
    wander: (f32, f32),
}

struct Minion {
    id: u32,
    owner: u32,
    kind: MinionId,
    x: f32,
    y: f32,
    face: f32,
    hp: f32,
    max_hp: f32,
    dmg: f32,
    cd: f32,
    target: Option<u32>,
    moving: bool,
    attacking: f32,
    born: f64,
}

struct Proj {
    id: u32,
    owner: u32,
    src: u32,
    team: Team,
    kind: ProjKind,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    radius: f32,
    strike: Strike,
    pierce: bool,
    hit: Vec<u32>,
    explode: f32,
    target: u32,
    /// トルネードショットが弾ける場所
    burst_at: Option<(f32, f32)>,
}

#[derive(Clone, Copy)]
struct Strike {
    /// 経験値とドロップを受ける者（プレイヤー）。敵なら 0
    owner: u32,
    /// 当てた者（見た目のため）
    src: u32,
    min: f32,
    max: f32,
    elem: Elem,
    crit_chance: f32,
    crit_multi: f32,
    stun: f32,
    freeze: f32,
    knock: f32,
    leech: f32,
    on_hit: f32,
    /// ゴーレムは主人を癒す
    heal_owner: f32,
}

impl Strike {
    fn monster(src: u32, dmg: f32, elem: Elem) -> Strike {
        Strike {
            owner: 0,
            src,
            min: dmg * 0.8,
            max: dmg * 1.2,
            elem,
            crit_chance: 0.0,
            crit_multi: 1.0,
            stun: 0.0,
            freeze: 0.0,
            knock: 0.0,
            leech: 0.0,
            on_hit: 0.0,
            heal_owner: 0.0,
        }
    }
}

struct Corpse {
    id: u32,
    x: f32,
    y: f32,
    max_life: f32,
    ttl: f32,
}

struct Loot {
    id: u32,
    x: f32,
    y: f32,
    item: Option<Item>,
    gold: u32,
    ttl: f32,
}

struct Ground {
    owner: u32,
    team: Team,
    x: f32,
    y: f32,
    radius: f32,
    time: f32,
    tick: f32,
    every: f32,
    strike: Strike,
}

enum Delayed {
    LeapLand { pid: u32, x: f32, y: f32, strike: Strike, r: f32 },
    Boom { team: Team, x: f32, y: f32, r: f32, strike: Strike, fx: FxKind },
    Meteor { pid: u32, x: f32, y: f32, r: f32, strike: Strike },
    BossSlam { x: f32, y: f32, r: f32, strike: Strike },
}

pub struct World {
    /// ひとり用だけ: `/lv` などの命令を許す
    pub cheats: bool,
    pub map: Map,
    tree: Tree,
    rng: Rng,
    tick: u32,
    time: f64,
    next_id: u32,
    next_proj: u32,
    players: HashMap<u32, Player>,
    monsters: HashMap<u32, Monster>,
    minions: HashMap<u32, Minion>,
    projs: Vec<Proj>,
    corpses: Vec<Corpse>,
    loot: Vec<Loot>,
    grounds: Vec<Ground>,
    delayed: Vec<(f32, Delayed)>,
    /// 位置付きの出来事（近くのプレイヤーに配る）
    events: Vec<(f32, f32, Event)>,
    /// 全員に配る出来事
    global: Vec<Event>,
    boss_ids: HashMap<usize, u32>,
    boss_respawn: HashMap<usize, f32>,
    spawn_timer: f32,
    store: Box<dyn Store>,
    pub motd: String,
}

impl World {
    pub fn new(seed: u64, store: Box<dyn Store>) -> World {
        World {
            map: Map::generate(seed),
            tree: Tree::build(),
            cheats: false,
            rng: Rng::new(seed ^ 0xF00D),
            tick: 0,
            time: 0.0,
            next_id: 1,
            next_proj: 1,
            players: HashMap::new(),
            monsters: HashMap::new(),
            minions: HashMap::new(),
            projs: Vec::new(),
            corpses: Vec::new(),
            loot: Vec::new(),
            grounds: Vec::new(),
            delayed: Vec::new(),
            events: Vec::new(),
            global: Vec::new(),
            boss_ids: HashMap::new(),
            boss_respawn: HashMap::new(),
            spawn_timer: 0.0,
            store,
            motd: "wrD Online へようこそ！ 町の外へ出て冒険しよう。Enter でチャット。".into(),
        }
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    // ───────────────────────── 入る・出る ─────────────────────────

    /// 名前と合言葉で入る。成功すると id を返す（Welcome は送り箱に入る）。
    pub fn join(&mut self, hello: &C2S) -> Result<u32, String> {
        let C2S::Hello { version, name, class, secret } = hello else {
            return Err("最初は Hello を送ってください".into());
        };
        if *version != PROTOCOL_VERSION {
            return Err(format!("版が違います（サーバー {PROTOCOL_VERSION}、クライアント {version}）。更新してください。"));
        }
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(12).collect();
        if name.is_empty() {
            return Err("名前を入れてください".into());
        }
        if self.players.values().any(|p| p.sheet.name == name) {
            return Err("その名前の人はもう遊んでいます".into());
        }
        let sheet = match self.store.load(&name) {
            Some(s) if s.secret == *secret => s.sheet,
            Some(_) => return Err("その名前は別の人が使っています".into()),
            None => self.new_sheet(&name, *class),
        };
        let id = self.new_id();
        let (x, y) = self.map.spawn_point();
        let mut p = Player {
            id,
            secret: *secret,
            stats: Stats::default(),
            x: x + self.rng.range(-2.0, 2.0),
            y,
            face: std::f32::consts::FRAC_PI_2,
            moving: false,
            life: sheet.life,
            mana: sheet.mana,
            sheet,
            cooldowns: HashMap::new(),
            lock: 0.0,
            dead: false,
            invuln: 2.0,
            warcry: 0.0,
            slack: 0.0,
            last_move: self.time,
            sheet_dirty: false,
            save_timer: 30.0,
            out: Vec::new(),
            attacking: 0.0,
            whirl_tick: 0.0,
        };
        p.stats = self.compute_stats(&p.sheet);
        if p.life <= 0.0 {
            p.life = p.stats.max_life();
            p.mana = p.stats.max_mana();
        }
        p.sheet.life = p.life;
        p.sheet.mana = p.mana;
        p.out.push(S2C::Welcome { id, seed: self.map.seed, sheet: Box::new(p.sheet.clone()), motd: self.motd.clone() });
        // 今いる人たちを教える
        for o in self.players.values() {
            p.out.push(S2C::Events(vec![Event::PlayerInfo {
                id: o.id,
                name: o.sheet.name.clone(),
                class: o.sheet.class,
                level: o.sheet.level,
            }]));
        }
        let info = Event::PlayerInfo { id, name: p.sheet.name.clone(), class: p.sheet.class, level: p.sheet.level };
        let joined = format!("{} が冒険に加わった（{} Lv{}）", p.sheet.name, p.sheet.class.name_ja(), p.sheet.level);
        self.players.insert(id, p);
        self.global.push(info);
        self.system_chat(&joined);
        Ok(id)
    }

    pub fn leave(&mut self, id: u32) {
        if let Some(p) = self.players.remove(&id) {
            self.save_player(&p);
            self.global.push(Event::PlayerLeft { id });
            let mins: Vec<u32> = self.minions.values().filter(|m| m.owner == id).map(|m| m.id).collect();
            for m in mins {
                self.minions.remove(&m);
            }
            self.system_chat(&format!("{} が去った", p.sheet.name));
        }
    }

    /// 全員を保存する（サーバーを止める前に）。
    pub fn save_all(&mut self) {
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            let p = self.players.remove(&id).unwrap();
            self.save_player(&p);
            self.players.insert(id, p);
        }
    }

    fn save_player(&mut self, p: &Player) {
        let mut sheet = p.sheet.clone();
        sheet.life = if p.dead { 0.0 } else { p.life };
        sheet.mana = p.mana;
        self.store.save(&sheet.name.clone(), &SavedChar { secret: p.secret, sheet });
    }

    fn new_sheet(&mut self, name: &str, class: ClassId) -> Sheet {
        let weapon = match class {
            ClassId::Warrior => Base::Sword,
            ClassId::Ranger => Base::Bow,
            ClassId::Sorceress => Base::Staff,
            ClassId::Necromancer => Base::Scythe,
        };
        let mut s = Sheet {
            name: name.to_string(),
            class,
            level: 1,
            xp: 0,
            gold: 0,
            passive_points: 0,
            skill_points: 0,
            allocated: vec![self.tree.start_of(class)],
            ranks: vec![],
            slots: [None; 4],
            equipped: vec![(Slot::Weapon, Item { base: weapon, rarity: Rarity::Normal, ilvl: 1, name: weapon.name_ja().into(), mods: vec![] })],
            inventory: vec![],
            life: 0.0,
            mana: 0.0,
        };
        unlock_skills(&mut s);
        s
    }

    fn compute_stats(&self, s: &Sheet) -> Stats {
        wrd_shared::sheet_stats(s, &self.tree)
    }

    fn refresh(&mut self, id: u32) {
        let Some(p) = self.players.get(&id) else { return };
        let st = self.compute_stats(&p.sheet);
        let p = self.players.get_mut(&id).unwrap();
        p.stats = st;
        p.life = p.life.min(p.stats.max_life());
        p.mana = p.mana.min(p.stats.max_mana());
        p.sheet_dirty = true;
    }

    fn system_chat(&mut self, text: &str) {
        for p in self.players.values_mut() {
            p.out.push(S2C::Chat { from: String::new(), text: text.to_string(), system: true });
        }
    }

    // ───────────────────────── 受けたメッセージ ─────────────────────────

    pub fn handle(&mut self, id: u32, msg: C2S) {
        if !self.players.contains_key(&id) {
            return;
        }
        match msg {
            C2S::Hello { .. } => {}
            C2S::Ping { t } => self.players.get_mut(&id).unwrap().out.push(S2C::Pong { t }),
            C2S::Move { x, y, face, moving } => self.on_move(id, x, y, face, moving),
            C2S::Cast { seq, skill, x: _, y: _, tx, ty } => self.on_cast(id, seq, skill, tx, ty),
            C2S::SetSlot { slot, skill } => {
                let p = self.players.get_mut(&id).unwrap();
                if (slot as usize) < 4 && skill.is_none_or(|s| p.sheet.rank(s) > 0) {
                    // 同じ技が 2 つの枠に入らないように
                    if let Some(s) = skill {
                        for sl in p.sheet.slots.iter_mut() {
                            if *sl == Some(s) {
                                *sl = None;
                            }
                        }
                    }
                    p.sheet.slots[slot as usize] = skill;
                    p.sheet_dirty = true;
                }
            }
            C2S::SkillUp { skill } => {
                let p = self.players.get_mut(&id).unwrap();
                let r = p.sheet.rank(skill);
                if p.sheet.skill_points > 0 && r > 0 && r < 20 {
                    p.sheet.skill_points -= 1;
                    for e in p.sheet.ranks.iter_mut() {
                        if e.0 == skill {
                            e.1 += 1;
                        }
                    }
                    p.sheet_dirty = true;
                }
            }
            C2S::Allocate { node } => {
                let ok = {
                    let p = &self.players[&id];
                    p.sheet.passive_points > 0 && self.tree.can_allocate(&p.sheet.allocated, node)
                };
                if ok {
                    let p = self.players.get_mut(&id).unwrap();
                    p.sheet.passive_points -= 1;
                    p.sheet.allocated.push(node);
                    self.refresh(id);
                }
            }
            C2S::Respec => {
                let start = self.tree.start_of(self.players[&id].sheet.class);
                let p = self.players.get_mut(&id).unwrap();
                let cost = p.sheet.level * 20;
                if p.sheet.gold >= cost && p.sheet.allocated.len() > 1 {
                    p.sheet.gold -= cost;
                    p.sheet.passive_points += p.sheet.allocated.len() as u32 - 1;
                    p.sheet.allocated = vec![start];
                    self.refresh(id);
                }
            }
            C2S::Pickup { loot } => self.on_pickup(id, loot),
            C2S::Equip { inv } => {
                let p = self.players.get_mut(&id).unwrap();
                if (inv as usize) < p.sheet.inventory.len() {
                    let it = p.sheet.inventory.remove(inv as usize);
                    let slot = it.base.slot();
                    if let Some(k) = p.sheet.equipped.iter().position(|e| e.0 == slot) {
                        let old = p.sheet.equipped.remove(k).1;
                        p.sheet.inventory.insert(inv as usize, old);
                    }
                    p.sheet.equipped.push((slot, it));
                    self.refresh(id);
                }
            }
            C2S::Unequip { slot } => {
                let p = self.players.get_mut(&id).unwrap();
                if p.sheet.inventory.len() < MAX_INV
                    && let Some(k) = p.sheet.equipped.iter().position(|e| e.0 == slot)
                {
                    let old = p.sheet.equipped.remove(k).1;
                    p.sheet.inventory.push(old);
                    self.refresh(id);
                }
            }
            C2S::Sell { inv } => {
                let p = self.players.get_mut(&id).unwrap();
                if (inv as usize) < p.sheet.inventory.len() {
                    let it = p.sheet.inventory.remove(inv as usize);
                    p.sheet.gold += it.value();
                    p.sheet_dirty = true;
                }
            }
            C2S::Respawn => {
                let (sx, sy) = self.map.spawn_point();
                let p = self.players.get_mut(&id).unwrap();
                if p.dead {
                    p.dead = false;
                    p.life = p.stats.max_life();
                    p.mana = p.stats.max_mana();
                    p.x = sx;
                    p.y = sy;
                    p.invuln = 2.0;
                    p.sheet.gold -= p.sheet.gold / 10;
                    p.sheet_dirty = true;
                    self.global.push(Event::Respawned { id, x: sx, y: sy });
                }
            }
            C2S::Chat { text } => {
                let text: String = text.chars().filter(|c| !c.is_control()).take(120).collect();
                if self.cheats && self.cheat(id, &text) {
                    return;
                }
                if !text.trim().is_empty() {
                    let from = self.players[&id].sheet.name.clone();
                    for p in self.players.values_mut() {
                        p.out.push(S2C::Chat { from: from.clone(), text: text.clone(), system: false });
                    }
                }
            }
        }
    }

    /// ひとり用（と試験）だけの命令。`/lv 10` でレベル、`/tp x y` で移動。
    fn cheat(&mut self, id: u32, text: &str) -> bool {
        let mut it = text.split_whitespace();
        match it.next() {
            Some("/lv") => {
                let lv: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(10).clamp(1, MAX_LEVEL);
                let p = self.players.get_mut(&id).unwrap();
                while p.sheet.level < lv {
                    p.sheet.level += 1;
                    p.sheet.passive_points += 1;
                    p.sheet.skill_points += 1;
                }
                unlock_skills(&mut p.sheet);
                self.refresh(id);
                let p = self.players.get_mut(&id).unwrap();
                p.life = p.stats.max_life();
                p.mana = p.stats.max_mana();
                true
            }
            Some("/tp") => {
                let x: f32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(100.0);
                let y: f32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(100.0);
                let (x, y) = self.map.nearest_open(x, y);
                let p = self.players.get_mut(&id).unwrap();
                p.x = x;
                p.y = y;
                p.out.push(S2C::Events(vec![Event::Teleported { id, x, y }]));
                true
            }
            _ => false,
        }
    }

    fn on_move(&mut self, id: u32, x: f32, y: f32, face: f32, moving: bool) {
        let time = self.time;
        let p = self.players.get_mut(&id).unwrap();
        if p.dead || !x.is_finite() || !y.is_finite() {
            return;
        }
        p.face = face;
        p.moving = moving;
        let dt = ((time - p.last_move) as f32).clamp(TICK_DT, 0.5);
        p.last_move = time;
        let allowed = p.stats.move_speed() * dt * 1.6 + 0.6 + p.slack;
        let d = dist2(p.x, p.y, x, y).sqrt();
        if d <= allowed && !self.map.circle_blocked(x, y, PLAYER_R * 0.8) {
            p.x = x;
            p.y = y;
        } else if d > 0.05 {
            // 速すぎる・壁の中：サーバーの位置へ戻す
            p.out.push(S2C::Events(vec![Event::Teleported { id, x: p.x, y: p.y }]));
        }
    }

    fn on_pickup(&mut self, id: u32, loot: u32) {
        let Some(k) = self.loot.iter().position(|l| l.id == loot) else { return };
        let p = self.players.get_mut(&id).unwrap();
        if p.dead || dist2(p.x, p.y, self.loot[k].x, self.loot[k].y) > 2.5 * 2.5 {
            return;
        }
        if self.loot[k].item.is_some() && p.sheet.inventory.len() >= MAX_INV {
            p.out.push(S2C::Chat { from: String::new(), text: "持ち物がいっぱいです（I で開いて売ってください）".into(), system: true });
            return;
        }
        let l = self.loot.remove(k);
        p.sheet.gold += l.gold;
        if let Some(it) = l.item {
            p.sheet.inventory.push(it);
        }
        p.sheet_dirty = true;
        self.events.push((l.x, l.y, Event::LootGone { id: l.id, by: id }));
    }

    // ───────────────────────── 技 ─────────────────────────

    fn on_cast(&mut self, id: u32, seq: u16, skill: SkillId, tx: f32, ty: f32) {
        if !tx.is_finite() || !ty.is_finite() {
            return;
        }
        let def = skill.def();
        let fail = |w: &mut World, why: &str| {
            w.players.get_mut(&id).unwrap().out.push(S2C::Events(vec![Event::CastFailed { seq, reason: why.into() }]));
        };
        let (px, py, rank, level, class, mana, lock, cd, in_town) = {
            let p = &self.players[&id];
            (p.x, p.y, p.sheet.rank(skill), p.sheet.level, p.sheet.class, p.mana, p.lock, p.cooldowns.get(&skill).copied().unwrap_or(0.0), Map::is_safe(p.x, p.y))
        };
        if self.players[&id].dead {
            return;
        }
        if rank == 0 || !class.skills().contains(&skill) {
            return fail(self, "その技はまだ使えない");
        }
        if in_town && !skill.has(Tag::Movement) {
            return fail(self, "町の中では戦えない");
        }
        if lock > 0.08 {
            return; // 前の技の途中（クライアントも待つので、ずれた分だけ）
        }
        if cd > 0.05 {
            return fail(self, "まだ使えない");
        }
        let mut cost = def.mana;
        // 死体から蘇らせるならマナはいらない
        if skill == SkillId::RaiseSkeleton && self.corpses.iter().any(|c| dist2(c.x, c.y, tx, ty) < 5.0 * 5.0) {
            cost = 0.0;
        }
        if mana < cost {
            return fail(self, "マナが足りない");
        }
        // 届く距離に縮める
        let (dx, dy) = (tx - px, ty - py);
        let d = (dx * dx + dy * dy).sqrt().max(0.001);
        let ang = dy.atan2(dx);
        let (ux, uy) = (dx / d, dy / d);
        let reach = d.min(def.range);
        let (tx, ty) = (px + ux * reach, py + uy * reach);

        let (dmin, dmax) = skill.damage_at(rank, level);
        let strike = self.player_strike(id, skill, dmin, dmax);
        let st = self.players[&id].stats.clone();
        let area = st.area();
        let speed = st.speed(def.attack);
        let extra = st.get(Stat::ExtraProjectiles).max(0.0) as u32;

        let mut ok = true;
        match skill {
            SkillId::Cleave => {
                let r = 2.3 * area;
                let hit = self.hit_arc(Team::Players, px, py, ang, r, 1.15, strike);
                self.fx(FxKind::Cleave, id, px, py, px + ux * r, py + uy * r, r);
                let _ = hit;
            }
            SkillId::Whirlwind => {
                let r = 1.9 * area;
                self.hit_circle(Team::Players, px, py, r, strike);
                self.fx(FxKind::Whirl, id, px, py, tx, ty, r);
            }
            SkillId::LeapSlam => {
                let (lx, ly) = if self.map.circle_blocked(tx, ty, PLAYER_R) { self.map.nearest_open(tx, ty) } else { (tx, ty) };
                let p = self.players.get_mut(&id).unwrap();
                p.slack = reach + 2.0;
                p.invuln = 0.4;
                self.delayed.push((0.36, Delayed::LeapLand { pid: id, x: lx, y: ly, strike: Strike { stun: 0.6, knock: 3.0, ..strike }, r: 2.4 * area }));
            }
            SkillId::GroundSlam => {
                let r = 5.0 * area;
                self.hit_arc(Team::Players, px, py, ang, r, 0.55, Strike { stun: 1.0, knock: 1.0, ..strike });
                self.fx(FxKind::GroundSlam, id, px, py, px + ux * r, py + uy * r, r);
            }
            SkillId::WarCry => {
                let r = 4.5 * area;
                self.hit_circle(Team::Players, px, py, r, Strike { knock: 6.0, stun: 0.4, ..strike });
                self.players.get_mut(&id).unwrap().warcry = 6.0;
                self.fx(FxKind::WarCry, id, px, py, px, py, r);
            }
            SkillId::SplitArrow => {
                let n = 3 + extra + rank / 4;
                self.fan(id, seq, ProjKind::Arrow, px, py, ang, n, 0.7, 18.0, 0.8, strike, false, 0.0);
            }
            SkillId::Dash => {
                let mut nx = px;
                let mut ny = py;
                for i in 1..=20 {
                    let f = i as f32 / 20.0 * reach;
                    let cx = px + ux * f;
                    let cy = py + uy * f;
                    if self.map.circle_blocked(cx, cy, PLAYER_R) {
                        break;
                    }
                    nx = cx;
                    ny = cy;
                }
                let p = self.players.get_mut(&id).unwrap();
                p.x = nx;
                p.y = ny;
                p.invuln = 0.35;
                p.slack = reach + 2.0;
                self.fx(FxKind::DashTrail, id, px, py, nx, ny, 1.0);
            }
            SkillId::ExplosiveTrap => {
                let pid = self.proj_id(id, seq, 0);
                let sp = 12.0;
                let t = (reach / sp).max(0.05);
                self.spawn_proj(Proj {
                    id: pid,
                    owner: id,
                    src: id,
                    team: Team::Players,
                    kind: ProjKind::Trap,
                    x: px,
                    y: py,
                    vx: ux * sp,
                    vy: uy * sp,
                    life: t + 4.0,
                    radius: 1.4,
                    strike,
                    pierce: false,
                    hit: vec![],
                    explode: 2.6 * area,
                    target: 0,
                    burst_at: Some((tx, ty)),
                });
            }
            SkillId::RainOfArrows => {
                let r = 2.6 * area;
                self.grounds.push(Ground {
                    owner: id,
                    team: Team::Players,
                    x: tx,
                    y: ty,
                    radius: r,
                    time: 1.2,
                    tick: 0.1,
                    every: 0.2,
                    strike,
                });
                self.fx(FxKind::ArrowRain, id, px, py, tx, ty, r);
            }
            SkillId::TornadoShot => {
                let pid = self.proj_id(id, seq, 0);
                let sp = 16.0;
                self.spawn_proj(Proj {
                    id: pid,
                    owner: id,
                    src: id,
                    team: Team::Players,
                    kind: ProjKind::TornadoArrow,
                    x: px,
                    y: py,
                    vx: ux * sp,
                    vy: uy * sp,
                    life: reach / sp,
                    radius: 0.35,
                    strike,
                    pierce: false,
                    hit: vec![],
                    explode: 0.0,
                    target: 0,
                    burst_at: Some((tx, ty)),
                });
            }
            SkillId::Fireball => {
                let n = 1 + extra;
                self.fan(id, seq, ProjKind::Fireball, px, py, ang, n, 0.35, 13.0, 1.0, strike, false, 1.7 * area);
            }
            SkillId::FrostNova => {
                let r = 3.6 * area;
                self.hit_circle(Team::Players, px, py, r, Strike { freeze: 2.2, ..strike });
                self.fx(FxKind::FrostNova, id, px, py, px, py, r);
            }
            SkillId::ChainLightning => {
                let jumps = 4 + rank / 2 + extra;
                let mut pts = vec![(px, py)];
                let mut done: Vec<u32> = vec![];
                // 最初の相手：狙った場所の近く、なければ向いている方の一番近く
                let mut cur = self.nearest_monster(tx, ty, 3.5, &done).or_else(|| self.nearest_monster(px + ux * 4.0, py + uy * 4.0, 5.0, &done));
                if cur.is_none() {
                    pts.push((tx, ty));
                }
                let mut k = 0;
                while let Some(mid) = cur {
                    let m = &self.monsters[&mid];
                    let (mx, my) = (m.x, m.y);
                    if !self.map.line_clear(pts.last().unwrap().0, pts.last().unwrap().1, mx, my) {
                        break;
                    }
                    pts.push((mx, my));
                    done.push(mid);
                    self.damage_monster(mid, strike);
                    k += 1;
                    if k > jumps {
                        break;
                    }
                    cur = self.nearest_monster(mx, my, 5.5, &done);
                }
                self.events.push((px, py, Event::Chain { owner: id, pts }));
            }
            SkillId::Teleport => {
                let (lx, ly) = if self.map.circle_blocked(tx, ty, PLAYER_R) { self.map.nearest_open(tx, ty) } else { (tx, ty) };
                let p = self.players.get_mut(&id).unwrap();
                p.x = lx;
                p.y = ly;
                p.slack = reach + 3.0;
                p.invuln = 0.3;
                self.fx(FxKind::TeleportOut, id, px, py, lx, ly, 1.0);
                self.fx(FxKind::TeleportIn, id, lx, ly, lx, ly, 2.4 * area);
                self.hit_circle(Team::Players, lx, ly, 2.4 * area, Strike { stun: 0.4, ..strike });
            }
            SkillId::Meteor => {
                let r = 2.9 * area;
                self.events.push((tx, ty, Event::Telegraph { x: tx, y: ty, radius: r, delay: 0.75 }));
                self.fx(FxKind::MeteorFall, id, tx, ty, tx, ty, r);
                self.delayed.push((0.75, Delayed::Meteor { pid: id, x: tx, y: ty, r, strike: Strike { knock: 2.0, stun: 0.5, ..strike } }));
            }
            SkillId::BoneSpear => {
                let n = 1 + extra;
                self.fan(id, seq, ProjKind::BoneSpear, px, py, ang, n, 0.25, 22.0, 0.9, strike, true, 0.0);
            }
            SkillId::BoneSpirit => {
                let target = self.nearest_monster(tx, ty, 6.0, &[]).unwrap_or(0);
                for k in 0..(1 + extra) {
                    let pid = self.proj_id(id, seq, k as u16);
                    let a = ang + (k as f32 - extra as f32 / 2.0) * 0.6;
                    let sp = 9.0;
                    self.spawn_proj(Proj {
                        id: pid,
                        owner: id,
                        src: id,
                        team: Team::Players,
                        kind: ProjKind::BoneSpirit,
                        x: px,
                        y: py,
                        vx: a.cos() * sp,
                        vy: a.sin() * sp,
                        life: 3.0,
                        radius: 0.5,
                        strike,
                        pierce: false,
                        hit: vec![],
                        explode: 1.4 * area,
                        target,
                        burst_at: None,
                    });
                }
            }
            SkillId::RaiseSkeleton => {
                let max = 3 + rank / 3 + st.get(Stat::MaxMinions).max(0.0) as u32;
                let corpses: Vec<usize> = self
                    .corpses
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| dist2(c.x, c.y, tx, ty) < 5.0 * 5.0)
                    .map(|(i, _)| i)
                    .take(max as usize)
                    .collect();
                let spots: Vec<(f32, f32)> = if corpses.is_empty() {
                    vec![(px + ux * 1.2, py + uy * 1.2)]
                } else {
                    let s: Vec<(f32, f32)> = corpses.iter().map(|&i| (self.corpses[i].x, self.corpses[i].y)).collect();
                    let gone: Vec<u32> = corpses.iter().map(|&i| self.corpses[i].id).collect();
                    for g in gone {
                        self.remove_corpse(g);
                    }
                    s
                };
                let mdmg = (dmin + dmax) * 0.5 * (1.0 + (st.get(Stat::MinionDamage) + st.get(Stat::Damage)) / 100.0);
                for (sx, sy) in spots {
                    self.summon(id, MinionId::Skeleton, sx, sy, mdmg, max, &st, level);
                }
            }
            SkillId::CorpseExplosion => {
                let picks: Vec<(u32, f32, f32, f32)> = self
                    .corpses
                    .iter()
                    .filter(|c| dist2(c.x, c.y, tx, ty) < 3.5 * 3.5)
                    .take(8)
                    .map(|c| (c.id, c.x, c.y, c.max_life))
                    .collect();
                if picks.is_empty() {
                    ok = false;
                    fail(self, "近くに死体がない");
                } else {
                    for (i, (cid, cx, cy, ml)) in picks.into_iter().enumerate() {
                        self.remove_corpse(cid);
                        let s = Strike { min: strike.min + ml * 0.07, max: strike.max + ml * 0.09, knock: 2.5, ..strike };
                        self.delayed.push((0.04 * i as f32, Delayed::Boom { team: Team::Players, x: cx, y: cy, r: 2.3 * area, strike: s, fx: FxKind::CorpseBoom }));
                    }
                }
            }
            SkillId::SummonGolem => {
                let old: Vec<u32> = self.minions.values().filter(|m| m.owner == id && m.kind == MinionId::Golem).map(|m| m.id).collect();
                for o in old {
                    self.minions.remove(&o);
                }
                let mdmg = (dmin + dmax) * 0.5 * (1.0 + (st.get(Stat::MinionDamage) + st.get(Stat::Damage)) / 100.0);
                self.summon(id, MinionId::Golem, px + ux * 1.5, py + uy * 1.5, mdmg, 99, &st, level);
            }
        }
        if ok {
            let p = self.players.get_mut(&id).unwrap();
            p.mana -= cost;
            p.lock = def.lock / speed;
            p.attacking = def.lock / speed;
            p.face = ang;
            if def.cooldown > 0.0 {
                p.cooldowns.insert(skill, def.cooldown * p.stats.cooldown_mult());
            }
        }
    }

    fn player_strike(&self, id: u32, skill: SkillId, min: f32, max: f32) -> Strike {
        let p = &self.players[&id];
        let st = &p.stats;
        let def = skill.def();
        let mut inc = st.get(Stat::Damage) + st.get(def.elem.stat());
        if skill.has(Tag::Melee) {
            inc += st.get(Stat::MeleeDamage);
        }
        if skill.has(Tag::Projectile) {
            inc += st.get(Stat::ProjDamage);
        }
        if skill.has(Tag::Spell) {
            inc += st.get(Stat::SpellDamage);
        }
        let mut more = 1.0 + inc / 100.0;
        if p.warcry > 0.0 {
            more *= 1.25;
        }
        Strike {
            owner: id,
            src: id,
            min: min * more,
            max: max * more,
            elem: def.elem,
            crit_chance: st.crit_chance(),
            crit_multi: st.crit_multi(),
            stun: 0.0,
            freeze: 0.0,
            knock: if skill.has(Tag::Melee) { 0.8 } else { 0.35 },
            leech: st.get(Stat::LifeLeech) / 100.0,
            on_hit: st.get(Stat::LifeOnHit),
            heal_owner: 0.0,
        }
    }

    fn proj_id(&self, owner: u32, seq: u16, k: u16) -> u32 {
        // クライアントが同じ番号を作れるように: 主の id と通し番号から決める
        (owner << 12) | (((seq as u32) * 8 + k as u32) & 0xfff)
    }

    #[allow(clippy::too_many_arguments)]
    fn fan(&mut self, owner: u32, seq: u16, kind: ProjKind, x: f32, y: f32, ang: f32, n: u32, spread: f32, speed: f32, life: f32, strike: Strike, pierce: bool, explode: f32) {
        for k in 0..n {
            let a = if n == 1 { ang } else { ang - spread / 2.0 + spread * k as f32 / (n - 1) as f32 };
            let id = self.proj_id(owner, seq, k as u16);
            self.spawn_proj(Proj {
                id,
                owner,
                src: owner,
                team: Team::Players,
                kind,
                x,
                y,
                vx: a.cos() * speed,
                vy: a.sin() * speed,
                life,
                radius: if kind == ProjKind::BoneSpear { 0.45 } else { 0.32 },
                strike,
                pierce,
                hit: vec![],
                explode,
                target: 0,
                burst_at: None,
            });
        }
    }

    fn spawn_proj(&mut self, p: Proj) {
        self.events.push((
            p.x,
            p.y,
            Event::Proj { id: p.id, owner: p.owner, kind: p.kind, x: p.x, y: p.y, vx: p.vx, vy: p.vy, life: p.life, target: p.target },
        ));
        self.projs.push(p);
    }

    #[allow(clippy::too_many_arguments)]
    fn summon(&mut self, owner: u32, kind: MinionId, x: f32, y: f32, dmg: f32, max: u32, st: &Stats, level: u32) {
        // 上限を超えたら一番古いものを消す
        let mut mine: Vec<(f64, u32)> = self.minions.values().filter(|m| m.owner == owner && m.kind == kind).map(|m| (m.born, m.id)).collect();
        mine.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        while mine.len() as u32 >= max && !mine.is_empty() {
            let (_, old) = mine.remove(0);
            if let Some(m) = self.minions.remove(&old) {
                self.events.push((m.x, m.y, Event::Died { id: m.id, x: m.x, y: m.y, corpse: 0 }));
            }
        }
        let (x, y) = if self.map.circle_blocked(x, y, 0.35) { self.map.nearest_open(x, y) } else { (x, y) };
        let id = self.new_id();
        let life = minion_life(kind, level) * (1.0 + st.get(Stat::MinionLife) / 100.0);
        self.minions.insert(id, Minion { id, owner, kind, x, y, face: 0.0, hp: life, max_hp: life, dmg, cd: 0.5, target: None, moving: false, attacking: 0.0, born: self.time });
        self.fx(if kind == MinionId::Golem { FxKind::Spawn } else { FxKind::RaiseDead }, owner, x, y, x, y, 1.0);
    }

    fn fx(&mut self, kind: FxKind, owner: u32, x: f32, y: f32, tx: f32, ty: f32, size: f32) {
        self.events.push((x, y, Event::Fx { kind, owner, x, y, tx, ty, size }));
    }

    fn nearest_monster(&self, x: f32, y: f32, r: f32, skip: &[u32]) -> Option<u32> {
        let mut best = None;
        let mut bd = r * r;
        for m in self.monsters.values() {
            if skip.contains(&m.id) {
                continue;
            }
            let d = dist2(x, y, m.x, m.y);
            if d < bd {
                bd = d;
                best = Some(m.id);
            }
        }
        best
    }

    /// 扇形（中心 `ang`、半分の幅 `half`）に当てる。当たった数を返す。
    #[allow(clippy::too_many_arguments)]
    fn hit_arc(&mut self, team: Team, x: f32, y: f32, ang: f32, r: f32, half: f32, s: Strike) -> usize {
        let targets = self.targets_in(team, x, y, r + 0.6);
        let mut n = 0;
        for (tid, tx, ty, tr) in targets {
            let d = dist2(x, y, tx, ty).sqrt();
            if d > r + tr {
                continue;
            }
            let a = (ty - y).atan2(tx - x);
            let mut diff = (a - ang).rem_euclid(std::f32::consts::TAU);
            if diff > std::f32::consts::PI {
                diff -= std::f32::consts::TAU;
            }
            if d < 0.8 || diff.abs() <= half {
                self.damage_any(team, tid, s);
                n += 1;
            }
        }
        n
    }

    fn hit_circle(&mut self, team: Team, x: f32, y: f32, r: f32, s: Strike) -> usize {
        let targets = self.targets_in(team, x, y, r);
        let n = targets.len();
        for (tid, _, _, _) in targets {
            self.damage_any(team, tid, s);
        }
        n
    }

    /// `team` から見た敵で、円の中にいるもの（id, x, y, 半径）。
    fn targets_in(&self, team: Team, x: f32, y: f32, r: f32) -> Vec<(u32, f32, f32, f32)> {
        let mut v = Vec::new();
        match team {
            Team::Players => {
                for m in self.monsters.values() {
                    let rr = r + m.kind.def().radius;
                    if dist2(x, y, m.x, m.y) <= rr * rr {
                        v.push((m.id, m.x, m.y, m.kind.def().radius));
                    }
                }
            }
            Team::Monsters => {
                for p in self.players.values() {
                    if !p.dead && dist2(x, y, p.x, p.y) <= (r + PLAYER_R).powi(2) {
                        v.push((p.id, p.x, p.y, PLAYER_R));
                    }
                }
                for m in self.minions.values() {
                    if dist2(x, y, m.x, m.y) <= (r + 0.4).powi(2) {
                        v.push((m.id, m.x, m.y, 0.4));
                    }
                }
            }
        }
        v
    }

    fn damage_any(&mut self, team: Team, target: u32, s: Strike) {
        match team {
            Team::Players => self.damage_monster(target, s),
            Team::Monsters => {
                if self.players.contains_key(&target) {
                    self.damage_player(target, s);
                } else {
                    self.damage_minion(target, s);
                }
            }
        }
    }

    fn roll(&mut self, s: &Strike) -> (f32, bool) {
        let base = self.rng.range(s.min, s.max.max(s.min));
        let crit = self.rng.chance(s.crit_chance);
        (if crit { base * s.crit_multi } else { base }, crit)
    }

    fn damage_monster(&mut self, mid: u32, s: Strike) {
        let (amount, crit) = self.roll(&s);
        let Some(m) = self.monsters.get_mut(&mid) else { return };
        let boss = m.kind.is_boss();
        let amount = amount.max(1.0);
        m.hp -= amount;
        if s.freeze > 0.0 {
            m.frozen = m.frozen.max(if boss { s.freeze * 0.25 } else { s.freeze });
        }
        if s.stun > 0.0 {
            m.stun = m.stun.max(if boss { s.stun * 0.2 } else { s.stun });
            m.windup = 0.0;
        }
        // ノックバック（重いものほど飛ばない）
        let src_pos = self.players.get(&s.owner).map(|p| (p.x, p.y)).or_else(|| self.minions.get(&s.src).map(|p| (p.x, p.y)));
        let m = self.monsters.get_mut(&mid).unwrap();
        if let Some((sx, sy)) = src_pos
            && s.knock > 0.0
        {
            let (dx, dy) = (m.x - sx, m.y - sy);
            let d = (dx * dx + dy * dy).sqrt().max(0.01);
            let k = s.knock / if boss { 6.0 } else if m.elite { 2.0 } else { 1.0 };
            m.knock.0 += dx / d * k * 4.0;
            m.knock.1 += dy / d * k * 4.0;
        }
        // 攻撃されたら主へ向かう
        if m.target.is_none() && s.owner != 0 {
            m.target = Some(s.owner);
        }
        let kill = m.hp <= 0.0;
        let (mx, my) = (m.x, m.y);
        self.events.push((mx, my, Event::Hit { target: mid, src: s.src, amount: amount as u32, crit, elem: s.elem, kill }));
        // 吸収と回復
        if let Some(p) = self.players.get_mut(&s.owner) {
            let heal = amount * s.leech + s.on_hit;
            if heal > 0.0 && !p.dead {
                p.life = (p.life + heal).min(p.stats.max_life());
            }
            if s.heal_owner > 0.0 && !p.dead {
                p.life = (p.life + p.stats.max_life() * s.heal_owner).min(p.stats.max_life());
            }
        }
        if kill {
            self.kill_monster(mid, s.owner);
        }
    }

    fn kill_monster(&mut self, mid: u32, killer: u32) {
        let Some(m) = self.monsters.remove(&mid) else { return };
        let def = m.kind.def();
        // 死体を残す（ネクロの材料）
        let cid = self.new_id();
        self.corpses.push(Corpse { id: cid, x: m.x, y: m.y, max_life: m.max_hp, ttl: 25.0 });
        if self.corpses.len() > 200 {
            let old = self.corpses.remove(0);
            self.events.push((old.x, old.y, Event::CorpseGone { corpse: old.id }));
        }
        self.events.push((m.x, m.y, Event::Died { id: mid, x: m.x, y: m.y, corpse: cid }));
        // 経験値：近くの全員に配る（MMO なので一緒に戦うと得）
        let xp_base = def.xp * (1.0 + 0.25 * (m.level as f32 - 1.0)) * if m.elite { 3.0 } else { 1.0 };
        let near: Vec<u32> = self.players.values().filter(|p| !p.dead && dist2(p.x, p.y, m.x, m.y) < 20.0 * 20.0).map(|p| p.id).collect();
        for pid in near {
            let lvl = self.players[&pid].sheet.level;
            let pen = if lvl > m.level + 6 { 0.25 } else { 1.0 };
            self.give_xp(pid, (xp_base * pen) as u64);
        }
        // ドロップ
        let class_hint = self.players.get(&killer).map(|p| p.sheet.class);
        let (n_items, luck) = if m.kind.is_boss() {
            (5, 4.0)
        } else if m.elite {
            (1 + self.rng.chance(0.5) as u32, 1.5)
        } else {
            (self.rng.chance(0.16) as u32, 0.0)
        };
        for _ in 0..n_items {
            let it = Item::roll(&mut self.rng, m.level, class_hint, luck);
            self.drop_loot(m.x, m.y, Some(it), 0);
        }
        if self.rng.chance(if m.kind.is_boss() { 1.0 } else { 0.35 }) {
            let g = ((m.level as f32 * 3.0 + 2.0) * self.rng.range(0.5, 1.5) * if m.kind.is_boss() { 20.0 } else { 1.0 }) as u32;
            self.drop_loot(m.x, m.y, None, g.max(1));
        }
        if m.kind.is_boss() {
            let by = self.players.get(&killer).map(|p| p.sheet.name.clone()).unwrap_or_default();
            self.global.push(Event::BossKilled { id: mid, name: def.name_ja.into(), by: by.clone() });
            self.system_chat(&format!("★ {} が {} を倒した！", by, def.name_ja));
            for (i, bid) in self.boss_ids.clone() {
                if bid == mid {
                    self.boss_ids.remove(&i);
                    self.boss_respawn.insert(i, 180.0);
                }
            }
        }
    }

    fn drop_loot(&mut self, x: f32, y: f32, item: Option<Item>, gold: u32) {
        let id = self.new_id();
        let a = self.rng.range(0.0, std::f32::consts::TAU);
        let r = self.rng.range(0.3, 1.4);
        let (lx, ly) = (x + a.cos() * r, y + a.sin() * r);
        let (lx, ly) = if self.map.blocked(lx, ly) { (x, y) } else { (lx, ly) };
        let (rarity, name) = match &item {
            Some(it) => (it.rarity, it.name.clone()),
            None => (Rarity::Normal, format!("{gold} G")),
        };
        self.events.push((lx, ly, Event::Loot { id, x: lx, y: ly, rarity, name, gold }));
        self.loot.push(Loot { id, x: lx, y: ly, item, gold, ttl: 120.0 });
    }

    fn give_xp(&mut self, pid: u32, xp: u64) {
        let Some(p) = self.players.get_mut(&pid) else { return };
        if p.sheet.level >= MAX_LEVEL {
            return;
        }
        p.sheet.xp += xp;
        let mut leveled = false;
        while p.sheet.level < MAX_LEVEL && p.sheet.xp >= xp_to_next(p.sheet.level) {
            p.sheet.xp -= xp_to_next(p.sheet.level);
            p.sheet.level += 1;
            p.sheet.passive_points += 1;
            p.sheet.skill_points += 1;
            unlock_skills(&mut p.sheet);
            leveled = true;
        }
        p.sheet_dirty = true;
        if leveled {
            let (x, y, lv, name) = (p.x, p.y, p.sheet.level, p.sheet.name.clone());
            self.refresh(pid);
            let p = self.players.get_mut(&pid).unwrap();
            p.life = p.stats.max_life();
            p.mana = p.stats.max_mana();
            self.global.push(Event::LevelUp { id: pid, level: lv });
            self.fx(FxKind::LevelUp, pid, x, y, x, y, 1.0);
            if lv % 5 == 0 {
                self.system_chat(&format!("{name} がレベル {lv} になった！"));
            }
        }
    }

    fn damage_player(&mut self, pid: u32, s: Strike) {
        let (amount, crit) = self.roll(&s);
        let Some(p) = self.players.get_mut(&pid) else { return };
        if p.dead || p.invuln > 0.0 || Map::is_safe(p.x, p.y) {
            return;
        }
        let dmg = (amount * p.stats.damage_taken_mult(amount)).max(1.0);
        p.life -= dmg;
        let kill = p.life <= 0.0;
        let (x, y) = (p.x, p.y);
        self.events.push((x, y, Event::Hit { target: pid, src: s.src, amount: dmg as u32, crit, elem: s.elem, kill }));
        if kill {
            p.life = 0.0;
            p.dead = true;
            p.sheet_dirty = true;
            self.events.push((x, y, Event::Died { id: pid, x, y, corpse: 0 }));
        }
    }

    fn damage_minion(&mut self, id: u32, s: Strike) {
        let (amount, crit) = self.roll(&s);
        let Some(m) = self.minions.get_mut(&id) else { return };
        m.hp -= amount;
        let kill = m.hp <= 0.0;
        let (x, y) = (m.x, m.y);
        self.events.push((x, y, Event::Hit { target: id, src: s.src, amount: amount as u32, crit, elem: s.elem, kill }));
        if kill {
            self.minions.remove(&id);
            self.events.push((x, y, Event::Died { id, x, y, corpse: 0 }));
        }
    }

    fn remove_corpse(&mut self, cid: u32) {
        if let Some(k) = self.corpses.iter().position(|c| c.id == cid) {
            let c = self.corpses.remove(k);
            self.events.push((c.x, c.y, Event::CorpseGone { corpse: cid }));
        }
    }

    // ───────────────────────── 1 回分進める ─────────────────────────

    pub fn tick(&mut self) {
        let dt = TICK_DT;
        self.tick += 1;
        self.time += dt as f64;
        self.update_players(dt);
        self.update_spawns(dt);
        self.update_monsters(dt);
        self.update_minions(dt);
        self.update_projs(dt);
        self.update_grounds(dt);
        self.update_delayed(dt);
        self.update_misc(dt);
        self.flush();
    }

    fn update_players(&mut self, dt: f32) {
        let mut gold_pick = Vec::new();
        for p in self.players.values_mut() {
            for v in p.cooldowns.values_mut() {
                *v -= dt;
            }
            p.lock = (p.lock - dt).max(0.0);
            p.attacking = (p.attacking - dt).max(0.0);
            p.invuln = (p.invuln - dt).max(0.0);
            p.warcry = (p.warcry - dt).max(0.0);
            p.slack = (p.slack - dt * 6.0).max(0.0);
            p.whirl_tick = (p.whirl_tick - dt).max(0.0);
            if !p.dead {
                let regen_mult = if Map::is_safe(p.x, p.y) { 6.0 } else { 1.0 };
                p.life = (p.life + p.stats.get(Stat::LifeRegen) * regen_mult * dt).min(p.stats.max_life());
                p.mana = (p.mana + p.stats.get(Stat::ManaRegen) * regen_mult * dt).min(p.stats.max_mana());
                // ゴールドは歩いて拾う
                for l in &self.loot {
                    if l.item.is_none() && dist2(p.x, p.y, l.x, l.y) < 1.1 * 1.1 {
                        gold_pick.push((p.id, l.id));
                    }
                }
            }
            p.save_timer -= dt;
        }
        for (pid, lid) in gold_pick {
            self.on_pickup(pid, lid);
        }
        let due: Vec<u32> = self.players.values().filter(|p| p.save_timer <= 0.0).map(|p| p.id).collect();
        for id in due {
            let p = self.players.remove(&id).unwrap();
            self.save_player(&p);
            self.players.insert(id, p);
            self.players.get_mut(&id).unwrap().save_timer = 60.0;
        }
    }

    fn update_spawns(&mut self, dt: f32) {
        self.spawn_timer -= dt;
        // ボス
        for (i, (b, bx, by)) in boss_spots().iter().enumerate() {
            if let Some(t) = self.boss_respawn.get_mut(&i) {
                *t -= dt;
                if *t > 0.0 {
                    continue;
                }
            }
            if self.boss_ids.contains_key(&i) {
                continue;
            }
            let near = self.players.values().any(|p| dist2(p.x, p.y, *bx, *by) < 32.0 * 32.0);
            if near && let Some(kind) = boss_of(*b) {
                let lvl = Map::zone_level(*bx, *by) + 2;
                let id = self.spawn_monster(kind, *bx, *by, lvl, false);
                self.boss_ids.insert(i, id);
                self.boss_respawn.remove(&i);
                self.global.push(Event::BossSpawned { id, name: kind.def().name_ja.into() });
            }
        }
        if self.spawn_timer > 0.0 {
            return;
        }
        self.spawn_timer = 0.8;
        // 誰からも遠い敵は消す
        let ps: Vec<(f32, f32)> = self.players.values().map(|p| (p.x, p.y)).collect();
        let bosses: HashSet<u32> = self.boss_ids.values().copied().collect();
        self.monsters.retain(|id, m| bosses.contains(id) || ps.iter().any(|(x, y)| dist2(*x, *y, m.x, m.y) < 44.0 * 44.0));
        self.corpses.retain(|c| ps.iter().any(|(x, y)| dist2(*x, *y, c.x, c.y) < 50.0 * 50.0));
        // プレイヤーの周りに群れを出す
        for (px, py) in ps {
            if Map::biome_at(px, py) == Biome::Town && dist2(px, py, Map::center().0, Map::center().1) < 6.0 * 6.0 {
                continue;
            }
            let near = self.monsters.values().filter(|m| dist2(px, py, m.x, m.y) < 24.0 * 24.0).count();
            if near >= 22 {
                continue;
            }
            for _ in 0..3 {
                let a = self.rng.range(0.0, std::f32::consts::TAU);
                let r = self.rng.range(15.0, 22.0);
                let (sx, sy) = (px + a.cos() * r, py + a.sin() * r);
                let b = Map::biome_at(sx, sy);
                if b == Biome::Town || self.map.circle_blocked(sx, sy, 0.5) {
                    continue;
                }
                let table = spawn_table(b);
                if table.is_empty() {
                    continue;
                }
                let kind = *self.rng.pick(table);
                let lvl = Map::zone_level(sx, sy);
                let n = 2 + self.rng.below(4);
                let elite_pack = self.rng.chance(0.08);
                for k in 0..n {
                    let ox = sx + self.rng.range(-1.6, 1.6);
                    let oy = sy + self.rng.range(-1.6, 1.6);
                    if self.map.circle_blocked(ox, oy, 0.45) || Map::is_safe(ox, oy) {
                        continue;
                    }
                    // 群れには別の種類も少し混ぜる
                    let kk = if k > 0 && self.rng.chance(0.25) { *self.rng.pick(table) } else { kind };
                    self.spawn_monster(kk, ox, oy, lvl, elite_pack && k == 0);
                }
                break;
            }
        }
    }

    fn spawn_monster(&mut self, kind: MonsterId, x: f32, y: f32, level: u32, elite: bool) -> u32 {
        let def = kind.def();
        let (ls, ds) = monster_scale(level);
        let mut hp = def.life * ls;
        let mut dmg = def.dmg * ds;
        if elite {
            hp *= 3.0;
            dmg *= 1.4;
        }
        let id = self.new_id();
        let wx = self.rng.range(-1.0, 1.0);
        let wy = self.rng.range(-1.0, 1.0);
        self.monsters.insert(
            id,
            Monster {
                id,
                kind,
                level,
                x,
                y,
                face: 0.0,
                hp,
                max_hp: hp,
                dmg,
                elite,
                target: None,
                cd: 1.0,
                windup: 0.0,
                frozen: 0.0,
                stun: 0.0,
                charge: 0.0,
                charge_dir: (0.0, 0.0),
                knock: (0.0, 0.0),
                moving: false,
                boss_timer: 3.0,
                boss_step: 0,
                home: (x, y),
                idle: 0.0,
                wander: (wx, wy),
            },
        );
        id
    }

    fn update_monsters(&mut self, dt: f32) {
        let ids: Vec<u32> = self.monsters.keys().copied().collect();
        // 狙える相手（プレイヤーと召喚）
        let mut foes: Vec<(u32, f32, f32)> =
            self.players.values().filter(|p| !p.dead && !Map::is_safe(p.x, p.y)).map(|p| (p.id, p.x, p.y)).collect();
        foes.extend(self.minions.values().map(|m| (m.id, m.x, m.y)));
        let positions: Vec<(u32, f32, f32, f32)> = self.monsters.values().map(|m| (m.id, m.x, m.y, m.kind.def().radius)).collect();
        for id in ids {
            let Some(mut m) = self.monsters.remove(&id) else { continue };
            let def = m.kind.def();
            m.cd -= dt;
            m.moving = false;
            // ノックバック
            if m.knock.0.abs() + m.knock.1.abs() > 0.01 {
                let (nx, ny) = self.map.slide(m.x, m.y, m.knock.0 * dt, m.knock.1 * dt, def.radius);
                m.x = nx;
                m.y = ny;
                m.knock.0 *= 0.82;
                m.knock.1 *= 0.82;
            }
            if m.frozen > 0.0 || m.stun > 0.0 {
                m.frozen -= dt;
                m.stun -= dt;
                self.monsters.insert(id, m);
                continue;
            }
            // 相手を選ぶ
            let aggro = if m.kind.is_boss() { 16.0 } else { 9.0 };
            let target = m
                .target
                .and_then(|t| foes.iter().find(|f| f.0 == t).copied())
                .filter(|f| dist2(f.1, f.2, m.x, m.y) < 20.0 * 20.0)
                .or_else(|| {
                    foes.iter()
                        .filter(|f| dist2(f.1, f.2, m.x, m.y) < aggro * aggro)
                        .min_by(|a, b| dist2(a.1, a.2, m.x, m.y).partial_cmp(&dist2(b.1, b.2, m.x, m.y)).unwrap())
                        .copied()
                });
            m.target = target.map(|t| t.0);
            let speed = def.speed * if m.elite { 1.1 } else { 1.0 };
            match target {
                None => {
                    // うろうろする
                    m.idle -= dt;
                    if m.idle <= 0.0 {
                        m.idle = self.rng.range(1.0, 3.0);
                        let a = self.rng.range(0.0, std::f32::consts::TAU);
                        m.wander = if self.rng.chance(0.4) { (0.0, 0.0) } else { (a.cos(), a.sin()) };
                    }
                    if m.wander != (0.0, 0.0) && dist2(m.x, m.y, m.home.0, m.home.1) < 36.0 {
                        let (nx, ny) = self.map.slide(m.x, m.y, m.wander.0 * speed * 0.4 * dt, m.wander.1 * speed * 0.4 * dt, def.radius);
                        if !Map::is_safe(nx, ny) {
                            m.x = nx;
                            m.y = ny;
                            m.face = m.wander.1.atan2(m.wander.0);
                            m.moving = true;
                        }
                    } else if m.wander != (0.0, 0.0) {
                        m.wander = (m.home.0 - m.x, m.home.1 - m.y);
                        let l = (m.wander.0.powi(2) + m.wander.1.powi(2)).sqrt().max(0.01);
                        m.wander = (m.wander.0 / l, m.wander.1 / l);
                    }
                }
                Some((tid, tx, ty)) => {
                    let (dx, dy) = (tx - m.x, ty - m.y);
                    let d = (dx * dx + dy * dy).sqrt().max(0.001);
                    let (ux, uy) = (dx / d, dy / d);
                    if m.windup <= 0.0 && m.charge <= 0.0 {
                        m.face = dy.atan2(dx);
                    }
                    match def.brain {
                        Brain::Melee => {
                            if m.windup > 0.0 {
                                m.windup -= dt;
                                if m.windup <= 0.0 && d < def.attack_range + def.radius + 0.9 {
                                    let s = Strike::monster(id, m.dmg, def.elem);
                                    self.monster_hits(tid, s, m.x, m.y);
                                }
                            } else if d < def.attack_range + def.radius + 0.3 {
                                if m.cd <= 0.0 {
                                    m.windup = 0.35;
                                    m.cd = def.attack_cd;
                                    self.fx(FxKind::MonsterSlash, id, m.x, m.y, tx, ty, 1.0);
                                }
                            } else {
                                self.step_monster(&mut m, ux, uy, speed, dt, &positions);
                            }
                        }
                        Brain::Ranged => {
                            if m.windup > 0.0 {
                                m.windup -= dt;
                                if m.windup <= 0.0 {
                                    self.monster_shoot(&m, tx, ty);
                                }
                            } else if d < def.attack_range && m.cd <= 0.0 && self.map.line_clear(m.x, m.y, tx, ty) {
                                m.windup = 0.45;
                                m.cd = def.attack_cd;
                            } else if d > def.attack_range * 0.8 {
                                self.step_monster(&mut m, ux, uy, speed, dt, &positions);
                            } else if d < 3.5 {
                                self.step_monster(&mut m, -ux, -uy, speed * 0.7, dt, &positions);
                            }
                        }
                        Brain::Charger => {
                            if m.charge > 0.0 {
                                m.charge -= dt;
                                let (cx, cy) = m.charge_dir;
                                let (nx, ny) = self.map.slide(m.x, m.y, cx * speed * 3.2 * dt, cy * speed * 3.2 * dt, def.radius);
                                m.x = nx;
                                m.y = ny;
                                m.moving = true;
                                if d < def.radius + 0.7 {
                                    let s = Strike::monster(id, m.dmg * 1.3, def.elem);
                                    self.monster_hits(tid, s, m.x, m.y);
                                    m.charge = 0.0;
                                }
                            } else if m.windup > 0.0 {
                                m.windup -= dt;
                                if m.windup <= 0.0 {
                                    m.charge = 0.45;
                                    m.charge_dir = (ux, uy);
                                }
                            } else if d < 6.0 && m.cd <= 0.0 {
                                m.windup = 0.55;
                                m.cd = def.attack_cd + 1.0;
                                self.events.push((m.x, m.y, Event::Telegraph { x: m.x + ux * 2.5, y: m.y + uy * 2.5, radius: 0.9, delay: 0.55 }));
                            } else {
                                self.step_monster(&mut m, ux, uy, speed, dt, &positions);
                            }
                        }
                        Brain::Boss => self.boss_ai(&mut m, tid, tx, ty, d, ux, uy, speed, dt, &positions),
                    }
                }
            }
            self.monsters.insert(id, m);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn boss_ai(&mut self, m: &mut Monster, tid: u32, tx: f32, ty: f32, d: f32, ux: f32, uy: f32, speed: f32, dt: f32, pos: &[(u32, f32, f32, f32)]) {
        let def = m.kind.def();
        let enraged = m.hp < m.max_hp * 0.5;
        let rate = if enraged { 1.5 } else { 1.0 };
        m.boss_timer -= dt * rate;
        if m.windup > 0.0 {
            m.windup -= dt;
            return;
        }
        if m.boss_timer <= 0.0 {
            m.boss_step += 1;
            m.boss_timer = 2.6;
            match m.boss_step % 4 {
                0 => {
                    // 叩きつけ（足元に大きな予告）
                    let r = 3.6;
                    self.events.push((m.x, m.y, Event::Telegraph { x: m.x, y: m.y, radius: r, delay: 0.9 }));
                    self.delayed.push((0.9, Delayed::BossSlam { x: m.x, y: m.y, r, strike: Strike { knock: 3.0, ..Strike::monster(m.id, m.dmg * 1.8, def.elem) } }));
                    m.windup = 0.9;
                }
                1 => {
                    // 全方向に弾
                    let n = if enraged { 20 } else { 14 };
                    for k in 0..n {
                        let a = k as f32 / n as f32 * std::f32::consts::TAU + m.boss_timer;
                        self.enemy_proj(m.id, ProjKind::BossOrb, m.x, m.y, a.cos() * 6.5, a.sin() * 6.5, 3.0, m.dmg * 0.8, def.elem);
                    }
                    self.fx(FxKind::BossNova, m.id, m.x, m.y, m.x, m.y, 3.0);
                    m.windup = 0.4;
                }
                2 => {
                    // 手下を呼ぶ
                    let b = Map::biome_at(m.x, m.y);
                    let table = spawn_table(b);
                    if !table.is_empty() {
                        for _ in 0..(3 + enraged as u32 * 2) {
                            let a = self.rng.range(0.0, std::f32::consts::TAU);
                            let (sx, sy) = (m.x + a.cos() * 3.0, m.y + a.sin() * 3.0);
                            if !self.map.circle_blocked(sx, sy, 0.4) {
                                let k = *self.rng.pick(table);
                                self.spawn_monster(k, sx, sy, m.level.saturating_sub(2).max(1), false);
                                self.fx(FxKind::Portal, m.id, sx, sy, sx, sy, 1.0);
                            }
                        }
                    }
                    m.windup = 0.6;
                }
                _ => {
                    // 相手の足元と周りに予告つきの爆発
                    for k in 0..(3 + enraged as u32 * 2) {
                        let a = k as f32 * 2.1;
                        let r = if k == 0 { 0.0 } else { 2.5 };
                        let (ex, ey) = (tx + a.cos() * r, ty + a.sin() * r);
                        self.events.push((ex, ey, Event::Telegraph { x: ex, y: ey, radius: 1.8, delay: 1.0 }));
                        self.delayed.push((1.0, Delayed::BossSlam { x: ex, y: ey, r: 1.8, strike: Strike::monster(m.id, m.dmg * 1.4, def.elem) }));
                    }
                    m.windup = 0.5;
                }
            }
            return;
        }
        if d < def.attack_range + def.radius + 0.3 {
            if m.cd <= 0.0 {
                m.cd = def.attack_cd / rate;
                let s = Strike::monster(m.id, m.dmg, def.elem);
                self.fx(FxKind::MonsterSlash, m.id, m.x, m.y, tx, ty, 2.0);
                self.monster_hits(tid, s, m.x, m.y);
            }
        } else {
            self.step_monster(m, ux, uy, speed * rate.min(1.2), dt, pos);
        }
    }

    fn step_monster(&mut self, m: &mut Monster, ux: f32, uy: f32, speed: f32, dt: f32, pos: &[(u32, f32, f32, f32)]) {
        let r = m.kind.def().radius;
        // 仲間と重ならないよう押し合う
        let (mut sx, mut sy) = (0.0, 0.0);
        for &(oid, ox, oy, or) in pos {
            if oid == m.id {
                continue;
            }
            let d2 = dist2(m.x, m.y, ox, oy);
            let min = r + or;
            if d2 < min * min && d2 > 0.0001 {
                let d = d2.sqrt();
                sx += (m.x - ox) / d * (min - d);
                sy += (m.y - oy) / d * (min - d);
            }
        }
        let vx = ux * speed * dt + sx * 0.3;
        let vy = uy * speed * dt + sy * 0.3;
        let (nx, ny) = self.map.slide(m.x, m.y, vx, vy, r);
        if Map::is_safe(nx, ny) {
            return;
        }
        // 詰まったら横に逃げる
        if (nx - m.x).abs() + (ny - m.y).abs() < speed * dt * 0.2 {
            let side = if (m.id & 1) == 0 { 1.0 } else { -1.0 };
            let (nx2, ny2) = self.map.slide(m.x, m.y, -uy * side * speed * dt, ux * side * speed * dt, r);
            m.x = nx2;
            m.y = ny2;
        } else {
            m.x = nx;
            m.y = ny;
        }
        m.moving = true;
    }

    fn monster_hits(&mut self, target: u32, s: Strike, _x: f32, _y: f32) {
        if self.players.contains_key(&target) {
            self.damage_player(target, s);
        } else {
            self.damage_minion(target, s);
        }
    }

    fn monster_shoot(&mut self, m: &Monster, tx: f32, ty: f32) {
        let def = m.kind.def();
        let kind = match def.elem {
            Elem::Fire => ProjKind::FireBolt,
            Elem::Lightning => ProjKind::LightningBolt,
            _ => ProjKind::IceBolt,
        };
        let (dx, dy) = (tx - m.x, ty - m.y);
        let d = (dx * dx + dy * dy).sqrt().max(0.01);
        let sp = 8.0;
        let n = if m.elite { 3 } else { 1 };
        let base = dy.atan2(dx);
        for k in 0..n {
            let a = base + (k as f32 - (n - 1) as f32 / 2.0) * 0.25;
            self.enemy_proj(m.id, kind, m.x, m.y, a.cos() * sp, a.sin() * sp, (d / sp + 0.6).min(2.0), m.dmg, def.elem);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn enemy_proj(&mut self, src: u32, kind: ProjKind, x: f32, y: f32, vx: f32, vy: f32, life: f32, dmg: f32, elem: Elem) {
        self.next_proj += 1;
        let id = 0x8000_0000 | self.next_proj;
        self.spawn_proj(Proj {
            id,
            owner: 0,
            src,
            team: Team::Monsters,
            kind,
            x,
            y,
            vx,
            vy,
            life,
            radius: 0.3,
            strike: Strike::monster(src, dmg, elem),
            pierce: false,
            hit: vec![],
            explode: 0.0,
            target: 0,
            burst_at: None,
        });
    }

    fn update_minions(&mut self, dt: f32) {
        let ids: Vec<u32> = self.minions.keys().copied().collect();
        for id in ids {
            let Some(mut m) = self.minions.remove(&id) else { continue };
            m.cd -= dt;
            m.attacking = (m.attacking - dt).max(0.0);
            m.moving = false;
            let Some(owner) = self.players.get(&m.owner) else { continue };
            let (ox, oy, odead) = (owner.x, owner.y, owner.dead);
            if odead {
                self.events.push((m.x, m.y, Event::Died { id, x: m.x, y: m.y, corpse: 0 }));
                continue;
            }
            // 主から遠すぎたらそばへ跳ぶ
            if dist2(m.x, m.y, ox, oy) > 18.0 * 18.0 {
                let (nx, ny) = self.map.nearest_open(ox + 1.0, oy + 1.0);
                m.x = nx;
                m.y = ny;
                m.target = None;
            }
            // 主の近くの敵を狙う
            let t = m.target.and_then(|t| self.monsters.get(&t)).filter(|t| dist2(t.x, t.y, ox, oy) < 11.0 * 11.0).map(|t| (t.id, t.x, t.y, t.kind.def().radius));
            let t = t.or_else(|| {
                self.monsters
                    .values()
                    .filter(|t| dist2(t.x, t.y, ox, oy) < 9.0 * 9.0)
                    .min_by(|a, b| dist2(a.x, a.y, m.x, m.y).partial_cmp(&dist2(b.x, b.y, m.x, m.y)).unwrap())
                    .map(|t| (t.id, t.x, t.y, t.kind.def().radius))
            });
            m.target = t.map(|t| t.0);
            let speed = if m.kind == MinionId::Golem { 4.5 } else { 5.6 };
            let (gx, gy, reach) = match t {
                Some((_, tx, ty, tr)) => (tx, ty, 0.9 + tr),
                None => {
                    let k = (id % 7) as f32;
                    (ox + (k * 0.9).cos() * 1.8, oy + (k * 0.9).sin() * 1.8, 0.3)
                }
            };
            let (dx, dy) = (gx - m.x, gy - m.y);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 0.01 {
                m.face = dy.atan2(dx);
            }
            if d > reach {
                let step = (speed * dt).min(d - reach);
                let (nx, ny) = self.map.slide(m.x, m.y, dx / d * step, dy / d * step, 0.35);
                m.x = nx;
                m.y = ny;
                m.moving = true;
            } else if let Some((tid, _, _, _)) = t
                && m.cd <= 0.0
            {
                m.cd = if m.kind == MinionId::Golem { 1.1 } else { 0.8 };
                m.attacking = 0.3;
                let s = Strike {
                    owner: m.owner,
                    src: id,
                    min: m.dmg * 0.85,
                    max: m.dmg * 1.15,
                    elem: Elem::Phys,
                    crit_chance: 0.05,
                    crit_multi: 1.5,
                    stun: 0.0,
                    freeze: 0.0,
                    knock: if m.kind == MinionId::Golem { 1.5 } else { 0.4 },
                    leech: 0.0,
                    on_hit: 0.0,
                    heal_owner: if m.kind == MinionId::Golem { 0.03 } else { 0.0 },
                };
                self.damage_monster(tid, s);
            }
            self.minions.insert(id, m);
        }
    }

    fn update_projs(&mut self, dt: f32) {
        let mut projs = std::mem::take(&mut self.projs);
        let mut spawned: Vec<Proj> = Vec::new();
        projs.retain_mut(|p| {
            // 追いかける弾
            if p.kind == ProjKind::BoneSpirit {
                if p.target == 0 || !self.monsters.contains_key(&p.target) {
                    p.target = self.nearest_monster(p.x, p.y, 8.0, &[]).unwrap_or(0);
                }
                if let Some(t) = self.monsters.get(&p.target) {
                    let (dx, dy) = (t.x - p.x, t.y - p.y);
                    let d = (dx * dx + dy * dy).sqrt().max(0.01);
                    let sp = (p.vx * p.vx + p.vy * p.vy).sqrt().max(1.0) + 6.0 * dt;
                    p.vx += (dx / d * sp - p.vx) * (6.0 * dt).min(1.0);
                    p.vy += (dy / d * sp - p.vy) * (6.0 * dt).min(1.0);
                }
            }
            let steps = 3;
            let mut end = false;
            for _ in 0..steps {
                let sdt = dt / steps as f32;
                // 罠は投げた所で止まる
                if p.kind == ProjKind::Trap
                    && let Some((bx, by)) = p.burst_at
                    && dist2(p.x, p.y, bx, by) < 0.3 * 0.3
                {
                    p.vx = 0.0;
                    p.vy = 0.0;
                }
                p.x += p.vx * sdt;
                p.y += p.vy * sdt;
                if p.kind != ProjKind::Trap && self.map.get(p.x.floor() as i32, p.y.floor() as i32).blocks_shot() {
                    end = true;
                    break;
                }
                if p.kind == ProjKind::Trap {
                    if p.vx == 0.0 && !self.targets_in(Team::Players, p.x, p.y, p.radius).is_empty() {
                        end = true;
                        break;
                    }
                    continue;
                }
                // 当たり
                let ts = self.targets_in(p.team, p.x, p.y, p.radius);
                let mut stop = false;
                for (tid, _, _, _) in ts {
                    if p.hit.contains(&tid) {
                        continue;
                    }
                    p.hit.push(tid);
                    if p.explode <= 0.0 {
                        self.damage_any(p.team, tid, p.strike);
                    }
                    if !p.pierce {
                        stop = true;
                        break;
                    }
                }
                if stop {
                    end = true;
                    break;
                }
            }
            p.life -= dt;
            if p.life <= 0.0 {
                end = true;
            }
            if end {
                self.events.push((p.x, p.y, Event::ProjEnd { id: p.id, x: p.x, y: p.y }));
                if p.explode > 0.0 {
                    let fx = if p.kind == ProjKind::Trap { FxKind::Explosion } else if p.kind == ProjKind::BoneSpirit { FxKind::BoneBurst } else { FxKind::Explosion };
                    self.fx(fx, p.owner, p.x, p.y, p.x, p.y, p.explode);
                    self.hit_circle(p.team, p.x, p.y, p.explode, Strike { knock: 1.5, ..p.strike });
                    if p.kind == ProjKind::Trap {
                        // 小爆発が続く
                        for k in 0..4 {
                            let a = k as f32 * 1.7 + p.x;
                            let (sx, sy) = (p.x + a.cos() * 1.8, p.y + a.sin() * 1.8);
                            self.delayed.push((
                                0.12 + 0.08 * k as f32,
                                Delayed::Boom { team: Team::Players, x: sx, y: sy, r: 1.3, strike: Strike { min: p.strike.min * 0.4, max: p.strike.max * 0.4, ..p.strike }, fx: FxKind::SmallExplosion },
                            ));
                        }
                    }
                }
                if p.kind == ProjKind::TornadoArrow {
                    let n = 6 + (self.players.get(&p.owner).map(|o| o.stats.get(Stat::ExtraProjectiles)).unwrap_or(0.0).max(0.0) as u32) * 2;
                    for k in 0..n {
                        let a = k as f32 / n as f32 * std::f32::consts::TAU + 0.3;
                        let id = p.id ^ (0x100 + k * 0x10) as u32;
                        spawned.push(Proj {
                            id,
                            owner: p.owner,
                            src: p.src,
                            team: p.team,
                            kind: ProjKind::Arrow,
                            x: p.x,
                            y: p.y,
                            vx: a.cos() * 15.0,
                            vy: a.sin() * 15.0,
                            life: 0.55,
                            radius: 0.32,
                            strike: Strike { min: p.strike.min * 0.6, max: p.strike.max * 0.6, ..p.strike },
                            pierce: false,
                            hit: p.hit.clone(),
                            explode: 0.0,
                            target: 0,
                            burst_at: None,
                        });
                    }
                }
                return false;
            }
            true
        });
        self.projs = projs;
        for p in spawned {
            self.spawn_proj(p);
        }
    }

    fn update_grounds(&mut self, dt: f32) {
        let mut gs = std::mem::take(&mut self.grounds);
        gs.retain_mut(|g| {
            g.time -= dt;
            g.tick -= dt;
            if g.tick <= 0.0 {
                g.tick += g.every;
                let s = g.strike;
                let _ = g.owner;
                self.hit_circle(g.team, g.x, g.y, g.radius, s);
            }
            g.time > 0.0
        });
        gs.append(&mut self.grounds);
        self.grounds = gs;
    }

    fn update_delayed(&mut self, dt: f32) {
        let mut ready = Vec::new();
        self.delayed.retain_mut(|(t, d)| {
            *t -= dt;
            if *t <= 0.0 {
                ready.push(std::mem::replace(d, Delayed::Boom { team: Team::Players, x: 0.0, y: 0.0, r: 0.0, strike: Strike::monster(0, 0.0, Elem::Phys), fx: FxKind::Explosion }));
                false
            } else {
                true
            }
        });
        for d in ready {
            match d {
                Delayed::LeapLand { pid, x, y, strike, r } => {
                    if let Some(p) = self.players.get_mut(&pid) {
                        p.x = x;
                        p.y = y;
                        self.fx(FxKind::LeapLand, pid, x, y, x, y, r);
                        self.hit_circle(Team::Players, x, y, r, strike);
                    }
                }
                Delayed::Boom { team, x, y, r, strike, fx } => {
                    if r > 0.0 {
                        self.fx(fx, strike.owner, x, y, x, y, r);
                        self.hit_circle(team, x, y, r, strike);
                    }
                }
                Delayed::Meteor { pid, x, y, r, strike } => {
                    self.fx(FxKind::MeteorImpact, pid, x, y, x, y, r);
                    self.hit_circle(Team::Players, x, y, r, strike);
                    let burn = Strike { min: strike.min * 0.08, max: strike.max * 0.08, knock: 0.0, stun: 0.0, ..strike };
                    self.grounds.push(Ground { owner: pid, team: Team::Players, x, y, radius: r * 0.8, time: 3.0, tick: 0.25, every: 0.25, strike: burn });
                    self.events.push((x, y, Event::Ground { x, y, radius: r * 0.8, time: 3.0, elem: Elem::Fire }));
                }
                Delayed::BossSlam { x, y, r, strike } => {
                    self.fx(FxKind::BossSlam, strike.src, x, y, x, y, r);
                    self.hit_circle(Team::Monsters, x, y, r, strike);
                }
            }
        }
    }

    fn update_misc(&mut self, dt: f32) {
        let mut gone = Vec::new();
        self.corpses.retain_mut(|c| {
            c.ttl -= dt;
            if c.ttl <= 0.0 {
                gone.push((c.x, c.y, c.id));
            }
            c.ttl > 0.0
        });
        for (x, y, id) in gone {
            self.events.push((x, y, Event::CorpseGone { corpse: id }));
        }
        let mut gone = Vec::new();
        self.loot.retain_mut(|l| {
            l.ttl -= dt;
            if l.ttl <= 0.0 {
                gone.push((l.x, l.y, l.id));
            }
            l.ttl > 0.0
        });
        for (x, y, id) in gone {
            self.events.push((x, y, Event::LootGone { id, by: 0 }));
        }
    }

    /// 送り箱へ、近くの様子と出来事を詰める。
    fn flush(&mut self) {
        let events = std::mem::take(&mut self.events);
        let global = std::mem::take(&mut self.global);
        let mut ents_all: Vec<EntState> = Vec::with_capacity(self.monsters.len() + self.players.len() + self.minions.len());
        for p in self.players.values() {
            let mut f = 0;
            if p.moving {
                f |= flags::MOVING;
            }
            if p.attacking > 0.0 {
                f |= flags::ATTACKING;
            }
            if p.dead {
                f |= flags::DEAD;
            }
            if p.invuln > 0.0 {
                f |= flags::INVULN;
            }
            if p.warcry > 0.0 {
                f |= flags::BUFFED;
            }
            ents_all.push(EntState {
                id: p.id,
                kind: EntKind::Player(p.sheet.class),
                x: p.x,
                y: p.y,
                face: face_to_u8(p.face),
                hp: ((p.life / p.stats.max_life().max(1.0)).clamp(0.0, 1.0) * 255.0) as u8,
                flags: f,
                level: p.sheet.level.min(255) as u8,
            });
        }
        for m in self.monsters.values() {
            let mut f = 0;
            if m.moving || m.charge > 0.0 {
                f |= flags::MOVING;
            }
            if m.windup > 0.0 {
                f |= flags::WINDUP;
            }
            if m.frozen > 0.0 {
                f |= flags::FROZEN;
            }
            if m.elite {
                f |= flags::ELITE;
            }
            if m.charge > 0.0 {
                f |= flags::ATTACKING;
            }
            ents_all.push(EntState {
                id: m.id,
                kind: EntKind::Monster(m.kind),
                x: m.x,
                y: m.y,
                face: face_to_u8(m.face),
                hp: ((m.hp / m.max_hp).clamp(0.0, 1.0) * 255.0).ceil() as u8,
                flags: f,
                level: m.level.min(255) as u8,
            });
        }
        for m in self.minions.values() {
            let mut f = 0;
            if m.moving {
                f |= flags::MOVING;
            }
            if m.attacking > 0.0 {
                f |= flags::ATTACKING;
            }
            ents_all.push(EntState {
                id: m.id,
                kind: EntKind::Minion(m.kind),
                x: m.x,
                y: m.y,
                face: face_to_u8(m.face),
                hp: ((m.hp / m.max_hp).clamp(0.0, 1.0) * 255.0) as u8,
                flags: f,
                level: 0,
            });
        }
        let tick = self.tick;
        for p in self.players.values_mut() {
            let near = |x: f32, y: f32| dist2(x, y, p.x, p.y) < AOI * AOI;
            let ents: Vec<EntState> = ents_all.iter().filter(|e| near(e.x, e.y)).copied().collect();
            p.out.push(S2C::Snapshot { tick, ents });
            p.out.push(S2C::Vitals { life: p.life, mana: p.mana });
            let mut evs: Vec<Event> = global.clone();
            evs.extend(events.iter().filter(|(x, y, _)| near(*x, *y)).map(|(_, _, e)| e.clone()));
            if !evs.is_empty() {
                p.out.push(S2C::Events(evs));
            }
            if p.sheet_dirty {
                p.sheet_dirty = false;
                p.sheet.life = p.life;
                p.sheet.mana = p.mana;
                p.out.push(S2C::Sheet(Box::new(p.sheet.clone())));
            }
        }
    }

    /// 各プレイヤーへ送るメッセージを取り出す。
    pub fn take_outgoing(&mut self) -> Vec<(u32, Vec<S2C>)> {
        self.players.values_mut().filter(|p| !p.out.is_empty()).map(|p| (p.id, std::mem::take(&mut p.out))).collect()
    }

    /// 自分の今のライフとマナ（Sheet を毎回送らずに済むよう、スナップショットとは別に知らせる用）。
    pub fn vitals(&self, id: u32) -> Option<(f32, f32)> {
        self.players.get(&id).map(|p| (p.life, p.mana))
    }
}

/// レベルに届いた技をランク 1 で覚え、空いた枠に入れる。
fn unlock_skills(s: &mut Sheet) {
    for &sk in s.class.skills() {
        if sk.def().unlock <= s.level && s.rank(sk) == 0 {
            s.ranks.push((sk, 1));
            if let Some(slot) = s.slots.iter_mut().find(|x| x.is_none()) {
                *slot = Some(sk);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(name: &str, class: ClassId) -> C2S {
        C2S::Hello { version: PROTOCOL_VERSION, name: name.into(), class, secret: 1 }
    }

    #[test]
    fn join_and_get_welcome() {
        let mut w = World::new(1, Box::new(NoStore));
        let id = w.join(&hello("ネクロ", ClassId::Necromancer)).unwrap();
        w.tick();
        let out = w.take_outgoing();
        let msgs = &out.iter().find(|o| o.0 == id).unwrap().1;
        assert!(matches!(msgs[0], S2C::Welcome { .. }));
        assert!(msgs.iter().any(|m| matches!(m, S2C::Snapshot { .. })));
    }

    #[test]
    fn same_name_twice_is_rejected() {
        let mut w = World::new(1, Box::new(NoStore));
        w.join(&hello("A", ClassId::Warrior)).unwrap();
        assert!(w.join(&hello("A", ClassId::Warrior)).is_err());
    }

    #[test]
    fn monsters_spawn_outside_town_and_die_to_skills() {
        let mut w = World::new(3, Box::new(NoStore));
        let id = w.join(&hello("R", ClassId::Sorceress)).unwrap();
        let (cx, cy) = Map::center();
        // 町の外へ
        let (x, y) = w.map.nearest_open(cx + 25.0, cy);
        {
            let p = w.players.get_mut(&id).unwrap();
            p.x = x;
            p.y = y;
        }
        for _ in 0..40 {
            w.tick();
        }
        assert!(!w.monsters.is_empty(), "敵が出ない");
        // 目の前に 1 体出して、火の玉を撃ち続ける
        let (mx, my) = w.map.nearest_open(x + 3.0, y);
        let t = w.spawn_monster(MonsterId::Slime, mx, my, 1, false);
        let mut killed = false;
        for _ in 0..200 {
            let Some(m) = w.monsters.get(&t) else {
                killed = true;
                break;
            };
            let (tx, ty) = (m.x, m.y);
            {
                let p = w.players.get_mut(&id).unwrap();
                p.mana = 999.0;
                p.life = 999.0;
                p.lock = 0.0;
                p.x = x;
                p.y = y;
            }
            w.handle(id, C2S::Cast { seq: 1, skill: SkillId::Fireball, x, y, tx, ty });
            w.tick();
            w.tick();
        }
        assert!(killed);
        assert!(!w.corpses.is_empty());
    }

    #[test]
    fn necromancer_raises_from_corpses() {
        let mut w = World::new(3, Box::new(NoStore));
        let id = w.join(&hello("N", ClassId::Necromancer)).unwrap();
        let (cx, cy) = Map::center();
        let (x, y) = w.map.nearest_open(cx + 25.0, cy);
        {
            let p = w.players.get_mut(&id).unwrap();
            p.x = x;
            p.y = y;
        }
        w.corpses.push(Corpse { id: 999, x: x + 1.0, y, max_life: 50.0, ttl: 10.0 });
        w.handle(id, C2S::Cast { seq: 1, skill: SkillId::RaiseSkeleton, x, y, tx: x + 1.0, ty: y });
        assert_eq!(w.minions.len(), 1);
        assert!(w.corpses.is_empty());
    }

    #[test]
    fn allocate_passive_changes_stats() {
        let mut w = World::new(3, Box::new(NoStore));
        let id = w.join(&hello("W", ClassId::Warrior)).unwrap();
        w.give_xp(id, 10_000);
        let before = w.players[&id].stats.clone();
        let start = w.tree.start_of(ClassId::Warrior);
        let n = w.tree.neighbors(start).next().unwrap();
        w.handle(id, C2S::Allocate { node: n });
        assert_ne!(before, w.players[&id].stats);
        assert!(w.players[&id].sheet.level > 1);
    }
}
