use paragon_assets::save::{Save, SavedCreature};
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object_table::Objects;

/// Each live creature's looping animation as a save writes it (SavegameObjectLoopingAnimation, `CCObject::SaveToStruct`
/// 0x00697EE0, 0x00697FB2 to 0x00697FF2: its animation base's next row, +0x140), by object, as core's
/// [`KeptRows::saved`](paragon_core::animation::playing::KeptRows::saved) has it: its drawn body's next row (the rows
/// on its object, core's `World::playing_rows`), else the row kept while it has no drawing
/// ([`LoopingRows`](crate::scripting::performer::play_rows::LoopingRows)), else the pause. Laid over the records the
/// capture makes, which [`super::creature_of`] makes from the script world alone; a record of a creature no longer in the
/// world (an area of the save tree, one the save it came from keeps) holds its own.
pub(crate) struct LoopingNow(std::collections::HashMap<u32, i32>);

impl LoopingNow {
    pub(crate) fn of(world: &bevy::ecs::world::World) -> Self {
        let none = paragon_core::animation::playing::KeptRows::default();
        let kept = world
            .get_resource::<crate::scripting::performer::play_rows::LoopingRows>()
            .map_or(&none, |l| &l.0);
        let Some(objects) = world.get_resource::<Objects>() else {
            return Self(Default::default());
        };
        Self(
            objects
                .iter()
                .filter(|&(_, entity)| world.get::<CreatureData>(entity).is_some())
                .map(|(id, entity)| {
                    let drawn = world
                        .get::<paragon_core::animation::playing::PlayingRows>(entity)
                        .map(paragon_core::animation::playing::PlayingRows::next);
                    (id, kept.saved(id, drawn))
                })
                .collect(),
        )
    }

    /// A creature's record given its row, where it is a creature of the world.
    pub(crate) fn apply(&self, c: &mut SavedCreature) {
        if let Some(&row) = self.0.get(&c.id) {
            c.looping_animation = Some(row as u32);
        }
    }

    /// Each creature of an area's record given its row.
    pub(crate) fn apply_area(&self, area: &mut paragon_assets::save::SavedArea) {
        area.creatures.iter_mut().for_each(|c| self.apply(c));
    }

    /// The hero's, the pool's and every area's creatures given their rows.
    pub(crate) fn apply_save(&self, save: &mut Save) {
        self.apply(&mut save.hero);
        save.party.pool.iter_mut().for_each(|c| self.apply(c));
        save.areas.iter_mut().for_each(|a| self.apply_area(a));
    }
}
