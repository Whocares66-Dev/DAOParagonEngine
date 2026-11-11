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
/// `CCCreature::OnAnimationEvent` 0x006C0BF0). The head part's visibility it then updates (`CAppearance::UpdateHeadPartVisibility`) is
/// not drawn here.
pub const DECAPITATE: u32 = 0x1C;
/// "GameSpeed" (events.gda 33): the game's time scale, the event's text (`CCObject::OnAnimEventGameSpeed` 0x00696D20).
pub const GAME_SPEED: u32 = 0x21;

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

/// A clip's event 28 reached on `entity`.
#[derive(Message, Clone, Debug)]
pub struct Decapitate {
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
            .add_message::<GameSpeed>()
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
                    game_speeds,
                )
                    .before(crate::creature::update_gate::UpdateGateSet)
                    .before(crate::scripting::run_scripts)
                    .in_set(crate::frame::ClipEventSet),
            );
    }
}

/// A clip's events 0x27 and 0x28 put into the Bevy clip.
pub fn add_events(events: &[ClipEvent], clip: &mut AnimationClip) {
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
    for e in events.iter().filter(|e| e.id == DECAPITATE) {
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(Decapitate { entity });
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
        let lod = crate::creature::model_lod::lod_of_band(paragon_core::band(&world.0, object));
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

/// Each event 28 handed to its creature (`CCCreature::OnDecapitateEvent` 0x006AAC20: `MOV byte ptr [appearance+0x5D], 1`).
fn decapitates(
    mut events: MessageReader<Decapitate>,
    world: Option<ResMut<crate::scripting::ScriptWorld>>,
    objects: Query<&crate::scripting::ScriptObject>,
) {
    let Some(mut world) = world else {
        events.clear();
        return;
    };
    for event in events.read() {
        let Ok(object) = objects.get(event.entity).map(|o| o.0) else {
            continue;
        };
        if let Some(o) = world
            .0
            .get_mut(object)
            .filter(|o| o.kind == paragon_core::ObjectType::Creature)
        {
            o.creature.decapitated = true;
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
}
