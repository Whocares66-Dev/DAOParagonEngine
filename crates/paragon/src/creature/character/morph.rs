use paragon_assets::{Index, Morph};

/// `GUIPaperdoll::ClearPlayerCharMorph` (0x007FEED0): the save's morph field for the hero (SavegamePlayerMorph, 16950)
/// made empty, which the appearance page does as it begins going forward (0x00739D20), so the head saved before is
/// forgotten and the sliders make it again. Only the save's field goes: the paper creature's own head is
/// [`reset_head`]'s.
#[cfg(any(feature = "gui", test))]
pub fn clear_player_char_morph() {
    if let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = None;
    }
}

/// `CAppearance::ResetHead` (0x0074BA60), on the paper creature's appearance (the appearance page's start, 0x00739E44):
/// its morph resource let go (the handle set to none, 0x0074BAA5), its morph name made empty (`SetMorphName(L"")`,
/// 0x0074BAC5) and its head parts' three variations (+0x1A8..+0x1AA) set to 1. The paper creature is the hero's figure,
/// whose morph name is the head the sliders made last (`hero_look`), so that head is let go; the figure's head rows
/// are always 1 for those three (`hero_look`'s `head_rows`), so the variations stand as the reset leaves them.
#[cfg(any(feature = "gui", test))]
pub fn reset_head() {
    make_head(None);
}

/// `GUIPaperdoll::CommitHeadMorph` (0x00803000), core's
/// [`paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph`] over the head the sliders made: `run_queued`
/// makes the head the sliders stand on where it is not made yet (the paperdoll's queued commands), the made head's
/// morph file is the paper model's head, and the save's morph field for the hero ([`EMBEDDED_MORPH`], always there)
/// takes it. The made head stays the figure's. True where a head was committed.
#[cfg(feature = "gui")]
pub fn commit_head_morph(
    f: &mut paragon_core::scripting::commands::Functions<'_>,
    paper_creature: bool,
    run_queued: impl FnOnce(),
    hero: Option<u32>,
) -> bool {
    let mut saved = Vec::new();
    let paper_head = || {
        run_queued();
        MADE_HEAD
            .lock()
            .ok()
            .and_then(|m| m.as_ref().map(|(_, _, file)| file.clone()))
    };
    let committed = paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph(
        f,
        paper_creature,
        paper_head,
        Some(&mut saved),
        hero,
    );
    if committed && let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = (!saved.is_empty()).then(|| (EMBEDDED_MORPH_NAME.to_owned(), saved));
    }
    committed
}

/// The save's morph field for the hero (SavegamePlayerMorph, 16950): the head morph a loaded save carries
/// (savegame.rs) or creation committed (`commit_head_morph`), under the name `hero_look` gives it.
// Process-wide exception: prepared::prepare_creature calls assemble/assemble_look on the
// preparation pool without World access, and morph_bytes must resolve the saved hero there.
// Keep this registry synchronized until preparation accepts an app-owned morph snapshot.
static EMBEDDED_MORPH: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The name the saved hero's morph goes by.
pub const EMBEDDED_MORPH_NAME: &str = "savegame_hero.mor";

/// Keeps a morph file the save held for the hero, drawn as the game's morph resource of that name.
pub fn embed_morph(bytes: Vec<u8>) {
    make_head(None);
    if let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = (!bytes.is_empty()).then(|| (EMBEDDED_MORPH_NAME.to_owned(), bytes));
    }
}

/// The head character creation's sliders made last (gui_appearance.rs), under its name, with its morph file: the
/// engine's editor registers each head it makes as an in-memory morph resource `Head_Morph<n>`, n a running count
/// (0x00802E60, DAOLib dev/CHARGEN.md), the paperdoll's figure is given it by that name, and the head is written as a
/// morph file into the hero's save field as the page is left (`commit_head_morph`, 0x00803000), which a save keeps.
// Process-wide exception: the same preparation workers resolve composed head names through
// head_morph/made_head_morph, without World access. The counter shares this registry's lifetime.
static MADE_HEAD: std::sync::Mutex<Option<(String, Morph, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The stem of the name each head the sliders make is registered under (the wide string at 0x00B1BB38, pushed at
/// 0x00802EEE).
pub const COMPOSED_MORPH_STEM: &str = "Head_Morph";

/// `GUI::ComposeMorphTask::Execute` (0x00802E60): the name a head the sliders made is registered under, the stem and
/// the running count (`s_counter`, 0x00C3930C) in decimal, the count taken before it is raised (0x00802F05 to
/// 0x00802F0A): the first head is `Head_Morph0`, and each one after has the next number, none used twice.
pub fn compose_morph_name(count: &std::sync::atomic::AtomicU32) -> String {
    let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{COMPOSED_MORPH_STEM}{n}")
}

/// Keeps the head the sliders made and its morph file, under a new name ([`compose_morph_name`]); none lets it go (a
/// new game, a loaded save) and takes no number.
pub fn make_head(head: Option<(Morph, Vec<u8>)>) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if let Ok(mut m) = MADE_HEAD.lock() {
        *m = head.map(|(morph, file)| (compose_morph_name(&COUNT), morph, file));
    }
}

/// The name the head the sliders made last is registered under, none where there is none.
pub fn made_head() -> Option<String> {
    MADE_HEAD.lock().ok()?.as_ref().map(|(n, _, _)| n.clone())
}

/// The head the sliders made, where `name` is its registered name in any case (the engine's morph load lowercases the
/// name, 0x004C3970): what a figure given that name draws.
pub fn made_head_morph(name: &str) -> Option<Morph> {
    MADE_HEAD
        .lock()
        .ok()?
        .as_ref()
        .filter(|(n, _, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, m, _)| m.clone())
}

/// The hero's morph file, to be saved (SavegamePlayerMorph, 16950): the head character creation committed
/// (`CommitHeadMorph` 0x00803000 is the field's writer; a head the sliders made and the page did not commit is not in
/// it), else the one the loaded save held; empty where there is none.
pub fn hero_morph_bytes() -> Vec<u8> {
    EMBEDDED_MORPH
        .lock()
        .ok()
        .and_then(|m| m.as_ref().map(|(_, b)| b.clone()))
        .unwrap_or_default()
}

pub(super) fn embedded_morph() -> Option<String> {
    EMBEDDED_MORPH.lock().ok()?.as_ref().map(|(n, _)| n.clone())
}

/// A morph's file: the saved hero's embedded one, else the install's.
pub(super) fn morph_bytes(install: &Index, name: &str) -> Result<Vec<u8>, paragon_assets::Error> {
    if let Ok(m) = EMBEDDED_MORPH.lock()
        && let Some((n, bytes)) = m.as_ref()
        && n.eq_ignore_ascii_case(name)
    {
        return Ok(bytes.clone());
    }
    install.read(name)
}
