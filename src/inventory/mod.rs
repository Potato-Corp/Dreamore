//! Инвентарь: 36 клеток (первые 9 — хотбар внизу экрана), выбор клетки цифрами и колёсиком,
//! окно инвентаря на E с перетаскиванием стопок мышью.

pub mod catalog;
pub mod icons;
pub mod items;
pub mod mods;
pub mod skin;
pub(crate) mod ui;

use crate::chat::chat_closed;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
pub use items::{Item, Tool};
pub use mods::Mods;
pub use ui::ItemIcons;

/// Выбросить стопку. `at` — откуда и с какой скоростью; `None` — бросок из рук игрока.
#[derive(Message, Clone, Copy, Debug)]
pub struct DropItem {
    pub stack: Stack,
    pub at: Option<(Vec3, Vec3)>,
    /// Лежит спокойно: не крутится и не искрит (брошен на Q).
    pub calm: bool,
}

pub const HOTBAR: usize = 9;
pub const SLOTS: usize = 36;
/// Клеток в сундуке (две строки по 9). В окне у них номера `SLOTS..SLOTS + CHEST_SLOTS`.
pub const CHEST_SLOTS: usize = 18;

/// Открытый сундук: его клетки в окне инвентаря (сундук-сущность держит копию, см. craft).
#[derive(Resource, Default)]
pub struct ChestView {
    pub open: Option<Entity>,
    pub slots: [Option<Stack>; CHEST_SLOTS],
    /// Открытая наковальня и её клетки: две входные и результат (его считает `anvil`).
    pub anvil_open: Option<Entity>,
    pub anvil: [Option<Stack>; 3],
    /// Открытый костёр: решётка, топливо и поленья, которые ещё не дошли до него (см. `qol::campfire`).
    pub fire_open: Option<Entity>,
    pub fire: [Option<Stack>; FIRE_SLOTS],
    pub fire_fuel: f32,
    pub fire_logs: u32,
    /// Открытый слесарный стол или стекольная печь, сетка 3×3 и результат (`building::crafting_ui`).
    pub bench_open: Option<crate::building::blocks::Block>,
    pub bench: [Option<Stack>; 10],
}

/// Номера клеток наковальни в окне.
pub const ANVIL: usize = SLOTS + CHEST_SLOTS;
pub const ANVIL_OUT: usize = ANVIL + 2;
/// Клетки решётки костра.
pub const FIRE: usize = ANVIL_OUT + 1;
pub const FIRE_SLOTS: usize = 4;
/// Сетка 3×3 и её результат.
pub const BENCH: usize = FIRE + FIRE_SLOTS;
pub const BENCH_OUT: usize = BENCH + 9;
/// Номер клетки второй руки в окне и на экране.
pub const OFF: usize = 100;

impl ChestView {
    /// Положить стопку в сундук (доливая похожие). Возвращает, сколько не влезло.
    pub fn put(&mut self, s: Stack) -> u32 {
        pour(&mut self.slots, s)
    }
}

/// Разложить стопку по клеткам: сначала долить похожие, потом в пустые. Возвращает, сколько не влезло.
pub fn pour(cells: &mut [Option<Stack>], s: Stack) -> u32 {
    let mut left = s.count;
    let max = s.item.max_stack();
    for c in cells.iter_mut().flatten() {
        if c.same(&s) && c.wear == s.wear && c.count < max {
            let n = (max - c.count).min(left);
            c.count += n;
            left -= n;
        }
    }
    for c in cells.iter_mut() {
        if left == 0 {
            break;
        }
        if c.is_none() {
            let n = left.min(max);
            *c = Some(Stack { count: n, ..s });
            left -= n;
        }
    }
    left
}

/// Стопки больше предела (пластинки из старых сохранений, где их было до 16 в клетке):
/// лишнее раскладывается по пустым клеткам; не влезло — остаётся в своей клетке.
pub fn unstack_over(cells: &mut [Option<Stack>]) {
    for i in 0..cells.len() {
        let Some(s) = cells[i] else { continue };
        let max = s.item.max_stack();
        if s.count <= max {
            continue;
        }
        cells[i] = Some(Stack { count: max, ..s });
        let left = pour(cells, Stack { count: s.count - max, ..s });
        if let Some(c) = cells[i].as_mut() {
            c.count += left;
        }
    }
}

/// Есть ли стопки больше предела.
pub fn over_stacked(cells: &[Option<Stack>]) -> bool {
    cells.iter().flatten().any(|s| s.count > s.item.max_stack())
}

/// Клетка окна по номеру: инвентарь или открытый сундук.
pub fn slot_mut<'a>(inv: &'a mut Inventory, chest: &'a mut ChestView, i: usize) -> &'a mut Option<Stack> {
    if i == OFF { &mut inv.off } else if i >= BENCH { &mut chest.bench[i - BENCH] } else if i >= FIRE { &mut chest.fire[i - FIRE] } else if i >= ANVIL { &mut chest.anvil[i - ANVIL] } else if i >= SLOTS { &mut chest.slots[i - SLOTS] } else { &mut inv.slots[i] }
}

pub fn slot_at(inv: &Inventory, chest: &ChestView, i: usize) -> Option<Stack> {
    if i == OFF { inv.off } else if i >= BENCH { chest.bench.get(i - BENCH).copied().flatten() } else if i >= FIRE { chest.fire.get(i - FIRE).copied().flatten() } else if i >= ANVIL { chest.anvil.get(i - ANVIL).copied().flatten() } else if i >= SLOTS { chest.slots.get(i - SLOTS).copied().flatten() } else { inv.slots[i] }
}

/// Получен ресурс: иконка вылетает из точки `at` в мире и летит в клетку,
/// предметы добавляются в инвентарь, когда она долетит.
#[derive(Message, Clone, Copy, Debug)]
pub struct Gain {
    pub item: Item,
    pub count: u32,
    pub at: Vec3,
    /// Износ инструмента (подобранный с земли сохраняет свой).
    pub wear: u16,
    /// Улучшения и имя; `None` — новый предмет.
    pub mods: Option<Mods>,
}

impl Gain {
    pub fn stack(&self) -> Stack {
        Stack { wear: self.wear, mods: self.mods.unwrap_or(Mods::fresh(self.item)), ..Stack::new(self.item, self.count) }
    }
}

/// Инструмент попал во что-то (или удочка заброшена): тратится прочность.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToolUsed {
    pub tool: Tool,
}

/// Короткое сообщение над хотбаром вместо названия предмета (например, «Яма: шар»).
#[derive(Resource, Default)]
pub struct Notice(pub Option<String>);

/// Стопка одинаковых предметов в клетке.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stack {
    pub item: Item,
    pub count: u32,
    /// Износ инструмента: 0 — новый, `Item::max_wear` — сломан.
    pub wear: u16,
    /// Улучшения с наковальни и своё имя.
    pub mods: Mods,
}

impl Stack {
    pub fn new(item: Item, count: u32) -> Self {
        Self {
            item,
            count,
            wear: 0,
            mods: Mods::fresh(item),
        }
    }

    /// Можно ли сложить в одну стопку (сколько влезет — отдельно).
    pub fn same(&self, other: &Stack) -> bool {
        self.item == other.item && self.mods == other.mods
    }

    /// Имя: своё или по материалу («Рубиновая кирка»).
    pub fn name(&self) -> String {
        match self.mods.name {
            Some(n) => n.as_str().to_string(),
            None => self.plain_name(),
        }
    }

    /// Имя без переименования.
    pub fn plain_name(&self) -> String {
        match self.item.noun() {
            Some((noun, fem)) => {
                let part = if self.item == Item::FishingRod { mods::SHAFT } else { mods::BLADE };
                format!("{} {noun}", mods::Material::of(self.mods.parts[part]).adjective(fem))
            }
            None => self.item.name().to_string(),
        }
    }

    /// Прочность: у удочки зависит от ствола, у инструментов с наковальни — от лезвия
    /// (`mods::Material::wear`: дерево 100 … танзанит 2600, пейнит 4500), у косы и меча чуть
    /// меньше, у молота больше.
    pub fn max_wear(&self) -> Option<u16> {
        let max = self.item.max_wear()?;
        Some(if self.item == Item::FishingRod {
            (max as f32 * self.mods.rod_wear()) as u16
        } else if self.item.upgradable() {
            let k = match self.item {
                Item::Hammer => 1.25,
                Item::Scythe | Item::Sword => 0.85,
                _ => 1.0,
            };
            (mods::Material::of(self.mods.parts[mods::BLADE]).wear() as f32 * k) as u16
        } else {
            max
        })
    }

    /// Сколько прочности осталось (0..1); `None` — у предмета нет прочности.
    pub fn durability(&self) -> Option<f32> {
        let max = self.max_wear()?;
        Some(1.0 - self.wear as f32 / max as f32)
    }
}

#[derive(Resource)]
pub struct Inventory {
    pub slots: [Option<Stack>; SLOTS],
    /// Выбранная клетка хотбара (0..9).
    pub selected: usize,
    /// Вторая рука.
    pub off: Option<Stack>,
    /// Клетки, где предмет только что кончился сам (см. `qol::auto_replace`).
    pub spent: Vec<(usize, Item)>,
}

impl Inventory {
    pub fn empty() -> Self {
        Self { slots: [None; SLOTS], selected: 0, off: None, spent: Vec::new() }
    }

    /// Копия, на которой считают место.
    pub fn copy(&self) -> Self {
        Self { slots: self.slots, selected: self.selected, off: self.off, spent: Vec::new() }
    }

    /// Вторая рука, если её не занимает двуручное в главной.
    pub fn off_active(&self) -> Option<Stack> {
        self.off.filter(|_| !self.held().is_some_and(Item::two_handed))
    }

    /// Предмет в клетке кончился сам (не выброшен и не переложен). Важны только руки.
    pub fn note_spent(&mut self, slot: usize, item: Item) {
        if slot < HOTBAR || slot == OFF {
            self.spent.push((slot, item));
        }
    }

    /// Потратить одну штуку из клетки (или `OFF`).
    pub fn use_one(&mut self, slot: usize) -> bool {
        let cell = if slot == OFF { &mut self.off } else { &mut self.slots[slot] };
        let Some(s) = cell.as_mut() else {
            return false;
        };
        s.count -= 1;
        if s.count == 0 {
            let item = s.item;
            *cell = None;
            self.note_spent(slot, item);
        }
        true
    }

    /// С чем игрок появляется: все базовые инструменты в хотбаре.
    pub fn starter() -> Self {
        let mut inv = Self::empty();
        let tools = [
            Item::Pickaxe,
            Item::Axe,
            Item::Scythe,
            Item::Sword,
            Item::Shovel,
            Item::EarthStaff,
            Item::FishingRod,
            Item::FishBasket,
        ];
        for (i, item) in tools.into_iter().enumerate() {
            inv.slots[i] = Some(Stack::new(item, 1));
        }
        inv
    }

    /// Что сейчас в руке.
    pub fn held(&self) -> Option<Item> {
        self.slots[self.selected].map(|s| s.item)
    }

    pub fn held_stack(&self) -> Option<Stack> {
        self.slots[self.selected]
    }

    /// Улучшения того, что в руке.
    pub fn held_mods(&self) -> Mods {
        self.held_stack().map(|s| s.mods).unwrap_or_default()
    }

    /// Кладёт предметы: сначала доливает в такие же стопки, потом в пустые клетки
    /// (хотбар раньше остального). Возвращает, сколько не влезло.
    pub fn add(&mut self, item: Item, count: u32) -> u32 {
        self.add_stack(Stack::new(item, count))
    }

    /// Как `add`, но с износом, улучшениями и именем стопки.
    pub fn add_stack(&mut self, st: Stack) -> u32 {
        let mut count = st.count;
        let max = st.item.max_stack();
        for slot in self.slots.iter_mut().flatten() {
            if count == 0 {
                break;
            }
            if slot.same(&st) && slot.count < max {
                let n = (max - slot.count).min(count);
                slot.count += n;
                count -= n;
            }
        }
        for slot in self.slots.iter_mut() {
            if count == 0 {
                break;
            }
            if slot.is_none() {
                let n = max.min(count);
                *slot = Some(Stack { count: n, ..st });
                count -= n;
            }
        }
        count
    }

    /// Сортировка рюкзака (не хотбара): одинаковое сливается в полные стопки,
    /// порядок — инструменты, ресурсы, рыба; внутри — по названию.
    pub fn sort_bag(&mut self) {
        sort_slots(&mut self.slots[HOTBAR..]);
    }
}

/// Сортировка клеток (рюкзак, открытый сундук): одинаковое сливается, порядок по группе и имени.
pub fn sort_slots(slots: &mut [Option<Stack>]) {
    {
        let mut items: Vec<Stack> = slots.iter_mut().filter_map(Option::take).collect();
        // Сливаем одинаковые (у инструментов стопка 1 — не сливаются).
        let mut merged: Vec<Stack> = Vec::new();
        for s in items.drain(..) {
            let max = s.item.max_stack();
            let mut left = s.count;
            for m in merged.iter_mut().filter(|m| m.same(&s) && m.count < max) {
                let n = (max - m.count).min(left);
                m.count += n;
                left -= n;
            }
            if left > 0 {
                merged.push(Stack { count: left, ..s });
            }
        }
        merged.sort_by(|a, b| {
            (a.item.sort_group(), a.item.name(), b.count).cmp(&(b.item.sort_group(), b.item.name(), a.count))
        });
        for (slot, s) in slots.iter_mut().zip(merged) {
            *slot = Some(s);
        }
    }
}

impl Inventory {

    /// Сколько из `count` НЕ влезет в инвентарь (сам инвентарь не меняется).
    pub fn room_left(&self, item: Item, count: u32) -> u32 {
        let mut copy = self.copy();
        copy.add(item, count)
    }

    /// В какую клетку лягут такие предметы: такая же неполная стопка или первая пустая.
    pub fn target_slot(&self, st: &Stack) -> Option<usize> {
        let max = st.item.max_stack();
        self.slots
            .iter()
            .position(|s| s.is_some_and(|s| s.same(st) && s.count < max))
            .or_else(|| self.slots.iter().position(Option::is_none))
    }

    /// Shift+клик: перекинуть стопку между хотбаром и остальным инвентарём.
    pub fn quick_move(&mut self, from: usize) {
        let Some(stack) = self.slots[from].take() else {
            return;
        };
        let target = if from < HOTBAR {
            HOTBAR..SLOTS
        } else {
            0..HOTBAR
        };
        let mut left = stack.count;
        let max = stack.item.max_stack();
        for i in target.clone() {
            if let Some(s) = self.slots[i].as_mut()
                && s.same(&stack)
                && s.count < max
            {
                let n = (max - s.count).min(left);
                s.count += n;
                left -= n;
            }
        }
        for i in target {
            if left == 0 {
                break;
            }
            if self.slots[i].is_none() {
                self.slots[i] = Some(Stack { count: left, ..stack });
                left = 0;
            }
        }
        if left > 0 {
            self.slots[from] = Some(Stack { count: left, ..stack });
        }
    }
}

/// Клик по клетке, когда в руке у курсора `cursor`.
/// Левая кнопка: взять всё, положить всё, долить или поменять местами.
/// Правая: взять половину или положить одну штуку.
pub fn click(slot: &mut Option<Stack>, cursor: &mut Option<Stack>, right: bool) {
    match (slot.as_mut(), cursor.as_mut()) {
        (None, None) => {}
        (Some(s), None) => {
            if right {
                let take = s.count.div_ceil(2);
                *cursor = Some(Stack { count: take, ..*s });
                s.count -= take;
                if s.count == 0 {
                    *slot = None;
                }
            } else {
                *cursor = slot.take();
            }
        }
        (None, Some(c)) => {
            if right {
                *slot = Some(Stack { count: 1, ..*c });
                c.count -= 1;
                if c.count == 0 {
                    *cursor = None;
                }
            } else {
                *slot = cursor.take();
            }
        }
        (Some(s), Some(c)) => {
            if s.same(c) && s.item.max_stack() > 1 {
                let room = s.item.max_stack() - s.count;
                let n = if right {
                    1.min(room)
                } else {
                    room.min(c.count)
                };
                s.count += n;
                c.count -= n;
                if c.count == 0 {
                    *cursor = None;
                }
            } else if !right {
                std::mem::swap(slot, cursor);
            }
        }
    }
}

/// Открыто ли окно инвентаря и что держит курсор.
#[derive(Resource, Default)]
pub struct InventoryUi {
    pub open: bool,
    /// Печатает имя на наковальне: клавиши игры молчат.
    pub typing: bool,
    pub cursor: Option<Stack>,
    /// Плавность открытия 0..1.
    anim: f32,
}

/// Условие для систем игрока: камера крутится, только когда окно закрыто.
pub fn inventory_closed(ui: Res<InventoryUi>) -> bool {
    !ui.open
}

impl InventoryUi {
    /// Закрытое окно убрать сразу, без затухания (поверх открылась пауза).
    pub fn vanish(&mut self) {
        if !self.open && self.anim > 0.0 {
            self.anim = 0.0;
        }
    }

    /// Окно закрыто, но ещё тает: вид не меняем, иначе мелькают части другой станции.
    pub fn closing(&self) -> bool {
        !self.open && self.anim > 0.0
    }
}

/// Открыта станция (сундук, наковальня, верстак, печь): ходить нельзя.
pub fn at_station(ui: &InventoryUi, chest: &ChestView, books: &crate::books::Books) -> bool {
    ui.open && (chest.open.is_some() || chest.anvil_open.is_some() || chest.fire_open.is_some() || chest.bench_open.is_some() || books.station)
}

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Inventory::starter())
            .init_resource::<InventoryUi>()
            .init_resource::<ChestView>()
            .init_resource::<Notice>()
            .add_message::<Gain>()
            .add_message::<DropItem>()
            .add_message::<ToolUsed>()
            .add_systems(
                Update,
                (
                    toggle
                        .after(crate::player::MouseCapture)
                        .after(crate::drops::Aiming)
                        .run_if(crate::menu::playing),
                    select.run_if(crate::menu::playing),
                )
                    .run_if(chat_closed),
            )
            .add_systems(Update, wear_tools)
            .add_plugins(ui::InventoryUiPlugin);
    }
}

/// E открывает и закрывает, Esc закрывает. E по предмету под прицелом — не открывает (подбор).
pub fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<crate::drops::Interact>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut books: ResMut<crate::books::Books>,
    mut was_open: Local<bool>,
    mut had_overlay: Local<bool>,
) {
    // Экран станции закрыли своей кнопкой — закрыть и инвентарь под ним.
    let overlay = books.overlay();
    if *had_overlay && !overlay && ui.open && books.page.is_none() {
        set_open(&mut ui, &mut inv, false);
    }
    *had_overlay = overlay && ui.open;
    // Было ли окно открыто ДО этого кадра: E по станции открывает её окно в craft::use_station,
    // и если та система успела раньше, `ui.open` уже true — без этой проверки E тут же закрывал
    // окно обратно («иногда сундук не открывается»: порядок систем не задан).
    let e = keys.just_pressed(KeyCode::KeyE) && (*was_open || interact.target.is_none());
    if !*was_open && ui.open {
        *was_open = true;
        return;
    }
    // Esc в книге возвращает в инвентарь. Экраны станций (КПК, таблица, облучатель, автомат)
    // закрываются целиком: раньше Esc оставлял под ними открытый инвентарь.
    if ui.open && books.page.is_some() && !books.overlay() && keys.just_pressed(KeyCode::Escape) {
        books.page = None;
        return;
    }
    // Инвентарь только на E: Tab — под список игроков в мультиплеере (правки 2026-12-11).
    let flip = e;
    let close = ui.open && (flip || keys.just_pressed(KeyCode::Escape));
    if close {
        books.page = None;
        books.close_overlay();
        set_open(&mut ui, &mut inv, false);
    } else if flip {
        set_open(&mut ui, &mut inv, true);
    }
    *was_open = ui.open;
}

/// Открыть или закрыть окно. При закрытии стопка с курсора возвращается в инвентарь.
pub fn set_open(ui: &mut InventoryUi, inv: &mut Inventory, open: bool) {
    ui.open = open;
    if !open && let Some(s) = ui.cursor.take() {
        // Не влезло — остаётся у курсора, `anvil::give_back` выбросит под ноги.
        let left = inv.add_stack(s);
        ui.cursor = (left > 0).then_some(Stack { count: left, ..s });
    }
}

/// Каждое попадание инструментом изнашивает его; сносился — ломается с сообщением.
fn wear_tools(
    mut strikes: MessageReader<ToolUsed>,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
    rules: Res<crate::rules::Rules>,
    (time, mut roll): (Res<Time>, Local<u32>),
) {
    if rules.creative() {
        strikes.clear();
        return;
    }
    for s in strikes.read() {
        let sel = inv.selected;
        let Some(st) = inv.slots[sel].as_mut() else {
            continue;
        };
        // Молот добывает как кирка: её износ идёт молоту.
        let same = st.item.tool() == Some(s.tool) || (st.item == Item::Hammer && s.tool == Tool::Pickaxe);
        if !same {
            continue;
        }
        let Some(max) = st.max_wear() else {
            continue;
        };
        // Пейнит иногда не тупится (`Mods::spare`).
        if st.item.upgradable() && st.mods.spare() > 0.0 {
            *roll = (*roll ^ time.elapsed_secs().to_bits()).wrapping_mul(0x9E37_79B1).rotate_left(11).wrapping_add(0x7F4A_7C15);
            if (*roll >> 8) as f32 / 16_777_216.0 < st.mods.spare() {
                continue;
            }
        }
        st.wear = st.wear.saturating_add(1);
        if st.wear >= max {
            let (name, item) = (st.name(), st.item);
            inv.slots[sel] = None;
            inv.note_spent(sel, item);
            notice.0 = Some(format!("Сломалось: {name}"));
        } else if st.wear == max - max / 10 {
            notice.0 = Some(format!("{} скоро сломается", st.name()));
        }
    }
}

/// Цифры клеток хотбара по порядку.
pub const DIGITS: [KeyCode; HOTBAR] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Цифры 1-9 и колёсико выбирают клетку хотбара.
fn select(
    keys: Res<ButtonInput<KeyCode>>,
    mut wheel_events: MessageReader<MouseWheel>,
    ui: Res<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut wheel: Local<f32>,
    lock: Res<crate::hands::HandLock>,
    zoom: Res<crate::qol::zoom::Zoom>,
) {
    for (i, k) in DIGITS.iter().enumerate() {
        if keys.just_pressed(*k) && inv.selected != i {
            inv.selected = i;
        }
    }
    // Колесо читаем прямо из событий окна. Тачпад шлёт пиксели мелкими порциями: копим до «щелчка».
    let mut delta = 0.0;
    for ev in wheel_events.read() {
        delta += match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 40.0,
        };
    }
    // Рыбалка: колесо крутит катушку, хотбар не листается.
    // Зум: колесо меняет его силу.
    if lock.0 || zoom.held {
        *wheel = 0.0;
        return;
    }
    if ui.open {
        return;
    }
    *wheel += delta;
    while wheel.abs() >= 1.0 {
        let step = wheel.signum();
        *wheel -= step;
        // Колесо вниз — следующая клетка.
        inv.selected = if step < 0.0 {
            (inv.selected + 1) % HOTBAR
        } else {
            (inv.selected + HOTBAR - 1) % HOTBAR
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_do_not_stack_and_old_stacks_split() {
        assert_eq!(Item::Record(0).max_stack(), 1);
        let mut cells = [Some(Stack::new(Item::Record(0), 3)), None, Some(Stack::new(Item::Wood, 5)), None];
        unstack_over(&mut cells);
        assert!(!over_stacked(&cells));
        assert_eq!(cells.iter().flatten().filter(|s| s.item == Item::Record(0)).count(), 3);
        // Некуда разложить — лишнее остаётся, но не пропадает.
        let mut full = [Some(Stack::new(Item::Record(1), 2)), Some(Stack::new(Item::Wood, 5))];
        unstack_over(&mut full);
        assert_eq!(full[0].unwrap().count, 2);
    }

    #[test]
    fn add_fills_stacks_then_empty_slots() {
        let mut inv = Inventory::starter();
        assert_eq!(inv.add(Item::Wood, 150), 0);
        assert_eq!(inv.slots[8], Some(Stack::new(Item::Wood, 128)));
        assert_eq!(inv.slots[9], Some(Stack::new(Item::Wood, 22)));
        assert_eq!(inv.add(Item::Wood, 10), 0);
        assert_eq!(inv.slots[9], Some(Stack::new(Item::Wood, 32)));
    }

    #[test]
    fn add_reports_leftover_when_full() {
        let mut inv = Inventory::starter();
        let free = (SLOTS - 8) as u32;
        assert_eq!(inv.add(Item::Stone, free * 128 + 5), 5);
    }

    #[test]
    fn sort_merges_and_orders_bag() {
        let mut inv = Inventory::starter();
        inv.slots[HOTBAR + 5] = Some(Stack::new(Item::Wood, 100));
        inv.slots[HOTBAR + 1] = Some(Stack::new(Item::Stone, 3));
        inv.slots[HOTBAR + 9] = Some(Stack::new(Item::Wood, 60));
        inv.slots[HOTBAR + 2] = Some(Stack::new(Item::Sword, 1));
        inv.sort_bag();
        // Хотбар не трогаем.
        assert_eq!(inv.slots[0], Some(Stack::new(Item::Pickaxe, 1)));
        let bag: Vec<_> = inv.slots[HOTBAR..].iter().flatten().copied().collect();
        assert_eq!(bag[0].item, Item::Sword);
        let wood: u32 = bag.iter().filter(|s| s.item == Item::Wood).map(|s| s.count).sum();
        assert_eq!(wood, 160);
        assert_eq!(bag.iter().filter(|s| s.item == Item::Wood).count(), 2);
        assert!(inv.slots[HOTBAR + bag.len()..].iter().all(Option::is_none));
    }

    #[test]
    fn tools_do_not_stack() {
        let mut inv = Inventory::starter();
        inv.add(Item::Sword, 1);
        assert_eq!(inv.slots[8], Some(Stack::new(Item::Sword, 1)));
    }

    #[test]
    fn click_pick_place_split_swap() {
        let mut slot = Some(Stack::new(Item::Stone, 9));
        let mut cursor = None;
        click(&mut slot, &mut cursor, true);
        assert_eq!(cursor, Some(Stack::new(Item::Stone, 5)));
        assert_eq!(slot, Some(Stack::new(Item::Stone, 4)));
        click(&mut slot, &mut cursor, true);
        assert_eq!(slot, Some(Stack::new(Item::Stone, 5)));
        click(&mut slot, &mut cursor, false);
        assert_eq!(slot, Some(Stack::new(Item::Stone, 9)));
        assert_eq!(cursor, None);
        let mut other = Some(Stack::new(Item::Wood, 2));
        click(&mut slot, &mut other, false);
        assert_eq!(slot, Some(Stack::new(Item::Wood, 2)));
        assert_eq!(other, Some(Stack::new(Item::Stone, 9)));
    }

    #[test]
    fn quick_move_between_hotbar_and_bag() {
        let mut inv = Inventory::starter();
        inv.quick_move(0);
        assert_eq!(inv.slots[0], None);
        assert_eq!(inv.slots[HOTBAR], Some(Stack::new(Item::Pickaxe, 1)));
        inv.quick_move(HOTBAR);
        assert_eq!(inv.slots[0], Some(Stack::new(Item::Pickaxe, 1)));
    }
}
