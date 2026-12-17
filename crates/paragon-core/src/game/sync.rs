//! Sync abilities: two creatures held in one animation, the grabs and the overwhelms (read 2026-10-24 in the GOG exe
//! for the monsters' talents; DAOLib dev/ANIMATION.md, "Monsters' attack trees", has the clips). The scripts make each
//! one of two effects: the attacker's (`EFFECT_TYPE_GRABBING` 1029, `OVERWHELMING` 1043, put on itself at the ability's
//! first impact, its object 1 the victim, with `EFFECT_INTEGER_DONT_INTERPOLATE`) and the victim's (`GRABBED` 1028,
//! `OVERWHELMED` 1042, put on it at the next impact, its creator the attacker). The engine knows them as sync effects
//! by their ability's row in `syncabilityanimations` (m2da 101: Percentage, Distance, AngleATK, AngleTarg), shows each
//! as any effect with an animation is shown (ExecuteEffect's sub-action 51), and places the creature that shows one
//! next to its partner by the row: that placing is this file. Which effect is a sync effect, who its partner is, the
//! refusal of one that cannot play and what its start takes and its removal gives back are the effects'
//! ([`crate::game::effects::sync_pair`]). The attacker's clip's impacts are the ability's (`ability::effect_shown`,
//! `ability::animation_impact`). An effect's animation and priority are the effects' own (`EffectData::animation`, set
//! when the effect is made, and `effects::animation_priority`, 0x00A65380).

mod clip_placement;
mod deathblow;
mod effects;
mod playback;

#[cfg(test)]
mod tests;

pub use clip_placement::{ClipRequest, Placement, compute_clip_placement};
pub use deathblow::{
    DEATHBLOW_SLIDE_SHARE, DEATHBLOW_STAND_OFF, TABLE_DEATHBLOW_DEFAULT, TABLE_LARGE_CREATURES_BASE, deathblow_request,
};
pub use effects::{
    TABLE_SYNC_ABILITIES, TYPE_GRABBED, TYPE_GRABBING, TYPE_OVERWHELMED, TYPE_OVERWHELMING, creator_dwarf_offset,
    dont_interpolate, placement, play_effect_one_shot_placed, sync_death_shown, sync_effect_record, sync_effect_shown,
};
pub use playback::{
    PLACED_FADE_SHARE, PlacedPlay, apply_animation_placement, end_ms, placed_clip_fades, play_clip_once,
    play_clip_timed,
};
