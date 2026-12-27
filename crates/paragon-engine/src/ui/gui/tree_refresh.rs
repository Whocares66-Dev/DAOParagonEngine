//! The data tree's refresh: the party, the quickbar and the screens' values made again each frame from the
//! script world.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::item_list::NewlyAcquiredShown;
use paragon_core::gui::tree::Slot;
use paragon_data::item_views::ItemCache;
use std::collections::HashMap;
use std::sync::Arc;

mod inventory;
mod party;
pub(super) mod quickbar;
mod text;

pub(super) use inventory::write_back_newly_acquired;
pub(super) use quickbar::quickbars_update;

/// Part of `CCParty::OnSelectionChanged` (0x00637220): its last call, `SetSelectedChar(GetControlledCreatureId())`
/// (0x0063743A), carried out on the screens' creature for each change the party's observer told (a load's restored
/// selection's included), in the order told ([`paragon_core::gui::tree::Tree::take_selection_changes`]) and before any
/// later `SetSelectedChar` of the screens': at the head of the interface's update, for the changes the world's frame
/// made, so the quickbar half (`quickbars_update`) follows in the same frame; before the screen pause's default
/// character, for a change a movie's message made. A movie's message takes those made before it itself (`dispatch`).
pub(super) fn selection_changed(world: &mut World) {
    if !world.contains_resource::<SharedRefreshCache>() {
        world.init_resource::<SharedRefreshCache>();
    }
    if !rules::has_rules(world) {
        return;
    }
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    tree.lock().take_selection_changes(rules::rules_mut(world));
}

/// Selection and slot bindings may have changed since the last frame. Only the pressed slot is
/// read by ActivateQuickslot, so leave the rest of the party and inventory to the normal refresh.
pub(super) fn pressed_slot(world: &mut World, n: u8) {
    if !world.contains_resource::<SharedRefreshCache>() {
        world.init_resource::<SharedRefreshCache>();
    }
    let mut cache = world.resource::<SharedRefreshCache>().0.lock().unwrap();
    let mut tree = world.resource::<SharedTree>().lock();
    let Some(selected) = tree.screens_creature() else {
        return;
    };
    let install = &world.resource::<Install>().0;
    let talks = world.resource::<Talks>();
    cache.sync_talks(talks);
    cache.sync_install(install);
    let RefreshCache {
        slots, items, quickbar, ..
    } = &mut *cache;
    quickbar::refresh(
        &mut tree,
        rules::rules(world),
        install,
        talks,
        selected,
        (slots, items, quickbar),
        Some(usize::from(n.saturating_sub(1))),
        world.get_resource::<quickbar::RadialConsumableCache>(),
    );
}

/// What [`refresh_tree`], which reads the rules, leaves for [`refreshed`] to write, in the same system (piped: the read
/// and the writes run as one, in this frame).
pub(super) struct Refreshed {
    /// The loading screen is the world map's movie (`LoadScreen::world_map`).
    world_map: bool,
    /// The loading screen's movie has closed (`LoadScreen::closed`, set only).
    loading_closed: bool,
    /// The console's loading movie wants its next text (`LoadScreen::next_text`, set only).
    loading_text_wanted: bool,
    /// The entries shown newly acquired, for the write-back ([`NewlyAcquiredShown`]); none where there are none.
    newly_acquired: Option<Vec<paragon_core::gui::tree::ItemView>>,
}

/// Shared refresh cache stored in the world so both [`refresh_tree`] (read-only `&World`) and
/// [`pressed_slot`] (invoked on quickbar keypress) reuse the same ability, item, and quickbar caches.
#[derive(Resource, Default)]
pub(super) struct SharedRefreshCache(std::sync::Mutex<RefreshCache>);

#[derive(Default)]
pub(super) struct RefreshCache {
    install: Option<std::sync::Arc<paragon_assets::Index>>,
    slots: HashMap<i32, Slot>,
    area_names: (String, String),
    items: ItemCache,
    inventory: inventory::InventoryCache,
    party: party::PartyViewCache,
    quickbar: quickbar::QuickbarCache,
    text: text::TalkStrings,
}

impl RefreshCache {
    fn invalidate_derived(&mut self) {
        self.slots.clear();
        self.area_names.0.clear();
        self.area_names.1.clear();
        self.items = ItemCache::with_theme(self.items.theme);
        self.inventory.invalidate_localized();
        self.party.clear();
        self.quickbar.invalidate();
    }

    fn sync_talks(&mut self, talks: &Talks) -> bool {
        if !self.text.update_tables(talks) {
            return false;
        }
        self.invalidate_derived();
        true
    }

    /// The items' descriptions are written for the box they are shown in, the console's or the PC's.
    fn sync_console(&mut self, console_ui: bool) {
        use paragon_core::gui::detailed_stats::TooltipTheme;
        let theme = if console_ui {
            TooltipTheme::ConsoleItem
        } else {
            TooltipTheme::Dark
        };
        if self.items.theme != theme {
            self.items.theme = theme;
            self.inventory.invalidate_localized();
            self.party.clear();
            self.quickbar.invalidate();
        }
    }

    fn sync_install(&mut self, install: &std::sync::Arc<paragon_assets::Index>) -> bool {
        if self
            .install
            .as_ref()
            .is_some_and(|prev| std::sync::Arc::ptr_eq(prev, install))
        {
            return false;
        }
        self.install = Some(install.clone());
        self.invalidate_derived();
        true
    }
}

/// The data tree made again from the rules, each frame.
pub(super) fn refresh_tree(
    mut responses_shown: MessageReader<paragon_core::gui::ResponsesShown>,
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    talks: Res<Talks>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    time: Option<Res<Time<crate::frame::Frame>>>,
    load_screen: Res<crate::ui::loadscreen::LoadScreen>,
    under_cursor: Option<Res<crate::input::controls::UnderCursor>>,
    shared_cache: Option<Res<SharedRefreshCache>>,
    mut local_cache: Local<RefreshCache>,
) -> Refreshed {
    let mut guard = shared_cache.as_deref().map(|shared| shared.0.lock().unwrap());
    let cache = guard.as_deref_mut().unwrap_or(&mut *local_cache);
    cache.sync_talks(&talks);
    cache.sync_install(&install.0);
    cache.sync_console(tree.lock().controller.console_ui_active());
    let RefreshCache {
        slots,
        area_names,
        items,
        inventory,
        party,
        quickbar,
        text,
        ..
    } = cache;
    let gui = &crate::settings::Settings::in_world(world).gui;
    let w = rules::rules(world);
    let mut tree = tree.lock();
    tree.hero = w.hero();
    tree.partyless = w.get(w.party()).is_none();
    if tree.names != w.party_state().names {
        tree.names.clone_from(&w.party_state().names);
    }
    // The area's display name: the .are's own Name field, a strref in the talk table (lib-agent-2); -1, 0 or a failed
    // lookup is "", with no fallback to the tag.
    // (A level shown alone has the hero in no area: the last one made is the area shown.)
    let controlled = paragon_core::game::party::selection::controlled(w.party_state());
    let hero_area = w.get(w.place(controlled).or_else(|| w.place(w.hero())).map_or(0, |h| h.area));
    let area = hero_area.or_else(|| {
        w.objects()
            .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Area)
            .last()
    });
    if let Some(area) = area
        && !area_names.0.eq_ignore_ascii_case(&area.tag)
    {
        let tag = area.tag.to_ascii_lowercase();
        let name = install
            .0
            .read(&format!("{tag}.are"))
            .ok()
            .and_then(|b| paragon_assets::Area::parse(&b).ok())
            .and_then(|a| {
                a.name_text
                    .filter(|s| !s.is_empty())
                    .or_else(|| a.name.filter(|id| *id > 0).and_then(|id| talks.string(id)))
            })
            .unwrap_or_default();
        *area_names = (tag, name);
    }
    if tree.area != area_names.1 {
        tree.area.clone_from(&area_names.1);
    }
    tree.game_mode = w.game_mode_controller().mode();
    tree.gui_finished = w.gui_finished();
    tree.paused = w.paused();
    let suppress_pause = world
        .get_resource::<paragon_plugin::hooks::ModHudOverrides>()
        .is_some_and(paragon_plugin::hooks::ModHudOverrides::is_pause_indicator_suppressed);
    tree.user_paused = w.user_paused() && !suppress_pause;
    tree.survival_skill = w.tracking().survival.rank;
    tree.mapview.pending_target = pending_target_view(w, under_cursor.as_deref(), &talks);
    tree.mapview.friendly_cast_target = under_cursor
        .as_deref()
        .filter(|_| w.input().aim.is_in_targeting_mode())
        .and_then(|under| under.object());
    tree.saving_enabled = paragon_core::save::ask::saving_enabled(w);
    tree.completion = w.interface().completion;
    tree.loading_up = load_screen.up;
    if tree.loading_text != load_screen.text {
        tree.loading_text.clone_from(&load_screen.text);
        // The console's movie does not watch the text: it is given the one it asked for.
        if std::mem::take(&mut tree.loading_text_wanted) {
            let shown = tree.display_loading_text();
            tree.invokes.extend(shown);
        }
    }
    tree.loading_controls = load_screen.controls;
    tree.loading_outro = load_screen.outro;
    tree.loading_light = load_screen.kind == crate::ui::loadscreen::Kind::Light;
    tree.loading_map = load_screen.kind == crate::ui::loadscreen::Kind::WorldMap;
    let world_map = tree.map_movie && tree.up(Screen::WorldMap);
    let loading_closed = tree.loading_closed;
    if !load_screen.up {
        tree.loading_closed = false;
    }
    let cut_runs_on = cutscenes
        .playing
        .as_ref()
        .is_some_and(crate::conversation::cutscene::Playing::runs_on_past_voice);
    // The dialogue's instant is the frame clock's, the one its mode's update counts its timers on (`GameModeDialog::Update`
    // 0x0068DDD0 takes the frame timer's step from `CClientExoApp::FrameUpdate` 0x005D7560), which a pause does not
    // stop and the time scale does not stretch.
    let now = time.as_deref().map_or(0.0, Time::elapsed_secs);
    tree.conversation = dialogue.shown(&talks, cut_runs_on, now).or_else(|| {
        // Keep the letterbox while the last shot waits for GameModeDialog::Leave.
        cutscenes
            .playing
            .as_ref()
            .filter(|p| p.is_line_cut())
            .map(|_| default())
    });
    // Each run of the dialogue's `ShowResponses` (0x00690B70) tells the movie's observers of the replies and of the
    // ready flag, whatever the two now hold.
    for _ in responses_shown.read() {
        tree.responses_shown();
    }
    if let Some(c) = &tree.conversation
        && c.responses.iter().any(|(_, icon)| *icon != 0)
    {
        debug!("gui: reply icons {:?}", c.responses);
    }

    inventory::refresh(&mut tree, w, &install.0, &talks, text, items, inventory, gui.fake_loot);

    // The cutscene mode's subtitle (`Cutscene.SubtitleText`, `GameModeCutscene::SetSubtitle` 0x00691FF0), while a
    // script's cut plays.
    let subtitle = cutscenes
        .playing
        .as_ref()
        .filter(|p| !p.is_line_cut())
        .and_then(|_| {
            let sub = w.conversation_state().cutscene_mode.subtitle();
            sub.shown_inline(tree.subtitles)
                .or_else(|| sub.shown(tree.subtitles).map(|id| text.get(id)))
        })
        .unwrap_or("");
    text::replace_text(&mut tree.subtitle, subtitle);
    // PARAGON_GUI_TEXT=<text, with \r and \n written out>: the fixed tooltip's text, for looking at how a movie draws
    // one.
    if let Some(text) = &gui.text {
        tree.written.insert("GUI.TooltipText".into(), text.clone());
    }

    let module_name = w.get(w.module()).map(|_| w.module_lists().module_name.as_str());
    if tree.module_name.as_deref() != module_name {
        tree.module_name = module_name.map(str::to_owned);
    }

    let selected = party::refresh(&mut tree, w, &install.0, &talks, &portraits, party, text, items);
    tree.gui_highlights = w.interface().gui_highlights;
    let usable_consumables = world.get_resource::<quickbar::RadialConsumableCache>();
    quickbar::refresh(
        &mut tree,
        w,
        &install.0,
        &talks,
        selected,
        (slots, items, quickbar),
        None,
        usable_consumables,
    );
    quickbar::refresh_radial_availability(&mut tree, w, &install.0, &talks, selected, usable_consumables);
    Refreshed {
        world_map,
        loading_closed,
        loading_text_wanted: tree.loading_text_wanted,
        newly_acquired: inventory::newly_acquired(&tree, w, gui.fake_loot),
    }
}

/// `GameModeExplore.PendingTargetID.*`: hovered/selected object for `tooltips.gfx` while in explore or combat mode.
fn pending_target_view(
    w: &paragon_core::world::World,
    under: Option<&crate::input::controls::UnderCursor>,
    talks: &Talks,
) -> Option<paragon_core::gui::panels::map::PendingTarget> {
    use paragon_core::gui::panels::map::{PendingTarget, PendingTargetKind};
    use paragon_core::world::state::object::ObjectType;

    if !w.game_mode_controller().mode().is_explore_or_combat() {
        return None;
    }
    let id = under
        .and_then(|u| u.object())
        .or_else(|| w.input().explore.selected_target)?;
    let object = w.get(id)?;
    match object.kind {
        ObjectType::Creature => Some(PendingTarget {
            id,
            kind: PendingTargetKind::Creature,
        }),
        ObjectType::Placeable => {
            if !w.standing(id).is_some_and(paragon_core::world::interact::interactive) {
                return None;
            }
            let placeable = w.placeable(id)?;
            let primary_action = placeable.labels.primary_action.text.clone().unwrap_or_default();
            let secondary_action = placeable.labels.secondary_action.text.clone().unwrap_or_default();
            if primary_action.is_empty() && secondary_action.is_empty() {
                return None;
            }
            let name = object.name.get_text(|s| talks.string(s));
            Some(PendingTarget {
                id,
                kind: PendingTargetKind::Placeable {
                    name,
                    primary_action,
                    secondary_action,
                },
            })
        }
        _ => None,
    }
}

/// [`refresh_tree`]'s writes: the loading screen told whether it is the world map's movie and that its movie closed,
/// and the entries shown newly acquired kept for the write-back.
pub(super) fn refreshed(
    In(refreshed): In<Refreshed>,
    mut load_screen: ResMut<crate::ui::loadscreen::LoadScreen>,
    mut newly_acquired: ResMut<NewlyAcquiredShown>,
) {
    if load_screen.world_map != refreshed.world_map {
        load_screen.world_map = refreshed.world_map;
    }
    if refreshed.loading_closed && !load_screen.closed {
        load_screen.closed = true;
    }
    if refreshed.loading_text_wanted {
        load_screen.next_text = true;
    }
    if let Some(marked) = refreshed.newly_acquired {
        newly_acquired.0 = marked;
    }
}

/// Synchronizes Bevy's [`crate::input::controller::ControllerState`] and console-movie availability into
/// `Tree::controller` so Scaleform tokens (`Scaleform.Platform`, `Scaleform.Gamepad_*`, `GUI.Has*`,
/// `Party.HealingPotionCount`, `GUI.RadialPage`) stay live for every frame.
pub(super) fn sync_controller_tree(
    tree: Res<SharedTree>,
    install: Option<Res<Install>>,
    controller: Option<Res<crate::input::controller::ControllerState>>,
    cache: Option<Res<super::movies::MovieCache>>,
    names: Option<Res<super::movies::MovieNames>>,
    campaign: Option<Res<crate::save::savegame::loading::ActiveCampaign>>,
    mut checked: Local<Option<(u64, String)>>,
    mut warmed_console: Local<Option<(u64, String)>>,
    mut movies_available: Local<bool>,
    mut campaign_prefix: Local<Arc<str>>,
) {
    if let Some(install) = install.as_deref() {
        let generation = install.0.overlay_generation();
        let campaign = campaign.as_deref().map_or("", |c| c.0.as_str());
        if !checked.as_ref().is_some_and(|(g, c)| *g == generation && c == campaign) {
            *checked = Some((generation, campaign.to_owned()));
            let prefixes = paragon_data::install_data::module_file_prefixes(&install.0);
            *campaign_prefix =
                paragon_core::gui::panels::saves::module_file_prefix(campaign, prefixes.as_deref()).into();
            *movies_available = install.0.has("battlemenu.gfx")
                || install.0.has("radialquickbar.gfx")
                || install.0.has("gp_mainmenu.gfx");
        }
    }
    let console_ui_active = {
        let mut t = tree.lock();
        t.controller.console_movies_available = *movies_available;
        if t.controller.campaign_prefix != *campaign_prefix {
            t.controller.campaign_prefix = campaign_prefix.clone();
        }
        if let Some(controller) = controller.as_deref() {
            t.controller.active = controller.is_gamepad();
            t.controller.glyphs = controller.glyphs;
            t.controller.analog = controller.analog;
            t.controller.radial_open = controller.radial_open;
        }
        t.controller.console_ui_active()
    };
    if console_ui_active
        && *warmed_console != *checked
        && let (Some(install), Some(cache), Some(names)) = (install.as_deref(), cache.as_deref(), names.as_deref())
    {
        warmed_console.clone_from(&checked);
        super::movies::convert_ahead_console(cache.clone(), install.0.clone(), names.0.clone(), &campaign_prefix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::loadscreen::LoadScreen;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn loading_screen_refresh_only_marks_real_changes() {
        let mut world = World::new();
        world.init_resource::<LoadScreen>();
        world.init_resource::<NewlyAcquiredShown>();
        world.clear_trackers();
        let refresh = |world: &mut World, world_map, loading_closed| {
            world
                .run_system_once_with(
                    refreshed,
                    Refreshed {
                        world_map,
                        loading_closed,
                        loading_text_wanted: false,
                        newly_acquired: None,
                    },
                )
                .unwrap();
        };

        refresh(&mut world, false, false);
        assert!(!world.resource_ref::<LoadScreen>().is_changed());

        refresh(&mut world, true, true);
        assert!(world.resource_ref::<LoadScreen>().is_changed());
        assert!(world.resource::<LoadScreen>().world_map);
        assert!(world.resource::<LoadScreen>().closed);

        world.clear_trackers();
        refresh(&mut world, true, true);
        assert!(!world.resource_ref::<LoadScreen>().is_changed());
    }

    /// The dialogue's instant is read from the frame clock (`GameModeDialog::Update` 0x0068DDD0 counts on the frame
    /// timer's step), so the refresh runs in a world that holds no world clock (`Time`) at all, and a world with only
    /// that clock's default leaves the conversation as the dialogue has it.
    #[test]
    fn refresh_reads_the_frame_clock_not_the_worlds() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(SharedTree::default())
            .insert_resource(Install(crate::test_support::empty_install()))
            .insert_resource(Talks::default())
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
            .init_resource::<crate::conversation::cutscene::Cutscenes>()
            .init_resource::<LoadScreen>()
            .init_resource::<Time<crate::frame::Frame>>()
            .add_systems(Update, refresh_tree.map(drop));
        assert!(!app.world().contains_resource::<Time>());
        app.update();
        assert!(app.world().resource::<SharedTree>().lock().conversation.is_none());
    }

    #[test]
    fn refresh_cache_clears_localized_caches_when_talks_change() {
        let mut cache = RefreshCache::default();
        let talks_empty = Talks::default();
        assert!(!cache.sync_talks(&talks_empty), "initial None -> None does not churn");

        // Populate every localized cache entry.
        cache.slots.insert(1, Slot::default());
        cache.area_names = ("lothering".into(), "Lothering".into());
        assert_eq!(cache.slots.len(), 1);

        // Swap to an active TalkTables instance.
        let talks = Talks::from_tables(paragon_formats::talk_tables::TalkTables::default());
        assert!(cache.sync_talks(&talks));
        assert!(cache.slots.is_empty());
        assert!(cache.area_names.0.is_empty());
        assert!(cache.area_names.1.is_empty());

        // Same Talks Arc does not invalidate again.
        cache.slots.insert(2, Slot::default());
        cache.area_names = ("camp".into(), "Party Camp".into());
        assert!(!cache.sync_talks(&talks));
        assert_eq!(cache.slots.len(), 1);
        assert_eq!(cache.area_names.1, "Party Camp");

        // Switching gender publishes a fresh Arc<Strings>, invalidating all localized caches.
        talks.set_gender(true);
        assert!(cache.sync_talks(&talks));
        assert!(cache.slots.is_empty());
        assert!(cache.area_names.0.is_empty());
    }

    /// Taking up the controller, or putting it down, has the items described anew for the other box, and a new install
    /// keeps the box.
    #[test]
    fn refresh_cache_describes_items_for_the_box_in_use() {
        use paragon_core::gui::detailed_stats::TooltipTheme;
        let mut cache = RefreshCache::default();
        assert_eq!(cache.items.theme, TooltipTheme::Dark);
        cache.sync_console(true);
        assert_eq!(cache.items.theme, TooltipTheme::ConsoleItem);
        cache.sync_install(&crate::test_support::fresh_empty_install());
        assert_eq!(cache.items.theme, TooltipTheme::ConsoleItem);
        cache.sync_console(false);
        assert_eq!(cache.items.theme, TooltipTheme::Dark);
    }

    #[test]
    fn refresh_cache_clears_derived_caches_when_install_changes() {
        let mut cache = RefreshCache::default();
        let install_a = crate::test_support::fresh_empty_install();
        let install_b = crate::test_support::fresh_empty_install();

        assert!(cache.sync_install(&install_a));
        cache.slots.insert(1, Slot::default());
        cache.area_names = ("lothering".into(), "Lothering".into());

        // Same Arc<Index> keeps cached entries.
        assert!(!cache.sync_install(&install_a));
        assert_eq!(cache.slots.len(), 1);
        assert_eq!(cache.area_names.1, "Lothering");

        // Swapping to a new Index invalidates all derived caches (slots, area_names, items, inventory, party).
        assert!(cache.sync_install(&install_b));
        assert!(cache.slots.is_empty());
        assert!(cache.area_names.0.is_empty());
        assert!(cache.area_names.1.is_empty());
    }

    #[test]
    fn pressed_slot_reuses_shared_refresh_cache() {
        use paragon_core::gui::quickbar::QuickSlot;

        let mut world = World::new();
        let mut w = paragon_core::world::World::default();
        let hero = w.hero();
        w.interface_mut()
            .quickbars
            .entry(hero)
            .or_default()
            .slots
            .insert((0, 0), QuickSlot::ability(42));
        rules::rules_into(&mut world, w);

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.members.push(default());
            t.members[0].id = hero;
        }
        world.insert_resource(tree.clone());
        world.insert_resource(Install(crate::test_support::empty_install()));
        world.insert_resource(Talks::default());
        world.init_resource::<SharedRefreshCache>();

        // Pre-populate the shared slot cache as `refresh_tree` does; `pressed_slot` must reuse it.
        {
            let mut cache = world.resource::<SharedRefreshCache>().0.lock().unwrap();
            cache.sync_install(&world.resource::<Install>().0);
            cache.slots.insert(
                42,
                Slot {
                    ability: 42,
                    name: "Cached Ability".into(),
                    icon: "cached_icon".into(),
                    ..Slot::default()
                },
            );
        }

        pressed_slot(&mut world, 1);
        let t = tree.lock();
        assert_eq!(t.slots[0].ability, 42);
        assert_eq!(t.slots[0].name, "Cached Ability");
        assert_eq!(t.slots[0].icon, "cached_icon");
    }
}
