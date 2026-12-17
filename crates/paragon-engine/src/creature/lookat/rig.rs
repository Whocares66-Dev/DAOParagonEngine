use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::compose_additive_rotation;
use paragon_core::animation::look_at::{Controller, Globals, PartConfig, Which};
#[cfg(feature = "gui")]
use paragon_core::animation::look_at::{ModelPose, object_eye_placement};

use crate::scripting::install_data::InstallData;
use crate::vector::{ToCore, ToGlam};

/// One of the keyed rotations of a look clip: its bone's index into [`LookAt::bones`], and its keys by time.
type Keyed = Vec<(usize, Box<[(f32, Quat)]>)>;

/// The three clips of a part: centre, up and down, each its length.
struct Clips {
    set: [Keyed; 3],
    length: f32,
}

/// A creature's look-at (core's) on its figure, with the keys of the clips its parts play and what was last written to
/// the bones.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    body: Clips,
    pub(super) look: paragon_core::animation::looking::LookAt,
    /// Distinct bone entities touched by this look-at's clips; channels index into this slice.
    bones: Vec<Entity>,
    /// What it wrote to each bone last and the delta that was (parallel to `bones`), to take the delta off again
    /// where the animation did not write the bone anew.
    written: Vec<Option<(Quat, Quat)>>,
    /// Run by its owner's own update and not by the creatures' pass (`update_look_at`): a party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880 calls `UpdateLookAt` on its clone, on the mode's clock).
    pub(super) by_owner: bool,
    /// Its owner updated it this frame ([`LookAt::update_by_owner`]) and its parts' clips are yet to be drawn on the
    /// bones ([`LookAt::write_by_owner`]).
    #[cfg(feature = "gui")]
    owner_updated: bool,
    /// Reusable per-part delta buffer parallel to `bones` for [`Self::write`] to avoid per-frame allocations and
    /// hashing.
    scratch: Vec<Option<Quat>>,
}

fn bone_slot(slots: &mut Vec<Entity>, bone: Entity) -> usize {
    if let Some(index) = slots.iter().position(|&existing| existing == bone) {
        index
    } else {
        let index = slots.len();
        slots.push(bone);
        index
    }
}

/// The look-at of a creature drawn with these bones (by name in lower case): the three parts' settings from the look_at
/// table, each part with its clips where the creature's trees have its centre clip (the table's rows: the eyes' 12, 13,
/// 14, the head's 4, 5, 6, the body's 7, 8, 9 of anim_base). A part without them stays at neutral and hands the target
/// on, as the exe's controller does (`PartLookAtController::Update` 0x007F53E0); a creature with none of the three has
/// no look-at.
pub fn make(
    install: &paragon_assets::Index,
    appearance: i32,
    gender: i32,
    bones: &HashMap<String, Entity>,
    _seed: u32,
) -> Option<LookAt> {
    let data = InstallData::new(install, None);
    let config = PartConfig::load_all(&data)?;
    let globals = Globals::load(&data);
    let mut slots = Vec::new();
    let mut lower = String::new();
    // A part has its clips where the creature has its centre clip (`StartClips` 0x007F5A20 asks `HasAnimationById` of
    // the centre row alone, 0x007F5A9C), and the sweep is that clip's length (`GetNodeLengthById` of it, 0x007F5AC8).
    // An up or down clip the creature lacks keys nothing.
    let mut clips = |rows: [i32; 3]| -> Option<Clips> {
        let mut length = 0.0;
        let mut set: [Keyed; 3] = Default::default();
        for (i, row) in rows.into_iter().enumerate() {
            let clip = install
                .anim_clip(appearance, gender, row)
                .and_then(|file| paragon_data::animation_clips::read_clip(install, &file).ok());
            let Some(clip) = clip else {
                if i == 0 {
                    return None;
                }
                continue;
            };
            if i == 0 {
                length = clip.length;
            }
            set[i] = clip
                .channels
                .iter()
                .filter(|c| c.is_rotation)
                .filter_map(|c| {
                    let bone = if c.node.bytes().any(|b| b.is_ascii_uppercase()) {
                        lower.clear();
                        lower.push_str(&c.node);
                        lower.make_ascii_lowercase();
                        *bones.get(&lower)?
                    } else {
                        *bones.get(&c.node)?
                    };
                    let slot = bone_slot(&mut slots, bone);
                    let keys: Box<[(f32, Quat)]> = c
                        .keys
                        .iter()
                        .map(|(t, q)| (*t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()))
                        .collect();
                    Some((slot, keys))
                })
                .collect();
        }
        Some(Clips { set, length })
    };
    let eyes = clips(config[Which::Eyes as usize].rows);
    let head = clips(config[Which::Head as usize].rows);
    let body = clips(config[Which::Body as usize].rows);
    if eyes.is_none() && head.is_none() && body.is_none() {
        return None;
    }
    let lengths = [eyes.as_ref(), head.as_ref(), body.as_ref()].map(|c| c.map(|c| c.length));
    let empty = || Clips {
        set: Default::default(),
        length: 1.0,
    };
    let (eyes, head, body) = (
        eyes.unwrap_or_else(empty),
        head.unwrap_or_else(empty),
        body.unwrap_or_else(empty),
    );
    debug!(
        "look-at: {} head, {} eye and {} body bones keyed of {} found",
        head.set[0].len(),
        eyes.set[0].len(),
        body.set[0].len(),
        bones.len()
    );
    let len = slots.len();
    Some(LookAt {
        head,
        eyes,
        body,
        look: paragon_core::animation::looking::LookAt::new(config, lengths, globals),
        bones: slots,
        written: vec![None; len],
        by_owner: false,
        #[cfg(feature = "gui")]
        owner_updated: false,
        scratch: vec![None; len],
    })
}

#[cfg(test)]
impl crate::creature::figure::Holds for LookAt {
    fn held(&self) -> Vec<Entity> {
        self.bones.clone()
    }
}

#[cfg(test)]
impl LookAt {
    /// A look-at whose head clips key these bones, for the tests of the systems that read a figure.
    pub fn for_test(bones: &[Entity]) -> Self {
        let mut slots = Vec::new();
        let mut keyed = |bones: &[Entity]| -> Keyed {
            bones
                .iter()
                .map(|&b| {
                    let slot = bone_slot(&mut slots, b);
                    let keys: Box<[(f32, Quat)]> =
                        vec![(0.0, Quat::IDENTITY), (1.0, Quat::from_rotation_z(0.2))].into_boxed_slice();
                    (slot, keys)
                })
                .collect()
        };
        let mut clips = |bones: &[Entity]| Clips {
            set: [keyed(bones), keyed(bones), keyed(bones)],
            length: 1.0,
        };
        let head = clips(bones);
        let eyes = clips(&[]);
        let body = clips(&[]);
        let len = slots.len();
        Self {
            head,
            eyes,
            body,
            look: paragon_core::animation::looking::LookAt::new(
                PartConfig::shipped(),
                [Some(1.0); 3],
                Globals::shipped(),
            ),
            bones: slots,
            written: vec![None; len],
            by_owner: false,
            #[cfg(feature = "gui")]
            owner_updated: false,
            scratch: vec![None; len],
        }
    }
}

impl LookAt {
    /// The look-at of a creature its owner runs, enabled as `GameModePartyPicker::CreateStageClone` (0x007662A0)
    /// enables its clone's (`LookAt::Enable` 0x006CAB00 at 0x0076645C, as core's look-at is made): `update_look_at`
    /// leaves it to [`Self::update_by_owner`].
    pub(crate) fn enabled_by_owner(mut self) -> Self {
        self.by_owner = true;
        self
    }

    /// Part of `CCCreature::UpdateLookAt` (0x0069EAF0): the host's eyes and pose for a creature its owner updates, the
    /// party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880, core's `LookAt::update_as_stage_clone`). `at` is the owner's place and
    /// turn and `pose` its model as last drawn (its eyes' hook), `slots` the four candidates' places (a stage clone's:
    /// core's `stage_clone_look_slots`), `dt` the owner's clock's step, `random` the world's streams its target's
    /// change draws. The parts' clips are drawn on the bones after the animation has posed them
    /// ([`Self::write_by_owner`]).
    #[cfg(feature = "gui")]
    pub(crate) fn update_by_owner(
        &mut self,
        at: &Transform,
        pose: Option<&ModelPose>,
        slots: [Option<paragon_core::math::Vec3>; 4],
        dt: f32,
        random: &mut paragon_core::random::Randoms,
    ) {
        let placement = object_eye_placement(
            pose.filter(|pose| !pose.hooks.is_empty()),
            at.translation.core(),
            orientation_of(at).core(),
            Some(self.look.parts()),
            None,
        );
        self.look.update_as_stage_clone(&placement, slots, dt, random);
        self.owner_updated = true;
    }

    /// The parts' clips of a look-at its owner updated this frame ([`Self::update_by_owner`]) drawn on the bones, over
    /// what the animation left there; nothing in a frame its owner did not update it.
    #[cfg(feature = "gui")]
    pub(crate) fn write_by_owner<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        if std::mem::take(&mut self.owner_updated) {
            self.write(bones);
        }
    }

    /// The parts' clips' deltas put on the bones, each over what the animation left there: where a bone still holds
    /// what was written last, the delta that was is taken off first.
    fn write<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        for (clips, which) in [
            (&self.head, Which::Head),
            (&self.eyes, Which::Eyes),
            (&self.body, Which::Body),
        ] {
            if !accumulate_deltas(clips, self.look.part(which), &mut self.scratch) {
                continue;
            }
            for (idx, slot) in self.scratch.iter_mut().enumerate() {
                let Some(delta) = slot.take() else {
                    continue;
                };
                let bone = self.bones[idx];
                let Ok(mut transform) = bones.get_mut(bone) else {
                    continue;
                };
                let base = match self.written[idx] {
                    Some((out, last)) if transform.rotation == out => last.inverse() * out,
                    _ => transform.rotation,
                };
                let out = delta * base;
                if transform.rotation != out {
                    transform.rotation = out;
                }
                self.written[idx] = Some((out, delta));
            }
        }
    }

    /// The look-at put back to neutral, as a creature's death hook does (core's `LookAt::neutral`).
    pub fn neutral(&mut self) {
        self.look.neutral();
    }

    /// Part of `LookAt::StartPartClips` (0x006C9EF0): the figure's look-at begins its parts' clips again where they
    /// are, as `CCCreature::ApplyAnimationTree` (0x006B5B30, CALL at 0x006B5CD8) does after its change of the
    /// creature's trees.
    pub fn start_part_clips(&mut self) {
        self.look.start_part_clips();
    }
}

/// The facing of a creature's drawing as the game's orientation vector (+y turned by its yaw about z).
pub(super) fn orientation_of(at: &Transform) -> Vec3 {
    let facing = at.rotation.to_euler(EulerRot::ZXY).0;
    Vec3::new(-facing.sin(), facing.cos(), 0.0)
}

/// A key's rotation at a time, the keys' ends held.
pub(super) fn sample(keys: &[(f32, Quat)], t: f32) -> Quat {
    let i = keys.partition_point(|k| k.0 < t);
    if i == keys.len() {
        keys.last().map_or(Quat::IDENTITY, |k| k.1)
    } else if i == 0 {
        keys[0].1
    } else {
        let (a, b) = (keys[i - 1], keys[i]);
        let span = (b.0 - a.0).max(1e-6);
        a.1.slerp(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
    }
}

/// The rotation a part's clips add at a yaw and pitch into `out`: the yaw the time in the clips (-45 degrees at
/// their start to +45 at their end, from 1/30 s), the pitch the weights of the up or the down clip
/// and the centre's the rest. Returns true if at least one bone received a delta.
fn accumulate_deltas(clips: &Clips, part: &Controller, out: &mut [Option<Quat>]) -> bool {
    let weights = part.pose().weights;
    if weights.iter().all(|&w| w <= 0.0) {
        return false;
    }
    out.fill(None);
    let mut any = false;
    let time = part.clip_time();
    for (set, weight) in clips.set.iter().zip(weights) {
        if weight <= 0.0 {
            continue;
        }
        for (bone_idx, keys) in set {
            // Each clip's delta on the left of what is there (0x008111E0: Q = slerp(I, q, w) * Q).
            let entry = out[*bone_idx].get_or_insert(Quat::IDENTITY);
            *entry = compose_additive_rotation(entry.core(), sample(keys, time).core(), weight).glam();
            any = true;
        }
    }
    any
}

/// The parts' clips drawn on each creature's bones after the animation has written the pose: the deltas of the clips at
/// the parts' weights and times, as core's look-at left them. Skips pose-gated figures so hidden/unseen skeletons are
/// neither sampled nor dirtied in `Transform`.
pub(crate) fn look_at(
    mut figures: Query<(&mut LookAt, Option<&crate::creature::pose_gate::PoseGate>)>,
    mut bones: Query<&mut Transform, Without<LookAt>>,
) {
    for (mut look, gate) in &mut figures {
        if look.by_owner || gate.is_some_and(crate::creature::pose_gate::PoseGate::is_held) {
            continue;
        }
        look.bypass_change_detection().write(&mut bones);
    }
}
