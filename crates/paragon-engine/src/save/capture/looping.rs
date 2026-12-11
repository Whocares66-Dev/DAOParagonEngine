//! Read the app's kept animation rows for a save.
use paragon_data::save::capture::looping::LoopingNow;

pub(crate) fn snapshot(world: &bevy::ecs::world::World) -> LoopingNow {
    let none = paragon_core::animation::playing::KeptRows::default();
    let kept = world
        .get_resource::<crate::scripting::performer::play_rows::LoopingRows>()
        .map_or(&none, |l| &l.0);
    LoopingNow::of(world, kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::test_support::party_world;
    use paragon_formats::save::{SavedArea, SavedCreature};
    /// A save writes each creature's looping animation, its animation base's next row (`CCObject::SaveToStruct`
    /// 0x00697EE0, 0x00697FB2, #571): a drawn creature's from its body, one not drawn from the row kept for it (a pool
    /// member out of the party, given its row back by the load), one with neither the pause a base starts with
    /// (0x00A60B50); a record of a creature no longer in the world keeps its own.
    #[test]
    fn save_to_struct_0x00697ee0_writes_each_creatures_next_row() {
        const SITTING: i32 = 912;
        const SAVED_BEFORE: u32 = 802;
        const GONE: u32 = 0x00FF_FFFF;
        let (script, ids) = party_world(&[("drawn", 0), ("kept", 0), ("neither", 0)]);
        let (drawn, kept, neither) = (ids[0], ids[1], ids[2]);
        assert!(script.get(GONE).is_none(), "an id no object of the world has");
        let mut ecs = bevy::ecs::world::World::new();
        crate::scripting::rules::rules_into(&mut ecs, script);
        let mut rows = paragon_core::animation::playing::KeptRows::default();
        rows.keep(kept, SITTING);
        ecs.insert_resource(crate::scripting::performer::play_rows::LoopingRows(rows));
        let mut set = crate::creature::clipset::ClipSet::new();
        let mut recorded = paragon_core::animation::playing::PlayingRows::default();
        let mut player = bevy::animation::AnimationPlayer::default();
        let node = bevy::animation::graph::AnimationNodeIndex::new(1);
        set.load_saved(&mut recorded, &mut player, SITTING, node, std::time::Duration::ZERO);
        crate::scripting::objects::spawn_drawing(&mut ecs, drawn, (set, recorded));
        let record = |id| SavedCreature {
            id: Some(id),
            looping_animation: Some(SAVED_BEFORE),
            ..Default::default()
        };
        let mut area = SavedArea {
            creatures: [drawn, kept, neither, GONE].into_iter().map(record).collect(),
            ..Default::default()
        };
        snapshot(&ecs).apply_area(&mut area);
        let pause = paragon_core::animation::playing::PAUSE as u32;
        assert_eq!(
            area.creatures.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
            [
                Some(SITTING as u32),
                Some(SITTING as u32),
                Some(pause),
                Some(SAVED_BEFORE)
            ]
        );
    }
}
