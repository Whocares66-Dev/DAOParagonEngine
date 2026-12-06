//! A GUI opened and closed by the host: GUI_OPENED raised once per opening, and the training events of the inventory,
//! level-up and tactics screens.

use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;

/// script.ldf's `EVENT_TYPE_GUI_OPENED`, raised with the scene's `GUI_*` id as int 0.
pub const GUI_OPENED: i32 = 84;
const TRAINING_GUI_TACTICS_OPENED: i32 = 1061;
const TRAINING_GUI_LEVELUP_OPENED: i32 = 1062;
const TRAINING_GUI_INVENTORY_OPENED: i32 = 1063;
/// script.ldf's `GUI_INVENTORY`, `GUI_LEVEL_UP` and `GUI_TACTICS`.
const GUI_INVENTORY: i32 = 8;
const GUI_LEVEL_UP: i32 = 46;
const GUI_TACTICS: i32 = 23;

/// The training event a scene raises after EVENT_TYPE_GUI_OPENED, to the player's object
/// (`ShowScene`, 0x0060AEB0, DAOLib dev/GUI.md): the inventory's unless it is a container view, the level-up's,
/// the tactics'.
pub(super) fn training_event(scene: i32, container: bool) -> Option<i32> {
    match scene {
        GUI_INVENTORY if !container => Some(TRAINING_GUI_INVENTORY_OPENED),
        GUI_LEVEL_UP => Some(TRAINING_GUI_LEVELUP_OPENED),
        GUI_TACTICS => Some(TRAINING_GUI_TACTICS_OPENED),
        _ => None,
    }
}

/// The int 0 of EVENT_TYPE_GUI_OPENED: the scene's id, except the inventory (8) as a container's view, which sends 2
/// (`ShowScene` 0x0060AEB0, GUI.md).
pub(super) fn gui_opened_int(scene: i32, container: bool) -> i32 {
    if scene == GUI_INVENTORY && container { 2 } else { scene }
}

/// A GUI scene has been shown: the one place a screen opening is told to the scripts. The host calls this where its
/// screen goes up (the engine's `ShowScene(id)`, 0x0060AEB0, which every opening goes through: a script's
/// ShowChantersGUI/OpenStore/OpenInventory, a key's toggle, a mode's own screen). Does nothing for a scene already shown;
/// otherwise raises EVENT_TYPE_GUI_OPENED (84), `scene` its int 0 (script.ldf's `GUI_*`, 22 for the Chanter's board),
/// delivered at once (`AIMaster::DeliverNow`, 0x0064AD80) with the module as sender and receiver and the event's field +4 the
/// module (DAOLib dev/GUI.md, "ShowScene"), then the scene's training event through the tutorial control
/// ([`Functions::send_training_event`]). Scene 8 (the inventory) as a container view sends int 0 = 2, not 8 ([`gui_opened_int`]). `container` says the inventory is a container's view. Returns whether it was raised.
pub fn gui_opened(f: &mut Functions<'_>, scene: i32, container: bool) -> bool {
    if scene < 0 || !f.game.world.interface_mut().gui_shown.insert(scene) {
        return false;
    }
    let module = f.game.world.module();
    let mut e = EventData::new(GUI_OPENED);
    e.creator = module;
    e.target = module;
    e.data.set_ints(vec![gui_opened_int(scene, container)]);
    if let Err(error) = f.run_on_object(module, e) {
        f.game.print(format!("GUI_OPENED {scene}: {error}"));
    }
    // The scene's training event goes through the tutorial control (`TutorialControl::SendEvent(kind, 0)` at 0x0060AEB0's
    // tail), so only a training step waiting for it hears it, on the controlled creature.
    if let Some(kind) = training_event(scene, container) {
        f.send_training_event(kind, None);
    }
    true
}

/// A GUI scene has been closed or hidden: its shown byte is clear, so opening it again raises the event again.
pub fn gui_closed(world: &mut crate::world::World, scene: i32) {
    world.interface_mut().gui_shown.remove(&scene);
}

/// The character `SetValue`'s argument is cut at (`PUSH 0x20` at 0x0051BD7F, `std::wstring::find` from 0).
const SET_VALUE_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::SetValue` 0x0051BD40, a movie's "<attribute path> <value>": the path whose attribute is set and the
/// text it is set from. The argument is not trimmed: it is cut at its first space (0x0051BD8D); the path is the text
/// before it (`substr(0, pos)`, 0x0051BDA0) and the value all after it (`substr(pos + 1)`, 0x0051BDB9). With no space the
/// find answers npos: the path is the whole argument, and npos + 1 wraps to 0, so the value is the whole argument too.
/// The attribute (`TokenManager::Get` then `Find`) is set through its own slot +0x28 only where it is neither null nor
/// the null attribute (0x0051BDD6 to 0x0051BDED): a path the tree lacks takes nothing.
pub fn gui_fs_command_set_value(args: &str) -> (&str, &str) {
    args.split_once(SET_VALUE_SEPARATOR).unwrap_or((args, args))
}

/// The byte `SetValueUnicode`'s UTF-8 argument is cut at (`MOV byte ptr [ESP + 0x1c], 0x20` at 0x0051F769,
/// `std::string::find` from 0 at 0x0051F76E).
const SET_VALUE_UNICODE_SEPARATOR: char = '\u{20}';

/// The byte `SetValueUnicode`'s argument ends at: its length is counted up to it (`CMP DL, BL` with BL 0, 0x0051F745).
const SET_VALUE_UNICODE_END: char = '\u{0}';

/// The first code point `GUTF8Util::DecodeString` 0x0090ED00 does not store in its 16-bit unit: only those below 0xFFFF
/// pass (`CMP EAX, 0xffff` at 0x0090ED20), and its decoder 0x0090E7B0 has already replaced this one (`CMP EDI, 0xfffe`
/// at 0x0090E877).
const DECODE_STRING_FIRST_UNSTORED: char = '\u{FFFE}';

/// What `GUTF8Util::DecodeString` stores for a code point it does not keep (`MOV EAX, 0xfffd` at 0x0090ED27).
const DECODE_STRING_REPLACEMENT: char = '\u{FFFD}';

/// `GuiFSCommand::SetValueUnicode` 0x0051F6E0, a movie's "<attribute path> <value>" as UTF-8: the path whose attribute
/// is set and the text it is set from. The argument is read to its first NUL (the length counted at 0x0051F740, copied
/// at 0x0051F751) and, untrimmed, cut at its first space (0x0051F76E): the path is the text before it (`substr(0, pos)`,
/// 0x0051F780) and the value all after it (`substr(pos + 1)`, 0x0051F79C); with no space the find answers npos and
/// npos + 1 wraps to 0 (0x0051F787), so both are the whole argument. The value is decoded to 16-bit units
/// (`GUTF8Util::GetLength` 0x0090EDA0 at 0x0051F7BF, `DecodeString` 0x0090ED00 at 0x0051F811), where every code point
/// from U+FFFE on, the basic plane's last two and all beyond it, becomes one U+FFFD. The attribute (`TokenManager::Get`
/// 0x0051F838 then `Find` 0x0051F83F) is set through its own slot +0x28 (0x0051F872) only where it is neither null nor
/// the null attribute (0x0051F857, 0x0051F85B): a path the tree lacks takes nothing. Nothing is answered.
///
/// Left: the decoder's replacement of malformed UTF-8 and of surrogates (0x0090E7B0), which a `&str` cannot hold; and
/// the path's widening byte by byte, not decoded (`std::wstring(const char*)` 0x004C4140 at 0x0051F829), which differs
/// only for a non-ASCII path, and the tree's attribute paths are ASCII.
pub fn gui_fs_command_set_value_unicode(args: &str) -> (&str, std::borrow::Cow<'_, str>) {
    let args = args.split(SET_VALUE_UNICODE_END).next().unwrap_or_default();
    let (path, value) = args.split_once(SET_VALUE_UNICODE_SEPARATOR).unwrap_or((args, args));
    let unstored = |c: char| c >= DECODE_STRING_FIRST_UNSTORED;
    let value = if value.contains(unstored) {
        value
            .chars()
            .map(|c| if unstored(c) { DECODE_STRING_REPLACEMENT } else { c })
            .collect::<String>()
            .into()
    } else {
        value.into()
    };
    (path, value)
}

/// A movie's time scale as it is made (`GuiMovie::GuiMovie` 0x0051A040: `FLD1` at 0x0051A096 stored to +0x30 at 0x0051A09C):
/// its playback at real speed.
pub const GUI_MOVIE_TIME_SCALE: f32 = 1.0;

/// The most a movie's time scale is set to (the float at 0x00AE7308, compared at 0x005184E7).
const GUI_MOVIE_MAX_TIME_SCALE: f32 = 5.0;

/// `GuiMovie::SetTimeScale` 0x005184E0: the scale is stored (+0x30, 0x005184E4), then where it is above 5.0 (`FCOM` of the
/// limit with it: C0 alone, 0x005184F6) the limit is stored over it (0x005184F8). Anything else stays as given: a scale of 5.0
/// or under, 0 and negatives included, and a NaN (unordered, C0 and C2 both set, the jump taken).
pub fn gui_movie_set_time_scale(scale: f32) -> f32 {
    if scale > GUI_MOVIE_MAX_TIME_SCALE {
        GUI_MOVIE_MAX_TIME_SCALE
    } else {
        scale
    }
}

/// `GuiFSCommand::SetTimeScale` 0x0051BEE0, a movie's "<scale>": the whole argument made a wide string (0x0051BF1C) and read
/// by `ForScript_StringToFloat` (0x0051BF2D, [`wcstod_f32`](crate::scripting::strings::wcstod_f32): a number then junk is the
/// number, no number is 0), the movie's scale set to it ([`gui_movie_set_time_scale`], 0x0051BF38). The movie's step runs
/// its dt times the scale (`MovieRecord::Step` 0x0051ADA0, `FMUL` at 0x0051AE26).
pub fn gui_fs_command_set_time_scale(args: &str) -> f32 {
    gui_movie_set_time_scale(crate::scripting::strings::wcstod_f32(args))
}

/// The count `GetNum2DARows` answers when `GdaStore::FindTable` finds no table: the count's local is zeroed (0x0051C506)
/// and the call of its slot +0x14 skipped (`JZ` at 0x0051C51D). Code's own value, not one read from a table.
const MISSING_TABLE_COUNT: i32 = 0;

/// `GuiFSCommand::GetNum2DARows` 0x0051C4B0, a movie's "<table>": the whole argument made a wide string (0x0051C4ED) and
/// read by `ForScript_StringToInt` (0x0051C50E, `wcstol` base 0: leading blanks skipped, the base from the prefix, the
/// rest ignored, 0 for no digits), the table of that m2da number found (`GdaStore::FindTable` 0x0051C516) and its row
/// count taken (slot +0x14, 0x0051C526); no such table is 0 rows. The count is always answered, as a number (`FILD`
/// 0x0051C52C, the return value's type 3 at 0x0051C53B, `SetFSCommandReturnValue` 0x0051C543). `rows` is the table's
/// row count, none where there is no table.
pub fn gui_fs_command_get_num_2da_rows(args: &str, rows: impl FnOnce(i32) -> Option<usize>) -> f64 {
    let count = rows(crate::scripting::strings::wcstol(args)).map_or(MISSING_TABLE_COUNT, |n| n as i32);
    f64::from(count)
}

/// `GuiFSCommand::StopMovie` 0x0051CBF0, a movie's "<movie name>": the name the posted `StopMovieMessage` carries
/// (`StopMovieMessage::StopMovieMessage` 0x0051B130 copies it, 0x0051CC68), which the manager's handler finds the movie
/// by, exactly ([`handle_message_stop_movie_message`](crate::gui::views::handle_message_stop_movie_message)). The whole
/// argument is made a wide string (0x0051CC2C), not trimmed, its case and any extension kept; where it is empty (its
/// length 0, `CMP` at 0x0051CC31) the sending movie's own name (`movie`, the first argument) is assigned over it
/// (0x0051CC45). The message is always posted (`Messages::Post` to the Scaleform manager, 0x0051CC7E).
pub fn gui_fs_command_stop_movie<'a>(movie: &'a str, args: &'a str) -> &'a str {
    if args.is_empty() { movie } else { args }
}

/// The character `GetTlkString`'s argument is cut at (`PUSH 0x20` at 0x0051EB31, `std::wstring::find` from 0).
const GET_TLK_STRING_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::GetTlkString` 0x0051EAE0, a movie's "<string id> ...": the whole argument made a wide string
/// (0x0051EB2A), cut at its first space (0x0051EB42), the text before it (`substr(0, pos)`, 0x0051EB55; the whole argument
/// with no space, npos) read by `String::WideToLong` (0x0051EB64, [`wcstoul`](crate::scripting::strings::wcstoul) base 0: blanks
/// skipped, the base from the prefix, junk after ignored, 0 for no digits). The text after the space is taken
/// (0x0051EB8B) but never read. A `LocString` of the id (0x0051EB9D) is resolved through the talk table (`string`); its text
/// (`GetText` 0x0051EBAE) is answered where it resolved (`EnsureResolved` 0x0051EBB9), else the empty string
/// (`DAT_00ADEF14`, 0x0051EBE8), always as a wide string (the return value's type 5, 0x0051EBF3).
pub fn gui_fs_command_get_tlk_string(args: &str, string: impl FnOnce(u32) -> Option<String>) -> String {
    let id = args.split_once(GET_TLK_STRING_SEPARATOR).map_or(args, |(id, _)| id);
    string(crate::scripting::strings::wcstoul(id)).unwrap_or_default()
}

/// How many `AdvanceFrame`s a movie is stepped by: its count (`GuiMovie` +0x104) is compared with 2 (`CMP` at 0x0051CCE5)
/// and the step taken only below it (`JGE` at 0x0051CCEC).
const GUI_MOVIE_MAX_ADVANCE_FRAMES: i32 = 2;

/// The time an `AdvanceFrame` steps its movie by: `FLDZ` at 0x0051CCFA, passed as the view's `Advance` delta (slot +0x78,
/// 0x0051CD11, its catch-up count the 0 pushed at 0x0051CD03).
pub const GUI_FS_COMMAND_ADVANCE_FRAME_DT: f32 = 0.0;

/// `GuiFSCommand::AdvanceFrame` 0x0051CCC0, a movie's (its argument unread): while the movie's count of them (`advanced`,
/// `GuiMovie` +0x104, 0 as the movie is made, `GuiMovie::GuiMovie` 0x0051A186) is under 2, the movie's view
/// (`GuiMovie::GetMovieView` 0x00510FA0) is advanced by no time ([`GUI_FS_COMMAND_ADVANCE_FRAME_DT`], slot +0x78) and the
/// count goes up by one (0x0051CD2F); from the third on, nothing. The time to step the movie by, none for no step.
pub fn gui_fs_command_advance_frame(advanced: &mut i32) -> Option<f32> {
    if *advanced >= GUI_MOVIE_MAX_ADVANCE_FRAMES {
        return None;
    }
    *advanced += 1;
    Some(GUI_FS_COMMAND_ADVANCE_FRAME_DT)
}

/// The argument count `GuiExternal::GetNumber` takes (`MOV EDI, 0x1` at 0x0051CFF5, compared at 0x0051CFFA).
const GUI_EXTERNAL_GET_NUMBER_ARGS: usize = 1;

/// `GuiExternal::GetNumber` 0x0051CFD0: with exactly one argument (0x0051CFFA) and it a string (GFx type 4, 0x0051D008),
/// the attribute the string names (`TokenManager::Find` 0x005C6E80) answers its number (slot +0x34, 0x0051D073; `find`),
/// a number to the movie (GFx type 3, 0x0051D079); a path naming no attribute (`Find` null or `g_nullAttribute`,
/// 0x0051D04C, 0x0051D050), any other count or a first argument that is not a string answer null (GFx type 1, 0x0051D0A1,
/// 0x0051D0DA), the last two without a lookup. `count` is the arguments' count, `path` the first's string (`None` for
/// none or not a string); `None` answered is null.
pub fn gui_external_get_number(
    count: usize,
    path: Option<&str>,
    find: impl FnOnce(&str) -> Option<f64>,
) -> Option<f64> {
    if count != GUI_EXTERNAL_GET_NUMBER_ARGS {
        return None;
    }
    find(path?)
}

/// The argument count `GuiExternal::GetValue` takes (`MOV EBX, 0x1` at 0x0051EC86, compared at 0x0051EC8B).
const GUI_EXTERNAL_GET_VALUE_ARGS: usize = 1;

/// `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump): with exactly one argument (0x0051EC8B) and
/// it a string (GFx type 4, 0x0051EC9F), the attribute the string names (`TokenManager::Find` 0x005C6E80) answers its
/// text (slot +0x30, 0x0051ED12; `find`), a wide string to the movie (GFx type 5, 0x0051ED27); a path naming no attribute
/// (`Find` null or `g_nullAttribute`, 0x0051ECE2, 0x0051ECEA), any other count or a first argument that is not a string
/// answer null (GFx type 1, 0x0051ED69, 0x0051EDA6), the last two without a lookup. `count` is the arguments' count,
/// `path` the first's string (`None` for none or not a string); `None` answered is null.
pub fn gui_external_get_value(
    count: usize,
    path: Option<&str>,
    find: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    if count != GUI_EXTERNAL_GET_VALUE_ARGS {
        return None;
    }
    find(path?)
}

/// `GuiExternal::GetCurrentModuleName` 0x0051EE10 (registered by `GuiCommands` 0x005228E0; its arguments unread): with
/// the app (`g_clientExoApp` 0x00C327EC, 0x0051EE39; always there in Paragon) and a module
/// (`CClientExoApp::GetModule` 0x005D4FC0, `TEST EAX,EAX` 0x0051EE46), the module's name
/// (`CCModule::ForScript_GetName` 0x0051B370, module +0x230, [`crate::world::area_list::ModuleLists::module_name`]) as a wide string to the movie
/// (GFx type 5, 0x0051EE84), even an empty one; with no module, null (GFx type 1, 0x0051EEEC). `None` answered is null.
pub fn gui_external_get_current_module_name(world: &crate::world::World) -> Option<String> {
    world.get(world.module())?;
    Some(world.module_lists().module_name.clone())
}

/// `GuiExternal::ReplaceDesignerTags` 0x0051F2F0: the first argument's string (its value, argument +8, read at
/// 0x0051F325 and again at 0x0051F351; nothing else of the arguments is read), decoded whole from UTF-8
/// (`GUTF8Util::GetLength` 0x0090EDA0 and `DecodeString` 0x0090ED00, both with length -1), goes through
/// `ReplaceDesignerTags` 0x0051F110 (`replace`, called at 0x0051F375), and what that leaves is the answer: always a
/// string (GFx type 5, 0x0051F3A2; set at 0x0051F3B9), empty or not, since no branch stands between the call and the
/// answer.
/// `first` is the first argument's string, `None` when there is no first argument or it is not a string. The exe
/// tests neither the count nor the type and would read whatever lies at +8 as a string pointer; the game's movies
/// always pass a string, so that read is not ported: `None` is taken as the empty text, which keeps the one outcome the
/// function has, a string.
pub fn gui_external_replace_designer_tags(first: Option<&str>, replace: impl FnOnce(&str) -> String) -> String {
    replace(first.unwrap_or_default())
}

/// `GUI::MovieRecord::Step` 0x0051ADA0: the time a movie is advanced by, the frame's dt times the movie's time scale
/// (`FLD` of +0x30 at 0x0051AE23, `FMUL` at 0x0051AE26), stored as a float (0x0051AE35).
pub fn movie_record_step_dt(dt: f32, time_scale: f32) -> f32 {
    time_scale * dt
}

/// The id `IsModalAbilityActive`, `HasAbility` and `GetItemStat` ask for before their stream gives one (`OR ESI,
/// 0xffffffff` at 0x007162F1, 0x00715D43 and 0x00715393), so an argument with no number asks for no object there is.
const FS_COMMAND_NO_OBJECT: u32 = u32::MAX;

/// The number `IsModalAbilityActive`, `HasAbility` (the ability) and `GetItemStat` (the stat) ask about before their
/// stream gives one (0, stored at 0x0071630B, 0x00715D5D and 0x007153AD).
const FS_COMMAND_NO_NUMBER: u32 = 0;

/// A movie's "<object> <number>" as `IsModalAbilityActive` (0x00716250), `HasAbility` (0x00715CA0) and `GetItemStat`
/// (0x007152F0) read it: both in turn from one wide stringstream as unsigned ints ([`crate::game::combat::read_unsigned`]: 0x007162FD
/// and 0x0071630F, 0x00715D4F and 0x00715D65, 0x0071539F and 0x007153B5), each left as preset where the stream gives
/// none ([`FS_COMMAND_NO_OBJECT`], [`FS_COMMAND_NO_NUMBER`]); after a failed first read the stream reads nothing more.
fn object_and_number(args: &str) -> (u32, u32) {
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
/// creature or none with stats (0x00715D7C, 0x00715D8B), where the command sets no value at all. Answered, the movie gets
/// it as the number 1 or 0 (type 3, `FILD` at 0x00715DA7, 0x00715DAD).
pub fn gui_fs_command_has_ability(world: &crate::world::World, args: &str) -> Option<bool> {
    let (creature, ability) = object_and_number(args);
    world.abilities(creature).map(|o| o.holds(ability as i32))
}

/// `GuiFSCommand::GetItemStat` 0x007152F0, a movie's "<item> <stat>" ([`object_and_number`]): the item looked up
/// (`CClientExoApp::GetItemById` 0x005D5870) answers its `GetItemStat` of the stat (`ForScript_GetItemStat` 0x00753CE0,
/// called on the item at 0x007153D5; [`crate::game::items::stat_of`]), the movie getting the number (type 3, 0x007153E5); no
/// such item sets no value (0x007153CC).
pub fn gui_fs_command_get_item_stat(
    world: &crate::world::World,
    data: &dyn crate::world::game::Data,
    args: &str,
) -> Option<f32> {
    let (item, stat) = object_and_number(args);
    let i = world.item(item)?;
    Some(crate::game::items::stat_of(data, i.base_item, i.material, stat as i32))
}

/// A data table's column as a 2DA fscommand names it: a name the host hashes as the table's columns are hashed (the name
/// lowercased, `String::ToLowerAscii` 0x004C3970, then `Crc32Wide` 0x004CA9A0 of its UTF-16), the hash itself, or its
/// place among the table's columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellColumn<'a> {
    Name(&'a str),
    Hash(u32),
    Place(u32),
}

/// How a 2DA fscommand's argument gives its column: the next word, a name ([`CellColumn::Name`]), or an unsigned int, a
/// hash ([`CellColumn::Hash`]) or a place ([`CellColumn::Place`]).
#[derive(Clone, Copy)]
enum ColumnRead {
    Name,
    Hash,
    Place,
}

/// A 2DA fscommand's cell: the table (its m2da number), the row (its ID, or with `row_is_index` its place among the
/// table's rows) and the column; `typed` says the movie gets the cell as its own kind of value (the M2DA form), not as
/// text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAsk<'a> {
    pub table: i32,
    pub row: i32,
    pub row_is_index: bool,
    pub column: CellColumn<'a>,
    pub typed: bool,
}

/// The int a 2DA fscommand's table and row are before its stream gives one (each zeroed before its `operator>>(int&)`,
/// as at 0x005213B2 and 0x005211B2).
const CELL_ASK_NO_INT: i32 = 0;

/// The column hash or place a 2DA fscommand reads before its stream gives one (0, stored at 0x00521035 and 0x00521685).
const CELL_ASK_NO_HASH: u32 = 0;

/// The next word a wide string stream reads into a wide string (`operator>>(wistream&, wstring&)` 0x004C4830 through
/// 0x004C4BE0): blanks skipped, then all up to the next blank; nothing there gives the empty string (0x004C4BF7 to
/// 0x004C4C07 assign the empty literal 0x00ADEF14 on a failed read).
fn read_word<'a>(rest: &mut &'a str) -> &'a str {
    let s = rest.trim_start();
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    *rest = &s[end..];
    &s[..end]
}

/// A 2DA fscommand's argument read as the exe reads it, from one wide stringstream in turn (each value left as preset
/// where the stream gives none, [`crate::game::combat::read_int`] and [`crate::game::combat::read_unsigned`]; after a failed read the stream gives
/// nothing more):
/// - `Get2DAValueByColumnName` 0x00521320, "<table> <row ID> <column name>": two ints (0x005213BA, 0x005213CC), then
///   the next word (0x005213F1), hashed (0x00521422); the cell by the row's ID (the table's slot +0x50, 0x00521474).
/// - `Get2DAValueByRowIndexColumnName` 0x00521120, "<table> <row index> <column name>": two ints (0x005211B6,
///   0x005211C8), then the next word (0x005211ED), hashed (0x0052124B); the column's place by its hash (slot +0x18,
///   0x00521268), the cell by place (`Gui_Get2DACellAsString` 0x0051C580).
/// - `Get2DAValueByRowIndexColumnHash` 0x00520F80, "<table> <row index> <column hash>": two ints (0x00521015,
///   0x00521027) and an unsigned int (0x00521039); the column's place by the hash (slot +0x18, 0x00521071).
/// - `GetM2DAValueByIndex` 0x00520870, "<table> <row index> <column hash>": two ints (0x00520906, 0x00520918) and an
///   unsigned int (0x0052092A), the column a hash, not a place; the cell typed.
/// - `GetM2DAValue` 0x00520AD0, "<table> <row ID> <column hash>": two ints (0x00520B66, 0x00520B78) and an unsigned int
///   (0x00520B8A); the cell by the row's ID and the column's hash (the table's slots +0x50 for its type, 0x00520BEA, then
///   +0x28 int, +0x24 float, +0x2C bool, +0x20 text), typed.
/// - `Get2DAValue` 0x00520D30, "<table> <row ID> <column hash>": two ints (0x00520DC6, 0x00520DD8) and an unsigned int
///   (0x00520DEA), each zeroed first (0x00520DC2, 0x00520DD4, 0x00520DE6); the cell by the row's ID and the column's hash
///   (slot +0x50 for its type, 0x00520E3E, then +0x28 int and +0x2C bool through `IntToString`, +0x24 float through
///   `FloatToString`, +0x20 text), as text: always a string (type 5, 0x00520F24), empty where there is no table
///   (0x00520E1A) or no cell of a known type (0x00520EE8).
/// - `Get2DAValueByIndex` 0x005215D0, "<table> <row index> <column index>": two ints (0x00521665, 0x00521677) and an
///   unsigned int (0x00521689), each zeroed first (0x00521661, 0x00521673, 0x00521685); the table found (`FindTable`,
///   0x005216B0), the cell by the row's place and the column's place (`Gui_Get2DACellAsString` 0x0051C580, 0x005216CC), as
///   text: always a string (type 5, 0x005216F3), empty with no table (0x005216B7) or no cell of a known type.
///
/// None for another command.
pub fn gui_fs_command_cell_ask<'a>(command: &str, args: &'a str) -> Option<CellAsk<'a>> {
    let (row_is_index, read, typed) = match command {
        "Get2DAValue" => (false, ColumnRead::Hash, false),
        "Get2DAValueByColumnName" => (false, ColumnRead::Name, false),
        "Get2DAValueByRowIndexColumnName" => (true, ColumnRead::Name, false),
        "Get2DAValueByRowIndexColumnHash" => (true, ColumnRead::Hash, false),
        "Get2DAValueByIndex" => (true, ColumnRead::Place, false),
        "GetM2DAValueByIndex" => (true, ColumnRead::Hash, true),
        "GetM2DAValue" => (false, ColumnRead::Hash, true),
        _ => return None,
    };
    let mut rest = args;
    let mut failed = false;
    let mut int = |rest: &mut &str| match (!failed).then(|| crate::game::combat::read_int(rest)).flatten() {
        Some(v) => v,
        None => {
            failed = true;
            CELL_ASK_NO_INT
        }
    };
    let table = int(&mut rest);
    let row = int(&mut rest);
    let unsigned = |rest: &mut &str| {
        (!failed)
            .then(|| crate::game::combat::read_unsigned(rest))
            .flatten()
            .unwrap_or(CELL_ASK_NO_HASH)
    };
    let column = match read {
        ColumnRead::Name if failed => CellColumn::Name(""),
        ColumnRead::Name => CellColumn::Name(read_word(&mut rest)),
        ColumnRead::Hash => CellColumn::Hash(unsigned(&mut rest)),
        ColumnRead::Place => CellColumn::Place(unsigned(&mut rest)),
    };
    Some(CellAsk {
        table,
        row,
        row_is_index,
        column,
        typed,
    })
}

/// The answer of `GuiFSCommand::Get2DAValue` 0x00520D30 (and the other untyped 2DA forms) for the cell found, given as
/// its number, its text and whether its column is a float: the cell written by its column's type
/// ([`gui_get_2da_cell_as_string`](crate::gui_get_2da_cell_as_string): an int with `IntToString` at 0x00520E6D, a float
/// with `FloatToString` at 0x00520EA5, a bool as 1 or 0 at 0x00520ECF, a text as it is at 0x00520EFF). With no table
/// (`JZ` at 0x00520E1A) or no cell of a known type (0x00520EE8) the wide string stays empty. It is always answered as a
/// string (type 5, 0x00520F24).
pub fn gui_fs_command_get_2da_value(cell: Option<(Option<f64>, Option<&str>, bool)>) -> String {
    cell.and_then(|(number, text, float)| crate::gui_get_2da_cell_as_string(number, text, float))
        .unwrap_or_default()
}

/// A table cell found by an M2DA fscommand, by its column's type as the table's slot +0x50 answers it (0x00520BEA): a
/// string (type 0) or resource (type 4), an int (type 1), a float (type 2) or a bool (type 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum M2daCell<'a> {
    Text(&'a str),
    Int(i32),
    Float(f32),
    Bool(bool),
}

/// What an M2DA fscommand hands the movie (`GuiMovie::SetFSCommandReturnValue` 0x00518830, the value's type at +0):
/// null (type 1), a bool (type 2), a number (type 3) or a string (type 5).
#[derive(Clone, Debug, PartialEq)]
pub enum M2daValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

/// The answer of `GuiFSCommand::GetM2DAValue` 0x00520AD0 (and `GetM2DAValueByIndex` 0x00520870) for the cell found:
/// null where there is no table or no cell of a known type (type 1, preset at 0x00520BA5); an int as a number (`FILD`,
/// 0x00520C0D), a float widened to a number (`FLD float`, 0x00520C41), a bool as a bool (type 2, 0x00520C74), a string or
/// resource as its text (type 5, 0x00520CBA). An answer is always set (0x00520CCD).
pub fn gui_fs_command_get_m2da_value(cell: Option<M2daCell>) -> M2daValue {
    match cell {
        None => M2daValue::Null,
        Some(M2daCell::Int(v)) => M2daValue::Number(f64::from(v)),
        Some(M2daCell::Float(v)) => M2daValue::Number(f64::from(v)),
        Some(M2daCell::Bool(v)) => M2daValue::Bool(v),
        Some(M2daCell::Text(t)) => M2daValue::String(t.to_owned()),
    }
}

/// `GUI::DragonAgeGUISystem::HandleMessage_GoToGuiWithFollowerMessage` (0x0060B430), from the message's text
/// `<scene> <follower>` (the fscommand's argument order: the scene's name, +4, then the creature's id, +0x20, which the
/// movie passes as a number). Only for a creature of the party's pool (`CCParty::IsInPartyPool` 0x006316F0, the test at
/// 0x0060B46C): the answer is the scene to make the full-screen GUI (a `SetFullScreenGUIMessage` of the name, sent at
/// 0x0060B4A0) and the follower the next GUI mode opens on (`SetFollowerForGui` 0x00606C60, the GUI system's +0x1F4, set
/// first at 0x0060B47A). None, nothing done, for a creature outside the pool or a text with no creature. The message is
/// answered handled either way.
pub fn go_to_gui_with_follower<'a>(text: &'a str, pool: &[u32]) -> Option<(&'a str, u32)> {
    let mut words = text.split_whitespace();
    let scene = words.next()?;
    let follower = words.next()?.parse::<f64>().ok()? as i64 as u32;
    pool.contains(&follower).then_some((scene, follower))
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

/// `GuiExternal::AbilityExists` 0x0051D130: with any argument (`CMP [ESP+0x38], 0; JBE` at 0x0051D155), the first's number
/// truncated to its low 32 bits ([`gui_external_id`]: `FISTP` with chop at 0x0051D16C) is the ability `find` is asked of
/// (`GuiAbilityRecords::Find` 0x0062C730, called at 0x0051D186: a record found or made); with none, no lookup and false. The
/// answer is the number 1 or 0 (`FILD` of the 0/1 byte at 0x0051D1A3, GFx type 3 at 0x0051D1A7). `first` is the first
/// argument's number, `None` with no arguments.
pub fn gui_external_ability_exists(first: Option<f64>, find: impl FnOnce(i32) -> bool) -> f64 {
    let exists = first.is_some_and(|n| find(gui_external_id(n) as i32));
    f64::from(u8::from(exists))
}

/// GUI::GUIItemExamine::GUIItemExamine 0x00720460: an attribute of the scene's `GUIItemExamine` node that the message has
/// not written yet, as the constructor makes it: `ItemToken` (+0xC0) from the empty string (0x00720515-0x0072052F),
/// `RightSide` (+0xE8) and `CheckRequirements` (+0xF8) from a zeroed byte (0x0072054D, 0x00720562), filed under those names
/// in the node (0x00720612, 0x00720673, 0x007206D2). Any other name is not the node's.
pub fn gui_item_examine(name: &str) -> Option<String> {
    match name {
        "ItemToken" => Some(String::new()),
        "RightSide" | "CheckRequirements" => Some("0".into()),
        _ => None,
    }
}

/// `GUI::DragonAgeGUISystem::HandleMessage_ShowContainerGUIMessage` 0x0060C670: OpenInventory's container message
/// becomes a ShowInventoryGUIMessage with its container flag set (0x0060C6B3), so the inventory (scene 8) opens as the
/// container's view. The panel gets the message's own canAdd byte (+8, copied to +0xC at 0x0060C6BC, which 0x0060C530
/// hands scene 8's +0x24C) for any container, a creature or a store as well as a placeable, and not the placeable's
/// +0x618. Here: the container OpenInventory opened, while it is still there, with that byte.
pub fn handle_message_show_container_gui_message(w: &crate::world::World) -> Option<(u32, bool)> {
    w.interface()
        .open_container
        .filter(|c| w.get(*c).is_some())
        .map(|c| (c, w.interface().open_container_can_add))
}

/// The steps `FirstPrereqOf` gives `FindPrereqRoot` (`PUSH 0x14` at 0x00716029).
pub const FIRST_PREREQ_OF_STEPS: i32 = 20;

/// `GuiFSCommand::FirstPrereqOf` 0x00715F70, "<ability>": the base of the ability's line,
/// `GuiAbilityRecords::FindPrereqRoot(id, 20)` 0x0062CD20 ([`crate::game::combat::prereq_root`]), the unsigned id the movie gets
/// back as a number (0x0071603A..0x00716040). The id comes from a stream's `operator>>` as an unsigned int (0x00716020),
/// which leaves its preset 0 (0x00716018) when it finds no number, so it answers 0's line.
pub fn first_prereq_of(data: &dyn crate::world::game::Data, args: &str) -> u32 {
    let id = crate::game::combat::read_unsigned(&mut { args }).unwrap_or(0);
    crate::game::combat::prereq_root(data, id, FIRST_PREREQ_OF_STEPS)
}

/// ActionScript's `escape` undone: `%XX` and `%uXXXX`.
pub fn unescape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let hex = |from: usize, n: usize| -> Option<u32> {
            let s: String = chars.get(from..from + n)?.iter().collect();
            u32::from_str_radix(&s, 16).ok()
        };
        if chars[i] == '%' {
            if chars.get(i + 1) == Some(&'u')
                && let Some(c) = hex(i + 2, 4).and_then(char::from_u32)
            {
                out.push(c);
                i += 6;
                continue;
            }
            if let Some(c) = hex(i + 1, 2).and_then(char::from_u32) {
                out.push(c);
                i += 3;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Whether a creation screen's message raises an event that changes the hero (its choices, points and abilities).
pub fn changes_hero(message: &str) -> bool {
    matches!(
        message.split_once(' ').map_or(message, |(name, _)| name),
        "GUICharGen.CharGenStart"
            | "GUICharGen.CharGenSelectGender"
            | "GUICharGen.CharGenSelectRace"
            | "GUICharGen.CharGenSelectClass"
            | "GUICharGen.CharGenSelectSpecialization"
            | "GUICharGen.CharGenSelectBackground"
            | "GUICharGen.CharGenAssignAttribute"
            | "GUICharGen.CharGenAssignAbility"
    )
}

/// The creature `GoToLevelUp` (0x0060C700) raises its event for: the controlled one where the message's flag is set and that
/// creature's +0xB84 says it may, else the message's where it can level up.
pub fn levelup_target(
    controlled: u32,
    controlled_may: bool,
    flagged: bool,
    asked: Option<u32>,
    can_level_up: impl Fn(u32) -> bool,
) -> Option<u32> {
    if controlled_may && flagged {
        return Some(controlled);
    }
    asked.filter(|c| can_level_up(*c))
}

/// Whether a load leaves GameModeGUI's `+0x95` cleared: `GameModeLoading::SetLoadKind` (0x006C63F0, for the kinds 4, 5 and 7 at
/// 0x006C647A, 0x006C64AC and 0x006C64CF) calls `UseWorldMapAsScreen` (0x006C6060), which clears it only with the world map's
/// scene shown (+0xBC, 0x006C6077) and a travel state (`WorldMap::GetTravelState`) that is not 0 (0x006C6092): then the leave
/// pops nothing. Any other load's pops every screen. The same answer is `UseWorldMapAsScreen`'s own (1 at 0x006C60DA, else 0
/// at 0x006C60DE). When it is true, the world map is the load's screen (`SetScreen(0x10)` 0x006C60B3; the host's load
/// screen asks this function) and the book backing's ShowBlack is set (0x006C60D5, [`crate::interface::tree::Tree::book_scene`](crate::gui::tree::Tree::book_scene)).
pub fn keeps_world_map_up(world_map_kind: bool, map_shown: bool, travel_state: u8) -> bool {
    world_map_kind && map_shown && travel_state != 0
}

/// A bar's current value, its total and how full it is: the current over the total (a total that is not above 0 gives an
/// empty bar). The values are properties.gda's value types 3 (current) and 1 (total) through the engine's own answer.
pub fn bar_value(world: &crate::world::World, id: u32, property: i32) -> (f32, f32) {
    // GetCurrent 0x006437A0 and GetTotal 0x006435C0.
    let now = world.property(id, property, crate::world::properties::CURRENT);
    let total = world.property(id, property, crate::world::properties::TOTAL);
    (now, crate::gui::views::fill_of(now, total))
}

/// The creature the pick passes over (`GameModeExplore::PickUnderCursor` 0x0070EAA0): a creature that is the one selected
/// member (the selection's size 1 at 0x0070EC46, its entry the creature's id at 0x0070EC5E) is skipped while the camera is
/// not the tactical one (slot 0x3C, `IsTacticalCamera` 0x0076EF50, 0x0070EC76) and nothing is aimed (`aiming`: the
/// targeting attribute `g_abilityTargeting` 0x00C35F60 reads 0, 0x0070EC81); no creature at all (`OBJECT_INVALID`)
/// otherwise.
pub fn pick_skips(world: &crate::world::World, tactical: bool, aiming: bool) -> u32 {
    let alone = crate::game::party::selection::selection(world);
    match alone.as_slice() {
        [only] if !tactical && !aiming => *only,
        _ => crate::scripting::value::OBJECT_INVALID,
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

/// The kind of hit test `MoviesUnderPoint` asks of a movie's view: 3, `GFxMovie::HitTest_ShapesNoInvisible`, a visible
/// shape at the point (the PUSH at 0x00515603).
pub const MOVIES_UNDER_POINT_HIT_TEST: u32 = 3;

/// `GUI::ScaleformManager::MoviesUnderPoint` 0x00515560: the movies of the manager's set (+0x70, walked in its order by
/// `DefaultSet::Begin` 0x006AD480 and `Next` 0x006AD4D0) that are active (the record's byte +0x28, 0x005155D7) and whose
/// view, asked `HitTest(x, y, MOVIES_UNDER_POINT_HIT_TEST)` (slot +0xA4, 0x00515621), has a shape at `point`, appended to
/// `out` (0x0051564C) in that order; `out` is not emptied first. `active[i]` is whether movie `i` is active and has a view;
/// an inactive one is not asked. `hit_test` is the view's answer for movie `i` at the point, given as the exe's ints.
pub fn movies_under_point(
    point: (i32, i32),
    active: &[bool],
    out: &mut Vec<usize>,
    mut hit_test: impl FnMut(usize, (i32, i32), u32) -> bool,
) {
    for (i, _) in active.iter().enumerate().filter(|(_, a)| **a) {
        if hit_test(i, point, MOVIES_UNDER_POINT_HIT_TEST) {
            out.push(i);
        }
    }
}

/// The rows of the screens that went and that came between `was` and `now`, which becomes `was`.
pub fn edges(was: &mut [bool], now: &[bool]) -> (Vec<usize>, Vec<usize>) {
    let (mut gone, mut came) = (Vec::new(), Vec::new());
    for (i, (w, n)) in was.iter_mut().zip(now).enumerate() {
        if *w && !n {
            gone.push(i);
        } else if !*w && *n {
            came.push(i);
        }
        *w = *n;
    }
    (gone, came)
}

#[cfg(test)]
mod tests {
    /// The travel state on the way to the destination, as the interface reads it.
    const TO_DESTINATION: u8 = 2;

    use super::*;
    use crate::math::Vec3;

    /// `MoviesUnderPoint` 0x00515560: an active movie whose view hits at the point is appended (0x0051564C).
    #[test]
    fn movies_under_point_answers_an_active_movie_that_hits() {
        let mut out = Vec::new();
        movies_under_point((10, 20), &[true], &mut out, |_, _, _| true);
        assert_eq!(out, vec![0]);
    }

    /// An inactive movie (+0x28 clear, the JZ at 0x005155E6) is neither asked nor answered.
    #[test]
    fn movies_under_point_never_asks_an_inactive_movie() {
        let mut out = Vec::new();
        let mut asked = Vec::new();
        movies_under_point((10, 20), &[false, true, false], &mut out, |i, _, _| {
            asked.push(i);
            true
        });
        assert_eq!(asked, vec![1]);
        assert_eq!(out, vec![1]);
    }

    /// An active movie whose view misses the point is left out (0x0051563F).
    #[test]
    fn movies_under_point_leaves_out_an_active_movie_that_misses() {
        let mut out = Vec::new();
        movies_under_point((10, 20), &[true, true, true], &mut out, |i, _, _| i != 1);
        assert_eq!(out, vec![0, 2]);
    }

    /// One walk of the set (Begin 0x005155A4, Next 0x00515659): each movie is asked once, in the set's order.
    #[test]
    fn movies_under_point_asks_each_movie_once_in_order() {
        let mut out = Vec::new();
        let mut asked = Vec::new();
        movies_under_point((0, 0), &[true; 4], &mut out, |i, _, _| {
            asked.push(i);
            true
        });
        assert_eq!(asked, vec![0, 1, 2, 3]);
        assert_eq!(out, vec![0, 1, 2, 3]);
    }

    /// The view is asked at the point as given (0x005155F4-0x00515610), for visible shapes (the PUSH 0x3 at 0x00515603).
    #[test]
    fn movies_under_point_asks_at_the_point_for_visible_shapes() {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        movies_under_point((-5, 37), &[true, true], &mut out, |i, p, kind| {
            seen.push((i, p, kind));
            false
        });
        assert_eq!(
            seen,
            vec![
                (0, (-5, 37), MOVIES_UNDER_POINT_HIT_TEST),
                (1, (-5, 37), MOVIES_UNDER_POINT_HIT_TEST)
            ]
        );
        assert_eq!(MOVIES_UNDER_POINT_HIT_TEST, 3);
        assert!(out.is_empty());
    }

    /// The answer is appended to, never cleared (push_back only); with no movie it is left as it was (0x005155AF).
    #[test]
    fn movies_under_point_appends_and_with_no_movie_adds_nothing() {
        let mut out = vec![7];
        movies_under_point((1, 1), &[], &mut out, |_, _, _| true);
        assert_eq!(out, vec![7]);
        movies_under_point((1, 1), &[false, true], &mut out, |_, _, _| true);
        assert_eq!(out, vec![7, 1]);
    }

    /// `PickUnderCursor` (0x0070EC46-0x0070EC88): the one selected member is passed over only while the camera is not the
    /// tactical one (`IsTacticalCamera` 0x0076EF50) and nothing is aimed (the targeting attribute at 0, 0x0070EC81); with
    /// the tactical camera, an aim, or a selection of any other size, nothing is.
    #[test]
    fn pick_skips_the_one_selected_member_only_outside_the_tactical_camera_and_an_aim() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        w.party_state_mut().selection.put(&[hero]);
        assert_eq!(pick_skips(&w, false, false), hero);
        assert_eq!(pick_skips(&w, true, false), crate::scripting::value::OBJECT_INVALID);
        assert_eq!(pick_skips(&w, false, true), crate::scripting::value::OBJECT_INVALID);
        assert_eq!(pick_skips(&w, true, true), crate::scripting::value::OBJECT_INVALID);
        let other = w.add(
            crate::world::state::object::ObjectType::Creature,
            "m",
            "m",
            1,
            Vec3::ZERO,
        );
        w.party_state_mut().selection.put(&[hero, other]);
        assert_eq!(pick_skips(&w, false, false), crate::scripting::value::OBJECT_INVALID);
        w.party_state_mut().selection.put(&[]);
        assert_eq!(pick_skips(&w, false, false), crate::scripting::value::OBJECT_INVALID);
    }

    /// `UpdateCursor` (0x0070F2A7, 0x0070F2AB): GUITargetedPlayer at 0 or -1 is no portrait's creature, so the pick decides;
    /// any other id is the creature.
    #[test]
    fn update_cursor_0x0070f270_targeted_player_0_or_minus_1_is_none() {
        assert_eq!(targeted_player(0), None);
        assert_eq!(targeted_player(-1), None);
        assert_eq!(targeted_player(i64::from(u32::MAX)), None);
        assert_eq!(targeted_player(9), Some(9));
    }

    /// 0x00714024: the id is the number truncated toward zero, not rounded, its low 32 bits a negative one's wrap.
    #[test]
    fn gui_external_id_truncates_toward_zero() {
        assert_eq!(gui_external_id(7.9), 7);
        assert_eq!(gui_external_id(-0.5), 0);
        assert_eq!(gui_external_id(-1.0), u32::MAX);
        assert_eq!(gui_external_id(f64::NAN), 0);
    }

    /// 0x0051D155: with no arguments the exe does not call `GuiAbilityRecords::Find` and answers 0.
    #[test]
    fn ability_exists_without_arguments_answers_zero_unasked() {
        let mut asked = false;
        let answer = gui_external_ability_exists(None, |_| {
            asked = true;
            true
        });
        assert_eq!(answer, 0.0);
        assert!(!asked);
    }

    /// 0x0051D16C, 0x0051D17D: Find is asked about the first argument truncated toward zero, its low 32 bits.
    #[test]
    fn ability_exists_asks_the_first_argument_truncated() {
        let mut asked = Vec::new();
        for n in [410000.9, -1.0, -0.5, 7.0] {
            gui_external_ability_exists(Some(n), |id| {
                asked.push(id);
                false
            });
        }
        assert_eq!(asked, vec![410000, -1, 0, 7]);
    }

    /// 0x0051D190, 0x0051D1A3: a record found answers 1, none answers 0.
    #[test]
    fn ability_exists_answers_whether_find_holds_the_ability() {
        assert_eq!(gui_external_ability_exists(Some(410000.0), |id| id == 410000), 1.0);
        assert_eq!(gui_external_ability_exists(Some(410001.0), |id| id == 410000), 0.0);
    }

    /// 0x0051D1A7: the answer is a number (GFx type 3), exactly 1 or 0 whatever the id.
    #[test]
    fn ability_exists_answers_the_number_one_or_zero() {
        for n in [None, Some(0.0), Some(-3.2), Some(f64::NAN), Some(1e30)] {
            let yes = gui_external_ability_exists(n, |_| true);
            let no = gui_external_ability_exists(n, |_| false);
            assert_eq!(no, 0.0);
            assert_eq!(yes, if n.is_some() { 1.0 } else { 0.0 });
        }
    }

    /// 0x0051EE10: with a module (0x0051EE46) the answer is its name (`ForScript_GetName` 0x0051B370, module +0x230),
    /// a string (type 5, 0x0051EE84).
    #[test]
    fn get_current_module_name_answers_the_modules_name() {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = "single player".into();
        assert_eq!(
            gui_external_get_current_module_name(&w),
            Some("single player".to_owned())
        );
    }

    /// 0x0051EE10: an empty name is still a string, not null: nothing tests the name between 0x0051EE60 and the type-5
    /// store at 0x0051EE84.
    #[test]
    fn get_current_module_name_answers_an_empty_name_as_a_string() {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = String::new();
        assert_eq!(gui_external_get_current_module_name(&w), Some(String::new()));
    }

    /// 0x0051EE10: with no module (`GetModule` 0x005D4FC0 null, the jump at 0x0051EE48) the answer is null (type 1,
    /// 0x0051EEEC), whatever name the world still holds.
    #[test]
    fn get_current_module_name_without_a_module_is_null() {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = "single player".into();
        let module = w.module();
        w.destroy(module);
        assert_eq!(gui_external_get_current_module_name(&w), None);
    }

    /// 0x0051EE10: the name is copied as the module holds it (`ForScript_GetName` 0x0051B370's copy, 0x004C2510), its
    /// case and spaces kept; nothing folds or trims it.
    #[test]
    fn get_current_module_name_keeps_the_names_text() {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = " Single Player ".into();
        assert_eq!(
            gui_external_get_current_module_name(&w),
            Some(" Single Player ".to_owned())
        );
    }

    /// The script the tests' module runs its events with.
    const MODULE_SCRIPT: &str = "module_events";

    /// Scripts answering the module's script and genev_tutorial with one that prints its event's type, int 0, creator and
    /// target (`ObjectToString`, -1 for none), one line each.
    struct Recorder;

    impl crate::scripting::events::Scripts for Recorder {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            use crate::scripting::commands::names::{
                GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_TARGET, GET_EVENT_TYPE,
                INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
            };
            use crate::scripting::machine::{Op, Script};
            use crate::scripting::value::Value;
            if name != MODULE_SCRIPT && name != crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT {
                return None;
            }
            let action = |command, args| Op::Action { command, args };
            let int = |i| Op::Const(Value::Int(i));
            let mut ops = vec![
                int(0),
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_TYPE, 1),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
                int(0),
                int(0),
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_INTEGER, 2),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ];
            for read in [GET_EVENT_CREATOR, GET_EVENT_TARGET] {
                ops.extend([
                    int(0),
                    action(GET_CURRENT_EVENT, 0),
                    action(read, 1),
                    action(OBJECT_TO_STRING, 1),
                    action(PRINT_STRING, 2),
                ]);
            }
            ops.push(Op::Retn);
            Some(std::sync::Arc::new(Script::assemble(name, ops)))
        }
    }

    /// A world whose module runs [`MODULE_SCRIPT`], the hero controlled, in a training mode whose step waits for `training`
    /// where one is given.
    fn scene_world(training: Option<i32>) -> crate::world::World {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.script_state_mut(module).unwrap().script = MODULE_SCRIPT.into();
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        if let Some(kind) = training {
            w.interface_mut().training_mode = 2;
            w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting {
                step: 1,
                kind,
                event: None,
            });
        }
        w
    }

    /// `ShowScene(scene)` with the inventory a container's view or not: the lines the scripts printed.
    fn show_scene(w: &mut crate::world::World, scene: i32, container: bool) -> Vec<String> {
        let mut scripts = Recorder;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.scripts = Some(&mut scripts);
        gui_opened(&mut f, scene, container);
        f.game.take_printed()
    }

    /// GUI_OPENED's lines as the recorder prints them: its type, its int 0, the module as creator and target.
    fn opened_lines(w: &crate::world::World, int0: i32) -> Vec<String> {
        let module = w.module().to_string();
        vec![GUI_OPENED.to_string(), int0.to_string(), module.clone(), module]
    }

    /// 0x0060AEB0: scene -1 is no scene (`CMP EBP,-1`, `JZ 0x0060b169` at 0x0060AEF2): nothing is raised, not even a
    /// training event a step waits for.
    #[test]
    fn show_scene_of_no_scene_does_nothing() {
        let mut w = scene_world(Some(TRAINING_GUI_INVENTORY_OPENED));
        assert!(show_scene(&mut w, -1, false).is_empty());
        assert!(w.interface().gui_shown.is_empty());
    }

    /// 0x0060AEB0: a scene already shown (its byte +0xBC, 0x0060AFA3) raises nothing (`JNZ 0x0060b165`): neither
    /// GUI_OPENED nor its training event. Once it is hidden, its next showing raises both again.
    #[test]
    fn show_scene_raises_nothing_for_a_scene_already_shown() {
        let mut w = scene_world(Some(TRAINING_GUI_TACTICS_OPENED));
        let first = show_scene(&mut w, GUI_TACTICS, false);
        assert_eq!(&first[..4], opened_lines(&w, GUI_TACTICS).as_slice());
        assert_eq!(first.len(), 8, "GUI_OPENED and the training event: {first:?}");
        assert!(show_scene(&mut w, GUI_TACTICS, false).is_empty());
        gui_closed(&mut w, GUI_TACTICS);
        let again = show_scene(&mut w, GUI_TACTICS, false);
        assert_eq!(again, first);
    }

    /// 0x0060AEB0: a scene newly shown raises EVENT_TYPE_GUI_OPENED (84, 0x0060B023) at once (`DeliverNow` 0x0064AD80 at
    /// 0x0060B065) with the module its sender and receiver (EDI pushed twice, 0x0060B063), its int 0 the scene's id
    /// (`SetInteger(0, scene)` at 0x0060B04B); nothing is left queued.
    #[test]
    fn show_scene_raises_gui_opened_on_the_module_with_the_scenes_id() {
        let mut w = scene_world(None);
        let queued = w.queue_len();
        assert_eq!(show_scene(&mut w, 22, false), opened_lines(&w, 22));
        assert_eq!(w.queue_len(), queued, "delivered inside the call, not queued");
        assert_eq!(
            show_scene(&mut w, GUI_INVENTORY, false),
            opened_lines(&w, GUI_INVENTORY)
        );
    }

    /// 0x0060AEB0: the inventory (8) as a container's view (its byte +0x22C, 0x0060B039) sends int 0 = 2 (`PUSH 0x2` at
    /// 0x0060B042), not 8. The container's byte is read only for scene 8 (`CMP EBP,0x8` at 0x0060B015).
    #[test]
    fn show_scene_of_a_containers_inventory_sends_2() {
        let mut w = scene_world(None);
        assert_eq!(show_scene(&mut w, GUI_INVENTORY, true), opened_lines(&w, 2));
        let mut w = scene_world(None);
        assert_eq!(show_scene(&mut w, 22, true), opened_lines(&w, 22));
    }

    /// 0x0060AEB0: after GUI_OPENED, the scene's training event goes to the tutorial control (`SendEvent(kind, 0)`
    /// 0x00693290), which runs genev_tutorial on the controlled creature: the inventory 0x427 (0x0060B0C6), level-up (46)
    /// 0x426 (0x0060B116), tactics (23) 0x425 (0x0060B15B). It has no creator and the creature as its target, and its int 0
    /// is the training mode.
    #[test]
    fn show_scene_sends_the_scenes_training_event_after_gui_opened() {
        for (scene, kind) in [
            (GUI_INVENTORY, TRAINING_GUI_INVENTORY_OPENED),
            (GUI_LEVEL_UP, TRAINING_GUI_LEVELUP_OPENED),
            (GUI_TACTICS, TRAINING_GUI_TACTICS_OPENED),
        ] {
            let mut w = scene_world(Some(kind));
            let hero = w.hero().to_string();
            let mut expected = opened_lines(&w, scene);
            expected.extend([kind.to_string(), "2".to_owned(), "-1".to_owned(), hero]);
            assert_eq!(show_scene(&mut w, scene, false), expected, "scene {scene}");
        }
    }

    /// 0x0060AEB0: the inventory as a container's view sends no training event (its byte read again, `JNZ 0x0060b165` at
    /// 0x0060B086), even to a step waiting for the inventory's.
    #[test]
    fn show_scene_of_a_containers_inventory_sends_no_training_event() {
        let mut w = scene_world(Some(TRAINING_GUI_INVENTORY_OPENED));
        assert_eq!(show_scene(&mut w, GUI_INVENTORY, true), opened_lines(&w, 2));
    }

    /// 0x0060AEB0: any scene but 8, 46 and 23 raises GUI_OPENED alone (`CMP EBP,0x17`, `JNZ 0x0060b165` at 0x0060B124),
    /// whichever training event a step waits for.
    #[test]
    fn show_scene_of_another_scene_sends_no_training_event() {
        for kind in [
            TRAINING_GUI_INVENTORY_OPENED,
            TRAINING_GUI_LEVELUP_OPENED,
            TRAINING_GUI_TACTICS_OPENED,
        ] {
            for scene in [0, 9, 22, 32] {
                let mut w = scene_world(Some(kind));
                assert_eq!(
                    show_scene(&mut w, scene, false),
                    opened_lines(&w, scene),
                    "{scene} {kind}"
                );
            }
        }
    }

    /// `UseWorldMapAsScreen` 0x006C6060 answers 1 (0x006C60DA) only with the world map's scene shown (+0xBC, 0x006C6077)
    /// and a travel state that is not 0 (`TEST EAX,EAX` at 0x006C6092): any non-zero state counts. A scene that is not
    /// shown, or a state of 0, answers 0 (0x006C60DE).
    #[test]
    fn use_world_map_as_screen_wants_the_scene_shown_and_any_travel_state() {
        for state in [1, TO_DESTINATION, 3, u8::MAX] {
            assert!(keeps_world_map_up(true, true, state), "state {state}");
            assert!(
                !keeps_world_map_up(true, false, state),
                "scene not shown, state {state}"
            );
        }
        assert!(!keeps_world_map_up(true, true, 0));
        assert!(!keeps_world_map_up(true, false, 0));
    }

    /// `UseWorldMapAsScreen` 0x006C6060 clears GameModeGUI's +0x95 (0x006C60A8) only when it answers 1: then the GUI
    /// mode's leave (0x007188C0) pops no screen and the travel's map stays up. When it answers 0, +0x95 stays set and
    /// the leave pops every screen, the world map included ([`crate::interface::tree::Tree::pop_full_screens`]).
    #[test]
    fn use_world_map_as_screen_keeps_the_map_up_through_the_leave_only_when_it_answers_1() {
        use crate::gui::full_screen::Screen;
        use crate::gui::tree::Tree;
        for (shown, state, kept) in [
            (true, TO_DESTINATION, true),
            (true, 0, false),
            (false, TO_DESTINATION, false),
        ] {
            let mut t = Tree { ..Tree::default() };
            t.full_screens.show_and_push(Screen::WorldMap);
            // The leave, behind +0x95.
            if !keeps_world_map_up(true, shown, state) {
                t.pop_full_screens();
            }
            assert_eq!(t.up(Screen::WorldMap), kept, "shown {shown}, state {state}");
        }
    }

    /// `UseWorldMapAsScreen` 0x006C6060 makes the world map the load's screen (`SetScreen(0x10)` at 0x006C60B3) only
    /// with a travel state that is not 0, and only for a kind that calls it. A state of 0 leaves the load its own screen.
    #[test]
    fn use_world_map_as_screen_makes_the_map_the_loads_screen_only_with_a_travel() {
        let mut w = crate::world::World::default();
        w.set_load_kind(7);
        assert!(!w.loading_screen_is_world_map(), "no travel: the load's own screen");
        w.world_map_complete_random_encounter();
        assert!(w.loading_screen_is_world_map());
        w.world_map_start_travelling("ran270ar", "start", None);
        assert!(w.loading_screen_is_world_map(), "any state but 0");
    }

    /// `UseWorldMapAsScreen` 0x006C6060 sets the book backing's ShowBlack (`SetShowBlack(true)` 0x00716A00 at 0x006C60D5)
    /// when the map is the load's screen and its scene is up. A load whose screen is not the map leaves ShowBlack as it
    /// was, on or off.
    #[test]
    fn use_world_map_as_screen_turns_the_black_backing_on_only_for_the_maps_load() {
        use crate::gui::full_screen::Screen;
        use crate::gui::tree::Tree;
        let mut t = Tree {
            loading_map: true,
            loading_up: true,
            ..Tree::default()
        };
        t.full_screens.show_and_push(Screen::WorldMap);
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.bookback.show_black, "the map as the load's screen");

        for before in [false, true] {
            let mut t = Tree {
                loading_map: false,
                loading_up: true,
                ..Tree::default()
            };
            t.full_screens.show_and_push(Screen::WorldMap);
            t.bookback.show_black = before;
            let (mut was_up, mut was_map) = (false, false);
            t.book_scene(&mut was_up, &mut was_map);
            assert_eq!(t.bookback.show_black, before, "another screen: untouched");
        }
    }

    /// `SetLoadKind` 0x006C63F0, the one caller, calls `UseWorldMapAsScreen` 0x006C6060 only for the kinds 4, 5 and 7
    /// (CALLs 0x006C647A, 0x006C64AC, 0x006C64CF). Any other kind keeps no map up, even with the scene shown and a travel.
    #[test]
    fn use_world_map_as_screen_is_asked_only_for_the_kinds_4_5_and_7() {
        use crate::gui::mode_effects::LoadKind;
        for kind in -1..=10 {
            let asked = matches!(kind, 4 | 5 | 7);
            assert_eq!(LoadKind::uses_world_map_as_screen(kind), asked, "kind {kind}");
            assert_eq!(keeps_world_map_up(asked, true, TO_DESTINATION), asked, "kind {kind}");
        }
        let mut w = crate::world::World::default();
        w.world_map_complete_random_encounter();
        for kind in [2, 3, 8] {
            w.set_load_kind(kind);
            assert!(!w.loading_screen_is_world_map(), "kind {kind}");
        }
    }

    /// 0x0051B370: the name is copied into the caller's own string (0x0051B387, 0x004C2510): reading it leaves the
    /// module's name as it was, and a later rename does not reach an answer already taken.
    #[test]
    fn get_current_module_name_answers_a_copy() {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = "single player".into();
        let first = gui_external_get_current_module_name(&w);
        assert_eq!(w.module_lists().module_name, "single player");
        w.module_lists_mut().module_name = "another module".into();
        assert_eq!(first, Some("single player".to_owned()));
        assert_eq!(
            gui_external_get_current_module_name(&w),
            Some("another module".to_owned())
        );
    }

    /// 0x00521320: "<table> <row ID> <column name>", the cell by the row's ID and the column's name as it stands.
    #[test]
    fn get_2da_value_by_column_name_0x00521320_reads_table_row_and_name() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByColumnName", "109 3 Label").unwrap();
        assert_eq!(
            ask,
            CellAsk {
                table: 109,
                row: 3,
                row_is_index: false,
                column: CellColumn::Name("Label"),
                typed: false
            }
        );
    }

    /// 0x00521120: a numeric column word is a name all the same, hashed as the others are.
    #[test]
    fn get_2da_value_by_row_index_column_name_0x00521120_takes_a_number_as_a_name() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByRowIndexColumnName", "109 0 12").unwrap();
        assert_eq!(ask.column, CellColumn::Name("12"));
        assert!(ask.row_is_index && !ask.typed);
    }

    /// 0x00520870: the M2DA form's third number is the column's hash, not its place, and the cell is typed.
    #[test]
    fn get_m2da_value_by_index_0x00520870_reads_a_column_hash() {
        let ask = gui_fs_command_cell_ask("GetM2DAValueByIndex", "89 2 3735928559").unwrap();
        assert_eq!(
            ask,
            CellAsk {
                table: 89,
                row: 2,
                row_is_index: true,
                column: CellColumn::Hash(0xDEAD_BEEF),
                typed: true
            }
        );
    }

    /// 0x00520AD0: "<table> <row ID> <column hash>": an int, an int and an unsigned int (0x00520B66, 0x00520B78,
    /// 0x00520B8A); a hash past i32 is read whole, and the cell is typed. What the stream does not give stays its preset
    /// 0 (0x00520B62, 0x00520B74, 0x00520B86), and after a failed read nothing more is read.
    #[test]
    fn get_m2da_value_0x00520ad0_reads_table_row_and_hash() {
        let ask = gui_fs_command_cell_ask("GetM2DAValue", "89 7 3735928559").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (89, 7, CellColumn::Hash(0xDEAD_BEEF)));
        assert!(ask.typed);
        let ask = gui_fs_command_cell_ask("GetM2DAValue", "89").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (89, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("GetM2DAValue", "89 x 5").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (89, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("GetM2DAValue", "").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Hash(0)));
    }

    /// 0x00520AD0: the row is the row's ID, not its place among the rows (unlike `GetM2DAValueByIndex` 0x00520870).
    #[test]
    fn get_m2da_value_0x00520ad0_takes_the_row_as_an_id() {
        let by_id = gui_fs_command_cell_ask("GetM2DAValue", "89 2 5").unwrap();
        let by_index = gui_fs_command_cell_ask("GetM2DAValueByIndex", "89 2 5").unwrap();
        assert!(!by_id.row_is_index);
        assert!(by_index.row_is_index);
        assert_eq!(by_id.row, 2);
    }

    /// 0x00520AD0: no table (the JZ at 0x00520BC6) or no cell of a known type (the type left -1, 0x00520BE2) answers null
    /// (type 1, preset at 0x00520BA5), not the empty string.
    #[test]
    fn get_m2da_value_0x00520ad0_answers_null_without_a_cell() {
        assert_eq!(gui_fs_command_get_m2da_value(None), M2daValue::Null);
    }

    /// 0x00520AD0: an int column's cell (type 1) is a number (`FILD`, 0x00520C0D), negatives included.
    #[test]
    fn get_m2da_value_0x00520ad0_answers_an_int_as_a_number() {
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Int(42))),
            M2daValue::Number(42.0)
        );
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Int(-3))),
            M2daValue::Number(-3.0)
        );
    }

    /// 0x00520AD0: a float column's cell (type 2) is its single float widened (`FLD float`, 0x00520C41): 0.1 answers
    /// the f32's value, not the double 0.1.
    #[test]
    fn get_m2da_value_0x00520ad0_answers_a_float_widened() {
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Float(1.5))),
            M2daValue::Number(1.5)
        );
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Float(0.1))),
            M2daValue::Number(f64::from(0.1f32))
        );
        assert_ne!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Float(0.1))),
            M2daValue::Number(0.1)
        );
    }

    /// 0x00520AD0: a bool column's cell (type 3) is a bool (type 2, 0x00520C74), not the number 0 or 1.
    #[test]
    fn get_m2da_value_0x00520ad0_answers_a_bool_as_a_bool() {
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Bool(true))),
            M2daValue::Bool(true)
        );
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Bool(false))),
            M2daValue::Bool(false)
        );
    }

    /// 0x00520AD0: a string or resource column's cell (types 0 and 4) is its text as it is (type 5, 0x00520CBA), a
    /// numeric-looking text and the empty text included.
    #[test]
    fn get_m2da_value_0x00520ad0_answers_a_text_as_a_string() {
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Text("Gen_Im Sword"))),
            M2daValue::String("Gen_Im Sword".to_owned())
        );
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Text("12"))),
            M2daValue::String("12".to_owned())
        );
        assert_eq!(
            gui_fs_command_get_m2da_value(Some(M2daCell::Text(""))),
            M2daValue::String(String::new())
        );
    }

    /// 0x00520F80: what the stream does not give is its preset 0, and after a failed read nothing more is read.
    #[test]
    fn get_2da_value_by_row_index_column_hash_0x00520f80_reads_missing_values_as_zero() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByRowIndexColumnHash", "109").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValueByColumnName", "x 3 Label").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Name("")));
        assert_eq!(gui_fs_command_cell_ask("GetNum2DARows", "1 2 3"), None);
    }

    /// 0x00520D30: "<table> <row ID> <column hash>": an int, an int and an unsigned int in turn (0x00520DC6, 0x00520DD8,
    /// 0x00520DEA), blanks skipped, each number ending at the first non-digit; a hash past i32 is read whole.
    #[test]
    fn get_2da_value_0x00520d30_reads_table_row_and_hash() {
        let ask = gui_fs_command_cell_ask("Get2DAValue", "  109\t-3 3735928559").unwrap();
        assert_eq!(
            (ask.table, ask.row, ask.column),
            (109, -3, CellColumn::Hash(0xDEAD_BEEF))
        );
        let ask = gui_fs_command_cell_ask("Get2DAValue", "109 3 5x").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 3, CellColumn::Hash(5)));
    }

    /// 0x00520D30: what the stream does not give stays its preset 0 (0x00520DC2, 0x00520DD4, 0x00520DE6), and after a
    /// failed read nothing more is read.
    #[test]
    fn get_2da_value_0x00520d30_reads_missing_values_as_zero() {
        let ask = gui_fs_command_cell_ask("Get2DAValue", "x 3 5").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValue", "109 x 5").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValue", "109").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 0, CellColumn::Hash(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValue", "").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Hash(0)));
    }

    /// 0x005215D0: "<table> <row index> <column index>": an int, an int and an unsigned int in turn (0x00521665,
    /// 0x00521677, 0x00521689), blanks skipped, each number ending at the first non-digit.
    #[test]
    fn get_2da_value_by_index_0x005215d0_reads_table_row_and_column() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "  109\t4 3").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 4, CellColumn::Place(3)));
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "109 4 3x").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 4, CellColumn::Place(3)));
    }

    /// 0x005215D0: each value is 0 before its read (0x00521661, 0x00521673, 0x00521685) and stays 0 where the stream
    /// gives none; after a failed read nothing more is read.
    #[test]
    fn get_2da_value_by_index_0x005215d0_reads_missing_values_as_zero() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "x 4 3").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Place(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "109 x 3").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 0, CellColumn::Place(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "109 4").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (109, 4, CellColumn::Place(0)));
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "").unwrap();
        assert_eq!((ask.table, ask.row, ask.column), (0, 0, CellColumn::Place(0)));
    }

    /// 0x005215D0: the column is read as an unsigned int (0x00521689), never a name: a word leaves it at its 0.
    #[test]
    fn get_2da_value_by_index_0x005215d0_reads_no_column_name() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "109 4 Label").unwrap();
        assert_eq!(ask.column, CellColumn::Place(0));
    }

    /// 0x005215D0: a negative column is the unsigned read's wrap (`operator>>(unsigned int&)` 0x00454190).
    #[test]
    fn get_2da_value_by_index_0x005215d0_wraps_a_negative_column() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "109 4 -1").unwrap();
        assert_eq!(ask.column, CellColumn::Place(u32::MAX));
    }

    /// 0x005215D0: the row and the column are both places (`Gui_Get2DACellAsString` 0x0051C580 at 0x005216CC), the
    /// answer text, not a typed value.
    #[test]
    fn get_2da_value_by_index_0x005215d0_takes_row_and_column_as_places() {
        let ask = gui_fs_command_cell_ask("Get2DAValueByIndex", "89 2 5").unwrap();
        assert!(ask.row_is_index);
        assert_eq!(ask.row, 2);
        assert_eq!(ask.column, CellColumn::Place(5));
        assert!(!ask.typed);
    }

    /// 0x005215D0: the cell is written by its column's type (`Gui_Get2DACellAsString` 0x0051C580): an int in decimal, a
    /// float with six decimals, a text as it is.
    #[test]
    fn get_2da_value_by_index_0x005215d0_writes_the_cell_by_its_type() {
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(-7.0), None, false))), "-7");
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(1.5), None, true))), "1.500000");
        assert_eq!(
            gui_fs_command_get_2da_value(Some((None, Some("Gen_Im Sword"), false))),
            "Gen_Im Sword"
        );
    }

    /// 0x005215D0: the answer is always a string (type 5, 0x005216F3), empty with no table (0x005216B7) or no cell of a
    /// known type.
    #[test]
    fn get_2da_value_by_index_0x005215d0_answers_empty_without_a_cell() {
        assert_eq!(gui_fs_command_get_2da_value(None), "");
        assert_eq!(gui_fs_command_get_2da_value(Some((None, None, false))), "");
    }

    /// 0x00520D30: the row is the row's ID (slot +0x50 by ID, 0x00520E3E), not its place, and the column a hash, not a
    /// name.
    #[test]
    fn get_2da_value_0x00520d30_takes_the_row_as_an_id_and_the_column_as_a_hash() {
        let ask = gui_fs_command_cell_ask("Get2DAValue", "89 2 12").unwrap();
        assert!(!ask.row_is_index);
        assert_eq!(ask.row, 2);
        assert_eq!(ask.column, CellColumn::Hash(12));
    }

    /// 0x00520D30: an int cell answers its decimal text (`IntToString` at 0x00520E6D).
    #[test]
    fn get_2da_value_0x00520d30_writes_an_int_in_decimal() {
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(-7.0), None, false))), "-7");
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(42.0), None, false))), "42");
    }

    /// 0x00520D30: a float cell answers `FloatToString`'s `%f`, six decimals (0x00520EA5).
    #[test]
    fn get_2da_value_0x00520d30_writes_a_float_with_six_decimals() {
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(1.5), None, true))), "1.500000");
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(2.0), None, true))), "2.000000");
    }

    /// 0x00520D30: a bool cell answers "1" or "0" (`SETNZ` at 0x00520ECF, then `IntToString`), not "true"/"false".
    #[test]
    fn get_2da_value_0x00520d30_writes_a_bool_as_one_or_zero() {
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(1.0), None, false))), "1");
        assert_eq!(gui_fs_command_get_2da_value(Some((Some(0.0), None, false))), "0");
    }

    /// 0x00520D30: a string or resource cell answers its text unchanged (slot +0x20 at 0x00520EFF).
    #[test]
    fn get_2da_value_0x00520d30_writes_a_text_as_it_is() {
        assert_eq!(
            gui_fs_command_get_2da_value(Some((None, Some(" Mixed Case.tga "), false))),
            " Mixed Case.tga "
        );
        assert_eq!(gui_fs_command_get_2da_value(Some((None, Some(""), false))), "");
    }

    /// 0x00520D30: no table (`JZ` at 0x00520E1A) or no cell of a known type (0x00520EE8) answers the empty string.
    #[test]
    fn get_2da_value_0x00520d30_answers_empty_without_a_cell() {
        assert_eq!(gui_fs_command_get_2da_value(None), "");
        assert_eq!(gui_fs_command_get_2da_value(Some((None, None, false))), "");
    }

    /// 0x00520D30: the answer is always a string (type 5 at 0x00520F24): the form is untyped, unlike `GetM2DAValue`
    /// 0x00520AD0, which takes the same argument and answers null with no cell.
    #[test]
    fn get_2da_value_0x00520d30_always_answers_a_string() {
        let ask = gui_fs_command_cell_ask("Get2DAValue", "89 2 12").unwrap();
        assert!(!ask.typed);
        let m2da = gui_fs_command_cell_ask("GetM2DAValue", "89 2 12").unwrap();
        assert!(m2da.typed);
        assert_eq!(gui_fs_command_get_2da_value(None), String::new());
    }

    /// A creature holding talent [`HELD`] and running it as its one modal ability.
    fn holder() -> (crate::world::World, u32) {
        use crate::game::abilities::held::AbilityType;
        let mut w = crate::world::World::default();
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            w.module(),
            Vec3::ZERO,
        );
        w.abilities_mut(c).unwrap().give(AbilityType::Talent, HELD);
        w.creature_data_mut(c).modal = vec![HELD];
        (w, c)
    }

    /// Fixture: the ability the creature holds and runs.
    const HELD: i32 = 300;

    /// 0x00715CA0: the creature and the ability are the argument's two unsigned ints, the ability asked of that
    /// creature's own lists; no creature answers nothing.
    #[test]
    fn has_ability_0x00715ca0_asks_the_creature_of_its_ability() {
        let (w, c) = holder();
        assert_eq!(gui_fs_command_has_ability(&w, &format!("{c} {HELD}")), Some(true));
        assert_eq!(gui_fs_command_has_ability(&w, &format!("{c} 301")), Some(false));
        assert_eq!(gui_fs_command_has_ability(&w, &format!("{} {HELD}", c + 1000)), None);
    }

    /// 0x00716250: the creature and the ability are the argument's two unsigned ints, the ability looked for in that
    /// creature's active modal list; no such creature answers `None` (the movie's false), whatever the ability.
    #[test]
    fn is_modal_ability_active_0x00716250_asks_the_creature_of_its_ability() {
        let (w, c) = holder();
        assert_eq!(
            gui_fs_command_is_modal_ability_active(&w, &format!("{c} {HELD}")),
            Some(true)
        );
        assert_eq!(
            gui_fs_command_is_modal_ability_active(&w, &format!("{c} 301")),
            Some(false)
        );
        assert_eq!(
            gui_fs_command_is_modal_ability_active(&w, &format!("{} {HELD}", c + 1000)),
            None
        );
    }

    /// 0x0071630B: an argument with no ability asks about ability 0; 0x007162F1: one with no number asks for creature
    /// 0xFFFFFFFF, and ability 0.
    #[test]
    fn object_and_number_0x00716250_reads_missing_numbers_as_preset() {
        assert_eq!(object_and_number("7"), (7, FS_COMMAND_NO_NUMBER));
        assert_eq!(object_and_number("x 5"), (FS_COMMAND_NO_OBJECT, FS_COMMAND_NO_NUMBER));
    }

    /// GoToGuiWithFollower 0x0060B430: a follower of the pool is the next GUI mode's, and its scene is shown; the movie's
    /// number is the creature's id.
    #[test]
    fn go_to_gui_with_follower_0x0060b430_takes_a_follower_of_the_pool() {
        assert_eq!(go_to_gui_with_follower("Inventory 7", &[3, 7]), Some(("Inventory", 7)));
        assert_eq!(
            go_to_gui_with_follower("CharacterRecord 3.0", &[3, 7]),
            Some(("CharacterRecord", 3))
        );
    }

    /// GoToGuiWithFollower 0x0060B430: a creature outside the pool (0x0060B46C) does nothing, the scene not shown either;
    /// a text with no creature is nothing to do.
    #[test]
    fn go_to_gui_with_follower_0x0060b430_does_nothing_outside_the_pool() {
        assert_eq!(go_to_gui_with_follower("Inventory 9", &[3, 7]), None);
        assert_eq!(go_to_gui_with_follower("Inventory", &[3, 7]), None);
    }

    /// A talk table of plain strings: id 7 is "Seven", id 0 is "Zero", id 255 is "Hex", id u32::MAX is "Max".
    fn talk(id: u32) -> Option<String> {
        match id {
            0 => Some("Zero".into()),
            7 => Some("Seven".into()),
            8 => Some("Eight".into()),
            255 => Some("Hex".into()),
            u32::MAX => Some("Max".into()),
            _ => None,
        }
    }

    /// The id read, with the talk table's text for it.
    fn asked(args: &str) -> (Option<u32>, String) {
        let mut id = None;
        let text = gui_fs_command_get_tlk_string(args, |i| {
            id = Some(i);
            talk(i)
        });
        (id, text)
    }

    /// The exe cuts at the first space (0x0051EB42): only what is before it is the id; what follows changes nothing.
    #[test]
    fn get_tlk_string_0x0051eae0_reads_the_id_before_the_first_space() {
        assert_eq!(asked("7 fallback text"), (Some(7), "Seven".into()));
        assert_eq!(asked("7 8"), (Some(7), "Seven".into()));
        assert_eq!(
            asked(&format!("7{GET_TLK_STRING_SEPARATOR}255 0")),
            (Some(7), "Seven".into())
        );
        assert_eq!(asked("7 "), (Some(7), "Seven".into()));
    }

    /// With no space the whole argument is the id's text (substr(0, npos), 0x0051EB55).
    #[test]
    fn get_tlk_string_0x0051eae0_with_no_space_reads_the_whole_argument() {
        assert_eq!(asked("7"), (Some(7), "Seven".into()));
        assert_eq!(asked("255"), (Some(255), "Hex".into()));
    }

    /// The id is String::WideToLong's (wcstoul base 0, 0x0051EB64): blanks other than the space skipped, prefixes set the
    /// base, junk after the digits ignored, a minus wraps, overflow is u32::MAX. Only a space cuts: a tab does not.
    #[test]
    fn get_tlk_string_0x0051eae0_reads_the_id_as_wcstoul_base_0() {
        assert_eq!(asked("\t7"), (Some(7), "Seven".into()));
        assert_eq!(asked("0xff"), (Some(255), "Hex".into()));
        assert_eq!(asked("0377"), (Some(255), "Hex".into()));
        assert_eq!(asked("010"), (Some(8), "Eight".into()));
        assert_eq!(asked("7abc"), (Some(7), "Seven".into()));
        assert_eq!(asked("7\tthen"), (Some(7), "Seven".into()));
        assert_eq!(asked("-1"), (Some(u32::MAX), "Max".into()));
        assert_eq!(asked("99999999999"), (Some(u32::MAX), "Max".into()));
    }

    /// No digits before the space is id 0, still looked up: a leading space cuts an empty id.
    #[test]
    fn get_tlk_string_0x0051eae0_reads_no_digits_as_id_0() {
        assert_eq!(asked(" 7"), (Some(0), "Zero".into()));
        assert_eq!(asked(""), (Some(0), "Zero".into()));
        assert_eq!(asked("abc 7"), (Some(0), "Zero".into()));
    }

    /// An id the table has answers its text (GetText 0x0051EBAE, resolved).
    #[test]
    fn get_tlk_string_0x0051eae0_answers_the_tables_text() {
        assert_eq!(gui_fs_command_get_tlk_string("7", talk), "Seven");
        assert_eq!(
            gui_fs_command_get_tlk_string("12 x", |_| Some("Anything".into())),
            "Anything"
        );
        assert_eq!(gui_fs_command_get_tlk_string("12", |_| Some(String::new())), "");
    }

    /// An id the table lacks answers the empty string (DAT_00ADEF14, 0x0051EBE8), never the text after the space.
    #[test]
    fn get_tlk_string_0x0051eae0_answers_empty_for_an_id_the_table_lacks() {
        assert_eq!(gui_fs_command_get_tlk_string("12 Fallback", talk), "");
        assert_eq!(gui_fs_command_get_tlk_string("12", talk), "");
        assert_eq!(gui_fs_command_get_tlk_string("7 x", |_| None), "");
    }

    /// The answer is always made (type 5, 0x0051EBF3): the table is asked exactly once, whatever the argument.
    #[test]
    fn get_tlk_string_0x0051eae0_always_answers_after_one_lookup() {
        for args in ["", " ", "x", "7", "7 8 9", "  ", "-", "0x"] {
            let mut asks = 0;
            let _text: String = gui_fs_command_get_tlk_string(args, |i| {
                asks += 1;
                talk(i)
            });
            assert_eq!(asks, 1, "{args:?}");
        }
    }

    /// One string argument: the attribute the path names answers its number (slot +0x34, 0x0051D073), looked up by that
    /// path (`Find` 0x005C6E80).
    #[test]
    fn get_number_0x0051cfd0_answers_the_named_attributes_number() {
        let mut asked = None;
        let answer = gui_external_get_number(1, Some("GUI.Gold"), |path| {
            asked = Some(path.to_owned());
            Some(42.5)
        });
        assert_eq!(answer, Some(42.5));
        assert_eq!(asked.as_deref(), Some("GUI.Gold"));
    }

    /// A path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051D04E/0x0051D056) answers null.
    #[test]
    fn get_number_0x0051cfd0_answers_null_for_a_path_naming_no_attribute() {
        assert_eq!(gui_external_get_number(1, Some("GUI.Nothing"), |_| None), None);
    }

    /// Any count but one (0x0051CFFE) answers null without a lookup, even with the first argument a string.
    #[test]
    fn get_number_0x0051cfd0_answers_null_without_a_lookup_for_any_count_but_one() {
        for (count, path) in [(0, None), (2, Some("GUI.Gold")), (3, Some("GUI.Gold"))] {
            let mut looked = false;
            let answer = gui_external_get_number(count, path, |_| {
                looked = true;
                Some(1.0)
            });
            assert_eq!(answer, None, "count {count}");
            assert!(!looked, "count {count}");
        }
    }

    /// One argument that is not a string (0x0051D00B) answers null without a lookup.
    #[test]
    fn get_number_0x0051cfd0_answers_null_without_a_lookup_for_an_argument_not_a_string() {
        let mut looked = false;
        let answer = gui_external_get_number(1, None, |_| {
            looked = true;
            Some(1.0)
        });
        assert_eq!(answer, None);
        assert!(!looked);
    }

    /// One string argument: the attribute the path names answers its text (slot +0x30, 0x0051ED12) as a string.
    #[test]
    fn get_value_0x0051ec60_answers_the_named_attributes_text() {
        let answer = gui_external_get_value(GUI_EXTERNAL_GET_VALUE_ARGS, Some("GUI.Name"), |_| {
            Some("Alistair".to_owned())
        });
        assert_eq!(answer.as_deref(), Some("Alistair"));
    }

    /// An attribute whose text is empty answers an empty string, not null: only a missing attribute (the pointer tested,
    /// 0x0051ECE0 to 0x0051ECEA) is null.
    #[test]
    fn get_value_0x0051ec60_answers_an_empty_text_as_an_empty_string() {
        let answer = gui_external_get_value(GUI_EXTERNAL_GET_VALUE_ARGS, Some("GUI.Name"), |_| Some(String::new()));
        assert_eq!(answer.as_deref(), Some(""));
    }

    /// A path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051ECE2/0x0051ECEA) answers null.
    #[test]
    fn get_value_0x0051ec60_answers_null_for_a_path_naming_no_attribute() {
        assert_eq!(
            gui_external_get_value(GUI_EXTERNAL_GET_VALUE_ARGS, Some("GUI.Nothing"), |_| None),
            None
        );
    }

    /// Any count but one (0x0051EC8B) answers null without a lookup, even with the first argument a string.
    #[test]
    fn get_value_0x0051ec60_answers_null_without_a_lookup_for_any_count_but_one() {
        for (count, path) in [
            (0, None),
            (GUI_EXTERNAL_GET_VALUE_ARGS + 1, Some("GUI.Name")),
            (GUI_EXTERNAL_GET_VALUE_ARGS + 2, Some("GUI.Name")),
        ] {
            let mut looked = false;
            let answer = gui_external_get_value(count, path, |_| {
                looked = true;
                Some("x".to_owned())
            });
            assert_eq!(answer, None, "count {count}");
            assert!(!looked, "count {count}");
        }
    }

    /// One argument that is not a string (0x0051EC9F) answers null without a lookup.
    #[test]
    fn get_value_0x0051ec60_answers_null_without_a_lookup_for_an_argument_not_a_string() {
        let mut looked = false;
        let answer = gui_external_get_value(GUI_EXTERNAL_GET_VALUE_ARGS, None, |_| {
            looked = true;
            Some("x".to_owned())
        });
        assert_eq!(answer, None);
        assert!(!looked);
    }

    /// The string is the token path given to `Find` (0x0051ECA8 to 0x0051ECC8) as it is: not trimmed or split.
    #[test]
    fn get_value_0x0051ec60_looks_up_the_whole_path_unchanged() {
        for path in ["GUI.SelectedChar.Name", " GUI.Name ", ""] {
            let mut asked = None;
            gui_external_get_value(GUI_EXTERNAL_GET_VALUE_ARGS, Some(path), |p| {
                asked = Some(p.to_owned());
                None
            });
            assert_eq!(asked.as_deref(), Some(path));
        }
    }

    /// The table number `GetNum2DARows` 0x0051C4B0 looks up: the whole argument read by `ForScript_StringToInt`
    /// (0x0051C50E, `wcstol` base 0).
    fn table_asked(args: &str) -> i32 {
        let mut asked = None;
        gui_fs_command_get_num_2da_rows(args, |t| {
            asked = Some(t);
            Some(1)
        });
        asked.expect("FindTable is always asked (0x0051C516)")
    }

    /// The argument is read as `wcstol(s, &end, 0)` reads it (0x0051C50E): leading blanks skipped, the base from the
    /// prefix, what follows the digits ignored, no digits 0.
    #[test]
    fn get_num_2da_rows_0x0051c4b0_reads_the_table_as_wcstol_base_0() {
        assert_eq!(table_asked("42"), 42);
        assert_eq!(table_asked("  42"), 42);
        assert_eq!(table_asked("42 7"), 42);
        assert_eq!(table_asked("42abc"), 42);
        assert_eq!(table_asked("0x10"), 16);
        assert_eq!(table_asked("010"), 8);
        assert_eq!(table_asked("-3"), -3);
        assert_eq!(table_asked("abc"), 0);
        assert_eq!(table_asked(""), 0);
    }

    /// A table found answers its row count (slot +0x14, 0x0051C526), for the table the argument names.
    #[test]
    fn get_num_2da_rows_0x0051c4b0_answers_the_found_tables_row_count() {
        let rows = |t: i32| match t {
            5 => Some(12),
            6 => Some(0),
            _ => None,
        };
        assert_eq!(gui_fs_command_get_num_2da_rows("5", rows), 12.0);
        assert_eq!(gui_fs_command_get_num_2da_rows("6", rows), 0.0);
        assert_eq!(gui_fs_command_get_num_2da_rows("0x5", rows), 12.0);
    }

    /// No such table: the count stays at the 0 stored at 0x0051C506 (`JZ` at 0x0051C51D skips slot +0x14).
    #[test]
    fn get_num_2da_rows_0x0051c4b0_answers_0_with_no_table() {
        assert_eq!(
            gui_fs_command_get_num_2da_rows("7", |_| None),
            f64::from(MISSING_TABLE_COUNT)
        );
        assert_eq!(gui_fs_command_get_num_2da_rows("junk", |_| None), 0.0);
    }

    /// The answer is always a number (`FILD` 0x0051C52C, type 3 at 0x0051C53B): the int count made a double, found
    /// table or not.
    #[test]
    fn get_num_2da_rows_0x0051c4b0_always_answers_a_number() {
        let n: f64 = gui_fs_command_get_num_2da_rows("1", |_| Some(300));
        assert_eq!(n, 300.0);
        let none: f64 = gui_fs_command_get_num_2da_rows("", |_| None);
        assert_eq!(none, 0.0);
    }

    /// `GuiFSCommand::SetValue` 0x0051BD40 cuts at the first space (find of 0x20 from 0, 0x0051BD8D): the path before it,
    /// the value all of what follows (`substr(pos + 1)`, 0x0051BDB9), later spaces and all.
    #[test]
    fn set_value_0x0051bd40_cuts_at_the_first_space() {
        assert_eq!(gui_fs_command_set_value("GUI.X 1"), ("GUI.X", "1"));
        assert_eq!(
            gui_fs_command_set_value("GUI.Name Two Words "),
            ("GUI.Name", "Two Words ")
        );
        assert_eq!(gui_fs_command_set_value("GUI.X  1"), ("GUI.X", " 1"));
        let cut = format!("GUI.Y{SET_VALUE_SEPARATOR}2");
        assert_eq!(gui_fs_command_set_value(&cut), ("GUI.Y", "2"));
        // A tab is not the cut: with no space the whole argument is both.
        assert_eq!(gui_fs_command_set_value("GUI.X\t1"), ("GUI.X\t1", "GUI.X\t1"));
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0 cuts its UTF-8 argument at the first space (`find(" ", 0, 1)`,
    /// 0x0051F76E): the path before it (`substr(0, pos)`, 0x0051F780), the value all after (`substr(pos + 1)`, 0x0051F79C),
    /// later spaces and all. Nothing is trimmed: a leading space gives an empty path, a second space starts the value, a
    /// trailing one leaves it empty; a tab is not the cut.
    #[test]
    fn set_value_unicode_0x0051f6e0_cuts_at_the_first_space() {
        assert_eq!(gui_fs_command_set_value_unicode("GUI.X 1"), ("GUI.X", "1".into()));
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.Name Two Words "),
            ("GUI.Name", "Two Words ".into())
        );
        assert_eq!(gui_fs_command_set_value_unicode("GUI.X  1"), ("GUI.X", " 1".into()));
        assert_eq!(gui_fs_command_set_value_unicode(" GUI.X 1"), ("", "GUI.X 1".into()));
        assert_eq!(gui_fs_command_set_value_unicode("GUI.X "), ("GUI.X", "".into()));
        assert_eq!(gui_fs_command_set_value_unicode(" "), ("", "".into()));
        let cut = format!("GUI.Y{SET_VALUE_UNICODE_SEPARATOR}2");
        assert_eq!(gui_fs_command_set_value_unicode(&cut), ("GUI.Y", "2".into()));
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.X\t1"),
            ("GUI.X\t1", "GUI.X\t1".into())
        );
    }

    /// 0x0051F6E0 with no space: find answers npos, the path is `substr(0, npos)` and npos + 1 wraps to 0 (0x0051F787), so
    /// both are the whole argument; an empty argument gives both empty.
    #[test]
    fn set_value_unicode_0x0051f6e0_with_no_space_both_are_the_whole_argument() {
        assert_eq!(gui_fs_command_set_value_unicode("GUI.X"), ("GUI.X", "GUI.X".into()));
        assert_eq!(gui_fs_command_set_value_unicode(""), ("", "".into()));
    }

    /// 0x0051F6E0 reads its argument only up to the first NUL (the length loop at 0x0051F740, copied at 0x0051F751): a
    /// space after it is no cut, and nothing after it reaches the path or the value.
    #[test]
    fn set_value_unicode_0x0051f6e0_reads_up_to_the_first_nul() {
        let args = format!("GUI.X 1{SET_VALUE_UNICODE_END}2");
        assert_eq!(gui_fs_command_set_value_unicode(&args), ("GUI.X", "1".into()));
        let args = format!("GUI.X{SET_VALUE_UNICODE_END} 2");
        assert_eq!(gui_fs_command_set_value_unicode(&args), ("GUI.X", "GUI.X".into()));
        let args = format!("{SET_VALUE_UNICODE_END}GUI.X 2");
        assert_eq!(gui_fs_command_set_value_unicode(&args), ("", "".into()));
    }

    /// 0x0051F6E0 cuts the UTF-8 bytes before the value is decoded (`DecodeString` 0x0090ED00 at 0x0051F811): a multi-byte
    /// character is never split, a no-break space is not the cut, and every code point under U+FFFE is kept as it is.
    #[test]
    fn set_value_unicode_0x0051f6e0_keeps_code_points_under_u_fffe() {
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.Name Ça ß 日本 \u{FFFD}"),
            ("GUI.Name", "Ça ß 日本 \u{FFFD}".into())
        );
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.X \u{FFFC}"),
            ("GUI.X", "\u{FFFC}".into())
        );
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.A\u{A0}b"),
            ("GUI.A\u{A0}b", "GUI.A\u{A0}b".into())
        );
    }

    /// In 0x0051F6E0's value U+FFFE and U+FFFF (the decoder's 0x0090E877 and 0x0090E87F) and every code point beyond the
    /// basic plane (`CMP EAX, 0xffff` at 0x0090ED20) are each stored as one U+FFFD (0x0090ED27).
    #[test]
    fn set_value_unicode_0x0051f6e0_replaces_code_points_from_u_fffe() {
        let r = DECODE_STRING_REPLACEMENT;
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.X a\u{FFFE}b\u{FFFF}c\u{10000}\u{1F600}\u{10FFFF}"),
            ("GUI.X", format!("a{r}b{r}c{r}{r}{r}").into())
        );
        assert_eq!(
            gui_fs_command_set_value_unicode(&format!("GUI.X {DECODE_STRING_FIRST_UNSTORED}")),
            ("GUI.X", r.to_string().into())
        );
    }

    /// 0x0051F6E0 decodes only the value: the path is made the token as it is (0x0051F829). With no space the value is
    /// the whole argument decoded, the path the argument untouched.
    #[test]
    fn set_value_unicode_0x0051f6e0_leaves_the_path_undecoded() {
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.\u{1F600} x"),
            ("GUI.\u{1F600}", "x".into())
        );
        assert_eq!(
            gui_fs_command_set_value_unicode("GUI.\u{1F600}"),
            ("GUI.\u{1F600}", format!("GUI.{DECODE_STRING_REPLACEMENT}").into())
        );
    }

    /// The argument is not trimmed: a leading space is the first space (position 0), so the path is empty and the value
    /// the rest.
    #[test]
    fn set_value_0x0051bd40_does_not_trim_a_leading_space() {
        assert_eq!(gui_fs_command_set_value(" GUI.X 1"), ("", "GUI.X 1"));
        assert_eq!(gui_fs_command_set_value(" "), ("", ""));
    }

    /// With no space the find answers npos: the path is the whole argument (`substr(0, npos)`), and npos + 1 wraps to 0
    /// (0x0051BDA7), so the value is the whole argument too.
    #[test]
    fn set_value_0x0051bd40_with_no_space_takes_the_whole_argument_as_path_and_value() {
        assert_eq!(gui_fs_command_set_value("GUI.X"), ("GUI.X", "GUI.X"));
        assert_eq!(gui_fs_command_set_value(""), ("", ""));
    }

    /// A space that ends the argument gives the path before it and an empty value.
    #[test]
    fn set_value_0x0051bd40_with_a_trailing_space_gives_an_empty_value() {
        assert_eq!(gui_fs_command_set_value("GUI.X "), ("GUI.X", ""));
    }

    /// `GuiFSCommand::SetTimeScale` 0x0051BEE0 reads the whole argument as `wcstod` does (0x0051BF2D): blanks skipped, the
    /// number as far as it goes, junk after it ignored, nothing cut at a space. Its only effect is the scale it sets: the
    /// movie is given no answer.
    #[test]
    fn set_time_scale_0x0051bee0_reads_the_whole_argument_as_wcstod_does() {
        assert_eq!(gui_fs_command_set_time_scale("2.5"), 2.5);
        assert_eq!(gui_fs_command_set_time_scale("2.5x"), 2.5);
        assert_eq!(gui_fs_command_set_time_scale(" 0.5 1"), 0.5);
        assert_eq!(gui_fs_command_set_time_scale("\t3"), 3.0);
        assert_eq!(gui_fs_command_set_time_scale("-1"), -1.0);
    }

    /// No number in the argument: wcstod gives 0, and 0 is the scale set.
    #[test]
    fn set_time_scale_0x0051bee0_without_a_number_sets_0() {
        assert_eq!(gui_fs_command_set_time_scale(""), 0.0);
        assert_eq!(gui_fs_command_set_time_scale("fast"), 0.0);
        assert_eq!(gui_fs_command_set_time_scale(" "), 0.0);
    }

    /// `GuiMovie::SetTimeScale` 0x005184E0: a scale above the limit (0x00AE7308) is set to the limit, also through the
    /// fscommand's argument.
    #[test]
    fn gui_movie_set_time_scale_0x005184e0_caps_above_the_limit() {
        assert_eq!(
            gui_movie_set_time_scale(GUI_MOVIE_MAX_TIME_SCALE + 0.5),
            GUI_MOVIE_MAX_TIME_SCALE
        );
        assert_eq!(gui_movie_set_time_scale(100.0), GUI_MOVIE_MAX_TIME_SCALE);
        assert_eq!(gui_movie_set_time_scale(f32::INFINITY), GUI_MOVIE_MAX_TIME_SCALE);
        assert_eq!(gui_fs_command_set_time_scale("9"), GUI_MOVIE_MAX_TIME_SCALE);
        assert_eq!(gui_fs_command_set_time_scale("1e3"), GUI_MOVIE_MAX_TIME_SCALE);
    }

    /// At the limit or under it the scale stays as given (the jump at 0x005184F6 taken unless C0 alone): the limit itself,
    /// 0, negatives, and a NaN (unordered).
    #[test]
    fn gui_movie_set_time_scale_0x005184e0_keeps_the_limit_and_under() {
        assert_eq!(
            gui_movie_set_time_scale(GUI_MOVIE_MAX_TIME_SCALE),
            GUI_MOVIE_MAX_TIME_SCALE
        );
        assert_eq!(gui_movie_set_time_scale(4.99), 4.99);
        assert_eq!(gui_movie_set_time_scale(1.0), 1.0);
        assert_eq!(gui_movie_set_time_scale(0.0), 0.0);
        assert_eq!(gui_movie_set_time_scale(-3.0), -3.0);
        assert_eq!(gui_movie_set_time_scale(f32::NEG_INFINITY), f32::NEG_INFINITY);
        assert!(gui_movie_set_time_scale(f32::NAN).is_nan());
        assert_eq!(gui_fs_command_set_time_scale("5"), GUI_MOVIE_MAX_TIME_SCALE);
    }

    /// `GuiMovie::GuiMovie` 0x0051A040 makes the scale 1.0 (`FLD1`, 0x0051A096): a movie that never sets it steps at the
    /// frame's own dt.
    #[test]
    fn gui_movie_0x0051a040_starts_at_real_speed() {
        assert_eq!(GUI_MOVIE_TIME_SCALE, 1.0);
        assert_eq!(movie_record_step_dt(0.1, GUI_MOVIE_TIME_SCALE), 0.1);
        assert_eq!(movie_record_step_dt(0.016, GUI_MOVIE_TIME_SCALE), 0.016);
    }

    /// `MovieRecord::Step` 0x0051ADA0 advances the movie by dt times its scale (0x0051AE26): what SetTimeScale set,
    /// capped, a 0 freezing it.
    #[test]
    fn movie_record_step_0x0051ada0_advances_by_dt_times_the_scale() {
        assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("2")), 0.2);
        assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("0.5")), 0.05);
        assert_eq!(
            movie_record_step_dt(0.1, gui_fs_command_set_time_scale("50")),
            0.1 * GUI_MOVIE_MAX_TIME_SCALE
        );
        assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("stop")), 0.0);
    }

    /// `StopMovie` 0x0051CBF0: a non-empty argument is the name posted, whole (0x0051CC2C, copied by 0x0051B130):
    /// blanks, case, an extension and inner spaces all kept.
    #[test]
    fn stop_movie_posts_the_argument_whole() {
        for name in [
            "load_town",
            "LoadScreen",
            "load_town.gfx",
            "load.swf",
            " load_town",
            "load_town ",
            "a b",
        ] {
            assert_eq!(gui_fs_command_stop_movie("sender", name), name);
        }
    }

    /// 0x0051CBF0 with an empty argument (length 0, 0x0051CC31): the sending movie's own name is assigned (0x0051CC45).
    #[test]
    fn stop_movie_with_no_name_stops_the_sender() {
        assert_eq!(gui_fs_command_stop_movie("load_town", ""), "load_town");
        assert_eq!(gui_fs_command_stop_movie("LoadScreen.gfx", ""), "LoadScreen.gfx");
    }

    /// 0x0051CBF0 checks the length alone (0x0051CC31): blanks are a name, not the sender's.
    #[test]
    fn stop_movie_blanks_are_not_empty() {
        for blanks in [" ", "  ", "\t", "\n"] {
            assert_eq!(gui_fs_command_stop_movie("load_town", blanks), blanks);
        }
    }

    /// 0x0051CBF0 always posts (0x0051CC7E), and the handler `HandleMessage_StopMovieMessage` 0x00511A50 finds the movie
    /// by the posted name exactly: an unknown name is still posted and handled, and stops nothing.
    #[test]
    fn stop_movie_is_posted_and_handled_whatever_the_name() {
        let loaded = ["tooltips", "load_town"];
        for args in ["nothing_loaded", "", "load_town"] {
            let name = gui_fs_command_stop_movie("sender", args);
            assert!(
                crate::gui::views::handle_message_stop_movie_message(name, &loaded).1,
                "{args:?}"
            );
        }
        let unknown = gui_fs_command_stop_movie("sender", "nothing_loaded");
        assert_eq!(
            crate::gui::views::handle_message_stop_movie_message(unknown, &loaded).0,
            None
        );
    }

    /// 0x0051CBF0 into 0x00511A50: the stop reaches the movie only by its exact name. A sender's empty argument stops
    /// the sender, and a name another case, padded or with an extension stops no movie.
    #[test]
    fn stop_movie_reaches_only_the_exactly_named_movie() {
        let loaded = ["tooltips", "load_town"];
        let stop = |sender, args| {
            crate::gui::views::handle_message_stop_movie_message(gui_fs_command_stop_movie(sender, args), &loaded).0
        };
        assert_eq!(stop("load_town", ""), Some(1));
        assert_eq!(stop("tooltips", "load_town"), Some(1));
        assert_eq!(stop("load_town", "tooltips"), Some(0));
        for near in [
            "Load_Town",
            "load_town.gfx",
            "load_town.swf",
            " load_town",
            "load_town ",
        ] {
            assert_eq!(stop("tooltips", near), None, "{near:?}");
        }
    }

    /// `AdvanceFrame` 0x0051CCC0 below a count of 2: a step by no time (`FLDZ` 0x0051CCFA), the count up by one
    /// (0x0051CD2F). The rule reads the movie's count alone: the command's argument is never read.
    #[test]
    fn advance_frame_steps_by_no_time_and_counts_below_two() {
        let mut advanced = 0;
        assert_eq!(
            gui_fs_command_advance_frame(&mut advanced),
            Some(GUI_FS_COMMAND_ADVANCE_FRAME_DT)
        );
        assert_eq!(advanced, 1);
        assert_eq!(gui_fs_command_advance_frame(&mut advanced), Some(0.0));
        assert_eq!(advanced, 2);
    }

    /// From the third on, no step and the count left as it is (`JGE` 0x0051CCEC to the epilogue).
    #[test]
    fn advance_frame_does_nothing_after_two() {
        let mut advanced = 0;
        gui_fs_command_advance_frame(&mut advanced);
        gui_fs_command_advance_frame(&mut advanced);
        for _ in 0..3 {
            assert_eq!(gui_fs_command_advance_frame(&mut advanced), None);
            assert_eq!(advanced, 2);
        }
        let mut past = 7;
        assert_eq!(gui_fs_command_advance_frame(&mut past), None);
        assert_eq!(past, 7);
    }

    /// A movie made again starts at 0 (`GuiMovie::GuiMovie` 0x0051A186): two steps again, whatever the last one had.
    #[test]
    fn advance_frame_a_new_movie_steps_twice_again() {
        let mut old = 0;
        while gui_fs_command_advance_frame(&mut old).is_some() {}
        assert_eq!(old, 2);
        let mut new = 0;
        let steps = (0..5)
            .filter(|_| gui_fs_command_advance_frame(&mut new).is_some())
            .count();
        assert_eq!(steps, 2);
    }

    /// The tests' `replace`, two of the replacements `ReplaceDesignerTags` 0x0051F110 makes: a dialog_tags row's tag
    /// replaced everywhere, here `<emp>` by `<b>`, then a tag the engine knows expanded, here `<FirstName/>` by "Ana".
    fn designer_tags(text: &str) -> String {
        text.replace("<emp>", "<b>").replace("<FirstName/>", "Ana")
    }

    /// 0x0051F2F0: 0x0051F110 is called once (0x0051F375) on the first argument's text, and what it leaves is answered
    /// as it is, nothing added or cut after the call.
    #[test]
    fn gui_external_replace_designer_tags_0x0051f2f0_answers_what_the_replace_leaves() {
        assert_eq!(
            gui_external_replace_designer_tags(Some("Hail, <emp><FirstName/></emp>!"), designer_tags),
            "Hail, <b>Ana</emp>!"
        );
        let mut calls = Vec::new();
        let answer = gui_external_replace_designer_tags(Some("<FirstName/>"), |text| {
            calls.push(text.to_owned());
            " what 0x0051F110 leaves ".to_owned()
        });
        assert_eq!(calls, ["<FirstName/>"]);
        assert_eq!(answer, " what 0x0051F110 leaves ");
    }

    /// 0x0051F2F0: GetLength 0x0090EDA0 and DecodeString 0x0090ED00 are given length -1 (0x0051F32C, 0x0051F367): the
    /// whole text reaches 0x0051F110, its spaces untrimmed, nothing split off, its non-ASCII characters in place, and
    /// past the wstring's inline 8 characters (0x0051F35D).
    #[test]
    fn gui_external_replace_designer_tags_0x0051f2f0_passes_the_whole_text() {
        let text = format!("  Ça ß \u{1F600} <FirstName/> ñ {} ", "x".repeat(300));
        let mut seen = String::new();
        let answer = gui_external_replace_designer_tags(Some(&text), |t| {
            seen = t.to_owned();
            designer_tags(t)
        });
        assert_eq!(seen, text);
        assert_eq!(answer, format!("  Ça ß \u{1F600} Ana ñ {} ", "x".repeat(300)));
    }

    /// 0x0051F2F0: no branch stands between the call of 0x0051F110 and the type-5 answer (0x0051F3A2, 0x0051F3B9): a
    /// text with nothing to replace comes back as it was, and an empty text, or one that becomes empty, is the empty
    /// string.
    #[test]
    fn gui_external_replace_designer_tags_0x0051f2f0_always_answers_a_string() {
        assert_eq!(
            gui_external_replace_designer_tags(Some("plain > words"), designer_tags),
            "plain > words"
        );
        assert_eq!(gui_external_replace_designer_tags(Some(""), designer_tags), "");
        assert_eq!(
            gui_external_replace_designer_tags(Some("<DogName/>"), |_| String::new()),
            ""
        );
    }

    /// The node files three names alone (0x00720612, 0x00720673, 0x007206D2): no other name is answered by them.
    #[test]
    fn gui_item_examine_0x00720460_files_three_names_only() {
        for name in ["Name", "itemtoken", "Rightside", "ShowItemExamineMessage", ""] {
            assert_eq!(gui_item_examine(name), None, "{name}");
        }
    }

    /// 0x0060C670 sets the container flag (0x0060C6B3): the inventory opens as the view of the message's object.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_shows_the_messages_container() {
        let (mut w, _, chest, _) = containers();
        assert_eq!(handle_message_show_container_gui_message(&w), None);
        w.interface_mut().open_container = Some(chest);
        w.interface_mut().open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
    }

    /// The panel's canAdd is the message's byte (+8 to +0xC, 0x0060C6BC) for a creature or a store too, not only a
    /// placeable: a store or the hero opened read-only shows read-only.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_hands_the_messages_can_add_for_any_container() {
        let (mut w, hero, _, store) = containers();
        for c in [store, hero] {
            w.interface_mut().open_container = Some(c);
            w.interface_mut().open_container_can_add = false;
            assert_eq!(handle_message_show_container_gui_message(&w), Some((c, false)));
            w.interface_mut().open_container_can_add = true;
            assert_eq!(handle_message_show_container_gui_message(&w), Some((c, true)));
        }
    }

    /// The byte is the message's, not the placeable's +0x618: a chest marked cannot-add (a body bag's decay) opened with
    /// canAdd 1 shows can-add, and one marked can-add opened with 0 shows read-only.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_ignores_the_placeables_own_flag() {
        let (mut w, _, chest, _) = containers();
        w.placeable_mut(chest).unwrap().container.cannot_add_items = true;
        w.interface_mut().open_container = Some(chest);
        w.interface_mut().open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
        w.placeable_mut(chest).unwrap().container.cannot_add_items = false;
        w.interface_mut().open_container_can_add = false;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, false)));
    }

    /// A later message replaces the earlier one: the same container opened again with another canAdd shows the latest.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_takes_the_latest_can_add() {
        let (mut w, _, chest, store) = containers();
        w.interface_mut().open_container = Some(chest);
        w.interface_mut().open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
        w.interface_mut().open_container_can_add = false;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, false)));
        w.interface_mut().open_container = Some(store);
        assert_eq!(handle_message_show_container_gui_message(&w), Some((store, false)));
    }

    /// `UseWorldMapAsScreen` 0x006C6060: only a map shown with a travel state clears GameModeGUI's +0x95 for a load of kind 4, 5 or 7;
    /// a load of any other kind, or with no travel, is popped by the leave.
    #[test]
    fn a_load_keeps_the_world_map_up_only_with_a_travel() {
        assert!(keeps_world_map_up(true, true, TO_DESTINATION));
        assert!(!keeps_world_map_up(true, true, 0), "no travel: popped");
        assert!(!keeps_world_map_up(true, false, TO_DESTINATION), "map not shown");
        assert!(!keeps_world_map_up(false, true, TO_DESTINATION), "another kind");
    }

    #[test]
    fn a_level_up_goes_to_who_the_handler_says() {
        let yes = |_| true;
        let no = |_| false;
        // The alert's flag and the controlled creature's own may: the controlled one.
        assert_eq!(levelup_target(1, true, true, Some(2), no), Some(1));
        // The record's button, or a controlled creature that may not: the message's, if it can.
        assert_eq!(levelup_target(1, true, false, Some(2), yes), Some(2));
        assert_eq!(levelup_target(1, false, true, Some(2), yes), Some(2));
        assert_eq!(levelup_target(1, true, false, Some(2), no), None);
        assert_eq!(levelup_target(1, false, false, None, yes), None);
    }

    /// 0x00715F70: the root of the ability's prerequisite line.
    #[test]
    fn first_prereq_of_0x00715f70_answers_the_root_of_the_line() {
        let d = line(100, 103);
        assert_eq!(first_prereq_of(&d, "103"), 100);
        assert_eq!(first_prereq_of(&d, "101"), 100);
        assert_eq!(first_prereq_of(&d, "100"), 100);
    }

    /// 0x00716029: at most 20 steps up the line.
    #[test]
    fn first_prereq_of_0x00715f70_walks_at_most_twenty_steps() {
        let d = line(100, 130);
        assert_eq!(first_prereq_of(&d, "130"), 130 - FIRST_PREREQ_OF_STEPS as u32);
        assert_eq!(first_prereq_of(&d, "120"), 100);
    }

    /// 0x00716018: an argument with no number leaves the id 0, so 0's line is answered, whatever follows.
    #[test]
    fn first_prereq_of_0x00715f70_unread_id_answers_zeros_line() {
        let d = line(0, 3);
        assert_eq!(first_prereq_of(&d, ""), 0);
        assert_eq!(first_prereq_of(&d, "abc 3"), 0);
        let d = line(100, 103);
        assert_eq!(first_prereq_of(&d, "abc 103"), 0);
    }

    /// 0x00454190: blanks skipped, the digits up to the first other character.
    #[test]
    fn first_prereq_of_0x00715f70_reads_the_id_as_a_stream() {
        let d = line(100, 103);
        assert_eq!(first_prereq_of(&d, "  103"), 100);
        assert_eq!(first_prereq_of(&d, "103xyz"), 100);
    }

    /// 0x0071603A..0x00716040: the answer is unsigned; an id past 2^31 (or "-1", read as 0xFFFFFFFF) is answered as it is.
    #[test]
    fn first_prereq_of_0x00715f70_answers_unsigned() {
        let d = line(100, 103);
        assert_eq!(first_prereq_of(&d, "2147483648"), 2_147_483_648);
        assert_eq!(first_prereq_of(&d, "-1"), u32::MAX);
    }

    /// A world with the hero, a chest (placeable) and a store, none of them opened.
    fn containers() -> (crate::world::World, u32, u32, u32) {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "",
            0,
            Vec3::ZERO,
        );
        let store = w.add(
            crate::world::state::object::ObjectType::Store,
            "store",
            "",
            0,
            Vec3::ZERO,
        );
        (w, hero, chest, store)
    }

    /// Fixture: one ability line, rows `from..=to` of abi_base each with a GUI record (GUIType 1, whose guitypes row has
    /// CombatTraining), each row's PrereqAbility the one before it, `from` the root.
    fn line(from: i32, to: i32) -> crate::test_support::TableRows {
        (from..=to).fold(
            crate::test_support::TableRows::default().int(0x6F, "CombatTraining", 1, 0),
            |table, row| {
                table
                    .int(1, "GUIType", row, 1)
                    .int(1, "PrereqAbility", row, if row == from { 0 } else { row - 1 })
            },
        )
    }
}
