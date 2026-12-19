//! Чистые функции вида: из `MapData` в пиксели, перевод мир ↔ экран, прижатие меток к рамке.

use super::data::{Layer, MapChunk, MapData, column, split};
use bevy::prelude::*;

/// Что и как показывать. Экранные координаты — пиксели картинки, (0,0) слева сверху; север (−Z) вверху.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub layer: Layer,
    /// Точка мира (x, z) в центре картинки.
    pub center: Vec2,
    pub px_per_block: f32,
    pub size: UVec2,
    /// Поворот: вверху картинки направление взгляда с этим yaw (0 — север).
    pub angle: f32,
    /// Круглая маска (миникарта).
    pub round: bool,
    /// Цвет неоткрытого внутри маски.
    pub void: [u8; 4],
}

impl View {
    /// Центр по сетке пикселей: картинка не дрожит и не пересчитывается чаще чем на пиксель.
    pub fn snapped(mut self) -> Self {
        self.center = (self.center * self.px_per_block).floor() / self.px_per_block;
        self
    }

    /// Изменилось ли что-то в видимых чанках после номера `since`.
    pub fn touched(&self, map: &MapData, since: u64) -> bool {
        if map.rev() == since {
            return false;
        }
        let mut r = self.size.as_vec2() * 0.5 / self.px_per_block;
        if self.angle != 0.0 {
            r = Vec2::splat(r.length());
        }
        let (a, b) = (split(column(self.center - r)).0, split(column(self.center + r)).0);
        (a.y..=b.y).any(|z| (a.x..=b.x).any(|x| map.chunk(self.layer, IVec2::new(x, z)).is_some_and(|c| c.rev > since)))
    }
}

pub fn screen_to_world(v: &View, p: Vec2) -> Vec2 {
    let d = (p - v.size.as_vec2() * 0.5) / v.px_per_block;
    let (s, c) = v.angle.sin_cos();
    v.center + Vec2::new(d.x * c + d.y * s, -d.x * s + d.y * c)
}

pub fn world_to_screen(v: &View, w: Vec2) -> Vec2 {
    let d = w - v.center;
    let (s, c) = v.angle.sin_cos();
    Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c) * v.px_per_block + v.size.as_vec2() * 0.5
}

/// Новый центр при смене масштаба: точка мира под курсором остаётся под курсором.
pub fn zoom_around_cursor(v: &View, cursor: Vec2, zoom: f32) -> Vec2 {
    let n = View { px_per_block: zoom, ..*v };
    v.center + screen_to_world(v, cursor) - screen_to_world(&n, cursor)
}

/// Смещение от центра рамки, прижатое к её краю (`half` — половина стороны или радиус).
pub fn clamp_to_frame(d: Vec2, half: f32, round: bool) -> (Vec2, bool) {
    let far = if round { d.length() } else { d.abs().max_element() };
    if far <= half { (d, false) } else { (d * (half / far), true) }
}

/// Внутри ли пиксель круглой маски.
fn in_round(x: u32, y: u32, size: UVec2) -> bool {
    let r = size.min_element() as f32 * 0.5;
    (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - size.as_vec2() * 0.5).length_squared() <= r * r
}

/// Нарисовать вид в `out` (RGBA, `size.x * size.y * 4` байт; буфер переиспользуется).
pub fn compose_view(map: &MapData, v: &View, out: &mut Vec<u8>) {
    out.resize((v.size.x * v.size.y * 4) as usize, 0);
    let mut cached: Option<(IVec2, Option<&MapChunk>)> = None;
    let origin = screen_to_world(v, Vec2::splat(0.5));
    let dx = screen_to_world(v, Vec2::new(1.5, 0.5)) - origin;
    let dy = screen_to_world(v, Vec2::new(0.5, 1.5)) - origin;
    let mut px = out.as_chunks_mut::<4>().0.iter_mut();
    for y in 0..v.size.y {
        for x in 0..v.size.x {
            let Some(p) = px.next() else {
                return;
            };
            if v.round && !in_round(x, y, v.size) {
                *p = [0; 4];
                continue;
            }
            let (c, i) = split(column(origin + dx * x as f32 + dy * y as f32));
            let chunk = match cached {
                Some((k, m)) if k == c => m,
                _ => {
                    let m = map.chunk(v.layer, c);
                    cached = Some((c, m));
                    m
                }
            };
            let color = chunk.map(|m| m.colors[i]).filter(|q| q[3] != 0).unwrap_or(v.void);
            *p = color;
        }
    }
}

/// Как `compose_view`, но цвет между центрами соседних столбцов смешивается (миникарта, правка 2026-12-18:
/// «менее пиксельная»). Рядом с неоткрытым краем — без смешивания, чтобы край оставался чётким.
pub fn compose_smooth(map: &MapData, v: &View, out: &mut Vec<u8>) {
    out.resize((v.size.x * v.size.y * 4) as usize, 0);
    let mut cached: Option<(IVec2, Option<&MapChunk>)> = None;
    let mut at = |col: IVec2| -> Option<[u8; 4]> {
        let (c, i) = split(col);
        let chunk = match cached {
            Some((k, m)) if k == c => m,
            _ => {
                let m = map.chunk(v.layer, c);
                cached = Some((c, m));
                m
            }
        };
        chunk.map(|m| m.colors[i]).filter(|q| q[3] != 0)
    };
    let origin = screen_to_world(v, Vec2::splat(0.5));
    let dx = screen_to_world(v, Vec2::new(1.5, 0.5)) - origin;
    let dy = screen_to_world(v, Vec2::new(0.5, 1.5)) - origin;
    let mut px = out.as_chunks_mut::<4>().0.iter_mut();
    for y in 0..v.size.y {
        for x in 0..v.size.x {
            let Some(p) = px.next() else {
                return;
            };
            if v.round && !in_round(x, y, v.size) {
                *p = [0; 4];
                continue;
            }
            let q = origin + dx * x as f32 + dy * y as f32 - Vec2::splat(0.5);
            let base = q.floor();
            let f = q - base;
            let b = base.as_ivec2();
            let corners = [at(b), at(b + IVec2::X), at(b + IVec2::Y), at(b + IVec2::ONE)];
            *p = match corners {
                [Some(a), Some(bx), Some(by), Some(bxy)] => {
                    let mut c = [0u8; 4];
                    for k in 0..4 {
                        let top = a[k] as f32 + (bx[k] as f32 - a[k] as f32) * f.x;
                        let bottom = by[k] as f32 + (bxy[k] as f32 - by[k] as f32) * f.x;
                        c[k] = (top + (bottom - top) * f.y).round() as u8;
                    }
                    c
                }
                _ => at(column(q + Vec2::splat(0.5))).unwrap_or(v.void),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::data::tests::{Fake, open};
    use super::*;

    fn view() -> View {
        View {
            layer: Layer::Surface,
            center: Vec2::new(12.5, -7.25),
            px_per_block: 2.0,
            size: UVec2::new(64, 40),
            angle: 0.0,
            round: false,
            void: [0; 4],
        }
    }

    #[test]
    fn transforms_are_inverse_and_north_is_up() {
        for angle in [0.0f32, 0.7, -2.4] {
            let v = View { angle, ..view() };
            for p in [Vec2::ZERO, Vec2::new(3.0, 39.0), Vec2::new(60.0, 1.5)] {
                assert!(world_to_screen(&v, screen_to_world(&v, p)).distance(p) < 1e-3);
            }
            // Взгляд с этим yaw — вверх картинки.
            let forward = Vec2::new(-angle.sin(), -angle.cos());
            let s = world_to_screen(&v, v.center + forward * 5.0) - v.size.as_vec2() * 0.5;
            assert!(s.distance(Vec2::new(0.0, -10.0)) < 1e-3, "{s}");
        }
        let v = view();
        assert!(world_to_screen(&v, v.center + Vec2::X).x > 32.0);
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        for z in [0.125, 0.5, 3.0, 16.0] {
            let v = view();
            let cursor = Vec2::new(50.0, 4.0);
            let w = screen_to_world(&v, cursor);
            let n = View { center: zoom_around_cursor(&v, cursor, z), px_per_block: z, ..v };
            assert!(screen_to_world(&n, cursor).distance(w) < 1e-3);
        }
    }

    #[test]
    fn clamp_square_and_circle() {
        for round in [false, true] {
            assert_eq!(clamp_to_frame(Vec2::new(3.0, -4.0), 10.0, round), (Vec2::new(3.0, -4.0), false));
            for d in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                let (p, out) = clamp_to_frame(d * 50.0, 10.0, round);
                assert!(out && p.distance(d * 10.0) < 1e-4);
            }
        }
        for s in [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0)] {
            assert!(clamp_to_frame(s * 50.0, 10.0, false).0.distance(s * 10.0) < 1e-4);
            assert!(clamp_to_frame(s * 50.0, 10.0, true).0.distance(s.normalize() * 10.0) < 1e-4);
            // Угол квадрата внутри него, но вне круга.
            assert!(!clamp_to_frame(s * 9.0, 10.0, false).1);
            assert!(clamp_to_frame(s * 9.0, 10.0, true).1);
        }
    }

    #[test]
    fn composition_is_deterministic() {
        let mut m = MapData::default();
        open(&mut m, &Fake::default(), Layer::Surface, IVec2::new(12, -8), 6);
        let v = view();
        let (mut a, mut b) = (Vec::new(), vec![9u8; 3]);
        compose_view(&m, &v, &mut a);
        compose_view(&m, &v, &mut b);
        assert_eq!(a, b);
        assert_eq!(a.len(), 64 * 40 * 4);
        for (x, y) in [(32u32, 20u32), (30, 12), (0, 0), (43, 20)] {
            let at = ((y * 64 + x) * 4) as usize;
            let col = column(screen_to_world(&v, Vec2::new(x as f32 + 0.5, y as f32 + 0.5)));
            assert_eq!(a[at..at + 4], m.color(Layer::Surface, col), "{x},{y}");
        }
        assert_eq!(a[..4], [0; 4]);
        // Круг: углы прозрачные, неоткрытое внутри — фон.
        let r = View { round: true, size: UVec2::splat(40), void: [1, 2, 3, 99], layer: Layer::Mine(0), ..v };
        compose_view(&m, &r, &mut a);
        assert_eq!(a[..4], [0; 4]);
        let mid = (20 * 40 + 20) * 4;
        assert_eq!(a[mid..mid + 4], [1, 2, 3, 99]);
    }

    #[test]
    fn view_rebuilds_only_for_visible_changes() {
        let mut m = MapData::default();
        open(&mut m, &Fake::default(), Layer::Surface, IVec2::new(12, -8), 4);
        let v = view().snapped();
        let rev = m.rev();
        assert!(!v.touched(&m, rev));
        m.write(Layer::Surface, IVec2::new(900, 900), Some([1, 2, 3, 255]));
        m.write(Layer::Mine(0), IVec2::new(12, -8), Some([1, 2, 3, 255]));
        assert!(!v.touched(&m, rev));
        m.write(Layer::Surface, IVec2::new(12, -8), Some([1, 2, 3, 255]));
        assert!(v.touched(&m, rev));
    }
}
