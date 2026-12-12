//! Метки карты: данные, пиксельные значки, строка ввода, окно создания и правки.

use super::data::{Layer, MapData, column};
use super::{MapInput, MapUi, Z_MODAL, boxed, label};
use crate::camp::{layout, mine};
use crate::death_system::{self, BeaconSpot, DeathWaypoint, PlayerDied};
use crate::style::Fonts;
use crate::world::terrain;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const NAME_MAX: usize = 24;
/// Сторона значка метки, пикселей рисунка (квадрат 11 и обводка).
pub const ICON: f32 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum IconId {
    /// Квадрат с первой буквой названия, как метка смерти.
    #[default]
    Badge,
    Home,
    Pickaxe,
    Skull,
    Star,
    Flag,
    Lift,
    Diamond,
    /// Провал в дне: волна над тёмной дырой.
    Hole,
}

impl IconId {
    /// Значки на выбор в окне метки. `Hole` только у автометок тоннелей: в ряд не влезает.
    pub const ALL: [IconId; 8] =
        [IconId::Badge, IconId::Home, IconId::Pickaxe, IconId::Skull, IconId::Star, IconId::Flag, IconId::Lift, IconId::Diamond];

    /// Рисунок 7x7, строка — 7 бит слева направо.
    fn rows(self, letter: char) -> [u8; 7] {
        match self {
            IconId::Badge => glyph(letter).map(|r| r << 1),
            IconId::Home => [0b0001000, 0b0011100, 0b0111110, 0b1111111, 0b0111110, 0b0110110, 0b0110110],
            IconId::Pickaxe => [0b0111110, 0b1000111, 0b0000111, 0b0001101, 0b0011001, 0b0110001, 0b1100000],
            IconId::Skull => [0b0111110, 0b1111111, 0b1001001, 0b1001001, 0b1110111, 0b0111110, 0b0101010],
            IconId::Star => [0b0001000, 0b0001000, 0b1111111, 0b0111110, 0b0011100, 0b0110110, 0b0100010],
            IconId::Flag => [0b0110000, 0b0111100, 0b0111111, 0b0111100, 0b0110000, 0b0100000, 0b0100000],
            IconId::Lift => [0b0001000, 0b0011100, 0b0111110, 0b0000000, 0b0111110, 0b0011100, 0b0001000],
            IconId::Diamond => [0b0001000, 0b0011100, 0b0111110, 0b1111111, 0b0111110, 0b0011100, 0b0001000],
            IconId::Hole => [0b0110011, 0b1001100, 0b0000000, 0b0111110, 0b1111111, 0b1111111, 0b0111110],
        }
    }
}

/// Буквы 5x7: цифры и D из метки смерти, остальные здесь. Незнакомый знак — «?».
fn glyph(c: char) -> [u8; 7] {
    let c = c.to_uppercase().next().unwrap_or('?');
    // Кириллица, которая выглядит как латиница.
    let c = match c {
        'А' => 'A',
        'В' => 'B',
        'Е' | 'Ё' => 'E',
        'З' => '3',
        'К' => 'K',
        'М' => 'M',
        'Н' => 'H',
        'О' => 'O',
        'Р' => 'P',
        'С' => 'C',
        'Т' => 'T',
        'Х' => 'X',
        'Й' => 'И',
        c => c,
    };
    match c {
        '0'..='9' => death_system::glyph(c),
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        'Б' => [0x1F, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x1E],
        'Г' => [0x1F, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10],
        'Д' => [0x06, 0x0A, 0x0A, 0x0A, 0x0A, 0x1F, 0x11],
        'Ж' => [0x15, 0x15, 0x0E, 0x04, 0x0E, 0x15, 0x15],
        'И' => [0x11, 0x11, 0x13, 0x15, 0x19, 0x11, 0x11],
        'Л' => [0x07, 0x09, 0x09, 0x09, 0x09, 0x11, 0x11],
        'П' => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11],
        'У' => [0x11, 0x11, 0x11, 0x0F, 0x01, 0x11, 0x0E],
        'Ф' => [0x04, 0x0E, 0x15, 0x15, 0x0E, 0x04, 0x04],
        'Ц' => [0x12, 0x12, 0x12, 0x12, 0x12, 0x1F, 0x01],
        'Ч' => [0x11, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x01],
        'Ш' => [0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x1F],
        'Щ' => [0x15, 0x15, 0x15, 0x15, 0x15, 0x1F, 0x01],
        'Ъ' | 'Ь' => [0x10, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x1E],
        'Ы' => [0x11, 0x11, 0x11, 0x1D, 0x15, 0x15, 0x1D],
        'Э' => [0x1E, 0x01, 0x01, 0x0F, 0x01, 0x01, 0x1E],
        'Ю' => [0x12, 0x15, 0x15, 0x1D, 0x15, 0x15, 0x12],
        'Я' => [0x0F, 0x11, 0x11, 0x0F, 0x05, 0x09, 0x11],
        _ => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Manual,
    Death,
    Base,
    Lift,
    /// Метка от /locate (одна).
    Locate,
    /// Вход в подводные тоннели: ставится сам, когда его колонка открыта.
    SeaCave,
}

/// `Vec3` в сохранении — просто три числа.
mod vec3 {
    use bevy::math::Vec3;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &Vec3, s: S) -> Result<S::Ok, S::Error> {
        v.to_array().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec3, D::Error> {
        <[f32; 3]>::deserialize(d).map(Vec3::from_array)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waypoint {
    pub id: u32,
    pub name: String,
    #[serde(with = "vec3")]
    pub pos: Vec3,
    pub layer: Layer,
    /// Цвет RGB (байтами: так он пишется в сохранение без потерь).
    pub color: [u8; 3],
    pub icon: IconId,
    pub visible: bool,
    pub kind: Kind,
}

impl Waypoint {
    fn letter(&self) -> char {
        if self.kind == Kind::Death { 'D' } else { self.name.chars().next().unwrap_or('?') }
    }

    /// Картинка этой метки (ключ кэша).
    pub fn look(&self) -> Look {
        Look { icon: self.icon, letter: if self.icon == IconId::Badge { self.letter() } else { ' ' }, color: self.color }
    }
}

#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waypoints(pub Vec<Waypoint>);

/// 16 ярких цветов окна.
pub const PALETTE: [[u8; 3]; 16] = [
    [255, 59, 48],
    [255, 106, 0],
    [255, 159, 10],
    [255, 214, 10],
    [190, 242, 60],
    [51, 255, 102],
    [0, 200, 120],
    [0, 220, 220],
    [60, 170, 255],
    [46, 92, 255],
    [124, 77, 255],
    [191, 90, 242],
    [255, 79, 216],
    [255, 120, 150],
    [255, 255, 255],
    [160, 110, 70],
];

const BASE_COLOR: [u8; 3] = [51, 255, 102];
const LIFT_COLOR: [u8; 3] = [255, 214, 10];
const SEA_CAVE_COLOR: [u8; 3] = [64, 220, 230];

impl Waypoints {
    fn next_id(&self) -> u32 {
        self.0.iter().map(|w| w.id).max().unwrap_or(0) + 1
    }

    pub fn get(&self, id: u32) -> Option<&Waypoint> {
        self.0.iter().find(|w| w.id == id)
    }

    /// Видимые метки слоя.
    pub fn on(&self, layer: Layer) -> impl Iterator<Item = &Waypoint> {
        self.0.iter().filter(move |w| w.visible && w.layer == layer)
    }

    /// Первое свободное «Метка N».
    fn free_name(&self) -> String {
        (1..).map(|n| format!("Метка {n}")).find(|s| self.0.iter().all(|w| w.name != *s)).unwrap_or_default()
    }

    fn auto(&mut self, kind: Kind, name: &str, pos: Vec3, color: [u8; 3], icon: IconId) {
        let layer = Layer::at(pos);
        if !self.0.iter().any(|w| w.kind == kind && w.layer == layer) {
            let id = self.next_id();
            self.0.push(Waypoint { id, name: name.into(), pos, layer, color, icon, visible: true, kind });
        }
    }

    /// База известна всегда, входы лифта — когда их колонка открыта. `true` — добавилось.
    pub fn ensure_auto(&mut self, map: &MapData) -> bool {
        let n = self.0.len();
        let at = |p: Vec2| Vec3::new(p.x, terrain::surface_y(p.x, p.y), p.y);
        self.auto(Kind::Base, "База", at(layout::GAZEBO), BASE_COLOR, IconId::Home);
        let col = column(layout::MINE);
        for l in std::iter::once(Layer::Surface).chain((0..mine::FLOORS as u8).map(Layer::Mine)) {
            if !map.explored(l, col) {
                continue;
            }
            match l {
                Layer::Surface => self.auto(Kind::Lift, "Лифт", at(layout::MINE), LIFT_COLOR, IconId::Lift),
                Layer::Mine(f) => {
                    let p = Vec3::new(layout::MINE.x, mine::level_y(f as usize), layout::MINE.y);
                    self.auto(Kind::Lift, &format!("Лифт, этаж {}", f + 1), p, LIFT_COLOR, IconId::Lift);
                }
            }
        }
        // Входы в подводные тоннели: у каждого своя метка, когда открыта его колонка.
        for e in crate::seacave::caves().iter().flat_map(|c| c.entrances.iter().copied()) {
            if map.explored(Layer::Surface, column(e.xz()))
                && !self.0.iter().any(|w| w.kind == Kind::SeaCave && w.pos.xz().distance(e.xz()) < 2.0)
            {
                let id = self.next_id();
                self.0.push(Waypoint {
                    id,
                    name: "Тоннели".into(),
                    pos: e,
                    layer: Layer::Surface,
                    color: SEA_CAVE_COLOR,
                    icon: IconId::Hole,
                    visible: true,
                    kind: Kind::SeaCave,
                });
            }
        }
        self.0.len() != n
    }

    /// Метка смерти одна: новая заменяет старую.
    pub fn set_death(&mut self, d: DeathWaypoint) {
        self.0.retain(|w| w.kind != Kind::Death);
        let id = self.next_id();
        self.0.push(Waypoint {
            id,
            name: "Место смерти".into(),
            pos: d.pos,
            layer: Layer::at(d.pos),
            color: rgb(d.color),
            icon: IconId::Badge,
            visible: true,
            kind: Kind::Death,
        });
    }

    /// Из сохранения. Старое сохранение с маяком, но без меток: метка смерти берётся из маяка.
    pub fn restore(list: Vec<Waypoint>, beacon: Option<DeathWaypoint>) -> Self {
        let mut w = Waypoints(list);
        if let Some(b) = beacon
            && !w.0.iter().any(|w| w.kind == Kind::Death)
        {
            w.set_death(b);
        }
        w
    }
}

pub fn rgb(c: Color) -> [u8; 3] {
    let c = c.to_srgba();
    [c.red, c.green, c.blue].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn on_death(mut died: MessageReader<PlayerDied>, spot: Res<BeaconSpot>, mut points: ResMut<Waypoints>) {
    if died.read().count() > 0
        && let Some(d) = spot.0
    {
        points.set_death(d);
    }
}

// ---------- Значки ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    icon: IconId,
    letter: char,
    color: [u8; 3],
}

/// Нарисованные значки.
#[derive(Resource, Default)]
pub struct Icons(HashMap<Look, Handle<Image>>);

impl Icons {
    pub fn get(&mut self, images: &mut Assets<Image>, look: Look) -> Handle<Image> {
        self.0.entry(look).or_insert_with(|| images.add(draw_icon(look))).clone()
    }
}

/// Значок 13x13 в стиле метки смерти. На светлом рисунок тёмный, на тёмном белый.
fn draw_icon(l: Look) -> Image {
    let [r, g, b] = l.color;
    let light = 0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32;
    let mark = if light > 130.0 { death_system::DARK } else { death_system::WHITE };
    death_system::badge([r, g, b, 255], mark, l.icon.rows(l.letter), false, true).image()
}

// ---------- Строка ввода ----------

/// Поле ввода: текст и место курсора (в знаках).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextField {
    pub text: String,
    pub caret: usize,
    max: usize,
    numeric: bool,
}

impl TextField {
    pub fn new(text: &str, max: usize, numeric: bool) -> Self {
        Self { caret: text.chars().count(), text: text.into(), max, numeric }
    }

    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |c| c.0)
    }

    pub fn insert(&mut self, s: &str) {
        for c in s.chars() {
            let ok = !c.is_control() && (!self.numeric || c.is_ascii_digit() || (c == '-' && self.caret == 0 && !self.text.starts_with('-')));
            if ok && self.text.chars().count() < self.max {
                let at = self.byte(self.caret);
                self.text.insert(at, c);
                self.caret += 1;
            }
        }
    }

    /// Клавиша правки. `false` — не наша.
    pub fn key(&mut self, k: &Key) -> bool {
        let len = self.text.chars().count();
        match k {
            Key::Character(s) => self.insert(s),
            Key::Space => self.insert(" "),
            Key::Backspace if self.caret > 0 => {
                self.caret -= 1;
                self.text.remove(self.byte(self.caret));
            }
            Key::Delete if self.caret < len => {
                self.text.remove(self.byte(self.caret));
            }
            Key::Backspace | Key::Delete => {}
            Key::ArrowLeft => self.caret = self.caret.saturating_sub(1),
            Key::ArrowRight => self.caret = (self.caret + 1).min(len),
            Key::Home => self.caret = 0,
            Key::End => self.caret = len,
            _ => return false,
        }
        true
    }

    /// Текст с курсором.
    fn shown(&self, focus: bool) -> String {
        let mut s = self.text.clone();
        if focus {
            s.insert(self.byte(self.caret), '|');
        }
        s
    }
}

// ---------- Окно метки ----------

/// Открытое окно создания или правки.
#[derive(Clone, Debug, PartialEq)]
pub struct Modal {
    /// `None` — новая метка.
    id: Option<u32>,
    kind: Kind,
    layer: Layer,
    pos: Vec3,
    /// Название, X, Y, Z.
    fields: [TextField; 4],
    focus: Option<usize>,
    color: [u8; 3],
    icon: IconId,
    visible: bool,
}

impl Modal {
    fn make(id: Option<u32>, w: &Waypoint) -> Self {
        let num = |v: f32| TextField::new(&(v.floor() as i32).to_string(), 6, true);
        Modal {
            id,
            kind: w.kind,
            layer: w.layer,
            pos: w.pos,
            fields: [TextField::new(&w.name, NAME_MAX, false), num(w.pos.x), num(w.pos.y), num(w.pos.z)],
            focus: (w.kind == Kind::Manual).then_some(0),
            color: w.color,
            icon: w.icon,
            visible: w.visible,
        }
    }

    pub fn create(points: &Waypoints, pos: Vec3, layer: Layer) -> Self {
        let id = points.next_id();
        Self::make(
            None,
            &Waypoint {
                id,
                name: points.free_name(),
                pos,
                layer,
                color: PALETTE[(id as usize * 5) % 14],
                icon: IconId::Badge,
                visible: true,
                kind: Kind::Manual,
            },
        )
    }

    pub fn edit(w: &Waypoint) -> Self {
        Self::make(Some(w.id), w)
    }

    /// Точка из полей; неправильное число — прежнее значение. Непоменянное поле не округляется.
    fn target(&self) -> Vec3 {
        let axis = |i: usize, old: f32| match self.fields[i].text.parse::<f32>() {
            Ok(v) if v != old.floor() => v,
            _ => old,
        };
        Vec3::new(axis(1, self.pos.x), axis(2, self.pos.y), axis(3, self.pos.z))
    }

    /// Записать метку. Служебным меняются только цвет, значок и видимость.
    pub fn save(&self, points: &mut Waypoints) {
        let name = self.fields[0].text.trim().to_string();
        match self.id {
            None => {
                let (id, pos) = (points.next_id(), self.target());
                let name = if name.is_empty() { points.free_name() } else { name };
                // Слой — тот, где создавали: метка с карты этажа остаётся на нём.
                points.0.push(Waypoint { id, name, pos, layer: self.layer, color: self.color, icon: self.icon, visible: self.visible, kind: Kind::Manual });
            }
            Some(id) => {
                let pos = self.target();
                let Some(w) = points.0.iter_mut().find(|w| w.id == id) else {
                    return;
                };
                (w.color, w.icon, w.visible) = (self.color, self.icon, self.visible);
                if w.kind == Kind::Manual {
                    if !name.is_empty() {
                        w.name = name;
                    }
                    w.pos = pos;
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Focus(usize),
    Color(usize),
    Icon(usize),
    Visible,
    Save,
    Delete,
    Cancel,
}

/// Что нарисовано и куда можно нажать.
#[derive(Resource, Default)]
pub struct ModalView {
    zones: Vec<(Rect, Act)>,
    shown: Option<(Modal, Option<Act>, Vec2)>,
}

#[derive(Component)]
pub struct ModalRoot;

const W: f32 = 448.0;
const H: f32 = 396.0;

/// Нажатия в окне: мышь по зонам, клавиши в поле.
pub fn modal_input(input: Res<MapInput>, view: Res<ModalView>, mut ui: ResMut<MapUi>, mut points: ResMut<Waypoints>) {
    if ui.modal.is_none() || ui.just_opened {
        return;
    }
    let mut done: Option<Act> = None;
    let hit = input.cursor.and_then(|c| view.zones.iter().rev().find(|z| z.0.contains(c)).map(|z| z.1));
    {
        let Some(m) = ui.modal.as_mut() else {
            return;
        };
        if input.mouse.just_pressed(MouseButton::Left) {
            match hit {
                Some(Act::Focus(i)) => m.focus = Some(i),
                Some(Act::Color(i)) => m.color = PALETTE[i],
                Some(Act::Icon(i)) => m.icon = IconId::ALL[i],
                Some(Act::Visible) => m.visible = !m.visible,
                Some(a) => done = Some(a),
                None => m.focus = None,
            }
        }
        for ev in &input.typed {
            match &ev.logical_key {
                Key::Enter => done = Some(Act::Save),
                Key::Escape => done = Some(Act::Cancel),
                Key::Tab if m.kind == Kind::Manual => m.focus = Some(m.focus.map_or(0, |f| (f + 1) % 4)),
                k => {
                    if let Some(f) = m.focus.and_then(|f| m.fields.get_mut(f)) {
                        f.key(k);
                    }
                }
            }
        }
    }
    let Some(act) = done else {
        return;
    };
    if let Some(m) = ui.modal.take() {
        match act {
            Act::Save => m.save(&mut points),
            Act::Delete if m.kind == Kind::Manual => points.0.retain(|w| Some(w.id) != m.id),
            _ => {}
        }
    }
}

/// Перерисовать окно, когда что-то в нём поменялось.
#[allow(clippy::too_many_arguments)]
pub fn modal_draw(
    mut commands: Commands,
    ui: Res<MapUi>,
    input: Res<MapInput>,
    fonts: Res<Fonts>,
    mut view: ResMut<ModalView>,
    mut icons: ResMut<Icons>,
    mut images: ResMut<Assets<Image>>,
    window: Query<&Window, With<PrimaryWindow>>,
    roots: Query<Entity, With<ModalRoot>>,
) {
    let Some(m) = &ui.modal else {
        if view.shown.is_some() {
            view.shown = None;
            view.zones.clear();
            // Само окно доигрывает закрытие в `modal_anim`.
            for e in &roots {
                commands.entity(e).insert(ModalClosing);
            }
        }
        return;
    };
    let Ok(win) = window.single() else {
        return;
    };
    let size = Vec2::new(win.width(), win.height());
    let hover = input.cursor.and_then(|c| view.zones.iter().rev().find(|z| z.0.contains(c)).map(|z| z.1));
    let key = Some((m.clone(), hover, size));
    if view.shown == key {
        return;
    }
    view.shown = key;
    for e in &roots {
        commands.entity(e).despawn();
    }
    let o = ((size - Vec2::new(W, H)) * 0.5).floor().max(Vec2::ZERO);
    let mut zones: Vec<(Rect, Act)> = Vec::new();
    let manual = m.kind == Kind::Manual;
    let root = (
        ModalRoot,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
        GlobalZIndex(Z_MODAL),
    );
    commands.spawn(root).with_children(|r| {
    r.spawn((ModalBody, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, UiTransform::default())).with_children(|p| {
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_corners(o + Vec2::new(x, y), o + Vec2::new(x + w, y + h));
        let edge = |a: Act| if hover == Some(a) { super::ACCENT } else { super::LINE };
        boxed(p, at(0.0, 0.0, W, H), super::DARK, super::LINE);
        let title = match (m.id, manual) {
            (None, _) => "Новая метка".to_string(),
            (_, true) => "Метка".to_string(),
            _ => m.fields[0].text.clone(),
        };
        label(p, &fonts, at(16.0, 10.0, W, 24.0).min, 20.0, &format!("{title} · {}", m.layer.name()), Color::WHITE);
        let field = |p: &mut ChildSpawnerCommands, zones: &mut Vec<(Rect, Act)>, i: usize, r: Rect, name: &str| {
            label(p, &fonts, r.min - Vec2::Y * 18.0, 14.0, name, super::GRAY);
            let focus = m.focus == Some(i);
            let border = if focus { super::ACCENT } else { edge(Act::Focus(i)) };
            boxed(p, r, if manual { super::FIELD } else { super::DARK }, if manual { border } else { super::LINE });
            let color = if manual { Color::WHITE } else { super::GRAY };
            label(p, &fonts, r.min + Vec2::new(8.0, 5.0), 18.0, &m.fields[i].shown(focus), color);
            if manual {
                zones.push((r, Act::Focus(i)));
            }
        };
        field(p, &mut zones, 0, at(16.0, 58.0, W - 32.0, 32.0), "Название");
        for (k, n) in ["X", "Y", "Z"].into_iter().enumerate() {
            field(p, &mut zones, k + 1, at(16.0 + 142.0 * k as f32, 116.0, 132.0, 32.0), n);
        }
        label(p, &fonts, at(16.0, 156.0, 0.0, 0.0).min, 14.0, "Цвет", super::GRAY);
        for (i, c) in PALETTE.iter().enumerate() {
            let r = at(16.0 + 52.0 * (i % 8) as f32, 176.0 + 30.0 * (i / 8) as f32, 50.0, 26.0);
            let border = if m.color == *c { Color::WHITE } else { edge(Act::Color(i)) };
            boxed(p, r, Color::srgb_u8(c[0], c[1], c[2]), border);
            zones.push((r, Act::Color(i)));
        }
        label(p, &fonts, at(16.0, 238.0, 0.0, 0.0).min, 14.0, "Значок", super::GRAY);
        for (i, id) in IconId::ALL.into_iter().enumerate() {
            let r = at(16.0 + 52.0 * i as f32, 258.0, 50.0, 46.0);
            let border = if m.icon == id { Color::WHITE } else { edge(Act::Icon(i)) };
            boxed(p, r, super::FIELD, border);
            let letter = match (id, m.kind) {
                (IconId::Badge, Kind::Death) => 'D',
                (IconId::Badge, _) => m.fields[0].text.trim().chars().next().unwrap_or('?'),
                _ => ' ',
            };
            let img = icons.get(&mut images, Look { icon: id, letter, color: m.color });
            super::picture(p, Rect::from_corners(r.min + Vec2::new(5.5, 3.5), r.min + Vec2::new(44.5, 42.5)), img);
            zones.push((r, Act::Icon(i)));
        }
        let mut button = |p: &mut ChildSpawnerCommands, r: Rect, text: &str, a: Act| {
            boxed(p, r, super::FIELD, edge(a));
            label(p, &fonts, r.min + Vec2::new(10.0, 5.0), 17.0, text, if hover == Some(a) { super::ACCENT } else { Color::WHITE });
            zones.push((r, a));
        };
        button(p, at(16.0, 314.0, 416.0, 30.0), if m.visible { "Показывать на картах: да" } else { "Показывать на картах: нет" }, Act::Visible);
        button(p, at(16.0, 354.0, 132.0, 30.0), "Сохранить", Act::Save);
        if manual && m.id.is_some() {
            button(p, at(158.0, 354.0, 132.0, 30.0), "Удалить", Act::Delete);
        }
        button(p, at(300.0, 354.0, 132.0, 30.0), "Отмена", Act::Cancel);
    });
    });
    view.zones = zones;
}

/// Содержимое окна метки (его двигает анимация).
#[derive(Component)]
pub struct ModalBody;

/// Окно закрывают: доиграть и убрать.
#[derive(Component)]
pub struct ModalClosing;

/// Окно метки плавно вырастает и въезжает снизу, при закрытии — обратно, подложка темнеет вместе с ним.
pub fn modal_anim(
    mut commands: Commands,
    time: Res<Time>,
    mut roots: Query<(Entity, &mut BackgroundColor, &Children, Has<ModalClosing>), With<ModalRoot>>,
    mut bodies: Query<&mut UiTransform, With<ModalBody>>,
    mut t: Local<f32>,
) {
    let open = roots.iter().any(|r| !r.3);
    if roots.is_empty() {
        *t = 0.0;
        return;
    }
    let dt = time.delta_secs().min(0.05);
    *t = if open { (*t + dt / 0.24).min(1.0) } else { (*t - dt / 0.14).max(0.0) };
    // Вперёд с лёгким перелётом, назад — просто плавно.
    let x = *t - 1.0;
    let k = if open { 1.0 + 2.2 * x * x * x + 1.2 * x * x } else { *t * *t };
    for (e, mut bg, kids, closing) in &mut roots {
        if closing && (open || *t <= 0.0) {
            commands.entity(e).despawn();
            continue;
        }
        bg.0 = Color::srgba(0.0, 0.0, 0.0, 0.45 * *t);
        for c in kids.iter() {
            if let Ok(mut tf) = bodies.get_mut(c) {
                *tf = UiTransform { translation: Val2::px(0.0, 40.0 * (1.0 - k)), scale: Vec2::splat((0.6 + 0.4 * k).max(0.01)), ..default() };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wp(points: &mut Waypoints, kind: Kind) -> u32 {
        let id = points.next_id();
        let w = Waypoint {
            id,
            name: "Дом \"1\"".into(),
            pos: Vec3::new(1.5, 17.25, -3.0),
            layer: Layer::Surface,
            color: [255, 59, 48],
            icon: IconId::Star,
            visible: true,
            kind,
        };
        points.0.push(w);
        id
    }

    #[test]
    fn text_field_edits() {
        let mut f = TextField::new("Дом", 5, false);
        f.key(&Key::Backspace);
        assert_eq!(f.text, "До");
        f.key(&Key::ArrowLeft);
        f.key(&Key::Character("ж".into()));
        assert_eq!((f.text.as_str(), f.caret), ("Джо", 2));
        assert_eq!(f.shown(true), "Дж|о");
        f.key(&Key::Home);
        f.key(&Key::Backspace);
        f.key(&Key::Delete);
        assert_eq!(f.text, "жо");
        f.key(&Key::End);
        f.key(&Key::Delete);
        f.key(&Key::Space);
        f.insert("длинно");
        assert_eq!(f.text, "жо дл");
        assert!(!f.key(&Key::F5));
        f.insert("\n\t");
        assert_eq!(f.text, "жо дл");
    }

    #[test]
    fn numeric_field_takes_only_numbers() {
        let mut f = TextField::new("", 6, true);
        f.insert("-a1-2.3");
        assert_eq!(f.text, "-123");
        f.key(&Key::Home);
        f.insert("-");
        assert_eq!(f.text, "-123");
    }

    #[test]
    fn create_edit_delete() {
        let mut p = Waypoints::default();
        let mut m = Modal::create(&p, Vec3::new(10.75, 20.0, -5.5), Layer::Surface);
        assert_eq!(m.fields[0].text, "Метка 1");
        m.fields[1].text = "40".into();
        m.fields[3].text = "-".into();
        m.save(&mut p);
        assert_eq!(p.0[0].pos, Vec3::new(40.0, 20.0, -5.5), "пустое и прежнее поле не портят точку");
        assert_eq!(Modal::create(&p, Vec3::ZERO, Layer::Mine(1)).fields[0].text, "Метка 2");
        let mut m = Modal::edit(&p.0[0]);
        m.fields[0].text = "  Клад ".into();
        m.visible = false;
        m.save(&mut p);
        assert_eq!((p.0[0].name.as_str(), p.0[0].visible), ("Клад", false));
        assert_eq!(p.on(Layer::Surface).count(), 0);
    }

    #[test]
    fn auto_waypoints_keep_name_and_place() {
        let mut p = Waypoints::default();
        let id = wp(&mut p, Kind::Base);
        let old = p.0[0].clone();
        let mut m = Modal::edit(&p.0[0]);
        m.fields[0].text = "Другое".into();
        m.fields[1].text = "999".into();
        m.color = PALETTE[8];
        m.save(&mut p);
        let w = p.get(id).unwrap();
        assert_eq!((w.name.clone(), w.pos, w.color), (old.name, old.pos, PALETTE[8]));
    }

    #[test]
    fn death_is_single_and_restored_from_old_beacon() {
        let mut p = Waypoints::default();
        wp(&mut p, Kind::Manual);
        let d = |x: f32, y: f32| DeathWaypoint { pos: Vec3::new(x, y, 0.0), color: Color::srgb_u8(255, 0, 20) };
        p.set_death(d(1.0, 15.0));
        p.set_death(d(2.0, -18.0));
        let dead: Vec<_> = p.0.iter().filter(|w| w.kind == Kind::Death).collect();
        assert_eq!(dead.len(), 1);
        assert_eq!((dead[0].layer, dead[0].color), (Layer::Mine(0), [255, 0, 20]));
        let r = Waypoints::restore(Vec::new(), Some(d(5.0, 15.0)));
        assert_eq!(r.0[0].pos.x, 5.0);
        let same = Waypoints::restore(p.0.clone(), Some(d(9.0, 15.0)));
        assert_eq!(same, p);
    }

    #[test]
    fn sea_cave_entrance_marked_once_when_explored() {
        let _g = terrain::lock_seed(12345);
        let e = crate::seacave::caves()[0].entrances[0];
        let mut p = Waypoints::default();
        let mut m = MapData::default();
        p.ensure_auto(&m);
        assert!(!p.0.iter().any(|w| w.kind == Kind::SeaCave), "не открыт — метки нет");
        m.write(Layer::Surface, column(e.xz()), Some([1, 1, 1, 255]));
        assert!(p.ensure_auto(&m));
        assert!(!p.ensure_auto(&m), "второй раз не добавляется");
        let marks: Vec<_> = p.0.iter().filter(|w| w.kind == Kind::SeaCave).collect();
        assert!(!marks.is_empty() && marks.iter().all(|w| w.icon == IconId::Hole && w.layer == Layer::Surface));
    }

    #[test]
    fn base_always_lift_when_explored() {
        let mut p = Waypoints::default();
        let mut m = MapData::default();
        assert!(p.ensure_auto(&m));
        assert_eq!(p.0.len(), 1);
        let col = column(layout::MINE);
        m.write(Layer::Surface, col, Some([1, 1, 1, 255]));
        m.write(Layer::Mine(1), col, Some([1, 1, 1, 255]));
        assert!(p.ensure_auto(&m));
        let lifts: Vec<_> = p.0.iter().filter(|w| w.kind == Kind::Lift).map(|w| w.layer).collect();
        assert_eq!(lifts, vec![Layer::Surface, Layer::Mine(1)]);
        assert!(!p.ensure_auto(&m), "второй раз не добавляются");
    }

    #[test]
    fn serde_roundtrip() {
        let mut p = Waypoints::default();
        wp(&mut p, Kind::Manual);
        wp(&mut p, Kind::Death);
        let text = ron::to_string(&p).unwrap();
        assert_eq!(ron::from_str::<Waypoints>(&text).unwrap(), p);
        assert_eq!(ron::from_str::<Waypoints>("([])").unwrap(), Waypoints::default());
    }

    #[test]
    fn icons_have_outline_and_fill() {
        let img = draw_icon(Look { icon: IconId::Badge, letter: 'м', color: [51, 255, 102] });
        assert_eq!((img.width(), img.height()), (13, 13));
        let d = img.data.unwrap();
        assert_eq!(d[..4], death_system::DARK);
        assert_eq!(d[(13 + 1) * 4..(13 + 1) * 4 + 4], [51, 255, 102, 255]);
        assert_ne!(glyph('Я'), glyph('?'));
        assert_eq!(glyph('в'), glyph('B'));
    }
}
