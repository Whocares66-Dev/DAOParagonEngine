use super::record_clip;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_assets::Gad;
use paragon_core::ai::movement::root_motion::Record;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::sync::Arc;

/// A write to the root motion record of the creature drawn as `entity`, made once the frame's commands are applied: for
/// the systems that hold the creature's entity and not the script world (a clip's play, a stop). A creature with no
/// script object has no record.
pub fn with_record(commands: &mut Commands, entity: Entity, write: impl FnOnce(&mut Record) + Send + 'static) {
    commands.queue(move |world: &mut World| write_record(world, entity, write));
}

/// A write to the root motion record of the creature drawn as `entity`, made now.
pub fn write_record(world: &mut World, entity: Entity, write: impl FnOnce(&mut Record)) {
    if !world.contains_resource::<Objects>() {
        return;
    }
    let Some(draws) = world.get::<crate::scripting::Draws>(entity).copied() else {
        return;
    };
    if world.get::<ObjectId>(draws.0).is_none() {
        return;
    }
    if let Some(mut creature) = world.get_mut::<CreatureData>(draws.0) {
        write(&mut creature.root_motion);
    }
}

/// A creature's record as a system that queues its writes ([`with_record`]) reads it within the frame: what the world
/// held when the system took it, kept up to date with the writes the system queued since.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecordView {
    runs: bool,
    clip_held: bool,
    row: Option<i32>,
}

/// A transition clip played into a creature's record (`PlayTransition` 0x00A6A300: `RootMotion::Start` 0x00A65BD0 from
/// the play, then the controller's scales).
pub struct TransitionPlay {
    pub gad: Arc<Gad>,
    /// Its row, the clip's +0xC that a later `ClearTransition` and a stop by name compare with.
    pub row: i32,
    /// The creature's place and orientation vector as the play began.
    pub place: Vec3,
    pub orientation: CoreVec3,
    pub translation_scale: f32,
    pub yaw_scale: f32,
    pub rate: f32,
}

impl RecordView {
    pub fn of(record: &Record) -> Self {
        let clip_held = record.is_root_motion_clip_held();
        Self {
            runs: record.runs(),
            clip_held,
            row: record.clip_row().filter(|_| clip_held),
        }
    }

    /// Whether the record runs (`RootMotion::Update` 0x00A65ED0 has a clip or the no-clip byte to run on).
    pub fn runs(&self) -> bool {
        self.runs
    }

    /// Whether the record held a clip when the view was taken (the record's own `is_root_motion_clip_held`).
    pub fn is_root_motion_clip_held(&self) -> bool {
        self.clip_held
    }

    /// The row of the clip held, where its play named it.
    pub fn clip_row(&self) -> Option<i32> {
        self.row
    }

    /// A transition clip played into the record of the creature drawn as `entity` ([`TransitionPlay`]).
    pub fn play(&mut self, commands: &mut Commands, entity: Entity, play: TransitionPlay) {
        let TransitionPlay {
            gad,
            row,
            place,
            orientation,
            translation_scale,
            yaw_scale,
            rate,
        } = play;
        with_record(commands, entity, move |record| {
            record.play(Some(record_clip(gad)), place.core(), orientation, rate);
            record.set_scales(translation_scale, yaw_scale);
            record.name_row(row);
        });
        self.runs = true;
        self.clip_held = true;
        self.row = Some(row);
    }

    /// The record's reset ([`reset_later`]) queued for the creature drawn as `entity`, where the view holds a clip: the
    /// clip let go with its flags.
    pub fn reset(&mut self, commands: &mut Commands, entity: Entity) {
        if self.clip_held {
            reset_later(commands, entity);
            *self = Self::default();
        }
    }
}

/// The record of the creature drawn as `entity` reset (the record's own `reset`) once the commands are applied: a clip
/// held is let go with its clock, its end time and its flags; a record holding none (a lunge's) is left as it is.
pub fn reset_later(commands: &mut Commands, entity: Entity) {
    with_record(commands, entity, Record::reset);
}
