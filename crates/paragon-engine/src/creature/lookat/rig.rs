use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::compose_additive_rotation;
use paragon_core::animation::look_at::{Controller, Globals, PartConfig, Which};
#[cfg(feature = "gui")]
use paragon_core::animation::look_at::{ModelPose, object_eye_placement};
use paragon_core::animation::trees::TreeSet;

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::tree_clip;
use crate::vector::{ToCore, ToGlam};

/// One of the keyed rotations of a look clip: its bone's index into [`LookAt::bones`], and its keys by time.
type KeyedRot = Vec<(usize, Box<[(f32, Quat)]>)>;

/// One of the keyed additive translations of a look clip: its bone's index into [`LookAt::bones`], and its
/// animation-scaled translation delta keys by time.
type KeyedTrans = Vec<(usize, Box<[(f32, Vec3)]>)>;

/// The three clips of a part: centre, up and down, each with its rotation and additive translation channels and length.
struct Clips {
    rotations: [KeyedRot; 3],
    translations: [KeyedTrans; 3],
    length: f32,
}

impl Clips {
    fn empty() -> Self {
        Self {
            rotations: Default::default(),
            translations: Default::default(),
            length: 1.0,
        }
    }
}

/// A creature's look-at (core's) on its figure, with the keys of the clips its parts play and what was last written to
/// the bones.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    body: Clips,
    config: [PartConfig; 3],
    /// Creature's `ModelScaleX/Y/Z` applied to non-`ignore_scale` additive translation channels.
    animation_scale: Vec3,
    /// Fallback `(appearance, gender)` for figures without a `Performer` (such as unmapped `.utc` cutscene figures).
    fallback_appearance: Option<(i32, i32)>,
    /// Resolved clip filenames per part (`[Eyes, Head, Body]`, `[centre, up, down]`) for change detection on tree updates.
    part_files: [[Option<String>; 3]; 3],
    /// Last `TreeSet::stamp()` whose clips were bound onto this figure's bones.
    loaded_tree_stamp: Option<u64>,
    /// True until the figure's full skeleton bone map has been discovered from its ECS descendants.
    needs_full_bones: bool,
    /// True after [`Self::start_part_clips`] until the next [`Self::sync_clips`] reloads from live trees.
    reload_pending: bool,
    pub(super) look: paragon_core::animation::looking::LookAt,
    /// Distinct bone entities touched by this look-at's clips; channels index into this slice.
    bones: Vec<Entity>,
    /// What rotation was written to each bone last and the delta that produced it (parallel to `bones`), to take the
    /// delta off again where the animation did not write the bone anew.
    written_rot: Vec<Option<(Quat, Quat)>>,
    /// What translation was written to each bone last and the additive delta that produced it (parallel to `bones`).
    written_trans: Vec<Option<(Vec3, Vec3)>>,
    /// Run by its owner's own update and not by the creatures' pass (`update_look_at`): a party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880 calls `UpdateLookAt` on its clone, on the mode's clock).
    pub(super) by_owner: bool,
    /// Its owner updated it this frame ([`LookAt::update_by_owner`]) and its parts' clips are yet to be drawn on the
    /// bones ([`LookAt::write_by_owner`]).
    #[cfg(feature = "gui")]
    owner_updated: bool,
    /// Reusable combined-part rotation delta buffer parallel to `bones` for [`Self::write`].
    scratch_rot: Vec<Option<Quat>>,
    /// Reusable combined-part translation delta buffer parallel to `bones` for [`Self::write`].
    scratch_trans: Vec<Option<Vec3>>,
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

fn load_part_clips(
    install: &paragon_assets::Index,
    files: &[Option<String>; 3],
    animation_scale: Vec3,
    bones: &HashMap<String, Entity>,
    slots: &mut Vec<Entity>,
    lower: &mut String,
) -> Option<Clips> {
    let mut length = 0.0;
    let mut rotations: [KeyedRot; 3] = Default::default();
    let mut translations: [KeyedTrans; 3] = Default::default();
    for (i, file) in files.iter().enumerate() {
        let clip = file
            .as_deref()
            .and_then(|name| paragon_data::animation_clips::read_clip(install, name).ok());
        let Some(clip) = clip else {
            if i == 0 {
                return None;
            }
            continue;
        };
        if i == 0 {
            length = clip.length;
        }
        let scale = Vec3::from_array(paragon_core::animation::character::clip_translation_scale(
            animation_scale.to_array(),
            clip.ignore_scale,
        ));
        for c in &clip.channels {
            if c.keys.is_empty() {
                continue;
            }
            let bone = if c.node.bytes().any(|b| b.is_ascii_uppercase()) {
                lower.clear();
                lower.push_str(&c.node);
                lower.make_ascii_lowercase();
                let Some(&b) = bones.get(lower.as_str()) else {
                    continue;
                };
                b
            } else {
                let Some(&b) = bones.get(c.node.as_str()) else {
                    continue;
                };
                b
            };
            if c.is_rotation {
                let slot = bone_slot(slots, bone);
                let keys: Box<[(f32, Quat)]> = c
                    .keys
                    .iter()
                    .map(|(t, q)| (*t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()))
                    .collect();
                rotations[i].push((slot, keys));
            } else if c.what == "translation" {
                let slot = bone_slot(slots, bone);
                let keys: Box<[(f32, Vec3)]> = c
                    .keys
                    .iter()
                    .map(|(t, v)| (*t, scale * Vec3::new(v[0], v[1], v[2])))
                    .collect();
                translations[i].push((slot, keys));
            }
        }
    }
    Some(Clips {
        rotations,
        translations,
        length,
    })
}

fn resolve_part_files(
    install: &paragon_assets::Index,
    trees: &TreeSet,
    config: &[PartConfig; 3],
) -> [[Option<String>; 3]; 3] {
    [Which::Eyes, Which::Head, Which::Body].map(|which| {
        let rows = config[which as usize].rows;
        let centre = tree_clip(install, trees, rows[0]);
        if centre.is_none() {
            [None, None, None]
        } else {
            [
                centre,
                tree_clip(install, trees, rows[1]),
                tree_clip(install, trees, rows[2]),
            ]
        }
    })
}

/// The look-at of a creature drawn with these bones (by name in lower case) resolved against its appearance's initial
/// playable trees (`TreeSet::for_appearance`, excluding `OverrideTree` victim trees). Kept for portrait/stage callers
/// that do not carry a live `Performer` [`TreeSet`].
pub fn make(
    install: &paragon_assets::Index,
    appearance: i32,
    gender: i32,
    bones: &HashMap<String, Entity>,
    _seed: u32,
) -> Option<LookAt> {
    let trees = crate::creature::trees::appearance_set(install, appearance, gender);
    make_from_trees(install, &trees, bones, Vec3::ONE, Some((appearance, gender)))
}

/// The look-at of a creature resolved dynamically from its live playable [`TreeSet`] (`tree_clip`, skipping
/// `OverrideTree` entries): each part's centre clip (`StartClips` 0x007F5A20 asks `HasAnimationById` of the centre row
/// alone, 0x007F5A9C) determines whether the part is active and supplies its sweep length (`GetNodeLengthById`
/// 0x007F5AC8). Returns `None` when none of the three parts has a centre clip.
pub(crate) fn make_from_trees(
    install: &paragon_assets::Index,
    trees: &TreeSet,
    bones: &HashMap<String, Entity>,
    animation_scale: Vec3,
    fallback_appearance: Option<(i32, i32)>,
) -> Option<LookAt> {
    let data = InstallData::new(install, None);
    let config = PartConfig::load_all(&data)?;
    let globals = Globals::load(&data);
    let part_files = resolve_part_files(install, trees, &config);
    let mut slots = Vec::new();
    let mut lower = String::new();
    let eyes = load_part_clips(install, &part_files[0], animation_scale, bones, &mut slots, &mut lower);
    let head = load_part_clips(install, &part_files[1], animation_scale, bones, &mut slots, &mut lower);
    let body = load_part_clips(install, &part_files[2], animation_scale, bones, &mut slots, &mut lower);
    if eyes.is_none() && head.is_none() && body.is_none() {
        return None;
    }
    let lengths = [eyes.as_ref(), head.as_ref(), body.as_ref()].map(|c| c.map(|c| c.length));
    let (eyes, head, body) = (
        eyes.unwrap_or_else(Clips::empty),
        head.unwrap_or_else(Clips::empty),
        body.unwrap_or_else(Clips::empty),
    );
    debug!(
        "look-at: {} head, {} eye and {} body rotation channels ({} translation) of {} bones",
        head.rotations[0].len(),
        eyes.rotations[0].len(),
        body.rotations[0].len(),
        head.translations[0].len() + eyes.translations[0].len() + body.translations[0].len(),
        bones.len()
    );
    let len = slots.len();
    Some(LookAt {
        head,
        eyes,
        body,
        config,
        animation_scale,
        fallback_appearance,
        part_files,
        loaded_tree_stamp: Some(trees.stamp()),
        needs_full_bones: true,
        reload_pending: false,
        look: paragon_core::animation::looking::LookAt::new(config, lengths, globals),
        bones: slots,
        written_rot: vec![None; len],
        written_trans: vec![None; len],
        by_owner: false,
        #[cfg(feature = "gui")]
        owner_updated: false,
        scratch_rot: vec![None; len],
        scratch_trans: vec![None; len],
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
        let mut keyed = |bones: &[Entity]| -> KeyedRot {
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
            rotations: [keyed(bones), keyed(bones), keyed(bones)],
            translations: Default::default(),
            length: 1.0,
        };
        let head = clips(bones);
        let eyes = clips(&[]);
        let body = clips(&[]);
        let len = slots.len();
        let config = PartConfig::shipped();
        Self {
            head,
            eyes,
            body,
            config,
            animation_scale: Vec3::ONE,
            fallback_appearance: None,
            part_files: Default::default(),
            loaded_tree_stamp: None,
            needs_full_bones: false,
            reload_pending: false,
            look: paragon_core::animation::looking::LookAt::new(config, [Some(1.0); 3], Globals::shipped()),
            bones: slots,
            written_rot: vec![None; len],
            written_trans: vec![None; len],
            by_owner: false,
            #[cfg(feature = "gui")]
            owner_updated: false,
            scratch_rot: vec![None; len],
            scratch_trans: vec![None; len],
        }
    }

    /// Test helper: constructs a look-at with explicit per-part rotation and translation clips on `bones`.
    pub(super) fn with_test_channels(
        bones: Vec<Entity>,
        eyes: ([KeyedRot; 3], [KeyedTrans; 3]),
        head: ([KeyedRot; 3], [KeyedTrans; 3]),
        body: ([KeyedRot; 3], [KeyedTrans; 3]),
    ) -> Self {
        let len = bones.len();
        let config = PartConfig::shipped();
        Self {
            eyes: Clips {
                rotations: eyes.0,
                translations: eyes.1,
                length: 1.0,
            },
            head: Clips {
                rotations: head.0,
                translations: head.1,
                length: 1.0,
            },
            body: Clips {
                rotations: body.0,
                translations: body.1,
                length: 1.0,
            },
            config,
            animation_scale: Vec3::ONE,
            fallback_appearance: None,
            part_files: Default::default(),
            loaded_tree_stamp: None,
            needs_full_bones: false,
            reload_pending: false,
            look: paragon_core::animation::looking::LookAt::new(config, [Some(1.0); 3], Globals::shipped()),
            bones,
            written_rot: vec![None; len],
            written_trans: vec![None; len],
            by_owner: false,
            #[cfg(feature = "gui")]
            owner_updated: false,
            scratch_rot: vec![None; len],
            scratch_trans: vec![None; len],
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

    /// Returns whether this figure's look-at clips need to bind against its full skeleton bone map or reload from its
    /// creature's live [`TreeSet`].
    pub(super) fn needs_clip_sync(&self, tree_stamp: Option<u64>) -> bool {
        self.needs_full_bones
            || self.reload_pending
            || tree_stamp.is_some_and(|stamp| self.loaded_tree_stamp != Some(stamp))
    }

    /// Re-resolves the three part clip triplets from the live [`TreeSet`] (or fallback appearance trees for unmapped
    /// cutscene figures) against all bones of the figure, updating core's part clip lengths when trees changed.
    pub(super) fn sync_clips(
        &mut self,
        install: &paragon_assets::Index,
        trees: Option<&TreeSet>,
        bones: &HashMap<String, Entity>,
    ) {
        let tree_changed = self.reload_pending || trees.is_some_and(|t| self.loaded_tree_stamp != Some(t.stamp()));
        let owned_fallback;
        let active_trees = if let Some(trees) = trees {
            trees
        } else if let Some((appearance, gender)) = self.fallback_appearance {
            owned_fallback = crate::creature::trees::appearance_set(install, appearance, gender);
            &owned_fallback
        } else {
            self.needs_full_bones = false;
            self.reload_pending = false;
            return;
        };

        let next_files = resolve_part_files(install, active_trees, &self.config);
        let files_changed = next_files != self.part_files;
        if self.needs_full_bones || files_changed {
            let mut lower = String::new();
            let eyes = load_part_clips(
                install,
                &next_files[0],
                self.animation_scale,
                bones,
                &mut self.bones,
                &mut lower,
            );
            let head = load_part_clips(
                install,
                &next_files[1],
                self.animation_scale,
                bones,
                &mut self.bones,
                &mut lower,
            );
            let body = load_part_clips(
                install,
                &next_files[2],
                self.animation_scale,
                bones,
                &mut self.bones,
                &mut lower,
            );
            let len = self.bones.len();
            self.written_rot.resize(len, None);
            self.written_trans.resize(len, None);
            self.scratch_rot.resize(len, None);
            self.scratch_trans.resize(len, None);
            let lengths = [eyes.as_ref(), head.as_ref(), body.as_ref()].map(|c| c.map(|c| c.length));
            self.eyes = eyes.unwrap_or_else(Clips::empty);
            self.head = head.unwrap_or_else(Clips::empty);
            self.body = body.unwrap_or_else(Clips::empty);
            self.part_files = next_files;
            if tree_changed || files_changed {
                self.look.start_part_clips_with_lengths(lengths);
            }
        } else if tree_changed {
            let lengths = [
                self.part_files[0][0].is_some().then_some(self.eyes.length),
                self.part_files[1][0].is_some().then_some(self.head.length),
                self.part_files[2][0].is_some().then_some(self.body.length),
            ];
            self.look.start_part_clips_with_lengths(lengths);
        }

        self.needs_full_bones = false;
        self.reload_pending = false;
        if let Some(trees) = trees {
            self.loaded_tree_stamp = Some(trees.stamp());
        }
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

    /// The parts' clips' additive rotation and translation deltas composed across all three parts (`Head`, `Eyes`,
    /// `Body`) into a single combined delta per bone, then applied once over what the animation left on the bone
    /// (peeling off the previous frame's written delta once so shared bones never clobber across parts).
    pub(super) fn write<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        self.scratch_rot.fill(None);
        self.scratch_trans.fill(None);
        for (clips, which) in [
            (&self.head, Which::Head),
            (&self.eyes, Which::Eyes),
            (&self.body, Which::Body),
        ] {
            accumulate_deltas(
                clips,
                self.look.part(which),
                &mut self.scratch_rot,
                &mut self.scratch_trans,
            );
        }
        for idx in 0..self.bones.len() {
            let rot_delta = self.scratch_rot[idx].take();
            let trans_delta = self.scratch_trans[idx].take();
            if rot_delta.is_none()
                && trans_delta.is_none()
                && self.written_rot[idx].is_none()
                && self.written_trans[idx].is_none()
            {
                continue;
            }
            let bone = self.bones[idx];
            let Ok(mut transform) = bones.get_mut(bone) else {
                continue;
            };
            if let Some(delta) = rot_delta {
                let base = match self.written_rot[idx] {
                    Some((out, last)) if transform.rotation == out => last.inverse() * out,
                    _ => transform.rotation,
                };
                let out = delta * base;
                if transform.rotation != out {
                    transform.rotation = out;
                }
                self.written_rot[idx] = Some((out, delta));
            } else if let Some((out, last)) = self.written_rot[idx].take()
                && transform.rotation == out
            {
                let restored = last.inverse() * out;
                if transform.rotation != restored {
                    transform.rotation = restored;
                }
            }
            if let Some(delta) = trans_delta {
                let base = match self.written_trans[idx] {
                    Some((out, last)) if transform.translation == out => out - last,
                    _ => transform.translation,
                };
                let out = base + delta;
                if transform.translation != out {
                    transform.translation = out;
                }
                self.written_trans[idx] = Some((out, delta));
            } else if let Some((out, last)) = self.written_trans[idx].take()
                && transform.translation == out
            {
                let restored = out - last;
                if transform.translation != restored {
                    transform.translation = restored;
                }
            }
        }
    }

    /// The look-at put back to neutral, as a creature's death hook does (core's `LookAt::neutral`).
    pub fn neutral(&mut self) {
        self.look.neutral();
    }

    /// Part of `LookAt::StartPartClips` (0x006C9EF0): the figure's look-at begins its parts' clips again where they
    /// are, and marks the part clips to reload from the creature's live trees on the next look-at update, as
    /// `CCCreature::ApplyAnimationTree` (0x006B5B30, CALL at 0x006B5CD8) does after its change of the creature's trees.
    pub fn start_part_clips(&mut self) {
        self.reload_pending = true;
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

/// A key's translation delta at a time, the keys' ends held.
pub(super) fn sample_vec3(keys: &[(f32, Vec3)], t: f32) -> Vec3 {
    let i = keys.partition_point(|k| k.0 < t);
    if i == keys.len() {
        keys.last().map_or(Vec3::ZERO, |k| k.1)
    } else if i == 0 {
        keys[0].1
    } else {
        let (a, b) = (keys[i - 1], keys[i]);
        let span = (b.0 - a.0).max(1e-6);
        a.1.lerp(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
    }
}

/// Composes a part's additive rotation and translation deltas at its current yaw and pitch into `rot_out` and
/// `trans_out` without clearing existing entries from earlier parts.
fn accumulate_deltas(clips: &Clips, part: &Controller, rot_out: &mut [Option<Quat>], trans_out: &mut [Option<Vec3>]) {
    let weights = part.pose().weights;
    if weights.iter().all(|&w| w <= 0.0) {
        return;
    }
    let time = part.clip_time();
    for ((rot_set, trans_set), weight) in clips.rotations.iter().zip(&clips.translations).zip(weights) {
        if weight <= 0.0 {
            continue;
        }
        for (bone_idx, keys) in rot_set {
            // Each clip's delta on the left of what is there (0x008111E0: Q = slerp(I, q, w) * Q).
            let entry = rot_out[*bone_idx].get_or_insert(Quat::IDENTITY);
            *entry = compose_additive_rotation(entry.core(), sample(keys, time).core(), weight).glam();
        }
        for (bone_idx, keys) in trans_set {
            let entry = trans_out[*bone_idx].get_or_insert(Vec3::ZERO);
            *entry += sample_vec3(keys, time) * weight;
        }
    }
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
