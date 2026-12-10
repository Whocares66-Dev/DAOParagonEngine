use bevy::prelude::Resource;
use paragon_assets::{Index, Morph};
use std::sync::Arc;

/// The name the saved hero's morph goes by.
pub const EMBEDDED_MORPH_NAME: &str = "savegame_hero.mor";

/// The stem of the name each head the sliders make is registered under (the wide string at 0x00B1BB38, pushed at
/// 0x00802EEE).
pub const COMPOSED_MORPH_STEM: &str = "Head_Morph";

/// `GUI::ComposeMorphTask::Execute` (0x00802E60): the name a head the sliders made is registered under, the stem and
/// the running count (`s_counter`, 0x00C3930C) in decimal, the count taken before it is raised (0x00802F05 to
/// 0x00802F0A): the first head is `Head_Morph0`, and each one after has the next number, none used twice.
pub fn compose_morph_name(count: &mut u32) -> String {
    let n = *count;
    *count = count.wrapping_add(1);
    format!("{COMPOSED_MORPH_STEM}{n}")
}

#[derive(Clone)]
struct MadeHead {
    name: String,
    morph: Morph,
    file: Vec<u8>,
}

/// App-owned hero head morph state: the save's embedded morph for the hero (`SavegamePlayerMorph`, 16950) and the
/// in-memory head character creation's sliders composed last (`Head_Morph<n>`).
///
/// Cloning is O(1) (`Arc` refcount bumps) so background creature preparation (`world::level::prepared`) can take an
/// immutable snapshot without `World` access.
#[derive(Resource, Default, Clone)]
pub struct HeroMorphs {
    /// The save's morph field for the hero (SavegamePlayerMorph, 16950): the head morph a loaded save carries
    /// (savegame.rs) or creation committed (`commit_head_morph`), under the name `hero_look` gives it.
    embedded: Option<Arc<(String, Vec<u8>)>>,
    /// The head character creation's sliders made last (gui_appearance.rs), under its name, with its morph file: the
    /// engine's editor registers each head it makes as an in-memory morph resource `Head_Morph<n>`, n a running count
    /// (0x00802E60, DAOLib dev/CHARGEN.md), the paperdoll's figure is given it by that name, and the head is written
    /// as a morph file into the hero's save field as the page is left (`commit_head_morph`, 0x00803000), which a save
    /// keeps.
    made_head: Option<Arc<MadeHead>>,
    next_composed_id: u32,
}

impl HeroMorphs {
    /// `GUIPaperdoll::ClearPlayerCharMorph` (0x007FEED0): the save's morph field for the hero (SavegamePlayerMorph,
    /// 16950) made empty, which the appearance page does as it begins going forward (0x00739D20), so the head saved
    /// before is forgotten and the sliders make it again. Only the save's field goes: the paper creature's own head is
    /// [`Self::reset_head`]'s.
    #[cfg(any(feature = "gui", test))]
    pub fn clear_player_char_morph(&mut self) {
        self.embedded = None;
    }

    /// `CAppearance::ResetHead` (0x0074BA60), on the paper creature's appearance (the appearance page's start,
    /// 0x00739E44): its morph resource let go (the handle set to none, 0x0074BAA5), its morph name made empty
    /// (`SetMorphName(L"")`, 0x0074BAC5) and its head parts' three variations (+0x1A8..+0x1AA) set to 1. The paper
    /// creature is the hero's figure, whose morph name is the head the sliders made last (`hero_look`), so that head
    /// is let go; the figure's head rows are always 1 for those three (`hero_look`'s `head_rows`), so the variations
    /// stand as the reset leaves them.
    #[cfg(any(feature = "gui", test))]
    pub fn reset_head(&mut self) {
        self.make_head(None);
    }

    /// `GUIPaperdoll::CommitHeadMorph` (0x00803000), core's
    /// [`paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph`] over the head the sliders made:
    /// `run_queued` makes the head the sliders stand on where it is not made yet (the paperdoll's queued commands),
    /// the made head's morph file is the paper model's head, and the save's morph field for the hero takes it. The
    /// made head stays the figure's. True where a head was committed.
    #[cfg(feature = "gui")]
    pub fn commit_head_morph(
        &mut self,
        f: &mut paragon_core::scripting::commands::Functions<'_>,
        paper_creature: bool,
        run_queued: impl FnOnce(&mut Self),
        hero: Option<u32>,
    ) -> bool {
        let mut saved = Vec::new();
        let paper_head = || {
            run_queued(self);
            self.made_head.as_ref().map(|m| m.file.clone())
        };
        let committed = paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph(
            &mut f.game,
            paper_creature,
            paper_head,
            Some(&mut saved),
            hero,
        );
        if committed {
            self.embedded = (!saved.is_empty()).then(|| Arc::new((EMBEDDED_MORPH_NAME.to_owned(), saved)));
        }
        committed
    }

    /// Keeps a morph file the save held for the hero, drawn as the game's morph resource of that name.
    pub fn embed_morph(&mut self, bytes: Vec<u8>) {
        self.make_head(None);
        self.embedded = (!bytes.is_empty()).then(|| Arc::new((EMBEDDED_MORPH_NAME.to_owned(), bytes)));
    }

    /// Keeps the head the sliders made and its morph file, under a new name ([`compose_morph_name`]); none lets it go
    /// (a new game, a loaded save) and takes no number.
    pub fn make_head(&mut self, head: Option<(Morph, Vec<u8>)>) {
        self.made_head = head.map(|(morph, file)| {
            Arc::new(MadeHead {
                name: compose_morph_name(&mut self.next_composed_id),
                morph,
                file,
            })
        });
    }

    /// The name the head the sliders made last is registered under, none where there is none.
    pub fn made_head(&self) -> Option<String> {
        self.made_head.as_ref().map(|m| m.name.clone())
    }

    /// The head the sliders made, where `name` is its registered name in any case (the engine's morph load lowercases
    /// the name, 0x004C3970): what a figure given that name draws.
    pub fn made_head_morph(&self, name: &str) -> Option<Morph> {
        self.made_head
            .as_ref()
            .filter(|m| m.name.eq_ignore_ascii_case(name))
            .map(|m| m.morph.clone())
    }

    /// The hero's morph file, to be saved (SavegamePlayerMorph, 16950): the head character creation committed
    /// (`CommitHeadMorph` 0x00803000 is the field's writer; a head the sliders made and the page did not commit is not
    /// in it), else the one the loaded save held; empty where there is none.
    pub fn hero_morph_bytes(&self) -> &[u8] {
        self.embedded.as_deref().map_or(&[], |(_, bytes)| bytes.as_slice())
    }

    pub(super) fn embedded_morph(&self) -> Option<String> {
        self.embedded.as_deref().map(|(name, _)| name.clone())
    }

    fn embedded_bytes(&self, name: &str) -> Option<&[u8]> {
        self.embedded
            .as_deref()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, bytes)| bytes.as_slice())
    }
}

/// A morph's file: the saved hero's embedded one, else the install's.
pub(super) fn morph_bytes(
    install: &Index,
    morphs: Option<&HeroMorphs>,
    name: &str,
) -> Result<Vec<u8>, paragon_assets::Error> {
    if let Some(bytes) = morphs.and_then(|m| m.embedded_bytes(name)) {
        return Ok(bytes.to_vec());
    }
    install.read(name)
}
