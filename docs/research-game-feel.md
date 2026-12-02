# ゲームフィール（手触り・「脳汁」）の調査メモ

wrD Online の当たりの気持ちよさを決めるために調べた資料と、そこから決めた数値。
[O] は実際にページを開いて確かめたもの、[S] は検索結果で見つけたもの（YouTube は取得できなかったため [S]）、[2nd] は二次資料。

## 1. 桜井政博「桜井政博のゲーム作るには」（任天堂/ソラ）

- 「大事なところはストップ!【仕様】」 https://www.youtube.com/watch?v=APOD1fmwPaM [S]
- 「8つのヒットストップ仕様【仕様】」(2022-12-09) https://www.youtube.com/watch?v=tycbMSjDDLg [S]
  - 強調の段階: 何もしない → 止める → 止める＋揺らす → 止める＋揺らす＋スロー。とどめの静止は「ボスストップ」。要約 https://note.com/matchima2/n/n435a2b0f151f [O, 2nd]
  - 8 つの技（Nintendo Wire の要約 [S, 2nd]）: 喰らった側を攻撃側より大きく揺らす／当たり判定は動かさず見た目だけ揺らす／地上は横・空中は縦に揺らす／揺れは減衰させる／技ごとに止める長さを変える／止まっている間にやられポーズへ移す／攻撃側は止まっている間もわずかに動く／カメラの距離に合わせて揺れ幅を変える
- スマブラの実数（SmashWiki "Hitlag" https://www.ssbwiki.com/Hitlag [O]）: SP は `floor((ダメージ×0.65+6)×倍率)` フレーム、上限 30。電撃 ×1.5。攻撃側と喰らい側の両方が止まり、喰らい側が揺れる。
- ファミ通のコラム（https://mynintendonews.com/2015/11/12/sakurai-talks-about-the-term-hitstop-used-in-fighting-games/ [O]）: ヒットストップは大事。ただし無双のように一度に大量の敵を斬るゲームでは控えめにしないとテンポが落ちる。→ **ARPG の範囲攻撃では 1 振りに 1 回だけ、短く止める**。
- 「画面の揺れ【演出】」 https://youtube.com/watch?v=2JXR7IASSog [S] 要約 https://senkohome.com/sakurai-game-dev-effect/ [O, 2nd]: 大中小で揺れ方そのものを変える。最初が最も強く、ランダム性を持って減衰。全画面の揺れは要所だけ。
- 「ヒットマーク【演出】」 https://www.youtube.com/watch?v=B-P4ysHSjCg [S]: 強さに合う／背景と対比する／正しい位置／複数の要素を重ねる／キャラを隠さない／適切な時間／明と暗の両方を含む。ヒットストップ中もエフェクトは動かし続ける。爆発は「閃光→火球→黒煙→消える」の 4 段階。粒は寿命を短く速くし、タイミングと位置をずらすと多く見える。
- 「アタック強め、残響ほどほど【サウンド】」 https://www.youtube.com/watch?v=-nWjT49-cds [S]: 打撃と爆発の音は立ち上がりを強く、残響は控えめに。
- スマブラ SP の振動（https://www.ssbwiki.com/Rumble [O]）: 空振りは弱く、当たりは強く。当たった瞬間に鳴らす。オフにできる。

## 2. 任天堂のそのほか

- 社長が訊く『ゼルダの伝説 スカイウォードソード』「止めてほしい」 https://www.nintendo.com/en-gb/Iwata-Asks/Iwata-Asks-The-Legend-of-Zelda-Skyward-Sword/Vol-1-Wii-MotionPlus-Inspires-New-Controls/2-Have-it-Stop-/2-Have-it-Stop--236131.html [O]: 望まない停止は流れを壊す。リンクがぶつかって急に止まるのをやめ、ダッシュにした。→ **移動は壁に沿って滑らせ、止めない**。

## 3. 海外の開発者

- Jan Willem Nijman (Vlambeer)「The Art of Screenshake」 https://www.youtube.com/watch?v=AJdEqssNZ-U : 大きな弾、マズルフラッシュ、着弾、ノックバック、死体を残す、狙う方向へカメラを寄せる、撃つ反対へ揺らす、反動、ヒットポーズ。Nuclear Throne は当たるたびに 10–20ms 止める [2nd]。
- Martin Jonasson & Petri Purho「Juice It or Lose It」 https://www.youtube.com/watch?v=Fy0aCDmgnxg : 最小の入力に最大の出力。イージング、伸び縮み、色、粒、音、揺れ。
- Squirrel Eiserloh「Juicing Your Cameras With Math」(GDC 2016) https://gdcvault.com/play/1023146/ [S]: **trauma 方式**。trauma は 0..1、揺れ = trauma²、ずれはノイズから。Bevy の例 https://bevy.org/examples/camera/2d-screen-shake/ [O] は最大 20px・減衰 0.5/s・1 回 +0.4。→ ドット絵では最大 2–6 ゲームピクセル、回転なし、整数に丸める、減衰 1.5–3/s。
- Dead Cells https://www.gamedeveloper.com/design/designing-each-of-the-50-weapons-in-i-dead-cells-i-to-feel-distinctive [O]: クリティカルは 1 フレーム止めてから 0.数秒のスロー、血しぶき、専用の音。
- Diablo III の音（Joseph Lawrence） https://www.killscreen.com/sounds-violence [O]: 打撃音は「中域のドン」＋「金属/斬撃」＋「潰れる音」を重ね、それぞれ約 10 種からランダム。ドロップ音は D2 から流用。
- Path of Exile のアイテムフィルター https://pathofexile.com/item-filter/about [S]: レア度ごとに色・光の柱・ドロップ音を変える。→ **ノーマル<マジック<レア<ユニークで柱の色と音を段階的に派手に**。

## 4. 音

- ピッチのランダム化は ±0.5〜1 半音、音量 ±1〜2dB、3〜10 種（https://gamedeveloper.com/audio/the-power-of-pitch-shifting [S]、Godot AudioStreamRandomizer [S]）。1.2 倍まで上げると別の音に聞こえる。
- クリティカル: 通常の打撃音の後に専用の音を重ねる（ドラクエの会心の一撃 https://www.gamebusiness.jp/article/2026/09/14/28032.html [O]）。
- ダッキング: 大事な音が鳴る間は他を下げる。

## 5. ゲームパッド

- Josh Sutphin「Doing Thumbstick Dead Zones Right」 https://www.gamedeveloper.com/disciplines/doing-thumbstick-dead-zones-right [O]: **スケール付き放射状デッドゾーン** `|v|<d → 0、それ以外 normalize(v)×(|v|−d)/(1−d)`、d は 0.1–0.2。
- Mark Venturelli「Everything I learned about dual-stick shooter controls」 https://www.gamedeveloper.com/design/everything-i-learned-about-dual-stick-shooter-controls [O]: 狙いは入力へ回転で追従（60fps で 1 フレーム約 12°）、狭い円錐（約 30°）の自動照準、見える形でロックを示す。
- 振動: 軽い当たりは高周波モーター 40–80ms、重い当たり・被弾は低周波 120–250ms（数値は推奨で出典なし）。

## wrD Online で採った数値

| 項目 | 値 |
|---|---|
| 通常ヒットのヒットストップ | 3 フレーム（50ms）。範囲攻撃は 1 振りで 1 回だけ |
| 重い技（リープスラム・メテオなど） | 6〜8 フレーム |
| クリティカル | 6 フレーム停止 ＋ 0.25 秒の 0.35 倍スロー、専用音を重ねる |
| とどめ（ボス） | 「ボスストップ」20 フレーム ＋ 白い閃光 ＋ 0.6 秒スロー |
| 敵の揺れ | 停止中、喰らった側だけ ±1.5px を横に、減衰 |
| 画面の揺れ | trauma 方式。揺れ = trauma²、最大 6 ゲームピクセル、減衰 2.2/s、整数に丸める |
| 白フラッシュ | 喰らった敵を 2 フレーム真っ白に |
| ダメージ数字 | 跳ねて落ちる。クリティカルは大きく黄色、揺れる |
| デッドゾーン | 放射状 0.18（左右スティック）、トリガー 0.1 |
| 狙い補正 | 右スティックの方向から 30° 以内の一番近い敵へ吸い付く |
| 振動 | 当たり: 弱 60ms、クリティカル: 強 120ms、被弾: 強 180ms、ボス撃破: 強 500ms |
| 音 | ピッチ ±6%（約 1 半音）、音量 ±1.5dB、同じ音は 25ms 以内に重ねない |
