use crate::input::modes::InputModes;
use crate::input::tables::Group;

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
    /// group is what comes before the first space (`wstring::find` 0x0051C1FD, 0x0051C2ED), the text all after it. With
    /// no space the find gives npos, so the group is the whole argument and, npos + 1 wrapping to 0, so is the text.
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

#[cfg(test)]
mod named_group_tests;
#[cfg(test)]
mod tests;
