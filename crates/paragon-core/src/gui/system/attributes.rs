/// The first space divides the arguments to `SetValue` (0x0051BD7F), `SetValueUnicode` (0x0051F769),
/// and `GetTlkString` (0x0051EB31).
pub(super) const ARGUMENT_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::SetValue` 0x0051BD40, a movie's "<attribute path> <value>": the path whose attribute is set and the
/// text it is set from. The argument is not trimmed: it is cut at its first space (0x0051BD8D); the path is the text
/// before it (`substr(0, pos)`, 0x0051BDA0) and the value all after it (`substr(pos + 1)`, 0x0051BDB9). With no space
/// the find answers npos: the path is the whole argument, and npos + 1 wraps to 0, so the value is the whole argument
/// too. The attribute (`TokenManager::Get` then `Find`) is set through its own slot +0x28 only where it is neither null
/// nor the null attribute (0x0051BDD6 to 0x0051BDED): a path the tree lacks takes nothing.
pub fn gui_fs_command_set_value(args: &str) -> (&str, &str) {
    args.split_once(ARGUMENT_SEPARATOR).unwrap_or((args, args))
}

/// The byte `SetValueUnicode`'s argument ends at: its length is counted up to it (`CMP DL, BL` with BL 0, 0x0051F745).
pub(super) const SET_VALUE_UNICODE_END: char = '\u{0}';

/// The first code point `GUTF8Util::DecodeString` 0x0090ED00 does not store in its 16-bit unit: only those below 0xFFFF
/// pass (`CMP EAX, 0xffff` at 0x0090ED20), and its decoder 0x0090E7B0 has already replaced this one (`CMP EDI, 0xfffe`
/// at 0x0090E877).
pub(super) const DECODE_STRING_FIRST_UNSTORED: char = '\u{FFFE}';

/// What `GUTF8Util::DecodeString` stores for a code point it does not keep (`MOV EAX, 0xfffd` at 0x0090ED27).
pub(super) const DECODE_STRING_REPLACEMENT: char = '\u{FFFD}';

/// `GUTF8Util::DecodeString` 0x0090ED00 (its length from `GUTF8Util::GetLength` 0x0090EDA0) of a whole UTF-8 text
/// into 16-bit units: every code point from U+FFFE on, the basic plane's last two and all beyond it, becomes one U+FFFD.
/// Left: the decoder's replacement of malformed UTF-8 and of surrogates (0x0090E7B0), which a `&str` cannot hold.
fn decode_string(text: &str) -> String {
    let decode = |c: char| {
        if c >= DECODE_STRING_FIRST_UNSTORED {
            DECODE_STRING_REPLACEMENT
        } else {
            c
        }
    };
    text.chars().map(decode).collect()
}

/// `GuiFSCommand::SetValueUnicode` 0x0051F6E0, a movie's "<attribute path> <value>" as UTF-8: the path whose attribute
/// is set and the text it is set from. The argument is read to its first NUL (the length counted at 0x0051F740, copied
/// at 0x0051F751) and, untrimmed, cut at its first space (0x0051F76E): the path is the text before it (`substr(0,
/// pos)`, 0x0051F780) and the value all after it (`substr(pos + 1)`, 0x0051F79C); with no space the find answers npos
/// and npos + 1 wraps to 0 (0x0051F787), so both are the whole argument. The value is decoded to 16-bit units
/// ([`decode_string`], at 0x0051F7BF and 0x0051F811); the path is not decoded but widened a byte to a unit
/// (`ECString(const char*)` 0x004C4140 at 0x0051F829, `assign` of the narrow string's bytes, each a signed `char`
/// sign-extended: the build has no /J), so a byte from 0x80 up is the unit 0xFF80 up. The attribute
/// (`TokenManager::Get` 0x0051F838 then `Find` 0x0051F83F) is set through its own slot +0x28 (0x0051F872) only where it
/// is neither null nor the null attribute (0x0051F857, 0x0051F85B): a path the tree lacks takes nothing. Nothing is
/// answered.
pub fn gui_fs_command_set_value_unicode(args: &str) -> (String, String) {
    let args = args.split(SET_VALUE_UNICODE_END).next().unwrap_or_default();
    let (path, value) = gui_fs_command_set_value(args);
    let widen = |b: u8| char::from_u32(u32::from(b as i8 as u16)).unwrap_or_default();
    (path.bytes().map(widen).collect(), decode_string(value))
}

/// `GuiFSCommand::GetTlkString` 0x0051EAE0, a movie's "<string id> ...": the whole argument made a wide string
/// (0x0051EB2A), cut at its first space (0x0051EB42), the text before it (`substr(0, pos)`, 0x0051EB55; the whole
/// argument with no space, npos) read by `String::WideToLong` (0x0051EB64,
/// [`wcstoul`](crate::scripting::strings::wcstoul) base 0: blanks skipped, the base from the prefix, junk after
/// ignored, 0 for no digits). The text after the space is taken (0x0051EB8B) but never read. A `LocString` of the id
/// (0x0051EB9D) is resolved through the talk table (`string`); its text (`GetText` 0x0051EBAE) is answered where it
/// resolved (`EnsureResolved` 0x0051EBB9), else the empty string (`DAT_00ADEF14`, 0x0051EBE8), always as a wide string
/// (the return value's type 5, 0x0051EBF3).
pub fn gui_fs_command_get_tlk_string(args: &str, string: impl FnOnce(u32) -> Option<String>) -> String {
    let id = args.split_once(ARGUMENT_SEPARATOR).map_or(args, |(id, _)| id);
    string(crate::scripting::strings::wcstoul(id)).unwrap_or_default()
}

/// The argument count for `GuiExternal::GetNumber` (0x0051CFFA) and `GetValue` (0x0051EC8B).
pub(super) const GUI_EXTERNAL_GET_VALUE_ARGS: usize = 1;

/// `GuiExternal::GetNumber` 0x0051CFD0: with exactly one argument (0x0051CFFA) and it a string (GFx type 4,
/// 0x0051D008), the attribute the string names (`TokenManager::Find` 0x005C6E80) answers its number (slot +0x34,
/// 0x0051D073; `find`), a number to the movie (GFx type 3, 0x0051D079); a path naming no attribute (`Find` null or
/// `g_nullAttribute`, 0x0051D04C, 0x0051D050), any other count or a first argument that is not a string answer null
/// (GFx type 1, 0x0051D0A1, 0x0051D0DA), the last two without a lookup. `count` is the arguments' count, `path` the
/// first's string (`None` for none or not a string); `None` answered is null.
pub fn gui_external_get_number(
    count: usize,
    path: Option<&str>,
    find: impl FnOnce(&str) -> Option<f64>,
) -> Option<f64> {
    find_attribute(count, path, find)
}

/// `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump): with exactly one argument (0x0051EC8B) and
/// it a string (GFx type 4, 0x0051EC9F), the attribute the string names (`TokenManager::Find` 0x005C6E80) answers its
/// text (slot +0x30, 0x0051ED12; `find`), a wide string to the movie (GFx type 5, 0x0051ED27); a path naming no
/// attribute (`Find` null or `g_nullAttribute`, 0x0051ECE2, 0x0051ECEA), any other count or a first argument that is
/// not a string answer null (GFx type 1, 0x0051ED69, 0x0051EDA6), the last two without a lookup. `count` is the
/// arguments' count, `path` the first's string (`None` for none or not a string); `None` answered is null.
pub fn gui_external_get_value(
    count: usize,
    path: Option<&str>,
    find: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    find_attribute(count, path, find)
}

fn find_attribute<T>(count: usize, path: Option<&str>, find: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    if count != GUI_EXTERNAL_GET_VALUE_ARGS {
        return None;
    }
    find(path?)
}

/// `GuiExternal::GetCurrentModuleName` 0x0051EE10 (registered by `GuiCommands` 0x005228E0; its arguments unread): with
/// the app (`g_clientExoApp` 0x00C327EC, 0x0051EE39; always there in Paragon) and a module (`CClientExoApp::GetModule`
/// 0x005D4FC0, `TEST EAX,EAX` 0x0051EE46), the module's name (`CCModule::ForScript_GetName` 0x0051B370, module +0x230,
/// [`crate::world::area_list::ModuleLists::module_name`]) as a wide string to the movie (GFx type 5, 0x0051EE84), even
/// an empty one; with no module, null (GFx type 1, 0x0051EEEC). `None` answered is null.
pub fn gui_external_get_current_module_name(world: &crate::world::World) -> Option<String> {
    world.get(world.module())?;
    Some(world.module_lists().module_name.clone())
}

/// `GuiExternal::ReplaceDesignerTags` 0x0051F2F0: the first argument's string (its value, argument +8, read at
/// 0x0051F325 and again at 0x0051F351; nothing else of the arguments is read), decoded whole from UTF-8
/// ([`decode_string`], `GetLength` and `DecodeString` both with length -1), goes through
/// `ReplaceDesignerTags` 0x0051F110 (`replace`, called at 0x0051F375), and what that leaves is the answer: always a
/// string (GFx type 5, 0x0051F3A2; set at 0x0051F3B9), empty or not, since no branch stands between the call and the
/// answer. `GuiFSCommand::ReplaceDesignerTags` 0x0051F410 is the same over its whole argument (decoded at 0x0051F44C
/// and 0x0051F485, replaced at 0x0051F48F), answered as the fscommand's value.
/// `first` is the first argument's string, `None` when there is no first argument or it is not a string. The exe
/// tests neither the count nor the type and would read whatever lies at +8 as a string pointer; the game's movies
/// always pass a string, so that read is not ported: `None` is taken as the empty text, which keeps the one outcome the
/// function has, a string.
pub fn gui_external_replace_designer_tags(first: Option<&str>, replace: impl FnOnce(&str) -> String) -> String {
    replace(&decode_string(first.unwrap_or_default()))
}

/// ActionScript's `escape` undone: `%XX` and `%uXXXX`.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((plain, escape)) = rest.split_once('%') {
        out.push_str(plain);
        let (start, end) = if escape.starts_with('u') { (1, 5) } else { (0, 2) };
        let decoded = escape
            .get(start..end)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        if let Some(c) = decoded {
            out.push(c);
            rest = &escape[end..];
        } else {
            out.push('%');
            rest = escape;
        }
    }
    out.push_str(rest);
    out
}
