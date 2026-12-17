use crate::scripting::performer::clips::tree_clip;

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

/// OnAnimationEvent (0x00694EE0) loads at 9 and fires at 10. Neither
/// the bow nor the crossbow needs a substitute release halfway through Fire.
#[test]
fn installed_archery_clips_mark_both_the_load_and_the_release() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    for (tree, load, fire) in [("bow.anb", 0.57, 0.03), ("cbow.anb", 0.53, 0.13)] {
        let aim = install.anim_clip_in_tree(tree, 249).unwrap();
        let release = install.anim_clip_in_tree(tree, 243).unwrap();
        assert_eq!(super::cast_events(&install, &aim)[1], Some(load), "{tree}");
        assert_eq!(super::cast_events(&install, &release)[2], Some(fire), "{tree}");
    }
}
