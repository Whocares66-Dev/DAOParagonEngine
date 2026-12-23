//! Aiming an ability (#340), the app's side: the aim itself, its beginning, its end and its checks are core's
//! (`paragon_core::input::aim::CursorTarget`, kept in the world); here the player's order is given with the install's
//! tables and scripts, the pick under the cursor is handed to the aim's click, and the aim's mark is placed for the
//! renderer. Read in the GOG exe:
//!
//! - **The order** (`GameModeExplore::HandleMessage_PerformAbilityMessage` 0x00711B50, which a quickbar slot's click
//!   and its key both send: Quickbar.as `ActivateQuickslot` presses the slot): core's
//!   `handle_message_perform_ability_message` chooses the caster, the keyboard's target, the caster's attack target or
//!   the aim ([`perform_ability`]).
//! - **The click** (`PerformAbilityOnTargetUnderCursorMessage` 0x007116C0, the select button's release, bound in the
//!   valid-target context alone; input/clicks.rs): a portrait's creature (`GUITargetedPlayer` 0x00C35FF0) is used on if
//!   `valid_target` takes it, else nothing; otherwise the cursor object if taken; otherwise, where the pick met ground
//!   (the record, which an object never is), at its point with no target, a cone's point brought within its range of
//!   the caster. No ground record: the aim stays ([`perform_on_target_under_cursor`]).
//! - **Paused**: the mode's update runs paused as unpaused, so the aim, its mark and its click all work paused; the
//!   command waits in the queue.
//!
//! The area (`UpdateAim` 0x00710F80): the mark (`g_aimRing` 0x00C0679C, `AimRingEffect` 0x0070AB20) is placed by core's
//! `update_aim` from the aim's shape and the pick, and what is inside it (0x00710B90, core's `mark_aimed_area`; the
//! objects' +0x42E, which `UpdateGlow` lights, glow.rs) is marked ([`update_aim`]).
//!
//! Open on #169: BeginTargeting's option test (ClientOptions +0x614, which shows "Target Required" instead) taken as
//! off; the room's creature query taken as every
//! creature of the area within the radius and 5 m.

use crate::input::controls::UnderCursor;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::gui::explore_targeting::{CursorPick, Order, PerformAbility, handle_message_perform_ability_message};
use paragon_core::input::aim::Aim;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;

/// The aim's mark this frame (`UpdateAim`), for vfx.rs to draw: its row, where (the game's axes), the level direction
/// a cone points along, the model's scale, and which aim it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub row: i64,
    pub at: Vec3,
    pub direction: Option<Vec2>,
    pub scale: f32,
    pub generation: u32,
}

/// The mark, and what is inside the aimed area (+0x42E), for glow.rs.
#[derive(Resource, Default)]
pub struct AimArea {
    pub mark: Option<Mark>,
    pub inside: Vec<u32>,
}

/// The aim's systems, before what draws them (render/vfx/rings.rs `aim_ring`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AimSystems;

pub(crate) fn register(app: &mut App) {
    app.init_resource::<AimArea>().add_systems(
        Update,
        (
            perform_on_selected,
            aim_area.pipe(update_aim).run_if(
                |input: Option<Res<paragon_core::input::InputState>>, area: Res<AimArea>| {
                    input.is_some_and(|i| i.aim.aim().is_some()) || area.mark.is_some() || !area.inside.is_empty()
                },
            ),
        )
            .chain()
            .in_set(AimSystems)
            // The aim is the explore mode's update's (`GameModeExplore::Update` 0x00712F90), after the world pass
            // whose scripts ask for a target.
            .in_set(crate::frame::ModeUpdateSet),
    );
}

/// The player's order to use an ability (`PerformAbilityMessage`, 0x00711B50): core's
/// `handle_message_perform_ability_message` chooses, and this uses the ability, begins the aim, or tells the refusal.
/// `item` is the slot's item (`OBJECT_INVALID` for none); `force_self` whether input 0x2F `ForceSelfTarget` is
/// held now (`Input::IsDown`, 0x00711B50); `selected` the target the cycling messages selected (`g_selectedTarget`,
/// core's `ExploreInput::selected_target`).
pub fn perform_ability(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    ability: i32,
    caster: u32,
    item: u32,
    force_self: bool,
    selected: Option<u32>,
) {
    let performed = crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        handle_message_perform_ability_message(&mut f.game, ability, caster, item, force_self, selected)
    });
    let (choice, target_type) = match performed {
        PerformAbility::NoTargetType => return,
        PerformAbility::Refused(refusal) => {
            let why = refusal
                .reason
                .and_then(|r| talks.and_then(|t| t.string(r as u32)))
                .unwrap_or(refusal.why);
            info!("ability {ability}: {why}");
            return;
        }
        PerformAbility::Allowed { order, target_type } => (order, target_type),
    };
    match choice {
        Order::Use(target) => use_ability(world, install, cache, talks, ability, caster, item, target, None),
        Order::Begin => {
            let cell = |worksheet: i32, row: i32, column: &str| {
                install
                    .worksheet_cell(worksheet, row, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            };
            // In Gamepad mode, single-target (`AimShape::Creature`) abilities without a valid target refuse
            // quietly instead of entering PC mouse-cursor targeting mode (which otherwise traps the player in
            // targeting state and blocks `A` interaction). Do not call `notify_target_required()` here — that
            // emits BioWare's hot-pink PC debug text (`0x0070BA30`), not console UI feedback.
            let is_gamepad = world
                .ecs()
                .get_resource::<crate::input::controller::ControllerState>()
                .is_some_and(crate::input::controller::ControllerState::is_gamepad);
            if is_gamepad
                && paragon_core::input::aim::CursorTarget::ability_shape(&cell, ability)
                    == paragon_core::gui::explore_targeting::AimShape::Creature
            {
                info!("ability {ability}: Target Required (gamepad single-target)");
                return;
            }
            let ecs = world.ecs_mut();
            let mut state = bevy::ecs::system::SystemState::<(
                ResMut<paragon_core::gui::Interface>,
                ResMut<paragon_core::input::InputState>,
            )>::new(ecs);
            let (mut interface, mut input) = state.get_mut(ecs).expect("targeting resources");
            input
                .aim
                .begin_targeting(&mut interface, &cell, ability, caster, item, target_type);
            info!("aiming ability {ability}");
        }
        Order::Nothing => {}
    }
}

/// A pick of `target` at `point` for the aim: its ability used (`UseAbility` 0x00711680), or its script's event
/// delivered.
fn pick_for_aim(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    aim: &Aim,
    target: u32,
    point: Option<Vec3>,
) {
    match &aim.script {
        Some(request) => {
            request.deliver_target_event(world, target, point.map(ToCore::core));
            world.input_mut().aim.end();
        }
        None => use_ability(
            world,
            install,
            cache,
            talks,
            aim.ability,
            aim.caster,
            aim.item,
            target,
            point,
        ),
    }
}

/// Part of `PerformAbilityOnPlayerMessage` (0x00711940, a party member by id: a portrait's) and of
/// `PerformAbilityOnSelectedTargetMessage` (0x00711A00, `g_selectedTarget`), core's choice carried out: the aim picks
/// the object where `ValidTarget` takes it for the aim's target type (`GetAimTargetType`), as the click on it does
/// (0x007116C0): the ability used on it (its point the zero vector), or the script's event delivered with the object's
/// position. Nothing where no aim is up, or the object is not there or not taken.
pub fn perform_on_object(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
) {
    let target_type = world.input().aim.aim().map(|a| a.target_type);
    let picked = paragon_core::gui::explore_targeting::perform_ability_on_player_message(world, target_type, object);
    if let Some(picked) = picked
        && let Some(aim) = world.input().aim.aim().cloned()
    {
        pick_for_aim(world, install, cache, talks, &aim, picked, None);
    }
}

/// `PerformAbilityOnSelectedTargetMessage` from its key (0x00711A00).
fn perform_on_selected(
    mut commands: Commands,
    keys: Option<MessageReader<crate::input::KeyMessage>>,
    input: Option<Res<paragon_core::input::InputState>>,
    install: Option<Res<crate::world::level::Install>>,
    object_table: Option<Res<Objects>>,
) {
    let (Some(mut keys), Some(input), Some(_), Some(_)) = (keys, input, install, object_table) else {
        return;
    };
    let asked = keys.read().any(|m| {
        matches!(
            m,
            crate::input::KeyMessage::Other("PerformAbilityOnSelectedTargetMessage")
        )
    });
    if let (true, Some(id)) = (asked, input.explore.selected_target) {
        commands.queue(move |world: &mut World| {
            rules::with_scripts(world, |rules, install, cache, talks| {
                perform_on_object(rules, install, cache, talks, id);
            });
        });
    }
}

/// Part of `GameModeExplore::UseAbility` (0x00711680): core's `input::aim::use_ability` with the install's scripts and
/// data: the order given (`Orders::UseAbility` 0x007F6690, the item with it), on `target` or at `point`, and the aim
/// ended. The quickbar's and the aim's picks and the remote control's player orders call it.
pub(crate) fn use_ability(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    ability: i32,
    caster: u32,
    item: u32,
    target: u32,
    point: Option<Vec3>,
) {
    let order = crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::gui::explore_actions::game_mode_explore_use_ability(
            &mut f.game,
            ability,
            caster,
            item,
            target,
            point.core(),
        )
    });
    info!("use ability {ability} of {caster} at {target} {point:?}: {order:?}");
}

/// Where the aim's mark is placed (`UpdateAim` 0x00710F80): the cursor object's position (+0x120), else the ground
/// record's point (+0xD0), game axes.
fn pick_point(under: &UnderCursor, w: &paragon_core::world::World) -> Option<Vec3> {
    match *under {
        UnderCursor::Ground { at, .. } => Some(at),
        UnderCursor::Object(id) => w.place(id).map(|o| o.position.glam()),
        UnderCursor::Nothing => None,
    }
}

/// Part of `PerformAbilityOnTargetUnderCursorMessage` (0x007116C0): core's choice
/// (`perform_ability_on_target_under_cursor_message`) of what is under the cursor, a portrait's creature (`portrait`,
/// `GUITargetedPlayer`) first, carried out.
pub fn perform_on_target_under_cursor(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    under: &UnderCursor,
    portrait: Option<u32>,
) {
    let w = &*world;
    let Some(aim) = w.input().aim.aim() else {
        return;
    };
    let portrait = portrait.filter(|id| w.get(*id).is_some());
    let picked = paragon_core::gui::explore_targeting::perform_ability_on_target_under_cursor_message(
        w,
        aim.target_type,
        aim.shape,
        aim.caster,
        aim.reach,
        portrait,
        under.object(),
        under.ground().map(|(at, _)| at.core()),
    );
    let (target, point) = match picked {
        Some(CursorPick::Object(id)) => (id, None),
        Some(CursorPick::Point(p)) => (OBJECT_INVALID, Some(p.glam())),
        None => return,
    };
    let aim = aim.clone();
    pick_for_aim(world, install, cache, talks, &aim, target, point);
}

/// Part of `UpdateAim` (0x00710F80) and of `MarkAimedArea` (0x00710B90): the host's inputs to core's `update_aim` and
/// `mark_aimed_area`, the mark and what is inside the area read from them ([`update_aim`] keeps them).
fn aim_area(
    world: &World,
    install: Res<crate::world::level::Install>,
    under: Res<UnderCursor>,
    ground: Option<Res<crate::movement::ground::Ground>>,
) -> (Option<Mark>, Vec<u32>) {
    let w = rules::rules(world);
    // The tables a creature's personal space is read from (core's `per_space_of`, slot 0x9C).
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    let (mark, inside) = w
        .input()
        .aim
        .aim()
        .and_then(|aim| {
            let good =
                paragon_core::gui::explore_targeting::aim_good(w, aim.target_type, under.object(), pointed(&under));
            let me = w.place(paragon_core::game::party::selection::controlled(w.party_state()))?;
            let at = pick_point(&under, w).unwrap_or_default();
            let reach = (aim.ability != 0).then_some(aim.reach);
            let placed =
                paragon_core::gui::explore_targeting::update_aim(good, aim.shape, at.core(), me.position, reach)?;
            let mark = Mark {
                row: placed.row,
                at: placed.centre.glam(),
                direction: placed.direction.map(|d| Vec2::new(d.x, d.y)),
                scale: aim.scale,
                generation: aim.generation,
            };
            // MarkAimedArea (0x00710B90) skips the creature query when the centre has no room.
            let query = ground
                .as_deref()
                .and_then(|g| g.room_at(mark.at.to_array()).map(|room| g.seen_from(room)));
            let aimed = paragon_core::gui::explore_targeting::AimedArea {
                shape: aim.shape,
                size: aim.size,
                length: aim.length,
                centre: mark.at.core(),
                direction: placed.direction.unwrap_or_default(),
            };
            let inside = paragon_core::gui::explore_targeting::mark_aimed_area(w, good, &aimed, query, &data);
            Some((mark, inside))
        })
        .unzip();
    (mark, inside.unwrap_or_default())
}

/// The aim's mark and what is inside its area kept for the renderer and the glow, each where it changed.
fn update_aim(In((mark, inside)): In<(Option<Mark>, Vec<u32>)>, mut area: ResMut<AimArea>) {
    if area.mark != mark {
        area.mark = mark;
    }
    if area.inside != inside {
        area.inside = inside;
    }
}

/// The cursor's name while aiming (core's `aim_cursor_name`, 0x0070F600), from what the pick answered.
pub fn cursor_name(w: &paragon_core::world::World, aim: &Aim, under: &UnderCursor, pressed: bool) -> String {
    paragon_core::gui::explore_targeting::aim_cursor_name(w, aim.shape, aim.target_type, pointed(under), pressed)
}

/// What the pick answered, as core's aim rules read it.
pub(crate) fn pointed(under: &UnderCursor) -> paragon_core::gui::explore_targeting::Pointed {
    use paragon_core::gui::explore_targeting::Pointed;
    match *under {
        UnderCursor::Nothing => Pointed::Nothing,
        UnderCursor::Object(id) => Pointed::Object(id),
        UnderCursor::Ground { walkable, .. } => Pointed::Ground { walkable },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::ScriptCache;
    use crate::world::level::Install;
    use paragon_core::game::combat::ability::TARGET_GROUND;
    use paragon_core::scripting::commands::names::{ENABLEV_EVENT, GET_LOCAL_INT, REQUEST_TARGET, SET_LOCAL_INT};
    use paragon_core::scripting::machine::{Machine, Op, Pair, Script};
    use paragon_core::scripting::value::Value::{Float, Int, Object, String as Text};
    use paragon_core::world::state::object::ObjectType;
    use std::sync::Arc;

    fn ground_pick(event: i32, enabled: bool) -> [i32; 2] {
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let [receiver, listener] = ["receiver", "listener"].map(|name| {
            let id = w.add(ObjectType::Creature, name, name, w.module(), Default::default());
            w.script_state_mut(id).unwrap().locals.ints.declare("seen".into(), 0);
            id
        });
        w.script_state_mut(listener).unwrap().script = "report".into();
        w.listen(receiver, listener, event);
        // Each handler records one more than the receiver has recorded so far.
        let seen = || Op::Const(Text("seen".into()));
        let cache = ScriptCache::holding(Script::assemble(
            "report",
            vec![
                seen(),
                Op::Const(Object(receiver)),
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
                Op::Const(Int(1)),
                Op::Add(Pair::IntInt),
                seen(),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let install = crate::test_support::empty_install();
        w.ecs_mut().insert_resource(Install(install.clone()));
        w.ecs_mut().insert_resource(cache.clone());
        crate::scripting::refresh_script_host_now(w.ecs_mut());

        let request = Arc::new(Script::assemble(
            "request",
            vec![
                Op::Const(Int(event)),
                Op::Const(Int(enabled.into())),
                Op::SelfObject,
                Op::Action {
                    command: ENABLEV_EVENT,
                    args: 3,
                },
                Op::Const(Text("report".into())),
                Op::SelfObject,
                Op::Const(Int(event)),
                Op::Const(Float(0.0)),
                Op::Const(Float(1.0)),
                Op::Const(Int(TARGET_GROUND)),
                Op::Action {
                    command: REQUEST_TARGET,
                    args: 6,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = receiver;
        crate::scripting::with_world_functions(&mut w, &install, &cache, None, |f| machine.run(&request, f)).unwrap();
        assert!(w.input().aim.aim().is_some());
        let ground = UnderCursor::Ground {
            at: Vec3::X,
            walkable: true,
            can_move: true,
        };
        perform_on_target_under_cursor(&mut w, &install, &cache, None, &ground, None);
        assert!(w.input().aim.aim().is_none());
        [receiver, listener].map(|id| *w.script_state(id).unwrap().locals.ints.get("seen").unwrap())
    }

    #[test]
    fn ground_pick_respects_disabled_events_and_notifies_receiver_before_listener() {
        for (event, enabled, seen) in [(1001, false, [0, 0]), (3, true, [1, 2])] {
            assert_eq!(ground_pick(event, enabled), seen, "event {event}");
        }
    }

    #[test]
    fn gamepad_single_target_ability_refuses_quietly_without_entering_aim_or_debug_floaty() {
        use crate::input::controller::ControllerState;
        use paragon_core::gui::controller::InputDeviceMode;
        use paragon_core::scripting::value::OBJECT_INVALID;

        let install = crate::test_support::empty_install();
        let cache = crate::scripting::ScriptCache::default();
        let mut w = paragon_core::world::World::default();
        let hero = w.hero();
        let mut ctrl = ControllerState::default();
        ctrl.mode = InputDeviceMode::Gamepad;
        w.ecs_mut().insert_resource(ctrl);
        let ability_id = 99_001;
        let shape = paragon_core::input::aim::CursorTarget::ability_shape(&|_, _, _| None, ability_id);
        assert_eq!(shape, paragon_core::gui::explore_targeting::AimShape::Creature);
        // Calling `perform_ability` in Gamepad mode with no target must neither enter PC aim mode nor emit the
        // hot-pink PC debug "Target Required" center-screen floaty.
        perform_ability(
            &mut w,
            &install,
            &cache,
            None,
            ability_id,
            hero,
            OBJECT_INVALID,
            false,
            None,
        );
        assert!(w.input().aim.aim().is_none());
        assert!(w.interface().floaties.is_empty());
    }
}
