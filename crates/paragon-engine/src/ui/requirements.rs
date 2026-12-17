//! What an item asks of a creature, as the tooltip's lines say it: `GetItemRequirements` (GuiFSCommand 0x00715440, read
//! in Ghidra; gui-18, gui-19). The movie's fscommand is answered at once over the world the movies are lent, so each
//! restriction's script (`MeetsItemPropertyCondition`, 0x006ACF60) runs at each call, as the exe asks it.
//!
//! The rule itself is the script crate's (`items/can_use.rs`), which has what it infers.

use paragon_core::game::Game;
use paragon_core::gui::tree::Tree;

/// Part of `GuiFSCommand::GetItemRequirements` (0x00715440): the answer
/// ([`paragon_core::game::items::can_use::get_item_requirements`]) for the tree's item and the creature the id names
/// (`GetCreatureById` 0x005D58C0, at 0x007155CB) among those the screens show: a party member, or the screens'
/// outsider (a follower of the pool the camp's arrows reached). Each restriction's script is run on the world's
/// creature when its line is written ([`paragon_core::game::items::can_use::meets_item_property_condition`]). Any
/// other creature of the world is not in the tree and is answered as none: the movies ask for the creature whose
/// screen is up.
pub fn answer(tree: &Tree, game: &mut Game<'_>, item: u32, creature: i64) -> String {
    let item = tree.item(item);
    let tables = game.tables;
    let game = std::cell::RefCell::new(game);
    let member = tree
        .members
        .iter()
        .chain(tree.outsider.as_ref())
        .find(|m| i64::from(m.id) == creature);
    let condition = |property: i32| {
        member.zip(item).is_some_and(|(m, i)| {
            paragon_core::game::items::can_use::meets_item_property_condition(
                &mut game.borrow_mut(),
                m.id,
                i.id,
                property,
            )
        })
    };
    let creature = member.map(|m| paragon_core::game::items::can_use::RequirementsCreature {
        member: m,
        in_pool: tree.pool_members.iter().any(|p| p.id == m.id),
        condition: &condition,
    });
    paragon_core::game::items::can_use::get_item_requirements(tables, item, creature)
}
