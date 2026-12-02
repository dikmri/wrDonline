//! 自前の描画（CPU）。ゲーム画面は 640×360 の小さな絵に描き、最後に整数倍で窓へ広げる。
//! スーパーファミコンと同じく「小さく描いて大きく見せる」ので、ドットがくっきり残る。
//!
//! 色は 0xAARRGGBB（アルファを掛けた後の値）。画面の絵は不透明なので 0x00RRGGBB で扱う。

pub const W: i32 = 640;
pub const H: i32 = 360;

#[derive(Clone)]
pub struct Sprite {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Sprite {
    pub fn load(path: &std::path::Path) -> Sprite {
        let f = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut dec = png::Decoder::new(std::io::BufReader::new(f));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        let ch = info.color_type.samples();
        let n = (info.width * info.height) as usize;
        let mut px = Vec::with_capacity(n);
        for i in 0..n {
            let s = &buf[i * ch..i * ch + ch];
            let (r, g, b, a) = match ch {
                4 => (s[0], s[1], s[2], s[3]),
                3 => (s[0], s[1], s[2], 255),
                2 => (s[0], s[0], s[0], s[1]),
                _ => (s[0], s[0], s[0], 255),
            };
            let pm = |c: u8| (c as u32 * a as u32 / 255) as u32;
            px.push(((a as u32) << 24) | (pm(r) << 16) | (pm(g) << 8) | pm(b));
        }
        Sprite { w: info.width as i32, h: info.height as i32, px }
    }

    /// 1 行ごとに、中身のあるコマがいくつ並んでいるか数える。
    pub fn count_frames(&self, fw: i32, fh: i32) -> Vec<u32> {
        let cols = self.w / fw;
        let rows = self.h / fh;
        (0..rows)
            .map(|r| {
                let mut n = 0;
                for c in 0..cols {
                    let mut any = false;
                    'f: for y in r * fh..(r + 1) * fh {
                        for x in c * fw..(c + 1) * fw {
                            if self.px[(y * self.w + x) as usize] >> 24 > 8 {
                                any = true;
                                break 'f;
                            }
                        }
                    }
                    if any {
                        n = c + 1;
                    }
                }
                n.max(1) as u32
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Blend {
    Normal,
    /// 白く光らせる（0..1）
    Flash(f32),
    /// 色を混ぜる（色, 0..1）
    Tint(u32, f32),
    /// 半透明（0..1）
    Alpha(f32),
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

#[inline]
fn ch(c: u32, s: u32) -> u32 {
    (c >> s) & 255
}

#[inline]
fn add_px(d: u32, s: u32, k: u32) -> u32 {
    // k は 0..256 の強さ
    let r = (ch(d, 16) + ch(s, 16) * k / 256).min(255);
    let g = (ch(d, 8) + ch(s, 8) * k / 256).min(255);
    let b = (ch(d, 0) + ch(s, 0) * k / 256).min(255);
    (r << 16) | (g << 8) | b
}

#[inline]
fn over_px(d: u32, s: u32) -> u32 {
    let a = s >> 24;
    if a == 255 {
        return s & 0xffffff;
    }
    if a == 0 {
        return d;
    }
    let ia = 255 - a;
    let r = ch(s, 16) + ch(d, 16) * ia / 255;
    let g = ch(s, 8) + ch(d, 8) * ia / 255;
    let b = ch(s, 0) + ch(d, 0) * ia / 255;
    (r.min(255) << 16) | (g.min(255) << 8) | b.min(255)
}

/// 0x00RRGGBB と 0..1 の濃さで重ねる。
#[inline]
pub fn mix(d: u32, c: u32, a: f32) -> u32 {
    let a = (a.clamp(0.0, 1.0) * 256.0) as u32;
    let ia = 256 - a;
    let r = (ch(c, 16) * a + ch(d, 16) * ia) >> 8;
    let g = (ch(c, 8) * a + ch(d, 8) * ia) >> 8;
    let b = (ch(c, 0) * a + ch(d, 0) * ia) >> 8;
    (r << 16) | (g << 8) | b
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![0; (w * h) as usize] }
    }

    pub fn clear(&mut self, c: u32) {
        self.px.fill(c);
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32, a: f32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = (y * self.w + x) as usize;
            self.px[i] = mix(self.px[i], c, a);
        }
    }

    #[inline]
    pub fn add(&mut self, x: i32, y: i32, c: u32, k: f32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = (y * self.w + x) as usize;
            self.px[i] = add_px(self.px[i], c, (k.clamp(0.0, 4.0) * 256.0) as u32);
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: f32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if a >= 0.999 {
            for yy in y0..y1 {
                let row = (yy * self.w) as usize;
                self.px[row + x0 as usize..row + x1 as usize].fill(c);
            }
            return;
        }
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = (yy * self.w + xx) as usize;
                self.px[i] = mix(self.px[i], c, a);
            }
        }
    }

    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: f32) {
        self.fill_rect(x, y, w, 1, c, a);
        self.fill_rect(x, y + h - 1, w, 1, c, a);
        self.fill_rect(x, y + 1, 1, h - 2, c, a);
        self.fill_rect(x + w - 1, y + 1, 1, h - 2, c, a);
    }

    /// 絵の一部を写す。`flip` で左右反転。
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, s: &Sprite, sx: i32, sy: i32, sw: i32, sh: i32, dx: i32, dy: i32, blend: Blend) {
        let x0 = dx.max(0);
        let y0 = dy.max(0);
        let x1 = (dx + sw).min(self.w);
        let y1 = (dy + sh).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            let srow = ((sy + y - dy) * s.w) as usize;
            let drow = (y * self.w) as usize;
            for x in x0..x1 {
                let sxp = sx + x - dx;
                let p = s.px[srow + sxp as usize];
                if p >> 24 == 0 {
                    continue;
                }
                let d = &mut self.px[drow + x as usize];
                *d = apply(*d, p, blend);
            }
        }
    }

    /// 大きさを変えて写す（近い点を取る）。sx_scale, sy_scale は倍率。中心 (cx, by) は足元。
    #[allow(clippy::too_many_arguments)]
    pub fn blit_scaled(&mut self, s: &Sprite, sx: i32, sy: i32, sw: i32, sh: i32, dx: f32, dy: f32, dw: f32, dh: f32, flip: bool, blend: Blend) {
        if dw <= 0.5 || dh <= 0.5 {
            return;
        }
        let x0 = dx.floor().max(0.0) as i32;
        let y0 = dy.floor().max(0.0) as i32;
        let x1 = ((dx + dw).ceil() as i32).min(self.w);
        let y1 = ((dy + dh).ceil() as i32).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let kx = sw as f32 / dw;
        let ky = sh as f32 / dh;
        for y in y0..y1 {
            let v = ((y as f32 + 0.5 - dy) * ky) as i32;
            if v < 0 || v >= sh {
                continue;
            }
            let srow = ((sy + v) * s.w) as usize;
            let drow = (y * self.w) as usize;
            for x in x0..x1 {
                let mut u = ((x as f32 + 0.5 - dx) * kx) as i32;
                if u < 0 || u >= sw {
                    continue;
                }
                if flip {
                    u = sw - 1 - u;
                }
                let p = s.px[srow + (sx + u) as usize];
                if p >> 24 == 0 {
                    continue;
                }
                let d = &mut self.px[drow + x as usize];
                *d = apply(*d, p, blend);
            }
        }
    }


    /// 丸く光る（足し算、ふちへ向かって弱まる）。
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, c: u32, k: f32) {
        if r < 0.5 || k <= 0.0 {
            return;
        }
        let x0 = (cx - r).floor().max(0.0) as i32;
        let x1 = ((cx + r).ceil() as i32).min(self.w);
        let y0 = (cy - r).floor().max(0.0) as i32;
        let y1 = ((cy + r).ceil() as i32).min(self.h);
        let inv = 1.0 / (r * r);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let t = 1.0 - (dx * dx + dy * dy) * inv;
                if t > 0.0 {
                    let i = (y * self.w + x) as usize;
                    self.px[i] = add_px(self.px[i], c, (t * t * k * 256.0) as u32);
                }
            }
        }
    }

    /// 塗りつぶした円（半透明）。
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: u32, a: f32) {
        self.ellipse(cx, cy, r, r, c, a);
    }

    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: u32, a: f32) {
        if rx < 0.3 || ry < 0.3 {
            return;
        }
        let x0 = (cx - rx).floor().max(0.0) as i32;
        let x1 = ((cx + rx).ceil() as i32).min(self.w);
        let y0 = (cy - ry).floor().max(0.0) as i32;
        let y1 = ((cy + ry).ceil() as i32).min(self.h);
        for y in y0..y1 {
            let dy = (y as f32 + 0.5 - cy) / ry;
            for x in x0..x1 {
                let dx = (x as f32 + 0.5 - cx) / rx;
                if dx * dx + dy * dy <= 1.0 {
                    let i = (y * self.w + x) as usize;
                    self.px[i] = mix(self.px[i], c, a);
                }
            }
        }
    }

    /// 輪（足し算か重ね）。`thick` は太さ。
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, thick: f32, c: u32, k: f32, additive: bool, squash: f32) {
        if r <= 0.0 || k <= 0.0 {
            return;
        }
        let ro = r + thick * 0.5;
        let x0 = (cx - ro).floor().max(0.0) as i32;
        let x1 = ((cx + ro).ceil() as i32).min(self.w);
        let y0 = (cy - ro * squash).floor().max(0.0) as i32;
        let y1 = ((cy + ro * squash).ceil() as i32).min(self.h);
        for y in y0..y1 {
            let dy = (y as f32 + 0.5 - cy) / squash;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                let t = 1.0 - ((d - r).abs() / (thick * 0.5));
                if t > 0.0 {
                    let i = (y * self.w + x) as usize;
                    self.px[i] = if additive { add_px(self.px[i], c, (t * k * 256.0) as u32) } else { mix(self.px[i], c, t * k) };
                }
            }
        }
    }

    /// 線（太さあり、足し算か重ね）。
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, c: u32, k: f32, additive: bool) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let n = (len * 1.5) as i32 + 1;
        let r = thick * 0.5;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = x0 + dx * t;
            let y = y0 + dy * t;
            if r <= 0.75 {
                if additive {
                    self.add(x as i32, y as i32, c, k);
                } else {
                    self.put(x as i32, y as i32, c, k);
                }
            } else {
                let ri = r.ceil() as i32;
                for oy in -ri..=ri {
                    for ox in -ri..=ri {
                        let d2 = (ox * ox + oy * oy) as f32;
                        if d2 <= r * r {
                            if additive {
                                self.add(x as i32 + ox, y as i32 + oy, c, k * 0.5);
                            } else {
                                self.put(x as i32 + ox, y as i32 + oy, c, k);
                            }
                        }
                    }
                }
            }
        }
    }

}

#[inline]
fn apply(d: u32, p: u32, blend: Blend) -> u32 {
    match blend {
        Blend::Normal => over_px(d, p),
        Blend::Flash(f) => {
            let a = p >> 24;
            let f = (f.clamp(0.0, 1.0) * 255.0) as u32;
            let lift = |c: u32| c + (a - c.min(a)) * f / 255;
            let q = (a << 24) | (lift(ch(p, 16)) << 16) | (lift(ch(p, 8)) << 8) | lift(ch(p, 0));
            over_px(d, q)
        }
        Blend::Tint(c, f) => {
            let a = p >> 24;
            let f = (f.clamp(0.0, 1.0) * 256.0) as u32;
            let t = |sh: u32| (ch(p, sh) * (256 - f) + ch(c, sh) * a / 255 * f) >> 8;
            let q = (a << 24) | (t(16) << 16) | (t(8) << 8) | t(0);
            over_px(d, q)
        }
        Blend::Alpha(k) => {
            let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
            let sc = |c: u32| c * k >> 8;
            let q = (sc(p >> 24) << 24) | (sc(ch(p, 16)) << 16) | (sc(ch(p, 8)) << 8) | sc(ch(p, 0));
            over_px(d, q)
        }
    }
}

// ───────────────────────── 文字（BDF のビットマップフォント） ─────────────────────────

pub struct Glyph {
    pub adv: i32,
    pub w: i32,
    pub h: i32,
    pub ox: i32,
    pub oy: i32,
    pub rows: Vec<u32>,
}

pub struct Font {
    glyphs: std::collections::HashMap<u32, Glyph>,
    pub ascent: i32,
}

impl Font {
    pub fn load_bdf(path: &std::path::Path) -> Font {
        let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut glyphs = std::collections::HashMap::new();
        let mut ascent = 10;
        let mut lines = s.lines();
        let (mut enc, mut adv, mut bbx) = (0u32, 0, (0, 0, 0, 0));
        while let Some(l) = lines.next() {
            let mut it = l.split_whitespace();
            match it.next() {
                Some("FONT_ASCENT") => ascent = it.next().and_then(|v| v.parse().ok()).unwrap_or(10),
                Some("ENCODING") => enc = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                Some("DWIDTH") => adv = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                Some("BBX") => {
                    let v: Vec<i32> = it.filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 4 {
                        bbx = (v[0], v[1], v[2], v[3]);
                    }
                }
                Some("BITMAP") => {
                    let mut rows = Vec::new();
                    for b in lines.by_ref() {
                        if b.starts_with("ENDCHAR") {
                            break;
                        }
                        let v = u32::from_str_radix(b.trim(), 16).unwrap_or(0);
                        // 左詰めにする（1 バイトなら 8 ビット）
                        let bits = b.trim().len() as u32 * 4;
                        rows.push(v << (32 - bits));
                    }
                    glyphs.insert(enc, Glyph { adv, w: bbx.0, h: bbx.1, ox: bbx.2, oy: bbx.3, rows });
                }
                _ => {}
            }
        }
        Font { glyphs, ascent }
    }

    pub fn width(&self, text: &str) -> i32 {
        text.chars().map(|c| self.glyphs.get(&(c as u32)).map(|g| g.adv).unwrap_or(8)).sum()
    }

    /// (x, y) は文字の左上。
    pub fn draw(&self, cv: &mut Canvas, x: i32, y: i32, text: &str, c: u32, a: f32) {
        let mut pen = x;
        for chr in text.chars() {
            let Some(g) = self.glyphs.get(&(chr as u32)).or_else(|| self.glyphs.get(&0x3000)) else {
                pen += 8;
                continue;
            };
            let top = y + self.ascent - g.oy - g.h;
            for (ry, row) in g.rows.iter().enumerate() {
                for bx in 0..g.w {
                    if row & (0x8000_0000 >> bx) != 0 {
                        cv.put(pen + g.ox + bx, top + ry as i32, c, a);
                    }
                }
            }
            pen += g.adv;
        }
    }

    /// 縁取りの文字（読みやすさのため）。
    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined(&self, cv: &mut Canvas, x: i32, y: i32, text: &str, c: u32, outline: u32, a: f32) {
        for (ox, oy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (1, 1)] {
            self.draw(cv, x + ox, y + oy, text, outline, a);
        }
        self.draw(cv, x, y, text, c, a);
    }

    /// 大きく描く（倍率 k）。ダメージの数字など。
    #[allow(clippy::too_many_arguments)]
    pub fn draw_big(&self, cv: &mut Canvas, x: i32, y: i32, text: &str, k: i32, c: u32, outline: u32, a: f32) {
        let mut pen = x;
        for chr in text.chars() {
            let Some(g) = self.glyphs.get(&(chr as u32)) else {
                pen += 8 * k;
                continue;
            };
            let top = y + (self.ascent - g.oy - g.h) * k;
            for pass in 0..2 {
                for (ry, row) in g.rows.iter().enumerate() {
                    for bx in 0..g.w {
                        if row & (0x8000_0000 >> bx) != 0 {
                            let px = pen + (g.ox + bx) * k;
                            let py = top + ry as i32 * k;
                            if pass == 0 {
                                cv.fill_rect(px - 1, py - 1, k + 2, k + 2, outline, a);
                            } else {
                                cv.fill_rect(px, py, k, k, c, a);
                            }
                        }
                    }
                }
            }
            pen += g.adv * k;
        }
    }
}

/// 窓の大きさへ広げる（近い点）。`zoom` は 1.0 で整数倍ぴったり、大きいほど寄る。
/// `aberration` は赤と青をずらす量（強い当たりの瞬間の演出）。
/// 何倍に広げるか。ふつうは整数倍（ドットが揃う）だが、余白が大きくなりすぎる時は端数も使う。
pub fn fit_scale(ow: f32, oh: f32, w: f32, h: f32) -> f32 {
    let fit = (ow / w).min(oh / h);
    let int = fit.floor();
    if int >= 1.0 && int / fit > 0.86 { int } else { fit.max(0.25) }
}

pub fn upscale(cv: &Canvas, out: &mut [u32], ow: u32, oh: u32, zoom: f32, ab: i32, invert: bool) {
    let base = fit_scale(ow as f32, oh as f32, cv.w as f32, cv.h as f32);
    let s = base * zoom;
    let vw = cv.w as f32 * s;
    let vh = cv.h as f32 * s;
    let ox = (ow as f32 - vw) * 0.5;
    let oy = (oh as f32 - vh) * 0.5;
    let inv = 1.0 / s;
    let xs: Vec<i32> = (0..ow).map(|x| ((x as f32 + 0.5 - ox) * inv).floor() as i32).collect();
    for y in 0..oh {
        let sy = ((y as f32 + 0.5 - oy) * inv).floor() as i32;
        let row = &mut out[(y * ow) as usize..((y + 1) * ow) as usize];
        if sy < 0 || sy >= cv.h {
            row.fill(0xff00_0000);
            continue;
        }
        let src = &cv.px[(sy * cv.w) as usize..((sy + 1) * cv.w) as usize];
        if ab == 0 && !invert {
            for (x, o) in row.iter_mut().enumerate() {
                let sx = xs[x];
                *o = if sx < 0 || sx >= cv.w { 0xff00_0000 } else { 0xff00_0000 | src[sx as usize] };
            }
        } else {
            for (x, o) in row.iter_mut().enumerate() {
                let sx = xs[x];
                if sx < 0 || sx >= cv.w {
                    *o = 0xff00_0000;
                    continue;
                }
                let g = src[sx as usize] & 0x00ff00;
                let r = src[(sx - ab).clamp(0, cv.w - 1) as usize] & 0xff0000;
                let b = src[(sx + ab).clamp(0, cv.w - 1) as usize] & 0x0000ff;
                let mut p = r | g | b;
                if invert {
                    p ^= 0xffffff;
                }
                *o = 0xff00_0000 | p;
            }
        }
    }
}

/// 窓の座標 → 640×360 の座標（upscale と同じ計算）。
pub fn to_canvas(x: f32, y: f32, ow: f32, oh: f32) -> (f32, f32) {
    let s = fit_scale(ow, oh, W as f32, H as f32);
    let ox = (ow - W as f32 * s) * 0.5;
    let oy = (oh - H as f32 * s) * 0.5;
    ((x - ox) / s, (y - oy) / s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_is_integer_when_it_fits_well() {
        assert_eq!(fit_scale(1280.0, 720.0, 640.0, 360.0), 2.0);
        assert_eq!(fit_scale(1920.0, 1080.0, 640.0, 360.0), 3.0);
        // 1.95 倍しか入らない時は、1 倍で小さく出すより端数を使う
        let s = fit_scale(1248.0, 702.0, 640.0, 360.0);
        assert!(s > 1.9 && s < 2.0, "{s}");
    }

    #[test]
    fn mouse_maps_back_to_canvas() {
        let (x, y) = to_canvas(640.0, 360.0, 1280.0, 720.0);
        assert_eq!((x, y), (320.0, 180.0));
    }

    #[test]
    fn fill_rect_outside_does_not_panic() {
        let mut c = Canvas::new(8, 8);
        c.fill_rect(10, 2, 4, 4, 0xffffff, 1.0);
        c.fill_rect(-10, -10, 4, 4, 0xffffff, 1.0);
        c.fill_rect(6, 6, 10, 10, 0xffffff, 1.0);
        assert_eq!(c.px[63], 0xffffff);
    }
}
