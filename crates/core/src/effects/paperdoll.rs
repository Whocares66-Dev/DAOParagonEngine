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

/// The object flag bits 0x007B8950 sets on the model of each effect it copied onto the figure: the `PUSH 0x3020` at
/// 0x007B8BCD to the model's slot +0x9C (`Object::SetFlagBits` 0x00549640), [`crate::scene_object::PAUSE_ANIMATE`]
/// (the copy animates on the real clock, so it plays on while the game is paused under the paperdoll),
/// [`crate::scene_object::VISIBLE`] and 0x1000, whatever the effect's row says.
pub const PAPER_COPY_FLAGS: u32 = 0x3020;

/// The flag word of an effect's model once 0x007B8950 has copied it onto the figure: `flags` (its own, as its row left
/// it) with [`PAPER_COPY_FLAGS`] set (0x007B8BD2).
pub fn paper_copy_flags(flags: u32) -> u32 {
    let mut word = crate::scene_object::ObjectFlags(flags);
    word.set_flag_bits(PAPER_COPY_FLAGS);
    word.get_flags()
}

/// The attachment kind of an emitter born on the owner's physics shapes, which 0x007B8950 hides on the figure: the
/// `CMP dword ptr [ESI + 0x414], 0x1` at 0x007B8C7A.
pub const PAPER_HIDDEN_ATTACHMENT: u32 = 1;
/// The time each other emitter of a copy is presimulated: the 2.0 (float at 0x00AE1998) handed to the emitter's slot
/// +0x88 with 1 at 0x007B8CCF.
pub const PAPER_PRESIMULATE: f32 = 2.0;

/// What 0x007B8950 does to one emitter of an effect it copied onto the figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaperEmitter {
    /// Its node hidden (flag 0x200 set, 0x007B8C9E): it is not drawn on the figure.
    Hidden,
    /// Presimulated for the time given (slot +0x88, 0x007B8CCF).
    Presimulated(f32),
}

/// One emitter of a copy on the figure, by its attachment kind (`None` for an emitter with none, the exe's 0): hidden
/// when born on the owner's physics shapes ([`PAPER_HIDDEN_ATTACHMENT`]), else presimulated [`PAPER_PRESIMULATE`]
/// seconds (0x007B8C7A-0x007B8CCF).
pub fn paper_emitter(attachment: Option<u32>) -> PaperEmitter {
    if attachment == Some(PAPER_HIDDEN_ATTACHMENT) {
        PaperEmitter::Hidden
    } else {
        PaperEmitter::Presimulated(PAPER_PRESIMULATE)
    }
}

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
    use crate::scene_object::{PAUSE_ANIMATE, SHOWN, VISIBLE};

    /// 0x007B89D5-0x007B89EA: a hero with no effects gives the figure none, not even the crust for its appearance.
    #[test]
    fn a_hero_without_effects_gives_the_figure_none() {
        assert!(paperdoll_effect_rows(&[], |_| true, FIRE_CRUST_APPEARANCE).is_empty());
        assert!(paperdoll_effect_rows(&[], |_| true, 1).is_empty());
    }

    /// 0x007B8A9F: only the rows the table marks ShowInPaperdoll are copied, in the hero's order, repeats kept.
    #[test]
    fn only_marked_rows_are_copied_in_the_heros_order() {
        let rows = paperdoll_effect_rows(&[3006, 1087, 55, 1087, 7], |r| r == 1087 || r == 7, 1);
        assert_eq!(rows, vec![1087, 1087, 7]);
    }

    /// 0x007B8AE2-0x007B8AFA: for appearance 0x1C the fire crust row is in the list though the table does not mark it.
    #[test]
    fn the_crust_appearance_names_the_fire_crust_unmarked() {
        let rows = paperdoll_effect_rows(&[1087, FIRE_CRUST_ROW], |r| r == 1087, FIRE_CRUST_APPEARANCE);
        assert_eq!(rows, vec![1087, FIRE_CRUST_ROW]);
    }

    /// Any other appearance leaves an unmarked fire crust off the figure.
    #[test]
    fn another_appearance_leaves_an_unmarked_crust_off() {
        let other = FIRE_CRUST_APPEARANCE + 1;
        assert_eq!(
            paperdoll_effect_rows(&[1087, FIRE_CRUST_ROW], |r| r == 1087, other),
            vec![1087]
        );
        assert_eq!(
            paperdoll_effect_rows(&[1087, FIRE_CRUST_ROW], |r| r == 1087, 1),
            vec![1087]
        );
    }

    /// 0x007B8B3F: the figure wears only what the hero holds: the crust row is only a name in the list, so a hero without
    /// a crust gives the crust figure none.
    #[test]
    fn the_crust_is_copied_only_when_the_hero_holds_it() {
        assert_eq!(
            paperdoll_effect_rows(&[1087], |_| true, FIRE_CRUST_APPEARANCE),
            vec![1087]
        );
        assert!(paperdoll_effect_rows(&[55], |_| false, FIRE_CRUST_APPEARANCE).is_empty());
    }

    /// A marked fire crust is copied for any appearance, as any other marked row.
    #[test]
    fn a_marked_crust_is_copied_for_any_appearance() {
        assert_eq!(
            paperdoll_effect_rows(&[FIRE_CRUST_ROW], |_| true, 1),
            vec![FIRE_CRUST_ROW]
        );
    }

    /// 0x007B8AFF-0x007B8B14: with no row in the list nothing is copied.
    #[test]
    fn an_empty_list_copies_nothing() {
        assert!(paperdoll_effect_rows(&[3006, 55, FIRE_CRUST_ROW], |_| false, 1).is_empty());
    }

    /// 0x007B8BD2: each copy's model is given 0x3020 by SetFlagBits: PauseAnimate and Visible among them, its own bits
    /// kept.
    #[test]
    fn the_copy_is_flagged_to_play_on_the_real_clock() {
        let none = paper_copy_flags(0);
        assert_eq!(none, PAPER_COPY_FLAGS);
        assert_ne!(none & PAUSE_ANIMATE, 0);
        assert_ne!(none & VISIBLE, 0);
        assert_eq!(paper_copy_flags(SHOWN), SHOWN | PAPER_COPY_FLAGS);
        assert_eq!(paper_copy_flags(PAPER_COPY_FLAGS), PAPER_COPY_FLAGS);
    }

    /// 0x007B8C7A-0x007B8CAE: an emitter born on the owner's physics shapes is hidden on the figure.
    #[test]
    fn an_emitter_on_the_physics_shapes_is_hidden() {
        assert_eq!(paper_emitter(Some(PAPER_HIDDEN_ATTACHMENT)), PaperEmitter::Hidden);
    }

    /// 0x007B8CBB-0x007B8CCF: every other emitter, one with no attachment too, is presimulated 2 s.
    #[test]
    fn every_other_emitter_is_presimulated() {
        assert_eq!(paper_emitter(None), PaperEmitter::Presimulated(PAPER_PRESIMULATE));
        assert_eq!(paper_emitter(Some(0)), PaperEmitter::Presimulated(PAPER_PRESIMULATE));
        assert_eq!(paper_emitter(Some(4)), PaperEmitter::Presimulated(PAPER_PRESIMULATE));
        assert_eq!(PAPER_PRESIMULATE, 2.0);
    }
}
