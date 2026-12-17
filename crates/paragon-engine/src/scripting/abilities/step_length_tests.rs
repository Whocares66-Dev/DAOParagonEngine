use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{tree_clip, tree_file};
use bevy::prelude::AnimationNodeIndex;
use paragon_core::animation::trees::{APPLY, TreeSet};

/// The arcane horror's own nodes (apr_base row 12, `c_arcanea_*.anb`), as `HasAnimation` (0x00694E70) asks each
/// tree of its set: Cast Area 247 and Cast Direct end 290, but not Cast Area end 291 nor Talent: Threaten 149 (its
/// taunt), which core's lookup would give the pause for.
#[test]
fn the_arcane_horrors_own_nodes() {
    use paragon_core::world::game::Data as _;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let horror = crate::creature::trees::appearance_set(&install, 12, 1);
    assert!(tree_clip(&install, &horror, 247).is_some());
    assert!(tree_clip(&install, &horror, 290).is_some());
    assert!(tree_clip(&install, &horror, 291).is_none());
    assert!(tree_clip(&install, &horror, 149).is_none());
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    assert!(data.animation_length(12, 1, 247).is_some());
    assert!(data.animation_length(12, 1, 149).is_none());
}

/// The same loaded row can have a different node after the trees move.
fn loaded_events(
    install: &paragon_assets::Index,
    performer: &mut Performer,
    trees: &TreeSet,
    row: i32,
) -> [Option<f32>; 3] {
    performer.clips.follow(trees, |set, id| tree_file(install, set, id));
    let file = tree_clip(install, trees, row).unwrap();
    let seconds = paragon_data::animation_clips::read_clip(install, &file).unwrap().length;
    performer.clips.insert(row, (AnimationNodeIndex::new(1), seconds));
    let body = super::Caster {
        at: &Default::default(),
        tree: None,
        walker: &mut Default::default(),
        performer: Some(performer),
        player: None,
        transitions: None,
        rows: None,
    };
    body.cast_events(install, row)
}

/// Flame Blast has no projectile. Its impact comes on Load (0x006B6F60), 730 ms
/// earlier after EquipR moves Staff ahead of combat_humanoid (0x006A56B0).
#[test]
fn flame_blast_impact_follows_the_staff_draw_and_sheathe() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    let spell = paragon_core::game::combat::ability::AbilityRow::read(&data, 10001).unwrap();
    assert_eq!((spell.cast_anim, spell.projectile), (246, 0));
    let mut performer = Performer::new(AnimationNodeIndex::new(0), Default::default());
    let mut trees = TreeSet::default();
    trees.apply(APPLY, "combat_humanoid", None);
    trees.apply(APPLY, "Staff", None);
    for (first, second, impact) in [
        ("combat_humanoid", "Staff", 0.90),
        ("Staff", "combat_humanoid", 0.17),
        ("combat_humanoid", "Staff", 0.90),
    ] {
        trees.move_tree_before(first, second);
        let events = loaded_events(&install, &mut performer, &trees, spell.cast_anim);
        assert_eq!(paragon_core::game::cast::impact_event(false, events), Some(impact));
        assert_eq!(events[2], Some(0.93));
    }
}

/// OnAnimationEvent (0x00694EE0) loads at 9 and fires at 10.
#[test]
fn installed_archery_clips_mark_both_the_load_and_the_release() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut performer = Performer::new(AnimationNodeIndex::new(0), Default::default());
    for (tree, load, fire) in [("bow.anb", 0.57, 0.03), ("cbow.anb", 0.53, 0.13)] {
        let mut trees = TreeSet::default();
        trees.apply(APPLY, tree, None);
        assert_eq!(
            loaded_events(&install, &mut performer, &trees, 249)[1],
            Some(load),
            "{tree}"
        );
        assert_eq!(
            loaded_events(&install, &mut performer, &trees, 243)[2],
            Some(fire),
            "{tree}"
        );
    }
}
