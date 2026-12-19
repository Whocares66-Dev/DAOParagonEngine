//! The ability headers a creature's skill and talent lists show folded (`CCCreature`'s `MinimizedSkillHeaders` +0x70C
//! and `MinimizedTalentHeaders` +0x728, the names `CCCreature::InitMembers` 0x006B4070 gives the two members): the
//! movie folds and unfolds a header with a message to the creature, and a save keeps both lists
//! (SavegameCreatureMinimizedSkillHeaderList 0x4057, -TalentHeaderList 0x4058, each element its
//! SavegameCreatureAbilityHeaderID 0x4059).

use crate::game::abilities::held::SKILL;
use crate::world::World;
use bevy_ecs::component::Component;

/// The headers a creature's lists show folded, in the order they were folded. A creature holds this once a header was
/// folded or a save gave it a list; one without it has both lists empty, as its constructor leaves them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MinimizedHeaders {
    /// The skill list's folded headers (+0x70C).
    pub skills: Vec<i16>,
    /// The folded headers of every other ability type's list (+0x728, `MinimizedTalentHeaders`).
    pub talents: Vec<i16>,
}

impl MinimizedHeaders {
    /// The list a header of an ability type is kept in: the skills' for a skill's (`CMP byte ptr [EAX + 6], 3` at
    /// 0x006B75DA and 0x006B09AA), the other for every other type.
    fn list_mut(&mut self, ability_type: i32) -> &mut Vec<i16> {
        if ability_type == SKILL {
            &mut self.skills
        } else {
            &mut self.talents
        }
    }
}

impl World {
    /// The headers the creature of id `id` shows folded: none for one that has folded none, and for no creature.
    pub fn minimized_headers(&self, id: u32) -> Option<&MinimizedHeaders> {
        self.part(id)
    }

    /// [`World::minimized_headers`] to change them, given to a creature that has none yet. None for no creature.
    fn minimized_headers_mut(&mut self, id: u32) -> Option<&mut MinimizedHeaders> {
        self.creature(id)?;
        if self.minimized_headers(id).is_none() {
            return self.insert_part(id, MinimizedHeaders::default());
        }
        self.part_mut(id)
    }
}

/// `CCCreature::HandleMessage_HideAbilityHeaderMessage` (0x006B75B0): the message's header (+4, a short) added to the
/// end of the list its ability type (+6, a byte) names, unless the list holds it already (`IndexOf` 0x006AE450 answers
/// -1 before the `push_back`, 0x006B760E and 0x006B7653). Handled (`MOV AL, 1`, 0x006B7675). The handler is the
/// creature's: for a receiver of another class the registry finds none and the message is not handled
/// (`MessageRegistry::Dispatch` 0x004D8330), nothing stored.
///
/// The message's fields come in the order the movie's text gives them, the header then the type
/// (`HideAbilityHeaderMessage::Read` 0x00775A20).
pub fn handle_message_hide_ability_header_message(
    world: &mut World,
    creature: u32,
    header: i16,
    ability_type: i32,
) -> bool {
    let Some(headers) = world.minimized_headers_mut(creature) else {
        return false;
    };
    let list = headers.list_mut(ability_type);
    if !list.contains(&header) {
        list.push(header);
    }
    true
}

/// `CCCreature::HandleMessage_ShowAbilityHeaderMessage` (0x006B0980): every entry equal to the message's header (+4)
/// taken out of the list its ability type (+6) names (`Remove` 0x006AFF00, a `std::remove` and an `erase` to the end),
/// the others keeping their order. Handled (`MOV AL, 1`, 0x006B0A1F); a receiver that is no creature has no handler,
/// as for the hide.
pub fn handle_message_show_ability_header_message(
    world: &mut World,
    creature: u32,
    header: i16,
    ability_type: i32,
) -> bool {
    if world.creature(creature).is_none() {
        return false;
    }
    // A creature that has folded none has nothing to take out, and is given no lists for it.
    if let Some(headers) = world.part_mut::<MinimizedHeaders>(creature) {
        headers.list_mut(ability_type).retain(|&folded| folded != header);
    }
    true
}

/// Part of `CCCreature::LoadFromStruct` (0x006BE980): the folded headers' read (0x006BF309 to 0x006BF462). Where the
/// save's struct has a list (`HasField` 0x4057 for the skills', 0x4058 for the other), each element's header id
/// (0x4059) is added to the end of the creature's list as it comes, one already there included (a `push_back` with no
/// `IndexOf` before it); a list the struct lacks leaves the creature's. Not a creature: nothing.
pub fn load_minimized_headers(world: &mut World, id: u32, skills: Option<&[i16]>, talents: Option<&[i16]>) {
    if skills.is_none() && talents.is_none() {
        return;
    }
    let Some(headers) = world.minimized_headers_mut(id) else {
        return;
    };
    headers.skills.extend_from_slice(skills.unwrap_or_default());
    headers.talents.extend_from_slice(talents.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::abilities::held::{SPELL, TALENT};
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    fn creature(world: &mut World) -> u32 {
        world.add(ObjectType::Creature, "c", "c", u32::MAX, Vec3::ZERO)
    }

    fn lists(world: &World, id: u32) -> (Vec<i16>, Vec<i16>) {
        let headers = world.minimized_headers(id).cloned().unwrap_or_default();
        (headers.skills, headers.talents)
    }

    /// When a header is hidden, the creature shall hold it at the end of the list its ability type names, the skills'
    /// for type 3 and the other for every other type, and a header already held shall not be added again.
    /// [`HandleMessage_HideAbilityHeaderMessage` 0x006B75B0: the type's test at 0x006B75DA, `IndexOf` at 0x006B7609 and
    /// 0x006B764E before each `push_back`]
    #[test]
    fn hide_adds_a_header_once_to_its_types_list() {
        let mut world = World::default();
        let c = creature(&mut world);
        for (header, ability_type) in [
            (6, SKILL),
            (9, TALENT),
            (24, SPELL),
            (6, SKILL),
            (9, SPELL),
            (-1, SKILL),
        ] {
            assert!(handle_message_hide_ability_header_message(
                &mut world,
                c,
                header,
                ability_type
            ));
        }
        assert_eq!(lists(&world, c), (vec![6, -1], vec![9, 24]));
    }

    /// When a header is shown, the creature shall hold it in its type's list no more, every entry of it gone, the
    /// other entries in their order and the other list untouched. [`HandleMessage_ShowAbilityHeaderMessage`
    /// 0x006B0980: `Remove` 0x006AFF00 is a `std::remove` and an `erase`]
    #[test]
    fn show_takes_every_entry_of_a_header_out_of_its_types_list() {
        let mut world = World::default();
        let c = creature(&mut world);
        // A save's lists may repeat a header: the load adds each element as it comes.
        load_minimized_headers(&mut world, c, Some(&[6, 7, 6, 8]), Some(&[6, 9]));
        assert!(handle_message_show_ability_header_message(&mut world, c, 6, SKILL));
        assert_eq!(lists(&world, c), (vec![7, 8], vec![6, 9]));
        assert!(handle_message_show_ability_header_message(&mut world, c, 9, TALENT));
        assert!(handle_message_show_ability_header_message(&mut world, c, 3, TALENT));
        assert_eq!(lists(&world, c), (vec![7, 8], vec![6]));
    }

    /// A header shown on a creature that has folded none is handled and gives the creature no lists.
    #[test]
    fn show_on_a_creature_with_no_folded_header_stores_nothing() {
        let mut world = World::default();
        let c = creature(&mut world);
        assert!(handle_message_show_ability_header_message(&mut world, c, 6, SKILL));
        assert_eq!(world.minimized_headers(c), None);
    }

    /// A receiver that is no creature has no handler: the message is not handled and nothing is stored.
    #[test]
    fn a_receiver_that_is_no_creature_handles_neither_message() {
        let mut world = World::default();
        let module = world.module();
        assert!(!handle_message_hide_ability_header_message(
            &mut world, module, 6, SKILL
        ));
        assert!(!handle_message_show_ability_header_message(
            &mut world, module, 6, SKILL
        ));
        load_minimized_headers(&mut world, module, Some(&[6]), None);
        assert_eq!(world.minimized_headers(module), None);
    }

    /// When a save's struct has a list, the load shall add its headers to the end of the creature's in the save's
    /// order; a list the struct lacks shall leave the creature's as it was. [`LoadFromStruct` 0x006BE980: `HasField`
    /// 0x4057 at 0x006BF309 and 0x4058 at 0x006BF3E8, a `push_back` per element]
    #[test]
    fn load_adds_each_saved_list_and_leaves_the_one_the_save_lacks() {
        let mut world = World::default();
        let c = creature(&mut world);
        load_minimized_headers(&mut world, c, None, None);
        assert_eq!(world.minimized_headers(c), None, "a save with neither list gives none");
        handle_message_hide_ability_header_message(&mut world, c, 4, TALENT);
        load_minimized_headers(&mut world, c, Some(&[6, -1]), None);
        assert_eq!(lists(&world, c), (vec![6, -1], vec![4]));
        load_minimized_headers(&mut world, c, None, Some(&[9, 24]));
        assert_eq!(lists(&world, c), (vec![6, -1], vec![4, 9, 24]));
    }
}
