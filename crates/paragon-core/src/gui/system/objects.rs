/// The id `IsModalAbilityActive`, `HasAbility` and `GetItemStat` ask for before their stream gives one (`OR ESI,
/// 0xffffffff` at 0x007162F1, 0x00715D43 and 0x00715393), so an argument with no number asks for no object there is.
pub(super) const FS_COMMAND_NO_OBJECT: u32 = u32::MAX;

/// The number `IsModalAbilityActive`, `HasAbility` (the ability) and `GetItemStat` (the stat) ask about before their
/// stream gives one (0, stored at 0x0071630B, 0x00715D5D and 0x007153AD).
pub(super) const FS_COMMAND_NO_NUMBER: u32 = 0;

/// A movie's "<object> <number>" as `IsModalAbilityActive` (0x00716250), `HasAbility` (0x00715CA0) and `GetItemStat`
/// (0x007152F0) read it: both in turn from one wide stringstream as unsigned ints
/// ([`crate::game::combat::read_unsigned`]: 0x007162FD and 0x0071630F, 0x00715D4F and 0x00715D65, 0x0071539F and
/// 0x007153B5), each left as preset where the stream gives none ([`FS_COMMAND_NO_OBJECT`], [`FS_COMMAND_NO_NUMBER`]);
/// after a failed first read the stream reads nothing more.
pub(super) fn object_and_number(args: &str) -> (u32, u32) {
    let mut rest = args;
    match crate::game::combat::read_unsigned(&mut rest) {
        Some(object) => (
            object,
            crate::game::combat::read_unsigned(&mut rest).unwrap_or(FS_COMMAND_NO_NUMBER),
        ),
        None => (FS_COMMAND_NO_OBJECT, FS_COMMAND_NO_NUMBER),
    }
}

/// `GuiFSCommand::IsModalAbilityActive` 0x00716250, a movie's "<creature> <ability>" ([`object_and_number`]). The
/// creature is looked up (`CClientExoApp::GetCreatureById` 0x005D58C0) and asked whether the ability is in its stats'
/// (+0x7C4, `Attribute::Get` 0x0053CC40) active modal list (+0xF8, 0x0071633C; `Core::VectorContains` 0x008663A0),
/// `None` for no such creature. The command answers `None` there, which the movie gets as the bool false (type 2, its
/// byte 0: 0x0071636D, 0x00716375), and otherwise whether it is active, which the movie gets as the number 1 or 0 (type
/// 3, the byte widened by `FILD`, 0x0071634B to 0x00716363).
pub fn gui_fs_command_is_modal_ability_active(world: &crate::world::World, args: &str) -> Option<bool> {
    let (creature, ability) = object_and_number(args);
    world.creature(creature).map(|c| c.modal.contains(&(ability as i32)))
}

/// `GuiFSCommand::HasAbility` 0x00715CA0, a movie's "<creature> <ability>" ([`object_and_number`]). The creature is
/// looked up (`GetCreatureById` 0x005D58C0) and its stats (+0x7C4, `Attribute::Get` 0x0053CC40) asked
/// `CCCreatureStats::HasAbility(ability, 0)` (0x0071BEC0, called at 0x00715D96: its own lists), `None` for no such
/// creature or none with stats (0x00715D7C, 0x00715D8B), where the command sets no value at all. Answered, the movie
/// gets it as the number 1 or 0 (type 3, `FILD` at 0x00715DA7, 0x00715DAD).
pub fn gui_fs_command_has_ability(world: &crate::world::World, args: &str) -> Option<bool> {
    let (creature, ability) = object_and_number(args);
    world.abilities(creature).map(|o| o.holds(ability as i32))
}

/// `GuiFSCommand::GetItemStat` 0x007152F0, a movie's "<item> <stat>" ([`object_and_number`]): the item looked up
/// (`CClientExoApp::GetItemById` 0x005D5870) answers its `GetItemStat` of the stat (`ForScript_GetItemStat` 0x00753CE0,
/// called on the item at 0x007153D5; [`crate::game::items::stat_of`]), the movie getting the number (type 3,
/// 0x007153E5); no such item sets no value (0x007153CC).
pub fn gui_fs_command_get_item_stat(
    world: &crate::world::World,
    data: &dyn crate::world::game::Data,
    args: &str,
) -> Option<f32> {
    let (item, stat) = object_and_number(args);
    let i = world.item(item)?;
    Some(crate::game::items::stat_of(data, i.base_item, i.material, stat as i32))
}

/// 2^63, the bound of what `FISTP qword` stores (at 0x00714031, 0x00714111 and 0x00713F51): a number at or past it
/// stores the x87's indefinite integer, 0x8000000000000000, whose low 32 bits are 0.
const FISTP_QWORD_RANGE: f64 = -(i64::MIN as f64);

/// The id an external call's first argument names, as `CanLevelUpFromCharacterSheet` (0x00713FE0), `GetGender`
/// (0x007140C0) and `IgnoreItemRequirements` (0x00713F00) read it: the argument's number (its double at +8) stored by
/// `FISTP` as a 64-bit int with the x87 control word's rounding set to chop (`OR EAX, 0xc00` at 0x00714024, 0x00714104
/// and 0x00713F44), so truncated toward zero, and its low 32 bits taken as the object's id. The argument's type is not
/// tested. A NaN or a number past a 64-bit int is the x87's indefinite integer (its low 32 bits 0).
pub fn gui_external_id(number: f64) -> u32 {
    if number.is_nan() || number.abs() >= FISTP_QWORD_RANGE {
        return 0;
    }
    number.trunc() as i64 as u32
}

/// `GuiExternal::AbilityExists` 0x0051D130: with any argument (`CMP [ESP+0x38], 0; JBE` at 0x0051D155), the first's
/// number truncated to its low 32 bits ([`gui_external_id`]: `FISTP` with chop at 0x0051D16C) is the ability `find` is
/// asked of (`GuiAbilityRecords::Find` 0x0062C730, called at 0x0051D186: a record found or made); with none, no lookup
/// and false. The answer is the number 1 or 0 (`FILD` of the 0/1 byte at 0x0051D1A3, GFx type 3 at 0x0051D1A7). `first`
/// is the first argument's number, `None` with no arguments.
pub fn gui_external_ability_exists(first: Option<f64>, find: impl FnOnce(i32) -> bool) -> f64 {
    let exists = first.is_some_and(|n| find(gui_external_id(n) as i32));
    f64::from(u8::from(exists))
}

/// GUI::GUIItemExamine::GUIItemExamine 0x00720460: an attribute of the scene's `GUIItemExamine` node that the message
/// has not written yet, as the constructor makes it: `ItemToken` (+0xC0) from the empty string (0x00720515-0x0072052F),
/// `RightSide` (+0xE8) and `CheckRequirements` (+0xF8) from a zeroed byte (0x0072054D, 0x00720562), filed under those
/// names in the node (0x00720612, 0x00720673, 0x007206D2). Any other name is not the node's.
pub fn gui_item_examine(name: &str) -> Option<String> {
    match name {
        "ItemToken" => Some(String::new()),
        "RightSide" | "CheckRequirements" => Some("0".into()),
        _ => None,
    }
}

/// The steps `FirstPrereqOf` gives `FindPrereqRoot` (`PUSH 0x14` at 0x00716029).
pub(super) const FIRST_PREREQ_OF_STEPS: i32 = 20;

/// `GuiFSCommand::FirstPrereqOf` 0x00715F70, "<ability>": the base of the ability's line,
/// `GuiAbilityRecords::FindPrereqRoot(id, 20)` 0x0062CD20 ([`crate::game::combat::prereq_root`]), the unsigned id the
/// movie gets back as a number (0x0071603A..0x00716040). The id comes from a stream's `operator>>` as an unsigned int
/// (0x00716020), which leaves its preset 0 (0x00716018) when it finds no number, so it answers 0's line.
pub fn first_prereq_of(data: &dyn crate::world::game::Data, args: &str) -> u32 {
    let id = crate::game::combat::read_unsigned(&mut { args }).unwrap_or(0);
    crate::game::combat::prereq_root(data, id, FIRST_PREREQ_OF_STEPS)
}

/// A bar's current value, its total and how full it is: the current over the total (a total that is not above 0 gives
/// an empty bar). The values are properties.gda's value types 3 (current) and 1 (total) through the engine's own
/// answer.
pub fn bar_value(world: &crate::world::World, id: u32, property: i32) -> (f32, f32) {
    // GetCurrent 0x006437A0 and GetTotal 0x006435C0.
    let now = world.property(id, property, crate::world::properties::CURRENT);
    let total = world.property(id, property, crate::world::properties::TOTAL);
    (now, crate::gui::views::fill_of(now, total))
}

/// `bar_value` directly from an object's [`crate::world::properties::set::CreatureProperties`] for own/heroic
/// properties (e.g. health, mana/stamina).
pub fn bar_value_of(
    properties: Option<&crate::world::properties::set::CreatureProperties>,
    property: i32,
) -> (f32, f32) {
    let now = properties.map_or(0.0, |p| p.current(property));
    let total = properties.map_or(0.0, |p| p.total(property));
    (now, crate::gui::views::fill_of(now, total))
}

/// The creature the pick passes over (`GameModeExplore::PickUnderCursor` 0x0070EAA0): a creature that is the one
/// selected member (the selection's size 1 at 0x0070EC46, its entry the creature's id at 0x0070EC5E) is skipped while
/// the camera is not the tactical one (slot 0x3C, `IsTacticalCamera` 0x0076EF50, 0x0070EC76) and nothing is aimed
/// (`aiming`: the targeting attribute `g_abilityTargeting` 0x00C35F60 reads 0, 0x0070EC81); no creature at all
/// (`OBJECT_INVALID`) otherwise.
pub fn pick_skips(world: &crate::world::World, tactical: bool, aiming: bool) -> u32 {
    use crate::scripting::value::OBJECT_INVALID;

    if tactical || aiming {
        return OBJECT_INVALID;
    }
    let mut selected = world
        .party_state()
        .selection
        .ids()
        .iter()
        .copied()
        .filter(|&id| crate::game::combat::is_creature(world, id));
    match (selected.next(), selected.next()) {
        (Some(only), None) => only,
        _ => OBJECT_INVALID,
    }
}

/// The portrait's creature `GameModeExplore::UpdateCursor` (0x0070F270) takes from the attribute `GUITargetedPlayer`
/// (0x00C35FF0): a value of 0 or -1 (`TEST EAX, EAX` at 0x0070F2A7, `CMP EAX, -0x1` at 0x0070F2AB; -1 read as an int or
/// as its unsigned 0xFFFFFFFF) is no creature, and so is one that is no id.
pub fn targeted_player(value: i64) -> Option<u32> {
    (value != 0 && value != -1 && value != i64::from(u32::MAX))
        .then(|| u32::try_from(value).ok())
        .flatten()
}
