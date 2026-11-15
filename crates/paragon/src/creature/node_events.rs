//! A clip's events that hide and show a node of the creature's model (#353), its "VFXInstant" event (38) and its "GameSpeed"
//! event (33: a deathblow's slow motion, core's `time_scale`).
//!
//! `CCCreature::OnHideShowNodeEvent` (0x006A05C0), run for the clip events 0x27 (hide) and 0x28 (show): the event's text
//! names a node of the creature's model; it is looked up in the model's node tree, and its renderable flag 0x400 ("hidden")
//! is set (0x27) or cleared (0x28); where the flag changed the node's Umbra occlusion properties are synced. A name the model
//! has no node of does nothing. The flag is its own bit, apart from the level of detail's: a node hidden by an event and
//! shown again is still hidden if its level of detail is not the one drawn ([`ModelLods::shows`]).
//!
//! Inferred, not read: the node tree's lookup (vtable slot 0x70) is taken to be case-insensitive, as the clips' own node
//! names are (anim.rs `target_of`).

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use bevy::prelude::*;
use daolib_sys::ClipEvent;

/// The clip event ids (events.gda): hide a node, show a node.
pub const HIDE_NODE: u32 = 0x27;
pub const SHOW_NODE: u32 = 0x28;
/// "VFXInstant" (events.gda 38): a visual effect played once, its row the event's text.
pub const VFX_INSTANT: u32 = 0x26;
/// "DeathblowDamage" (events.gda 30): the blood of a deathblow, its text the visual effects row (`OnAnimEventDeathblowDamage` 0x006A62F0, case 0x1E of `CCCreature::OnAnimationEvent` 0x006C0BF0, its switch at 0x006C0C3E, the call at 0x006C0CA5).
pub const DEATHBLOW_DAMAGE: u32 = 0x1E;
/// "Decapitate" (events.gda 28): the creature's appearance byte +0x5D set (`CCCreature::OnDecapitateEvent` 0x006AAC20, case 0x1C of
/// `CCCreature::OnAnimationEvent` 0x006C0BF0). The head parts' visibility it then updates (`CAppearance::UpdateHeadPartVisibility`
/// 0x006A6B90) is [`update_head_part_visibility`].
pub const DECAPITATE: u32 = 0x1C;
/// The decapitation's blood (events.gda 29): `CCCreature::OnAnimEventDecapitateVFX` 0x006A5C10, case 0x1D of
/// `CCCreature::OnAnimationEvent` 0x006C0BF0 (its switch at 0x006C0C3E; the byte table at 0x006C0DB0 gives index 7, the jump to 0x006C0C8C, the call at
/// 0x006C0C8D).
pub const DECAPITATE_VFX: u32 = 0x1D;
/// "GameSpeed" (events.gda 33): the game's time scale, the event's text (`CCObject::OnAnimEventGameSpeed` 0x00696D20).
pub const GAME_SPEED: u32 = 0x21;
/// The controller turned back on (events.gda 36): `CCCreature::EnableControllerCollision` 0x006A0E10, case 0x24 of
/// `CCCreature::OnAnimationEvent` 0x006C0BF0 (the CALL at 0x006C0CCF).
pub const CONTROLLER_ON: u32 = paragon_core::movement::CONTROLLER_ON_EVENT;

/// A clip's event 0x27 or 0x28, reached: the node of `entity`'s figure it names is hidden or shown.
#[derive(Message, Clone, Debug)]
pub struct HideShowNode {
    pub entity: Entity,
    pub show: bool,
    pub node: String,
}

/// A clip's event 33 reached on `entity`, with its text.
#[derive(Message, Clone, Debug)]
pub struct GameSpeed {
    pub entity: Entity,
    pub text: String,
}

/// A clip's event 30 reached on `entity`, with its text.
#[derive(Message, Clone, Debug)]
pub struct DeathblowDamage {
    pub entity: Entity,
    pub text: String,
}

/// A clip's attach-point event (events.gda 34, the victim's end of a pair, and 37, the attacker's: `CCCreature::OnAttachPointEvent`
/// 0x0069E5B0, reached from `OnAnimationEvent` 0x006C0BF0's jump table) reached on `entity`, its text the rate the sync-align walks
/// the root at.
#[derive(Message, Clone, Debug)]
pub struct AttachPoint {
    pub entity: Entity,
    pub kind: i32,
    pub text: String,
}

/// A clip's event 28 reached on `entity`.
#[derive(Message, Clone, Debug)]
pub struct Decapitate {
    pub entity: Entity,
}

/// A clip's event 29 reached on `entity`.
#[derive(Message, Clone, Debug)]
pub struct DecapitateVfx {
    pub entity: Entity,
}

/// A clip's event 36 reached on `entity`.
#[derive(Message, Clone, Debug)]
pub struct ControllerOn {
    pub entity: Entity,
}

/// A clip's event 38 reached on `entity`, with its text.
#[derive(Message, Clone, Debug)]
pub struct VfxInstant {
    pub entity: Entity,
    pub text: String,
}

pub struct NodeEventsPlugin;

impl Plugin for NodeEventsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<HideShowNode>()
            .add_message::<VfxInstant>()
            .add_message::<DeathblowDamage>()
            .add_message::<Decapitate>()
            .add_message::<DecapitateVfx>()
            .add_message::<AttachPoint>()
            .add_message::<GameSpeed>()
            .add_message::<ControllerOn>()
            // `CCObject::DispatchAnimationEvents` (0x0069A600) is the client pass's (slot 0x160, before `UpdateMovement`), which
            // `GameModeController::Update` (0x00641F90) runs before `World_Update`: the events the animation raised since the
            // last dispatch (last frame's PostUpdate here) are handed out before the movement controller and the world's pass.
            .add_systems(
                Update,
                (
                    hide_show_nodes,
                    vfx_instants,
                    deathblow_damages,
                    decapitates,
                    decapitate_vfxs,
                    game_speeds,
                    attach_points,
                    controller_ons,
                )
                    .before(crate::creature::update_gate::UpdateGateSet)
                    .before(crate::scripting::run_scripts)
                    .in_set(crate::frame::ClipEventSet),
            );
    }
}

/// The clip's events `CCCreature::OnAnimationEvent` (0x006C0BF0) hands to a handler of this module, put into the Bevy clip:
/// its switch (0x006C0C3E, on the id less one through the byte table at 0x006C0DB0) is Paragon's readers of each id, here
/// and in the modules that own the others (the swing's 1 and 2, the equip's 3 to 6, the ability's 7, the stage's 8, the
/// controller off 0x23, timed by scripting/death.rs). After the switch every event goes to `PlayAnimationEventSound`
/// (0x006B6290, audio/creature_sound.rs) and to the movement controller (0x006A05B0, movement/transition.rs), and one no case
/// took to `CCObject::OnAnimationEvent` (0x00694EE0, the CALL at 0x006C0D2E): the two switches share no id, so each id has
/// one reader. The answer in AL is dropped by the one caller (`CCObject::DispatchAnimationEvents` 0x0069A600).
///
/// Left to their handlers' own ports, which have no Rust yet: 0x15 (`OnAnimEventWeaponBlocked` 0x006A5B70, the CALL at
/// 0x006C0C9D: the blocked weapon's visual effect), 0x1F (`OnDeathblowAttackEvent` 0x006AABB0, at 0x006C0CAF: the creature's
/// deathblow attack row played) and 0x20 (`OnAnimEventDeathblowDieMerge` 0x006BFC80, at 0x006C0CB7: its killer's death row
/// played). No clip event of those ids is raised here.
pub fn add_events(events: &[ClipEvent], clip: &mut AnimationClip) {
    for e in events.iter().filter(|e| e.id == CONTROLLER_ON) {
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(ControllerOn { entity });
        });
    }
    for e in events.iter().filter(|e| e.id == HIDE_NODE || e.id == SHOW_NODE) {
        let (show, node) = (e.id == SHOW_NODE, e.text.trim().to_owned());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(HideShowNode {
                entity,
                show,
                node: node.clone(),
            });
        });
    }
    for e in events.iter().filter(|e| e.id == GAME_SPEED) {
        let text = e.text.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(GameSpeed {
                entity,
                text: text.clone(),
            });
        });
    }
    for e in events.iter().filter(|e| e.id == DEATHBLOW_DAMAGE) {
        let text = e.text.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(DeathblowDamage {
                entity,
                text: text.clone(),
            });
        });
    }
    for e in events.iter().filter(|e| {
        e.id == paragon_core::animation::sync_align::ATTACKER_ATTACH_EVENT as u32
            || e.id == paragon_core::animation::sync_align::VICTIM_ATTACH_EVENT as u32
    }) {
        let (kind, text) = (e.id as i32, e.text.clone());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(AttachPoint {
                entity,
                kind,
                text: text.clone(),
            });
        });
    }
    for e in events.iter().filter(|e| e.id == DECAPITATE) {
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(Decapitate { entity });
        });
    }
    for e in events.iter().filter(|e| e.id == DECAPITATE_VFX) {
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(DecapitateVfx { entity });
        });
    }
    for e in events.iter().filter(|e| e.id == VFX_INSTANT) {
        let text = e.text.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(VfxInstant {
                entity,
                text: text.clone(),
            });
        });
    }
}

/// Each event 38 handed to its object (`CCObject::OnAnimEventVFXInstant` 0x00696DE0, `Functions::anim_event_vfx_instant`): the
/// model's level of detail is the one its band draws (`Lod::IsModelLevelAtMost2`); the effect goes to the world's instant
/// visuals, which render/vfx plays.
fn vfx_instants(
    mut events: MessageReader<VfxInstant>,
    install: Option<Res<crate::world::level::Install>>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let (Some(install), Some(mut world)) = (install, world) else {
        events.clear();
        return;
    };
    for event in events.read() {
        let Ok(object) = objects.get(event.entity).map(|o| o.0) else {
            continue;
        };
        let lod = paragon_core::model_node::lod_of_band(paragon_core::band(&world.0, object));
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            f.anim_event_vfx_instant(object, &event.text, lod <= 2)
        });
    }
}

/// Each event 30 handed to its creature (`CCCreature::OnAnimEventDeathblowDamage` 0x006A62F0,
/// `Functions::on_anim_event_deathblow_damage`): the blood effect of a deathblow, played once by render/vfx.
fn deathblow_damages(
    mut events: MessageReader<DeathblowDamage>,
    install: Option<Res<crate::world::level::Install>>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let (Some(install), Some(mut world)) = (install, world) else {
        events.clear();
        return;
    };
    for event in events.read() {
        let Ok(object) = objects.get(event.entity).map(|o| o.0) else {
            continue;
        };
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            paragon_core::on_anim_event_deathblow_damage(f, object, &event.text)
        });
    }
}

/// Each event 29 handed to its creature (`CCCreature::OnAnimEventDecapitateVFX` 0x006A5C10, `paragon_core::on_anim_event_decapitate_vfx`):
/// the blood of a decapitation placed on it, played once by render/vfx.
fn decapitate_vfxs(
    mut events: MessageReader<DecapitateVfx>,
    install: Option<Res<crate::world::level::Install>>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let (Some(install), Some(mut world)) = (install, world) else {
        events.clear();
        return;
    };
    for event in events.read() {
        let Ok(object) = objects.get(event.entity).map(|o| o.0) else {
            continue;
        };
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            paragon_core::on_anim_event_decapitate_vfx(f, object) // CALL 0x006C0C8D
        });
    }
}

/// `CAppearance::UpdateHeadPartVisibility` (0x006A6B90) of a figure, called by `OnDecapitateEvent` (0x006AAC20, the call at
/// 0x006AAC3E) and by `SetupHeadParts` (0x006BFCD0, at 0x006C0424): which nodes are hidden is core's
/// [`paragon_core::animation::character::update_head_part_visibility`]; here each is found among the figure's nodes by its name
/// in any letter case and its `Visibility` set. The flag is the node's own bit, apart from the level of detail's
/// ([`ModelLods::shows`]).
pub fn update_head_part_visibility(
    figure: Entity,
    headless: bool,
    lods: Option<&ModelLods>,
    children: &Query<&Children>,
    names: &Query<&Name>,
    visibility: &mut Query<&mut Visibility>,
) {
    paragon_core::animation::character::update_head_part_visibility(headless, |name, hidden| {
        set_head_node(figure, lods, children, names, visibility, name, hidden)
    });
}

/// The model's node lookup `UpdateHeadPartVisibility` (0x006A6B90) is handed: the figure's node of that name, in any letter
/// case, is given the hidden flag (its `Visibility`, apart from the level of detail's, [`ModelLods::shows`]); whether the
/// figure has the node.
fn set_head_node(
    figure: Entity,
    lods: Option<&ModelLods>,
    children: &Query<&Children>,
    names: &Query<&Name>,
    visibility: &mut Query<&mut Visibility>,
    name: &str,
    hidden: bool,
) -> bool {
    let Some(node) = children
        .iter_descendants(figure)
        .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(name)))
    else {
        return false;
    };
    if let Ok(mut v) = visibility.get_mut(node) {
        let drawn = !hidden && lods.is_none_or(|l| l.shows(node));
        let want = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
    true
}

/// Each event 28 handed to its creature (`CCCreature::OnDecapitateEvent` 0x006AAC20: `MOV byte ptr [appearance+0x5D], 1`, then the
/// head parts' visibility, 0x006AAC3E), and a creature drawn with the byte already set (a saved one, `SetupHeadParts` 0x006C0424).
fn decapitates(
    mut events: MessageReader<Decapitate>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
    fresh: Query<(Entity, &crate::creature::figure::HasFigure), Added<crate::creature::figure::HasFigure>>,
    creatures: Query<&crate::creature::figure::HasFigure>,
    figures: Query<&ModelLods>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut visibility: Query<&mut Visibility>,
) {
    let Some(mut world) = world else {
        events.clear();
        return;
    };
    let mut decapitated_now: Vec<Entity> = Vec::new();
    for event in events.read() {
        let Ok(object) = objects.get(event.entity).map(|o| o.0) else {
            continue;
        };
        let figure = creatures
            .get(event.entity)
            .map(crate::creature::figure::HasFigure::entity)
            .ok();
        let lods = figure.and_then(|f| figures.get(f).ok());
        paragon_core::animation::character::on_decapitate_event(&mut world.0, object, |name, hidden| {
            figure.is_some_and(|f| set_head_node(f, lods, &children, &names, &mut visibility, name, hidden))
        });
        decapitated_now.push(event.entity);
    }
    // A creature drawn with the byte already set has its head parts hidden as it is built: `SetupHeadParts` calls
    // `UpdateHeadPartVisibility` (0x006A6B90) after `ApplyModelScale` for the model kinds s, w, h and p (the CALL at 0x006C0424).
    let mut headless: Vec<Entity> = Vec::new();
    for (entity, _) in &fresh {
        let decapitated = objects
            .get(entity)
            .ok()
            .and_then(|o| world.0.get(o.0))
            .is_some_and(|o| o.creature.decapitated);
        if decapitated && !decapitated_now.contains(&entity) {
            headless.push(entity);
        }
    }
    for entity in headless {
        let Ok(figure) = creatures.get(entity).map(crate::creature::figure::HasFigure::entity) else {
            continue;
        };
        update_head_part_visibility(
            figure,
            true,
            figures.get(figure).ok(),
            &children,
            &names,
            &mut visibility,
        );
    }
}

/// Each attach-point event handed to its creature's sync-align (`OnAttachPointEvent` 0x0069E5B0,
/// `World::sync_on_attach_point_event`): a creature bound to a partner takes the event's rate, its record attached for a rate above 0.
fn attach_points(
    mut events: MessageReader<AttachPoint>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let Some(mut world) = world else {
        events.clear();
        return;
    };
    for event in events.read() {
        if let Ok(object) = objects.get(event.entity) {
            paragon_core::animation::sync_align::on_attach_point_event(&mut world.0, object.0, event.kind, &event.text);
        }
    }
}

/// Each event 36 handed to its creature (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 0x24,
/// `paragon_core::movement::enable_controller_collision`): its controller counted in again and its manual placement ended.
fn controller_ons(
    mut events: MessageReader<ControllerOn>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let Some(mut world) = world else {
        events.clear();
        return;
    };
    for event in events.read() {
        if let Ok(object) = objects.get(event.entity) {
            paragon_core::movement::enable_controller_collision(&mut world.0, object.0); // CALL 0x006A0E10 at 0x006C0CCF
        }
    }
}

/// Each event 33 handed to the time scale for its object (`OnAnimEventGameSpeed` 0x00696D20): taken only from a creature that
/// holds the scale, a deathblow's attacker (`TimeScale::animation_event`).
fn game_speeds(
    mut events: MessageReader<GameSpeed>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let Some(mut world) = world else {
        events.clear();
        return;
    };
    for event in events.read() {
        if let Ok(object) = objects.get(event.entity) {
            world.0.interface.time_scale.animation_event(&event.text, object.0);
        }
    }
}

fn hide_show_nodes(
    mut events: MessageReader<HideShowNode>,
    creatures: Query<&HasFigure>,
    figures: Query<&ModelLods>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut visibility: Query<&mut Visibility>,
) {
    for event in events.read() {
        let Ok(figure) = creatures.get(event.entity).map(HasFigure::entity) else {
            continue;
        };
        let Some(node) = children
            .iter_descendants(figure)
            .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(&event.node)))
        else {
            continue;
        };
        let Ok(mut shown) = visibility.get_mut(node) else {
            continue;
        };
        let drawn = event.show && figures.get(figure).map_or(true, |lods| lods.shows(node));
        *shown = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node an event hides is not drawn until another event shows it (0x006A05C0); a name the model lacks does nothing.
    #[test]
    fn an_event_hides_a_named_node_and_another_shows_it() {
        let mut app = App::new();
        app.add_plugins(NodeEventsPlugin);
        let creature = app.world_mut().spawn_empty().id();
        let figure = app
            .world_mut()
            .spawn((crate::creature::figure::FigureOf(creature), ChildOf(creature)))
            .id();
        let node = app
            .world_mut()
            .spawn((Name::new("Hood"), Visibility::Inherited, ChildOf(figure)))
            .id();
        let send = |app: &mut App, show: bool, node: &str| {
            app.world_mut().write_message(HideShowNode {
                entity: creature,
                show,
                node: node.into(),
            });
            app.update();
        };
        send(&mut app, false, "hood");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        send(&mut app, true, "nothing");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        send(&mut app, true, "HOOD");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
    }

    /// `CAppearance::UpdateHeadPartVisibility` 0x006A6B90: headless (0x006A6CA5), every head part's nodes but the neck's are hidden
    /// and the neck's shown (0x006A6CAC), the helmet hidden (0x006A6D4D); not headless, the neck alone is hidden (0x006A6CBA); a
    /// part's walk ends at the first node number the model lacks (0x006A6C9A).
    #[test]
    fn update_head_part_visibility_0x006a6b90_shows_the_stump_and_hides_the_rest_when_headless() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        let figure = app.world_mut().spawn_empty().id();
        let mut node = |name: &str, visibility: Visibility| {
            app.world_mut()
                .spawn((Name::new(name.to_owned()), visibility, ChildOf(figure)))
                .id()
        };
        let face = node("FaceM1", Visibility::Inherited);
        let face_gap = node("FaceM3", Visibility::Inherited);
        let neck = node("NeckM1", Visibility::Hidden);
        let helmet = node("HelmetM1", Visibility::Inherited);
        let run = |app: &mut App, headless: bool| {
            app.world_mut()
                .run_system_once(
                    move |children: Query<&Children>, names: Query<&Name>, mut visibility: Query<&mut Visibility>| {
                        update_head_part_visibility(figure, headless, None, &children, &names, &mut visibility);
                    },
                )
                .unwrap();
        };
        run(&mut app, true);
        let seen = |app: &App, e: Entity| app.world().get::<Visibility>(e).copied();
        assert_eq!(seen(&app, face), Some(Visibility::Hidden));
        assert_eq!(seen(&app, neck), Some(Visibility::Inherited));
        assert_eq!(seen(&app, helmet), Some(Visibility::Hidden));
        assert_eq!(
            seen(&app, face_gap),
            Some(Visibility::Inherited),
            "FaceM2 is missing: the walk ended"
        );
        run(&mut app, false);
        assert_eq!(seen(&app, face), Some(Visibility::Inherited));
        assert_eq!(seen(&app, neck), Some(Visibility::Hidden));
        assert_eq!(seen(&app, helmet), Some(Visibility::Inherited));
    }
}
