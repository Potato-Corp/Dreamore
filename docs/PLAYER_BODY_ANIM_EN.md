## Procedural Multiplayer Player Body Animation — Meccha Chameleon Inspired

Implement a procedural player body animation system inspired by the movement and body posing in Meccha Chameleon.

**IMPORTANT:** Other players must be able to see the actual body movements of each player, not just their position and basic walking animation.

### 1. Head and upper body movement

The character's body must react naturally to the local player's camera pitch:

- Looking up: the head tilts upward, the upper torso leans backward, and the spine bends naturally.
- Looking down: the head tilts downward and the upper body bends forward.
- Looking straight: the character returns to a neutral posture.
- Smoothly interpolate all body movements. Avoid sudden rotations or robotic movement.

Distribute the camera pitch across multiple body parts (head, neck, chest, spine) instead of rotating only the head.

### 2. Crouching

Implement visible crouching:

- The character lowers its pelvis and entire body.
- Legs bend naturally.
- The upper body adjusts to maintain a believable posture.
- The crouching state must be visible to every other player.
- Smooth transitions between standing and crouching.

### 3. Movement and turning

- Walking and running should have corresponding leg animations.
- Add subtle upper-body movement while walking.
- The character's body should smoothly follow its movement direction.
- Turning should look natural and should not cause abrupt body snapping.
- Preserve existing movement mechanics and camera behavior.

### 4. Multiplayer synchronization

Every player must see the same body poses of other players.

Synchronize the necessary animation parameters, including:
- Camera pitch.
- Horizontal body rotation / movement direction.
- Crouching state.
- Movement state and velocity.

Do NOT continuously transmit every bone transform if the same result can be reconstructed locally from a small set of parameters.

Use the existing multiplayer architecture and networking protocol. Do not introduce a separate networking system.

Implement interpolation and sensible update rates to prevent jitter, snapping, or delayed-looking movements.

Local and remote player animations must use the same underlying pose logic.

### 5. Visual style

- Preserve Dreamore's existing smooth, rounded, minimal white humanoid character design.
- Do not use voxel or block-based models.
- Do not make the character look overly realistic.
- Keep the animation expressive, slightly exaggerated, and readable from a distance.
- Avoid unnatural spine deformation, extreme joint rotations, or body clipping.

### 6. Technical requirements

Before implementation:
1. Inspect the existing player model, skeleton, animation system, camera controller, input handling, and multiplayer synchronization.
2. Identify which parts already exist and reuse them.
3. Determine whether the current model has a suitable skeleton. If not, implement the smallest compatible solution without replacing the entire player model unnecessarily.

Use procedural skeletal animation where appropriate, combined with existing animation clips if available.

Do not break single-player functionality.

Do not invent new networking APIs or duplicate existing systems.

### 7. Development workflow

- Use subagents for genuinely independent tasks when beneficial.
- Use separate Git worktrees for parallel work.
- Establish shared interfaces before parallel implementation.
- Do not allow multiple agents to modify the same files simultaneously.
- Review all changes before merging.
- Preserve all existing uncommitted work.

### 8. Testing and final report

Run appropriate non-interactive checks, including cargo check and relevant tests.

Do not launch the game, simulate player input, or perform GUI testing without explicit permission.

In the final report, explain:
- Which body movements were implemented.
- Which parameters are synchronized over the network.
- How remote player interpolation works.
- Which files were modified.
- What was tested.
- What still requires manual multiplayer testing.

---

## Этапы (план Claude, 2026-12-12)

Что уже есть: фигура `src/net/avatar.rs` — капсулы без суставов колен и позвоночника, голова наклоняется по pitch, руки/ноги качаются от скорости. По сети (`wire::Pose`) идут положение, yaw, pitch 20 Гц, показ с задержкой 0,12 с между двумя точками. Присед игрока — `rules::Crouch.k` (0..1, уже плавный). Скелета и клипов у фигуры нет.

- [x] 1. Сеть: в `Pose` добавить присед (`crouch` 0..1), поднять `wire::VERSION`; скорость и направление движения считать у получателя из сглаженных положений (не слать). Общая чистая функция позы `body::solve(параметры) -> углы суставов` с тестами.
- [x] 2. Скелет из гладких частей: таз → поясница → грудь → шея → голова; бедро → голень (колено); плечо → рука. Наклон взгляда делится между поясницей, грудью, шеей и головой; присед — таз вниз, колени сгибаются, корпус наклоняется вперёд.
- [~] 3. Движение: шаг и бег с разной амплитудой и частотой, лёгкое покачивание корпуса, тело плавно доворачивает к направлению взгляда/движения (голова поворачивается первой, предел поворота шеи), без рывков. Снимки с подставными игроками, сведение, релиз.

Агенты: части зависят друг от друга и лежат в одних файлах (`avatar.rs`, новый `body.rs`, `wire.rs`), поэтому параллелить не на чем — делает основной агент.

### Сделано 2026-12-12 (этапы 1–2 и основа 3)
- `wire::Pose` + `crouch`, `mode` (Ground/Air/Swim), `VERSION` 2; старые кадры без полей читаются.
- `src/net/body.rs`: `Motion::step` (скорость и направление по смещению, фаза шага, доворот корпуса с пределом шеи 0,9 рад,
  жёсткий 1,5), `solve` → углы суставов, IK ног `leg_ik`. Тесты: стопы на земле стоя и в приседе, взгляд делится по
  позвоночнику и в сумме точный, шаг/бег, опорная нога на земле, нет крайних углов, корпус за ходом/спиной вперёд, остановка.
- `src/net/avatar.rs`: скелет таз → поясница → грудь → шея/голова, бедро → колено, плечо → локоть; части — капсулы.
- Подставные фигуры для снимков: `DREAMORE_NET_DUMMIES`, `_AT` (расстояние), `_ROLE` (1 взгляд, 2 шаг, 3 присед, 4 бег,
  5 вприсядку), `_TURN` (градусы). Снимки: shots/body_side*.png.
- Осталось: проверка вдвоём по сети (два ПК или два окна), подбор амплитуд по вкусу пользователя, вид в воде и в прыжке
  снимками не проверен.
