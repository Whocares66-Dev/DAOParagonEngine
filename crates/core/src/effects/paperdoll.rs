//! The visual effects the paperdoll's figure wears, as `GUI::CopyEquipmentToPaperCreature` (0x007B8950) chooses them. The
//! paperdoll collects the hero's live visual effects (`VfxManager::CollectEffectsOfObject`), keeps those whose row of the
//! visual effects table has `ShowInPaperDoll` set (read by the column's lower-case hash, from table 8), names effect 10
//! (the fire crust) too when the figure's appearance (apr_base row) is 0x1C, and has the effects manager duplicate them onto
//! the figure (`VfxManager::DuplicateAttachedEffects`) when any remain. Effect 10 is only a name in the list that call
//! filters the hero's effects by: the figure wears a fire crust only where the hero holds one.

/// The appearance (apr_base row 28, "Corpse D") whose figure always gets the fire crust (0x007B8950's compare of the
/// paper creature's appearance word, `+0x58`, with 0x1C).
pub const FIRE_CRUST_APPEARANCE: i32 = 0x1C;
/// The visual effects row added for it (the vfx_base's "Damage - Fire Crust").
pub const FIRE_CRUST_ROW: i64 = 10;

/// The rows to start on the paperdoll's figure: `held` the hero's visual effects' rows in their order, kept where
/// `shown` says the row has ShowInPaperDoll, or is [`FIRE_CRUST_ROW`] for [`FIRE_CRUST_APPEARANCE`] (0x007B8950 appends
/// the row to the list `DuplicateAttachedEffects` copies the hero's attached effects by, so the figure's crust is the
/// hero's own). The exe copies only when the first collection of the hero's effects was not empty.
pub fn paperdoll_effect_rows(held: &[i64], shown: impl Fn(i64) -> bool, appearance: i32) -> Vec<i64> {
    if held.is_empty() {
        return Vec::new();
    }
    // The list the copy filters by (0x007B8B3F): the shown rows the loop pushes, then 10 at 0x007B8AF2 (not tested for
    // ShowInPaperdoll: it is only a name in the list, so the figure's crust is the hero's own, if it has one).
    held.iter()
        .copied()
        .filter(|&row| shown(row) || (appearance == FIRE_CRUST_APPEARANCE && row == FIRE_CRUST_ROW))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the effects the table marks for the paperdoll go onto the figure, in the hero's order (0x007B8950).
    #[test]
    fn only_marked_effects_are_copied() {
        let rows = paperdoll_effect_rows(&[3006, 1087, 55, 1087], |r| r == 1087, 1);
        assert_eq!(rows, vec![1087, 1087]);
    }

    /// The corpse appearance's fire crust is copied only where the hero holds one, whether or not the table marks it.
    #[test]
    fn the_corpse_figure_gets_the_fire_crust_only_when_the_hero_holds_it() {
        assert_eq!(paperdoll_effect_rows(&[1087], |_| true, 0x1C), vec![1087]);
        assert_eq!(paperdoll_effect_rows(&[1087, 10], |r| r == 1087, 0x1C), vec![1087, 10]);
        assert_eq!(paperdoll_effect_rows(&[1087, 10], |r| r == 1087, 1), vec![1087]);
        assert!(paperdoll_effect_rows(&[], |_| true, 0x1C).is_empty());
    }
}

#[cfg(test)]
mod gui_host_tests {

    /// GUI::CopyEquipmentToPaperCreature 0x007B8950: the row list DuplicateAttachedEffects copies the hero's attached effects by
    /// holds the ShowInPaperdoll rows and, for appearance 0x1C, row 10; the figure wears only what the hero holds.
    #[test]
    fn copy_equipment_to_paper_creature_0x007b8950() {
        use crate::paperdoll_effect_rows;
        assert_eq!(paperdoll_effect_rows(&[3006, 1087], |r| r == 1087, 1), vec![1087]);
        assert_eq!(paperdoll_effect_rows(&[1087], |_| true, 0x1C), vec![1087]);
        assert_eq!(paperdoll_effect_rows(&[1087, 10], |r| r == 1087, 0x1C), vec![1087, 10]);
        assert!(paperdoll_effect_rows(&[], |_| true, 0x1C).is_empty());
    }
}
