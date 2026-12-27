//! The data tree's lists and the screens' creature as attributes: what tells an observer that the way to its value has
//! changed, where the value's own text has not.
//!
//! In the exe a list is an attribute holding its members (`Attribute<ECDynArray<T*>, IndexedPointerMemberLookup, ...>`,
//! a pointer each, as `Party.Members` holds the party's creatures), its own text empty (slot 12 of the vftable
//! 0x00B05BA4 is `Stub::ReturnEmptyWString` 0x00403260); `GUI.SelectedChar` is an attribute holding a creature's id
//! (the GUI system's +0x15C, set by `SetSelectedChar` 0x0060C830 through its `Set`). An observer walking a path through
//! either observes it, and when it tells, walks again (observer.rs).
//!
//! What happens, in order, each frame:
//! 1. the frame's refresh writes the views from the world;
//! 2. [`Tree::file_lists`] sets each list to its members, an identity each, and `GUI.SelectedChar` to the screens'
//!    creature: each tells only when it differs (`Set` 0x007358C0), as the exe's owners build a list again only when
//!    what it lists changed (the inventory's views on `PartyBackpackChangedMessage`, the effect list on a change of
//!    effects);
//! 3. a list whose owner builds it whatever it holds tells there: [`Tree::chains_found`] (`AbilityChains::Find`
//!    0x0062E9C0, the notice at 0x0062EA45);
//! 4. each observer's walk ([`Tree::walk`]) reads the notices of the lists and the pointer its path passes
//!    ([`Tree::trail`]) and the value at its end.
//!
//! A member's identity is what a list entry is to the movie: an item entry its item and group size
//! (`FilteredGroupedItemView`'s Entry, 0x007F8800), a quest its plot and the marks the journal's list shows, a save its
//! slot and name. The values below a member are its own attributes, compared by their text.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use super::Tree;
use super::attribute::{Attribute, Notices};
use super::observer::Walk;
use crate::ai::tactics::party_tactics::PartyTactics;
use crate::gui::views::Member;

/// A list of the data tree, by the path the movies read it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// `Party.Members`: the party bar's creatures (`CCParty::RebuildBar` 0x00635B60).
    PartyMembers,
    /// `Party.Summons`: the bar's summons, a slot each (`RebuildBar` 0x00635B60, `summons.Set` at 0x00635F2E).
    PartySummons,
    /// `Party.PoolMembers`: the party's pool (+0x244).
    PoolMembers,
    /// A creature's `EffectList`, by the creature's id (`CCCreature::RefreshEffectList` 0x006B9470, run when its
    /// effects change, 0x006BBCB0).
    Effects(u32),
    /// The level-up's and creation's lists of a kind (1 `TalentChains`, 2 `SpellChains`, 3 `SkillChains`).
    Chains(i32),
    /// `Journal.PlotList` and `Journal.CompletedPlots`.
    ActiveQuests,
    CompletedQuests,
    /// `Journal.CodexGroups`.
    CodexGroups,
    /// `Journal.Conversations`, the conversation history.
    Conversations,
    /// `Journal.PlotGivers`, `Journal.PlotDestinations` and `MapNoteList.MapNotes`, the area map's pins (0x006F1FE0,
    /// 0x006F20E0, 0x007C4370).
    PlotGivers,
    PlotDestinations,
    MapNotes,
    /// `WorldMap.PrimaryMap.Locations`.
    WorldMapLocations,
    /// `SaveLoad.SaveFileList` and `SaveLoad.HeroList`.
    SaveFiles,
    Heroes,
    /// `GUIInventory.ContainerView`, `GUIInventory.PartyBackpackView` and `GUIInventory.PartyPlotItemsView`.
    ContainerItems,
    InventoryBackpack,
    InventoryPlotItems,
    /// `GUIStore.StoreView` and `GUIStore.PartyBackpackView`.
    StoreItems,
    StoreBackpack,
    /// `Client.ModuleInfoList`: non-base modules and enabled Type 2 add-in campaigns.
    ModuleInfoList,
    /// The creation screen's pre-release characters.
    SeededCharacters,
    /// `Conversation.Responses`.
    Responses,
    /// The roots filed for the object a screen is open on: `Container` (`RegisterToken` in
    /// `HandleMessage_ShowInventoryGUIMessage` 0x0060C530) and `Store`. Filing another object is the root's `Set`
    /// (`TokenManager::SetObject` 0x005C6650).
    ContainerRoot,
    StoreRoot,
}

/// The lists' attributes, each holding a fingerprint of its members' identities.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    by_list: HashMap<List, Attribute<(usize, u64)>>,
    /// `GUI.SelectedChar` (+0x15C): the screens' creature, none where there is none.
    selected_char: Attribute<Option<u32>>,
    /// `GUI.ShowBookBack` (+0x268, `SetShowBookBack` 0x0060B1A0 through its `Set` 0x007358C0): set at each show and
    /// close of a book screen, telling its observers at each change, a close and a show in one frame two of them
    /// ([`Lists::set_show_book_back`]).
    show_book_back: Attribute<bool>,
    /// `Conversation.ResponsesReady`'s notices beyond its value's own changes: one for each run of `ShowResponses`
    /// ([`Lists::responses_shown`]).
    responses_ready: Notices,
}

impl Lists {
    /// The list set to these members (`Set`: it tells only when they differ).
    pub fn set<M: Hash>(&mut self, list: List, members: impl IntoIterator<Item = M>) {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut len = 0usize;
        for member in members {
            identity(member).hash(&mut h);
            len += 1;
        }
        self.by_list.entry(list).or_default().set((len, h.finish()));
    }

    /// The list told to its observers whatever it holds (`NotifyObservers`).
    pub fn notify(&mut self, list: List) {
        self.by_list.entry(list).or_default().notify();
    }

    /// The notices a list has sent; a list never set has sent none.
    pub fn notices(&self, list: List) -> Notices {
        self.by_list.get(&list).map_or_default(Attribute::notices)
    }

    /// `GUI.SelectedChar` set to the screens' creature (`Set` through slot 0x54, 0x0060C830).
    pub fn set_selected_char(&mut self, creature: Option<u32>) {
        self.selected_char.set(creature);
    }

    /// The notices `GUI.SelectedChar` has sent.
    pub fn selected_char_notices(&self) -> Notices {
        self.selected_char.notices()
    }

    /// A run of `GameModeDialog::ShowResponses` (0x00690B70, [`crate::gui::ResponsesShown`]): it tells the observers of
    /// the replies whatever the list holds (its `responses.NotifyObservers()`) and those of the ready flag, which
    /// `ClearResponses` (0x00690700) sets false and the run's end true (`Set` 0x007358C0, a different value each time;
    /// the movie is told once, the last value, `ScaleformTokenObserver::OnTokenChanged` 0x00524BA0): an offer made
    /// while the flag is still set from the one before (a shown line's continue taken into the offer of a line passed
    /// over) is told as the first was, the flag's text the same. The movie draws the replies as its
    /// `Conversation.ShowResponses(true)` runs (seen in play: called by hand over an offer not told, it drew the three
    /// replies), which its observer of the flag calls (inferred, #169, from drive_movies.rs's reading of
    /// Conversation.as).
    pub fn responses_shown(&mut self) {
        self.responses_ready = self.responses_ready.next();
        self.notify(List::Responses);
    }

    /// `SetShowBookBack` (0x0060B1A0): the attribute set, its observers told when it differs (`Set` 0x007358C0). A
    /// Tab between two book screens sets it false and true again in one frame: bookback.gfx's observer of
    /// `GUI.ShowBookBack` is told, though the text ends as it was, and the book asks for its contents again.
    pub fn set_show_book_back(&mut self, show: bool) {
        self.show_book_back.set(show);
    }

    /// The notices `GUI.ShowBookBack` has sent.
    pub fn show_book_back_notices(&self) -> Notices {
        self.show_book_back.notices()
    }

    /// The notices `Conversation.ResponsesReady` has sent.
    pub fn responses_ready_notices(&self) -> Notices {
        self.responses_ready
    }
}

/// A member's identity as one number.
fn identity(member: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    member.hash(&mut h);
    h.finish()
}

/// Folds one [`Notices`] count into a running path-trail fingerprint, preserving both order and presence.
fn fold_notice(hash: u64, notice: Notices) -> u64 {
    (hash ^ (u64::from(notice.count()) + 1))
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .rotate_left(17)
}

fn quest_identity(q: &super::QuestView) -> (&str, bool, usize, bool) {
    (q.resref.as_str(), q.completed, q.description.len(), q.updated)
}

fn pin_identity(o: &crate::gui::panels::map::MapObject) -> (&str, bool) {
    (o.name.as_str(), o.visible)
}

/// The chain kind a level-up list's token names (`TalentChains` 1, `SpellChains` 2, `SkillChains` 3), the key of
/// [`Tree::chains`].
pub(crate) fn chain_kind(name: &str) -> Option<i32> {
    match name {
        "TalentChains" => Some(1),
        "SpellChains" => Some(2),
        "SkillChains" => Some(3),
        _ => None,
    }
}

impl Tree {
    /// The screens' creature (`GUI.SelectedChar`): the member selected, else the one outside the party.
    pub fn screens_creature(&self) -> Option<u32> {
        self.screens_member().map(|m| m.id)
    }

    /// Every list set to the members the views now hold, and `GUI.SelectedChar` to the screens' creature: the frame's
    /// `Set` of each, once the refresh has written the views.
    pub fn file_lists(&mut self) {
        let creature = self.screens_creature();
        let l = &mut self.lists;
        l.set_selected_char(creature);
        l.set(List::PartyMembers, self.members.iter().map(|m| m.id));
        l.set(
            List::PartySummons,
            self.summons.iter().map(|s| s.as_ref().map(|m| m.id)),
        );
        l.set(List::PoolMembers, self.pool_members.iter().map(|m| m.id));
        let bar = self.members.iter().chain(self.summons.iter().flatten());
        for m in bar.chain(&self.pool_members).chain(self.outsider.as_ref()) {
            l.set(List::Effects(m.id), m.effects.iter().map(|i| (i.ability, i.hostile)));
        }
        let j = &self.journal;
        l.set(List::ActiveQuests, j.plots.iter().map(quest_identity));
        l.set(List::CompletedQuests, j.completed.iter().map(quest_identity));
        l.set(List::CodexGroups, j.codex.iter().map(|g| g.name.as_str()));
        l.set(List::Conversations, j.conversations.iter());
        let map = &self.mapview;
        l.set(List::PlotGivers, map.givers.iter().map(pin_identity));
        // SharedMap caches the quest marker and tooltip in the list callback. SetActivePlot
        // (0x006F4080) rebuilds both even when the destination objects stay the same.
        l.set(
            List::PlotDestinations,
            map.destinations
                .iter()
                .map(|d| (pin_identity(&d.object), d.active, d.tooltip.as_str())),
        );
        l.set(List::MapNotes, map.notes.iter().map(|n| pin_identity(&n.at)));
        l.set(
            List::WorldMapLocations,
            self.worldmap.pins.iter().map(|p| (p.tag.as_str(), p.state)),
        );
        l.set(
            List::SaveFiles,
            self.saves.files.iter().map(|e| (e.slot, e.kind, e.name.as_str())),
        );
        l.set(List::Heroes, self.saves.heroes.iter().map(|h| h.name.as_str()));
        let entry = |i: &super::ItemView| (i.id, i.stack, i.group_size);
        let container = self.container.as_ref();
        l.set(List::ContainerRoot, container.map(|c| c.id));
        l.set(
            List::ContainerItems,
            container.into_iter().flat_map(|c| c.items.iter().map(entry)),
        );
        l.set(List::InventoryBackpack, self.backpack_items.iter().map(entry));
        l.set(List::InventoryPlotItems, self.plot_items.iter().map(entry));
        let traded = |i: &super::ItemView| (i.id, i.stack, i.group_size, i.store_flag);
        let store = self.store.as_ref();
        l.set(List::StoreRoot, store.map(|s| s.id));
        l.set(
            List::StoreItems,
            store.into_iter().flat_map(|s| s.items.iter().map(traded)),
        );
        l.set(List::StoreBackpack, self.backpack_items.iter().map(traded));
        l.set(List::ModuleInfoList, self.module_infos.iter());
        l.set(
            List::Responses,
            self.conversation.iter().flat_map(|c| c.responses.iter()),
        );
    }

    /// A run of `GameModeDialog::ShowResponses` (0x00690B70) told ([`crate::gui::ResponsesShown`]): the observers of
    /// the replies and of the ready flag told whatever they hold ([`Lists::responses_shown`]).
    pub fn responses_shown(&mut self) {
        self.lists.responses_shown();
    }

    /// The level-up's or creation's list of a kind made again (`AbilityChains::Find` 0x0062E9C0): held, and told to its
    /// observers whatever it holds (0x0062EA45), so each icon watching a member reads it again.
    pub fn chains_found(&mut self, kind: i32, chains: Vec<super::ChainView>) {
        self.chains.insert(kind, chains);
        self.lists.notify(List::Chains(kind));
    }

    /// Folded hash of the notices of the lists and the pointer a path passes, in the path's order: what its observer
    /// observes on the way to the value.
    pub fn trail(&self, path: &str) -> u64 {
        super::with_parts(path, |segments| {
            let l = &self.lists;
            let mut trail = 0u64;
            match segments.first() {
                Some(&"Container") => trail = fold_notice(trail, l.notices(List::ContainerRoot)),
                Some(&"Store") => trail = fold_notice(trail, l.notices(List::StoreRoot)),
                _ => {}
            }
            let creature_notice = |member: Option<&Member>, rest: &[&str]| match rest {
                ["EffectList", ..] => member.map(|m| l.notices(List::Effects(m.id))),
                ["Tactics", "TacticsList", ..] => member?.tactics.as_ref().map(PartyTactics::list_notices),
                ["Stats", chains, ..] => chain_kind(chains).map(|kind| l.notices(List::Chains(kind))),
                _ => None,
            };
            match segments {
                ["GUICommunityFeatures", "AchievementInfo", ..] => {
                    if let Some(profile) = &self.profile {
                        trail = fold_notice(trail, profile.current.notices());
                    }
                }
                ["GUI", "SelectedChar", rest @ ..] | ["SelectedChar", rest @ ..] => {
                    trail = fold_notice(trail, l.selected_char_notices());
                    if let Some(n) = creature_notice(self.screens_member(), rest) {
                        trail = fold_notice(trail, n);
                    }
                }
                ["Party", name @ ("Members" | "Summons" | "PoolMembers"), rest @ ..] => {
                    let list = match *name {
                        "Members" => List::PartyMembers,
                        "Summons" => List::PartySummons,
                        _ => List::PoolMembers,
                    };
                    trail = fold_notice(trail, l.notices(list));
                    if let [n, tail @ ..] = rest {
                        let creature = n.parse().ok().and_then(|n| self.party_list_member(name, n));
                        if let Some(n) = creature_notice(creature, tail) {
                            trail = fold_notice(trail, n);
                        }
                    }
                }
                ["CharGenCreature", rest @ ..] => {
                    if let Some(n) = creature_notice(None, rest) {
                        trail = fold_notice(trail, n);
                    }
                }
                ["Conversation", "ResponsesReady"] => trail = fold_notice(trail, l.responses_ready_notices()),
                ["GUI", "ShowBookBack"] => trail = fold_notice(trail, l.show_book_back_notices()),
                ["SaveLoad", "SaveFileWithLoadedMetaData"] => {
                    if let Some(entry) = &self.saves.highlighted {
                        trail = fold_notice(trail, entry.times);
                    }
                }
                [root, list, ..] => {
                    let list = match (*root, *list) {
                        ("Journal", "PlotList") => Some(List::ActiveQuests),
                        ("Journal", "CompletedPlots") => Some(List::CompletedQuests),
                        ("Journal", "CodexGroups") => Some(List::CodexGroups),
                        ("Journal", "Conversations") => Some(List::Conversations),
                        ("Journal", "PlotGivers") => Some(List::PlotGivers),
                        ("Journal", "PlotDestinations") => Some(List::PlotDestinations),
                        ("MapNoteList", "MapNotes") => Some(List::MapNotes),
                        ("WorldMap", "PrimaryMap") if segments.get(2) == Some(&"Locations") => {
                            Some(List::WorldMapLocations)
                        }
                        ("SaveLoad", "SaveFileList") => Some(List::SaveFiles),
                        ("SaveLoad", "HeroList") => Some(List::Heroes),
                        ("GUIInventory" | "GUIContainer", "ContainerView") => Some(List::ContainerItems),
                        ("GUIInventory", "PartyBackpackView") => Some(List::InventoryBackpack),
                        ("GUIInventory", "PartyPlotItemsView") => Some(List::InventoryPlotItems),
                        ("GUIStore", "StoreView") => Some(List::StoreItems),
                        ("GUIStore", "PartyBackpackView") => Some(List::StoreBackpack),
                        ("Paperdoll", "SeededCharacters") => Some(List::SeededCharacters),
                        ("Client", "ModuleInfoList") => Some(List::ModuleInfoList),
                        ("Conversation", "Responses") => Some(List::Responses),
                        _ => None,
                    };
                    if let Some(list) = list {
                        trail = fold_notice(trail, l.notices(list));
                    }
                }
                _ => {}
            }
            trail
        })
    }

    /// What an observer of `path` finds: the notices on its way and the value's text.
    pub fn walk(&self, path: &str) -> Walk {
        Walk {
            trail: self.trail(path),
            text: self.get(path),
        }
    }
}
