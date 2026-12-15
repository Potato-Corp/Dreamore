//! Dreamore first-person tool animations (attacks, swings, inspects, staff terraform).
//!
//! Drop-in module. Depends only on `bevy::math::{Quat, Vec3}`. The numbers were authored and
//! checked visually in the preview page; the clip table at the bottom of the file is generated
//! from it. Do NOT edit the numbers or the math here: send change requests to whoever owns the
//! preview so both stay identical.
//!
//! Conventions
//! - Camera space: +X right, +Y up, -Z forward, meters. Vertical FOV the poses were authored
//!   for: 60 degrees, 16:9.
//! - Tool local frame ("grip frame"): origin = where the hand holds the tool, +Y along the handle
//!   toward the head/tip, +X = direction the edge/head points, +Z = the flat face.
//! - Output pose = the grip frame expressed in camera space. Convert it to your viewmodel root
//!   with `root = grip * grip_in_root.inverse()` (see the integration prompt).
//! - Channels: [x, y, z, yaw, pitch, lean, twist, spin] (degrees).
//!   tool rotation = Ry(yaw) * Rx(pitch) * Rz(lean + spin) * Ry(twist)
//!   hand rotation = Ry(yaw) * Rx(pitch) * Rz(lean) * Ry(twist)   (the hand does not spin)

#![allow(clippy::excessive_precision)]

use bevy::math::{Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool { Pickaxe, Sword, Axe, Scythe, Shovel, Hammer, Staff, FishingRod }

/// What the crosshair is on when the attack starts (from your raycast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target { Air, Creature, Tree, Rock, Ground, Grass }

/// What was actually hit (call `hit` after your damage logic confirms contact).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material { Rock, Wood, Creature, Dirt, Grass }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimEvent {
    /// The strike starts (play the whoosh sound here).
    Swing,
    /// The head reaches the target: run the hit/damage check NOW.
    Impact,
    /// The clip has fully handed control back to the existing idle animation.
    End,
}

#[derive(Clone, Copy, Debug)]
pub struct GripPose {
    pub pos: Vec3,
    pub tool_rot: Quat,
    pub hand_rot: Quat,
}

#[derive(Clone, Debug)]
pub struct AnimOutput {
    /// Pose from this module, `None` when it is idle (use the existing animation as is).
    pub pose: Option<GripPose>,
    /// Blend weight of `pose` over the existing animation: final = blend(existing, pose, weight).
    pub weight: f32,
    /// Additive offset applied after blending (staff terraform lift). Camera space.
    pub additive_pos: Vec3,
    pub additive_rot: Quat,
    pub events: Vec<AnimEvent>,
}

const NCH: usize = 8;
const COMBO_HITSTOP_MIN: f32 = 0.06;

struct Key { t: f32, v: [f32; NCH], min: [f32; NCH], mout: [f32; NCH] }

struct Clip {
    id: ClipId,
    keys: &'static [Key],
    duration: f32,
    rot_lag: f32,
    chain_at: f32,
    chain_until: f32,
    blend_in: f32,
    chain_blend: f32,
    blend_out: f32,
    vary: bool,
    events: &'static [(f32, AnimEvent)],
}

fn clip(id: ClipId) -> &'static Clip {
    CLIPS.iter().find(|c| c.id == id).expect("clip table is complete")
}

// ---------- evaluation ----------
fn sample_keys(keys: &[Key], c: usize, t: f32) -> f32 {
    let n = keys.len();
    if t <= keys[0].t { return keys[0].v[c]; }
    if t >= keys[n - 1].t { return keys[n - 1].v[c]; }
    let mut i = 0;
    while i < n - 2 && t > keys[i + 1].t { i += 1; }
    let (a, b) = (&keys[i], &keys[i + 1]);
    let h = b.t - a.t;
    let u = (t - a.t) / h;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * a.v[c] + (u3 - 2.0 * u2 + u) * h * a.mout[c]
        + (-2.0 * u3 + 3.0 * u2) * b.v[c] + (u3 - u2) * h * b.min[c]
}

#[derive(Clone, Copy)]
struct Variation { amp: f32, off: [f32; 3], speed: f32 }

fn sample_clip(cl: &Clip, t: f32, var: Option<&Variation>) -> [f32; NCH] {
    let mut out = [0.0; NCH];
    for (c, o) in out.iter_mut().enumerate() {
        let tc = if c < 3 { t } else { (t - cl.rot_lag).max(0.0) };
        *o = sample_keys(cl.keys, c, tc);
    }
    if let (Some(v), true) = (var, cl.vary) {
        let e = (std::f32::consts::PI * (t / cl.duration).clamp(0.0, 1.0)).sin();
        let env = e * e;
        for (o, off) in out.iter_mut().zip(v.off) { *o += env * off; }
        for (o, k) in out.iter_mut().zip(cl.keys[0].v).skip(3) { *o += env * v.amp * (*o - k); }
    }
    out
}

fn compose_rot(yaw: f32, pitch: f32, lean: f32, twist: f32) -> Quat {
    Quat::from_rotation_y(yaw.to_radians())
        * Quat::from_rotation_x(pitch.to_radians())
        * Quat::from_rotation_z(lean.to_radians())
        * Quat::from_rotation_y(twist.to_radians())
}

/// Channels -> pose. Public so tools/tests can reuse it.
pub fn channels_to_pose(c: &[f32; NCH]) -> GripPose {
    GripPose {
        pos: Vec3::new(c[0], c[1], c[2]),
        tool_rot: compose_rot(c[3], c[4], c[5] + c[7], c[6]),
        hand_rot: compose_rot(c[3], c[4], c[5], c[6]),
    }
}

/// Grip pose of the player-cleave clip at `t` seconds (stills and tests).
pub fn cleave_pose(t: f32) -> GripPose { channels_to_pose(&sample_clip(clip(ClipId::axe_cleave), t, None)) }

fn blend_pose(a: &GripPose, b: &GripPose, t: f32) -> GripPose {
    GripPose {
        pos: a.pos.lerp(b.pos, t),
        tool_rot: a.tool_rot.slerp(b.tool_rot, t),
        hand_rot: a.hand_rot.slerp(b.hand_rot, t),
    }
}

fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

// ---------- bindings ----------
enum AttackSpec { Combo(&'static [ClipId]), Shuffle(&'static [ClipId]) }

fn attack_spec(tool: Tool, target: Target) -> Option<(AttackSpec, bool)> {
    use ClipId::*;
    Some(match tool {
        Tool::Sword => (AttackSpec::Combo(&[sword_lr, sword_rl, sword_thrust]), false),
        Tool::Axe if target == Target::Tree => (AttackSpec::Combo(&[axe_chop, axe_embed]), true),
        // Part 4.3: по игроку — рубящий сверху справа вниз налево, следом обычный слева направо.
        Tool::Axe if target == Target::Creature => (AttackSpec::Combo(&[axe_cleave, axe_lr]), false),
        Tool::Axe => (AttackSpec::Combo(&[axe_lr, axe_rl]), false),
        Tool::Pickaxe => (AttackSpec::Shuffle(&[pick_center, pick_right, pick_left]), false),
        Tool::Scythe => (AttackSpec::Shuffle(&[scythe_mow, scythe_mow_r, scythe_mow_l]), false),
        Tool::Shovel => (AttackSpec::Shuffle(&[shovel_dig, shovel_dig_r, shovel_dig_l]), false),
        // hammer strike, staff, fishing rod: keep the existing animations
        Tool::Hammer | Tool::Staff | Tool::FishingRod => return None,
    })
}

/// Inspect clip per tool. None = keep the existing inspect (pickaxe, axe, shovel, rod).
pub fn inspect_clip(tool: Tool) -> Option<ClipId> {
    match tool {
        Tool::Sword => Some(ClipId::sword_inspect),
        Tool::Scythe => Some(ClipId::scythe_inspect),
        Tool::Hammer => Some(ClipId::hammer_inspect),
        Tool::Staff => Some(ClipId::staff_inspect),
        _ => None,
    }
}

fn hitstop_hold(m: Material) -> f32 {
    match m { Material::Rock => 0.065, Material::Wood => 0.055, Material::Creature => 0.045, Material::Dirt => 0.03, Material::Grass => 0.0 }
}

const TF_LIFT: [f32; 3] = [0.0, 0.05, -0.03];
const TF_PITCH: f32 = -7.0;
const TF_LEAN: f32 = -2.0;
const TF_FREQ: f32 = 2.2;
const TF_DAMPING: f32 = 0.62;
const TF_HOVER: f32 = 0.006;
const TF_HOVER_HZ: f32 = 0.9;

// xorshift32, identical to the preview
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        self.0 = x;
        x as f64 / 4294967296.0
    }
    fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.next() as f32 }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group { Attack(Tool), Tree(Tool), Inspect(Tool) }

struct Inst { clip: &'static Clip, t: f32, var: Option<Variation> }

/// One per player viewmodel. Store it in a Component or Resource.
pub struct ViewmodelAnimator {
    rng: Rng,
    cur: Option<Inst>,
    prev: Option<Inst>,
    xf: f32, xf_dur: f32,
    w: f32, w_from: f32, w_to: f32, w_t: f32, w_dur: f32,
    pending: Option<(Tool, Target)>,
    group: Option<Group>,
    step: usize,
    last_shuffle: Option<usize>,
    cancelling: bool,
    hit_t: f32, hit_hold: f32,
    /// Начался удар: через сколько секунд клипа он дойдёт до цели (`take_started`).
    started: Option<f32>,
    tf_on: bool, tf_x: f32, tf_v: f32, tf_time: f32,
}

impl Default for ViewmodelAnimator { fn default() -> Self { Self::new(12345) } }

impl ViewmodelAnimator {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng(if seed == 0 { 0x9e3779b9 } else { seed }),
            cur: None, prev: None, xf: 0.0, xf_dur: 0.0,
            w: 0.0, w_from: 0.0, w_to: 0.0, w_t: 0.0, w_dur: 1e-4,
            pending: None, group: None, step: 0, last_shuffle: None, cancelling: false,
            hit_t: -1.0, hit_hold: 0.0, started: None,
            tf_on: false, tf_x: 0.0, tf_v: 0.0, tf_time: 0.0,
        }
    }

    /// True while this module drives the viewmodel (so the existing system must not start its own clip).
    pub fn is_active(&self) -> bool { self.cur.is_some() }

    fn ramp(&mut self, to: f32, dur: f32) {
        self.w_from = self.w; self.w_to = to; self.w_t = 0.0; self.w_dur = dur.max(1e-4);
    }

    fn variation(&mut self, cl: &Clip) -> Option<Variation> {
        if !cl.vary { return None; }
        let amp = self.rng.range(-0.05, 0.05);
        let off = [self.rng.range(-0.012, 0.012), self.rng.range(-0.012, 0.012), self.rng.range(-0.01, 0.01)];
        let speed = self.rng.range(0.96, 1.04);
        Some(Variation { amp, off, speed })
    }

    fn start(&mut self, id: ClipId, group: Group, step: usize, chaining: bool) {
        let cl = clip(id);
        let var = self.variation(cl);
        let inst = Inst { clip: cl, t: 0.0, var };
        self.started = cl.events.iter().find(|e| e.1 == AnimEvent::Impact).map(|e| e.0);
        if let Some(old) = self.cur.take() {
            self.prev = Some(old);
            self.xf = 0.0;
            self.xf_dur = if chaining { cl.chain_blend } else { 0.12 };
            if self.w_to < 1.0 { self.ramp(1.0, cl.blend_in); }
        } else {
            self.prev = None;
            self.ramp(1.0, cl.blend_in);
        }
        self.cancelling = false;
        self.cur = Some(inst);
        self.group = Some(group);
        self.step = step;
        self.pending = None;
    }

    /// Attack pressed. Returns false if this tool's attack is not handled here
    /// (hammer, staff, fishing rod): play your existing animation then.
    pub fn attack(&mut self, tool: Tool, target: Target) -> bool {
        if self.tf_on { return tool == Tool::Staff; }
        let Some((spec, tree)) = attack_spec(tool, target) else { return false; };
        let group = if tree { Group::Tree(tool) } else { Group::Attack(tool) };
        let same = self.cur.is_some() && self.group == Some(group) && !self.cancelling;
        if same {
            let c = self.cur.as_ref().map(|c| (c.t, c.clip.chain_at)).unwrap_or((0.0, 0.0));
            if c.0 < c.1 { self.pending = Some((tool, target)); return true; }
        }
        let chaining = same && self.cur.as_ref().map(|c| c.t < c.clip.chain_until).unwrap_or(false);
        let (id, step) = match spec {
            AttackSpec::Shuffle(list) => {
                let mut i;
                loop {
                    i = (self.rng.next() * list.len() as f64).floor() as usize;
                    if !(list.len() > 1 && Some(i) == self.last_shuffle) { break; }
                }
                self.last_shuffle = Some(i);
                (list[i], i)
            }
            AttackSpec::Combo(list) => {
                let step = if chaining { (self.step + 1) % list.len() } else { 0 };
                (list[step], step)
            }
        };
        self.start(id, group, step, chaining);
        true
    }

    /// Inspect (H) pressed. Returns false if this tool keeps its existing inspect.
    pub fn inspect(&mut self, tool: Tool) -> bool {
        let Some(id) = inspect_clip(tool) else { return false; };
        if self.tf_on { return true; }
        if let Some(c) = &self.cur {
            if !self.cancelling && c.clip.id == id { self.cancel(0.3); return true; }
            if !self.cancelling && c.t < c.clip.duration { return true; } // busy: ignore
        }
        self.start(id, Group::Inspect(tool), 0, false);
        true
    }

    /// Stop with a blend back to the existing idle (tool swap, sprint, jump, damage, death...).
    pub fn cancel(&mut self, blend_seconds: f32) {
        if self.cur.is_none() || self.cancelling { return; }
        self.cancelling = true;
        self.pending = None;
        self.ramp(0.0, blend_seconds);
    }

    /// Hard reset without blending (e.g. when the viewmodel is hidden).
    pub fn reset(&mut self) {
        let seed = self.rng.0;
        *self = Self::new(seed);
    }

    /// Earth staff: true while terraforming, false when it ends.
    pub fn set_terraforming(&mut self, on: bool) {
        self.tf_on = on;
        if on { self.cancel(0.12); }
    }

    /// Call after an `Impact` event when your damage logic confirmed a hit. Adds a short hitstop.
    pub fn hit(&mut self, material: Material) {
        let h = hitstop_hold(material);
        if h > 0.0 { self.hit_t = 0.0; self.hit_hold = h; }
    }

    fn time_scale(&mut self, dt: f32) -> f32 {
        if self.hit_t < 0.0 { return 1.0; }
        self.hit_t += dt;
        let (a, hold, b, lo) = (0.02, self.hit_hold, 0.06, COMBO_HITSTOP_MIN);
        let t = self.hit_t;
        if t < a { return lerp(1.0, lo, smooth(t / a)); }
        if t < a + hold { return lo; }
        if t < a + hold + b { return lerp(lo, 1.0, smooth((t - a - hold) / b)); }
        self.hit_t = -1.0;
        1.0
    }

    /// Advance by the frame delta (Update schedule, `Time<Virtual>` delta; never FixedUpdate).
    pub fn update(&mut self, dt: f32) -> AnimOutput {
        let mut events = Vec::new();
        let ts = self.time_scale(dt);

        // terraform lift: underdamped spring, additive
        let om = 2.0 * std::f32::consts::PI * TF_FREQ;
        let sdt = dt.min(1.0 / 30.0);
        let target = if self.tf_on { 1.0 } else { 0.0 };
        self.tf_v += (om * om * (target - self.tf_x) - 2.0 * TF_DAMPING * om * self.tf_v) * sdt;
        self.tf_x += self.tf_v * sdt;
        self.tf_time += dt;
        let s = self.tf_x;
        let hov = (self.tf_time * 2.0 * std::f32::consts::PI * TF_HOVER_HZ).sin() * TF_HOVER * s.clamp(0.0, 1.0);
        let additive_pos = Vec3::new(TF_LIFT[0] * s, TF_LIFT[1] * s + hov, TF_LIFT[2] * s);
        let additive_rot = compose_rot(0.0, TF_PITCH * s, TF_LEAN * s, 0.0);

        if self.cur.is_none() {
            return AnimOutput { pose: None, weight: 0.0, additive_pos, additive_rot, events };
        }

        if let Some(c) = self.cur.as_mut() {
            let sp = c.var.map(|v| v.speed).unwrap_or(1.0);
            let before = c.t;
            c.t += dt * ts * sp;
            for &(et, kind) in c.clip.events {
                if before < et && c.t >= et { events.push(kind); }
            }
        }
        if let Some(p) = self.prev.as_mut() {
            let sp = p.var.map(|v| v.speed).unwrap_or(1.0);
            p.t += dt * ts * sp;
            self.xf += dt;
            if self.xf >= self.xf_dur { self.prev = None; }
        }
        // buffered combo press
        if let Some((tool, target)) = self.pending {
            if self.cur.as_ref().map(|c| c.t >= c.clip.chain_at).unwrap_or(false) {
                self.pending = None;
                self.attack(tool, target);
            }
        }
        // end of clip -> fade back to the existing idle
        if let Some(c) = &self.cur {
            if self.w_to > 0.0 && c.t >= c.clip.duration {
                let bo = c.clip.blend_out;
                self.ramp(0.0, bo);
            }
        }
        self.w_t += dt;
        self.w = lerp(self.w_from, self.w_to, smooth(self.w_t / self.w_dur));

        let cur = self.cur.as_ref().expect("checked above");
        let mut pose = channels_to_pose(&sample_clip(cur.clip, cur.t, cur.var.as_ref()));
        if let Some(p) = &self.prev {
            let pp = channels_to_pose(&sample_clip(p.clip, p.t, p.var.as_ref()));
            pose = blend_pose(&pp, &pose, smooth(self.xf / self.xf_dur));
        }
        let mut weight = self.w;
        if self.w_to == 0.0 && self.w_t >= self.w_dur {
            self.cur = None;
            self.prev = None;
            self.cancelling = false;
            events.push(AnimEvent::End);
            weight = 0.0;
        }
        AnimOutput { pose: Some(pose), weight, additive_pos, additive_rot, events }
    }

    /// A strike has just begun: seconds of clip time until its `Impact`. Other players' view of the swing.
    pub fn take_started(&mut self) -> Option<f32> { self.started.take() }

    /// Name of the clip playing now (debug overlay).
    pub fn current_clip(&self) -> Option<ClipId> { self.cur.as_ref().map(|c| c.clip.id) }
}

/// Reference length (m) from the grip to the top of the tool along the handle. Scale each
/// viewmodel mesh uniformly so its grip-to-top distance equals this value.
pub fn tool_length(tool: Tool) -> Option<f32> {
    TOOL_LEN.iter().find(|(t, _)| *t == tool).map(|(_, l)| *l)
}

// ---- GENERATED from the preview's anim_core.js. Do not edit by hand. ----
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types)]
pub enum ClipId { sword_lr, sword_rl, sword_thrust, axe_lr, axe_rl, axe_cleave, pick_center, pick_right, pick_left, axe_chop, axe_embed, scythe_mow, scythe_mow_r, scythe_mow_l, shovel_dig, shovel_dig_r, shovel_dig_l, sword_inspect, scythe_inspect, hammer_inspect, staff_inspect }

const KEYS_SWORD_LR: &[Key] = &[
    Key { t: 0.0, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.1, v: [0.1, -0.27, -0.47, 14.0, -25.018302, 23.509128, -12.0, 0.0], min: [-2.138889, 0.341667, 0.202778, 105.0, -37.91822, 135.870476, 121.666667, 0.0], mout: [-2.138889, 0.341667, 0.202778, 105.0, -37.91822, 135.870476, 121.666667, 0.0] },
    Key { t: 0.18, v: [-0.08, -0.24, -0.46, 24.0, -32.146481, 30.718621, -6.0, 0.0], min: [-1.090909, 0.260522, 0.15867, 72.474747, -66.843332, 54.983853, 0.0, 0.0], mout: [-1.090909, 0.260522, 0.15867, 72.474747, -66.843332, 54.983853, 0.0, 0.0] },
    Key { t: 0.235, v: [-0.1, -0.23, -0.45, 26.0, -34.9812, 32.414198, -6.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.315, v: [0.1, -0.21, -0.56, 4.0, -68.872499, 3.379795, 0.0, 0.0], min: [2.982143, 0.0, 0.0, -331.845238, -335.125631, -542.335169, 100.892857, 0.0], mout: [2.982143, 0.0, 0.0, -331.845238, -335.125631, -542.335169, 100.892857, 0.0] },
    Key { t: 0.385, v: [0.26, -0.24, -0.52, -14.0, -78.112664, -31.335933, 6.0, 0.0], min: [1.499389, -0.365893, 0.434676, -155.718356, -44.673397, -99.433713, 73.178673, 0.0], mout: [1.499389, -0.365893, 0.434676, -155.718356, -44.673397, -99.433713, 73.178673, 0.0] },
    Key { t: 0.45, v: [0.31, -0.26, -0.5, -18.0, -79.080588, -33.49033, 10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.72, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SWORD_RL: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.26, -0.5, -18.0, -79.080588, -33.49033, 10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.1, v: [0.33, -0.23, -0.47, -24.0, -40.805442, -19.803423, 16.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.185, v: [0.1, -0.21, -0.56, -4.0, -68.120856, 15.168675, 4.0, 0.0], min: [-2.898482, 0.0, 0.0, 309.094606, -185.471247, 555.298166, -177.622662, 0.0], mout: [-2.898482, 0.0, 0.0, 309.094606, -185.471247, 555.298166, -177.622662, 0.0] },
    Key { t: 0.255, v: [-0.04, -0.24, -0.52, 14.0, -71.582986, 48.156316, -6.0, 0.0], min: [-1.285714, -0.357143, 0.428571, 157.142857, 0.0, 62.973939, -100.0, 0.0], mout: [-1.285714, -0.357143, 0.428571, 157.142857, 0.0, 62.973939, -100.0, 0.0] },
    Key { t: 0.325, v: [-0.08, -0.26, -0.5, 18.0, -71.463016, 49.625708, -10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.64, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SWORD_THRUST: &[Key] = &[
    Key { t: 0.0, v: [-0.08, -0.26, -0.5, 18.0, -71.463016, 49.625708, -10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.24, v: [0.21, -0.3, -0.33, 10.0, -53.614925, 7.000141, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.305, v: [0.12, -0.2, -0.64, 6.0, -69.023892, 5.562859, 80.0, 0.0], min: [-1.081061, 1.172727, -3.993939, 0.0, -131.832449, -38.101313, 117.272727, 0.0], mout: [-1.081061, 1.172727, -3.993939, 0.0, -131.832449, -38.101313, 117.272727, 0.0] },
    Key { t: 0.36, v: [0.1, -0.18, -0.73, 6.0, -70.883067, 3.615958, 82.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.46, v: [0.15, -0.22, -0.6, 8.0, -61.077622, -3.975527, 70.0, 0.0], min: [0.5, -0.366667, 1.0, 0.0, 104.643561, 0.0, -173.333333, 0.0], mout: [0.5, -0.366667, 1.0, 0.0, 104.643561, 0.0, -173.333333, 0.0] },
    Key { t: 0.76, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_AXE_LR: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.118, v: [0.1, -0.27, -0.47, 14.0, -11.520175, 31.231126, 20.0, 0.0], min: [-1.850282, 0.289548, 0.171846, 81.450094, -95.518323, 88.58857, -252.354049, 0.0], mout: [-1.850282, 0.289548, 0.171846, 81.450094, -95.518323, 88.58857, -252.354049, 0.0] },
    Key { t: 0.2124, v: [-0.08, -0.24, -0.46, 24.0, -21.042895, 36.72748, 4.0, 0.0], min: [-0.924499, 0.220781, 0.134466, 61.419278, -70.150216, 40.154481, 0.0, 0.0], mout: [-0.924499, 0.220781, 0.134466, 61.419278, -70.150216, 40.154481, 0.0, 0.0] },
    Key { t: 0.2773, v: [-0.1, -0.23, -0.45, 26.0, -24.224686, 38.527262, 4.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.3717, v: [0.1, -0.21, -0.56, 4.0, -61.074165, 6.5681, 0.0, 0.0], min: [2.52724, 0.0, 0.0, -281.224778, -302.717544, -524.388793, -153.853914, 0.0], mout: [2.52724, 0.0, 0.0, -281.224778, -302.717544, -524.388793, -153.853914, 0.0] },
    Key { t: 0.4543, v: [0.26, -0.24, -0.52, -14.0, -70.367986, -33.934938, -16.0, 0.0], min: [1.270669, -0.310079, 0.36837, -131.964708, -20.012598, -89.741187, -228.472093, 0.0], mout: [1.270669, -0.310079, 0.36837, -131.964708, -20.012598, -89.741187, -228.472093, 0.0] },
    Key { t: 0.531, v: [0.31, -0.26, -0.5, -18.0, -70.879642, -36.229321, -36.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.8496, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_AXE_RL: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.26, -0.5, -18.0, -70.879642, -36.229321, -36.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.1534, v: [0.33, -0.23, -0.47, -24.0, -36.646237, -21.354221, -162.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.2537, v: [0.1, -0.21, -0.56, -4.0, -59.573045, 18.505366, -180.0, 0.0], min: [-2.456341, 0.0, 0.0, 261.944581, 0.0, 539.266714, -134.504321, 0.0], mout: [-2.456341, 0.0, 0.0, 261.944581, 0.0, 539.266714, -134.504321, 0.0] },
    Key { t: 0.3363, v: [-0.04, -0.24, -0.52, 14.0, -52.83618, 56.453571, -184.0, 0.0], min: [-1.089588, -0.302663, 0.363196, 133.171913, 52.653243, 37.191094, -48.42615, 0.0], mout: [-1.089588, -0.302663, 0.363196, 133.171913, 52.653243, 37.191094, -48.42615, 0.0] },
    Key { t: 0.4189, v: [-0.08, -0.26, -0.5, 18.0, -50.874729, 57.477565, -188.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.7906, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, -298.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
// Написан вручную (Part 4.3, п. 8), не из предпросмотра: замах над правым плечом, удар вниз налево с доводкой,
// возврат. Кончается слева внизу — оттуда начинает `axe_lr`.
const KEYS_AXE_CLEAVE: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0; NCH], mout: [0.0; NCH] },
    Key { t: 0.15, v: [0.32, -0.14, -0.48, 5.0, 2.0, 2.0, 82.0, 0.0], min: [0.06, 1.15, 0.2, -24.0, 70.0, -80.0, 70.0, 0.0], mout: [0.06, 1.15, 0.2, -24.0, 70.0, -80.0, 70.0, 0.0] },
    Key { t: 0.33, v: [0.33, 0.07, -0.44, 0.0, 28.0, -12.0, 90.0, 0.0], min: [0.0; NCH], mout: [0.0; NCH] },
    Key { t: 0.45, v: [0.13, -0.18, -0.62, 8.0, -46.0, 18.0, 90.0, 0.0], min: [-1.7, -1.9, 0.0, 76.0, -520.0, 230.0, 0.0, 0.0], mout: [-1.7, -1.9, 0.0, 76.0, -520.0, 230.0, 0.0, 0.0] },
    Key { t: 0.54, v: [-0.02, -0.3, -0.57, 15.0, -78.0, 36.0, 88.0, 0.0], min: [-0.35, -0.2, 0.15, 12.0, -45.0, 20.0, -10.0, 0.0], mout: [-0.35, -0.2, 0.15, 12.0, -45.0, 20.0, -10.0, 0.0] },
    Key { t: 0.63, v: [-0.04, -0.31, -0.56, 16.0, -81.0, 38.0, 87.0, 0.0], min: [0.0; NCH], mout: [0.0; NCH] },
    Key { t: 0.98, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0; NCH], mout: [0.0; NCH] },
];
const KEYS_PICK_CENTER: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.11, v: [0.29, -0.15, -0.48, 8.0, -8.0, 6.0, 86.0, 0.0], min: [-0.254282, 1.508564, 0.214427, 0.0, 0.0, -35.681491, 91.831357, 0.0], mout: [-0.254282, 1.508564, 0.214427, 0.0, 0.0, -35.681491, 91.831357, 0.0] },
    Key { t: 0.23, v: [0.25, 0.05, -0.45, 6.0, 24.0, 4.0, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.37, v: [0.13, -0.24, -0.58, 6.0, -54.612306, 10.845969, 90.0, 0.0], min: [-2.142857, -5.178571, -2.321429, 0.0, -1403.791185, 122.249445, 0.0, 0.0], mout: [0.142857, 0.5, 0.714286, -14.285714, 157.142857, 0.0, 0.0, 0.0] },
    Key { t: 0.44, v: [0.14, -0.205, -0.53, 5.0, -43.612306, 10.845969, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.53, v: [0.14, -0.22, -0.545, 5.0, -47.612306, 10.845969, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.8, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_PICK_RIGHT: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.11, v: [0.4, -0.15, -0.49, -2.0, -10.0, -12.0, 86.0, 0.0], min: [0.0, 1.508564, 0.166996, -50.0, 0.0, -50.0, 91.831357, 0.0], mout: [0.0, 1.508564, 0.166996, -50.0, 0.0, -50.0, 91.831357, 0.0] },
    Key { t: 0.23, v: [0.36, 0.05, -0.46, -4.0, 22.0, -14.0, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.37, v: [0.2, -0.23, -0.58, -2.0, -59.301932, 9.865702, 90.0, 0.0], min: [-2.857143, -5.0, -2.142857, 35.714286, -1451.820217, 426.173258, 0.0, 0.0], mout: [0.142857, 0.5, 0.714286, -14.285714, 157.142857, 0.0, 0.0, 0.0] },
    Key { t: 0.44, v: [0.21, -0.195, -0.53, -3.0, -48.301932, 9.865702, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.53, v: [0.21, -0.21, -0.545, -3.0, -52.301932, 9.865702, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.8, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_PICK_LEFT: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.11, v: [0.21, -0.16, -0.48, 14.0, -8.0, 14.0, 86.0, 0.0], min: [-0.633729, 1.461133, 0.214427, 0.0, 0.0, 0.0, 91.831357, 0.0], mout: [-0.633729, 1.461133, 0.214427, 0.0, 0.0, 0.0, 91.831357, 0.0] },
    Key { t: 0.23, v: [0.17, 0.04, -0.45, 12.0, 24.0, 12.0, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.37, v: [0.08, -0.25, -0.58, 12.0, -52.277261, 11.982173, 90.0, 0.0], min: [-1.607143, -5.178571, -2.321429, 0.0, -1362.093938, -0.318345, 0.0, 0.0], mout: [0.142857, 0.5, 0.714286, -14.285714, 157.142857, 0.0, 0.0, 0.0] },
    Key { t: 0.44, v: [0.09, -0.215, -0.53, 11.0, -41.277261, 11.982173, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.53, v: [0.09, -0.23, -0.545, 11.0, -45.277261, 11.982173, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.8, v: [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_AXE_CHOP: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.1155, v: [0.3, -0.14, -0.48, 8.0, -6.0, 6.0, 86.0, 0.0], min: [-0.197001, 1.4819, 0.204216, 0.0, 0.0, -47.619048, 95.238095, 0.0], mout: [-0.197001, 1.4819, 0.204216, 0.0, 0.0, -47.619048, 95.238095, 0.0] },
    Key { t: 0.2415, v: [0.26, 0.06, -0.45, 6.0, 26.0, 4.0, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.3885, v: [0.13, -0.24, -0.58, 6.0, -54.516938, 11.555382, 90.0, 0.0], min: [-2.210884, -5.102041, -2.210884, 0.0, -1369.335676, 128.492889, 0.0, 0.0], mout: [0.136054, 0.47619, 0.680272, -13.605442, 149.659864, 0.0, 0.0, 0.0] },
    Key { t: 0.462, v: [0.14, -0.205, -0.53, 5.0, -43.516938, 11.555382, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.5565, v: [0.14, -0.22, -0.545, 5.0, -47.516938, 11.555382, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.84, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_AXE_EMBED: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.14, v: [0.31, -0.13, -0.48, 7.0, -6.0, 4.0, 86.0, 0.0], min: [0.0, 1.289286, 0.192857, -12.559524, 0.0, -37.5, 75.0, 0.0], mout: [0.0, 1.289286, 0.192857, -12.559524, 0.0, -37.5, 75.0, 0.0] },
    Key { t: 0.3, v: [0.27, 0.09, -0.44, 4.0, 30.0, 2.0, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.43, v: [0.13, -0.23, -0.64, 6.0, -56.72056, 11.422254, 90.0, 0.0], min: [-2.8, -6.4, -4.0, 40.0, -1734.411205, 188.445076, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.48, v: [0.13, -0.234, -0.648, 6.0, -58.22056, 13.222254, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.53, v: [0.13, -0.228, -0.638, 6.0, -56.22056, 10.022254, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.59, v: [0.13, -0.23, -0.64, 6.0, -56.72056, 12.222254, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.75, v: [0.16, -0.18, -0.54, 3.0, -38.72056, 14.422254, 102.0, 0.0], min: [0.145833, 0.1875, 0.375, 0.0, 70.833333, 0.0, 0.0, 0.0], mout: [0.145833, 0.1875, 0.375, 0.0, 70.833333, 0.0, 0.0, 0.0] },
    Key { t: 0.83, v: [0.17, -0.17, -0.52, 3.0, -34.72056, 14.422254, 98.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.1, v: [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SCYTHE_MOW: &[Key] = &[
    Key { t: 0.0, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.34, -0.31, -0.55, 4.0, -20.257414, -2.805294, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.28, v: [0.27, -0.36, -0.62, 8.0, -74.617377, -11.106265, 94.0, 0.0], min: [-0.421911, -0.346387, 0.0, 22.983683, -271.263705, 0.0, 30.862471, 0.0], mout: [-0.421911, -0.346387, 0.0, 22.983683, -271.263705, 0.0, 30.862471, 0.0] },
    Key { t: 0.37, v: [0.25, -0.38, -0.62, 9.0, -82.992818, -9.976637, 96.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.66, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SCYTHE_MOW_R: &[Key] = &[
    Key { t: 0.0, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.36, -0.31, -0.55, -2.0, -20.344241, -4.929047, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.28, v: [0.31, -0.36, -0.62, 2.0, -73.854384, -18.011222, 94.0, 0.0], min: [-0.346387, -0.346387, 0.0, 22.983683, -269.403844, 0.0, 30.862471, 0.0], mout: [-0.346387, -0.346387, 0.0, 22.983683, -269.403844, 0.0, 30.862471, 0.0] },
    Key { t: 0.37, v: [0.29, -0.38, -0.62, 3.0, -82.401075, -17.19156, 96.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.66, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SCYTHE_MOW_L: &[Key] = &[
    Key { t: 0.0, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.32, -0.31, -0.55, 10.0, -20.543562, -0.535595, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.28, v: [0.23, -0.36, -0.62, 14.0, -74.794347, -3.40102, 94.0, 0.0], min: [-0.497436, -0.346387, 0.0, 22.983683, -267.996812, 0.0, 30.862471, 0.0], mout: [-0.497436, -0.346387, 0.0, 22.983683, -267.996812, 0.0, 30.862471, 0.0] },
    Key { t: 0.37, v: [0.21, -0.38, -0.62, 15.0, -82.807472, -2.129083, 96.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.66, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SHOVEL_DIG: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.23, -0.4, -0.6, 4.0, -98.850987, 6.474655, 6.0, 0.0], min: [-0.906667, -0.906667, -1.133333, -22.666667, -893.390373, 24.759223, -22.666667, 0.0], mout: [0.0, -0.105, -0.14, 0.0, -13.444169, -1.015521, 0.0, 0.0] },
    Key { t: 0.2, v: [0.23, -0.415, -0.62, 4.0, -100.771583, 6.329581, 6.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.42, v: [0.24, -0.19, -0.5, 6.0, -28.820297, 4.753659, -8.0, 0.0], min: [0.057955, 0.456061, 0.237121, 0.0, 9.976026, -0.332948, -35.30303, 0.0], mout: [0.057955, 0.456061, 0.237121, 0.0, 9.976026, -0.332948, -35.30303, 0.0] },
    Key { t: 0.5, v: [0.245, -0.17, -0.49, 6.0, -28.55427, 4.74478, -10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.78, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SHOVEL_DIG_R: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.27, -0.4, -0.6, -2.0, -99.109064, -2.585897, 6.0, 0.0], min: [-0.453333, -0.906667, -1.133333, -90.666667, -896.315244, -77.927037, -22.666667, 0.0], mout: [0.0, -0.105, -0.14, 0.0, -13.336003, -2.972893, 0.0, 0.0] },
    Key { t: 0.2, v: [0.27, -0.415, -0.62, -2.0, -101.014207, -3.010596, 6.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.42, v: [0.26, -0.19, -0.5, 0.0, -28.579085, 3.243525, -8.0, 0.0], min: [0.0, 0.456061, 0.237121, 0.0, 10.792562, 2.498239, -35.30303, 0.0], mout: [0.0, 0.456061, 0.237121, 0.0, 10.792562, 2.498239, -35.30303, 0.0] },
    Key { t: 0.5, v: [0.265, -0.17, -0.49, 0.0, -28.291283, 3.310145, -10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.78, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SHOVEL_DIG_L: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.15, v: [0.19, -0.4, -0.6, 10.0, -97.181984, 15.757867, 6.0, 0.0], min: [-1.36, -0.906667, -1.133333, 45.333333, -874.475009, 129.968953, -22.666667, 0.0], mout: [0.0, -0.105, -0.14, 0.0, -13.06322, 1.104167, 0.0, 0.0] },
    Key { t: 0.2, v: [0.19, -0.415, -0.62, 10.0, -99.048159, 15.915605, 6.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.42, v: [0.22, -0.19, -0.5, 12.0, -29.338111, 6.27374, -8.0, 0.0], min: [0.082197, 0.456061, 0.237121, 0.0, 8.793276, -3.363372, -35.30303, 0.0], mout: [0.082197, 0.456061, 0.237121, 0.0, 8.793276, -3.363372, -35.30303, 0.0] },
    Key { t: 0.5, v: [0.225, -0.17, -0.49, 12.0, -29.103623, 6.18405, -10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.78, v: [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SWORD_INSPECT: &[Key] = &[
    Key { t: 0.0, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.4, v: [0.1, -0.17, -0.54, -16.0, 6.088079, 57.869778, 8.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.95, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [-0.282609, 0.423913, -0.565217, 141.304348, -423.913043, 0.0, 0.0, -2482.434783] },
    Key { t: 1.042, v: [0.07, -0.13, -0.58, -2.0, -26.911921, 53.869778, 26.0, -175.68], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1557.391304], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1557.391304] },
    Key { t: 1.203, v: [0.079, -0.1435, -0.562, -6.5, -13.411921, 53.869778, 26.0, -327.195], min: [0.054693, -0.082039, 0.109386, -27.346446, 82.039337, 0.0, 0.0, -576.884058], mout: [0.054693, -0.082039, 0.109386, -27.346446, 82.039337, 0.0, 0.0, -576.884058] },
    Key { t: 1.41, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, -367.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.48, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.53, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.282609, 0.423913, -0.565217, -141.304348, -423.913043, 0.0, 0.0, 2482.434783] },
    Key { t: 1.622, v: [0.11, -0.13, -0.58, -22.0, -26.911921, 53.869778, 26.0, -184.32], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1557.391304], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1557.391304] },
    Key { t: 1.783, v: [0.101, -0.1435, -0.562, -17.5, -13.411921, 53.869778, 26.0, -32.805], min: [-0.054693, -0.082039, 0.109386, 27.346446, 82.039337, 0.0, 0.0, 576.884058], mout: [-0.054693, -0.082039, 0.109386, 27.346446, 82.039337, 0.0, 0.0, 576.884058] },
    Key { t: 1.99, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, 7.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.06, v: [0.09, -0.16, -0.54, -12.0, 3.088079, 53.869778, 26.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.36, v: [0.24, -0.17, -0.54, 16.0, -11.501181, -54.661096, 180.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.96, v: [0.25, -0.16, -0.54, 12.0, -14.501181, -50.661096, 162.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 3.4, v: [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, 330.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_SCYTHE_INSPECT: &[Key] = &[
    Key { t: 0.0, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.4, v: [0.1, -0.3, -0.7, -10.0, -18.021985, 33.08685, 185.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.95, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [-0.245283, 0.367925, -0.490566, 98.113208, -343.396226, 0.0, 0.0, -2154.566038] },
    Key { t: 1.056, v: [0.07, -0.26, -0.74, 2.0, -49.021985, 29.08685, 203.0, -175.68], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1351.698113], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1351.698113] },
    Key { t: 1.2415, v: [0.079, -0.2735, -0.722, -1.6, -36.421985, 29.08685, 203.0, -327.195], min: [0.047469, -0.071204, 0.094939, -18.987721, 66.457023, 0.0, 0.0, -488.113208], mout: [0.047469, -0.071204, 0.094939, -18.987721, 66.457023, 0.0, 0.0, -488.113208] },
    Key { t: 1.48, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, -366.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.55, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.6, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.245283, 0.367925, -0.490566, -98.113208, -343.396226, 0.0, 0.0, 2154.566038] },
    Key { t: 1.706, v: [0.11, -0.26, -0.74, -14.0, -49.021985, 29.08685, 203.0, -184.32], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1351.698113], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1351.698113] },
    Key { t: 1.8915, v: [0.101, -0.2735, -0.722, -10.4, -36.421985, 29.08685, 203.0, -32.805], min: [-0.047469, -0.071204, 0.094939, 18.987721, 66.457023, 0.0, 0.0, 488.113208], mout: [-0.047469, -0.071204, 0.094939, 18.987721, 66.457023, 0.0, 0.0, 488.113208] },
    Key { t: 2.13, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, 6.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.2, v: [0.09, -0.29, -0.7, -6.0, -21.021985, 29.08685, 203.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.5, v: [0.26, -0.3, -0.7, 10.0, -24.208388, -24.682653, 370.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 3.1, v: [0.27, -0.29, -0.7, 6.0, -27.208388, -20.682653, 352.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 3.54, v: [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 450.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_HAMMER_INSPECT: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.29, -0.48, 8.0, 4.104744, 20.087562, 70.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.4, v: [0.08, -0.16, -0.46, -12.0, -7.636017, 32.654213, 10.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.95, v: [0.07, -0.15, -0.46, -8.0, -10.636017, 28.654213, 28.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [-0.282609, 0.353261, -0.423913, 141.304348, -395.652174, 0.0, 0.0, -2482.434783] },
    Key { t: 1.042, v: [0.05, -0.125, -0.49, 2.0, -38.636017, 28.654213, 28.0, -175.68], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1557.391304], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1557.391304] },
    Key { t: 1.203, v: [0.059, -0.13625, -0.4765, -2.5, -26.036017, 28.654213, 28.0, -327.195], min: [0.054693, -0.068366, 0.082039, -27.346446, 76.570048, 0.0, 0.0, -576.884058], mout: [0.054693, -0.068366, 0.082039, -27.346446, 76.570048, 0.0, 0.0, -576.884058] },
    Key { t: 1.41, v: [0.07, -0.15, -0.46, -8.0, -10.636017, 28.654213, 28.0, -367.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.48, v: [0.07, -0.15, -0.46, -8.0, -10.636017, 28.654213, 28.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.78, v: [0.22, -0.16, -0.46, 12.0, -14.891937, -26.833938, 190.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.38, v: [0.23, -0.15, -0.46, 8.0, -17.891937, -22.833938, 172.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.82, v: [0.31, -0.29, -0.48, 8.0, 4.104744, 20.087562, 70.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];
const KEYS_STAFF_INSPECT: &[Key] = &[
    Key { t: 0.0, v: [0.31, -0.4, -0.56, 4.0, -24.801346, -2.376047, 0.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.4, v: [0.1, -0.3, -0.62, -12.0, -28.871361, 24.199686, 0.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 0.95, v: [0.09, -0.29, -0.62, -8.0, -31.871361, 20.199686, 18.0, 0.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [-0.254902, 0.382353, -0.509804, 101.960784, -356.862745, 0.0, 0.0, -2239.058824] },
    Key { t: 1.052, v: [0.07, -0.26, -0.66, 0.0, -59.871361, 20.199686, 18.0, -175.68], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1404.705882], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1404.705882] },
    Key { t: 1.2305, v: [0.079, -0.2735, -0.642, -3.6, -47.271361, 20.199686, 18.0, -327.195], min: [0.049331, -0.073996, 0.098662, -19.732337, 69.063181, 0.0, 0.0, -507.254902], mout: [0.049331, -0.073996, 0.098662, -19.732337, 69.063181, 0.0, 0.0, -507.254902] },
    Key { t: 1.46, v: [0.09, -0.29, -0.62, -8.0, -31.871361, 20.199686, 18.0, -366.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.53, v: [0.09, -0.29, -0.62, -8.0, -31.871361, 20.199686, 18.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 1.83, v: [0.25, -0.3, -0.62, 12.0, -26.338967, -28.705831, 180.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.43, v: [0.26, -0.29, -0.62, 8.0, -29.338967, -24.705831, 162.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Key { t: 2.87, v: [0.31, -0.4, -0.56, 4.0, -24.801346, -2.376047, 0.0, -360.0], min: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], mout: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
];

const CLIPS: &[Clip] = &[
    Clip { id: ClipId::sword_lr, keys: KEYS_SWORD_LR, duration: 0.72, rot_lag: 0.025, chain_at: 0.41, chain_until: 0.55, blend_in: 0.07, chain_blend: 0.08, blend_out: 0.15, vary: true, events: &[(0.235, AnimEvent::Swing), (0.34, AnimEvent::Impact)] },
    Clip { id: ClipId::sword_rl, keys: KEYS_SWORD_RL, duration: 0.64, rot_lag: 0.025, chain_at: 0.29, chain_until: 0.42, blend_in: 0.07, chain_blend: 0.08, blend_out: 0.15, vary: true, events: &[(0.1, AnimEvent::Swing), (0.21, AnimEvent::Impact)] },
    Clip { id: ClipId::sword_thrust, keys: KEYS_SWORD_THRUST, duration: 0.76, rot_lag: 0.012, chain_at: 0.62, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.1, blend_out: 0.15, vary: true, events: &[(0.24, AnimEvent::Swing), (0.317, AnimEvent::Impact)] },
    Clip { id: ClipId::axe_lr, keys: KEYS_AXE_LR, duration: 0.8496, rot_lag: 0.025, chain_at: 0.4838, chain_until: 0.649, blend_in: 0.07, chain_blend: 0.08, blend_out: 0.15, vary: true, events: &[(0.2773, AnimEvent::Swing), (0.3967, AnimEvent::Impact)] },
    Clip { id: ClipId::axe_rl, keys: KEYS_AXE_RL, duration: 0.7906, rot_lag: 0.025, chain_at: 0.3776, chain_until: 0.531, blend_in: 0.07, chain_blend: 0.08, blend_out: 0.15, vary: true, events: &[(0.1534, AnimEvent::Swing), (0.2787, AnimEvent::Impact)] },
    Clip { id: ClipId::axe_cleave, keys: KEYS_AXE_CLEAVE, duration: 0.98, rot_lag: 0.012, chain_at: 0.6, chain_until: 0.78, blend_in: 0.07, chain_blend: 0.1, blend_out: 0.15, vary: true, events: &[(0.33, AnimEvent::Swing), (0.46, AnimEvent::Impact)] },
    Clip { id: ClipId::pick_center, keys: KEYS_PICK_CENTER, duration: 0.8, rot_lag: 0.008, chain_at: 0.64, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.23, AnimEvent::Swing), (0.378, AnimEvent::Impact)] },
    Clip { id: ClipId::pick_right, keys: KEYS_PICK_RIGHT, duration: 0.8, rot_lag: 0.008, chain_at: 0.64, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.23, AnimEvent::Swing), (0.378, AnimEvent::Impact)] },
    Clip { id: ClipId::pick_left, keys: KEYS_PICK_LEFT, duration: 0.8, rot_lag: 0.008, chain_at: 0.64, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.23, AnimEvent::Swing), (0.378, AnimEvent::Impact)] },
    Clip { id: ClipId::axe_chop, keys: KEYS_AXE_CHOP, duration: 0.84, rot_lag: 0.008, chain_at: 0.672, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.2415, AnimEvent::Swing), (0.3965, AnimEvent::Impact)] },
    Clip { id: ClipId::axe_embed, keys: KEYS_AXE_EMBED, duration: 1.1, rot_lag: 0.008, chain_at: 0.88, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.3, AnimEvent::Swing), (0.438, AnimEvent::Impact)] },
    Clip { id: ClipId::scythe_mow, keys: KEYS_SCYTHE_MOW, duration: 0.66, rot_lag: 0.03, chain_at: 0.48, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.15, AnimEvent::Swing), (0.31, AnimEvent::Impact)] },
    Clip { id: ClipId::scythe_mow_r, keys: KEYS_SCYTHE_MOW_R, duration: 0.66, rot_lag: 0.03, chain_at: 0.48, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.15, AnimEvent::Swing), (0.31, AnimEvent::Impact)] },
    Clip { id: ClipId::scythe_mow_l, keys: KEYS_SCYTHE_MOW_L, duration: 0.66, rot_lag: 0.03, chain_at: 0.48, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.15, AnimEvent::Swing), (0.31, AnimEvent::Impact)] },
    Clip { id: ClipId::shovel_dig, keys: KEYS_SHOVEL_DIG, duration: 0.78, rot_lag: 0.012, chain_at: 0.58, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.0, AnimEvent::Swing), (0.162, AnimEvent::Impact)] },
    Clip { id: ClipId::shovel_dig_r, keys: KEYS_SHOVEL_DIG_R, duration: 0.78, rot_lag: 0.012, chain_at: 0.58, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.0, AnimEvent::Swing), (0.162, AnimEvent::Impact)] },
    Clip { id: ClipId::shovel_dig_l, keys: KEYS_SHOVEL_DIG_L, duration: 0.78, rot_lag: 0.012, chain_at: 0.58, chain_until: 1000000.0, blend_in: 0.07, chain_blend: 0.12, blend_out: 0.15, vary: true, events: &[(0.0, AnimEvent::Swing), (0.162, AnimEvent::Impact)] },
    Clip { id: ClipId::sword_inspect, keys: KEYS_SWORD_INSPECT, duration: 3.4, rot_lag: 0.035, chain_at: 3.4, chain_until: 1000000.0, blend_in: 0.1, chain_blend: 0.06, blend_out: 0.2, vary: false, events: &[] },
    Clip { id: ClipId::scythe_inspect, keys: KEYS_SCYTHE_INSPECT, duration: 3.54, rot_lag: 0.035, chain_at: 3.54, chain_until: 1000000.0, blend_in: 0.1, chain_blend: 0.06, blend_out: 0.2, vary: false, events: &[] },
    Clip { id: ClipId::hammer_inspect, keys: KEYS_HAMMER_INSPECT, duration: 2.82, rot_lag: 0.035, chain_at: 2.82, chain_until: 1000000.0, blend_in: 0.1, chain_blend: 0.06, blend_out: 0.2, vary: false, events: &[] },
    Clip { id: ClipId::staff_inspect, keys: KEYS_STAFF_INSPECT, duration: 2.87, rot_lag: 0.035, chain_at: 2.87, chain_until: 1000000.0, blend_in: 0.1, chain_blend: 0.06, blend_out: 0.2, vary: false, events: &[] },
];

/// Grip-to-top length (m) along the handle that the poses were authored for.
pub const TOOL_LEN: [(Tool, f32); 7] = [(Tool::Pickaxe, 0.48), (Tool::Sword, 0.62), (Tool::Axe, 0.46), (Tool::Scythe, 0.82), (Tool::Shovel, 0.6), (Tool::Hammer, 0.38), (Tool::Staff, 0.85)];

/// Rest pose channels each clip starts from and returns to (close to the game's idle).
pub fn rest_channels(tool: Tool) -> Option<[f32; 8]> {
    Some(match tool {
        Tool::Pickaxe => [0.31, -0.3, -0.5, 8.0, -7.937685, 11.842292, 70.0, 0.0],
        Tool::Sword => [0.3, -0.3, -0.5, 6.0, -23.754361, 4.203104, -30.0, 0.0],
        Tool::Axe => [0.31, -0.3, -0.5, 8.0, -1.039311, 16.298914, 62.0, 0.0],
        Tool::Scythe => [0.33, -0.36, -0.56, 4.0, -26.106965, -5.210583, 90.0, 0.0],
        Tool::Shovel => [0.31, -0.32, -0.5, 6.0, -20.022425, 4.290018, 8.0, 0.0],
        Tool::Hammer => [0.31, -0.29, -0.48, 8.0, 4.104744, 20.087562, 70.0, 0.0],
        Tool::Staff => [0.31, -0.4, -0.56, 4.0, -24.801346, -2.376047, 0.0, 0.0],
        Tool::FishingRod => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axe_cleaves_players_and_keeps_the_old_swing_for_the_rest() {
        let mut a = ViewmodelAnimator::new(7);
        assert!(a.attack(Tool::Axe, Target::Air));
        assert_eq!(a.current_clip(), Some(ClipId::axe_lr));
        let mut a = ViewmodelAnimator::new(7);
        assert!(a.attack(Tool::Axe, Target::Creature));
        assert_eq!(a.current_clip(), Some(ClipId::axe_cleave));
        assert!(a.take_started().is_some_and(|t| t > 0.4) && a.take_started().is_none());
        // Одно попадание, рука возвращается, без рывков за кадр.
        let (mut hits, mut ended, mut last) = (0, false, None::<Vec3>);
        for _ in 0..240 {
            let o = a.update(1.0 / 144.0);
            hits += o.events.iter().filter(|e| **e == AnimEvent::Impact).count();
            ended |= o.events.contains(&AnimEvent::End);
            if let Some(p) = o.pose {
                assert!(last.is_none_or(|l| l.distance(p.pos) < 0.05));
                last = Some(p.pos);
            }
        }
        assert!(hits == 1 && ended);
        // Замах выше покоя, удар ниже и левее замаха.
        let (up, down) = (cleave_pose(0.33).pos, cleave_pose(0.6).pos);
        assert!(up.y > 0.0 && down.y < -0.25 && down.x < up.x - 0.25);
    }
}
