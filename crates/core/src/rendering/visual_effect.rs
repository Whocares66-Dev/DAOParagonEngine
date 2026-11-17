//! A visual effect's phases and its clips' values (`CCVisualEffect`): which phase a tree goes to, how long an effect's
//! visual makes it last, and what a phase's clip gives a channel at a time. The effect's nodes, emitters and drawing are
//! the app's (render/vfx).

use crate::animation::clip_set::Sampling;
use crate::math::{Quat, Vec3};
use crate::rendering::emitter::tag;

/// The cast's phase, in the machine's order (the animation table at 0x00B23D94: vfxcast, vfximpact, vfxduration,
/// vfxcessation).
pub const CAST: usize = 0;
/// The impact's phase.
pub const IMPACT: usize = 1;
/// The duration's phase.
pub const DURATION: usize = 2;
/// The cessation's phase.
pub const CESSATION: usize = 3;
/// Past the last phase: the effect is done.
pub const DONE: usize = 4;

/// The first phase from `from` the tree has (`CCVisualEffect::AdvancePhase` 0x007EAC30 advances past the ones it lacks);
/// a stopping effect skips to its cessation. An effect whose tree has no phase at all keeps a clipless duration while it
/// lasts (its emitters at their blueprint's values). `has` says which of the four phases the tree has a clip for.
pub fn next_phase(has: [bool; DONE], from: usize, stopping: bool) -> usize {
    if has.iter().all(|h| !h) {
        return if stopping { DONE } else { DURATION };
    }
    let from = if stopping { from.max(CESSATION) } else { from };
    (from..DONE).find(|&p| has[p]).unwrap_or(DONE)
}

/// `CCVisualEffect::AdvancePhase` (0x007EAC30) asked from outside the update: an unstarted effect (`held`, the exe's
/// phase 0) starts at the first phase its tree has, the cast among them (`SetPhase(1)` at 0x007EAC40, then 2, 3, 4); a
/// started one goes on to the first later phase it has. The phase it goes to, and whether the duration's clip, left for
/// the cessation, fades out (`FadeOutPhaseAnimation` 0x007EACFD) where the cast's and the impact's stop outright
/// (`StopPhaseAnimation` 0x007EAC68, 0x007EACA0, 0x007EACE5, 0x007EACF1).
pub fn advance_phase(has: [bool; DONE], phase: usize, held: bool) -> (usize, bool) {
    let in_duration = !held && phase == DURATION;
    let from = if held { CAST } else { phase + 1 };
    let next = next_phase(has, from, false);
    (next, in_duration && next == CESSATION && has[DURATION])
}

/// `CCVisualEffect::SetPosition` (0x007E9A10): an unstarted effect (its phase, +0x444, 0: the test at 0x007E9A1C) keeps
/// the position (`kept`, +0x120) and its object stays where it is; a started one's object is moved there
/// (`CCObject::SetPosition`, CALL 0x007E9A2C, and its animation with it, `AnimBase::SetPosition` at 0x007E9A43) and what
/// it kept is left as it was. `object` is the place the effect's object is drawn at.
///
/// The maker hands an effect its place while it is unstarted (`VfxManager::CreateEffect`, CALL 0x0079E8F8), and the
/// placement's end hands an area's effect its own kept place back once it is started (`VfxManager::FinishPlacement`,
/// CALL 0x0079DA9C).
///
/// Left: the kept position is copied as one 16-byte block (`MOVAPS` at 0x007E9A53, the stack aligned for it at
/// 0x007E9A13), the float past the vector with it, which nothing reads back (0x0079DA95 hands the same slot in again as a
/// position). The false pushed to `CCObject::SetPosition` (0x007E9A29) is that function's own argument.
pub fn set_position(started: bool, kept: &mut Vec3, object: &mut Vec3, position: Vec3) {
    if started {
        *object = position;
    } else {
        *kept = position;
    }
}

/// The cast's animation row, vfxcast.
const VFXCAST_ROW: i32 = 0x1F4;
/// The duration's animation row, vfxduration, whose length `GetStopMode` asks first (the push at 0x007E9AD1).
const VFXDURATION_ROW: i32 = 0x1F5;
/// The impact's animation row, vfximpact, asked once the duration has no length (the push at 0x007E9AE1).
const VFXIMPACT_ROW: i32 = 0x1F6;
/// The cessation's animation row, vfxcessation, whose length the fit takes off a temporary effect (the push at
/// 0x0079FB3D in `FitDurationToVisual`).
const VFXCESSATION_ROW: i32 = 0x1F7;
/// Each phase's animation row, in the machine's order (the animation table at 0x00B23D94: vfxcast, vfximpact,
/// vfxduration, vfxcessation): the row whose clip a visual's tree is asked for the phase.
pub const PHASE_ROWS: [i32; DONE] = [VFXCAST_ROW, VFXIMPACT_ROW, VFXDURATION_ROW, VFXCESSATION_ROW];

/// `GetStopMode` (0x007E9AD0) answering 1 (else 2): a tree with an impact and no duration. Each is the clip's length in
/// whole milliseconds (`CCCreature::AnimationLength` 0x00694E50 through `AnimBase::GetNodeLengthById` 0x00A5F7A0), so a
/// clip of no length, or under a millisecond, counts as none: the duration's under 1 ms (the `JG` at 0x007E9ADF) and the
/// impact's at least 1 ms (0x007E9AF4). `seconds` is each phase's clip's length as its file gives it, 0 for a phase the
/// tree lacks (the exe's -1000 ms for a named row no tree has, `MISSING_NODE_MS`, is as short of a millisecond).
pub fn impact_only(seconds: [f32; DONE]) -> bool {
    let ms = |row: i32, phase: usize| crate::animation::get_node_length_by_id(row, Some(seconds[phase]), true);
    ms(VFXDURATION_ROW, DURATION) <= 0 && ms(VFXIMPACT_ROW, IMPACT) > 0
}

/// An effect's duration type for one that ends at once (`DurationType` 1).
const INSTANT: i32 = 1;

/// What FitDurationToVisual (0x0079FA70, once the effect has started; AgeEffect 0x007A0B10) makes of an effect's duration
/// for its visual, for an effect `EffectData::keeps_its_duration` (0x0079F380) answers false of: instant with a duration clip, or
/// lasting with an impact only, it becomes temporary, for the impact and duration clips; temporary, it ends the
/// cessation's length early, an impact-only one no later than its clips. None: unchanged.
pub fn fitted_duration(seconds: [f32; DONE], duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    let only = impact_only(seconds);
    match duration_type {
        INSTANT if only => return None,
        INSTANT | crate::game::effects::DURATION_TEMPORARY => {}
        _ if !only => return None,
        _ => {}
    }
    let length = |phase: usize| seconds[phase].max(0.0);
    let clips = length(IMPACT) + length(DURATION);
    if duration_type != crate::game::effects::DURATION_TEMPORARY {
        return Some((crate::game::effects::DURATION_TEMPORARY, clips));
    }
    let lasting = if only { duration.min(clips) } else { duration };
    Some((
        crate::game::effects::DURATION_TEMPORARY,
        (lasting - length(CESSATION)).max(0.0),
    ))
}

/// The steps a clip's keys quantise its length to: a key's time is a 16-bit share of the length.
const KEY_TIME_STEPS: f32 = 65535.0;

/// A phase's clip: its length, the channels bound to what they drive, its events' emitters.
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseClip {
    pub length: f32,
    /// As the file gives it: `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70) count a clip of no length
    /// as none.
    pub seconds: f32,
    pub channels: Vec<Channel>,
    /// Event 16's bursts: when, and the emitter name the event's text gives (empty: every burst emitter), matched as it
    /// fires ([`crate::rendering::scene_object::trigger_emitter_burst`]).
    pub events: Vec<(f32, String)>,
    /// The list its flags put it in (`Sampling::of`, 0x008149D0): the normal tree, the override list or the additive one.
    pub sampling: Sampling,
}

impl PhaseClip {
    /// Time quantised to a 16-bit share of the clip's length, as its keys are.
    pub fn quantised(&self, time: f32) -> f32 {
        (time / self.length * KEY_TIME_STEPS).floor() / KEY_TIME_STEPS * self.length
    }

    /// Its value for what a channel drives, where it keys that.
    pub fn value(&self, item: usize, parameter: u32, time: f32) -> Option<[f32; 4]> {
        self.channels
            .iter()
            .find(|c| c.item == item && c.parameter == parameter)
            .map(|c| c.sample(time))
    }
}

/// One channel of a clip: the item and the export it drives, and its keys in time's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub item: usize,
    pub parameter: u32,
    pub keys: Vec<(f32, [f32; 4])>,
}

/// The least span between two keys a time is shared over.
const LEAST_KEY_SPAN: f32 = 1e-6;

impl Channel {
    /// The value at a time: linear between the keys, flat past the ends; a rotation's by `Quaternion::Slerp`
    /// (0x004CBC10), which blends them as rotations.
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let keys = &self.keys;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.0 || keys.len() == 1 {
            return first.1;
        }
        let at = keys.partition_point(|k| k.0 <= t);
        if at >= keys.len() {
            return keys[keys.len() - 1].1;
        }
        let (a, b) = (keys[at - 1], keys[at]);
        let s = ((t - a.0) / (b.0 - a.0).max(LEAST_KEY_SPAN)).clamp(0.0, 1.0);
        if matches!(self.parameter, tag::ROTATION | tag::GOB_ROTATION) {
            return Quat::from_array(a.1).slerp(Quat::from_array(b.1), s).to_array();
        }
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * s)
    }
}

/// `Animation::AccumulateWeightedFloat` (0x00810E30): the accumulated value at its total weight and a new one at its
/// weight make their weighted mean, (acc W + v w) / (W + w).
fn accumulate_weighted_float(acc: f32, total: f32, v: f32, w: f32) -> f32 {
    (acc * total + v * w) / (total + w)
}

/// `Animation::UpdateFloatController` (0x00544F30), one float: `normal` is the normal tree's blend (0x00544410), and the
/// override and additive lists' entries are (value, weight) of each clip that keys the channel. The override entries of a
/// weight above 0 make their weighted mean `Vo` of total `Wo` (`AccumulateOverrideFloat` 0x005442B0); at `Wo` of 1 or more
/// `Vo` is the value, else the normal blend and `Vo` are meant at 1 - `Wo` and `Wo` (0x00810E30), the normal value alone
/// with no override. Each additive entry of a weight above 0 then adds its value times its weight (`ApplyAdditiveFloat`
/// 0x00544370, `AddScaledFloat` 0x00810E70).
pub fn update_float_controller(
    normal: f32,
    overrides: impl IntoIterator<Item = (f32, f32)>,
    additive: impl IntoIterator<Item = (f32, f32)>,
) -> f32 {
    let (mut over, mut total) = (0.0, 0.0);
    for (v, w) in overrides.into_iter().filter(|&(_, w)| w > 0.0) {
        over = accumulate_weighted_float(over, total, v, w);
        total += w;
    }
    let mut value = if total >= 1.0 {
        over
    } else if total > 0.0 {
        accumulate_weighted_float(normal, 1.0 - total, over, total)
    } else {
        normal
    };
    for (v, w) in additive.into_iter().filter(|&(_, w)| w > 0.0) {
        value += v * w;
    }
    value
}

/// `Animation::AccumulateWeightedRotation` (0x00811130): the accumulated rotation at its total weight and a new one at
/// its weight make their running mean, `slerp(acc, q, w / (W + w))` (`Quaternion::Slerp` 0x004CBC10), and the total
/// becomes `W + w`. The exe takes 1 / (W + w) by `RCPSS` refined by two Newton steps (0x00811167 to 0x0081119F), the
/// processor's estimate; the exact value is used here.
fn accumulate_weighted_rotation(acc: Quat, total: &mut f32, q: Quat, w: f32) -> Quat {
    *total += w;
    acc.slerp(q, w / *total)
}

/// `Animation::UpdateRotationController` (0x00545020), one rotation channel: `normal` is the normal tree's blend
/// (`BlendTreeRotation` 0x00544700), and the override and additive lists' entries are (rotation, weight) of each clip
/// that keys the channel. The override entries of a weight above 0 make their running mean `Qo` of total `Wo` from no
/// turn (`BlendRotations` 0x00544510, `GetNeutralRotation` 0x008112E0); at `Wo` of 1 or more `Qo` is the rotation, else
/// the normal blend and `Qo` are meant at 1 - `Wo` and `Wo` (0x00811130 at 0x00545100, so `slerp(Qn, Qo, Wo)`), the
/// normal blend alone with no override. Each additive entry of a weight above 0 then turns it on its left by its key from
/// no turn by its weight, `slerp(I, q, w) * Q` (`ApplyAdditiveRotation` 0x00544620, `ComposeAdditiveRotation`
/// 0x008111E0).
pub fn update_rotation_controller(
    normal: Quat,
    overrides: impl IntoIterator<Item = (Quat, f32)>,
    additive: impl IntoIterator<Item = (Quat, f32)>,
) -> Quat {
    let (mut over, mut total) = (Quat::IDENTITY, 0.0);
    for (q, w) in overrides.into_iter().filter(|&(_, w)| w > 0.0) {
        over = accumulate_weighted_rotation(over, &mut total, q, w);
    }
    let mut value = if total >= 1.0 {
        over
    } else if total > 0.0 {
        accumulate_weighted_rotation(normal, &mut (1.0 - total), over, total)
    } else {
        normal
    };
    for (q, w) in additive.into_iter().filter(|&(_, w)| w > 0.0) {
        value = Quat::IDENTITY.slerp(q, w) * value;
    }
    value
}

/// A bound channel's value this frame from the active clips (heaviest last), each as its value where it keys the
/// channel, its weight and its list. The normal tree is the normal clips' weighted mean (0x00544410, a rotation's
/// 0x00544700), a clip that does not key the channel counting as its `rest`, as nothing active does. A float channel's
/// lanes are each the float controller's ([`update_float_controller`], 0x00544F30), its override and additive clips over
/// the normal tree's: the vec3 and vec4 controllers (0x00544E20, 0x00545170) are the same steps with each lane meant
/// alone (0x00811030, 0x00810F40). A rotation's is the rotation controller's ([`update_rotation_controller`],
/// 0x00545020) over the normal tree's.
pub fn channel_value(parameter: u32, rest: [f32; 4], active: &[(Option<[f32; 4]>, f32, Sampling)]) -> [f32; 4] {
    let (mut normal, mut total) = (rest, 0.0);
    for &(v, w, _) in active.iter().filter(|a| a.2 == Sampling::Normal) {
        let v = v.unwrap_or(rest);
        normal = if total > 0.0 {
            blend_value(parameter, normal, v, total, w)
        } else {
            v
        };
        total += w;
    }
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        let list = |sampling: Sampling| {
            active
                .iter()
                .filter(move |a| a.2 == sampling)
                .filter_map(|&(v, w, _)| v.map(|v| (Quat::from_array(v), w)))
        };
        return update_rotation_controller(
            Quat::from_array(normal),
            list(Sampling::Override),
            list(Sampling::Additive),
        )
        .to_array();
    }
    let list = |sampling: Sampling, lane: usize| {
        active
            .iter()
            .filter(move |a| a.2 == sampling)
            .filter_map(move |&(v, w, _)| v.map(|v| (v[lane], w)))
    };
    std::array::from_fn(|lane| {
        update_float_controller(
            normal[lane],
            list(Sampling::Override, lane),
            list(Sampling::Additive, lane),
        )
    })
}

/// One step of the tree's weighted mean of a channel (0x00810E30: (acc W + v w) / (W + w); a rotation's by the running
/// slerp, 0x00811130, `Quaternion::Slerp` 0x004CBC10).
pub fn blend_value(parameter: u32, acc: [f32; 4], v: [f32; 4], total: f32, w: f32) -> [f32; 4] {
    let s = w / (total + w);
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        return Quat::from_array(acc).slerp(Quat::from_array(v), s).to_array();
    }
    std::array::from_fn(|i| acc[i] + (v[i] - acc[i]) * s)
}

/// A colour byte's greatest value, which a tint's channels are shares of.
const BYTE_MOST: f32 = 255.0;

/// vfx_base's Tint as `CCVisualEffect::LoadFromRow` (0x007EA550) reads the text the row loader kept (0x007E9EF2):
/// `String::WideToLong` (0x004C0990, CALL 0x007EA5C8; [`crate::vm::strings::wcstoul`]), so decimal, `0x` hex or `0`
/// octal as far as its digits go, read as 0xAARRGGBB and made (R, G, B, A) / 255 (0x007EA5D5-0x007EA678); none for 0
/// (JZ at 0x007EA5CF).
pub fn tint_of(text: &str) -> Option<[f32; 4]> {
    let value = crate::scripting::strings::wcstoul(text);
    (value != 0).then(|| {
        let [a, r, g, b] = value.to_be_bytes();
        [r, g, b, a].map(|channel| f32::from(channel) / BYTE_MOST)
    })
}

/// The tint `CCVisualEffect::LoadFromRow` (0x007EA550) hands `VfxObject::SetTint`: the params' own (+0xC, CALL 0x007EAA6E)
/// where they give one, the row's Tint being then never read (JNZ at 0x007EA5B4); else the row's ([`tint_of`], CALL
/// 0x007EAA84); else none.
pub fn load_from_row_tint(params: Option<[f32; 4]>, row: &str) -> Option<[f32; 4]> {
    params.or_else(|| tint_of(row))
}

/// `CCVisualEffect::LoadFromRow` (0x007EA550)'s first failure: a crust row (the vfx cache entry's +0xE, read at 0x007EA850)
/// with no crust target (0, the compare at 0x007EA85F) answers false before any model is loaded (0x007EA86A).
pub fn load_from_row_lacks_crust_target(crust_row: bool, crust_target: Option<u32>) -> bool {
    crust_row && crust_target.is_none()
}

/// `CCVisualEffect::LoadFromRow` (0x007EA550): the flag bits of the effect's model object after the load, a PauseAnimate row
/// (the vfx cache entry's +0xD, 0x007EA9CA) setting [`crate::rendering::scene_object::PAUSE_ANIMATE`] (the model's slot +0x9C with
/// 0x2000, 0x007EA9ED), so the effect runs on the real clock; any other row leaving them as they are.
pub fn load_from_row_object_flags(pause_animate_row: bool, flags: u32) -> u32 {
    if pause_animate_row {
        flags | crate::rendering::scene_object::PAUSE_ANIMATE
    } else {
        flags
    }
}

/// Whose model an effect's owner answers for its crust (the owner's slot 0x10C, called by `VfxManager::CreateEffect` at
/// 0x0079E95F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelOf {
    /// Any object but an item: its own model (`CCObject::GetModelObject` 0x0069A100, a jump to 0x006958D0).
    Own,
    /// An item (`CCItem::GetModelObject` 0x00753E70): a model of its wearer (the item's +0x4A8), or none without one.
    Item { wearer: Option<u32> },
}

/// The wearer's model as `CCItem::GetModelObject` (0x00753E70) reads it: the wearer's slot +0x60 (CALL at 0x00753F56) and, for a
/// model it gives, whether that model wields (its +0x10 bit 2, the test at 0x00753F6D: an `AnimBaseWield`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WearerModel {
    /// The slot gives no model (the test at 0x00753F58).
    None,
    /// A model that wields weapons.
    Wields,
    /// A model that wields none.
    Other,
}

/// What `CCItem::GetModelObject` (0x00753E70) answers for an item: the model its effects' crust is made over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemModelObject {
    /// No model: the item has no wearer (+0x4A8 of -1, `XOR EAX,EAX` at 0x00753E82) or its wearer has no model (0x00753F5C).
    None,
    /// The wearer's weapon model of this appearance slot (`AnimBaseWield::GetWeapon` 0x00A66B40, CALL at 0x00753F76), which is
    /// none where the slot holds no weapon model (its null at 0x00A66B57).
    Weapon(u8),
    /// The wearer's own model (`CCObject::GetModelObject` 0x006958D0, the jump at 0x00753F8C).
    Wearer,
}

/// The wield slots `CCItem::GetModelObject` (0x00753E70) finds the item in, in the order it tries them, each with the
/// appearance slot of its weapon model: the main hand (`ItemIn(0)` at 0x00753EAC) the main hand's 3 (0x00753EFF), the off hand
/// (`ItemIn(1)` at 0x00753EBF) and the ranged ammunition (`ItemIn(2)` at 0x00753ED2) the off hand's 4 (0x00753F45).
const WIELD_SLOTS: [(i32, u8); 3] = [
    (crate::game::items::SLOT_MAIN, 3),
    (crate::game::items::SLOT_OFFHAND, 4),
    (crate::game::items::SLOT_RANGEDAMMO, 4),
];

/// `CCItem::GetModelObject` (0x00753E70): the model an item's effects are made over, given its wearer's equipped items by
/// inventory slot (none for an item no one wears) and the wearer's model. An item in a wield slot of a wielding model is its
/// weapon model of that slot's appearance slot; any other item worn, or a wield slot's item on a model that wields none, is
/// the wearer's own model.
pub fn get_model_object(
    item: u32,
    wearer: Option<&std::collections::BTreeMap<i32, u32>>,
    model: WearerModel,
) -> ItemModelObject {
    let Some(equipped) = wearer else {
        return ItemModelObject::None;
    };
    let wield_slot = WIELD_SLOTS
        .iter()
        .find(|(inventory, _)| equipped.get(inventory) == Some(&item))
        .map(|&(_, slot)| slot);
    match (model, wield_slot) {
        (WearerModel::None, _) => ItemModelObject::None,
        (WearerModel::Wields, Some(slot)) => ItemModelObject::Weapon(slot),
        _ => ItemModelObject::Wearer,
    }
}

/// The id the model an owner's slot 0x10C gives answers (the model's slot 0x3C, CALL at 0x0079E98E), or none where the
/// slot gives no model.
///
/// - An object's own model answers the object's id: `VfxManager::CollectEffectsOfObject` (0x0079E4C0) matches a model's
///   answer against effects' owners (+0x450), which are object ids.
/// - An item with no wearer (+0x4A8 of -1, the compare at 0x00753E79) gives none (`XOR EAX,EAX` at 0x00753E82).
/// - An item its wearer holds in wield slot 0, 1 or 2 of an `AnimBaseWield` model (its +0x10 bit 2) gives the weapon
///   model (`AnimBaseWield::GetWeapon` 0x00A66B40, of the appearance's slot 3 or 4); any other item worn gives the
///   wearer's own model (`CCObject::GetModelObject`, the tail of 0x00753E70). Either answers the wearer's id: the weapon
///   model is made with the wearer's id (`EquipWeaponModel` 0x006A6940 is handed the creature's +4 attribute by
///   `CCCreature` 0x006B19B0 at 0x006B1A4E and passes it, twice, through `LoadWeaponAndApplyTint` 0x006A1240 and
///   `AnimBaseWield::LoadWeapon` 0x00A672F0 to `AnimModelLods::LoadModel` 0x00A68B30 and the graphics' model maker,
///   g_graphics slot 0x80), as a placeable's model is made with its own id (`CCPlaceable::LoadModel` 0x00752600 through
///   `AnimBase::LoadModel` 0x00A5CEB0). That the weapon model's slot 0x3C answers that id is inferred (dev/inferences.csv).
pub fn model_object_id(object: u32, model: ModelOf) -> Option<u32> {
    match model {
        ModelOf::Own => Some(object),
        ModelOf::Item { wearer } => wearer,
    }
}

/// The objects a visual effect is held against (`CCVisualEffect` +0x450, its owner, and +0x454, its crust target: the
/// object whose model a crust row is made over). None for an effect no game object placed (a room's, a model's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectObjects {
    /// +0x450.
    pub owner: Option<u32>,
    /// +0x454.
    pub crust_target: Option<u32>,
}

impl EffectObjects {
    /// `VfxManager::CreateEffect` (0x0079E8A0) given no crust target, as every caller of `VfxManager::Place` (0x0079EDC0)
    /// but `DuplicateAttachedEffects` (0x0079EF50) gives it: the owner is the descriptor's object (+4, stored at
    /// 0x0079E97D); a crust row (the vfx cache entry's +0xE, read at 0x0079E926 and tested at 0x0079E94A) on an owner the
    /// client finds (`GetObjectById`, 0x0079E93F, tested at 0x0079E946) has the id its owner's model answers as its crust
    /// target (`model`, see [`model_object_id`]; stored at 0x0079E990 where there is a model, the test at 0x0079E983).
    /// An owner not found (`model` none) gives no crust target.
    pub fn create(owner: u32, crust_row: bool, model: Option<u32>) -> Self {
        Self {
            owner: Some(owner),
            crust_target: model.filter(|_| crust_row),
        }
    }

    /// `VfxManager::RemoveEffectsOfObject` (0x0079EC20)'s test: the effect is the object's where its owner (the compare at
    /// 0x0079EC64) or its crust target (0x0079EC6C) is the object. Gracefully or not, it ends then.
    pub fn is_of(&self, object: u32) -> bool {
        self.owner == Some(object) || self.crust_target == Some(object)
    }

    /// `VfxManager::RemoveEffectsOfObject` (0x0079EC20) over the removals asked since the last frame, each an object and its
    /// `stopGracefully`: how the effect ends, where any of them is its object ([`Self::is_of`]), else none.
    pub fn remove_effects_of_object(&self, removals: &[(u32, bool)]) -> Option<EffectRemoval> {
        EffectRemoval::of(
            removals
                .iter()
                .filter(|&&(object, _)| self.is_of(object))
                .map(|&(_, gracefully)| gracefully),
        )
    }
}

/// How `VfxManager::RemoveEffectsOfObject` (0x0079EC20) ends an effect of the object, by its `stopGracefully` (the
/// `TEST BL,BL` at 0x0079EC74). Ordered so the stronger wins: an effect asked both ways ends at once, as the exe's calls do
/// in either order (destroyed first, the graceful call finds it gone; stopped first, the destroy still takes it at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectRemoval {
    /// `stopGracefully` true: `Remove(handle, 0)` (0x0079EAE0, the call at 0x0079EC85), which `StopEffect` (0x0079E3E0)
    /// takes as not immediate: its cessation plays.
    Stop,
    /// `stopGracefully` false: `DestroyEffect` (0x0079DF10, the call at 0x0079EC8F), at once, no cessation.
    Destroy,
}

impl EffectRemoval {
    /// The ending of an effect matched by removals with these `stopGracefully`s: a destroy wins over a stop; none, no
    /// ending.
    pub fn of(stop_gracefully: impl IntoIterator<Item = bool>) -> Option<Self> {
        stop_gracefully
            .into_iter()
            .map(|gracefully| if gracefully { Self::Stop } else { Self::Destroy })
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place an effect kept before the call, the place its object is at before it, and the position handed in.
    const KEPT: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    const OBJECT: Vec3 = Vec3::new(-4.0, -5.0, -6.0);
    const POSITION: Vec3 = Vec3::new(7.0, 8.0, 9.0);

    /// `CCVisualEffect::SetPosition` 0x007E9A10: an effect in phase 0 (0x007E9A1C) keeps the position at +0x120
    /// (0x007E9A53-0x007E9A56), over what it kept before.
    #[test]
    fn set_position_0x007e9a10_an_unstarted_effect_keeps_the_position() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(false, &mut kept, &mut object, POSITION);
        assert_eq!(kept, POSITION);
    }

    /// `CCVisualEffect::SetPosition` 0x007E9A10: the phase-0 branch (JZ 0x007E9A24 to 0x007E9A50) calls neither
    /// `CCObject::SetPosition` nor `AnimBase::SetPosition`: the object stays where it is.
    #[test]
    fn set_position_0x007e9a10_an_unstarted_effects_object_is_not_moved() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(false, &mut kept, &mut object, POSITION);
        assert_eq!(object, OBJECT);
    }

    /// `CCVisualEffect::SetPosition` 0x007E9A10: an effect in any phase but 0 has its object moved to the position
    /// (`CCObject::SetPosition`, CALL 0x007E9A2C; its animation with it, CALL 0x007E9A43).
    #[test]
    fn set_position_0x007e9a10_a_started_effects_object_is_moved_to_the_position() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(true, &mut kept, &mut object, POSITION);
        assert_eq!(object, POSITION);
    }

    /// `CCVisualEffect::SetPosition` 0x007E9A10: the started branch (0x007E9A26-0x007E9A4D) never writes +0x120: what the
    /// effect kept is as it was.
    #[test]
    fn set_position_0x007e9a10_a_started_effect_leaves_its_kept_position() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(true, &mut kept, &mut object, POSITION);
        assert_eq!(kept, KEPT);
    }

    /// `VfxManager::CreateEffect` hands the place to the effect it has just made, unstarted (CALL 0x0079E8F8), and
    /// `VfxManager::FinishPlacement` hands an area's effect its own kept place (+0x120, the LEA at 0x0079DA95) once it is
    /// started (CALL 0x0079DA9C): the object is not moved by the first and ends at the place first handed in.
    #[test]
    fn set_position_0x007e9a10_the_place_kept_at_making_is_the_objects_once_started() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(false, &mut kept, &mut object, POSITION);
        assert_eq!(object, OBJECT, "kept only, while unstarted");
        let handed_back = kept;
        set_position(true, &mut kept, &mut object, handed_back);
        assert_eq!((kept, object), (POSITION, POSITION));
    }

    /// `VfxManager::FinishPlacement` does not advance an effect placed held (+0x448 1: 0x0079DA72-0x0079DA79), so its
    /// phase is still 0 when its kept place is handed back (CALL 0x0079DA9C): the place is copied onto itself and the
    /// object is not moved.
    #[test]
    fn set_position_0x007e9a10_the_kept_place_handed_back_unstarted_moves_nothing() {
        let (mut kept, mut object) = (KEPT, OBJECT);
        set_position(false, &mut kept, &mut object, POSITION);
        let handed_back = kept;
        set_position(false, &mut kept, &mut object, handed_back);
        assert_eq!((kept, object), (POSITION, OBJECT));
    }

    /// `GetStopMode` 0x007E9AD0: an impact of 1 ms or more and no duration, or a duration of 0, is impact-only (stop mode 1;
    /// 0x007E9ADF not taken, 0x007E9AF4 taken).
    #[test]
    fn get_stop_mode_0x007e9ad0_an_impact_without_a_duration_is_impact_only() {
        assert!(impact_only([0.0, 1.0, 0.0, 0.0]));
        assert!(impact_only([2.0, 0.5, 0.0, 3.0]), "the cast and cessation not asked");
        assert!(impact_only([0.0, 0.001, 0.0, 0.0]), "a single millisecond is a clip");
    }

    /// `GetStopMode` 0x007E9AD0: a duration of 1 ms or more is stop mode 2 whatever the impact (the JG at 0x007E9ADF).
    #[test]
    fn get_stop_mode_0x007e9ad0_a_duration_is_not_impact_only() {
        assert!(!impact_only([0.0, 1.0, 2.0, 0.0]));
        assert!(!impact_only([0.0, 0.0, 2.0, 0.0]));
        assert!(!impact_only([0.0, 1.0, 0.001, 0.0]), "a single millisecond of duration");
    }

    /// `GetStopMode` 0x007E9AD0: neither an impact nor a duration of 1 ms or more is stop mode 2 (0x007E9AF4 not taken).
    #[test]
    fn get_stop_mode_0x007e9ad0_no_impact_and_no_duration_is_not_impact_only() {
        assert!(!impact_only([0.0; DONE]));
        assert!(!impact_only([1.0, 0.0, 0.0, 1.0]), "a cast and cessation alone");
    }

    /// `GetStopMode` 0x007E9AD0 through `AnimationLength` 0x00694E50, `GetNodeLengthById` 0x00A5F7A0 and `GetLengthMs`
    /// 0x00A38ED0: lengths are whole milliseconds, truncated, so a clip under 1 ms is none.
    #[test]
    fn get_stop_mode_0x007e9ad0_a_clip_under_a_millisecond_is_none() {
        assert!(
            impact_only([0.0, 1.0, 0.0009, 0.0]),
            "a duration under 1 ms counts as none"
        );
        assert!(
            !impact_only([0.0, 0.0009, 0.0, 0.0]),
            "an impact under 1 ms counts as none"
        );
    }

    /// `GetStopMode` 0x007E9AD0: the TESTs at 0x007E9ADD and 0x007E9AED are signed, so a negative length (the
    /// `MISSING_NODE_MS` of a named row no tree has) is no clip.
    #[test]
    fn get_stop_mode_0x007e9ad0_a_negative_length_is_no_clip() {
        let missing = crate::game::cast::MISSING_NODE_MS as f32 / 1000.0;
        assert!(impact_only([0.0, 1.0, missing, 0.0]));
        assert!(!impact_only([0.0, missing, 0.0, 0.0]));
        assert!(!impact_only([0.0, missing, missing, 0.0]));
    }

    /// Fixture: a creature's object id.
    const WEARER: u32 = 0x10;
    /// Fixture: the id of an item it wields.
    const ITEM: u32 = 0x20;
    /// Fixture: another object.
    const OTHER: u32 = 0x30;

    /// 0x0079E94A: a row that is no crust has no crust target, so only its owner's removal ends it.
    #[test]
    fn an_effect_of_a_row_that_is_no_crust_is_its_owners_alone() {
        let e = EffectObjects::create(
            ITEM,
            false,
            model_object_id(ITEM, ModelOf::Item { wearer: Some(WEARER) }),
        );
        assert_eq!(e.crust_target, None);
        assert!(e.is_of(ITEM));
        assert!(!e.is_of(WEARER));
    }

    /// 0x0079E95F and 0x0069A100: a crust row on a creature is made over its own model, whose id is the creature's.
    #[test]
    fn a_crust_row_on_an_object_targets_the_object_itself() {
        let e = EffectObjects::create(WEARER, true, model_object_id(WEARER, ModelOf::Own));
        assert_eq!((e.owner, e.crust_target), (Some(WEARER), Some(WEARER)));
        assert!(e.is_of(WEARER));
        assert!(!e.is_of(OTHER));
    }

    /// 0x00753E70 and 0x0079EC6C (issue #478): a crust row on a wielded weapon is made over the weapon model, which answers
    /// its wearer's id, so the wearer's removal or deactivation ends it as the item's own does.
    #[test]
    fn a_crust_row_on_a_wielded_item_is_its_wearers_too() {
        let e = EffectObjects::create(
            ITEM,
            true,
            model_object_id(ITEM, ModelOf::Item { wearer: Some(WEARER) }),
        );
        assert_eq!((e.owner, e.crust_target), (Some(ITEM), Some(WEARER)));
        assert!(e.is_of(ITEM));
        assert!(e.is_of(WEARER));
        assert!(!e.is_of(OTHER));
    }

    /// 0x00753E79-0x00753E82: an item with no wearer gives no model, so its crust row has no crust target.
    #[test]
    fn a_crust_row_on_an_item_with_no_wearer_has_no_crust_target() {
        let e = EffectObjects::create(ITEM, true, model_object_id(ITEM, ModelOf::Item { wearer: None }));
        assert_eq!(e.crust_target, None);
        assert!(!e.is_of(WEARER));
    }

    use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
    use std::collections::BTreeMap;

    /// Fixture: a chest slot (inventory slot 4), no wield slot.
    const CHEST: i32 = 4;

    fn worn(slots: &[(i32, u32)]) -> BTreeMap<i32, u32> {
        slots.iter().copied().collect()
    }

    /// 0x00753E79-0x00753E82: an item no one wears gives no model, whatever the model would be.
    #[test]
    fn get_model_object_gives_none_for_an_item_with_no_wearer() {
        for model in [WearerModel::Wields, WearerModel::Other, WearerModel::None] {
            assert_eq!(get_model_object(ITEM, None, model), ItemModelObject::None);
        }
    }

    /// 0x00753F58-0x00753F63: a wearer whose slot +0x60 gives no model gives none, the item in a wield slot or not.
    #[test]
    fn get_model_object_gives_none_where_the_wearer_has_no_model() {
        for slot in [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, CHEST] {
            let equipped = worn(&[(slot, ITEM)]);
            assert_eq!(
                get_model_object(ITEM, Some(&equipped), WearerModel::None),
                ItemModelObject::None,
                "slot {slot}"
            );
        }
    }

    /// 0x00753EFF: an item in the main hand of a wielding model is the weapon model of appearance slot 3.
    #[test]
    fn get_model_object_gives_the_main_hand_weapon_model_slot_three() {
        let equipped = worn(&[(SLOT_MAIN, ITEM)]);
        assert_eq!(
            get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
            ItemModelObject::Weapon(3)
        );
    }

    /// 0x00753F45 from 0x00753F25: an item in the off hand is the weapon model of appearance slot 4.
    #[test]
    fn get_model_object_gives_the_off_hand_weapon_model_slot_four() {
        let equipped = worn(&[(SLOT_MAIN, OTHER), (SLOT_OFFHAND, ITEM)]);
        assert_eq!(
            get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
            ItemModelObject::Weapon(4)
        );
    }

    /// 0x00753F27-0x00753F45: the ranged ammunition is the weapon model of appearance slot 4 as well, with the off hand empty or
    /// holding another item.
    #[test]
    fn get_model_object_gives_the_ranged_ammunition_the_slot_four_weapon_model() {
        for equipped in [
            worn(&[(SLOT_MAIN, OTHER), (SLOT_RANGEDAMMO, ITEM)]),
            worn(&[(SLOT_MAIN, OTHER), (SLOT_OFFHAND, WEARER), (SLOT_RANGEDAMMO, ITEM)]),
        ] {
            assert_eq!(
                get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
                ItemModelObject::Weapon(4),
                "{equipped:?}"
            );
        }
    }

    /// 0x00753ED7-0x00753F43: slots 0, 1 and 2 are tried in order by id; empty slots and other items are passed over, and an
    /// item in none of them is not a weapon. The other items in the wield slots are each their own slot's.
    #[test]
    fn get_model_object_tries_the_wield_slots_in_order_by_id() {
        let equipped = worn(&[(SLOT_MAIN, OTHER), (SLOT_OFFHAND, WEARER), (CHEST, ITEM)]);
        assert_eq!(
            get_model_object(OTHER, Some(&equipped), WearerModel::Wields),
            ItemModelObject::Weapon(3)
        );
        assert_eq!(
            get_model_object(WEARER, Some(&equipped), WearerModel::Wields),
            ItemModelObject::Weapon(4)
        );
        assert_eq!(
            get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
            ItemModelObject::Wearer
        );
        assert_eq!(
            get_model_object(ITEM, Some(&BTreeMap::new()), WearerModel::Wields),
            ItemModelObject::Wearer
        );
    }

    /// 0x00753F8C: an item worn outside the wield slots is the wearer's own model, on a wielding model or not.
    #[test]
    fn get_model_object_gives_an_item_worn_elsewhere_the_wearers_model() {
        let equipped = worn(&[(CHEST, ITEM)]);
        for model in [WearerModel::Wields, WearerModel::Other] {
            assert_eq!(get_model_object(ITEM, Some(&equipped), model), ItemModelObject::Wearer);
        }
    }

    /// 0x00753F6D-0x00753F71: a wield slot's item on a model that wields nothing is the wearer's own model.
    #[test]
    fn get_model_object_gives_a_wield_slots_item_on_a_model_that_wields_nothing_the_wearers_model() {
        for slot in [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO] {
            let equipped = worn(&[(slot, ITEM)]);
            assert_eq!(
                get_model_object(ITEM, Some(&equipped), WearerModel::Other),
                ItemModelObject::Wearer,
                "slot {slot}"
            );
        }
    }

    /// 0x00753EFF and 0x00753F45 beside `CAppearance::SlotOfInventorySlot` (0x007480D0): the slot GetWeapon is asked for
    /// (0x00753F76) is the appearance slot the wield slot's weapon model was equipped into, so the off hand and the
    /// ammunition ask for the same one.
    #[test]
    fn get_model_object_asks_for_the_appearance_slot_the_wield_slot_is_drawn_in() {
        for slot in [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO] {
            let equipped = worn(&[(slot, ITEM)]);
            assert_eq!(
                get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
                ItemModelObject::Weapon(crate::animation::character::slot_of_inventory_slot(slot)),
                "slot {slot}"
            );
        }
    }

    /// Fixture: an area's object id.
    const AREA: u32 = 0x40;
    /// Fixture: the scene the area shows.
    const AREA_SCENE: u32 = 7;

    /// `CCArea::SEffectsHolder_CreateVisual` (0x0067C070) writes the area's own id into the request's +4 (0x0067C09E), which
    /// `CreateEffect` (0x0079E8A0) keeps as the owner: the area's removal ends the effect. The area is no object
    /// `GetObjectById` finds (CCArea slot 6, 0x004137B0), so no model answers for it.
    #[test]
    fn s_effects_holder_create_visual_0x0067c070_makes_the_area_the_owner() {
        for crust in [false, true] {
            let e = EffectObjects::create(AREA, crust, None);
            assert_eq!(e.owner, Some(AREA), "crust {crust}");
            assert!(e.is_of(AREA), "crust {crust}");
        }
    }

    /// 0x0067C070: an area's visual has no crust target, a crust row's or any other's, so only the area's own removal ends
    /// it, not another object's.
    #[test]
    fn s_effects_holder_create_visual_0x0067c070_gives_no_crust_target() {
        for crust in [false, true] {
            let e = EffectObjects::create(AREA, crust, None);
            assert_eq!(e.crust_target, None, "crust {crust}");
            assert!(!e.is_of(OTHER), "crust {crust}");
            assert!(!e.is_of(WEARER), "crust {crust}");
        }
    }

    /// 0x0067C070 into `AddEffectToScene` (0x0079D410): a crust row the area places has no target to be made over, whose
    /// scene is none, so the effect is added to no scene and draws nothing (0x0079D9F0 removes it).
    #[test]
    fn s_effects_holder_create_visual_0x0067c070_a_crust_row_draws_nothing() {
        let target_scene: Option<Option<u32>> = Some(None);
        assert_eq!(
            crate::rendering::scene_object::add_effect_to_scene(Some(AREA_SCENE), target_scene, None),
            None
        );
    }

    /// 0x0067C070 into `AddEffectToScene` (0x0079D410): any other row the area places keeps the scene shown, the area being
    /// no game object drawn by a model (0x0079D45A).
    #[test]
    fn s_effects_holder_create_visual_0x0067c070_other_rows_are_in_the_scene_shown() {
        assert_eq!(
            crate::rendering::scene_object::add_effect_to_scene(Some(AREA_SCENE), None, None),
            Some(AREA_SCENE)
        );
    }

    /// `CreateEffect` (0x0079E8A0) given no crust target stores the descriptor's object (+4) as the owner (0x0079E97D),
    /// whatever the row and whether or not the client finds the object.
    #[test]
    fn create_effect_0x0079e8a0_keeps_the_descriptors_object_as_owner() {
        for crust in [false, true] {
            for model in [None, Some(WEARER), Some(OTHER)] {
                let e = EffectObjects::create(ITEM, crust, model);
                assert_eq!(e.owner, Some(ITEM), "crust {crust}, model {model:?}");
            }
        }
    }

    /// 0x0079E94A: a row that is no crust never asks the owner's slot 0x10C, so it has no crust target even on an owner
    /// found with a model of its own.
    #[test]
    fn create_effect_0x0079e8a0_a_row_that_is_no_crust_has_no_target_on_an_owner_found() {
        let e = EffectObjects::create(WEARER, false, model_object_id(WEARER, ModelOf::Own));
        assert_eq!(e.crust_target, None);
        assert!(e.is_of(WEARER));
        assert!(!e.is_of(OTHER));
    }

    /// 0x0079E946: an owner `GetObjectById` does not find leaves a crust row with no crust target (EBX stays 0 to the test
    /// at 0x0079E983), so only the owner's removal ends it.
    #[test]
    fn create_effect_0x0079e8a0_an_owner_not_found_gives_a_crust_row_no_target() {
        let e = EffectObjects::create(WEARER, true, None);
        assert_eq!((e.owner, e.crust_target), (Some(WEARER), None));
        assert!(!e.is_of(OTHER));
    }

    /// 0x0079E990: the crust target is what the model answers (slot 0x3C), not the owner: a crust row whose owner's model
    /// answers another object's id is that object's as well as its owner's.
    #[test]
    fn create_effect_0x0079e8a0_the_crust_target_is_the_models_answer() {
        let e = EffectObjects::create(ITEM, true, Some(OTHER));
        assert_eq!(e.crust_target, Some(OTHER));
        assert!(e.is_of(ITEM) && e.is_of(OTHER));
        assert!(!e.is_of(WEARER));
    }

    /// An effect no game object placed is no object's: no removal matches it by id.
    #[test]
    fn an_effect_of_no_object_is_none_of_theirs() {
        assert!(!EffectObjects::default().is_of(WEARER));
    }

    /// 0x0079EC64: an effect whose owner (+0x450) is the object is ended by its removal.
    #[test]
    fn remove_effects_of_object_0x0079ec20_ends_the_owners_effect() {
        let e = EffectObjects::create(WEARER, false, None);
        assert_eq!(e.remove_effects_of_object(&[(WEARER, true)]), Some(EffectRemoval::Stop));
        assert_eq!(
            e.remove_effects_of_object(&[(WEARER, false)]),
            Some(EffectRemoval::Destroy)
        );
    }

    /// 0x0079EC6C: an effect whose crust target (+0x454) is the object is ended by its removal though another object owns it:
    /// a wielded weapon's crust effect ends with its wearer.
    #[test]
    fn remove_effects_of_object_0x0079ec20_ends_the_crust_targets_effect() {
        let e = EffectObjects::create(
            ITEM,
            true,
            model_object_id(ITEM, ModelOf::Item { wearer: Some(WEARER) }),
        );
        assert_eq!(e.remove_effects_of_object(&[(WEARER, true)]), Some(EffectRemoval::Stop));
        assert_eq!(
            e.remove_effects_of_object(&[(WEARER, false)]),
            Some(EffectRemoval::Destroy)
        );
    }

    /// 0x0079EC72: an effect neither owned by nor crusted over the object is passed over, gracefully or not.
    #[test]
    fn remove_effects_of_object_0x0079ec20_leaves_another_objects_effect() {
        let e = EffectObjects::create(ITEM, true, Some(OTHER));
        assert_eq!(e.remove_effects_of_object(&[(WEARER, true), (WEARER, false)]), None);
        assert_eq!(
            EffectObjects::default().remove_effects_of_object(&[(WEARER, false)]),
            None
        );
        assert_eq!(e.remove_effects_of_object(&[]), None);
    }

    /// 0x0079EC74-0x0079EC85: `stopGracefully` true stops the effect through `Remove(handle, 0)`, its cessation played.
    #[test]
    fn remove_effects_of_object_0x0079ec20_gracefully_stops_the_effect() {
        let e = EffectObjects::create(WEARER, false, None);
        assert_eq!(e.remove_effects_of_object(&[(WEARER, true)]), Some(EffectRemoval::Stop));
        assert_eq!(EffectRemoval::of([true]), Some(EffectRemoval::Stop));
    }

    /// 0x0079EC8F: `stopGracefully` false destroys the effect at once (`DestroyEffect` 0x0079DF10), no cessation.
    #[test]
    fn remove_effects_of_object_0x0079ec20_not_gracefully_destroys_the_effect() {
        let e = EffectObjects::create(WEARER, false, None);
        assert_eq!(
            e.remove_effects_of_object(&[(WEARER, false)]),
            Some(EffectRemoval::Destroy)
        );
        assert_eq!(EffectRemoval::of([false]), Some(EffectRemoval::Destroy));
    }

    /// 0x0079EC40-0x0079EC96: the walk takes every effect of the object, not the first alone: the item's own effect and the
    /// wearer's crust effect over it both end with the wearer, and an unrelated one stays.
    #[test]
    fn remove_effects_of_object_0x0079ec20_ends_every_effect_of_the_object() {
        let effects = [
            EffectObjects::create(WEARER, false, None),
            EffectObjects::create(ITEM, true, Some(WEARER)),
            EffectObjects::create(OTHER, false, None),
        ];
        let ended: Vec<_> = effects
            .iter()
            .map(|e| e.remove_effects_of_object(&[(WEARER, true)]))
            .collect();
        assert_eq!(ended, [Some(EffectRemoval::Stop), Some(EffectRemoval::Stop), None]);
    }

    /// The calls together: an effect asked to end both gracefully and at once ends at once, in either order (destroyed
    /// first, the graceful call finds nothing; stopped first, `DestroyEffect` still takes it), so the cessation never plays.
    #[test]
    fn remove_effects_of_object_0x0079ec20_a_destroy_wins_over_a_stop() {
        let e = EffectObjects::create(ITEM, true, Some(WEARER));
        assert_eq!(
            e.remove_effects_of_object(&[(WEARER, true), (ITEM, false)]),
            Some(EffectRemoval::Destroy)
        );
        assert_eq!(
            e.remove_effects_of_object(&[(ITEM, false), (WEARER, true)]),
            Some(EffectRemoval::Destroy)
        );
        assert_eq!(
            e.remove_effects_of_object(&[(OTHER, false), (WEARER, true)]),
            Some(EffectRemoval::Stop)
        );
    }

    /// 0x007EA5D5-0x007EA678: the row's Tint is 0xAARRGGBB made (R, G, B, A) / 255; 0 is none (JZ at 0x007EA5CF).
    #[test]
    fn load_from_row_0x007ea550_the_rows_tint_is_argb_over_255() {
        assert_eq!(tint_of("0x80FF0033"), Some([1.0, 0.0, 0.2, 128.0 / 255.0]));
        assert_eq!(
            tint_of("0xFF000000"),
            Some([0.0, 0.0, 0.0, 1.0]),
            "alpha alone is a tint"
        );
    }

    /// 0x007EA5CF: a Tint read as 0 is none: a zero in any base, the empty text, and a text with no digits.
    #[test]
    fn load_from_row_0x007ea550_a_tint_of_zero_is_none() {
        for text in ["0", "0x0", "00", "", "  ", "none"] {
            assert_eq!(tint_of(text), None, "{text:?}");
        }
    }

    /// 0x007EA5C8: the Tint text is read by `String::WideToLong` (0x004C0990, `wcstoul` of base 0): blanks skipped, decimal,
    /// `0x` hex or `0` octal, as far as the digits go; a minus sign wraps and a value past 32 bits is the greatest.
    #[test]
    fn load_from_row_0x007ea550_the_rows_tint_is_read_as_wide_to_long() {
        let blue = Some([0.0, 0.0, 1.0, 0.0]);
        assert_eq!(tint_of("255"), blue, "decimal");
        assert_eq!(tint_of("0xff"), blue, "hex");
        assert_eq!(tint_of("0XFF"), blue, "hex, capital prefix");
        assert_eq!(tint_of("0377"), blue, "octal");
        assert_eq!(tint_of(" \t255"), blue, "blanks before");
        assert_eq!(tint_of("255 rest"), blue, "as far as the digits go");
        assert_eq!(tint_of("-1"), Some([1.0; 4]), "a minus sign wraps");
        assert_eq!(tint_of("4294967296"), Some([1.0; 4]), "past 32 bits");
    }

    /// 0x007EA5B4, 0x007EAA6E, 0x007EAA84: the params' tint wins over the row's; without it the row's; with neither none.
    #[test]
    fn load_from_row_0x007ea550_the_params_tint_before_the_rows() {
        let params = [0.5, 0.25, 1.0, 1.0];
        assert_eq!(load_from_row_tint(Some(params), "0xFFFF0000"), Some(params));
        assert_eq!(load_from_row_tint(Some(params), "0"), Some(params));
        assert_eq!(load_from_row_tint(None, "0xFFFF0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(load_from_row_tint(None, "0"), None);
        assert_eq!(load_from_row_tint(None, ""), None);
    }

    /// 0x007EA853-0x007EA880: a crust row with no crust target fails; one with a target, or a row that is no crust, does not.
    #[test]
    fn load_from_row_0x007ea550_a_crust_row_without_a_target_fails() {
        assert!(load_from_row_lacks_crust_target(true, None));
        assert!(!load_from_row_lacks_crust_target(true, Some(WEARER)));
        assert!(!load_from_row_lacks_crust_target(false, None));
        assert!(!load_from_row_lacks_crust_target(false, Some(WEARER)));
    }

    /// 0x007EA9CA-0x007EA9ED: a PauseAnimate row sets flag 0x2000 on its model, the other bits kept; any other row sets none.
    #[test]
    fn load_from_row_0x007ea550_pause_animate_sets_the_real_clock_flag() {
        use crate::rendering::scene_object::PAUSE_ANIMATE;
        assert_eq!(load_from_row_object_flags(true, 0), PAUSE_ANIMATE);
        assert_eq!(load_from_row_object_flags(true, 0x1), 0x1 | PAUSE_ANIMATE);
        assert_eq!(load_from_row_object_flags(false, 0x1), 0x1);
        assert_eq!(load_from_row_object_flags(false, PAUSE_ANIMATE), PAUSE_ANIMATE);
    }

    #[test]
    fn the_rows_tint() {
        // Heal (90091) 4283203583 = 0xFF4C7FFF, light blue; War Cry 0xFFCC0000; none.
        let heal = tint_of("4283203583").unwrap();
        assert_eq!(heal.map(|c| (c * 255.0).round()), [76.0, 127.0, 255.0, 255.0]);
        assert_eq!(tint_of("0xFFCC0000").unwrap(), [0.8, 0.0, 0.0, 1.0]);
        assert_eq!(tint_of("0"), None);
        assert_eq!(tint_of(""), None);
    }

    /// The tree's weighted mean: a lone clip is itself whatever its weight; the fade moves between two.
    #[test]
    fn channels_blend_by_weight() {
        let v = blend_value(tag::BIRTH_RATE, [10.0, 0.0, 0.0, 0.0], [0.0; 4], 0.75, 0.25);
        assert!((v[0] - 7.5).abs() < 1e-5);
    }

    /// A rotation's channel is blended as a rotation (`Quaternion::Slerp` 0x004CBC10): halfway from no turn to a quarter
    /// turn about z is an eighth turn about z, a unit quaternion, where the plain mean of the four numbers is not one.
    #[test]
    fn a_rotations_channel_is_slerped() {
        /// How near the exe's slerp, made of its own sine and arc tangent (0x004CB3E0, 0x004CB930), is held to the turn.
        const NEAR: f32 = 1e-2;
        let none = [0.0, 0.0, 0.0, 1.0];
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        let channel = Channel {
            item: 0,
            parameter: tag::ROTATION,
            keys: vec![(0.0, none), (1.0, quarter)],
        };
        let half = channel.sample(0.5);
        let eighth = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array();
        for i in 0..4 {
            assert!((half[i] - eighth[i]).abs() < NEAR, "{half:?} against {eighth:?}");
        }
        let blended = blend_value(tag::GOB_ROTATION, none, quarter, 1.0, 1.0);
        for i in 0..4 {
            assert!((blended[i] - eighth[i]).abs() < NEAR, "{blended:?}");
        }
    }

    /// A channel is flat before its first key and after its last, and linear between two.
    #[test]
    fn a_channel_is_linear_between_its_keys_and_flat_past_them() {
        let channel = Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(1.0, [2.0, 0.0, 0.0, 0.0]), (3.0, [6.0, 0.0, 0.0, 0.0])],
        };
        assert_eq!(channel.sample(0.0)[0], 2.0);
        assert_eq!(channel.sample(2.0)[0], 4.0);
        assert_eq!(channel.sample(9.0)[0], 6.0);
    }

    /// `AdvancePhase` (0x007EAC30): the phases a tree lacks are passed over; a stopping effect goes to its cessation or is
    /// done; a tree with no phase at all keeps a clipless duration until it stops.
    #[test]
    fn the_next_phase_is_the_first_the_tree_has() {
        let impact_and_cessation = [false, true, false, true];
        assert_eq!(next_phase(impact_and_cessation, CAST, false), IMPACT);
        assert_eq!(next_phase(impact_and_cessation, DURATION, false), CESSATION);
        assert_eq!(next_phase(impact_and_cessation, CAST, true), CESSATION);
        assert_eq!(next_phase([true, true, true, false], IMPACT, true), DONE);
        assert_eq!(next_phase([false; 4], CAST, false), DURATION);
        assert_eq!(next_phase([false; 4], CAST, true), DONE);
    }

    /// `AdvancePhase` (0x007EAC30) from outside the update: a held effect starts at its first phase, the cast among them;
    /// a started one goes on; only the duration's clip, left for the cessation, fades out (0x007EACFD).
    #[test]
    fn advancing_starts_a_held_effect_and_fades_only_the_durations_clip() {
        let all = [true; 4];
        assert_eq!(
            advance_phase(all, DURATION, true),
            (CAST, false),
            "held: its phase plays no part"
        );
        assert_eq!(advance_phase(all, CAST, false), (IMPACT, false));
        assert_eq!(advance_phase(all, DURATION, false), (CESSATION, true));
        assert_eq!(advance_phase([true, true, true, false], DURATION, false), (DONE, false));
        assert_eq!(advance_phase(all, IMPACT, false), (DURATION, false));
    }

    /// `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70): an instant effect with a duration clip lasts its
    /// impact and duration clips; an impact-only instant one is left; a temporary one ends its cessation's length early.
    #[test]
    fn a_visuals_clips_fit_the_effects_duration() {
        let with_duration = [0.0, 1.0, 2.0, 0.5];
        let impact_alone = [0.0, 1.0, 0.0, 0.0];
        assert!(!impact_only(with_duration) && impact_only(impact_alone));
        assert_eq!(
            fitted_duration(with_duration, INSTANT, 0.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 3.0))
        );
        assert_eq!(fitted_duration(impact_alone, INSTANT, 0.0), None);
        assert_eq!(
            fitted_duration(with_duration, crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 9.5))
        );
        assert_eq!(
            fitted_duration(impact_alone, crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 1.0)),
            "an impact-only one no later than its clips"
        );
        const PERMANENT: i32 = 3;
        assert_eq!(fitted_duration(with_duration, PERMANENT, 0.0), None);
        assert_eq!(
            fitted_duration(impact_alone, PERMANENT, 0.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 1.0))
        );
    }

    /// A lasting duration type that is neither instant nor temporary (permanent, 3).
    const PERMANENT: i32 = 3;

    /// FitDurationToVisual (0x0079FA70): an instant effect whose visual is impact-only (`GetStopMode` 1) is left as it is
    /// (`JNZ 0x0079fc05` at 0x0079FACD), whatever its duration.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_leaves_an_impact_only_instant_effect() {
        assert_eq!(fitted_duration([0.0, 1.0, 0.0, 0.5], INSTANT, 4.0), None);
        assert_eq!(fitted_duration([2.0, 1.5, 0.0, 0.0], INSTANT, 0.0), None);
    }

    /// FitDurationToVisual (0x0079FA70): an instant effect with a duration clip is made temporary (+0x28 = 2 at 0x0079FBCB),
    /// lasting its impact's and duration's clips (+0x2C at 0x0079FBD2); the cast's and the cessation's are not counted, nor
    /// the duration it had.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_makes_an_instant_effect_last_its_impact_and_duration_clips() {
        assert_eq!(
            fitted_duration([4.0, 1.0, 2.0, 8.0], INSTANT, 16.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 3.0))
        );
        assert_eq!(
            fitted_duration([0.0, 0.0, 2.5, 0.0], INSTANT, 0.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 2.5)),
            "a duration clip without an impact"
        );
    }

    /// FitDurationToVisual (0x0079FA70): a permanent effect whose visual has a duration clip is left as it is (`JZ 0x0079fc05`
    /// at 0x0079FADC).
    #[test]
    fn fit_duration_to_visual_0x0079fa70_leaves_a_lasting_effect_with_a_duration_clip() {
        assert_eq!(fitted_duration([0.0, 1.0, 2.0, 0.5], PERMANENT, 0.0), None);
        assert_eq!(fitted_duration([0.0, 0.0, 2.0, 0.0], PERMANENT, 7.0), None);
    }

    /// FitDurationToVisual (0x0079FA70): a permanent effect whose visual is impact-only is made temporary, lasting its impact
    /// and duration clips (0x0079FBC0..0x0079FBD2), the cessation not taken off.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_makes_an_impact_only_lasting_effect_temporary() {
        assert_eq!(
            fitted_duration([0.0, 1.5, 0.0, 0.5], PERMANENT, 0.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 1.5))
        );
    }

    /// FitDurationToVisual (0x0079FA70): a temporary effect whose visual has a duration clip keeps its type, its duration
    /// less the cessation's clip (0x0079FBA0), never below 0 (`SETS; SUB 1; AND` at 0x0079FBA7..0x0079FBB1); its clips do
    /// not cap it.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_ends_a_temporary_effect_its_cessation_early() {
        let seconds = [0.0, 1.0, 2.0, 0.5];
        assert_eq!(
            fitted_duration(seconds, crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 9.5)),
            "not capped at the clips' 3 s"
        );
        assert_eq!(
            fitted_duration(seconds, crate::game::effects::DURATION_TEMPORARY, 0.25),
            Some((crate::game::effects::DURATION_TEMPORARY, 0.0))
        );
        assert_eq!(
            fitted_duration(seconds, crate::game::effects::DURATION_TEMPORARY, 0.5),
            Some((crate::game::effects::DURATION_TEMPORARY, 0.0))
        );
    }

    /// FitDurationToVisual (0x0079FA70): a temporary effect whose visual is impact-only keeps its type, its duration capped
    /// at its impact and duration clips (`CMP EBX,EDI; JL` at 0x0079FB68) and then less the cessation's clip, never below 0
    /// (`JNS` at 0x0079FB70, else 0 at 0x0079FB7B).
    #[test]
    fn fit_duration_to_visual_0x0079fa70_caps_an_impact_only_temporary_effect_at_its_clips() {
        let seconds = [0.0, 1.0, 0.0, 0.25];
        assert_eq!(
            fitted_duration(seconds, crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 0.75))
        );
        assert_eq!(
            fitted_duration(seconds, crate::game::effects::DURATION_TEMPORARY, 0.5),
            Some((crate::game::effects::DURATION_TEMPORARY, 0.25)),
            "shorter than its clips: its own duration"
        );
        assert_eq!(
            fitted_duration([0.0, 1.0, 0.0, 2.0], crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 0.0))
        );
    }

    /// FitDurationToVisual (0x0079FA70): a clip of negative length counts as 0 (`TEST EAX,EAX; JGE` at 0x0079FAFE, 0x0079FB20,
    /// 0x0079FB4B), in the sum and in what is taken off.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_counts_a_negative_clip_as_none() {
        assert_eq!(
            fitted_duration([0.0, -1.0, 2.0, 0.0], INSTANT, 0.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 2.0))
        );
        assert_eq!(
            fitted_duration([0.0, 1.0, 2.0, -0.5], crate::game::effects::DURATION_TEMPORARY, 10.0),
            Some((crate::game::effects::DURATION_TEMPORARY, 10.0))
        );
    }

    /// FitDurationToVisual (0x0079FA70) changes nothing when the flag AgeEffect passes is true (`JNZ 0x0079fbdc` at
    /// 0x0079FAE7): that flag is `IsHeldOrNonVisualEffect` (0x0079F380), true for an effect of another type and for a held
    /// visual effect, so the fit is made only for a visual effect not held.
    #[test]
    fn fit_duration_to_visual_0x0079fa70_is_made_only_for_a_visual_effect_not_held() {
        let visual = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT,
            ..crate::game::effects::EffectData::default()
        };
        assert!(!visual.keeps_its_duration());
        let mut held = visual.clone();
        held.marks = vec![0; crate::game::effects::HELD + 1];
        held.marks[crate::game::effects::HELD] = 1;
        assert!(held.keeps_its_duration());
        let other = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT + 1,
            ..crate::game::effects::EffectData::default()
        };
        assert!(other.keeps_its_duration());
    }

    /// How near two blended floats must be: the exe's mean is x87 arithmetic, the port's f32.
    const MEAN_NEAR: f32 = 1e-5;

    /// AccumulateWeightedFloat (0x00810E30): the accumulated value at its total weight and the new one at its weight give
    /// (accum W + v w) / (W + w).
    #[test]
    fn accumulate_weighted_float_0x00810e30_gives_the_weighted_mean() {
        let v = blend_value(tag::BIRTH_RATE, [2.0, 0.0, 0.0, 0.0], [8.0, 0.0, 0.0, 0.0], 1.0, 2.0);
        assert!((v[0] - (2.0 * 1.0 + 8.0 * 2.0) / 3.0).abs() < MEAN_NEAR, "{v:?}");
        let v = blend_value(tag::BIRTH_RATE, [-4.0, 0.0, 0.0, 0.0], [6.0, 0.0, 0.0, 0.0], 3.0, 2.0);
        assert!((v[0] - 0.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// AccumulateWeightedFloat (0x00810E30): equal weights blend to the midpoint; a weight three times the total so far
    /// lands three quarters of the way.
    #[test]
    fn accumulate_weighted_float_0x00810e30_moves_by_the_weights_share() {
        let half = blend_value(tag::BIRTH_RATE, [2.0, 0.0, 0.0, 0.0], [6.0, 0.0, 0.0, 0.0], 0.5, 0.5);
        assert!((half[0] - 4.0).abs() < MEAN_NEAR, "{half:?}");
        let most = blend_value(tag::BIRTH_RATE, [0.0, 0.0, 0.0, 0.0], [8.0, 0.0, 0.0, 0.0], 1.0, 3.0);
        assert!((most[0] - 6.0).abs() < MEAN_NEAR, "{most:?}");
    }

    /// AccumulateWeightedFloat (0x00810E30) grows the total by the weight (0x00810E52): blended in turn, the running total
    /// added each time, values give the weighted mean of them all, in any order.
    #[test]
    fn accumulate_weighted_float_0x00810e30_in_turn_gives_the_mean_of_them_all() {
        let blend_all = |values: &[(f32, f32)]| {
            let (mut acc, mut total) = ([0.0; 4], 0.0);
            for &(v, w) in values {
                acc = blend_value(tag::BIRTH_RATE, acc, [v, 0.0, 0.0, 0.0], total, w);
                total += w;
            }
            acc[0]
        };
        let values = [(1.0, 1.0), (4.0, 2.0), (10.0, 0.5)];
        let mean = (1.0 * 1.0 + 4.0 * 2.0 + 10.0 * 0.5) / 3.5;
        assert!((blend_all(&values) - mean).abs() < MEAN_NEAR);
        let reversed = [values[2], values[1], values[0]];
        assert!((blend_all(&reversed) - mean).abs() < MEAN_NEAR);
    }

    /// AccumulateWeightedFloat (0x00810E30) blends one float: each lane of a channel is its own call, so the lanes do not
    /// mix.
    #[test]
    fn accumulate_weighted_float_0x00810e30_blends_each_lane_alone() {
        let v = blend_value(tag::BIRTH_RATE, [0.0, 10.0, -2.0, 1.0], [4.0, 10.0, 2.0, 0.0], 1.0, 1.0);
        let want = [2.0, 10.0, 0.0, 0.5];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// AccumulateWeightedFloat (0x00810E30) with no weight yet (W = 0): accum 0 + v w over w, the new value whatever the
    /// accumulated one held.
    #[test]
    fn accumulate_weighted_float_0x00810e30_with_no_weight_yet_gives_the_value() {
        let v = blend_value(
            tag::BIRTH_RATE,
            [100.0, -7.0, 3.0, 0.0],
            [5.0, 1.0, 2.0, 3.0],
            0.0,
            0.25,
        );
        let want = [5.0, 1.0, 2.0, 3.0];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// No entries for either list: `update_float_controller` lane by lane over nothing.
    fn none() -> std::iter::Empty<(f32, f32)> {
        std::iter::empty()
    }

    /// A float channel's value in its first lane, the other lanes 0.
    fn lane(v: f32) -> Option<[f32; 4]> {
        Some([v, 0.0, 0.0, 0.0])
    }

    /// `UpdateFloatController` (0x00544F30) with no override and no additive entry is the normal tree's blend (0x00544410).
    #[test]
    fn update_float_controller_0x00544f30_without_overrides_is_the_normal_blend() {
        assert_eq!(update_float_controller(3.5, none(), none()), 3.5);
        let active = [(lane(2.0), 1.0, Sampling::Normal), (lane(6.0), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [9.0; 4], &active);
        assert!((v[0] - 4.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// The override entries above 0 make their weighted mean (0x005442B0 through 0x00810E30); one at 0 or below, or NaN,
    /// is skipped (0x00544303-0x0054430E).
    #[test]
    fn update_float_controller_0x00544f30_means_the_override_entries_above_0() {
        let v = update_float_controller(0.0, [(2.0, 1.0), (8.0, 2.0)], none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
        let skipped = [(2.0, 1.0), (100.0, 0.0), (-50.0, -1.0), (7.0, f32::NAN), (8.0, 2.0)];
        let v = update_float_controller(0.0, skipped, none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
    }

    /// At an override total of 1 or more the override mean is the value, the normal blend left out (0x00544F99).
    #[test]
    fn update_float_controller_0x00544f30_at_override_weight_1_or_more_is_the_override_alone() {
        assert_eq!(update_float_controller(10.0, [(4.0, 1.0)], none()), 4.0);
        let v = update_float_controller(10.0, [(2.0, 0.75), (6.0, 0.75)], none());
        assert!((v - 4.0).abs() < MEAN_NEAR, "{v}");
    }

    /// Below 1 the normal blend and the override mean are meant at 1 - Wo and Wo (0x00544FC4-0x00544FE3).
    #[test]
    fn update_float_controller_0x00544f30_below_1_blends_the_override_by_its_weight() {
        let v = update_float_controller(10.0, [(2.0, 0.25)], none());
        assert!((v - 8.0).abs() < MEAN_NEAR, "{v}");
        let v = update_float_controller(10.0, [(0.0, 0.25), (4.0, 0.25)], none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
    }

    /// Each additive entry above 0 adds its value times its weight (0x00544370, 0x00810E70), after the override, on
    /// whichever value that gave; one at 0 or below adds nothing.
    #[test]
    fn update_float_controller_0x00544f30_adds_the_additive_entries_after() {
        let v = update_float_controller(10.0, none(), [(4.0, 0.5), (1.0, 2.0), (100.0, 0.0), (100.0, -1.0)]);
        assert!((v - 14.0).abs() < MEAN_NEAR, "{v}");
        let v = update_float_controller(10.0, [(4.0, 1.0)], [(2.0, 0.5)]);
        assert!((v - 5.0).abs() < MEAN_NEAR, "on the override's value: {v}");
        let v = update_float_controller(10.0, [(2.0, 0.25)], [(2.0, 0.5)]);
        assert!((v - 9.0).abs() < MEAN_NEAR, "on the blend's value: {v}");
    }

    /// An override or additive clip that does not key the channel adds nothing (0x0054431A, 0x005443C3), where a normal
    /// clip that does not key it counts as the channel's rest (0x00544410).
    #[test]
    fn a_channel_unkeyed_by_an_override_or_additive_clip_is_the_normal_blend() {
        let rest = [10.0, 0.0, 0.0, 0.0];
        let active = [
            (lane(2.0), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Override),
            (None, 1.0, Sampling::Additive),
        ];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &active)[0], 2.0);
        let unkeyed_normal = [(lane(2.0), 1.0, Sampling::Normal), (None, 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, rest, &unkeyed_normal);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "the rest counted: {v:?}");
    }

    /// Through `channel_value`: the override clip is not in the normal tree's mean but over it, and the additive clip is
    /// added after; each lane alone (0x00810E30 is one float), the lanes not mixing.
    #[test]
    fn a_channels_lanes_each_take_the_float_controllers_rule() {
        let active = [
            (Some([10.0, 20.0, 0.0, 0.0]), 1.0, Sampling::Normal),
            (Some([2.0, 4.0, 0.0, 0.0]), 0.25, Sampling::Override),
            (Some([2.0, -4.0, 1.0, 0.0]), 0.5, Sampling::Additive),
        ];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        let want = [9.0, 14.0, 0.5, 0.0];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// BlendTreeFloat (0x00544410) with no node: the output is the channel's rest, stored before the loop
    /// (0x0054441A-0x00544422, the loop skipped at 0x0054442C).
    #[test]
    fn blend_tree_float_0x00544410_with_no_clip_is_the_rest() {
        let rest = [7.0, 1.0, 2.0, 3.0];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &[]), rest);
    }

    /// 0x0054445B-0x00544470: a leaf whose track has no keys takes the rest (*this), so a lone normal clip that does not
    /// key the channel leaves it at its rest.
    #[test]
    fn blend_tree_float_0x00544410_an_unkeyed_leaf_is_the_rest() {
        let rest = [7.0, 0.0, 0.0, 0.0];
        let active = [(None, 1.0, Sampling::Normal)];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &active)[0], 7.0);
    }

    /// 0x00544469: a keyed leaf is its track sampled at the clip's time (SampleFloatTrack 0x00811330, linear between the
    /// two keys about the time), and a lone clip's leaf is the channel's value.
    #[test]
    fn blend_tree_float_0x00544410_a_keyed_leaf_is_its_sample() {
        let channel = Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(0.0, [0.0; 4]), (1.0, [4.0, 0.0, 0.0, 0.0])],
        };
        let sampled = channel.sample(0.5);
        assert!((sampled[0] - 2.0).abs() < MEAN_NEAR, "{sampled:?}");
        let active = [(Some(sampled), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [9.0; 4], &active);
        assert!((v[0] - 2.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// 0x0054447D-0x005444C2: the root starts from its first child's value and weight and folds in each further child by
    /// AccumulateWeightedFloat (0x00810E30), (acc W + v w) / (W + w): the weighted mean, whichever order the clips come.
    #[test]
    fn blend_tree_float_0x00544410_the_root_is_the_weighted_mean_of_its_clips() {
        let a = (lane(2.0), 1.0, Sampling::Normal);
        let b = (lane(10.0), 3.0, Sampling::Normal);
        for active in [[a, b], [b, a]] {
            let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
            assert!((v[0] - 8.0).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// 0x00544491 with 0x00810E30: a first child of weight 0 starts the total at 0, so the next child's value replaces it
    /// outright.
    #[test]
    fn blend_tree_float_0x00544410_a_first_clip_of_no_weight_drops_out() {
        let active = [(lane(2.0), 0.0, Sampling::Normal), (lane(10.0), 0.5, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        assert!((v[0] - 10.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// 0x005444EC-0x005444FA: the output is the last node, the root over every clip, so the channel is the mean of three
    /// clips (a keyed, an unkeyed one at the rest), not the first leaf alone.
    #[test]
    fn blend_tree_float_0x00544410_the_output_is_the_root_over_every_clip() {
        let active = [
            (lane(3.0), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Normal),
            (lane(9.0), 1.0, Sampling::Normal),
        ];
        let v = channel_value(tag::BIRTH_RATE, [6.0, 0.0, 0.0, 0.0], &active);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "{v:?}");
        let active = [(lane(3.0), 1.0, Sampling::Normal), (lane(9.0), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// How near the exe's slerp, made of its own sine and arc tangent (0x004CB3E0, 0x004CB930), is held to the turn.
    const TURN_NEAR: f32 = 1e-2;

    /// A turn of `angle` radians about z: turns about one axis slerp as their angles mix.
    fn turn(angle: f32) -> Quat {
        Quat::from_rotation_z(angle)
    }

    /// No entries for either list of the rotation controller.
    fn no_turns() -> std::iter::Empty<(Quat, f32)> {
        std::iter::empty()
    }

    /// Whether two rotations are the same turn, a quaternion and its negation being one.
    fn same_turn(a: Quat, b: Quat) -> bool {
        let (a, b) = (a.to_array(), b.to_array());
        let near = |sign: f32| (0..4).all(|i| (a[i] - sign * b[i]).abs() < TURN_NEAR);
        near(1.0) || near(-1.0)
    }

    /// `UpdateRotationController` (0x00545020) with no override and no additive entry is the normal tree's blend
    /// (0x00544700 at 0x005450CB, the override total not above 0 at 0x005450DF), as it is.
    #[test]
    fn update_rotation_controller_0x00545020_without_overrides_is_the_normal_blend() {
        assert_eq!(update_rotation_controller(turn(0.6), no_turns(), no_turns()), turn(0.6));
        let active = [(Some(turn(0.6).to_array()), 0.5, Sampling::Normal)];
        let v = channel_value(tag::ROTATION, turn(2.0).to_array(), &active);
        assert_eq!(v, turn(0.6).to_array());
    }

    /// The normal tree's blend (`BlendTreeRotation` 0x00544700) is the normal clips' running weighted mean; with no normal
    /// clip, or one that does not key the channel, it is the channel's rest (0x00544700 copies `this` into its output
    /// first, and a leaf with no track takes it, 0x005447AF).
    #[test]
    fn the_normal_trees_rotation_is_the_normal_clips_mean_or_the_rest() {
        let rest = turn(0.3).to_array();
        assert_eq!(channel_value(tag::ROTATION, rest, &[]), rest);
        assert_eq!(
            channel_value(tag::ROTATION, rest, &[(None, 1.0, Sampling::Normal)]),
            rest
        );
        let active = [
            (Some(turn(0.2).to_array()), 1.0, Sampling::Normal),
            (Some(turn(1.0).to_array()), 3.0, Sampling::Normal),
        ];
        let v = Quat::from_array(channel_value(tag::GOB_ROTATION, rest, &active));
        assert!(same_turn(v, turn(0.8)), "{v:?}");
    }

    /// The override entries above 0 make a running weighted mean from no turn (`BlendRotations` 0x00544510 through
    /// 0x00811130: slerp(acc, q, w / (W + w))), the first entry replacing the no turn outright; one at 0 or below is skipped.
    #[test]
    fn update_rotation_controller_0x00545020_means_the_override_entries_above_0() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.4), 1.0), (turn(1.0), 2.0)], no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
        let skipped = [(turn(0.4), 1.0), (turn(2.5), 0.0), (turn(-2.0), -1.0), (turn(1.0), 2.0)];
        let v = update_rotation_controller(turn(2.0), skipped, no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
    }

    /// At an override total of 1 or more the override mean is the rotation, the normal blend left out (0x005450AB to
    /// 0x005450B6, the jump to 0x00545107).
    #[test]
    fn update_rotation_controller_0x00545020_at_override_weight_1_or_more_is_the_override_alone() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.4), 1.0)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
        let v = update_rotation_controller(turn(2.0), [(turn(0.2), 0.75), (turn(0.6), 0.75)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
    }

    /// Below 1 the normal blend and the override mean are meant at 1 - Wo and Wo (0x005450E1 to 0x00545100, 0x00811130
    /// with a total of 1 - Wo): slerp(Qn, Qo, Wo).
    #[test]
    fn update_rotation_controller_0x00545020_below_1_slerps_the_override_by_its_weight() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.2), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.0), 0.25), (turn(0.4), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.6)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) grows the total by the new weight (0x00811139 to 0x00811157): two override
    /// entries of one turn at 0.5 and 0.25 make a total of 0.75, by which the override replaces the normal blend; two at
    /// 0.5 reach 1, the override alone.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_grows_the_total_by_the_weight() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.4), 0.5), (turn(0.4), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.55)), "{v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.4), 0.5), (turn(0.4), 0.5)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) slerps the accumulated rotation to the new one by the new weight's share of
    /// the grown total, w / (W + w) (0x0081116B to 0x008111B7, `Quaternion::Slerp` 0x004CBC10): a weight of 3 after 1 goes
    /// three quarters of the way; 0.5 after 0.25 two thirds, then that mean at 0.75 against the normal blend.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_moves_by_the_weights_share_of_the_total() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.0), 1.0), (turn(1.2), 3.0)], no_turns());
        assert!(same_turn(v, turn(0.9)), "{v:?}");
        let v = update_rotation_controller(turn(2.0), [(turn(0.0), 0.25), (turn(0.8), 0.5)], no_turns());
        let mean = 0.8 * 2.0 / 3.0;
        assert!(same_turn(v, turn(2.0 + (mean - 2.0) * 0.75)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) at a total of 0 takes the first rotation whole (w / w = 1), not a share of
    /// it from the no turn it starts at.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_from_no_weight_takes_the_rotation_whole() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.7), 0.3)], no_turns());
        assert!(same_turn(v, turn(1.0 + (0.7 - 1.0) * 0.3)), "{v:?}");
        assert!(!same_turn(v, turn(1.0 + (0.21 - 1.0) * 0.3)), "{v:?}");
    }

    /// A weight of 0 on a total above 0 is a share of 0 (0x008111A5): the accumulated rotation stays as it was. The
    /// rotation controller drops such an entry before the step, so this is the tree's step of a rotation channel.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_at_weight_0_changes_nothing() {
        let v = blend_value(tag::ROTATION, turn(0.4).to_array(), turn(2.5).to_array(), 1.0, 0.0);
        assert!(same_turn(Quat::from_array(v), turn(0.4)), "{v:?}");
        let v = blend_value(tag::ROTATION, turn(0.2).to_array(), turn(1.5).to_array(), 0.25, 0.0);
        assert!(same_turn(Quat::from_array(v), turn(0.2)), "{v:?}");
    }

    /// Each additive entry above 0 turns the rotation on its left by its key from no turn by its weight, after the
    /// override step, on whichever rotation that gave (`ApplyAdditiveRotation` 0x00544620, `ComposeAdditiveRotation`
    /// 0x008111E0: slerp(I, q, w) * Q); one at 0 or below adds nothing.
    #[test]
    fn update_rotation_controller_0x00545020_turns_the_additive_entries_on_the_left_after() {
        let pose = Quat::from_rotation_y(0.6);
        let key = Quat::from_rotation_x(0.8);
        let v = update_rotation_controller(pose, no_turns(), [(key, 1.0)]);
        assert!(same_turn(v, key * pose), "{v:?}");
        assert!(!same_turn(v, pose * key), "the order matters for these two");
        let v = update_rotation_controller(pose, no_turns(), [(key, 0.5), (key, 0.0), (key, -1.0)]);
        assert!(same_turn(v, Quat::from_rotation_x(0.4) * pose), "{v:?}");
        let second = Quat::from_rotation_z(0.5);
        let v = update_rotation_controller(pose, no_turns(), [(key, 1.0), (second, 1.0)]);
        assert!(same_turn(v, second * key * pose), "in their order: {v:?}");
        let v = update_rotation_controller(pose, [(turn(0.4), 1.0)], [(key, 1.0)]);
        assert!(same_turn(v, key * turn(0.4)), "on the override's rotation: {v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.2), 0.25)], [(key, 1.0)]);
        assert!(same_turn(v, key * turn(0.8)), "on the blend's rotation: {v:?}");
    }

    /// An override or additive clip that does not key the rotation adds nothing (the track checks in 0x00544510 and
    /// 0x00544620), where a normal clip that does not key it counts as the channel's rest (0x00544700).
    #[test]
    fn a_rotation_unkeyed_by_an_override_or_additive_clip_is_the_normal_blend() {
        let active = [
            (Some(turn(0.6).to_array()), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Override),
            (None, 1.0, Sampling::Additive),
        ];
        let v = Quat::from_array(channel_value(tag::ROTATION, turn(2.0).to_array(), &active));
        assert!(same_turn(v, turn(0.6)), "{v:?}");
    }

    /// Through `channel_value`: a rotation's override clip is not in the normal tree's mean but slerped over it by its
    /// weight, and the additive clip turns the result on its left (0x00545020), not a mean of every clip.
    #[test]
    fn a_rotation_channel_takes_the_rotation_controllers_rule() {
        let key = Quat::from_rotation_x(0.8);
        let active = [
            (Some(turn(1.0).to_array()), 1.0, Sampling::Normal),
            (Some(turn(0.0).to_array()), 0.5, Sampling::Override),
            (Some(key.to_array()), 1.0, Sampling::Additive),
        ];
        let v = Quat::from_array(channel_value(tag::ROTATION, turn(2.0).to_array(), &active));
        assert!(same_turn(v, key * turn(0.5)), "{v:?}");
    }
}
