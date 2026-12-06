//! The data tree's refresh: the party, the quickbar and the screens' values made again each frame from the
//! script world.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::item_list::NewlyAcquiredShown;
use paragon_core::gui::system::handle_message_show_container_gui_message;
use paragon_core::gui::tree::{Member, Slot, effect_icons};
use paragon_data::item_views::{ItemCache, gone_item_view, item_view};
use paragon_data::tables::Tables;
use paragon_formats::template::Template;

/// A creature's name: the scripts' (SetName), else its template's (.utc LocName, a string reference), as GetName gives it
/// (a follower hired by script, Ostagar's recruits, has no name of its own), else its tag; the templates' kept by resref.
fn creature_name(
    o: &paragon_core::world::state::object::Object,
    install: &daolib_sys::Index,
    talks: &Talks,
    names: &mut std::collections::HashMap<String, Option<String>>,
) -> String {
    o.name
        .text
        .as_ref()
        .cloned()
        .or_else(|| {
            names
                .entry(o.resref.to_ascii_lowercase())
                .or_insert_with(|| {
                    let bytes = install.read(&format!("{}.utc", o.resref)).ok()?;
                    talks.text_of(Template::parse(&bytes).ok()?.creature().loc_name())
                })
                .clone()
        })
        .unwrap_or_else(|| o.tag.clone())
}

/// The party as the script world holds it, as the interface's tree.
/// The party's per-frame quickbar step (`CCParty::UpdateMemberGuiStats` 0x0062FD60, from the explore, combat, GUI and
/// creation modes' updates): `paragon_core::gui::quickbar::update_quickbars`, one slot of each member's bar asked `CanUseAbility` and the
/// reasons published once a bar's cycle ends (0x0071D4A0), before the tree reads them. The interface's selected character,
/// which the step also refreshes, is the screens' creature (the tree's), handed to the world first: each `SetSelectedChar`
/// (0x0060C830) the tree took since the last frame, in order (`paragon_core::gui::quickbar::set_selected_char`), then the one it holds.
/// Exclusive: the step is a rule over the whole world.
pub(super) fn quickbars_update(world: &mut World) {
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    if !super::scripts_ready(world) {
        return;
    }
    let (selected, asks) = {
        let mut t = tree.0.lock().unwrap();
        (t.selected_char, std::mem::take(&mut t.selected_asks))
    };
    if !asks.is_empty() {
        rules::with_game(world, |f| {
            for creature in asks {
                paragon_core::gui::quickbar::set_selected_char(f, creature);
            }
        });
    }
    let w = rules::rules_mut(world);
    w.interface_mut().selected_char =
        Some(selected.unwrap_or_else(|| paragon_core::game::party::selection::controlled(w.party_state())));
    use paragon_core::gui::GameMode;
    if !matches!(
        w.game_mode_controller().mode(),
        GameMode::Explore | GameMode::Combat | GameMode::Gui | GameMode::CharGen
    ) {
        return;
    }
    rules::with_game(world, paragon_core::gui::quickbar::update_quickbars);
}

/// The party's selection changed (`CCParty::OnSelectionChanged` 0x00637220, which ends by resetting the screens' selected
/// character, 0x00637430): sent by [`announce_selection_change`] from core's flag, read by [`refresh_tree`].
#[derive(Message)]
pub(super) struct SelectionChanged;

/// Sends [`SelectionChanged`] once for the selection edits core has made since the last frame.
pub(super) fn announce_selection_change(
    mut party: ResMut<paragon_core::game::party::PartyData>,
    mut changed: MessageWriter<SelectionChanged>,
) {
    if party.selection.take_changed() {
        changed.write(SelectionChanged);
    }
}

/// What [`refresh_tree`], which reads the rules, leaves for [`refreshed`] to write, in the same system (piped: the read and
/// the writes run as one, in this frame).
pub(super) struct Refreshed {
    /// The loading screen is the world map's movie (`LoadScreen::world_map`).
    world_map: bool,
    /// The loading screen's movie has closed (`LoadScreen::closed`, set only).
    loading_closed: bool,
    /// The entries shown newly acquired, for the write-back ([`NewlyAcquiredShown`]); none where there are none.
    newly_acquired: Option<Vec<paragon_core::gui::tree::ItemView>>,
}

/// The data tree made again from the rules, each frame.
pub(super) fn refresh_tree(
    mut selection_changes: MessageReader<SelectionChanged>,
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    talks: Res<Talks>,
    mut cache: Local<std::collections::HashMap<i32, Slot>>,
    mut area_names: Local<(String, String)>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    // One parameter for the conversation's two (a system takes at most 16).
    (dialogue, held): (
        Res<crate::conversation::dialogue::open_conversation::Dialogue>,
        Res<crate::conversation::dialogue::open_conversation::RepliesHeld>,
    ),
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    mut item_names: Local<ItemCache>,
    mut last_container: Local<Option<u32>>,
    time: Res<Time>,
    load_screen: Res<crate::ui::loadscreen::LoadScreen>,
    mut names: Local<(
        std::collections::HashMap<String, Option<String>>,
        std::collections::HashMap<i32, String>,
        std::collections::HashMap<String, i32>,
        std::collections::HashMap<i32, String>,
    )>,
) -> Refreshed {
    let (creature_names, class_names, tints, race_names) = &mut *names;
    let w = rules::rules(world);
    let mut tree = tree.0.lock().unwrap();
    tree.hero = w.hero();
    tree.partyless = w.get(w.party()).is_none();
    if tree.names != w.party_state().names {
        tree.names.clone_from(&w.party_state().names);
    }
    // The area's display name: the .are's own Name field, a strref in the talk table (lib-agent-2); -1, 0 or a failed
    // lookup is "", with no fallback to the tag.
    // (A level shown alone has the hero in no area: the last one made is the area shown.)
    let hero_area = w.get(w.place(w.hero()).map_or(0, |h| h.area));
    let area = hero_area.or_else(|| {
        w.ids().into_iter().rev().find_map(|id| {
            w.get(id)
                .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Area)
        })
    });
    if let Some(area) = area
        && area_names.0 != area.tag.to_ascii_lowercase()
    {
        let name = install
            .0
            .read(&format!("{}.are", area.tag.to_ascii_lowercase()))
            .ok()
            .and_then(|b| daolib_sys::Area::parse(&b).ok())
            .and_then(|a| a.name)
            .filter(|id| *id > 0)
            .and_then(|id| talks.string(id))
            .unwrap_or_default();
        *area_names = (area.tag.to_ascii_lowercase(), name);
    }
    tree.area = area_names.1.clone();
    tree.game_mode = w.game_mode_controller().mode();
    tree.saving_enabled = paragon_core::save::ask::saving_enabled(w);
    tree.completion = w.interface().completion;
    tree.loading_up = load_screen.up;
    tree.loading_text.clone_from(&load_screen.text);
    tree.loading_outro = load_screen.outro;
    tree.loading_light = load_screen.kind == crate::ui::loadscreen::Kind::Light;
    tree.loading_map = load_screen.kind == crate::ui::loadscreen::Kind::WorldMap;
    let world_map = tree.map_movie && tree.up(Screen::WorldMap);
    let loading_closed = tree.loading_closed;
    if !load_screen.up {
        tree.loading_closed = false;
    }
    let cut_runs_on = cutscenes.playing.as_ref().is_some_and(|p| p.runs_on_past_voice());
    tree.conversation = dialogue.shown(&talks, held.0, cut_runs_on, time.elapsed_secs());
    if let Some(c) = &tree.conversation
        && c.responses.iter().any(|(_, icon)| *icon != 0)
    {
        debug!("gui: reply icons {:?}", c.responses);
    }
    // The loot panel's container and its canAdd: what OpenInventory opened, while it is still there.
    // (The movie's own write of GUIInventory.ShowContainer 0 at its last close gives way when OpenInventory's message is
    // handled, core's `Tree::handle_screen_ask`.)
    let shown = handle_message_show_container_gui_message(w);
    let shown_before = tree.container.take();
    tree.container = shown.map(|(c, can_add)| {
        let o = w.get(c);
        let held: Vec<_> = w
            .backpack(c)
            .iter()
            .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
            .collect();
        // ContainerHasPlotItems is the inventory's show's (0x00731280), kept while the same container stays up.
        let has_plot_items = paragon_core::gui::panels::item_list::gui_inventory_on_show(
            shown_before.as_ref(),
            c,
            &held,
            w.party_recipes(),
            false,
        );
        // GUIInventory's ContainerView is a FilteredGroupedItemView too (+0x21C): no tab's filter, the container's own
        // location's sort 0 (0x007FB570).
        let items = paragon_core::gui::panels::item_list::refresh(
            held,
            paragon_core::gui::panels::item_list::ItemFilter::All,
            w.party_recipes(),
            0,
            false,
        );
        paragon_core::gui::tree::ContainerView {
            id: c,
            tag: o.map_or_else(String::new, |o| o.tag.clone()),
            // Its name: the scripts' text (SetName), else the talk table's text of its strref (SetLocName's, and the one
            // a body bag takes from its creature, `for_script_set_loc_name` 0x0074CFC0), else its template's (.utp
            // LocName, as the game shows it).
            name: o
                .and_then(|o| {
                    let named = o.name.text.clone().or_else(|| {
                        let strref = o.name.strref.filter(|&id| id >= 0)?;
                        talks.string(strref as u32)
                    });
                    named.or_else(|| {
                        Some(item_names.placed_name(
                            &o.resref,
                            "utp",
                            |b| talks.text_of(Template::parse(b).ok()?.placeable().loc_name()),
                            &install.0,
                        ))
                    })
                })
                .unwrap_or_default(),
            items,
            can_add,
            has_plot_items,
        }
    });
    // PARAGON_GUI_FAKE_LOOT: a chest of two items and a backpack of two, for looking at the loot panel without a world.
    if fake_loot() && tree.container.is_none() {
        let item = |id: u32, name: &str, icon: &str| paragon_core::gui::tree::ItemView {
            id,
            tag: name.to_owned(),
            name: name.to_owned(),
            icon: icon.to_owned(),
            base_item: 29,
            stack: 1,
            ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
            ..Default::default()
        };
        tree.container = Some(paragon_core::gui::tree::ContainerView {
            id: 1,
            tag: "chest".into(),
            name: "Chest".into(),
            items: vec![item(10, "Shaper's Amulet", "ico_amulet"), item(11, "Belt", "ico_belt")],
            can_add: true,
            has_plot_items: false,
        });
    }
    // The backpack's entries against its limit (Party.BackpackSize and BackpackMaxSize, 0x0063AEA8, 0x0063AF2B): the
    // plot items and copper are in locations of their own, and SetMaxInventorySize moves the limit.
    tree.backpack = (
        w.backpack_entries(w.party()),
        usize::try_from(w.max_slots(w.party())).unwrap_or(0),
    );
    let views = |ids: Vec<u32>, names: &mut ItemCache| -> Vec<paragon_core::gui::tree::ItemView> {
        ids.into_iter()
            .filter_map(|i| item_view(w, &install.0, &talks, names, i))
            .collect()
    };
    let inventory_up = tree.container.is_some() || tree.full_screens.base() == Screen::Inventory;
    tree.backpack_items = if fake_loot() {
        (0..9)
            .map(|i| paragon_core::gui::tree::ItemView {
                id: 100 + i,
                name: format!("Item {i}"),
                icon: "ico_amulet".into(),
                base_item: 29,
                stack: 1,
                ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
                ..Default::default()
            })
            .collect()
    } else if inventory_up || tree.full_screens.base() == Screen::Store {
        // The inventory's and the store's backpack views are over the backpack's location alone (0x00731330, 0x007296B0).
        paragon_core::gui::panels::item_list::refresh(
            views(w.party_backpack(), &mut *item_names),
            paragon_core::gui::panels::item_list::ItemFilter::from_key(tree.category),
            w.party_recipes(),
            tree.sort,
            false,
        )
    } else {
        Vec::new()
    };
    // The inventory's plot items' view (0x007313A2): the plot items' location, which no tab filters and nothing sorts but
    // by its constructor's mode.
    tree.plot_items = if inventory_up && !fake_loot() {
        paragon_core::gui::panels::item_list::refresh(
            views(w.party_plot_items(), &mut *item_names),
            paragon_core::gui::panels::item_list::ItemFilter::All,
            w.party_recipes(),
            paragon_core::gui::panels::item_order::SORT_BY_TYPE,
            false,
        )
    } else {
        Vec::new()
    };
    // The store screen's store: what OpenStore opened, its stock under the same tabs.
    let (store_up, category) = (tree.up(Screen::Store), tree.category);
    tree.store = w
        .interface()
        .store
        .filter(|s| w.get(*s).is_some() && store_up)
        .map(|s| {
            let (markup, markdown) = paragon_core::game::store::marks(w, s);
            let o = w.get(s);
            let name = o
                .and_then(|o| {
                    o.name.text.clone().or_else(|| {
                        Some(item_names.placed_name(
                            &o.resref,
                            "utm",
                            |b| talks.text_of(Template::parse(b).ok()?.store().loc_name()),
                            &install.0,
                        ))
                    })
                })
                .unwrap_or_default();
            paragon_core::gui::tree::StoreView {
                id: s,
                name,
                markup,
                markdown,
                // A store's own location keeps the sort mode 0 (no message sets it), so its list is always by type.
                items: paragon_core::gui::panels::item_list::refresh(
                    w.backpack(s)
                        .iter()
                        .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
                        .collect(),
                    paragon_core::gui::panels::item_list::ItemFilter::from_key(category),
                    w.party_recipes(),
                    0,
                    false,
                ),
            }
        });
    // GUIItemUpgrade::OnShow (0x00730280) fills the two lists, the members' stored (inactive weapon set) item ids, and Close
    // (0x00730440) empties them; here they are made while the screen is up and dropped with it.
    // The item upgrade's lists (upgrade.rs): the backpack in its own order, and the items of the weapon sets of each creature of the
    // party pool, in the pool's order (`OnShow` walks CCParty +0x244), each with its owner.
    tree.upgrade = tree.up(Screen::ItemUpgrade).then(|| {
        let backpack = w
            .backpack(w.party())
            .iter()
            .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
            .collect();
        let inactive = paragon_core::gui::panels::upgrade::gui_item_upgrade_on_show(w)
            .into_iter()
            .filter_map(|(item, owner)| Some((item_view(w, &install.0, &talks, &mut item_names, item)?, owner)))
            .collect();
        paragon_core::gui::panels::upgrade::UpgradeView { backpack, inactive }
    });
    tree.money = w.holdings(w.party()).map(|p| p.purse.money).unwrap_or(0);
    if fake_loot() {
        tree.money = 50_425;
    }
    if let Some(c) = &tree.container
        && *last_container != Some(c.id)
    {
        info!(
            "gui: loot panel: {} {:?}, {} items, {} in the backpack",
            c.tag,
            c.name,
            c.items.len(),
            tree.backpack_items.len()
        );
    }
    *last_container = tree.container.as_ref().map(|c| c.id);
    // The cutscene mode's subtitle (`Cutscene.SubtitleText`, `GameModeCutscene::SetSubtitle` 0x00691FF0), while a script's
    // cut plays.
    tree.subtitle = cutscenes
        .playing
        .as_ref()
        .filter(|p| !p.is_line_cut())
        .and_then(|_| w.conversation_state().cutscene_mode.subtitle().shown(tree.subtitles))
        .and_then(|id| talks.string(id))
        .unwrap_or_default();
    // PARAGON_GUI_TEXT=<text, with \r and \n written out>: the fixed tooltip's text, for looking at how a movie draws one.
    if let Ok(text) = std::env::var("PARAGON_GUI_TEXT") {
        tree.written
            .insert("GUI.TooltipText".into(), text.replace("\\r", "\r").replace("\\n", "\n"));
    }
    let screen_up = tree.any_screen() || tree.container.is_some();
    // What the party bar says a command is (`Party.Members.<n>.CurrentAction` and `CurrentActionIcon`, the portraits'
    // party action beside each portrait in combat, Portrait.as `UpdateCurrentCommand`), as the engine makes them:
    // `CCCreature::RefreshCommandDisplayStrings` (0x006AE550, called at 0x0062FF67 by `CCParty::UpdateMemberGuiStats`)
    // gives the current command's `Command::GetDisplayName` (0x00744A80) and `GetIconName` (0x00743B20), the first
    // waiting one's (the front of the queue list at +0x2CC) for `PendingAction`, and blank (the empty string) for none.
    // Both answer blank unless commands.gda's row (table 0x5E) of the command's type has DisplayInGUI (0x749A882A,
    // 0x00744AD0, 0x00743B5A). An ability's use (type 0x19, with its data) gives its abi_base row's name (NameStrRef,
    // 0x3273F70D, else "?(" and its Label, ")") and, with an item (the command's object 1, `GetItemById`), the item's
    // icon (`CCItem::GetIconName` 0x00743990, the +0x570 attribute) in place of the ability's Icon (0xBCDDB871); another
    // command its row's StrRef (0x406341BE, else "?(" Label ")") and Icon.
    let shown = |c: &paragon_core::game::commands::CommandData, items: &mut ItemCache| -> (String, String) {
        let cell = |table: i32, row: i32, column: &str| install.0.worksheet_cell(table, row, column).ok();
        let number = |table, row, column: &str| cell(table, row, column).and_then(|c| c.number());
        let text = |table, row, column: &str| cell(table, row, column).and_then(|c| c.text().map(str::to_owned));
        let mut icon = |item| item_view(w, &install.0, &talks, items, item).map(|item| item.icon);
        paragon_core::gui::views::command_strings(c, &number, &text, &|string| talks.string(string), &mut icon) // 0x006AE58A, 0x006AE5C0, 0x00743BC8
    };
    // The bar `CCParty::RebuildBar` builds (0x00635B60), called at 0x0063623B by `SetPartyLeader` and at 0x006373B5 by `OnSelectionChanged`.
    let bar = paragon_core::game::party::party_bar::party_bar(w); // 0x0063623B, 0x006373B5
    let ids = bar.members.clone();
    let data = crate::scripting::install_data::InstallData::new(&install.0, Some(&talks));
    let mut view = |id: u32| -> Option<Member> {
        let o = w.get(id)?;
        // A member is a creature: its own fields.
        let c = w.creature(id)?;
        let mut attributes = std::collections::HashMap::new();
        let mut bases = std::collections::HashMap::new();
        // Every property the creature has, and the two bars (7 health, 8 mana or stamina).
        let mut properties: Vec<i32> = w.properties(id)?.written_ids();
        properties.extend([7, 8]);
        properties.extend(paragon_core::world::properties::property_ids(w));
        properties.sort_unstable();
        properties.dedup();
        // Each property's mirror as the engine's producer fills it (CCreatureStats 0x0071E300, DAOLib dev/GUI.md "A
        // creature's Attributes.<id>.<field> tokens").
        for p in properties {
            let a = paragon_core::world::properties::refresh_creature_attribute(w, id, p);
            attributes.insert(p, (a.current, a.total));
            bases.insert(p, (a.base, a.modifier));
        }
        let equipment = if screen_up {
            w.holdings(id)?
                .equipped
                .iter()
                .filter_map(|(slot, item)| Some((*slot, item_view(w, &install.0, &talks, &mut item_names, *item)?)))
                .collect()
        } else {
            Default::default()
        };
        // CCCreature 0x006ACBC0, which GuiExternal::CanLevelUpFromCharacterSheet 0x00713FE0 answers: attribute, skill or
        // talent points, or a specialisation point with a specialisation open (#302). The achievements it asks are the
        // script world's, seeded from the player's profile at the world's start (scripting.rs `seed_achievements`).
        let can_level_up = paragon_core::world::properties::can_level_up(w, &data, id);
        let layout = paragon_core::game::items::can_use::equipment_layout(&data, &o.tag); // 0x006A3EB0, called at 0x006AC064
        let orders = w.orders(id)?;
        let commands = paragon_core::gui::views::refresh_command_display_strings(
            orders.current.as_ref(),
            &orders.commands,
            &mut |c| shown(c, &mut item_names),
        ); // CALL 0x0062FF67
        Some(Member {
            bases,
            quickbar_locked_out: paragon_core::game::items::can_use::quickbar_locked_out(w, id),
            // The command under way, and the first that waits (`PendingAction`: the game's showed an ability ordered
            // while the creature was knocked down; the queue's first, `std::list::front` of +0x2CC, 0x006AE550).
            action: commands.action,
            pending: commands.pending,
            race: c.identity.race,
            race_name: race_names
                .entry(c.identity.race)
                .or_insert_with_key(|race| {
                    let name = install
                        .0
                        .worksheet_cell(paragon_core::gui::views::RACES_TABLE, *race, "Name")
                        .ok()
                        .and_then(|c| c.number());
                    paragon_core::gui::views::race_name(name, |strref| talks.string(strref)) // CALL 0x006A7D74 (CCCreature::SetRacialType)
                })
                .clone(),
            gender: paragon_core::world::creature::appearance::gender(Some(c)),
            // `[[+0xC60]] == 1` (CCCombatData's state) as the floaty layer reads `IsInCombat` (floaty.rs): `combat_state` 1.
            // The token `InCombat` is the attribute at +0x624 (`CCCreature::InitMembers` 0x006B4DB4, named at 0x006B5297), which `SetCombatState`
            // (0x006AE0A0) sets to `state == 1` (0x006AE0D7 to 0x006AE0E9) with the state's own write.
            in_combat: c.combat.is_in_combat(),
            ability_upkeep_cost: c.ability_upkeep_cost,
            equipment_locked: !c.gear.can_change_equipment,
            equipment_layout: layout.layout,
            can_switch_weapon_sets: layout.can_switch_weapon_sets,
            // The party data's attribute `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0) reads, which `CCParty::Add` writes.
            auto_level: w.interface().auto_level_up_of(id) != 0,
            can_level_up,
            portrait_level_up: w.interface().can_level_up.contains(&id),
            equipment,
            weapon_set: c.gear.active_weapon_set,
            abilities: w.abilities(id)?.clone(),
            tactics: paragon_core::ai::tactics::party_tactics::PartyTactics::of(w, id).cloned(),
            effects: effect_icons(w.effects(id)?.valid(), |kind| {
                paragon_core::game::effects::queries::considers_hostile(Some(&data), kind)
            }),
            quickbar_locked: w.interface().quickbars.get(&id).is_some_and(|b| b.locked),
            id,
            name: creature_name(o, &install.0, &talks, creature_names),
            tag: o.tag.clone(),
            portrait: portraits.0.get(&id).cloned(),
            portrait_tint: paragon_core::gui::portrait::member_tint(c.portrait_background, || {
                *tints
                    .entry(o.tag.clone())
                    .or_insert_with_key(|tag| crate::ui::portrait::tint_of(&install.0, tag))
            }),
            attributes,
            // `Stats.ClassHasMana`: the stats' attribute +0x6C, which CCCreatureStats::SetClassHasMana (0x0071A070)
            // sets to cla_ (table 3) BUsesMana != 0 at the class's row whenever the class is set: the script crate's
            // rule (CanUseAbility's mana or stamina), the class being property 27's base.
            class_has_mana: paragon_core::game::abilities::gate::uses_mana(
                &data,
                w.property(id, 27, paragon_core::world::properties::PropertyValue::Base) as i32,
            ),
            // `Stats.ClassName`: the class's name, cla_ (table 3) NameStrRef of the class (property 27, its total) in the
            // talk table, set by CCCreatureStats's producer (0x0071E300) when the class changes (0x00719FC0).
            class_name: class_names
                .entry(w.property(id, 27, paragon_core::world::properties::PropertyValue::Total) as i32)
                .or_insert_with_key(|class| {
                    install
                        .0
                        .worksheet_cell(3, *class, "NameStrRef")
                        .ok()
                        .and_then(|c| c.number())
                        .and_then(|n| talks.string(n as u32))
                        .unwrap_or_default()
                })
                .clone(),
        })
    };
    tree.members = ids.iter().filter_map(|&id| view(id)).collect();
    tree.selectable_members = bar.selectable;
    tree.selected_count = bar.selected;
    // The creature the creation screen works on, which StartCharGen publishes as `CharGenCreature` (0x0066B0E0, its +0x18
    // under that token; DAOLib dev/CHARGEN.md, "The creature"): the hero, whom each of the screen's events changes at once.
    // Its tokens are a creature's own, read live, so the pages read the points the scripts left (`Attributes.34`, `35`,
    // `36`) and the attributes as each assignment changes them (AttributeAdjuster observes `Attributes.<n>.Total`).
    tree.chargen_creature = if tree.front_end == 1 { view(w.hero()) } else { None };
    let module_name = paragon_core::gui::system::gui_external_get_current_module_name(w);
    if tree.module_name != module_name {
        tree.module_name = module_name;
    }
    let controlled = paragon_core::game::party::selection::controlled(w.party_state());
    tree.in_camp = paragon_core::game::party::membership::in_camp(w);
    // A selection's change makes the screens' creature the controlled one (`CCParty::OnSelectionChanged` 0x00637220).
    let selection_now = paragon_core::game::party::selection::selection(w);
    let selection_changed = selection_changes.read().count() > 0;
    if tree.last_controlled != controlled || selection_changed {
        tree.on_selection_changed(controlled);
    }
    // Nobody controlled: no member is the selected one.
    let selected_id = tree.selected_char.unwrap_or(controlled);
    tree.selected = ids.iter().position(|&i| i == selected_id).unwrap_or(usize::MAX);
    tree.outsider = if tree.selected == usize::MAX {
        view(selected_id)
    } else {
        None
    };
    // The GUI elements a tutorial's script marked (`HighlightGuiElement`), the movies' `GUI.GuiHighlights`.
    tree.gui_highlights = w.interface().gui_highlights;
    // The party's pool (+0x244), the tactics screen's per-follower targets and conditions, with their names.
    tree.pool = paragon_core::game::party::membership::pool(w)
        .into_iter()
        .filter_map(|id| Some((id, creature_name(w.get(id)?, &install.0, &talks, creature_names))))
        .collect();
    // `GuiFSCommand::GetObjectNameByID` (0x007160B0) answers any object's name (`GetObjectById`, its +0xD4 attribute): the movie asks
    // for the objects a row's TargetID and ConditionID name, which a follower that left the pool may still be.
    tree.object_names = tree.pool.clone();
    for member in paragon_core::game::party::membership::pool(w) {
        let rows = paragon_core::ai::tactics::party_tactics::PartyTactics::of(w, member).map_or(&[][..], |t| t.rows());
        for e in rows {
            for id in [e.target_follower(), e.condition_follower()]
                .into_iter()
                .filter_map(|f| f.follower())
            {
                if !tree.object_names.iter().any(|(n, _)| *n == id)
                    && let Some(o) = w.get(id)
                {
                    tree.object_names
                        .push((id, creature_name(o, &install.0, &talks, creature_names)));
                }
            }
        }
    }
    // The party's inventory, for the item list and `IsCommandValid`'s.
    tree.selection = selection_now;
    tree.hold = w.party_state().hold;
    tree.quickbar_locked = w.party_state().quickbar_locked;
    tree.quickbar_expand = w.party_state().quickbar_expand;
    tree.map_zoom = w.interface().map_zoom;
    tree.legend_visible = w.interface().legend_visible;
    tree.sort = w.party_state().backpack_sort;
    // The selected creature's quickbar (`SetSelectedChar` 0x0060C830 rebuilds it, 0x0071D4A0; the controlled one but for the
    // screens' arrows): its current bar's slots, as the party data's QuickSlots list is rebuilt from the
    // bar (0x0062E680: entry n of the list is the current bar's slot n, none for an empty one; read for #196), each slot's
    // ability row read once. An item slot shows its item (0x0062D760: SourceItem, its tag, name and template, and the item's
    // own icon in place of the ability's).
    let mut slots = vec![Slot::default(); paragon_core::gui::quickbar::QUICKSLOTS as usize];
    if let Some(bar) = w.interface().quickbars.get(&selected_id) {
        for (&(b, n), record) in &bar.slots {
            let (ability, item) = (record.ability, record.item);
            if b != bar.current || !(0..paragon_core::gui::quickbar::QUICKSLOTS).contains(&n) || ability == 0 {
                continue;
            }
            let mut slot = cache
                .entry(ability)
                .or_insert_with(|| ability_slot(&install.0, &talks, ability))
                .clone();
            // A gone item's slot keeps its copies (0x0062D760 rewrites them only while the item exists): the template's
            // icon and name, and a stack of 0, which the movie shows as a red "x0" (DAOLib dev/GUI.md:1714).
            let view = item_view(w, &install.0, &talks, &mut item_names, item).or_else(|| {
                let copy = record.is_item().then_some(record)?;
                Some(gone_item_view(&install.0, &talks, &mut item_names, item, copy))
            });
            if let Some(view) = view {
                slot.icon = view.icon.clone();
                slot.ref_template = w
                    .get(item)
                    .map(|o| o.resref.clone())
                    .or_else(|| record.is_item().then(|| record.template.clone()))
                    .unwrap_or_default();
                slot.source = Some(view);
            }
            slots[n as usize] = slot;
        }
    }
    // How much of its cooldown an ability instance has left: its own timer's fraction left as the timer holds it (the
    // entry's +0x34, which the instance's `CooldownPercentage` is bound to, AbilityInstance.cpp:99). The timer is the one of
    // the instance's ability and item tag (`AddAbility` binds `FindOrCreate(ability, tag)`; `CooldownManager::Find`
    // 0x0071C250 matches the ability exactly and the tag without case), so two instances of one ability from items of
    // different tags each show their own; an instance with no timer shows 0.
    let cooling = |ability: i32, tag: &str| -> f32 {
        w.abilities(selected_id).map_or(0.0, |o| {
            o.cooldowns()
                .entries()
                .iter()
                .find(|c| c.ability() == ability && c.tag().eq_ignore_ascii_case(tag))
                .map_or(0.0, |c| c.fraction())
        })
    };
    // The instance's PendingActivation (+0x168) as the party's GUI pass last set it
    // (`paragon_core::gui::quickbar::refresh_queued_abilities`, 0x0071E1D0).
    let pending = |ability: i32, tag: &str| -> bool {
        w.interface()
            .quickbars
            .get(&selected_id)
            .is_some_and(|bar| bar.pending(ability, tag))
    };
    tree.slots = slots
        .into_iter()
        .enumerate()
        .map(|(n, mut slot)| {
            // The slot's record's tag: with its ability, the key of the instance the slot shows (`FindInstance`).
            let tag = w
                .interface()
                .quickbars
                .get(&selected_id)
                .and_then(|bar| bar.slots.get(&(bar.current, n as i32)))
                .map(|record| record.tag.clone())
                .unwrap_or_default();
            slot.cooling = cooling(slot.ability, &tag);
            slot.pending = slot.ability != 0 && pending(slot.ability, &tag);
            // The slot's ability instance's IsError and Error, as the quickbar's step last published them
            // (`PublishQuickslotReasons` 0x0071D2B0 through `SetInstanceError` 0x0062AFD0: IsError is Error other than -1).
            let error = w
                .interface()
                .quickbars
                .get(&selected_id)
                .and_then(|bar| {
                    let record = bar.slots.get(&(bar.current, n as i32))?;
                    Some(bar.error(record.ability, &record.tag))
                })
                .unwrap_or(-1);
            slot.unusable = slot.ability != 0 && error != -1;
            slot.error = error;
            // The instance's Status, which Engine_SetModalAbilityGUI sets (the slot's ActiveHighlight).
            slot.status = w
                .creature(selected_id)
                .filter(|_| slot.ability != 0)
                .map_or(0, |c| c.ability_status(slot.ability));
            slot
        })
        .collect();
    // GUIInventory's backpack view's entries' `AbilityInstance` (`Refresh` 0x007FB9CB): the selected character's instance
    // (`GetAbilityGuiInfo` 0x00719A70) for each entry's ability and tag, read as the quickbar's slots read theirs.
    let instances = tree
        .backpack_items
        .iter()
        .map(|e| {
            let (ability, tag) = (e.instance_key.0, e.instance_key.1.as_str());
            let source = paragon_core::game::combat::ability::get_ability_gui_info(
                w,
                &data as &dyn paragon_core::world::game::Data,
                selected_id,
                ability,
                tag,
            )?;
            let mut slot = cache
                .entry(ability)
                .or_insert_with(|| ability_slot(&install.0, &talks, ability))
                .clone();
            if let Some(view) = item_view(w, &install.0, &talks, &mut item_names, source) {
                slot.icon = view.icon.clone();
                slot.ref_template = w.get(source).map(|o| o.resref.clone()).unwrap_or_default();
                slot.source = Some(view);
            }
            slot.cooling = cooling(ability, tag);
            slot.pending = pending(ability, tag);
            let error = w
                .interface()
                .quickbars
                .get(&selected_id)
                .map_or(-1, |bar| bar.error(ability, tag));
            slot.unusable = error != -1;
            slot.error = error;
            slot.status = w.creature(selected_id).map_or(0, |o| o.ability_status(ability));
            Some(slot)
        })
        .collect();
    tree.backpack_instances = instances;
    // `Refresh`'s write back (0x007FB8CF): an entry newly acquired through an item folded into it makes its own item so.
    let marked: Vec<paragon_core::gui::tree::ItemView> = tree
        .backpack_items
        .iter()
        .chain(&tree.plot_items)
        .chain(tree.container.iter().flat_map(|c| &c.items))
        .chain(tree.store.iter().flat_map(|s| &s.items))
        .filter(|e| e.newly_acquired && w.item(e.id).is_some_and(|i| !i.newly_acquired))
        .cloned()
        .collect();
    Refreshed {
        world_map,
        loading_closed,
        newly_acquired: (!marked.is_empty() && !fake_loot()).then_some(marked),
    }
}

/// [`refresh_tree`]'s writes: the loading screen told whether it is the world map's movie and that its movie closed, and the
/// entries shown newly acquired kept for the write-back.
pub(super) fn refreshed(
    In(refreshed): In<Refreshed>,
    mut load_screen: ResMut<crate::ui::loadscreen::LoadScreen>,
    mut newly_acquired: ResMut<NewlyAcquiredShown>,
) {
    load_screen.world_map = refreshed.world_map;
    if refreshed.loading_closed {
        load_screen.closed = true;
    }
    if let Some(marked) = refreshed.newly_acquired {
        newly_acquired.0 = marked;
    }
}

/// `Refresh`'s write-back (0x007FB8CF, core's [`NewlyAcquiredShown`]): the items [`refresh_tree`] showed newly acquired made
/// so in the world, right after the refresh that read them. A frame with none leaves the world unchanged. Exclusive: the
/// write-back changes the rules' objects.
pub(super) fn write_back_newly_acquired(world: &mut World) {
    if !rules::has_rules(world)
        || world
            .get_resource::<NewlyAcquiredShown>()
            .is_none_or(|shown| shown.0.is_empty())
    {
        return;
    }
    world.resource_scope(|world, mut shown: Mut<NewlyAcquiredShown>| shown.write_back(rules::rules_mut(world)));
}

/// A quickbar slot of an ability: its abi_base row's name, icon and the columns the movie reads.
fn ability_slot(install: &daolib_sys::Index, talks: &Talks, ability: i32) -> Slot {
    let number = |column: &str| {
        install
            .worksheet_cell(1, ability, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as f32)
    };
    let mut columns = std::collections::HashMap::new();
    for column in [
        "UseType",
        "AbilityType",
        "NameStrRef",
        "DescStrRef",
        "TooltipStrRef",
        "Cost",
        "CostUpkeep",
        "Cooldown",
    ] {
        if let Some(n) = number(column) {
            columns.insert(column, n);
        }
    }
    // `AbilityTemplate` is the slot's GUI record (`GuiAbilityRecords::Find` 0x0062C730), whose UseType is held to 1 to 4.
    let data = crate::scripting::install_data::InstallData::new(install, None);
    if let Some(use_type) = paragon_core::game::combat::gui_ability_record_use_type(&data, ability) {
        columns.insert("UseType", use_type as f32);
    }
    Slot {
        ability,
        name: number("NameStrRef")
            .and_then(|n| talks.string(n as u32))
            .unwrap_or_default(),
        icon: install
            .worksheet_cell(1, ability, "Icon")
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .unwrap_or_default(),
        columns,
        ..Slot::default()
    }
}

/// PARAGON_GUI_FAKE_LOOT, read once.
fn fake_loot() -> bool {
    static FAKE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAKE.get_or_init(|| std::env::var_os("PARAGON_GUI_FAKE_LOOT").is_some())
}
