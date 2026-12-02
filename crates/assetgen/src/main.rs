//! 素材を組み立てる: `assets_src/`（tools/fetch_assets.py が落としたもの）→ `assets/`
//!
//! - LPC のレイヤーを重ねてキャラクターの絵を作る（肌と布の色を塗り替える）
//! - モンスター・地形・効果音・曲・文字を選んで写す
//! - assets/CREDITS.md に作者とライセンスを書く
//!
//! 使い方: `cargo run -p wrd-assetgen --release`

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

struct Img {
    w: u32,
    h: u32,
    px: Vec<[u8; 4]>,
}

fn load_png(p: &Path) -> Img {
    let f = fs::File::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    let (w, h) = (info.width, info.height);
    let ch = info.color_type.samples();
    let mut px = Vec::with_capacity((w * h) as usize);
    for i in 0..(w * h) as usize {
        let s = &buf[i * ch..i * ch + ch];
        px.push(match ch {
            4 => [s[0], s[1], s[2], s[3]],
            3 => [s[0], s[1], s[2], 255],
            2 => [s[0], s[0], s[0], s[1]],
            _ => [s[0], s[0], s[0], 255],
        });
    }
    Img { w, h, px }
}

fn save_png(p: &Path, img: &Img) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let f = fs::File::create(p).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.w, img.h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    let mut w = enc.write_header().unwrap();
    let data: Vec<u8> = img.px.iter().flat_map(|p| *p).collect();
    w.write_image_data(&data).unwrap();
}

/// 上に重ねる（ふつうのアルファ合成）。
fn over(dst: &mut [u8; 4], s: [u8; 4]) {
    let sa = s[3] as f32 / 255.0;
    if sa <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    for i in 0..3 {
        let c = (s[i] as f32 * sa + dst[i] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
        dst[i] = c.round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (oa * 255.0).round() as u8;
}

fn hex(s: &str) -> [u8; 3] {
    let s = s.trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0);
    [v(0), v(2), v(4)]
}

type Palettes = BTreeMap<String, Vec<[u8; 3]>>;

fn load_palettes(p: &Path) -> Palettes {
    let v: Value = serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap();
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, arr)| (k.clone(), arr.as_array().unwrap().iter().map(|c| hex(c.as_str().unwrap())).collect()))
        .collect()
}

/// 絵の中で一番よく使われている色の段（ramp）を探し、`to` の段へ塗り替える。
fn recolor(img: &mut Img, pals: &Palettes, to: &str) {
    let Some(target) = pals.get(to) else {
        eprintln!("  色が無い: {to}");
        return;
    };
    let mut best: Option<(&String, usize)> = None;
    for (name, ramp) in pals {
        if name == "source" {
            continue;
        }
        let n = img.px.iter().filter(|p| p[3] > 0 && ramp.contains(&[p[0], p[1], p[2]])).count();
        if best.is_none_or(|b| n > b.1) {
            best = Some((name, n));
        }
    }
    let Some((from, n)) = best else { return };
    if n == 0 || from == to {
        return;
    }
    let from = &pals[from];
    let map: HashMap<[u8; 3], [u8; 3]> = from.iter().zip(target.iter()).map(|(a, b)| (*a, *b)).collect();
    for p in img.px.iter_mut() {
        if let Some(c) = map.get(&[p[0], p[1], p[2]]) {
            p[0] = c[0];
            p[1] = c[1];
            p[2] = c[2];
        }
    }
}

fn compose_characters(src: &Path, out: &Path, manifest: &Value) {
    let body_pals = load_palettes(&src.join("lpc/tools/palettes/ulpc-body-palettes.json"));
    let cloth_pals = load_palettes(&src.join("lpc/tools/palettes/ulpc-cloth-palettes.json"));
    let chars = manifest["characters"].as_object().unwrap();
    for (name, c) in chars {
        let skin = c["skin"].as_str().unwrap();
        for (anim, a) in c["anims"].as_object().unwrap() {
            let frames = a["frames"].as_u64().unwrap() as u32;
            let size = a["size"].as_u64().unwrap() as u32;
            let rows = a["rows"].as_u64().unwrap() as u32;
            let mut img = Img { w: frames * size, h: rows * size, px: vec![[0; 4]; (frames * size * rows * size) as usize] };
            for l in a["layers"].as_array().unwrap() {
                let mut layer = load_png(&src.join(l["file"].as_str().unwrap()));
                if l["skin"].as_bool().unwrap_or(false) && skin != "light" {
                    recolor(&mut layer, &body_pals, skin);
                }
                if let Some(rc) = l["recolor"].as_str() {
                    recolor(&mut layer, &cloth_pals, rc);
                }
                let off = l["offset"].as_u64().unwrap() as u32;
                let lsize = if off > 0 { 64 } else { size };
                for row in 0..rows {
                    for f in 0..frames {
                        for y in 0..lsize {
                            let sy = row * lsize + y;
                            if sy >= layer.h {
                                break;
                            }
                            for x in 0..lsize {
                                let sx = f * lsize + x;
                                if sx >= layer.w {
                                    break;
                                }
                                let s = layer.px[(sy * layer.w + sx) as usize];
                                let dx = f * size + off + x;
                                let dy = row * size + off + y;
                                let d = &mut img.px[(dy * img.w + dx) as usize];
                                over(d, s);
                            }
                        }
                    }
                }
            }
            let p = out.join(format!("chars/{name}/{anim}.png"));
            save_png(&p, &img);
        }
        println!("  キャラクター {name}");
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(from, to).unwrap_or_else(|e| panic!("{} → {}: {e}", from.display(), to.display()));
}

/// 効果音: ゲームの中の名前 → 元のファイル（いくつかあれば毎回ランダムに選ぶ）。
fn sounds() -> Vec<(&'static str, Vec<&'static str>)> {
    const J: &str = "sfx/512_sfx/The Essential Retro Video Game Sound Effects Collection [512 sounds] By Juhani Junkala";
    let j = |p: &str| -> &'static str { Box::leak(format!("{J}/{p}").into_boxed_str()) };
    vec![
        ("swing", vec!["sfx/80-CC0-RPG-SFX/blade_01.ogg", "sfx/80-CC0-RPG-SFX/blade_02.ogg", "sfx/80-CC0-RPG-SFX/blade_03.ogg"]),
        ("swing_heavy", vec![j("Weapons/Melee/sfx_wpn_sword1.wav"), j("Weapons/Melee/sfx_wpn_sword2.wav"), j("Weapons/Melee/sfx_wpn_sword3.wav")]),
        ("hit", vec!["sfx/100-CC0-SFX/hit_01.ogg", "sfx/100-CC0-SFX/hit_02.ogg", "sfx/100-CC0-SFX/hit_03.ogg", "sfx/100-CC0-SFX/hit_04.ogg"]),
        ("hit_punch", vec![j("Weapons/Melee/sfx_wpn_punch1.wav"), j("Weapons/Melee/sfx_wpn_punch2.wav"), j("Weapons/Melee/sfx_wpn_punch3.wav"), j("Weapons/Melee/sfx_wpn_punch4.wav")]),
        ("hit_metal", vec!["sfx/100-CC0-SFX/metal_01.ogg", "sfx/100-CC0-SFX/metal_03.ogg", "sfx/100-CC0-SFX/metal_05.ogg", "sfx/100-CC0-SFX/metal_07.ogg"]),
        ("crit", vec![j("General Sounds/Impacts/sfx_sounds_impact1.wav"), j("General Sounds/Impacts/sfx_sounds_impact5.wav"), j("General Sounds/Impacts/sfx_sounds_impact9.wav")]),
        ("player_hurt", vec![j("General Sounds/Simple Damage Sounds/sfx_damage_hit1.wav"), j("General Sounds/Simple Damage Sounds/sfx_damage_hit2.wav"), j("General Sounds/Simple Damage Sounds/sfx_damage_hit3.wav")]),
        ("explosion", vec![j("Explosions/Medium Length/sfx_exp_medium1.wav"), j("Explosions/Medium Length/sfx_exp_medium4.wav"), j("Explosions/Medium Length/sfx_exp_medium8.wav")]),
        ("explosion_small", vec![j("Explosions/Short/sfx_exp_short_hard1.wav"), j("Explosions/Short/sfx_exp_short_hard5.wav"), j("Explosions/Short/sfx_exp_short_hard9.wav")]),
        ("explosion_big", vec![j("Explosions/Long/sfx_exp_long1.wav"), j("Explosions/Long/sfx_exp_long4.wav"), "sfx/100-CC0-SFX/explosion.ogg"]),
        ("fire_cast", vec!["sfx/80-CC0-RPG-SFX/spell_fire_01.ogg", "sfx/80-CC0-RPG-SFX/spell_fire_03.ogg", "sfx/80-CC0-RPG-SFX/spell_fire_05.ogg"]),
        ("fire_loop", vec!["sfx/80-CC0-RPG-SFX/spell_fire_07.ogg"]),
        ("spell", vec!["sfx/80-CC0-RPG-SFX/spell_01.ogg", "sfx/80-CC0-RPG-SFX/spell_02.ogg"]),
        ("lightning", vec![j("Weapons/Lasers/sfx_wpn_laser6.wav"), j("Weapons/Lasers/sfx_wpn_laser8.wav"), j("General Sounds/Neutral Sounds/sfx_sound_vaporizing.wav")]),
        ("ice", vec!["sfx/100-CC0-SFX/glass_01.ogg", "sfx/100-CC0-SFX/glass_02.ogg", "sfx/100-CC0-SFX/glass_03.ogg", "sfx/100-CC0-SFX/glass_04.ogg"]),
        ("bone", vec!["sfx/100-CC0-SFX/wooden_01.ogg", "sfx/100-CC0-SFX/wooden_02.ogg", "sfx/100-CC0-SFX/wooden_03.ogg"]),
        ("bone_cast", vec!["sfx/80-CC0-RPG-SFX/stones_01.ogg", "sfx/80-CC0-RPG-SFX/stones_02.ogg", "sfx/80-CC0-RPG-SFX/stones_03.ogg"]),
        ("arrow", vec![j("Weapons/Single Shot Sounds/sfx_weapon_singleshot1.wav"), j("Weapons/Single Shot Sounds/sfx_weapon_singleshot2.wav")]),
        ("bow", vec!["sfx/RPGsounds_Kenney/OGG/drawKnife1.ogg", "sfx/RPGsounds_Kenney/OGG/drawKnife2.ogg", "sfx/RPGsounds_Kenney/OGG/drawKnife3.ogg"]),
        ("slam", vec!["sfx/100-CC0-SFX/slam_01.ogg", "sfx/100-CC0-SFX/slam_03.ogg", "sfx/100-CC0-SFX/slam_05.ogg"]),
        ("warcry", vec!["sfx/80-CC0-RPG-SFX/creature_roar_01.ogg"]),
        ("summon", vec!["sfx/100-CC0-SFX/weird_01.ogg", "sfx/100-CC0-SFX/weird_03.ogg"]),
        ("teleport", vec![j("General Sounds/Neutral Sounds/sfx_sound_poweron.wav")]),
        ("jump", vec![j("Movement/Jumping and Landing/sfx_movement_jump8.wav")]),
        ("land", vec![j("Movement/Jumping and Landing/sfx_movement_jump12_landing.wav")]),
        ("dash", vec!["sfx/RPGsounds_Kenney/OGG/cloth1.ogg", "sfx/RPGsounds_Kenney/OGG/cloth3.ogg"]),
        ("monster_die", vec!["sfx/80-CC0-RPG-SFX/creature_die_01.ogg", "sfx/80-CC0-RPG-SFX/creature_hurt_01.ogg", "sfx/80-CC0-RPG-SFX/creature_hurt_02.ogg"]),
        ("slime_die", vec!["sfx/80-CC0-RPG-SFX/creature_slime_01.ogg", "sfx/80-CC0-RPG-SFX/creature_slime_02.ogg", "sfx/80-CC0-RPG-SFX/creature_slime_03.ogg"]),
        ("monster_attack", vec!["sfx/80-CC0-RPG-SFX/creature_misc_01.ogg", "sfx/80-CC0-RPG-SFX/creature_misc_03.ogg", "sfx/80-CC0-RPG-SFX/creature_misc_05.ogg"]),
        ("boss_roar", vec!["sfx/80-CC0-RPG-SFX/creature_roar_02.ogg", "sfx/80-CC0-RPG-SFX/creature_roar_03.ogg"]),
        ("coin", vec!["sfx/80-CC0-RPG-SFX/item_coins_01.ogg", "sfx/80-CC0-RPG-SFX/item_coins_02.ogg", "sfx/80-CC0-RPG-SFX/item_coins_03.ogg", "sfx/80-CC0-RPG-SFX/item_coins_04.ogg"]),
        ("drop_normal", vec!["sfx/80-CC0-RPG-SFX/item_misc_01.ogg", "sfx/80-CC0-RPG-SFX/item_misc_03.ogg"]),
        ("drop_magic", vec!["sfx/80-CC0-RPG-SFX/item_gem_01.ogg", "sfx/80-CC0-RPG-SFX/item_gem_02.ogg"]),
        ("drop_rare", vec!["sfx/100-CC0-SFX/bell_01.ogg", "sfx/100-CC0-SFX/bell_02.ogg"]),
        ("drop_unique", vec!["sfx/100-CC0-SFX/gong_01.ogg", "sfx/100-CC0-SFX/gong_02.ogg"]),
        ("pickup", vec!["sfx/RPGsounds_Kenney/OGG/handleSmallLeather.ogg", "sfx/RPGsounds_Kenney/OGG/handleSmallLeather2.ogg"]),
        ("levelup", vec![j("General Sounds/Fanfares/sfx_sounds_fanfare3.wav")]),
        ("powerup", vec![j("General Sounds/Positive Sounds/sfx_sounds_powerup2.wav")]),
        ("ui_move", vec!["sfx/kenney_interfaceSounds/Audio/tick_002.ogg"]),
        ("ui_select", vec!["sfx/kenney_interfaceSounds/Audio/select_002.ogg"]),
        ("ui_open", vec!["sfx/kenney_interfaceSounds/Audio/open_002.ogg"]),
        ("ui_close", vec!["sfx/kenney_interfaceSounds/Audio/close_002.ogg"]),
        ("ui_error", vec!["sfx/kenney_interfaceSounds/Audio/error_004.ogg"]),
        ("ui_confirm", vec!["sfx/kenney_interfaceSounds/Audio/confirmation_002.ogg"]),
        ("equip", vec!["sfx/RPGsounds_Kenney/OGG/metalLatch.ogg", "sfx/RPGsounds_Kenney/OGG/clothBelt.ogg"]),
        ("step", vec!["sfx/RPGsounds_Kenney/OGG/footstep00.ogg", "sfx/RPGsounds_Kenney/OGG/footstep02.ogg", "sfx/RPGsounds_Kenney/OGG/footstep04.ogg", "sfx/RPGsounds_Kenney/OGG/footstep06.ogg"]),
        ("death", vec![j("Death Screams/Human/sfx_deathscream_human4.wav")]),
        ("enemy_shot", vec![j("Weapons/Lasers/sfx_wpn_laser2.wav"), j("Weapons/Lasers/sfx_wpn_laser3.wav")]),
    ]
}

/// ファイル名で探す（フォルダの深さが入れ物ごとに違うため）。
fn find_by_name(root: &Path, name: &str) -> Option<PathBuf> {
    let direct = root.join(name);
    if direct.exists() {
        return Some(direct);
    }
    let file = Path::new(name).file_name()?.to_owned();
    let start = root.join(Path::new(name).components().take(2).collect::<PathBuf>());
    let mut stack = vec![if start.exists() { start } else { root.to_path_buf() }];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name() == Some(&file) {
                return Some(p);
            }
        }
    }
    None
}

/// 調べる用: `crop <png> <x> <y> <w> <h> <倍率> <出力>` で切り出して拡大し、32px ごとに格子を描く。
fn crop(args: &[String]) {
    let img = load_png(Path::new(&args[0]));
    let n = |i: usize| args[i].parse::<u32>().unwrap();
    let (x0, y0, w, h, s) = (n(1), n(2), n(3), n(4), n(5));
    let mut out = Img { w: w * s, h: h * s, px: vec![[40, 40, 48, 255]; (w * s * h * s) as usize] };
    for y in 0..h * s {
        for x in 0..w * s {
            let (sx, sy) = (x0 + x / s, y0 + y / s);
            let d = &mut out.px[(y * w * s + x) as usize];
            if sx < img.w && sy < img.h {
                over(d, img.px[(sy * img.w + sx) as usize]);
            }
            if (x0 + x / s) % 32 == 0 && x % s == 0 || (y0 + y / s) % 32 == 0 && y % s == 0 {
                *d = [255, 0, 255, 255];
            }
        }
    }
    save_png(Path::new(&args[6]), &out);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("crop") {
        return crop(&args[1..]);
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = root.join("assets_src");
    let out = root.join("assets");
    let manifest: Value = serde_json::from_str(&fs::read_to_string(src.join("manifest.json")).expect("先に python3 tools/fetch_assets.py を走らせる")).unwrap();

    println!("キャラクターを重ねる…");
    compose_characters(&src, &out, &manifest);

    println!("モンスター・地形を写す…");
    let m = src.join("oga/lpc-monsters/lpc-monsters");
    for n in ["bat", "slime", "ghost", "eyeball", "snake", "big_worm", "small_worm", "man_eater_flower", "bee", "pumpking"] {
        copy(&m.join(format!("{n}.png")), &out.join(format!("sprites/{n}.png")));
    }
    let imp = src.join("oga/LPC imp/LPC imp");
    copy(&imp.join("walk - pitchfork.png"), &out.join("sprites/imp_walk.png"));
    copy(&imp.join("attack - pitchfork.png"), &out.join("sprites/imp_attack.png"));
    for n in ["golem-walk", "golem-atk", "golem-die"] {
        copy(&src.join(format!("oga/{n}.png")), &out.join(format!("sprites/{n}.png")));
    }
    copy(&src.join("oga/terrain_atlas.png"), &out.join("tiles/terrain_atlas.png"));
    copy(&src.join("oga/Atlas2/build_atlas.png"), &out.join("tiles/build_atlas.png"));
    copy(&src.join("oga/Atlas2/obj_misk_atlas.png"), &out.join("tiles/obj_misk_atlas.png"));
    let base = src.join("oga/lpc_base_assets/LPC Base Assets/tiles");
    for n in ["castlewalls", "castlefloors", "castlefloors_outside", "dungeon", "treetop", "trunk", "house", "cement"] {
        copy(&base.join(format!("{n}.png")), &out.join(format!("tiles/{n}.png")));
    }
    // アイコン（装備の見た目）
    let icons = src.join("oga/496_RPG_icons");
    if let Ok(rd) = fs::read_dir(&icons) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "png") {
                copy(&p, &out.join("icons").join(p.file_name().unwrap()));
            }
        }
    }

    println!("効果音を写す…");
    let mut n_sfx = 0;
    for (name, files) in sounds() {
        for (i, f) in files.iter().enumerate() {
            let Some(p) = find_by_name(&src, f) else {
                eprintln!("  見つからない: {f}");
                continue;
            };
            let ext = p.extension().unwrap().to_str().unwrap().to_string();
            copy(&p, &out.join(format!("sfx/{name}_{i}.{ext}")));
            n_sfx += 1;
        }
    }
    println!("  {n_sfx} 個");

    println!("曲と文字を写す…");
    copy(&src.join("music/journey.ogg"), &out.join("music/field.ogg"));
    copy(&src.join("music/dungeon.ogg"), &out.join("music/dungeon.ogg"));
    let ca = src.join("music/chiptune_adventures");
    copy(&ca.join("Juhani Junkala [Chiptune Adventures] 3. Boss Fight.ogg"), &out.join("music/boss.ogg"));
    copy(&ca.join("Juhani Junkala [Chiptune Adventures] 4. Stage Select.ogg"), &out.join("music/town.ogg"));
    copy(&src.join("font/k8x12/k8x12.bdf"), &out.join("font/k8x12.bdf"));
    copy(&src.join("font/k8x12/k8x12.txt"), &out.join("font/k8x12-LICENSE.txt"));

    println!("作者の一覧を書く…");
    write_credits(&out, &manifest);
    println!("できた: assets/");
}

fn write_credits(out: &Path, manifest: &Value) {
    let mut s = String::new();
    s.push_str("# 素材の作者とライセンス（Credits）\n\n");
    s.push_str("wrD Online の絵・音・曲・文字は、下の作者の方々が自由な条件で公開してくださったものです。ありがとうございます。\n");
    s.push_str("CC-BY-SA 3.0 の絵（LPC）を重ねて作った `assets/chars/` の絵も、同じ CC-BY-SA 3.0 / GPL 3.0 で配ります。\n");
    s.push_str("プログラム（Rust のコード）のライセンスは MIT で、素材のライセンスとは別です。\n\n");
    s.push_str("## OpenGameArt などから\n\n| ファイル | 作者 | ライセンス | 元のページ |\n|---|---|---|---|\n");
    for f in manifest["files"].as_array().unwrap() {
        s.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            f["path"].as_str().unwrap(),
            f["author"].as_str().unwrap(),
            f["license"].as_str().unwrap(),
            f["page"].as_str().unwrap()
        ));
    }
    s.push_str(&format!(
        "\n## Universal LPC Spritesheet Character Generator から（`assets/chars/`）\n\n元: https://github.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator （コミット {}）\n\n",
        manifest["ulpc_sha"].as_str().unwrap()
    ));
    let mut seen = std::collections::BTreeSet::new();
    for (name, c) in manifest["characters"].as_object().unwrap() {
        for cr in c["credits"].as_array().unwrap() {
            let file = cr["file"].as_str().unwrap_or("");
            if !seen.insert(file.to_string()) {
                continue;
            }
            let authors: Vec<&str> = cr["authors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let lic: Vec<&str> = cr["licenses"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let urls: Vec<&str> = cr["urls"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            s.push_str(&format!("- `{file}`（{name} ほか）: {} — {} — {}\n", authors.join(", "), lic.join(" / "), urls.join(" ")));
        }
    }
    fs::write(out.join("CREDITS.md"), s).unwrap();
}
