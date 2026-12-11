use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object_table::Objects;
use paragon_formats::save::{Save, SavedArea, SavedCreature};

/// Each live creature's looping animation as a save writes it (SavegameObjectLoopingAnimation, `CCObject::SaveToStruct`
/// 0x00697EE0, 0x00697FB2 to 0x00697FF2: its animation base's next row, +0x140), by object, as core's
/// [`KeptRows::saved`](paragon_core::animation::playing::KeptRows::saved) has it: its drawn body's next row (the rows
/// on its object, core's `World::playing_rows`), else the row kept by the host while it has no drawing, else the pause.
/// A record of a creature outside the world keeps the row already stored in the save tree.
pub struct LoopingNow(std::collections::HashMap<u32, i32>);

impl LoopingNow {
    pub fn of(world: &bevy_ecs::world::World, kept: &paragon_core::animation::playing::KeptRows) -> Self {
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
    pub fn apply(&self, c: &mut SavedCreature) {
        if let Some(id) = c.id
            && let Some(&row) = self.0.get(&id)
        {
            c.looping_animation = Some(row as u32);
        }
    }

    /// Each creature of an area's record given its row.
    pub fn apply_area(&self, area: &mut SavedArea) {
        area.creatures.iter_mut().for_each(|c| self.apply(c));
    }

    /// The hero's, the pool's and every area's creatures given their rows.
    pub fn apply_save(&self, save: &mut Save) {
        if let Some(hero) = &mut save.hero {
            self.apply(hero);
        }
        if let Some(party) = &mut save.party {
            party.pool.iter_mut().for_each(|c| self.apply(c));
        }
        save.areas.iter_mut().for_each(|a| self.apply_area(a));
    }
}
