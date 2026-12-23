//! The visual effects the paperdoll's figure wears, as `GUI::CopyEquipmentToPaperCreature` (0x007B8950) chooses them.
//! The paperdoll collects the hero's live visual effects (`VfxManager::CollectEffectsOfObject`), keeps those whose row
//! of the visual effects table has `ShowInPaperDoll` set (read by the column's lower-case hash, from table 8), names
//! effect 10 (the fire crust) too when the figure's appearance (apr_base row) is 0x1C, and has the effects manager
//! duplicate them onto the figure (`VfxManager::DuplicateAttachedEffects`) when any remain. Effect 10 is only a name in
//! the list that call filters the hero's effects by: the figure wears a fire crust only where the hero holds one.

use super::EffectList;

/// The appearance (apr_base row 28, "Corpse D") whose figure always gets the fire crust (0x007B8950's compare of the
/// paper creature's appearance word, `+0x58`, with 0x1C).
pub(crate) const FIRE_CRUST_APPEARANCE: i32 = 0x1C;
/// The visual effects row added for it (the vfx_base's "Damage - Fire Crust").
pub(crate) const FIRE_CRUST_ROW: i64 = 10;

/// The object flag bits 0x007B8950 sets on the model of each effect it copied onto the figure: the `PUSH 0x3020` at
/// 0x007B8BCD to the model's slot +0x9C (`Object::SetFlagBits` 0x00549640),
/// [`crate::rendering::scene_object::PAUSE_ANIMATE`] (the copy animates on the real clock, so it plays on while the
/// game is paused under the paperdoll), [`crate::rendering::scene_object::VISIBLE`] and 0x1000, whatever the effect's
/// row says.
pub(crate) const PAPER_COPY_FLAGS: u32 = 0x3020;

/// The flag word of an effect's model once 0x007B8950 has copied it onto the figure: `flags` (its own, as its row left
/// it) with [`PAPER_COPY_FLAGS`] set (0x007B8BD2).
pub fn paper_copy_flags(flags: u32) -> u32 {
    let mut word = crate::rendering::scene_object::ObjectFlags(flags);
    word.set_flag_bits(PAPER_COPY_FLAGS);
    word.get_flags()
}

/// The time each emitter of a copy that is not a burst is presimulated: the 2.0 (float at 0x00AE1998) handed to the
/// emitter's slot +0x88 with 1 at 0x007B8CCF.
pub const PAPER_PRESIMULATE: f32 = 2.0;

/// What 0x007B8950 does to one emitter of an effect it copied onto the figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaperEmitter {
    /// Its node hidden (flag 0x200 set, 0x007B8C9E): it is not drawn on the figure.
    Hidden,
    /// Presimulated for the time given (slot +0x88, 0x007B8CCF).
    Presimulated(f32),
}

/// One emitter of a copy on the figure, by its emit type (the emitter's +0x414, the `CMP dword ptr [ESI + 0x414], 0x1`
/// at 0x007B8C7A; the word `ComputeSpawnCount` 0x0053EC80 reads at 0x0053EC9D): a burst emitter
/// ([`crate::rendering::visual_effect::clip::BURST_EMIT_TYPE`], one that spawns only when an event arms it) is hidden,
/// any other is presimulated [`PAPER_PRESIMULATE`] seconds (0x007B8C7A-0x007B8CCF). The emit type alone decides: the
/// compare at 0x007B8C7A is the loop's only test of the emitter, so one born on the owner's shapes is treated as any
/// other of its type.
pub fn paper_emitter(emit_type: u32) -> PaperEmitter {
    if emit_type == crate::rendering::visual_effect::clip::BURST_EMIT_TYPE {
        PaperEmitter::Hidden
    } else {
        PaperEmitter::Presimulated(PAPER_PRESIMULATE)
    }
}

/// The rows to start on the paperdoll's figure, in the order of the hero's [`EffectList::held_pictures`], kept where
/// `shown` says the row has ShowInPaperDoll, or is [`FIRE_CRUST_ROW`] for [`FIRE_CRUST_APPEARANCE`] (0x007B8950 appends
/// the row to the list `DuplicateAttachedEffects` copies the hero's attached effects by, so the figure's crust is the
/// hero's own). The exe copies only when the first collection of the hero's effects was not empty.
pub fn paperdoll_effect_rows(held: Option<&EffectList>, shown: impl Fn(i64) -> bool, appearance: i32) -> Vec<i64> {
    // The list the copy filters by (0x007B8B3F): the shown rows the loop pushes, then 10 at 0x007B8AF2 (not tested for
    // ShowInPaperdoll: it is only a name in the list, so the figure's crust is the hero's own, if it has one).
    held.into_iter()
        .flat_map(EffectList::held_pictures)
        .map(|(_, row)| i64::from(row))
        .filter(|&row| shown(row) || (appearance == FIRE_CRUST_APPEARANCE && row == FIRE_CRUST_ROW))
        .collect()
}

/// Built-in equipment property visual effect rows held on an equipped item (or its socketed runes):
/// preserves `DURATION_EQUIPPED` property visuals created by item/rune properties (e.g. Wintersbreath's
/// Cold VFX, elemental weapon/rune properties, Shale's crystals), while excluding script-added visuals
/// (`AddItemVisualEffect`, `DURATION_PERMANENT`) and transient creature state visuals (`STEALTH_ABILITY`,
/// `GHOST_ABILITY`).
pub fn item_builtin_vfx_rows(held: Option<&EffectList>) -> Vec<i64> {
    held.into_iter()
        .flat_map(|effects| effects.list.iter())
        .filter(|e| {
            e.duration_type == super::DURATION_EQUIPPED
                && e.ability != 0
                && e.ability != super::hand_items::STEALTH_ABILITY
                && e.ability != super::hand_items::GHOST_ABILITY
        })
        .filter_map(|e| e.shown_row().map(i64::from))
        .collect()
}

#[cfg(test)]
pub(crate) fn shown_effects(rows: &[i64]) -> EffectList {
    (1..)
        .zip(rows)
        .map(|(id, &row)| {
            let mut effect = super::EffectData {
                id,
                duration_type: super::DURATION_PERMANENT,
                visual: super::Visual::Made,
                ..Default::default()
            };
            effect
                .engine
                .set(super::visuals::VISUAL_ROW, i32::try_from(row).unwrap());
            effect
        })
        .collect()
}
