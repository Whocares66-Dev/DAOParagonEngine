//! The visual effects the paperdoll's figure wears, as `GUI::CopyEquipmentToPaperCreature` (0x007B8950) chooses them. The
//! paperdoll collects the hero's live visual effects (`VfxManager::CollectEffectsOfObject`), keeps those whose row of the
//! visual effects table has `ShowInPaperDoll` set (read by the column's lower-case hash, from table 8), adds effect 10
//! (the fire crust) when the figure's appearance (apr_base row) is 0x1C, and has the effects manager duplicate them onto
//! the figure (`VfxManager::DuplicateAttachedEffects`) when any remain.

/// The appearance (apr_base row 28, "Corpse D") whose figure always gets the fire crust (0x007B8950's compare of the
/// paper creature's appearance word, `+0x58`, with 0x1C).
pub const FIRE_CRUST_APPEARANCE: i32 = 0x1C;
/// The visual effects row added for it (the vfx_base's "Damage - Fire Crust").
pub const FIRE_CRUST_ROW: i64 = 10;

/// The rows to start on the paperdoll's figure: `held` the hero's visual effects' rows in their order, kept where
/// `shown` says the row has ShowInPaperDoll; then [`FIRE_CRUST_ROW`] for [`FIRE_CRUST_APPEARANCE`]. The exe copies only
/// when the first collection of the hero's effects was not empty, so a hero with no visual effect gives none, the fire
/// crust included.
pub fn paperdoll_effect_rows(held: &[i64], shown: impl Fn(i64) -> bool, appearance: i32) -> Vec<i64> {
    if held.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<i64> = held.iter().copied().filter(|&row| shown(row)).collect();
    if appearance == FIRE_CRUST_APPEARANCE {
        rows.push(FIRE_CRUST_ROW);
    }
    rows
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

    /// The corpse appearance's fire crust is added after the copied ones, and only when the hero holds an effect.
    #[test]
    fn the_corpse_figure_gets_the_fire_crust_when_the_hero_has_effects() {
        assert_eq!(paperdoll_effect_rows(&[1087], |_| true, 0x1C), vec![1087, 10]);
        assert!(paperdoll_effect_rows(&[], |_| true, 0x1C).is_empty());
    }
}
