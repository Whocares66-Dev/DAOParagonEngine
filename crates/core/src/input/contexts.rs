//! The rules that choose which of the gate's groups are on: the movies' commands ([`ContextCommand`], DAOLib dev/GUI.md's
//! fscommand table), each game mode's group ([`mode_group`]), the tutorial's ([`training_group`]) and the cursor's
//! ([`explore_update_input_context`] in the explore and combat modes, [`update_input_context`] in the others). The mode
//! switch and the frame apply them (explore.rs); the app hands in the movies' commands and what the pick found.

use super::modes::{InputModes, Slot};
use super::tables::Group;
use crate::gui::GameMode;

/// A movie's fscommand on the input's groups (DAOLib dev/GUI.md's fscommand table), each with the group's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextCommand {
    /// `CreateContext` (0x0051BF70): the group made.
    Create(String),
    /// `PushContext` (0x005205A0).
    Push(String),
    /// `PopContext` (0x0051FA40).
    Pop(String),
    /// `ActivateContext` (0x0051C000): into the set.
    Activate(String),
    /// `DeactivateContext` (0x0051C090): out of the set.
    Deactivate(String),
    /// `EnableGameMessage` (0x0051C1B0): the group and the text it lets through.
    Enable(String, String),
    /// `BlockGameMessage` (0x0051C2A0): the group and the text it stops.
    Block(String, String),
    /// `BlockGameMessagesByDefault` (0x0051C390): the group, made if there is none, stops every text it does not allow.
    BlockByDefault(String),
}

impl ContextCommand {
    /// The fscommand of this name with its argument (`"<context> <message text>"` for the two messages', the text
    /// keeping its spaces), if it is one of these.
    pub fn parse(name: &str, raw: &str) -> Option<Self> {
        let args = raw.trim();
        Some(match name {
            "CreateContext" => Self::Create(args.to_owned()),
            "PushContext" => Self::Push(args.to_owned()),
            "PopContext" => Self::Pop(args.to_owned()),
            "ActivateContext" => Self::Activate(args.to_owned()),
            "DeactivateContext" => Self::Deactivate(args.to_owned()),
            "EnableGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Enable(group, text)
            }
            "BlockGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Block(group, text)
            }
            "BlockGameMessagesByDefault" => Self::BlockByDefault(args.to_owned()),
            _ => return None,
        })
    }

    /// `EnableGameMessage`'s (0x0051C1B0) and `BlockGameMessage`'s (0x0051C2A0) split of its argument, untrimmed: the
    /// group is what comes before the first space (`wstring::find` 0x0051C1FD, 0x0051C2ED), the text all after it. With no space the find gives npos, so the group is
    /// the whole argument and, npos + 1 wrapping to 0, so is the text.
    fn group_and_text(args: &str) -> (String, String) {
        let (group, text) = args.split_once(' ').unwrap_or((args, args));
        (group.to_owned(), text.to_owned())
    }
}

/// One of the movies' commands applied. A name no group has is dropped by all but `CreateContext`, the three messages',
/// `EnableGameMessage`, `BlockGameMessage` and `BlockGameMessagesByDefault`, which make it, and `PushContext` and
/// `PopContext`, whose stack holds names.
pub fn apply(modes: &mut InputModes, command: ContextCommand) {
    match command {
        ContextCommand::Create(name) => _ = modes.create(&name),
        ContextCommand::Push(name) => modes.push_context(&name),
        ContextCommand::Pop(name) => modes.pop_context(&name),
        ContextCommand::Activate(name) => {
            if let Some(g) = modes.named(&name) {
                modes.push(g);
            }
        }
        ContextCommand::Deactivate(name) => {
            if let Some(g) = modes.named(&name) {
                modes.pop(g);
            }
        }
        // `InputModes::Group` (0x00890C60) reaches the group through `GroupAt` (0x008909D0), the map's `operator[]`:
        // a name no group has is made one.
        ContextCommand::Enable(name, text) => {
            let g = modes.create(&name);
            modes.allow_text(g, &text);
        }
        ContextCommand::Block(name, text) => {
            let g = modes.create(&name);
            modes.bar_text(g, &text);
        }
        // `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0), which makes a name no
        // group has (0x00890A3F to 0x00890A73); the flag is then set on the new group (0x0051C3E9).
        ContextCommand::BlockByDefault(name) => {
            let g = modes.create(&name);
            modes.block_game_messages_by_default(g);
        }
    }
}

/// `GUI::ScaleformManager::SetKeyboardFilter` (0x005110F0)'s input group, for the filter it is given: an empty one (its
/// length +0x14 zero, 0x0051111B) pops `GUITextInput` (`Pop` 0x0088F8B0 at 0x00511143), any other pushes it (`Push`
/// 0x00890D40 at 0x0051116B), by name, as `ActivateContext` and `DeactivateContext` do. The filter is then stored
/// (0x00511188), whichever it was.
pub fn set_keyboard_filter(filter: &str) -> ContextCommand {
    let group = Group::GUITextInput.name().to_owned();
    if filter.is_empty() {
        ContextCommand::Deactivate(group)
    } else {
        ContextCommand::Activate(group)
    }
}

/// `GuiExternal::FilterKeyboardInput` (0x0051C760): with exactly one argument (0x0051C78F) its string is the keyboard
/// filter, given to [`set_keyboard_filter`]; the filter to store and the group's command. Any other count, nothing.
pub fn filter_keyboard_input(arg_count: usize, filter: &str) -> Option<(String, ContextCommand)> {
    (arg_count == 1).then(|| (filter.to_owned(), set_keyboard_filter(filter)))
}

/// A game mode's group (each mode's Enter, 0x00890CA0 with its class's name); none for loading and the invalid mode.
pub fn mode_group(mode: GameMode, level_up: bool) -> Option<Group> {
    Some(match mode {
        GameMode::Explore => Group::GameModeExplore,
        GameMode::Combat => Group::GameModeCombat,
        GameMode::Dead => Group::GameModeDead,
        GameMode::Gui => Group::GameModeGUI,
        GameMode::Dialog => Group::GameModeDialog,
        GameMode::Cutscene => Group::GameModeCutscene,
        GameMode::FlyCam => Group::GameModeFlyCam,
        GameMode::Fixed => Group::GameModeFixed,
        GameMode::Pregame => Group::GameModePregame,
        GameMode::Movie => Group::GameModeMovie,
        GameMode::CharGen if level_up => Group::GameModeCharGenLevelUp,
        GameMode::CharGen => Group::GameModeCharGen,
        GameMode::PartyPicker => Group::GameModePartyPicker,
        GameMode::Loading | GameMode::Invalid => return None,
    })
}

/// What the tutorial's input group does this frame (`Some(true)` push, `Some(false)` pop): `SetTrainingMode` (0x00692E90) pushes
/// `TrainingTutorialMode` when a session begins (`was` 0, `training` not) in explore or combat (the game mode 0 or 1, 0x00692F7B),
/// Explore's Enter (`entered`) pushes it while the mode is set, and a session ending (`training` 0 after one) pops it.
pub fn training_group(entered: bool, mode: GameMode, training: i32, was: i32) -> Option<bool> {
    if training == 0 {
        return (was != 0).then_some(false);
    }
    (mode.is_explore_or_combat() && (entered || was == 0)).then_some(true)
}

/// `GameMode::UpdateInputContext` (0x00694730), the cursor's group in every mode but explore and combat: with the pointer
/// over the interface (its slot 0x11C, the CALL at 0x00694766) `CursorOverGUI` is activated in the cursor's slot
/// (0x0069479B), else deactivated from it (0x006947D0), so a cursor group the explore mode left stays.
pub fn update_input_context(modes: &mut InputModes, over_gui: bool) {
    if over_gui {
        modes.activate(Slot::Cursor, Group::CursorOverGUI);
    } else {
        modes.deactivate(Slot::Cursor, Group::CursorOverGUI);
    }
}

/// What the explore mode's cursor context is chosen from, each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExploreCursor {
    /// The camera's look latched (the explore camera controller's +0x10 is 1, 0x0071015D).
    pub look: bool,
    /// A drag-select box up (`s_dragSelecting` 0x00C35E75).
    pub dragging: bool,
    /// The pointer over the interface (its slot 0x11C).
    pub over_gui: bool,
    /// The cursor object (+0xCC), a portrait's creature among them; one with no object counts as none (`GetObjectById`).
    pub object: Option<u32>,
    /// The pick's record there (+0xD0, which `UpdateCursor` 0x0070F270 keeps for ground alone) and its walkable byte set
    /// (+0xD4).
    pub walkable_ground: bool,
    /// While an ability is aimed (`g_abilityTargeting`): `AimRecordValid`'s answer for the pick's record (+0xD0,
    /// 0x0070F030) and the aim's target type (`GetAimTargetType` 0x0070ABE0).
    pub aim: Option<(bool, i32)>,
}

/// The cursor's group and whether `s_movePressed` (0x00C35E77) is cleared this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorContext {
    pub group: Group,
    pub disarm: bool,
}

/// Whether a creature under the cursor makes the party's group (`CursorOverPartyMember`, or `CursorOverPortrait` over the
/// interface) in [`explore_update_input_context`] (0x00710120): the controlled creature, dead or alive, else a living one
/// in the party (`IsInParty` 0x00631830). Only these contexts bind `SelectPartyMemberUnderCursorMessage` (0x0070C0B0).
pub fn is_cursor_party_member(w: &crate::world::World, id: u32) -> bool {
    id == crate::game::party::selection::controlled(w)
        || (!w.creature_dead(id) && crate::game::party::membership::in_party(w, id))
}

/// `GameModeExplore::UpdateInputContext` (0x00710120), the combat mode's too: the cursor's group, the first that holds of
///
/// - the camera's look, `CursorLookMode`, and a box dragged, `DragSelectMode`: both clear the pre-move byte and end there
///   (0x0071016C, 0x007101CC, the JMPs to 0x007108EB);
/// - the interface with no cursor object: `TargetingModeOverGUI` while aiming, else `CursorOverGUI` (0x0071025B);
/// - the aim: `TargetingModeOverValidTarget` where `AimRecordValid` takes the pick's record or `ValidTarget` the cursor
///   object (0x00710312, 0x00710329; no object is refused, 0x0070D557), else `TargetingModeOverInvalidTarget`;
/// - no object: `CursorOverStaticGeometry` over walkable ground, else `CursorOverNull` (0x0071082F);
/// - a creature (type 6): the controlled one, then a living party member (`IsInParty` 0x00631830), `CursorOverPortrait` over
///   the interface else `CursorOverPartyMember`; any other dead one (slot 0x1D0) `CursorOverUsableObject`; a hostile one
///   (its cached IsHostile attribute, +0x4E8, read at 0x007105C0 and 0x00710621: the byte the group's change and the
///   hostility refresh write, not a hostility worked out now) `CursorOverHostileNPC`, else `CursorOverFriendlyNPC`;
/// - a placeable (type 10): `CursorOverUsableObject` with its interactive byte (+0x42C, which the object's constructor
///   makes 1 at 0x006999AF until a template or a script changes it), else `CursorOverNull`; any other object `CursorOverNull`.
///
/// An aim clears the byte (0x00710228), and every choice but the first two clears it unless the ground is walkable
/// (0x007108D2-0x007108E4). The byte is never set here.
pub fn explore_update_input_context(w: &crate::world::World, c: &ExploreCursor) -> CursorContext {
    if c.look || c.dragging {
        let group = if c.look {
            Group::CursorLookMode
        } else {
            Group::DragSelectMode
        };
        return CursorContext { group, disarm: true };
    }
    let object = c.object.and_then(|id| w.get(id).map(|o| (id, o)));
    let group = if c.over_gui && object.is_none() {
        if c.aim.is_some() {
            Group::TargetingModeOverGUI
        } else {
            Group::CursorOverGUI
        }
    } else if let Some((record_valid, target_type)) = c.aim {
        let valid = record_valid
            || object.is_some_and(|(id, _)| crate::gui::explore_targeting::valid_target(w, id, target_type));
        if valid {
            Group::TargetingModeOverValidTarget
        } else {
            Group::TargetingModeOverInvalidTarget
        }
    } else {
        match object {
            None if c.walkable_ground => Group::CursorOverStaticGeometry,
            None => Group::CursorOverNull,
            Some((id, o)) if o.kind == crate::world::state::object::ObjectType::Creature => {
                let party_group = if c.over_gui {
                    Group::CursorOverPortrait
                } else {
                    Group::CursorOverPartyMember
                };
                if is_cursor_party_member(w, id) {
                    party_group
                } else if w.creature_dead(id) {
                    Group::CursorOverUsableObject
                } else if crate::gui::explore_actions::is_hostile(w, id) {
                    Group::CursorOverHostileNPC
                } else {
                    Group::CursorOverFriendlyNPC
                }
            }
            Some((id, o)) if o.kind == crate::world::state::object::ObjectType::Placeable => {
                if w.standing(id).is_some_and(crate::world::interact::interactive) {
                    Group::CursorOverUsableObject
                } else {
                    Group::CursorOverNull
                }
            }
            Some(_) => Group::CursorOverNull,
        }
    };
    CursorContext {
        group,
        disarm: c.aim.is_some() || !c.walkable_ground,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a tutorial session's number.
    const SESSION: i32 = 3;

    /// A world with a living controlled hero, a living party member, a living friend, a living foe (another group with a
    /// hostile reaction), a dead stranger and a placeable.
    struct Cast {
        w: crate::world::World,
        hero: u32,
        member: u32,
        friend: u32,
        foe: u32,
        corpse: u32,
        placeable: u32,
    }

    fn cast() -> Cast {
        use crate::world::state::object::ObjectType::Creature;
        use crate::world::state::object::ObjectType::Placeable;
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let area = w.place(hero).map_or(0, |o| o.area);
        let at = crate::math::Vec3::ZERO;
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        w.party_state.selection.put(&[hero]);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        let member = w.add(Creature, "member", "member", area, at);
        crate::game::party::membership::set_follower_state(&mut w, member, 1);
        let friend = w.add(Creature, "friend", "friend", area, at);
        let foe = w.add(Creature, "foe", "foe", area, at);
        let foe_side = &mut w.standing_mut(foe).unwrap().allegiance;
        foe_side.group = 1;
        foe_side.reaction_override = Some(1);
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .hostility
            .is_hostile = true;
        let corpse = w.add(Creature, "corpse", "corpse", area, at);
        for living in [hero, member, friend, foe] {
            crate::test_support::set_health(&mut w, living, 10.0);
        }
        crate::test_support::set_health(&mut w, corpse, 0.0);
        let placeable = w.add(Placeable, "p", "p", area, at);
        Cast {
            w,
            hero,
            member,
            friend,
            foe,
            corpse,
            placeable,
        }
    }

    fn over(object: u32) -> ExploreCursor {
        ExploreCursor {
            object: Some(object),
            ..Default::default()
        }
    }

    fn group(w: &crate::world::World, c: ExploreCursor) -> Group {
        explore_update_input_context(w, &c).group
    }

    /// 0x0071015D-0x007101B5: the camera's look is `CursorLookMode` and clears the pre-move byte, before the drag, the
    /// interface, the aim or the object are asked.
    #[test]
    fn update_input_context_0x00710120_the_look_comes_first() {
        let c = cast();
        let look = ExploreCursor {
            look: true,
            dragging: true,
            over_gui: true,
            object: Some(c.foe),
            aim: Some((true, 0)),
            ..Default::default()
        };
        assert_eq!(
            explore_update_input_context(&c.w, &look),
            CursorContext {
                group: Group::CursorLookMode,
                disarm: true
            }
        );
    }

    /// 0x007101BA-0x00710215: a drag-select box with no look is `DragSelectMode` and clears the byte.
    #[test]
    fn update_input_context_0x00710120_a_drag_is_drag_select_mode() {
        let c = cast();
        let drag = ExploreCursor {
            dragging: true,
            over_gui: true,
            aim: Some((true, 0)),
            ..Default::default()
        };
        assert_eq!(
            explore_update_input_context(&c.w, &drag),
            CursorContext {
                group: Group::DragSelectMode,
                disarm: true
            }
        );
    }

    /// The JMPs to 0x007108EB at 0x007101B5 and 0x00710215: the look and the drag skip the closing ground test, so they clear
    /// the byte even over walkable ground.
    #[test]
    fn update_input_context_0x00710120_the_early_exits_clear_the_byte_over_walkable_ground() {
        let c = cast();
        for (look, dragging) in [(true, false), (false, true)] {
            let scene = ExploreCursor {
                look,
                dragging,
                walkable_ground: true,
                ..Default::default()
            };
            assert!(explore_update_input_context(&c.w, &scene).disarm);
        }
    }

    /// 0x00710224-0x00710228: an aim clears the byte, even over walkable ground; without the aim walkable ground keeps it.
    #[test]
    fn update_input_context_0x00710120_an_aim_clears_the_byte_over_walkable_ground() {
        let c = cast();
        let ground = ExploreCursor {
            walkable_ground: true,
            ..Default::default()
        };
        assert!(!explore_update_input_context(&c.w, &ground).disarm);
        let aimed = ExploreCursor {
            aim: Some((true, 0)),
            ..ground
        };
        assert!(explore_update_input_context(&c.w, &aimed).disarm);
    }

    /// 0x0071025B-0x007102ED: over the interface with no cursor object, `TargetingModeOverGUI` while aiming, else
    /// `CursorOverGUI`; an id with no object counts as none.
    #[test]
    fn update_input_context_0x00710120_the_interface_with_no_object() {
        let c = cast();
        let gui = ExploreCursor {
            over_gui: true,
            walkable_ground: true,
            ..Default::default()
        };
        assert_eq!(group(&c.w, gui), Group::CursorOverGUI);
        assert_eq!(
            group(
                &c.w,
                ExploreCursor {
                    aim: Some((true, 0)),
                    ..gui
                }
            ),
            Group::TargetingModeOverGUI
        );
        assert_eq!(
            group(
                &c.w,
                ExploreCursor {
                    object: Some(9999),
                    ..gui
                }
            ),
            Group::CursorOverGUI
        );
    }

    /// 0x00710263: over the interface a cursor object (a portrait's creature) decides as it would elsewhere.
    #[test]
    fn update_input_context_0x00710120_a_portraits_creature_over_the_interface_is_judged() {
        let c = cast();
        let portrait = ExploreCursor {
            over_gui: true,
            ..over(c.member)
        };
        assert_eq!(group(&c.w, portrait), Group::CursorOverPortrait);
        let aimed = ExploreCursor {
            aim: Some((false, crate::gui::explore_targeting::TARGET_FRIENDLY)),
            ..portrait
        };
        assert_eq!(group(&c.w, aimed), Group::TargetingModeOverValidTarget);
    }

    /// 0x00710304-0x007103AD: while aiming, valid when `AimRecordValid` takes the ground record or `ValidTarget` the cursor
    /// object, else invalid.
    #[test]
    fn update_input_context_0x00710120_the_aim_judges_the_record_then_the_object() {
        use crate::gui::explore_targeting::{TARGET_HOSTILE, TARGET_PLACEABLE};
        let c = cast();
        let aim = |record: bool, target_type: i32, object: Option<u32>| ExploreCursor {
            aim: Some((record, target_type)),
            object,
            ..Default::default()
        };
        assert_eq!(group(&c.w, aim(true, 0, None)), Group::TargetingModeOverValidTarget);
        assert_eq!(group(&c.w, aim(false, 0, None)), Group::TargetingModeOverInvalidTarget);
        assert_eq!(
            group(&c.w, aim(false, TARGET_PLACEABLE, Some(c.placeable))),
            Group::TargetingModeOverValidTarget
        );
        assert_eq!(
            group(&c.w, aim(false, TARGET_HOSTILE, Some(c.placeable))),
            Group::TargetingModeOverInvalidTarget
        );
        assert_eq!(
            group(&c.w, aim(true, TARGET_HOSTILE, Some(c.placeable))),
            Group::TargetingModeOverValidTarget
        );
    }

    /// 0x0071082F-0x007108BB: no aim and no object: walkable ground is `CursorOverStaticGeometry`, else `CursorOverNull`.
    #[test]
    fn update_input_context_0x00710120_no_object_is_static_geometry_over_walkable_ground() {
        let c = cast();
        let ground = ExploreCursor {
            walkable_ground: true,
            ..Default::default()
        };
        assert_eq!(group(&c.w, ground), Group::CursorOverStaticGeometry);
        assert_eq!(group(&c.w, ExploreCursor::default()), Group::CursorOverNull);
    }

    /// 0x007103DC-0x00710481: the controlled creature is a party member, a portrait over the interface, even dead.
    #[test]
    fn update_input_context_0x00710120_the_controlled_creature_is_a_party_member_even_dead() {
        let mut c = cast();
        assert_eq!(group(&c.w, over(c.hero)), Group::CursorOverPartyMember);
        let portrait = ExploreCursor {
            over_gui: true,
            ..over(c.hero)
        };
        assert_eq!(group(&c.w, portrait), Group::CursorOverPortrait);
        crate::test_support::set_health(&mut c.w, c.hero, 0.0);
        assert!(c.w.creature_dead(c.hero));
        assert_eq!(group(&c.w, over(c.hero)), Group::CursorOverPartyMember);
    }

    /// 0x0071049B-0x007104E3: any other dead creature is `CursorOverUsableObject`, a party member too.
    #[test]
    fn update_input_context_0x00710120_another_dead_creature_is_usable() {
        let mut c = cast();
        assert_eq!(group(&c.w, over(c.corpse)), Group::CursorOverUsableObject);
        crate::test_support::set_health(&mut c.w, c.member, 0.0);
        assert!(c.w.creature_dead(c.member));
        assert_eq!(group(&c.w, over(c.member)), Group::CursorOverUsableObject);
    }

    /// 0x00710503-0x007105B2: a living party member not controlled is a party member, a portrait over the interface.
    #[test]
    fn update_input_context_0x00710120_a_living_member_is_a_party_member() {
        let c = cast();
        assert_eq!(group(&c.w, over(c.member)), Group::CursorOverPartyMember);
        let portrait = ExploreCursor {
            over_gui: true,
            ..over(c.member)
        };
        assert_eq!(group(&c.w, portrait), Group::CursorOverPortrait);
    }

    /// `SelectPartyMemberUnderCursorMessage` (0x0070C0B0) is bound only under the party contexts 0x00710120 gives: the
    /// controlled creature even dead, a living member; not a dead member, a stranger, a corpse or a placeable.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_is_reached_over_the_party_contexts_only() {
        let mut c = cast();
        for id in [c.hero, c.member] {
            assert!(is_cursor_party_member(&c.w, id), "{id}");
            assert_eq!(group(&c.w, over(id)), Group::CursorOverPartyMember);
        }
        for id in [c.friend, c.foe, c.corpse, c.placeable] {
            assert!(!is_cursor_party_member(&c.w, id), "{id}");
        }
        crate::test_support::set_health(&mut c.w, c.member, 0.0);
        assert!(
            !is_cursor_party_member(&c.w, c.member),
            "a dead member is a usable object"
        );
        crate::test_support::set_health(&mut c.w, c.hero, 0.0);
        assert!(
            is_cursor_party_member(&c.w, c.hero),
            "the controlled creature, even dead"
        );
    }

    /// 0x007105CB-0x00710674: a living creature outside the party is hostile or friendly by its hostility.
    #[test]
    fn update_input_context_0x00710120_a_stranger_is_hostile_or_friendly() {
        let c = cast();
        assert_eq!(group(&c.w, over(c.foe)), Group::CursorOverHostileNPC);
        assert_eq!(group(&c.w, over(c.friend)), Group::CursorOverFriendlyNPC);
    }

    /// While a creature's cached IsHostile attribute is clear, the explore mode's input context shall take it as a
    /// friendly creature even where its group has turned hostile since; with the attribute set, as a hostile one.
    /// [UpdateInputContext 0x00710120: the reads of +0x4E8 at 0x007105C0 and 0x00710621]
    #[test]
    fn the_cursors_context_reads_the_creatures_cached_hostile_attribute() {
        let mut c = cast();
        let controlled = crate::game::party::selection::controlled(&c.w);
        let cached = |w: &mut crate::world::World, id: u32, hostile: bool| {
            crate::test_support::creature_data_mut(w.get_mut(id).unwrap())
                .hostility
                .is_hostile = hostile;
        };
        cached(&mut c.w, c.foe, false);
        assert!(
            crate::game::combat::hostile_to(&c.w, controlled, c.foe),
            "hostile as worked out now"
        );
        assert_eq!(group(&c.w, over(c.foe)), Group::CursorOverFriendlyNPC);
        cached(&mut c.w, c.friend, true);
        assert!(!crate::game::combat::hostile_to(&c.w, controlled, c.friend));
        assert_eq!(group(&c.w, over(c.friend)), Group::CursorOverHostileNPC);
    }

    /// 0x0071070B-0x007107A1: a placeable is usable with its interactive byte (1 from the constructor), else nothing.
    #[test]
    fn update_input_context_0x00710120_a_placeable_is_usable_by_its_interactive_byte() {
        let mut c = cast();
        assert_eq!(group(&c.w, over(c.placeable)), Group::CursorOverUsableObject);
        c.w.standing_mut(c.placeable).unwrap().interaction.interactive = false;
        assert_eq!(group(&c.w, over(c.placeable)), Group::CursorOverNull);
    }

    /// 0x007106C2, 0x007107A6, 0x007107EF: an object neither a creature nor a placeable is `CursorOverNull`, walkable ground
    /// or not.
    #[test]
    fn update_input_context_0x00710120_any_other_object_is_null() {
        let mut c = cast();
        let area = c.w.module();
        let item = c.w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            crate::math::Vec3::ZERO,
        );
        let trigger = c.w.add(
            crate::world::state::object::ObjectType::Trigger,
            "t",
            "t",
            area,
            crate::math::Vec3::ZERO,
        );
        for id in [item, trigger] {
            let scene = ExploreCursor {
                walkable_ground: true,
                ..over(id)
            };
            assert_eq!(group(&c.w, scene), Group::CursorOverNull);
        }
    }

    /// 0x007108D2-0x007108E4: after any choice but the look and the drag, the byte is cleared unless the ground is walkable;
    /// it is never set.
    #[test]
    fn update_input_context_0x00710120_closes_by_clearing_the_byte_off_walkable_ground() {
        let c = cast();
        for object in [None, Some(c.foe), Some(c.placeable)] {
            for over_gui in [false, true] {
                let scene = ExploreCursor {
                    over_gui,
                    object,
                    ..Default::default()
                };
                assert!(explore_update_input_context(&c.w, &scene).disarm);
                let walkable = ExploreCursor {
                    walkable_ground: true,
                    ..scene
                };
                assert!(!explore_update_input_context(&c.w, &walkable).disarm);
            }
        }
    }

    /// The movies' commands applied to the gate as the app's interface system applies them at a frame's start.
    fn apply(mut modes: InputModes, commands: Vec<ContextCommand>) -> InputModes {
        for command in commands {
            super::apply(&mut modes, command);
        }
        modes
    }

    /// `GameModePartyPicker::Leave` (0x0076BEC0): `InputModes::Deactivate` (0x0076C12D) of the group named
    /// "GameModePartyPicker" (0x00B12F6C), the one its Enter activated (0x0076CF9C): once the mode has switched away, the
    /// group in force is the next mode's, never the picker's.
    #[test]
    fn game_mode_party_picker_leave_0x0076bec0_drops_the_pickers_input_group() {
        assert_eq!(
            mode_group(GameMode::PartyPicker, false),
            Some(Group::GameModePartyPicker)
        );
        assert_eq!(
            mode_group(GameMode::PartyPicker, true),
            Some(Group::GameModePartyPicker)
        );
        for next in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
        ] {
            let group = mode_group(next, false);
            assert!(group.is_some());
            assert_ne!(group, Some(Group::GameModePartyPicker));
        }
    }

    /// `GameModePartyPicker::Enter` (0x0076CF40): `InputModes::Activate` (0x00890CA0 at 0x0076CF9C) of the group named
    /// "GameModePartyPicker" (0x00B12F6C).
    #[test]
    fn game_mode_party_picker_enter_0x0076cf40_activates_the_pickers_group() {
        assert_eq!(
            mode_group(GameMode::PartyPicker, false),
            Some(Group::GameModePartyPicker)
        );
        assert_eq!(Group::GameModePartyPicker.name(), "GameModePartyPicker");
    }

    /// `GameModePregame::Enter` (0x0064CB50): `InputModes::Activate` (0x00890CA0 at 0x0064CBDA) of the group named
    /// "GameModePregame" (0x00B06C18), with or without a level-up byte.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_activates_the_pregame_group() {
        assert_eq!(mode_group(GameMode::Pregame, false), Some(Group::GameModePregame));
        assert_eq!(mode_group(GameMode::Pregame, true), Some(Group::GameModePregame));
        assert_eq!(Group::GameModePregame.name(), "GameModePregame");
    }

    /// `GameModeDialog::BeginConversation` (0x006913E0): `InputModes::Activate` (0x00691716) of the group named
    /// "GameModeDialog" (0x00B0E600), with or without a level-up under way.
    #[test]
    fn begin_conversation_0x006913e0_activates_the_game_mode_dialog_group() {
        assert_eq!(mode_group(GameMode::Dialog, false), Some(Group::GameModeDialog));
        assert_eq!(mode_group(GameMode::Dialog, true), Some(Group::GameModeDialog));
        assert_eq!(Group::GameModeDialog.name(), "GameModeDialog");
    }

    /// `InputModes::Deactivate` (0x00890DB0 at 0x0076E347) of "GameModeDead" (0x00B134E4) from slot 0: the dead mode's
    /// group leaves the game mode's slot, and another group there stays.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_deactivates_only_the_dead_group() {
        use crate::input::contexts::mode_group;
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::Group;
        let group = mode_group(GameMode::Dead, false).unwrap();
        assert_eq!(group, Group::GameModeDead);
        assert_eq!(group.name(), "GameModeDead");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, group);
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), None);
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
    }

    fn block_by_default(name: &str) -> ContextCommand {
        ContextCommand::parse("BlockGameMessagesByDefault", name).unwrap()
    }

    /// `GameModeGUI::Leave` (0x007188C0): `InputModes::Deactivate` (0x00718916) of the group named "GameModeGUI" (0x00B133C0),
    /// the group the mode's enter activated: the GUI mode's group is GameModeGUI, whether or not a level-up is under way.
    #[test]
    fn gui_leave_0x007188c0_deactivates_the_game_mode_gui_group() {
        assert_eq!(mode_group(GameMode::Gui, false), Some(Group::GameModeGUI));
        assert_eq!(mode_group(GameMode::Gui, true), Some(Group::GameModeGUI));
    }

    /// `GameModeGUI::Enter` (0x007187D0): `InputModes::Activate` (0x00890CA0 at 0x00718847) of the group named "GameModeGUI"
    /// (0x00B133C0) in slot 0 (0x00718838), the game mode's, with or without a level-up under way.
    #[test]
    fn game_mode_gui_enter_0x007187d0_activates_the_game_mode_gui_group() {
        assert_eq!(mode_group(GameMode::Gui, false), Some(Group::GameModeGUI));
        assert_eq!(mode_group(GameMode::Gui, true), Some(Group::GameModeGUI));
        assert_eq!(Group::GameModeGUI.name(), "GameModeGUI");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, mode_group(GameMode::Gui, false).unwrap());
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeGUI.into()));
    }

    /// `GameModeFlyCam::Leave` (0x0076D560): `InputModes::Deactivate` (0x0076D5AF) of the group named "GameModeFlyCam"
    /// (0x00B133D8) from slot 0 (0x0076D59A), the game mode's: the fly camera's group leaves that slot empty.
    #[test]
    fn game_mode_fly_cam_leave_0x0076d560_deactivates_the_fly_cam_group() {
        assert_eq!(mode_group(GameMode::FlyCam, false), Some(Group::GameModeFlyCam));
        assert_eq!(Group::GameModeFlyCam.name(), "GameModeFlyCam");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeFlyCam);
        modes.deactivate(Slot::GameMode, mode_group(GameMode::FlyCam, false).unwrap());
        assert_eq!(modes.slot(Slot::GameMode), None);
    }

    /// `Deactivate` (0x00890DB0) empties the slot only when it holds the named group: the fly camera's leave keeps a
    /// different group in the game mode's slot, and does not touch the interface's slot.
    #[test]
    fn game_mode_fly_cam_leave_0x0076d560_keeps_another_group_in_the_slot() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Interface, Group::GameModeFlyCam);
        modes.deactivate(Slot::GameMode, Group::GameModeFlyCam);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
        assert_eq!(modes.slot(Slot::Interface), Some(Group::GameModeFlyCam.into()));
    }

    /// The enter's push of `TrainingTutorialMode` (0x0070EA6D) where a training is under way, in explore and in combat, even
    /// with the session not new; none without one.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pushes_the_training_group_for_a_session() {
        assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
        assert_eq!(training_group(true, GameMode::Combat, SESSION, SESSION), Some(true));
        assert_eq!(training_group(true, GameMode::Explore, 0, 0), None);
    }

    /// `InputModes::Activate("GameModeExplore")` (0x0070E8C8): the explore mode's group.
    #[test]
    fn game_mode_explore_enter_0x0070e820_activates_the_explore_group() {
        assert_eq!(mode_group(GameMode::Explore, false), Some(Group::GameModeExplore));
    }

    /// 0x0051C3E9 sets the named group's byte +0: once it is on, the texts it allows still pass and every other text is
    /// barred, even one another group on allows.
    #[test]
    fn block_game_messages_by_default_bars_every_text_the_group_does_not_allow() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(b, "Y");
        modes.push(a);
        modes.push(b);
        assert!(modes.allows_text("X"));
        assert!(modes.allows_text("Y"));
        let modes = apply(modes, vec![block_by_default("A")]);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Y"));
    }

    /// `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0, the insert 0x00890A3F to
    /// 0x00890A73): a name no group has is made, empty, with the byte set, so it bars every text once it is on.
    #[test]
    fn block_game_messages_by_default_makes_a_group_no_name_has() {
        let mut modes = InputModes::default();
        assert_eq!(modes.named("New"), None);
        let b = modes.create("B");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("New")]);
        let new = modes.named("New").expect("the group is made");
        // Made, not put on.
        assert!(modes.allows_text("Y"));
        modes.push(new);
        assert!(!modes.allows_text("Y"));
    }

    /// Only byte +0 is written: the group's allowed and barred texts, the other groups' rules and which groups are on
    /// stay as they were (a group not on still bars nothing).
    #[test]
    fn block_game_messages_by_default_keeps_the_other_rules_and_what_is_on() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(a, "Z");
        modes.bar_text(a, "Z");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("A")]);
        assert_eq!(modes.named("A"), Some(a));
        // "A" is not on, and "B" bars no more than before.
        assert!(modes.allows_text("Y"));
        assert!(!modes.allows_text("W"));
        modes.pop(b);
        assert!(!modes.allows_text("Y"));
        modes.push(a);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Z"));
    }

    /// The tutorial's input group follows `SetTrainingMode`: pushed when a session begins in explore or combat and when explore or
    /// combat is entered while it is set, never in another mode, popped when the session ends.
    #[test]
    fn training_tutorial_mode_is_pushed_by_a_session_in_explore_or_combat_and_popped_when_it_ends() {
        assert_eq!(training_group(false, GameMode::Explore, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Combat, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Dialog, SESSION, 0), None);
        assert_eq!(training_group(true, GameMode::Dialog, SESSION, SESSION), None);
        assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
        assert_eq!(training_group(false, GameMode::Explore, SESSION, SESSION), None);
        assert_eq!(training_group(false, GameMode::Explore, 0, SESSION), Some(false));
        assert_eq!(training_group(false, GameMode::Explore, 0, 0), None);
    }

    /// `GameModeCutscene::Leave` (0x00692450) deactivates `"GameModeCutscene"` from the game mode's slot, slot 0
    /// (`InputModes::Deactivate` 0x00890DB0, the CALL at 0x00692685): the cut's skip message is no longer let through.
    #[test]
    fn leave_0x00692450_deactivates_the_cutscenes_group() {
        use super::super::modes::Slot;
        let group = mode_group(GameMode::Cutscene, false).unwrap();
        assert_eq!(group, Group::GameModeCutscene);
        assert_eq!(group.name(), "GameModeCutscene");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, group);
        assert!(modes.allows_text("SkipCutsceneMessage"));
        modes.deactivate(Slot::GameMode, group);
        assert!(!modes.allows_text("SkipCutsceneMessage"));
    }

    /// `GameModeCutscene::Enter` (0x00692980) activates `"GameModeCutscene"` in the game mode's slot, slot 0
    /// (`InputModes::Activate` 0x00890CA0, the CALL at 0x00692C36), in place of the mode before: the skip message goes
    /// through and explore's save no longer does.
    #[test]
    fn enter_0x00692980_activates_the_cutscenes_group_in_place_of_explores() {
        use super::super::modes::Slot;
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, mode_group(GameMode::Explore, false).unwrap());
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.activate(Slot::GameMode, mode_group(GameMode::Cutscene, false).unwrap());
        assert!(modes.allows_text("SkipCutsceneMessage"));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// The cursor's slot (slot 2, `PUSH 2` at 0x0069478C and 0x006947C1) as a group.
    fn cursor(modes: &InputModes) -> Option<super::super::modes::GroupId> {
        modes.slot(Slot::Cursor)
    }

    /// 0x00694730 over the interface: `CursorOverGUI` goes into the cursor's slot (Activate, 0x0069479B), in place of
    /// the group the explore mode left there.
    #[test]
    fn update_input_context_0x00694730_over_the_interface_puts_cursor_over_gui() {
        let mut modes = InputModes::default();
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverGUI.into()));
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverHostileNPC);
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverGUI.into()));
    }

    /// Activate (0x00890CA0) refuses a group in the set: with `CursorOverGUI` pushed, the cursor's slot keeps its group.
    #[test]
    fn update_input_context_0x00694730_leaves_the_slot_when_cursor_over_gui_is_pushed() {
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
        modes.push(Group::CursorOverGUI);
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverFriendlyNPC.into()));
        assert!(modes.is_pushed(Group::CursorOverGUI));
    }

    /// 0x00694730 off the interface: `CursorOverGUI` is taken from the cursor's slot (Deactivate, 0x006947D0), leaving
    /// it empty.
    #[test]
    fn update_input_context_0x00694730_off_the_interface_takes_cursor_over_gui() {
        let mut modes = InputModes::default();
        update_input_context(&mut modes, true);
        update_input_context(&mut modes, false);
        assert_eq!(cursor(&modes), None);
    }

    /// Deactivate (0x00890DB0) empties the slot only when it holds the group: the explore mode's cursor group stays
    /// through the other modes when the pointer is off the interface.
    #[test]
    fn update_input_context_0x00694730_off_the_interface_keeps_another_cursor_group() {
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverHostileNPC);
        update_input_context(&mut modes, false);
        assert_eq!(cursor(&modes), Some(Group::CursorOverHostileNPC.into()));
        let mut empty = InputModes::default();
        update_input_context(&mut empty, false);
        assert_eq!(cursor(&empty), None);
    }

    /// Only the cursor's slot is touched: the game mode's and the interface's slots and the set stay as they were.
    #[test]
    fn update_input_context_0x00694730_touches_only_the_cursor_slot() {
        for over in [true, false] {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeDialog);
            modes.activate(Slot::Interface, Group::CursorOverGUI);
            modes.push(Group::PostCutsceneInputFilter);
            update_input_context(&mut modes, over);
            assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeDialog.into()));
            assert_eq!(modes.slot(Slot::Interface), Some(Group::CursorOverGUI.into()));
            assert!(modes.is_pushed(Group::PostCutsceneInputFilter));
        }
    }

    /// The input's groups after the movies' commands.
    fn run(mut modes: InputModes, commands: &[(&str, &str)]) -> InputModes {
        for (name, args) in commands {
            super::apply(
                &mut modes,
                ContextCommand::parse(name, args).expect("a context command"),
            );
        }
        modes
    }

    #[test]
    fn activate_context_turns_a_made_group_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_on_an_unknown_name_changes_nothing() {
        let modes = run(InputModes::default(), &[("ActivateContext", "MenuContext")]);
        assert_eq!(modes.named("MenuContext"), None);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_leaves_out_a_group_in_a_slot() {
        // PushContext puts the group in the interface's slot; the activate then does nothing, so once the pop empties
        // the slot the group is off.
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("PopContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_twice_is_undone_by_one_deactivate() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    /// A made group with its text, activated into the set.
    const MENU_ON: [(&str, &str); 3] = [
        ("CreateContext", "MenuContext"),
        ("EnableGameMessage", "MenuContext OpenMenuMessage"),
        ("ActivateContext", "MenuContext"),
    ];

    #[test]
    fn deactivate_context_takes_a_group_out_of_the_set() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "MenuContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_an_unknown_name_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert_eq!(modes.named("PopupContext"), None);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_a_group_not_in_the_set_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("EnableGameMessage", "PopupContext ClosePopupMessage"));
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("ClosePopupMessage"));
    }

    #[test]
    fn deactivate_context_leaves_a_group_in_a_slot_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_lets_the_text_through_its_group() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext SelectResponseMessage 3"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("SelectResponseMessage 3"));
        assert!(!modes.allows_text("SelectResponseMessage 4"));
    }

    #[test]
    fn enable_game_message_splits_at_the_first_space_untrimmed() {
        let enable = |args| ContextCommand::parse("EnableGameMessage", args);
        assert_eq!(
            enable("MenuContext SelectResponseMessage 3"),
            Some(ContextCommand::Enable(
                "MenuContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            enable("MenuContext  OpenMenuMessage "),
            Some(ContextCommand::Enable("MenuContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            enable(" MenuContext OpenMenuMessage"),
            Some(ContextCommand::Enable("".into(), "MenuContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn enable_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("EnableGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Enable(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let modes = run(
            InputModes::default(),
            &[
                ("EnableGameMessage", "OpenMenuMessage"),
                ("ActivateContext", "OpenMenuMessage"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_makes_a_group_for_an_unknown_name() {
        let modes = run(
            InputModes::default(),
            &[("EnableGameMessage", "MenuContext OpenMenuMessage")],
        );
        assert!(modes.named("MenuContext").is_some());
        assert!(!modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "MenuContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_again_keeps_the_groups_rules() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("EnableGameMessage", "MenuContext CloseMenuMessage"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(modes.allows_text("CloseMenuMessage"));
    }

    #[test]
    fn block_game_message_stops_the_text_another_group_allows() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        let mut modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
        modes = run(modes, &[("DeactivateContext", "PopupContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_splits_at_the_first_space_untrimmed() {
        let block = |args| ContextCommand::parse("BlockGameMessage", args);
        assert_eq!(
            block("PopupContext SelectResponseMessage 3"),
            Some(ContextCommand::Block(
                "PopupContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            block("PopupContext  OpenMenuMessage "),
            Some(ContextCommand::Block("PopupContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            block(" PopupContext OpenMenuMessage"),
            Some(ContextCommand::Block("".into(), "PopupContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn block_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("BlockGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Block(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "OpenMenuMessage"));
        commands.push(("ActivateContext", "OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_makes_a_group_for_an_unknown_name() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.named("PopupContext").is_some());
        assert!(modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_again_keeps_the_texts_the_group_stops() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("EnableGameMessage", "MenuContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("ActivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("CloseMenuMessage"));
    }

    /// A text `GUITextInput` allows (tables.rs's rules), so whether the group is on can be read through the gate.
    const TEXT_INPUT_TEXT: &str = "CursorMovedMessage";

    /// `FilterKeyboardInput` with this many arguments and this filter, its command applied to the gate.
    fn filter(modes: InputModes, count: usize, text: &str) -> (Option<String>, InputModes) {
        match filter_keyboard_input(count, text) {
            Some((stored, command)) => (Some(stored), apply(modes, vec![command])),
            None => (None, modes),
        }
    }

    /// 0x0051C78F: one argument, and its string is the filter stored (0x00511188), as given.
    #[test]
    fn filter_keyboard_input_with_one_argument_stores_its_string_as_the_filter() {
        let (stored, _) = filter(InputModes::default(), 1, "<>:\"/\\|?* ");
        assert_eq!(stored.as_deref(), Some("<>:\"/\\|?* "));
    }

    /// JNZ 0x0051C798: no argument or more than one, nothing stored and no group pushed or popped.
    #[test]
    fn filter_keyboard_input_with_other_than_one_argument_changes_nothing() {
        for count in [0, 2, 3] {
            assert_eq!(filter_keyboard_input(count, "abc"), None);
            assert_eq!(filter_keyboard_input(count, ""), None);
        }
        // The group a filter pushed stays on through a call with two arguments and an empty filter.
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (stored, modes) = filter(modes, 2, "");
        assert_eq!(stored, None);
        assert!(modes.allows_text(TEXT_INPUT_TEXT));
    }

    /// 0x0051111B, 0x0051116B: a filter with characters pushes `GUITextInput` into the set.
    #[test]
    fn filter_keyboard_input_with_a_filter_pushes_gui_text_input() {
        let modes = InputModes::default();
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        let (_, modes) = filter(modes, 1, "abc");
        assert!(modes.allows_text(TEXT_INPUT_TEXT));
        assert_eq!(
            set_keyboard_filter("abc"),
            ContextCommand::Activate(Group::GUITextInput.name().to_owned())
        );
    }

    /// 0x0051111B, 0x00511143: an empty filter pops `GUITextInput` and is stored, so nothing is refused.
    #[test]
    fn filter_keyboard_input_with_an_empty_filter_pops_gui_text_input_and_clears_the_filter() {
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (stored, modes) = filter(modes, 1, "");
        assert_eq!(stored.as_deref(), Some(""));
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        assert_eq!(
            set_keyboard_filter(""),
            ContextCommand::Deactivate(Group::GUITextInput.name().to_owned())
        );
    }

    /// `Push` 0x00890D40 adds to a set and `Pop` 0x0088F8B0 removes from it: two filters in a row, then one empty, leave
    /// the group off; an empty filter with the group off pops nothing else.
    #[test]
    fn filter_keyboard_input_pushes_once_however_many_filters_and_one_empty_pops_it() {
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (_, modes) = filter(modes, 1, "xyz");
        let (_, modes) = filter(modes, 1, "");
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        let modes = run(modes, &MENU_ON);
        let (_, after) = filter(modes, 1, "");
        assert!(after.allows_text("OpenMenuMessage"));
        assert!(!after.allows_text(TEXT_INPUT_TEXT));
    }
}
