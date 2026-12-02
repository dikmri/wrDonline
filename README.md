# wrD Online

Rust と [kargui](https://github.com/dikmri/kargui) で作った、無料で遊べる 2D ドット絵の MMO アクション RPG。
Diablo / Path of Exile 風のスキル・パッシブツリー・職業（ウォリアー／レンジャー／ソーサレス／**ネクロマンサー**）、
スーファミのゼルダ風の見下ろし画面、ヒットストップや画面の揺れなど「当たりの気持ちよさ」にこだわった作りです。
ゲームパッドに最初から対応しています。

![ネクロマンサー](docs/img/Necromancer_best.png)

**作り方の説明書（人も AI も同じものを作り直せる手順書）: [docs/index.html](docs/index.html)**
（GitHub Pages を有効にすると `https://<ユーザー名>.github.io/wrDonline/` で読めます）

## 遊ぶ

```sh
# Linux では先に: libasound2-dev libudev-dev pkg-config（音とゲームパッド用）
cargo run -p wrd-client --release
```

- **ひとりで遊ぶ**: パソコンの中でサーバーも一緒に動きます（ネット不要）。
- **オンラインで遊ぶ**: サーバーのアドレス（`ws://…` か `wss://…`）を入れてつなぎます。

| 操作 | キーボード・マウス | ゲームパッド |
|---|---|---|
| 移動 | WASD / 矢印 | 左スティック |
| 狙い | マウス | 右スティック（30° の自動照準つき） |
| 技 1〜4 | 左クリック / 右クリック / Q / E | X(RT) / Y(RB) / B / LT(LB) |
| 拾う・復活 | F | A |
| 持ち物・技・ツリー・説明 | I / K / P / H | Start / ― / Back / ― |
| チャット | Enter（日本語入力可） | ― |
| 全画面・FPS・振動 | F11 / F3 / F9 | ― |

## サーバーを立てる

```sh
cargo run -p wrd-server --release          # PORT（既定 8080）で HTTP と WebSocket を待つ
```

`Dockerfile` があるので、[freevps.surge.sh](https://freevps.surge.sh/) に並ぶ「Docker が動く無料の場所」
（Render・Koyeb・Northflank など）にそのまま置けます。Render なら `render.yaml` の Blueprint で一発です。
詳しくは説明書の「公開する」の章を見てください。

## 中身

| クレート | 役目 |
|---|---|
| `crates/shared` | 通信の型、地図の生成、職業・技・敵・アイテム・ツリーのデータ、数値の計算 |
| `crates/server` | 20 回/秒で世界を進める権威サーバー（tokio + WebSocket）。ひとり用でもそのまま使う |
| `crates/client` | kargui の窓に 640×360 の自前の描画を広げて出すクライアント。音・入力・演出 |
| `crates/assetgen` | 集めた素材から `assets/` を作る（LPC キャラクターの重ね合わせなど） |
| `tools/fetch_assets.py` | 素材を元の場所から落とす（標準ライブラリだけ） |

```sh
cargo test --workspace                       # 試験
cargo run -p wrd-client --release -- --shot out 3 12   # 窓なしで自動で遊び、画面を PNG に
```

## ライセンス

プログラムは MIT（`LICENSE`）。絵・音・曲・文字はそれぞれの作者のライセンスです（`assets/CREDITS.md`）。
LPC 素材を重ねて作ったキャラクター画像は CC-BY-SA 3.0 / GPL 3.0 で配ります。
