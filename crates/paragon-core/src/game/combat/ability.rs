//! The use-ability command, the scripts' side (milestone S5; DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2,
//! and dev/TURN_BASED.md, "A command's timed phases"). One `CommandUseAbility` (582, `COMMAND_TYPE_USE_ABILITY` 25) is
//! one use: the engine checks the caster may use it ([`can_use`](crate::game::items::can_use), the step at
//! `0x00743F50`), walks into its range and turns, runs `EVENT_TYPE_COMMAND_PENDING` at once on the caster's own script
//! ([`ability_pending`]; `rules_core` hands it to `ability_core`, which answers with `SetCommandResult`), conjures,
//! runs `EVENT_TYPE_ABILITY_CAST_START` at once on `ability_core` ([`cast_start`]; the scripts take the cost there),
//! plays the cast, and at its impact queues `EVENT_TYPE_ABILITY_CAST_IMPACT` to the caster with the script
//! `ability_core` ([`cast_impact`]), which runs the spell's own script. An ability with a projectile sends
//! `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED` at the launch ([`projectile_launched`]; `ability_core` sets the cooldown
//! there) and its impact comes when the projectile arrives ([`Flight::seconds_to`]). The cost and the cooldown are the
//! scripts', never set here. The host walks, turns, plays the clips and times the phases; the rows and events are made
//! here.

mod conjure;
mod dispatch;
mod flight;
mod item_use;
mod row;
mod targeting;

pub use conjure::{
    conjure_disabled, conjure_effect_ms, conjure_first_run, conjure_seconds, conjure_speed, disabled_mask,
};
pub use dispatch::{
    ABILITY_CAST_IMPACT, ABILITY_CAST_START, ABILITY_CORE, ANIMATION_EVENT_ABILITY_IMPACT, PROJECTILE_LAUNCHED,
    ability_pending, animation_impact, cast_impact, cast_start, effect_shown, launch_record, projectile_launched,
    queue_ability_cast_impact, reset_cast_record,
};
pub use flight::{Flight, TABLE_PROJECTILES};
pub(crate) use item_use::find_instance_for;
pub use item_use::{
    ITEM_TYPE, check_use_why, find_ability_item, find_instance, get_ability_gui_info, item_for_use, usable, use_item,
};
pub use row::{AbilityRow, MAX_RANGE};
pub use targeting::{
    TARGET_AREA_OF_EFFECT, TARGET_BODY, TARGET_FOLLOWER_VS_FOLLOWER, TARGET_FRIENDLY, TARGET_GROUND, TARGET_HOSTILE,
    TARGET_PLACEABLE, TARGET_SELF, UseMoves, ability_stance, approach_kind, queue_aim_fire_if_seen, target_valid,
    turn_kind, use_moves, use_target,
};

/// script.ldf's `COMMAND_RESULT_SUCCESS`, what `ability_core` answers COMMAND_PENDING with when the ability may go on.
pub const RESULT_SUCCESS: i32 = 1;

/// script.ldf's `COMMAND_FAILED_DISABLED` (−8): the caster may not use abilities of the type.
pub const DISABLED: i32 = -8;
/// The conjure's answer where its object is not a creature (`CSSubActionHandler::Conjure` 0x007A66A0 returns -3 at
/// 0x007A66B4).
pub const NOT_A_CREATURE: i32 = -3;
