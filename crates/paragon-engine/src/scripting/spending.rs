//! Two rules a remote command (or the interface) calls on the script world: using an item, and spending a level's
//! points as the level-up screen's confirm does. The rules are paragon-core's (`ability.rs`'s `use_item`,
//! `levelup.rs`'s `plan`); this is the host side, which gives them the install's tables and scripts and runs the events
//! a spending raises on the module.

use super::chargen::chargen_event_on;
use super::{ScriptCache, with_world_functions};
use paragon_core::gui::levelup::{Points, Spending, Step};
use paragon_core::world::World;

/// One use of an item ordered, as the quickbar's click does: the item's own ability (or `ability` where given) on
/// `target` (the user itself where none), as a `CommandUseAbility` carrying the item, put in place of what `caster` was
/// doing. The command is carried out by the use-ability system on the next frames: COMMAND_PENDING, the cast, the
/// impact, the stack spent (`ability_core`'s `RemoveItem`) and the cooldown set. Err says why it was refused at once;
/// Ok is the ability ordered.
pub fn use_item(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    caster: u32,
    item: u32,
    target: Option<u32>,
    ability: Option<i32>,
    point: Option<paragon_core::math::Vec3>,
) -> Result<i32, String> {
    with_world_functions(world, install, cache, talks, |f| {
        paragon_core::game::combat::ability::use_item(&mut f.game, caster, item, target, ability, point)
    })
}

/// What a level-up spending did.
#[derive(Clone, Debug)]
pub struct LevelUpReport {
    pub before: Points,
    pub after: Points,
    /// The events raised on the module between CHARGEN_START and CHARGEN_END: number and ints.
    pub events: Vec<Step>,
    /// The six attributes' totals (properties 1 to 6) after.
    pub attributes: Vec<(i32, f32)>,
}

/// A creature's points to spend (attribute, skill, talent and spell, specialization), for a caller that wants to show
/// them.
pub fn level_up_points(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    creature: u32,
) -> Points {
    with_world_functions(world, install, cache, talks, |f| {
        paragon_core::gui::levelup::points(&mut f.game, creature)
    })
}

/// Spends points as the level-up screen's confirm does (DAOLib dev/CHARGEN.md, "Level-up"): the spending is checked as
/// the movie checks it ([`paragon_core::gui::levelup::plan`]: the points of each kind, the attributes' maximum, and
/// each ability's "can learn" state in order) and refused whole, with the reason, where any part is not allowed; else
/// the events the engine raises are run at once on the module with the creature as object 0 (CHARGEN_START in level-up
/// mode, an ASSIGN_ATTRIBUTES for each attribute, an ASSIGN_ABILITIES for each ability and specialization,
/// CHARGEN_END), and `sys_chargen` applies them.
pub fn level_up(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    creature: u32,
    spend: &Spending,
) -> Result<LevelUpReport, String> {
    let (planned, before) = with_world_functions(world, install, cache, talks, |f| {
        (
            paragon_core::gui::levelup::plan(&mut f.game, creature, spend),
            paragon_core::gui::levelup::points(&mut f.game, creature),
        )
    });
    let steps = planned?;
    if steps.is_empty() {
        return Err("nothing to spend".into());
    }
    let mut run = |kind: i32, ints: Vec<i32>| {
        chargen_event_on(world, install, cache, talks, creature, kind, ints, Vec::new()).map(|_| ())
    };
    run(paragon_core::game_modes::chargen::CHARGEN_START, vec![1])?;
    for (kind, ints) in &steps {
        run(*kind, ints.clone()).map_err(|e| format!("{e} (after some of the events were applied)"))?;
    }
    run(paragon_core::gui::levelup::CHARGEN_END, vec![1, 1])?;
    let (after, attributes) = with_world_functions(world, install, cache, talks, |f| {
        let attributes = paragon_core::gui::levelup::ATTRIBUTES
            .map(|a| {
                (
                    a,
                    f.game
                        .world
                        .property(creature, a, paragon_core::world::properties::PropertyValue::Total),
                )
            })
            .collect();
        (paragon_core::gui::levelup::points(&mut f.game, creature), attributes)
    });
    let tag = world.get(creature).map(|o| o.tag.as_str());
    let level = world.property(creature, 15, paragon_core::world::properties::PropertyValue::Total);
    bevy::log::info!(
        tag,
        level,
        attributes = before.attribute - after.attribute,
        skills = before.skill - after.skill,
        talents = before.talent - after.talent,
        specializations = before.specialization - after.specialization,
        "level up applied"
    );
    Ok(LevelUpReport {
        before,
        after,
        events: steps,
        attributes,
    })
}
