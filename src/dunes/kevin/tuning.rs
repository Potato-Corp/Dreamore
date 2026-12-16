//! Все числа Кевина и мёртвой зоны. Только константы: пользователь заменит файл своими значениями,
//! логика берёт всё отсюда.

// ---------- Зона ----------

/// Зона внутри, когда игрок на столько метров за границей Дюн, и снаружи, когда на столько же отошёл назад.
pub const ZONE_HYSTERESIS: f32 = 8.0;
/// Атмосфера зоны (ветер с песком, птицы) проявляется и гаснет за столько секунд.
pub const ZONE_FADE_SECS: f32 = 3.0;
/// Песчинки ветра: сколько штук в пуле, радиус вокруг игрока, высота над землёй, скорость ветра.
pub const SPECKS: usize = 200;
/// Полосы летящего песка: длинные тонкие струйки по ветру, быстрее песчинок.
pub const STREAKS: usize = 90;
pub const STREAK_LEN: (f32, f32) = (0.35, 0.9);
pub const STREAK_SPEED: (f32, f32) = (9.0, 15.0);
pub const STREAK_HEIGHT: (f32, f32) = (0.05, 2.6);
/// Порывы: скорость ветра гуляет от (1 - GUST) до (1 + GUST).
pub const GUST: f32 = 0.45;
/// Небо Дюн днём (верх, горизонт, sRGB 0..1) и насколько сильно оно перекрывает обычное.
pub const SKY_TOP: [f32; 3] = [0.64, 0.61, 0.50];
pub const SKY_HORIZON: [f32; 3] = [0.82, 0.76, 0.56];
pub const SKY_AMOUNT: f32 = 0.85;
pub const SPECK_RADIUS: f32 = 18.0;
pub const SPECK_HEIGHT: (f32, f32) = (0.05, 1.6);
pub const SPECK_SIZE: f32 = 0.07;
pub const WIND_SPEED: (f32, f32) = (3.5, 6.5);
/// Направление ветра в Дюнах (x, z): поперёк гряд барханов.
pub const WIND_DIR: (f32, f32) = (0.83, 0.56);

// ---------- Баннеры ----------

/// Печать текста, знаков в секунду.
pub const BANNER_CPS: f32 = 40.0;
/// Сколько держится полностью напечатанный текст, секунды.
pub const BANNER_HOLD_ENTER: f32 = 4.5;
pub const BANNER_HOLD_TRACK: f32 = 3.0;
pub const BANNER_HOLD_FIRST_SIGHT: f32 = 4.0;
pub const BANNER_HOLD_LEAVE: f32 = 2.5;
/// Уход: кадров разрыва по строкам, потом растворение.
pub const BANNER_GLITCH_FRAMES: u32 = 3;
pub const BANNER_FADE: f32 = 0.4;
/// Повторный вход раньше этого — без баннера, секунды.
pub const BANNER_REENTER_COOLDOWN: f32 = 60.0;
/// Баннер «зафиксирована сейсмическая активность» не чаще раза за столько секунд.
pub const BANNER_TRACK_COOLDOWN: f32 = 60.0;
/// Размер текста при высоте окна 1080 точек.
pub const BANNER_TITLE_PX: f32 = 28.0;
pub const BANNER_SUB_PX: f32 = 18.0;
/// Отступ баннера от верха окна (миникарта справа, хотбар внизу — не задевает).
pub const BANNER_TOP_PX: f32 = 22.0;

// ---------- Вибрация ----------

pub const VIB_MAX: f32 = 1.5;
/// С этого Кевин начинает выслеживать.
pub const VIB_TRACK_AT: f32 = 1.0;
pub const VIB_WALK: f32 = 0.14;
pub const VIB_SPRINT: f32 = 0.5;
pub const VIB_CROUCH: f32 = 0.0;
pub const VIB_LANDING: f32 = 0.15;
pub const VIB_DIG: f32 = 0.12;
pub const VIB_PLACE: f32 = 0.08;
/// Стоит на месте: спад в секунду.
pub const VIB_STILL_DECAY: f32 = 0.1;
/// Идёт медленнее `VIB_SLOW_SPEED`: спад в секунду.
pub const VIB_SLOW_DECAY: f32 = 0.05;
pub const VIB_SLOW_SPEED: f32 = 1.5;
/// Ниже этой скорости игрок «стоит».
pub const VIB_STILL_SPEED: f32 = 0.2;
/// Ноги выше песка больше чем на столько — стоит на камне или постройке, песок не трясётся.
pub const VIB_OFF_SAND_LIFT: f32 = 0.35;

// ---------- Сейсмограф ----------

/// Картинка ленты, пикселей рисунка (растягивается целым масштабом миникарты).
pub const SEISMO_W: u32 = 68;
pub const SEISMO_H: u32 = 15;
/// Новых отсчётов в секунду (лента перерисовывается с этой частотой).
pub const SEISMO_HZ: f32 = 20.0;
/// С этой амплитуды линия жёлтая.
pub const SEISMO_AMBER_AT: f32 = 0.6;

// ---------- Кевин: тело ----------

/// Сегментов и шаг между ними по пути, м (72 x 1,5 = 108 м; пользователь попросил длиннее 72 м).
pub const SEGMENTS: usize = 72;
pub const SEG_SPACING: f32 = 1.5;
/// Радиус у воротника головы (диаметр 5 м), утолщение на трети длины, кончик хвоста.
pub const RADIUS_HEAD: f32 = 2.5;
pub const RADIUS_BULGE: f32 = 2.75;
pub const BULGE_AT: f32 = 0.33;
pub const RADIUS_TAIL: f32 = 0.8;
/// Граней по кругу сегмента (низкополигонально).
pub const SEG_SIDES: usize = 10;
/// Сегмент тянется вперёд на столько (воротник) и назад на столько (заходит под следующий), доли шага.
pub const SEG_FRONT: f32 = 0.5;
pub const SEG_BACK: f32 = 0.85;
/// Вариантов меша сегмента (пластины сдвинуты, чтобы не выглядел штампованным).
pub const SEG_VARIANTS: usize = 3;
/// Лепестки челюстей: длина, раскрытие закрытых «дышащих», максимум раскрытия, градусы.
pub const PETAL_LEN: f32 = 3.2;
pub const PETAL_BREATH_DEG: f32 = 4.0;
pub const PETAL_BREATH_HZ: f32 = 0.35;
pub const PETAL_OPEN_DEG: f32 = 70.0;
/// «Закрытые» лепестки всё равно чуть разведены (видны зубы и тёмная пасть), градусы.
pub const PETAL_REST_DEG: f32 = 16.0;
/// Пасть приоткрывается, когда голова над песком (доля раскрытия).
pub const MOUTH_ABOVE: f32 = 0.35;
/// Пиксельная текстура тела: текселей на метр.
pub const BODY_TEXELS: f32 = 6.0;

// ---------- Кевин: живое движение ----------

/// Перистальтика: радиус +-6 %, волна бежит к хвосту.
pub const PERI_AMP: f32 = 0.06;
pub const PERI_WAVE: f32 = 0.45;
pub const PERI_HZ: f32 = 0.7;
/// Лёгкое скручивание тела, радианы.
pub const TWIST: f32 = 0.10;
/// Хлыст после резкого поворота: сила за 1 рад/с поворота, спад в секунду, сдвиг вбок, м.
pub const WHIP_GAIN: f32 = 0.9;
pub const WHIP_DECAY: f32 = 1.2;
pub const WHIP_MAX: f32 = 1.4;
/// Путь головы: кольцевой буфер точек, новая точка не ближе этого, м.
pub const PATH_POINTS: usize = 1024;
pub const PATH_STEP: f32 = 0.2;

// ---------- Кевин: ход и руль ----------

/// Поворот головы не быстрее, градусов в секунду (по курсу и по наклону).
pub const TURN_RATE_DEG: f32 = 60.0;
/// Наклон головы не круче, градусов.
pub const MAX_PITCH_DEG: f32 = 50.0;
/// Разгон и торможение, м/с2.
pub const ACCEL: f32 = 6.0;
pub const SPEED_DORMANT: f32 = 4.0;
pub const SPEED_TRACKING: f32 = 18.0;
pub const SPEED_CIRCLING: f32 = 13.0;
/// Голова под песком на такой глубине, м (между ними — медленно гуляет).
pub const DEPTH_MIN: f32 = 6.0;
pub const DEPTH_MAX: f32 = 10.0;
/// Глубже, когда спит или уходит после броска.
pub const DEPTH_DORMANT: f32 = 12.0;

// ---------- Кевин: где живёт ----------

/// Когда игрок в зоне, спящий Кевин держится на таком расстоянии от него, м.
pub const HOME_RADIUS: (f32, f32) = (70.0, 130.0);
/// Голова не подходит к границе зоны ближе этого, м (поводок).
pub const LEASH_MARGIN: f32 = 30.0;
/// И не ближе этого к стене мира, м (голова разворачивается с радиусом ~18 м).
pub const LEASH_WALL: f32 = 60.0;
/// Новая точка прогулки, когда до старой ближе этого, м.
pub const WANDER_REACHED: f32 = 12.0;

// ---------- Кевин: ИИ ----------

/// Вибрация 0 столько секунд — след потерян.
pub const LOST_AFTER_QUIET: f32 = 7.0;
/// Потеряв след, кружит около последней точки столько секунд, потом засыпает.
pub const LOST_WANDER_SECS: f32 = 6.0;
/// Радиус прогулки около последней точки, м.
pub const LOST_WANDER_RADIUS: f32 = 25.0;
/// Ближе этого по горизонтали к цели — переходит к кружению.
pub const CIRCLE_START_DIST: f32 = 24.0;
/// Кружит под игроком на таком радиусе столько секунд (случайно из пары).
pub const CIRCLE_RADIUS: f32 = 18.0;
pub const CIRCLE_SECS: (f32, f32) = (1.2, 2.5);
/// Игрок стоит столько секунд, пока Кевин кружит, — Кевин сдаётся.
pub const CIRCLE_GIVE_UP_STILL: f32 = 10.0;
/// После броска не выслеживает столько секунд (случайно из пары).
pub const COOLDOWN_SECS: (f32, f32) = (3.0, 5.0);
/// После возрождения игрока не трогает столько секунд.
pub const RESPAWN_GRACE: f32 = 12.0;
/// Не нападает, если игрок ближе этого к границе зоны, м.
pub const BORDER_SAFE: f32 = 10.0;
/// Не нападает, если до построек ближе этого, м.
pub const BUILT_SAFE: f32 = 6.0;
/// Ниже этой скорости игрок «стоит» для правила кружения, м/с.
pub const STILL_SPEED: f32 = 0.3;

// ---------- Следы на песке ----------

/// Бугор над головой виден, когда до игрока ближе этого, м.
pub const WAKE_RANGE: f32 = 80.0;
/// Бугор: длина, ширина, высота, м; сетка точек.
pub const MOUND_LEN: f32 = 8.0;
pub const MOUND_WIDTH: f32 = 4.4;
pub const MOUND_HEIGHT: f32 = 1.2;
pub const MOUND_GRID: (usize, usize) = (25, 13);
/// Бугор, борозда, волны и воронки обновляются с такой частотой, Гц.
pub const WAKE_HZ: f32 = 30.0;
/// С бугра: песчинок и клубов пыли в секунду.
pub const WAKE_GRAIN_RATE: f32 = 70.0;
pub const WAKE_DUST_RATE: f32 = 9.0;
/// Борозда за бугром: точек, шаг, ширина, высота, м; оседает за столько секунд.
pub const TRAIL_POINTS: usize = 40;
pub const TRAIL_STEP: f32 = 1.1;
pub const TRAIL_WIDTH: f32 = 3.0;
pub const TRAIL_HEIGHT: f32 = 0.6;
pub const TRAIL_LIFE: f32 = 6.0;
/// Волны по песку: в пуле; от бугра — раз в столько секунд, живёт столько, радиус и высота, м;
/// от извержения силы 1 — радиус и высота.
pub const WAVES: usize = 5;
pub const WAVE_EVERY: f32 = 0.7;
pub const WAVE_LIFE: f32 = 1.4;
pub const WAVE_RADIUS: f32 = 6.0;
pub const WAVE_HEIGHT: f32 = 0.14;
pub const WAVE_ERUPT_RADIUS: f32 = 15.0;
pub const WAVE_ERUPT_HEIGHT: f32 = 0.6;

// ---------- Тряска камеры: гул ----------

/// Гул: полная сила ближе `RUMBLE_NEAR`, нет дальше `RUMBLE_FAR`, м по горизонтали.
pub const RUMBLE_FAR: f32 = 60.0;
pub const RUMBLE_NEAR: f32 = 8.0;
/// Сдвиг камеры, м, и наклон/крен, градусы, при полной силе; частота шума, Гц.
pub const RUMBLE_POS: f32 = 0.012;
pub const RUMBLE_ROT_DEG: f32 = 0.6;
pub const RUMBLE_HZ: f32 = 9.0;
/// Медленное покачивание ближе `SWAY_NEAR` м.
pub const SWAY_NEAR: f32 = 20.0;
pub const SWAY_HZ: f32 = 1.5;
pub const SWAY_DEG: f32 = 0.3;
/// Толчок при начале слежки.
pub const TRACK_TRAUMA: f32 = 0.15;

// ---------- Тряска камеры: травма ----------

pub const TRAUMA_POS: f32 = 0.10;
pub const TRAUMA_YAW_DEG: f32 = 2.5;
pub const TRAUMA_PITCH_DEG: f32 = 2.5;
pub const TRAUMA_ROLL_DEG: f32 = 5.0;
pub const TRAUMA_HZ: f32 = 22.0;
pub const TRAUMA_DECAY: f32 = 1.4;
pub const SHAKE_MAX_DEG: f32 = 8.0;

// ---------- Отладка ----------

/// Демо: Кевин плавает вокруг точки перед игроком в этом кольце, м, и выныривает чаще.
pub const DEMO_RADIUS: (f32, f32) = (10.0, 40.0);
pub const DEMO_ARC_EVERY: (f32, f32) = (1.0, 2.5);

// ---------- Дуги из песка ----------

/// Пока не охотится, Кевин раз в столько секунд выныривает дугой и снова зарывается.
pub const ARC_EVERY: (f32, f32) = (4.0, 10.0);
/// Голова поднимается над песком на столько, м, потом ныряет обратно.
pub const ARC_HEIGHT: f32 = 11.0;
/// Скорость во время дуги, м/с.
pub const ARC_SPEED: f32 = 12.0;
/// Замедление времени Кевина.
pub const SLOW_SCALE: f32 = 0.25;

// ---------- Атака ----------

/// Точка выныривания B: столько метров от игрока; доля бросков сзади или сбоку (иначе спереди).
pub const BREACH_DIST: (f32, f32) = (32.0, 44.0);
pub const BREACH_BEHIND_SHARE: f32 = 0.6;
/// «Сзади или сбоку» — дальше этого угла от взгляда игрока, градусы.
pub const BREACH_SIDE_DEG: f32 = 60.0;
/// Подход под песком к B: скорость не меньше, м/с; глубина при подходе.
pub const APPROACH_SPEED: f32 = 18.0;
/// Выныривает со скоростью, м/с.
pub const BREACH_SPEED: f32 = 22.0;
/// Пасть при подъёме.
pub const MOUTH_RISE: f32 = 0.4;
/// Высота вершины дуги над песком, м: ближе B — ниже, дальше — выше.
pub const APEX_HEIGHT: (f32, f32) = (24.0, 32.0);
/// Средняя скорость подъёма от B до вершины, м/с (задаёт время подъёма).
pub const RISE_AVG_SPEED: f32 = 15.0;
/// Вершина перенацеливается на игрока столько раз в секунду (до вершины).
pub const REAIM_HZ: f32 = 10.0;
/// Вершина дуги — на такой доле пути от B к игроку (дальше он падает к цели по той же дуге).
pub const APEX_SHARE: f32 = 0.5;
/// Пасть раскрывается до конца за столько секунд после вершины.
pub const MOUTH_OPEN_SECS: f32 = 0.35;
/// Дрожь челюстей после вершины: частота, длительность, размах.
pub const TREMBLE_HZ: f32 = 12.0;
pub const TREMBLE_SECS: f32 = 0.3;
pub const TREMBLE_AMP: f32 = 0.08;
/// Упреждение цели: позиция игрока + скорость x столько секунд, не дальше `LEAD_MAX` м.
pub const LEAD_SECS: f32 = 0.5;
pub const LEAD_MAX: f32 = 5.0;
/// Падение: ускорение и предел скорости.
pub const FALL_ACCEL: f32 = 34.0;
pub const FALL_MAX_SPEED: f32 = 40.0;
/// От захвата цели до удара не меньше, с (проверяется тестом).
#[cfg_attr(not(test), allow(dead_code))]
pub const REACTION_MIN: f32 = 1.0;
// ---------- Дальний показ, первая встреча, награда (этап 5) ----------

/// Дальний показ: первый — через столько секунд после КАЖДОГО входа в зону (просьба 2026-12-08:
/// Кевин появляется почти сразу, а не через полминуты).
pub const AMBIENT_FIRST: (f32, f32) = (3.0, 6.0);
/// Дальше — раз в столько секунд, пока Кевин спит.
pub const AMBIENT_EVERY: (f32, f32) = (240.0, 420.0);
/// Центр дуги показа: столько метров от игрока, не дальше этого угла от взгляда (градусы).
pub const AMBIENT_DIST: (f32, f32) = (90.0, 160.0);
pub const AMBIENT_VIEW_DEG: f32 = 25.0;
/// Дуга показа идёт поперёк взгляда: от B до точки падения столько метров.
pub const AMBIENT_SPAN: f32 = 40.0;
/// «Кевина видно»: голова над песком не дальше этого и не дальше угла от взгляда (градусы).
pub const SIGHT_DIST: f32 = 220.0;
pub const SIGHT_DEG: f32 = 45.0;
/// После каждого удара (попал или нет) в T с таким шансом выпадает Silica Scale.
pub const SCALE_DROP_CHANCE: f32 = 0.35;

/// Челюсти захлопываются за столько секунд в момент удара.
pub const SNAP_SECS: f32 = 0.12;
/// Нырок после удара: уходит на такую глубину и столько метров вперёд, со скоростью.
pub const DIVE_DEPTH: f32 = 14.0;
pub const DIVE_AHEAD: f32 = 22.0;
pub const DIVE_SPEED: f32 = 30.0;

// ---------- Атака: попадание ----------

/// Шар пасти при падении, м (капсула игрока внутри — смерть).
pub const MOUTH_KILL_RADIUS: f32 = 3.8;
/// В момент удара убивает ближе этого по горизонтали к T, если игрок не выше `KILL_MAX_HEIGHT` над песком.
pub const KILL_RADIUS: f32 = 4.5;
pub const KILL_MAX_HEIGHT: f32 = 8.0;
/// Почти попал: отброс до `NEAR_RADIUS`, урон 10 % здоровья до `NEAR_HURT_RADIUS`.
pub const NEAR_RADIUS: f32 = 14.0;
pub const NEAR_HURT_RADIUS: f32 = 10.0;
pub const NEAR_HURT_SHARE: f32 = 0.25;
pub const NEAR_PUSH: f32 = 9.0;
pub const NEAR_LIFT: f32 = 4.0;
/// После отброса урона от падения нет столько секунд.
pub const FALL_IMMUNE_SECS: f32 = 1.0;
/// Касание тела: отталкивает, урон 5 %, не чаще раза за столько секунд.
pub const BODY_PUSH: f32 = 6.0;
pub const BODY_HURT_SHARE: f32 = 0.12;
pub const BODY_HIT_COOLDOWN: f32 = 0.5;
/// Капсула игрока: радиус и высота глаз над ногами.
pub const PLAYER_RADIUS: f32 = 0.3;
pub const PLAYER_HEIGHT: f32 = 1.62;

// ---------- Атака: тряска ----------

/// Выныривание: травма 0,7, полная ближе 15 м, нет дальше 120 м.
pub const BREACH_TRAUMA: f32 = 0.7;
pub const BREACH_TRAUMA_RANGE: (f32, f32) = (15.0, 120.0);
/// Удар: травма 1,0, полная ближе 10 м, нет дальше 150 м.
pub const SLAM_TRAUMA: f32 = 1.0;
pub const SLAM_TRAUMA_RANGE: (f32, f32) = (10.0, 150.0);
/// Толчок камеры при промахе: сдвиг от T, м; наклон и крен, градусы; спад, с.
pub const KICK_POS: f32 = 0.15;
pub const KICK_DEG: f32 = 4.0;
pub const KICK_SECS: f32 = 0.5;

// ---------- Песок: выныривание и удар ----------

/// Больше песчинок и клубов пыли одновременно не бывает (след, песок с тела, извержения).
pub const MAX_GRAINS: usize = 2200;
pub const MAX_PUFFS: usize = 170;
/// Извержение силы 1: струй, песчинок в секунду из струи, песчинок короны, клубов вала, столба и дымки.
pub const ERUPT_JETS: f32 = 15.0;
pub const ERUPT_JET_RATE: f32 = 180.0;
pub const ERUPT_CROWN: f32 = 130.0;
pub const ERUPT_RING: f32 = 26.0;
pub const ERUPT_COLUMN: f32 = 20.0;
pub const ERUPT_HAZE: f32 = 7.0;
/// Сила извержения: обычная дуга без охоты (раньше было 18 песчинок), выныривание и удар.
pub const ERUPT_ARC: f32 = 0.6;
pub const ERUPT_BREACH: f32 = 1.0;
pub const ERUPT_SLAM: f32 = 1.5;
/// Песок сыплется с тела после выхода из песка: столько секунд, песчинок в секунду в начале.
pub const POUR_SECS: f32 = 2.2;
pub const POUR_RATE: f32 = 120.0;
/// Воронка на песке: радиус и высота вала, м; сколько живёт, с (заплывает).
pub const CRATER_RADIUS: f32 = 5.5;
pub const CRATER_RIM: f32 = 0.7;
pub const CRATER_LIFE: f32 = 20.0;
pub const CRATERS: usize = 4;
/// Тень у T: радиус в конце падения, рост от доли, песок сверху вокруг T (в секунду, радиус).
pub const SHADOW_RADIUS: f32 = 4.2;
pub const SHADOW_START: f32 = 0.3;
pub const DEBRIS_RATE: f32 = 60.0;
pub const DEBRIS_RADIUS: f32 = 7.0;
