//! The objects' glow (#339): Tab (`HighlightObjects`) lights every object that can be used or talked to, the one
//! under the cursor glows too, and a detected trap glows red. Read in the GOG exe:
//!
//! - **The key** (`Input::RegisterActions` 0x006E30D0): `HighlightObjects`' press sends `EnableObjectGlowMessage`, its
//!   release `DisableObjectGlowMessage`, both taken in the explore and combat modes. Their handlers
//!   (`GameModeExplore` 0x0070D6A0, 0x0070D6C0) set or clear the byte 0x00C3525C and call `RefreshObjectGlow`
//!   (0x0070D2B0), which runs `CCObject::UpdateGlow` (0x006965E0) on every object of the area (its +0x694 list) whose
//!   slot 0x19C answers true.
//! - **The hover** (0x0070D170, from the mode's update 0x00712F90 at 0x00713143, after `UpdateCursor`): with no pad
//!   target selected, the cursor object (+0xCC) when the pointer is not over the interface and it is drawn (+0x23C and
//!   its model's slot 0x6C): a creature alive, or dead with a lootable body bag (0x006AB100); a placeable whose +0x42C
//!   is set; else none. 0x0070C040 keeps it in the attribute 0x00C36048 and calls the old one's slot 0x1B4 with 0 and
//!   the new one's with 1: the mouse-over byte +0x42F and `UpdateGlow` (0x0069A110; a creature's, 0x0069FFF0, passes
//!   it on to its body bag, +0x790, where the bag's +0x600 is set).
//! - **The box** (0x00712450): the select button's drag marks the members inside it with +0x430 (0x0070C900).
//! - **`UpdateGlow`** (0x006965E0): level 0 unless slots 0x19C and 0x1A4 answer true; 2 when the object's slot 0x24
//!   (a placeable itself, 0x0079AF30; a creature none) has a detected trap (+0x5EC, `SetTrapDetected` 0x0074FBD0);
//!   else 1 with the key's byte, +0x42F or +0x430 set, or +0x42E (inside an aimed ability's area, 0x00710B90); else 0.
//!   Its slot 0x1B8 draws it.
//!   - A placeable: 0x19C is `CCObject` 0x00695640 (`CCPlaceable::CanGlow` 0x0074BCF0 forwards to `CCObject::CanGlow`;
//!     +0x23C, its +0x70 holder's slot 0x6C `IsActive` and +0x42C); 0x1A4 (0x0074CA70) its rooms in view (+0x6E4 == 1).
//!     Drawn (0x0074BD00) at 1 in (70, 70, 170)/255 (0x00C0CBCC), at 2 in (130, 40, 40)/255 (0x00C0CBD8).
//!   - A creature: 0x19C (0x006AD200) is 0x00695640, then for a corpse its lootable body bag, else true when
//!     0x006A7D30, +0x4E8 (hostile), +0x4F8 (in the party), the game mode not combat (0x005D5E70) or its combat word
//!     (+0xC60) not 0 (core's `world::interact::creature_can_glow`);
//!     0x1A4 true. Drawn (0x006A1B80) at 1 in (130, 40, 40)/255 when +0x4E8 (0x00C0220C), else (120, 100, 50)/255
//!     (0x00C02218); there is no 2.
//!   - Anything else: never.
//! - **The drawing**: the model (the object's +0x154, an `AnimBase`; its slot 0x24, 0x00A5D730 and the wielded parts'
//!   0x00A67010) gives the colour, with the object's own alpha, to every mesh node (0x005452C0), each setting its
//!   material's `mml_vTintColor` (`ObjectNodeMesh` 0x0055A970; a channel of 1 or more made 0.98). Level 0 gives black.
//!   The shaders divide the lit colour by one less the tint's rgb (dao_static.wesl, dao_character.wesl): the glow is
//!   the object brightened toward its colour, nothing drawn around it.
//!
//! Here: the vanilla path's Static and Character materials of the object's meshes, the tint's rgb set and its alpha
//! (the room's darkness or the fade) kept. Slot 0x19C's `CCObject::CanGlow` is the core's
//! (`paragon_core::world::interact::can_glow`), a creature's +0x23C its own flag and a placeable's the one its update
//! makes (`paragon_core::world::objects::placeables::placeable_ai_update`). The drawn colour's +0x4E8 is the creature's
//! cached IsHostile attribute (`SetGlow` 0x006A1B80 reads it at 0x006A1BA9), the byte the rings and the cursor's
//! context read, not a relation asked anew. The aimed ability's area (+0x42E) is aim.rs's (#340). Not ported: the
//! families with no tint here (trees, water).

pub(crate) mod latch;

use crate::input::controls::UnderCursor;
use crate::render::material::{
    character::DaoCharacter,
    static_mesh::{DaoStatic, StaticInstances},
};
use crate::render::material_fade::{ActiveTint, MaterialOverride, sanitize_override};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::{Draws, rules};
use bevy::prelude::*;
pub(crate) use latch::GlowLatch;
use paragon_core::gui::GameMode;
use paragon_core::input::InputState;
use std::collections::VecDeque;

/// The glow's two globals: the key's byte (0x00C3525C) and the object under the cursor (0x00C36048).
#[derive(Resource, Default)]
pub struct ObjectGlow {
    pub key: bool,
    pub hover: Option<u32>,
}

impl ObjectGlow {
    /// Part of `GameModeExplore::Leave` (0x00711480, which the combat mode's leave calls too: 0x0076E69C) puts the glow
    /// out as it goes: `ClearAllGlow` (0x0070D410: slot 0x1B8 with 0, black, on every object of the controlled
    /// creature's area), `SetHoverObject(-1)` and the `DisableObjectGlowMessage`'s handler (the key's byte, 0x00C3525C,
    /// cleared). A Tab held through a conversation or a cutscene lights nothing, and is not still lit when the explore
    /// mode comes back. The objects' glow is drawn from this state ([`draw`]), so clearing it is the clear of every
    /// object.
    pub fn leave_explore(&mut self) {
        *self = Self::default();
    }
}

/// An object whose meshes were given a glow colour: the colour, so that black is given back once.
#[derive(Component)]
struct Glowing(Vec3);

#[derive(Clone, Copy)]
pub(crate) enum PartTintUpdate {
    Glow(Vec3),
    Darkness(f32),
}

/// Composes glow RGB and darkness alpha multiplicatively over an authored `mml_vTintColor` without clobbering it.
pub(crate) fn compose_tint(authored: Vec4, glow_rgb: Vec3, darkness: f32) -> Vec4 {
    let rgb = Vec3::ONE - (Vec3::ONE - authored.truncate()) * (Vec3::ONE - glow_rgb);
    let alpha = 1.0 - (1.0 - authored.w) * (1.0 - darkness);
    let mut applied = rgb.extend(alpha).to_array();
    paragon_core::physics::object_node::set_tint_color(&mut applied);
    Vec4::from_array(applied)
}

fn read_tint(vanilla: &Vanilla, statics: &Assets<DaoStatic>, characters: &Assets<DaoCharacter>) -> Option<Vec4> {
    match vanilla {
        Vanilla::Static(h) => statics.get(h).map(|m| m.params.tint),
        Vanilla::Character(h) => characters.get(h).map(|m| m.params.tint),
        _ => None,
    }
}

fn write_tint(vanilla: &Vanilla, tint: Vec4, statics: &mut Assets<DaoStatic>, characters: &mut Assets<DaoCharacter>) {
    let tint_bits = tint.to_array().map(f32::to_bits);
    match vanilla {
        Vanilla::Static(h) => {
            if statics
                .get(h)
                .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                && let Some(mut m) = statics.get_mut(h)
            {
                m.params.tint = tint;
            }
        }
        Vanilla::Character(h) => {
            if characters
                .get(h)
                .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                && let Some(mut m) = characters.get_mut(h)
            {
                m.params.tint = tint;
            }
        }
        _ => {}
    }
}

/// Applies glow RGB or room darkness to one mesh without clobbering its authored tint or any active camera/LOD fade:
/// tagged `DaoStatic` writes directly to `StaticInstances`, while `DaoCharacter` and untagged `DaoStatic` share a
/// single private clone inside [`PathMaterials::override_state`] alongside [`crate::render::material_fade::FadeAssets`].
pub(crate) fn apply_part_tint(
    materials: &mut Mut<PathMaterials>,
    instances: &mut StaticInstances,
    statics: &mut Assets<DaoStatic>,
    characters: &mut Assets<DaoCharacter>,
    update: PartTintUpdate,
) {
    if matches!(materials.vanilla, Vanilla::Static(_))
        && let Some(tag) = materials.instance
    {
        match update {
            PartTintUpdate::Glow(rgb) => instances.set_tint_rgb(tag, rgb),
            PartTintUpdate::Darkness(alpha) => instances.set_tint_alpha(tag, alpha),
        }
        return;
    }

    if !matches!(materials.vanilla, Vanilla::Static(_) | Vanilla::Character(_)) {
        return;
    }

    let raw = materials.bypass_change_detection();
    sanitize_override(raw);

    let (mut glow_rgb, mut darkness) = raw
        .override_state
        .as_deref()
        .and_then(|ov| ov.tint)
        .map_or((Vec3::ZERO, 0.0), |t| (t.glow_rgb, t.darkness));
    match update {
        PartTintUpdate::Glow(rgb) => glow_rgb = rgb,
        PartTintUpdate::Darkness(alpha) => darkness = alpha,
    }
    let neutral = glow_rgb == Vec3::ZERO && darkness <= 0.0;

    if neutral {
        let has_tint = raw.override_state.as_deref().is_some_and(|ov| ov.tint.is_some());
        if !has_tint {
            return;
        }
        let mut ov = raw.override_state.take().expect("checked above");
        let active_tint = ov.tint.take().expect("checked above");
        if ov.fade.is_none() && !ov.keep_own {
            materials.vanilla = ov.original;
        } else {
            write_tint(&ov.own, active_tint.authored_tint, statics, characters);
            if ov.fade.is_some() {
                raw.override_state = Some(ov);
            }
        }
        return;
    }

    if let Some(ov) = raw.override_state.as_deref_mut() {
        let authored_tint = if let Some(t) = &mut ov.tint {
            t.glow_rgb = glow_rgb;
            t.darkness = darkness;
            t.authored_tint
        } else {
            let Some(authored_tint) = read_tint(&ov.original, statics, characters) else {
                return;
            };
            ov.tint = Some(ActiveTint {
                authored_tint,
                glow_rgb,
                darkness,
            });
            authored_tint
        };
        let tint = compose_tint(authored_tint, glow_rgb, darkness);
        write_tint(&ov.own, tint, statics, characters);
        return;
    }

    let original = raw.vanilla.clone();
    let Some(authored_tint) = read_tint(&original, statics, characters) else {
        return;
    };
    let applied = compose_tint(authored_tint, glow_rgb, darkness);
    let own = match &original {
        Vanilla::Static(h) => {
            let Some(held) = statics.get(h) else { return };
            let mut copy = held.clone();
            copy.params.tint = applied;
            Vanilla::Static(statics.add(copy))
        }
        Vanilla::Character(h) => {
            let Some(held) = characters.get(h) else { return };
            let mut copy = held.clone();
            copy.params.tint = applied;
            Vanilla::Character(characters.add(copy))
        }
        _ => return,
    };
    materials.vanilla = own.clone();
    materials.override_state = Some(Box::new(MaterialOverride {
        original,
        own,
        fade: None,
        tint: Some(ActiveTint {
            authored_tint,
            glow_rgb,
            darkness,
        }),
        keep_own: false,
    }));
}

pub struct GlowPlugin;

impl Plugin for GlowPlugin {
    fn build(&self, app: &mut App) {
        let hover_active = |input: Option<Res<InputState>>,
                            mode: Option<Res<State<GameMode>>>,
                            under: Option<Res<UnderCursor>>,
                            over: Option<Res<crate::ui::hud::PointerOverGui>>,
                            glow: Res<ObjectGlow>| {
            let Some(input) = input else { return false };
            glow.hover.is_some()
                || input.explore.selected_target.is_some()
                || (mode.is_some_and(|m| m.get().is_explore_or_combat())
                    && under.is_some_and(|u| u.object().is_some())
                    && !over.is_some_and(|o| o.over))
        };
        let draw_active =
            |glow: Res<ObjectGlow>,
             drag: Option<Res<crate::input::controls::DragBox>>,
             aimed: Option<Res<crate::input::aim::AimArea>>,
             glowing: Query<(), With<Glowing>>,
             placeables: Query<&paragon_core::world::objects::placeable::Placeable>| {
                glow.key
                    || glow.hover.is_some()
                    || drag.is_some_and(|d| !d.inside().is_empty())
                    || aimed.is_some_and(|a| !a.inside.is_empty())
                    || !glowing.is_empty()
                    || placeables.iter().any(|p| p.trap_detected() != 0)
            };
        app.init_resource::<ObjectGlow>()
            .init_resource::<GlowLatch>()
            .add_systems(
                Update,
                (
                    highlight_key,
                    latch::latch_key,
                    hover.run_if(hover_active),
                    draw.run_if(draw_active),
                )
                    .chain()
                    .in_set(crate::frame::ModeUpdateSet)
                    .in_set(crate::frame::WorldLiveSet),
            )
            .add_systems(
                OnEnter(crate::modes::ExploreOrCombat),
                (enter_explore, latch::enter_explore).chain(),
            )
            .add_systems(
                OnExit(crate::modes::ExploreOrCombat),
                (leave_explore, latch::leave_explore).chain(),
            );
    }
}

/// Part of `GameModeExplore::Enter` (0x0070E820, combat's enter too): `Input::IsDown` (0x0070E9E1) of input 0x2C,
/// `ObjectGlowEnabled`, runs the `EnableObjectGlowMessage` handler (0x0070D6A0) when the key is already held on
/// entering.
fn enter_explore(mut glow: ResMut<ObjectGlow>, inputs: Res<crate::input::Inputs>) {
    if inputs.is_down(paragon_core::input::tables::NumberedInput::ObjectGlowEnabled) {
        glow.key = true;
    }
}

/// The glow's leave at each switch out of explore or combat: every glow put out ([`ObjectGlow::leave_explore`]).
fn leave_explore(mut glow: ResMut<ObjectGlow>) {
    glow.leave_explore();
}

/// `HighlightObjects`' press and release: `EnableObjectGlowMessage` and `DisableObjectGlowMessage` (0x0070D6A0,
/// 0x0070D6C0), let through by the explore and combat modes.
fn highlight_key(mut messages: MessageReader<crate::input::KeyMessage>, mut glow: ResMut<ObjectGlow>) {
    for m in messages.read() {
        if let crate::input::KeyMessage::ObjectGlow(on) = *m {
            glow.key = on;
        }
    }
}

/// 0x0070D170 (`UpdateHoverObject`, [`paragon_core::world::interact::update_hover_object`]; `UpdateHighlightedObject`
/// 0x0070D6E0, from the update at 0x00713071, moves the explore mode's +0x6F0 to the cursor object (+0xCC): the old
/// one's slot 0x1AC with 0, the new one's with 1, here the `hover` below): the object under the cursor that glows for
/// it. The explore mode's update marks it (0x0070F600 → 0x0070C040), so it is marked only in the explore and combat
/// modes (GameModeCombat inherits it): in a conversation or a cutscene nothing under the cursor glows.
///
/// `SelectTarget`'s `SetHoverObject(id)` (0x0070D154) is made here too, a change of the selected target being a call of
/// it (as creature/lookat.rs takes its look-at): the hover becomes the new target, none included, before the update.
/// The mode's leave ([`ObjectGlow::leave_explore`]) clears the hover and not the selected target, so a target still
/// selected when the mode comes back is not lit until it changes. Read over the rules; the hover is kept by
/// [`set_hover`].
fn hover(
    input: Res<InputState>,
    mode: Res<State<GameMode>>,
    under: Res<UnderCursor>,
    over: Res<crate::ui::hud::PointerOverGui>,
    install: Res<crate::world::level::Install>,
    mut last_selected: Local<Option<u32>>,
    mut access: ParamSet<(&World, ResMut<ObjectGlow>)>,
) {
    let selected = input.explore.selected_target;
    let before = if std::mem::replace(&mut *last_selected, selected) == selected {
        access.p1().hover
    } else {
        selected
    };
    let now = if !mode.get().is_explore_or_combat() {
        None
    } else if selected.is_some() {
        before
    } else if over.over || under.object().is_none() {
        None
    } else {
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        paragon_core::world::interact::update_hover_object(
            rules::rules(access.p0()),
            &data,
            selected,
            before,
            under.object(),
            over.over,
        )
    };
    let mut glow = access.p1();
    if glow.hover != now {
        glow.hover = now;
    }
}

/// A creature's slot 0x19C (`CCCreature::CanGlow` 0x006AD200, [`paragon_core::world::interact::creature_can_glow`])
/// with the install's state controllers for its body bag. The floaty layer's name plates ask it too (floaty.rs,
/// 0x006A52C0).
pub(crate) fn creature_can_glow(w: &paragon_core::world::World, install: &paragon_assets::Index, id: u32) -> bool {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    paragon_core::world::interact::creature_can_glow(w, &data, id)
}

/// Each drawn object's glow colour (`UpdateGlow` 0x006965E0) to its meshes' `mml_vTintColor` rgb (0x0055A970).
#[allow(clippy::type_complexity)]
fn draw(
    glow: Res<ObjectGlow>,
    drag: Res<crate::input::controls::DragBox>,
    aimed: Res<crate::input::aim::AimArea>,
    install: Res<crate::world::level::Install>,
    objects: Query<(Entity, &Draws, Option<&Glowing>)>,
    glowing: Query<(), With<Glowing>>,
    placeables: Query<&paragon_core::world::objects::placeable::Placeable>,
    mut commands: Commands,
    children: Query<&Children>,
    mut access: ParamSet<(
        &World,
        Query<(), Added<PathMaterials>>,
        (
            Query<&mut PathMaterials>,
            ResMut<StaticInstances>,
            ResMut<Assets<DaoStatic>>,
            ResMut<Assets<DaoCharacter>>,
        ),
    )>,
    mut colours: Local<Vec<(Entity, Vec3, Option<Vec3>)>>,
    mut descendants: Local<VecDeque<Entity>>,
) {
    // The box's members (+0x430) and what an aimed ability's area holds (+0x42E, aim.rs).
    let drag = drag.inside();
    let aimed = aimed.inside.as_slice();
    if !glow.key
        && glow.hover.is_none()
        && drag.is_empty()
        && aimed.is_empty()
        && glowing.is_empty()
        && !placeables.iter().any(|p| p.trap_detected() != 0)
    {
        return;
    }
    let has_added_meshes = !access.p1().is_empty();
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    let world = access.p0();
    let w = rules::rules(world);
    colours.extend(objects.iter().filter_map(|(entity, object, glowing)| {
        let marks = (glow.key, glow.hover, drag, aimed);
        let colour = Vec3::from_array(paragon_core::world::interact::object_glow_colour(
            w,
            &data,
            marks,
            object.id(world)?,
        ));
        let prev = glowing.map(|g| g.0);
        if !has_added_meshes && prev == Some(colour) {
            return None;
        }
        (colour != Vec3::ZERO || prev.is_some()).then_some((entity, colour, prev))
    }));
    if colours.is_empty() {
        return;
    }

    let (mut meshes, mut instances, mut statics, mut characters) = access.p2();
    for (entity, colour, glowing) in colours.drain(..) {
        descendants.extend(children.get(entity).into_iter().flatten());
        while let Some(part) = descendants.pop_front() {
            descendants.extend(children.get(part).into_iter().flatten());
            let Ok(mut materials) = meshes.get_mut(part) else {
                continue;
            };
            apply_part_tint(
                &mut materials,
                &mut instances,
                &mut statics,
                &mut characters,
                PartTintUpdate::Glow(colour),
            );
        }
        if colour == Vec3::ZERO {
            commands.entity(entity).remove::<Glowing>();
        } else if glowing.is_none_or(|g| g != colour) {
            commands.entity(entity).insert(Glowing(colour));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::GameMode;
    use paragon_core::input::tables::NumberedInput;
    use paragon_core::world::interact::{
        CREATURE_GLOW_FRIENDLY, CREATURE_GLOW_HOSTILE, PLACEABLE_GLOW_LIT, PLACEABLE_GLOW_TRAPPED,
    };
    use paragon_core::world::state::object::ObjectType;

    /// The key's systems alone (the messages', and the explore mode's enter and leave), the world in `mode`, with
    /// `ObjectGlowEnabled` (input 0x2C) held or not.
    fn app(mode: GameMode, held: bool) -> App {
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(mode);
        let mut inputs = crate::input::Inputs::default();
        if held {
            inputs.hold(NumberedInput::ObjectGlowEnabled);
        }
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.insert_resource(inputs)
            .init_resource::<ObjectGlow>()
            .add_message::<crate::input::KeyMessage>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(Update, highlight_key)
            .add_systems(OnEnter(crate::modes::ExploreOrCombat), enter_explore)
            .add_systems(OnExit(crate::modes::ExploreOrCombat), leave_explore);
        app.update();
        app
    }

    /// `mode` entered as the switch publishes it (crate::modes), then a frame.
    fn enter(app: &mut App, mode: GameMode) -> bool {
        crate::modes::enter_for_test(app.world_mut(), mode);
        app.update();
        app.world().resource::<ObjectGlow>().key
    }

    /// `GameModeExplore::Enter` (0x0070E820): `Input::IsDown(0x2C)` true at 0x0070E9DA runs the
    /// `EnableObjectGlowMessage` handler (0x0070EA03, the key's byte 0x00C3525C set), on the combat mode's enter too;
    /// with the key up the JZ at 0x0070E9E1 skips it.
    #[test]
    fn game_mode_explore_enter_0x0070e820_lights_the_glow_with_its_key_held() {
        let mut held = app(GameMode::Dialog, true);
        assert!(!held.world().resource::<ObjectGlow>().key, "not in explore: no glow");
        assert!(enter(&mut held, GameMode::Explore));
        assert!(!enter(&mut held, GameMode::Dialog), "the leave puts it out");
        assert!(enter(&mut held, GameMode::Combat));
        let mut up = app(GameMode::Dialog, false);
        assert!(!enter(&mut up, GameMode::Explore));
    }

    /// `EnableObjectGlowMessage`'s handler (0x0070D6A0) sets the key's byte 0x00C3525C (0x0070D6A0: `MOV byte ptr
    /// [0x00C3525C], 1`), and nothing but the disable message or the leave clears it: it stays set over later frames.
    #[test]
    fn handle_message_enable_object_glow_message_0x0070d6a0_sets_the_keys_byte() {
        let mut app = app(GameMode::Explore, false);
        assert!(!app.world().resource::<ObjectGlow>().key);
        app.world_mut()
            .write_message(crate::input::KeyMessage::ObjectGlow(true));
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key);
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key, "the byte stays set");
        app.world_mut()
            .write_message(crate::input::KeyMessage::ObjectGlow(false));
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key, "0x0070D6C0 clears it");
    }

    /// The handler's `RefreshObjectGlow` (0x0070D2B0, called at 0x0070D6A7) runs `UpdateGlow` with the byte set: a
    /// placeable that can glow, its rooms in view, goes from black to level 1, while a detected trap stays level 2.
    #[test]
    fn handle_message_enable_object_glow_message_0x0070d6a0_refresh_lights_the_area() {
        let (w, here, _) = placeables(false);
        let mut glow = ObjectGlow::default();
        assert_eq!(drawn(&w, &glow, here, false), [0.0; 3]);
        glow.key = true;
        assert_eq!(drawn(&w, &glow, here, false), PLACEABLE_GLOW_LIT);
        let (trapped, trap, _) = placeables(true);
        assert_eq!(drawn(&trapped, &glow, trap, false), PLACEABLE_GLOW_TRAPPED);
    }

    /// `DisableObjectGlowMessage`'s handler (0x0070D6C0: `MOV byte ptr [0x00C3525C], 0`) clears the key's byte, and it
    /// stays clear over later frames until the enable message sets it again.
    #[test]
    fn handle_message_disable_object_glow_message_0x0070d6c0_clears_the_keys_byte() {
        let mut app = app(GameMode::Explore, false);
        app.world_mut()
            .write_message(crate::input::KeyMessage::ObjectGlow(true));
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key);
        app.world_mut()
            .write_message(crate::input::KeyMessage::ObjectGlow(false));
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key);
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key, "the byte stays clear");
    }

    /// The handler's `RefreshObjectGlow` (0x0070D2B0, called at 0x0070D6C7) runs `UpdateGlow` with the byte clear: what
    /// the key alone lit goes black, while a detected trap stays level 2 and a hovered or boxed object level 1.
    #[test]
    fn handle_message_disable_object_glow_message_0x0070d6c0_refresh_keeps_the_marks() {
        let (w, here, _) = placeables(false);
        let mut glow = ObjectGlow { key: true, hover: None };
        assert_eq!(drawn(&w, &glow, here, false), PLACEABLE_GLOW_LIT);
        glow.key = false;
        assert_eq!(drawn(&w, &glow, here, false), [0.0; 3]);
        assert_eq!(drawn(&w, &glow, here, true), PLACEABLE_GLOW_LIT, "the drag box's byte");
        let hovered = ObjectGlow {
            key: false,
            hover: Some(here),
        };
        assert_eq!(
            drawn(&w, &hovered, here, false),
            PLACEABLE_GLOW_LIT,
            "the mouse-over byte"
        );
        let (trapped, trap, _) = placeables(true);
        assert_eq!(drawn(&trapped, &glow, trap, false), PLACEABLE_GLOW_TRAPPED);
    }

    /// Leaving the explore mode puts every glow out: the key held through a conversation lights nothing and is not
    /// still held when the mode comes back (`GameModeExplore::Leave` 0x00711480: `ClearAllGlow`, `SetHoverObject(-1)`,
    /// the `DisableObjectGlowMessage`'s handler).
    #[test]
    fn leaving_explore_clears_the_key_and_the_hover() {
        let mut glow = ObjectGlow {
            key: true,
            hover: Some(7),
        };
        glow.leave_explore();
        assert!(!glow.key && glow.hover.is_none());
    }

    /// A world with a placeable in area 1 (trapped or not) and one in area 2: their ids.
    fn placeables(trapped: bool) -> (paragon_core::world::World, u32, u32) {
        let mut w = paragon_core::world::World::default();
        let zero = paragon_core::math::Vec3::ZERO;
        let here = w.add(ObjectType::Placeable, "p", "p", 1, zero);
        let there = w.add(ObjectType::Placeable, "q", "q", 2, zero);
        if trapped {
            w.placeable_mut(here).unwrap().load_trap_detected(1);
        }
        (w, here, there)
    }

    /// The colour a placeable that can glow, its rooms in view, is drawn in from the glow's state (as [`paragon_core::world::interact::object_glow_colour`]
    /// reads it: the key's byte, the hover's mouse-over byte), with the drag box's byte given.
    fn drawn(w: &paragon_core::world::World, glow: &ObjectGlow, id: u32, drag_select: bool) -> [f32; 3] {
        use paragon_core::world::interact::{GlowMarks, placeable_set_glow, update_glow};
        let marks = GlowMarks {
            key: glow.key,
            mouse_over: glow
                .hover
                .is_some_and(|h| paragon_core::world::interact::set_mouse_over(w, h, id)),
            drag_select,
            aimed_area: false,
        };
        placeable_set_glow(update_glow(w.placeable(id), true, true, marks))
    }

    /// ClearAllGlow (0x0070D410) extinguishes both key and hover highlights on leaving Explore.
    #[test]
    fn leaving_explore_clears_key_and_hover_highlights() {
        let (w, here, _) = placeables(false);
        for (key, hover) in [(true, None), (false, Some(here))] {
            let mut glow = ObjectGlow { key, hover };
            assert_eq!(drawn(&w, &glow, here, false), PLACEABLE_GLOW_LIT);
            glow.leave_explore();
            assert_eq!(drawn(&w, &glow, here, false), [0.0; 3]);
        }
    }

    /// A detected trap is drawn red again after the leave: the black of 0x0070D47D is followed in the same `Leave` by
    /// `RefreshObjectGlow` (0x0070D2B0, from 0x00711608), whose `UpdateGlow` gives level 2 with no key nor hover.
    #[test]
    fn clear_all_glow_0x0070d410_is_followed_by_the_refresh_so_a_detected_trap_stays_red() {
        let (w, here, _) = placeables(true);
        let mut glow = ObjectGlow {
            key: true,
            hover: Some(here),
        };
        glow.leave_explore();
        assert_eq!(drawn(&w, &glow, here, false), PLACEABLE_GLOW_TRAPPED);
    }

    /// Only the controlled creature's area is cleared (its list, +0x690): an object of another area lit by its own mark
    /// (the drag box's byte here) keeps its glow, while the key's light goes out everywhere with the byte.
    #[test]
    fn clear_all_glow_0x0070d410_leaves_another_areas_marks_alone() {
        let (w, _, there) = placeables(false);
        let mut glow = ObjectGlow { key: true, hover: None };
        glow.leave_explore();
        assert_eq!(drawn(&w, &glow, there, true), PLACEABLE_GLOW_LIT);
        assert_eq!(drawn(&w, &glow, there, false), [0.0; 3]);
    }

    /// `RefreshObjectGlow` (0x0070D2B0) runs `UpdateGlow` only where slot 0x19C answers true (the JZ at 0x0070D316): a
    /// placeable whose interactive byte (+0x42C) is clear cannot glow, and the key's byte lights nothing on it.
    #[test]
    fn refresh_object_glow_0x0070d2b0_does_not_light_an_object_that_cannot_glow() {
        use paragon_core::world::interact::{GlowLevel, GlowMarks, can_glow, placeable_set_glow, update_glow};
        let (mut w, here, _) = placeables(false);
        w.standing_mut(here).unwrap().interaction.interactive = false;
        let o = w.placeable(here);
        assert!(!can_glow(&w, here, true), "slot 0x19C answers false");
        let marks = GlowMarks {
            key: true,
            ..Default::default()
        };
        let level = update_glow(o, can_glow(&w, here, true), true, marks);
        assert_eq!(level, GlowLevel::None);
        assert_eq!(placeable_set_glow(level), [0.0; 3]);
    }

    /// The refresh goes over the creatures of the area too: a living creature that can glow (slot 0x19C, 0x006AD200,
    /// out of combat) is drawn at level 1 in its slot 0x1B8 colour (0x006A1B80) with the key's byte set, and black with
    /// it clear.
    #[test]
    fn refresh_object_glow_0x0070d2b0_lights_a_creature_with_the_key() {
        use paragon_core::world::interact::{GlowLevel, GlowMarks, creature_can_glow, set_glow, update_glow};
        let mut w = paragon_core::world::World::default();
        let id = w.add(ObjectType::Creature, "c", "c", 1, paragon_core::math::Vec3::ZERO);
        w.model_state_mut(id).unwrap().shown_in_room = true;
        assert!(creature_can_glow(&w, &paragon_core::game::NO_TABLES, id));
        let o = w.placeable(id);
        let on = GlowMarks {
            key: true,
            ..Default::default()
        };
        let lit = update_glow(o, true, true, on);
        assert_eq!(lit, GlowLevel::Lit);
        assert_eq!(set_glow(lit, false), Some(CREATURE_GLOW_FRIENDLY));
        assert_eq!(set_glow(lit, true), Some(CREATURE_GLOW_HOSTILE));
        let off = update_glow(o, true, true, GlowMarks::default());
        assert_eq!(off, GlowLevel::None);
        assert_eq!(set_glow(off, false), Some([0.0; 3]));
    }

    /// `CCPlaceable::ForScript_SetTrapDetected` (0x0074FBD0) -> `CCObject::UpdateGlow` (0x006965E0): a newly detected
    /// trap lights red via `GlowPlugin` even while Tab is up and nothing is hovered, dragged, aimed, or already glowing.
    #[test]
    fn glow_plugin_lights_detected_trap_without_tab_or_hover() {
        use crate::render::material::static_mesh::DaoStaticParams;
        use crate::render::state::Draw;
        use std::sync::Arc;

        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let trap_id = world.add(ObjectType::Placeable, "trap", "trap", 1, paragon_core::math::Vec3::ZERO);
        world.model_state_mut(trap_id).unwrap().shown_in_room = true;
        world.placeable_mut(trap_id).unwrap().load_trap_detected(1);

        let game = std::env::temp_dir().join(format!("paragon-glow-trap-{}", std::process::id()));
        let index = paragon_assets::Index::build(&game, None, None).unwrap();

        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_plugins((crate::modes::ModesPlugin, GlowPlugin))
            .init_resource::<crate::input::Inputs>()
            .init_resource::<InputState>()
            .init_resource::<UnderCursor>()
            .init_resource::<crate::ui::hud::PointerOverGui>()
            .init_resource::<crate::input::controls::DragBox>()
            .init_resource::<crate::input::aim::AimArea>()
            .init_resource::<StaticInstances>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .insert_resource(crate::world::level::Install(Arc::new(index)))
            .add_message::<crate::input::KeyMessage>();

        let mat = app.world_mut().resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            origin: None,
            params: DaoStaticParams::default(),
            instances: Handle::default(),
            decal: Handle::default(),
            lightmap: Handle::default(),
            normal_map: Handle::default(),
            specular_mask: Handle::default(),
            emissive_mask: Handle::default(),
            reflection: Handle::default(),
            relief_map: Handle::default(),
            pbr_mask: Handle::default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
        });
        // The move puts the trap on an entity of the app's world: its drawing is made by its id there.
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), trap_id, ());
        let mesh = app
            .world_mut()
            .spawn((PathMaterials::new(Vanilla::Static(mat), None), ChildOf(drawing)))
            .id();

        app.update();

        let glowing = app.world().get::<Glowing>(drawing).expect("detected trap must glow");
        assert_eq!(glowing.0, Vec3::from_array(PLACEABLE_GLOW_TRAPPED));
        let updated = match &app.world().get::<PathMaterials>(mesh).unwrap().vanilla {
            Vanilla::Static(h) => app.world().resource::<Assets<DaoStatic>>().get(h).unwrap().params.tint,
            _ => panic!("expected static material"),
        };
        assert!(
            updated
                .truncate()
                .abs_diff_eq(Vec3::from_array(PLACEABLE_GLOW_TRAPPED), 1e-5),
            "trap mesh tint should equal PLACEABLE_GLOW_TRAPPED, got {updated:?}"
        );
    }
}
