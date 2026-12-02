//! パッシブスキルツリー（PoE 風）。4 つの職業が同じ大きな木を分け合い、
//! それぞれ自分の場所から伸ばしていく。木はコードから決まった形に作る。

use crate::data::ClassId;
use crate::stats::{Mod, Stat};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeKind {
    Start(ClassId),
    Minor,
    Notable,
    Keystone,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: u16,
    pub kind: NodeKind,
    pub name: &'static str,
    pub mods: Vec<Mod>,
    /// 木の画面での位置（単位なし、中心が 0,0）
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub edges: Vec<(u16, u16)>,
}

struct Theme {
    minors: [(Stat, f32, &'static str); 4],
    notables: [(&'static str, [Mod; 2]); 3],
    keystone: (&'static str, [Mod; 3]),
}

fn theme(c: ClassId) -> Theme {
    use Stat::*;
    match c {
        ClassId::Warrior => Theme {
            minors: [(Life, 12.0, "体力"), (MeleeDamage, 8.0, "剛腕"), (Armor, 20.0, "鉄皮"), (AttackSpeed, 4.0, "連撃")],
            notables: [
                ("不屈", [Mod::new(LifePct, 12.0), Mod::new(LifeRegen, 3.0)]),
                ("断罪の刃", [Mod::new(MeleeDamage, 22.0), Mod::new(CritMulti, 20.0)]),
                ("大地の震え", [Mod::new(Area, 18.0), Mod::new(PhysDamage, 15.0)]),
            ],
            keystone: ("血の渇き", [Mod::new(LifeLeech, 3.0), Mod::new(LifeOnHit, 4.0), Mod::new(DamageTaken, 8.0)]),
        },
        ClassId::Ranger => Theme {
            minors: [(ProjDamage, 8.0, "射手"), (MoveSpeed, 3.0, "疾風"), (CritChance, 1.5, "鷹の目"), (AttackSpeed, 4.0, "早撃ち")],
            notables: [
                ("散弾の極意", [Mod::new(ExtraProjectiles, 1.0), Mod::new(ProjDamage, 10.0)]),
                ("急所狙い", [Mod::new(CritChance, 5.0), Mod::new(CritMulti, 30.0)]),
                ("風の申し子", [Mod::new(MoveSpeed, 8.0), Mod::new(AttackSpeed, 8.0)]),
            ],
            keystone: ("矢の嵐", [Mod::new(ExtraProjectiles, 2.0), Mod::new(AttackSpeed, 10.0), Mod::new(Damage, -10.0)]),
        },
        ClassId::Sorceress => Theme {
            minors: [(SpellDamage, 8.0, "魔力"), (Mana, 10.0, "瞑想"), (CastSpeed, 4.0, "高速詠唱"), (CritChance, 1.5, "閃き")],
            notables: [
                ("業火", [Mod::new(FireDamage, 25.0), Mod::new(Area, 10.0)]),
                ("永久凍土", [Mod::new(ColdDamage, 25.0), Mod::new(Cdr, 8.0)]),
                ("雷神の怒り", [Mod::new(LightningDamage, 25.0), Mod::new(CastSpeed, 8.0)]),
            ],
            keystone: ("元素の奔流", [Mod::new(SpellDamage, 30.0), Mod::new(ManaRegen, 6.0), Mod::new(LifePct, -10.0)]),
        },
        ClassId::Necromancer => Theme {
            minors: [(MinionDamage, 10.0, "死霊術"), (MinionLife, 10.0, "屍の守り"), (SpellDamage, 6.0, "呪言"), (Mana, 8.0, "冥府の泉")],
            notables: [
                ("骨の軍勢", [Mod::new(MaxMinions, 2.0), Mod::new(MinionLife, 15.0)]),
                ("死者の怒り", [Mod::new(MinionDamage, 30.0), Mod::new(AttackSpeed, 5.0)]),
                ("骨の嵐", [Mod::new(ExtraProjectiles, 1.0), Mod::new(SpellDamage, 15.0)]),
            ],
            keystone: ("死者の王", [Mod::new(MaxMinions, 3.0), Mod::new(MinionDamage, 25.0), Mod::new(SpellDamage, -15.0)]),
        },
    }
}

/// 職業どうしの間にある共通の点。
const BRIDGE: [(Stat, f32, &str); 4] =
    [(Stat::Damage, 6.0, "力"), (Stat::Life, 10.0, "生命"), (Stat::CritChance, 1.0, "幸運"), (Stat::Area, 5.0, "広がり")];

impl Tree {
    pub fn build() -> Tree {
        let mut nodes: Vec<Node> = Vec::new();
        let mut edges = Vec::new();
        let add = |nodes: &mut Vec<Node>, kind, name, mods: Vec<Mod>, x: f32, y: f32| -> u16 {
            let id = nodes.len() as u16;
            nodes.push(Node { id, kind, name, mods, x, y });
            id
        };
        // 真ん中の輪（どの職業も遠回りすれば届く）
        let hub = add(&mut nodes, NodeKind::Notable, "調和", vec![Mod::new(Stat::Damage, 10.0), Mod::new(Stat::LifePct, 6.0)], 0.0, 0.0);
        let mut inner_ring = Vec::new();
        let mut outer_tips = Vec::new();
        for (ci, class) in ClassId::ALL.iter().enumerate() {
            let t = theme(*class);
            // 職業は 4 隅（斜め）に置く
            let a = std::f32::consts::FRAC_PI_4 + ci as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::PI;
            let (ux, uy) = (a.cos(), a.sin());
            let (px, py) = (-uy, ux); // 横向き
            let start = add(&mut nodes, NodeKind::Start(*class), class.name_ja(), vec![], ux * 6.0, uy * 6.0);
            // 中心へ向かう道
            let mut prev = start;
            for k in 0..3 {
                let r = 4.8 - k as f32 * 1.3;
                let (s, v, n) = BRIDGE[k % 4];
                let id = add(&mut nodes, NodeKind::Minor, n, vec![Mod::new(s, v)], ux * r, uy * r);
                edges.push((prev, id));
                prev = id;
            }
            inner_ring.push(prev);
            edges.push((prev, hub));
            // 外側に伸びる 3 本の枝。それぞれ小さい点 3 つと大きい点 1 つ
            for b in 0..3 {
                let spread = (b as f32 - 1.0) * 0.55;
                let (dx, dy) = (ux + px * spread, uy + py * spread);
                let len = (dx * dx + dy * dy).sqrt();
                let (dx, dy) = (dx / len, dy / len);
                let mut prev = start;
                for k in 0..3 {
                    let r = 7.2 + k as f32 * 1.2;
                    let (s, v, n) = t.minors[(b + k) % 4];
                    let id = add(&mut nodes, NodeKind::Minor, n, vec![Mod::new(s, v)], dx * r, dy * r);
                    edges.push((prev, id));
                    prev = id;
                }
                let (n, m) = &t.notables[b];
                let r = 11.0;
                let id = add(&mut nodes, NodeKind::Notable, n, m.to_vec(), dx * r, dy * r);
                edges.push((prev, id));
                if b == 1 {
                    // 真ん中の枝の先に要の点
                    let (n, m) = &t.keystone;
                    let k = add(&mut nodes, NodeKind::Keystone, n, m.to_vec(), dx * 13.0, dy * 13.0);
                    edges.push((id, k));
                } else {
                    outer_tips.push((ci, b, id, dx * r, dy * r));
                }
            }
        }
        // 内側の輪をつなぐ
        for i in 0..inner_ring.len() {
            let a = inner_ring[i];
            let b = inner_ring[(i + 1) % inner_ring.len()];
            edges.push((a, b));
        }
        // 隣の職業の外の枝どうしを、小さい点 2 つでつなぐ
        for ci in 0..4 {
            let a = outer_tips.iter().find(|t| t.0 == ci && t.1 == 2).unwrap();
            let b = outer_tips.iter().find(|t| t.0 == (ci + 1) % 4 && t.1 == 0).unwrap();
            let mut prev = a.2;
            for k in 1..=2 {
                let f = k as f32 / 3.0;
                let mx = a.3 + (b.3 - a.3) * f;
                let my = a.4 + (b.4 - a.4) * f;
                // 外へ少しふくらませる
                let l = (mx * mx + my * my).sqrt();
                let (s, v, n) = BRIDGE[(ci + k) % 4];
                let id = add(&mut nodes, NodeKind::Minor, n, vec![Mod::new(s, v * 1.5)], mx / l * 11.5, my / l * 11.5);
                edges.push((prev, id));
                prev = id;
            }
            edges.push((prev, b.2));
        }
        Tree { nodes, edges }
    }

    pub fn start_of(&self, c: ClassId) -> u16 {
        self.nodes.iter().find(|n| n.kind == NodeKind::Start(c)).unwrap().id
    }

    pub fn neighbors(&self, id: u16) -> impl Iterator<Item = u16> + '_ {
        self.edges.iter().filter_map(move |&(a, b)| {
            if a == id {
                Some(b)
            } else if b == id {
                Some(a)
            } else {
                None
            }
        })
    }

    /// `id` を取れるか（取った点のどれかとつながっていて、まだ取っていない）。
    pub fn can_allocate(&self, allocated: &[u16], id: u16) -> bool {
        if allocated.contains(&id) || id as usize >= self.nodes.len() {
            return false;
        }
        if matches!(self.nodes[id as usize].kind, NodeKind::Start(_)) {
            return false;
        }
        self.neighbors(id).any(|n| allocated.contains(&n))
    }

    pub fn mods_of(&self, allocated: &[u16]) -> Vec<Mod> {
        allocated.iter().filter_map(|&i| self.nodes.get(i as usize)).flat_map(|n| n.mods.iter().copied()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_node_reachable_from_every_start() {
        let t = Tree::build();
        for c in ClassId::ALL {
            let mut seen = vec![t.start_of(c)];
            let mut i = 0;
            while i < seen.len() {
                let n = seen[i];
                for m in t.neighbors(n) {
                    if !seen.contains(&m) {
                        seen.push(m);
                    }
                }
                i += 1;
            }
            // はじまりの点はほかの職業のもの以外すべて届く
            assert_eq!(seen.len(), t.nodes.len());
        }
    }

    #[test]
    fn allocate_needs_connection() {
        let t = Tree::build();
        let s = t.start_of(ClassId::Necromancer);
        let n = t.neighbors(s).next().unwrap();
        assert!(t.can_allocate(&[s], n));
        assert!(!t.can_allocate(&[s], 0));
    }
}
