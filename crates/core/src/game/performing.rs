//! A creature's acting as the exe decides it, with the host's clips and nodes left out: the rules the app's performer
//! (crates/paragon/src/scripting/performer.rs) applies to what it plays. Rows of the animation tables, times, weights,
//! the gates of the evade and the deathblow's follow-up, the walk-or-run tests, the band pass's distance and the idle
//! twitch's gates all take plain values; the app keeps the figure's nodes and the animation player and calls these.
//!
//! The rules were moved from the app as they were; each keeps the reading it was ported from.

mod clips;
mod layers;
mod lod;
mod movement;
mod reactions;
mod stance;
mod trees;

pub use clips::{
    BLEND_CODE_FIFTH, BLEND_CODE_TWENTIETH, CASTS, ClipCache, DEAD, DEATHBLOW_DEFAULT_CAST, DEATHS, DIE, PAUSE_ROW,
    TWITCHES, blend_length, death_chain_lengths, death_transition, disables_look_at, own_clip, row_transition,
    start_rows,
};
pub use layers::{
    OVERLAYS, fade_out_finished_animation, is_animation_active, layer_weight, layer_weight_fading,
    play_overlay_animation, script_command_play_overlay_animation,
};
pub use lod::{
    BandPassAsked, Candidate, ChunkOrigin, LayoutOrigin, LodManager, PassContext, band_distance,
    scene_fade_needs_write, update_origin,
};
pub use movement::{TRANSITIONS, run_flag, runs};
pub use reactions::{
    EVADE_V1, EVADE_V2, evade_allowed, evade_faces, evade_row, play_miss_evade_reaction, swing_hand_mask,
    waiting_commands, xorshift,
};
pub use stance::{
    DRAWS, QUICK_DRAW_ANIMATION, StanceStep, UNEQUIP_ROW, UPPER, as_asked_trees, combat_trees_asked_by,
    draw_or_sheathe_step, events_due, finished_animation_ends_stance, overlay_blocked, overlay_path_trees, overlay_row,
    sheathing_drawn, stance_already, stance_skipped, stance_step, weapon_state_wanted,
};
pub use trees::{
    COMBAT_TREES_REPLAY_BLEND, Tree, animation_tree_order, combat_trees_replay, drop_undrawn_blend_trees,
    due_blend_tree_changes, due_tree_orders, lent_tree_replay,
};

#[cfg(test)]
mod tests;
