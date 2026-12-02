#!/usr/bin/env python3
"""wrD Online の素材を集める。

使い方:  python3 tools/fetch_assets.py
  → assets_src/ に元の素材を落とし、assets_src/manifest.json を書く。
  続けて `cargo run -p wrd-assetgen --release` で assets/ を作る。

Python の標準ライブラリだけで動く。取得元はすべて再配布できるライセンス
（CC0 / CC-BY / CC-BY-SA / OGA-BY / GPL）。作者の表記は assetgen が assets/CREDITS.md に書く。
LPC キャラクター生成器はコミットを固定してあるので、何度やっても同じものが落ちてくる。
"""

import concurrent.futures as cf
import json
import os
import sys
import urllib.parse
import urllib.request
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "assets_src")

# Universal LPC Spritesheet Character Generator（固定したコミット）
ULPC_SHA = "86a3719ee4a7e2e9fb27c7c152e29a741d3e930a"
ULPC_RAW = f"https://raw.githubusercontent.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator/{ULPC_SHA}/"
OGA = "https://opengameart.org/sites/default/files/"

# ───────────────────────── キャラクター（LPC のレイヤーを重ねる） ─────────────────────────
# body: 体の型（定義ファイルの male / female / muscular のどれを使うか）
# skin: 体と頭の色（ulpc-body-palettes.json の名前。light はそのまま）
# layers: [定義ファイル, 色の種類(variant) or None, 布の色の塗り替え or None]
# anims: ゲームの中の名前 → LPC のアニメ名（*_oversize は 192px の大きなコマ）
STD = {"walk": "walk", "hurt": "hurt", "cast": "spellcast"}

CHARACTERS = {
    # ───── 職業 ─────
    "warrior": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/human/heads_human_male.json", None, None],
            ["hair/short/hair_plain.json", None, None],
            ["legs/legs_armour.json", None, None],
            ["feet/feet_armour.json", None, None],
            ["torso/armour/torso_armour_plate.json", None, None],
            ["torso/cape/cape_solid.json", None, "red"],
            ["weapons/sword/weapon_sword_longsword.json", "longsword", None],
        ],
        "anims": {**STD, "attack": "slash_oversize"},
    },
    "ranger": {
        "body": "female", "skin": "light",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/human/heads_human_female.json", None, None],
            ["hair/long/hair_ponytail.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
            ["feet/boots/feet_boots_basic.json", None, None],
            ["torso/armour/torso_armour_leather.json", None, None],
            ["torso/backpack/quiver.json", "quiver", None],
            ["headwear/coverings/hoods/hat_hood_cloth.json", None, "forest"],
            ["weapons/ranged/bow/weapon_ranged_bow_normal.json", "medium", None],
            ["weapons/ranged/bow/weapon_ranged_bow_arrow.json", "arrow", None],
        ],
        "anims": {**STD, "attack": "shoot"},
    },
    "sorceress": {
        "body": "female", "skin": "light",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/human/heads_human_female.json", None, None],
            ["hair/long/hair_long.json", None, None],
            ["torso/shirts/torso_clothes_robe.json", "blue", None],
            ["headwear/hats/magic/hat_magic_wizard.json", "base_teal", None],
            ["weapons/magic/weapon_magic_gnarled.json", "medium", None],
        ],
        "anims": {**STD, "attack": "thrust_oversize"},
    },
    "necromancer": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/human/heads_human_male_gaunt.json", None, None],
            ["legs/pants/legs_pants.json", None, "black"],
            ["feet/boots/feet_boots_basic.json", None, None],
            ["torso/shirts/longsleeve/torso_clothes_longsleeve.json", None, "black"],
            ["torso/cape/cape_tattered.json", None, "purple"],
            ["headwear/coverings/hoods/hat_hood_cloth.json", None, "black"],
            ["weapons/polearm/weapon_polearm_scythe.json", "scythe", None],
        ],
        "anims": {**STD, "attack": "slash_oversize"},
    },
    # ───── 敵（人型） ─────
    "skeleton": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/special/body_skeleton.json", "skeleton", None],
            ["head/heads/undead/heads_skeleton.json", None, None],
            ["weapons/sword/weapon_sword_dagger.json", "dagger", None],
        ],
        "anims": {**STD, "attack": "slash"},
    },
    "skeleton_mage": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/special/body_skeleton.json", "skeleton", None],
            ["head/heads/undead/heads_skeleton.json", None, None],
            ["torso/cape/cape_tattered.json", None, "blue"],
            ["headwear/coverings/hoods/hat_hood_cloth.json", None, "navy"],
            ["weapons/magic/weapon_magic_simple.json", "simple", None],
        ],
        "anims": {**STD, "attack": "spellcast"},
    },
    "zombie": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/special/body_zombie.json", "zombie", None],
            ["head/heads/undead/heads_zombie.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
        ],
        "anims": {**STD, "attack": "slash"},
    },
    "goblin": {
        "body": "male", "skin": "green",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/goblin/heads_goblin.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
            ["weapons/sword/weapon_sword_dagger.json", "dagger", None],
        ],
        "anims": {**STD, "attack": "slash"},
    },
    "shaman": {
        "body": "male", "skin": "dark_green",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/orc/heads_orc_male.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
            ["torso/cape/cape_tattered.json", None, "red"],
            ["weapons/magic/weapon_magic_simple.json", "simple", None],
        ],
        "anims": {**STD, "attack": "spellcast"},
    },
    "troll": {
        "body": "muscular", "skin": "taupe",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/troll/heads_troll.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
            ["weapons/blunt/weapon_blunt_waraxe.json", "waraxe", None],
        ],
        "anims": {**STD, "attack": "slash_oversize"},
    },
    "boarman": {
        "body": "male", "skin": "fur_brown",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/boarman/heads_boarman.json", None, None],
            ["legs/pants/legs_pants.json", None, "brown"],
            ["torso/armour/torso_armour_leather.json", None, None],
            ["weapons/polearm/weapon_polearm_spear.json", "medium", None],
        ],
        "anims": {**STD, "attack": "thrust"},
    },
    "mummy": {
        "body": "male", "skin": "taupe",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/human/heads_human_male_gaunt.json", None, None],
            ["torso/torso_bandages.json", "white", None],
        ],
        "anims": {**STD, "attack": "slash"},
    },
    "bonelord": {
        "body": "male", "skin": "light",
        "layers": [
            ["body/special/body_skeleton.json", "skeleton", None],
            ["head/heads/undead/heads_skeleton.json", None, None],
            ["torso/cape/cape_tattered.json", None, "purple"],
            ["headwear/hats/formal/hat_formal_crown.json", None, None],
            ["weapons/sword/weapon_sword_longsword.json", "longsword", None],
        ],
        "anims": {**STD, "attack": "slash_oversize"},
    },
    "demon": {
        "body": "muscular", "skin": "black",
        "layers": [
            ["body/body.json", None, None],
            ["head/heads/minotaur/heads_minotaur.json", None, None],
            ["legs/legs_armour.json", None, None],
            ["torso/cape/cape_tattered.json", None, "red"],
            ["weapons/blunt/weapon_blunt_waraxe.json", "waraxe", None],
        ],
        "anims": {**STD, "attack": "slash_oversize"},
    },
}

# ───────────────────────── そのほか（OpenGameArt など） ─────────────────────────
# [保存名, URL, ライセンス, 作者, ページ]
FILES = [
    ["oga/terrain_atlas.png", OGA + "terrain_atlas.png", "CC-BY-SA 3.0 / GPL 3.0", "Casper Nilsson, Daniel Cook, Johann CHARLOT, Daniel Armstrong (HughSpectrum), Lanea Zimmerman (Sharm), Stephen Challener (Redshrike), Charles Sanchez (CharlesGabriel), Manuel Riecke (MrBeast), Hyptosis, Matthew Nash, Jetrel, Zabin, Bertram, Skyler Robert Colladay ほか", "https://opengameart.org/content/lpc-tile-atlas"],
    ["oga/Atlas2.zip", OGA + "Atlas2.zip", "CC-BY-SA 3.0 / GPL 3.0", "LPC Tile Atlas 2 の作者たち（ページ参照）", "https://opengameart.org/content/lpc-tile-atlas2"],
    ["oga/lpc_base_assets.zip", OGA + "lpc_base_assets.zip", "CC-BY-SA 3.0 / GPL 3.0", "Lanea Zimmerman (Sharm), Stephen Challener (Redshrike), Charles Sanchez (CharlesGabriel), Manuel Riecke (MrBeast), Daniel Armstrong (HughSpectrum)", "https://opengameart.org/content/liberated-pixel-cup-lpc-base-assets-sprites-map-tiles"],
    ["oga/lpc-monsters.zip", OGA + "lpc-monsters.zip", "CC-BY-SA 3.0 / GPL 3.0", "bagzie (based on Stephen Challener / Redshrike, Lanea Zimmerman)", "https://opengameart.org/content/lpc-monsters"],
    ["oga/LPC imp.zip", OGA + "LPC%20imp_0.zip", "CC-BY 3.0 / OGA-BY 3.0", "William.Thompsonj, Redshrike ほか", "https://opengameart.org/content/lpc-imp"],
    ["oga/golem-walk.png", OGA + "golem-walk.png", "CC-BY 3.0 / OGA-BY 3.0", "William.Thompsonj, Redshrike ほか", "https://opengameart.org/content/lpc-golem"],
    ["oga/golem-atk.png", OGA + "golem-atk.png", "CC-BY 3.0 / OGA-BY 3.0", "William.Thompsonj, Redshrike ほか", "https://opengameart.org/content/lpc-golem"],
    ["oga/golem-die.png", OGA + "golem-die.png", "CC-BY 3.0 / OGA-BY 3.0", "William.Thompsonj, Redshrike ほか", "https://opengameart.org/content/lpc-golem"],
    ["oga/496_RPG_icons.zip", OGA + "496_RPG_icons.zip", "CC0", "Henrique Lazarini (7Soul1)", "https://opengameart.org/content/496-pixel-art-icons-for-medievalfantasy-rpg"],
    # 効果音
    ["sfx/80-CC0-RPG-SFX.zip", OGA + "80-CC0-RPG-SFX_0.zip", "CC0", "rubberduck", "https://opengameart.org/content/80-cc0-rpg-sfx"],
    ["sfx/100-CC0-SFX.zip", OGA + "100-CC0-SFX_0.zip", "CC0", "rubberduck", "https://opengameart.org/content/100-cc0-sfx"],
    ["sfx/RPGsounds_Kenney.zip", OGA + "RPGsounds_Kenney.zip", "CC0", "Kenney (www.kenney.nl)", "https://opengameart.org/content/50-rpg-sound-effects"],
    ["sfx/kenney_interfaceSounds.zip", OGA + "kenney_interfaceSounds.zip", "CC0", "Kenney (www.kenney.nl)", "https://opengameart.org/content/interface-sounds"],
    ["sfx/512_sfx.zip", OGA + "The%20Essential%20Retro%20Video%20Game%20Sound%20Effects%20Collection%20%5B512%20sounds%5D.zip", "CC0", "Juhani Junkala", "https://opengameart.org/content/512-sound-effects-8-bit-style"],
    # 曲
    ["music/journey.ogg", OGA + "A%20Journey%20Awaits.ogg", "CC-BY-SA 3.0", "Pierre Bondoerffer (pbondoer)", "https://opengameart.org/content/a-journey-awaits"],
    ["music/dungeon.ogg", OGA + "Memoraphile%20-%20Spooky%20Dungeon.ogg", "CC0", "Memoraphile", "https://opengameart.org/content/spooky-dungeon"],
    ["music/chiptune_adventures.zip", OGA + "Juhani%20Junkala%20%5BChiptune%20Adventures%5D%20OGG.zip", "CC0", "Juhani Junkala", "https://opengameart.org/content/4-chiptunes-adventure"],
    # 文字（ビットマップの日本語フォント）
    ["font/k8x12.zip", "https://littlelimit.net/arc/k8x12/k8x12_bdf_2021-05-05.zip", "独自（自由に使用・改変・再配布可）", "門真なむ (Num Kadoma)", "https://littlelimit.net/k8x12.htm"],
    ["font/misaki.zip", "https://littlelimit.net/arc/misaki/misaki_bdf_2021-05-05.zip", "独自（自由に使用・改変・再配布可）", "門真なむ (Num Kadoma)", "https://littlelimit.net/misaki.htm"],
]

UA = {"User-Agent": "wrd-online-asset-fetch/1.0"}


def get(url, dest):
    if os.path.exists(dest) and os.path.getsize(dest) > 0:
        return True
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    try:
        req = urllib.request.Request(url, headers=UA)
        with urllib.request.urlopen(req, timeout=120) as r:
            data = r.read()
        with open(dest + ".part", "wb") as f:
            f.write(data)
        os.replace(dest + ".part", dest)
        return True
    except Exception as e:  # noqa: BLE001
        print(f"  取得できない: {url} ({e})", file=sys.stderr)
        return False


def ulpc(path):
    dest = os.path.join(SRC, "lpc", path)
    ok = get(ULPC_RAW + urllib.parse.quote(path), dest)
    return dest if ok else None


def load_json(path):
    p = ulpc(path)
    if not p:
        return None
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def find_def(name):
    """定義ファイルを探す（フォルダが分かれていても名前で見つける）。"""
    tree = LPC_TREE
    hits = [p for p in tree if p.startswith("sheet_definitions/") and p.endswith("/" + name.split("/")[-1])]
    exact = "sheet_definitions/" + name
    if exact in tree:
        return exact
    if not hits:
        raise SystemExit(f"定義が見つからない: {name}")
    return hits[0]


def lpc_tree():
    """固定コミットの全ファイルの一覧。中身を落とさない git clone（--filter=blob:none）で一覧だけ取る。"""
    import subprocess

    cache = os.path.join(SRC, "lpc", "tree.json")
    if not os.path.exists(cache):
        repo = os.path.join(SRC, "lpc", "_repo")
        if not os.path.exists(repo):
            subprocess.run(["git", "clone", "-q", "--filter=blob:none", "--no-checkout",
                            "https://github.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator.git", repo], check=True)
        out = subprocess.run(["git", "-C", repo, "ls-tree", "-r", "--name-only", ULPC_SHA], check=True, capture_output=True, text=True).stdout
        paths = out.splitlines()
        os.makedirs(os.path.dirname(cache), exist_ok=True)
        with open(cache, "w") as f:
            json.dump(paths, f)
    with open(cache) as f:
        return set(json.load(f))


LPC_TREE = set()

# LPC のアニメの縦の並び（上・左・下・右）とコマ数、1 コマの大きさ
ANIMS = {
    "walk": (9, 64, 4),
    "slash": (6, 64, 4),
    "spellcast": (7, 64, 4),
    "thrust": (8, 64, 4),
    "shoot": (13, 64, 4),
    "hurt": (6, 64, 1),
    "slash_oversize": (6, 192, 4),
    "thrust_oversize": (8, 192, 4),
}
# 大きなコマのアニメで、体はどの普通のアニメを使うか
OVERSIZE_BASE = {"slash_oversize": "slash", "thrust_oversize": "thrust"}


def resolve_character(name, spec):
    body = spec["body"]
    out = {"skin": spec["skin"], "anims": {}, "credits": []}
    for game_anim, lpc_anim in spec["anims"].items():
        frames, size, rows = ANIMS[lpc_anim]
        base_anim = OVERSIZE_BASE.get(lpc_anim, lpc_anim)
        layers = []
        for def_name, variant, recolor in spec["layers"]:
            d = load_json(find_def(def_name))
            if d is None:
                continue
            is_body_material = def_name.startswith("body/body") or def_name.startswith("head/heads")
            for key, layer in d.items():
                if not key.startswith("layer_"):
                    continue
                path = layer.get(body) or layer.get("male")
                if not path:
                    continue
                custom = layer.get("custom_animation")
                v = (variant or "").replace(" ", "_")
                cands = []
                offset = 0
                if custom:
                    if custom != lpc_anim:
                        continue
                    cands = [path + v + ".png", path + lpc_anim + ".png"]
                else:
                    if lpc_anim in OVERSIZE_BASE:
                        offset = 64  # 192 のコマの真ん中に 64 の体を置く
                    a = base_anim
                    cands = [path + a + "/" + v + ".png", path + a + ".png"] if v else [path + a + ".png"]
                    if a == "shoot" and not v:
                        cands.append(path + "shoot/" + path.rstrip("/").split("/")[-1] + ".png")
                found = None
                for c in cands:
                    if "spritesheets/" + c in LPC_TREE:
                        found = c
                        break
                if not found:
                    continue
                local = ulpc("spritesheets/" + found)
                if local:
                    layers.append({
                        "file": os.path.relpath(local, SRC),
                        "z": layer.get("zPos", 0),
                        "offset": offset,
                        "skin": is_body_material,
                        "recolor": recolor,
                    })
            for c in d.get("credits", []):
                if c not in out["credits"]:
                    out["credits"].append(c)
        layers.sort(key=lambda l: l["z"])
        out["anims"][game_anim] = {"lpc": lpc_anim, "frames": frames, "size": size, "rows": rows, "layers": layers}
        missing = "（レイヤーが無い）" if not layers else ""
        print(f"  {name}/{game_anim}: {lpc_anim} {len(layers)} 枚 {missing}")
    return out


def unzip_all():
    for root, _, files in os.walk(SRC):
        for f in files:
            if f.endswith(".zip"):
                z = os.path.join(root, f)
                dest = z[:-4]
                if not os.path.exists(dest):
                    with zipfile.ZipFile(z) as zf:
                        for m in zf.namelist():
                            # 外へ出るパスは開かない
                            if m.startswith("/") or ".." in m.split("/"):
                                continue
                            zf.extract(m, dest)


def main():
    global LPC_TREE
    os.makedirs(SRC, exist_ok=True)
    print("LPC の一覧を読む…")
    LPC_TREE = lpc_tree()
    print(f"  {len(LPC_TREE)} ファイル")
    for p in ["tools/palettes/ulpc-body-palettes.json", "tools/palettes/ulpc-cloth-palettes.json"]:
        ulpc(p)
    print("素材を落とす…")
    with cf.ThreadPoolExecutor(8) as ex:
        list(ex.map(lambda f: get(f[1], os.path.join(SRC, f[0])), FILES))
    unzip_all()
    print("LPC のキャラクターを組み立てる…")
    chars = {}
    for name, spec in CHARACTERS.items():
        chars[name] = resolve_character(name, spec)
    manifest = {
        "ulpc_sha": ULPC_SHA,
        "characters": chars,
        "files": [{"path": f[0], "url": f[1], "license": f[2], "author": f[3], "page": f[4]} for f in FILES],
    }
    with open(os.path.join(SRC, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=1)
    print("できた: assets_src/manifest.json")


if __name__ == "__main__":
    main()
