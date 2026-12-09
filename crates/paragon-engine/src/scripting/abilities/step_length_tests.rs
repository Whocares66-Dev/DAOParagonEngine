use crate::scripting::performer::clips::tree_clip;

/// The arcane horror's own nodes (apr_base row 12, `c_arcanea_*.anb`), as `HasAnimation` (0x00694E70) asks each
/// tree of its set: Cast Area 247 and Cast Direct end 290, but not Cast Area end 291 nor Talent: Threaten 149 (its
/// taunt), which core's lookup would give the pause for.
#[test]
fn the_arcane_horrors_own_nodes() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let horror = crate::creature::trees::appearance_set(&install, 12, 1);
    assert!(tree_clip(&install, &horror, 247).is_some());
    assert!(tree_clip(&install, &horror, 290).is_some());
    assert!(!tree_clip(&install, &horror, 291).is_some());
    assert!(!tree_clip(&install, &horror, 149).is_some());
}
