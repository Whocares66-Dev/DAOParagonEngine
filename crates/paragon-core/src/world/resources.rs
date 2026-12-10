//! Module state that Bevy systems can borrow independently.

use super::World;
use crate::animation::clip_events::ClipEvent;
use crate::scripting::events::Queued;
use bevy_ecs::resource::Resource;
use std::collections::{BTreeMap, HashMap};

/// The events raised and not yet handed out, in the order raised (`AnimationManager`'s list).
#[derive(Debug, Default, Resource)]
pub struct ClipEvents {
    raised: Vec<ClipEvent>,
}

impl ClipEvents {
    /// A playhead crossed a mark (`AddEvent` 0x0080EFF0): the event joins the end of the list.
    pub fn raise(&mut self, event: ClipEvent) {
        self.raised.push(event);
    }

    /// How many events wait to be handed out.
    pub fn waiting(&self) -> usize {
        self.raised.len()
    }

    /// One owner's events taken off the list, in the order raised (`TakeEventsFor` 0x0080F380).
    pub(crate) fn take_for(&mut self, owner: u32) -> Vec<ClipEvent> {
        let (taken, left) = std::mem::take(&mut self.raised)
            .into_iter()
            .partition(|e| e.owner == owner);
        self.raised = left;
        taken
    }

    /// What nobody took is dropped (`ClearEvents` 0x0080E3A0, the pass's call at 0x0064A4A1).
    pub(crate) fn drop_untaken(&mut self) {
        self.raised.clear();
    }
}

/// Pending sync-align changes to root motion, in the order the host should apply them.
#[derive(Debug, Default, Resource)]
pub struct SyncRequests(pub Vec<crate::animation::sync_align::SyncRequest>);

/// What each area keeps of the objects in it, by the area's id (`CCArea`'s lists, teams and creature tree:
/// [`crate::world::area_objects::Area`]).
#[derive(Debug, Default, Resource)]
pub struct AreaObjects(pub BTreeMap<u32, crate::world::area_objects::Area>);

/// One waiting event: recipient, event, caller, and an optional day for an out-of-range time.
pub type WaitingEvent = (u32, Queued, u32, Option<i32>);

/// The events waiting: the order queued, the object each is delivered to, the event, and its caller (`CAIEvent`
/// +0xC, the third argument of `AIMaster::AddEventDeltaTime` 0x0064ACE0: the object that queued it, which is not
/// always the event's creator, and which a save writes as field 0x40F9). The last is set for an event whose due
/// time the exe keeps with milliseconds outside a day (`WorldTimer::AddTime` 0x00A35B90 for a delay that takes the
/// time of day below 0; a save's record read so): the day of that pair, whose milliseconds are then the event's
/// count less that day's. `CompareTimes` (0x00A35BE0) answers -2 with such a time on either side, so the queue's
/// walks pass it by and the drain takes it as due (world/state/ai_master.rs, `insert_later`).
#[derive(Debug, Default, Resource)]
pub struct EventQueue(pub Vec<WaitingEvent>);

/// The next command sequence number to give (`CommandPool::New` 0x007468C0; the handler's word +0x48).
#[derive(Debug, Resource)]
pub struct CommandSequence(pub u16);

impl Default for CommandSequence {
    fn default() -> Self {
        // The handler starts its sequence at 1 (0x0074689C).
        Self(1)
    }
}

/// The hostiles dialogue mode deactivated (GameModeDialog +0x1B8), to be activated as it is left.
#[derive(Debug, Default, Resource)]
pub struct DialogDeactivated(pub Vec<u32>);

/// `ClientAIMaster`'s id list (app+0xC4): the objects set visible and not yet faded out, in the order each was put
/// on it.
#[derive(Debug, Default, Resource)]
pub struct VisibleOrder(pub Vec<u32>);

impl VisibleOrder {
    /// Applies a change in scene-list membership, appending a newly listed object.
    pub fn set_listed(&mut self, id: u32, listed: bool) {
        if listed {
            self.0.push(id);
        } else {
            self.0.retain(|&v| v != id);
        }
    }

    /// Replaces `old` with `new` in place, keeping `ClientAIMaster`'s update order (#595).
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for id in &mut self.0 {
            if *id == old {
                *id = new;
            }
        }
    }
}

/// Objects listening to another's events: (target, listener, event type).
#[derive(Debug, Default, Resource)]
pub struct EventListeners(pub Vec<(u32, u32, i32)>);

/// How deep plot scripts are asking one another (world/plots/flags.rs).
#[derive(Debug, Default, Resource)]
pub struct PlotDepth(pub u32);

/// The prototypes of a creature's properties (`s_defaultProperties`), loaded from the rules tables once
/// ([`crate::world::properties::definitions`]).
#[derive(Debug, Resource)]
pub struct PropertyDefinitions {
    pub(crate) definitions: std::sync::Arc<crate::world::properties::definitions::Definitions>,
    /// Whether the definitions tables have been read (once).
    pub tables_read: bool,
}

impl Default for PropertyDefinitions {
    fn default() -> Self {
        Self {
            definitions: crate::world::properties::definitions::without_tables(),
            tables_read: false,
        }
    }
}

/// The party-wide properties (ids 2000 and up, `s_partyProperties`): one set for the whole game, by id less 2000.
#[derive(Debug, Resource)]
pub struct PartyProperties {
    pub(crate) properties: Vec<Option<crate::world::properties::property::Property>>,
    /// Whether table 0x10E's party-wide rows are in `properties` (read once a hero is set up).
    pub rows_loaded: bool,
}

impl Default for PartyProperties {
    fn default() -> Self {
        Self {
            properties: crate::world::properties::definitions::party_list_without_tables(),
            rows_loaded: false,
        }
    }
}

/// The walkers the last leave answered (the loop over +0x2F4 in `Leave` 0x006910D0): the host sets each one's wait
/// to run out ([`crate::ai::in_way::Blocked::release`], through [`World::take_released_walkers`]).
#[derive(Debug, Default, Resource)]
pub struct ReleasedWalkers(pub Vec<u32>);

/// The creatures' updates called out of the pass's order (`CCCreature::Update` 0x006BE4B0 through the creature's
/// slot 0x15C, as `Conversation::SendAmbientContinue` 0x007F26F0 calls it at 0x007F27B3), each with the time its
/// `ObjectTimer` read at the call: the world pass runs them whole before its levels' walk
/// ([`crate::frame::take_owed`]).
#[derive(Debug, Default, Resource)]
pub struct OwedUpdates(pub Vec<crate::frame::Owed>);

/// The barks asked to end (`CAmbientDialogManager::Clear` 0x006FF8E0) by the world's side: `ClearAmbientDialogs`,
/// an object's destruction, a creature taken out of its area, a cut's first bind of a conversation's participant.
/// The barks are [`crate::conversation::ambient::AmbientDialogs`]'s, which ends each one a request takes, in order,
/// and takes the list. The exe ends them inside each call (`Clear` runs `EndEntry` 0x006FF020 for each bark it
/// takes: the conversation deleted, its end action run); here the manager is the app's (its `Barks` resource) and
/// an end runs a conversation's walk (a [`crate::conversation::walk::Talk`]: the install's scripts and conversation
/// files), which the asking callers, `World::destroy` first among them, do not hold, so the list is an order the
/// barks carry out at their own frame (`clear_asked`, before their update). The manager's rules are core's already;
/// what a `Game` lacks to end the barks inside the call is the manager itself and the conversation files
/// ([`crate::conversation::Files`]): the list goes when a `Game` holds both (#350 family 1).
#[derive(Debug, Default, Resource)]
pub struct BarkClears(pub Vec<crate::conversation::ambient::BarkClear>);

/// The areas' creature pools (`CCArea` +0x1D0; pool.rs).
#[derive(Debug, Default, Resource)]
pub struct CreaturePools {
    pub(crate) pools: Vec<super::pool::AreaPool>,
    /// Whether an area's load has reached its step 5 (PRELOADEXIT delivered), where `CreatePoolCreatures` runs
    /// (0x006C9186).
    pub due: bool,
}

/// Each area's list by its resref and its tag, lowercase: the campaign's tree (the host's).
#[derive(Debug, Default, Resource)]
pub struct AreaListIndex(pub HashMap<String, String>);

/// The running campaign's .cif package list, as the .cif gives it (`IsPackageLoaded`).
#[derive(Debug, Default, Resource)]
pub struct ModulePackages(pub Vec<String>);

/// The engine's global inventory flags (0x00C371B4) as an add runs under them: 0x2 no INVENTORY_ADDED, 0x4 no
/// "Items received" alert, 0x10 no capacity test, 0x400 events at once (DAOLib dev/ITEMS.md).
/// These flags are zero outside an add.
#[derive(Debug, Default, Resource)]
pub struct InventoryFlags(pub u32);

/// The script machine the world's own calls run events with ([`crate::scripting::delivery::ScriptHost`]); none in a
/// world that has no scripts.
#[derive(Debug, Default, Resource)]
pub struct ScriptDelivery {
    pub host: Option<crate::scripting::delivery::InstalledScriptHost>,
    /// What the deliveries at once made through `host` ran and printed, until the host takes it
    /// ([`World::take_delivered_now`]).
    pub delivered: crate::scripting::events::Dispatched,
    /// Every delivery at once as it was raised (the object, the event with its own script), for a test to read.
    #[cfg(test)]
    pub(crate) raised_now: Vec<(u32, Queued)>,
}

/// The game's diagnostics noted in this world since the host last took them ([`crate::game::Game::note`],
/// [`World::take_notes`]): what rules said for the developer, apart from what scripts printed.
#[derive(Debug, Default, Resource)]
pub struct WorldNotes(pub Vec<String>);

/// A saved game's load, held from the reading of the save until its party is placed ([`crate::save::game_load`]).
#[derive(Debug, Default, Resource)]
pub struct PendingGameLoad(pub Option<crate::save::game_load::GameLoad>);

impl World {
    pub(crate) fn area_objects(&self) -> &AreaObjects {
        self.ecs().resource::<AreaObjects>()
    }

    pub(crate) fn area_objects_mut(&mut self) -> &mut AreaObjects {
        self.ecs_mut().resource_mut::<AreaObjects>().into_inner()
    }

    pub(crate) fn event_queue(&self) -> &EventQueue {
        self.ecs().resource::<EventQueue>()
    }

    pub(crate) fn event_queue_mut(&mut self) -> &mut EventQueue {
        self.ecs_mut().resource_mut::<EventQueue>().into_inner()
    }

    #[cfg(test)]
    pub(crate) fn command_sequence(&self) -> &CommandSequence {
        self.ecs().resource::<CommandSequence>()
    }

    pub(crate) fn command_sequence_mut(&mut self) -> &mut CommandSequence {
        self.ecs_mut().resource_mut::<CommandSequence>().into_inner()
    }

    #[cfg(test)]
    pub(crate) fn deactivated_dialog_objects(&self) -> &DialogDeactivated {
        self.ecs().resource::<DialogDeactivated>()
    }

    pub(crate) fn deactivated_dialog_objects_mut(&mut self) -> &mut DialogDeactivated {
        self.ecs_mut().resource_mut::<DialogDeactivated>().into_inner()
    }

    pub(crate) fn visible_objects(&self) -> &VisibleOrder {
        self.ecs().resource::<VisibleOrder>()
    }

    pub(crate) fn visible_objects_mut(&mut self) -> &mut VisibleOrder {
        self.ecs_mut().resource_mut::<VisibleOrder>().into_inner()
    }

    pub(crate) fn event_listeners(&self) -> &EventListeners {
        self.ecs().resource::<EventListeners>()
    }

    pub(crate) fn event_listeners_mut(&mut self) -> &mut EventListeners {
        self.ecs_mut().resource_mut::<EventListeners>().into_inner()
    }

    pub(crate) fn plot_depth(&self) -> &PlotDepth {
        self.ecs().resource::<PlotDepth>()
    }

    pub(crate) fn plot_depth_mut(&mut self) -> &mut PlotDepth {
        self.ecs_mut().resource_mut::<PlotDepth>().into_inner()
    }

    pub(crate) fn property_definitions(&self) -> &PropertyDefinitions {
        self.ecs().resource::<PropertyDefinitions>()
    }

    pub(crate) fn property_definitions_mut(&mut self) -> &mut PropertyDefinitions {
        self.ecs_mut().resource_mut::<PropertyDefinitions>().into_inner()
    }

    pub(crate) fn party_properties(&self) -> &PartyProperties {
        self.ecs().resource::<PartyProperties>()
    }

    pub(crate) fn party_properties_mut(&mut self) -> &mut PartyProperties {
        self.ecs_mut().resource_mut::<PartyProperties>().into_inner()
    }

    pub(crate) fn released_walkers_mut(&mut self) -> &mut ReleasedWalkers {
        self.ecs_mut().resource_mut::<ReleasedWalkers>().into_inner()
    }

    pub(crate) fn owed_updates_mut(&mut self) -> &mut OwedUpdates {
        self.ecs_mut().resource_mut::<OwedUpdates>().into_inner()
    }

    pub(crate) fn bark_clears(&self) -> &BarkClears {
        self.ecs().resource::<BarkClears>()
    }

    pub(crate) fn bark_clears_mut(&mut self) -> &mut BarkClears {
        self.ecs_mut().resource_mut::<BarkClears>().into_inner()
    }

    pub(crate) fn creature_pools(&self) -> &CreaturePools {
        self.ecs().resource::<CreaturePools>()
    }

    pub(crate) fn creature_pools_mut(&mut self) -> &mut CreaturePools {
        self.ecs_mut().resource_mut::<CreaturePools>().into_inner()
    }

    pub(crate) fn area_list_index(&self) -> &AreaListIndex {
        self.ecs().resource::<AreaListIndex>()
    }

    pub(crate) fn area_list_index_mut(&mut self) -> &mut AreaListIndex {
        self.ecs_mut().resource_mut::<AreaListIndex>().into_inner()
    }

    pub(crate) fn module_packages(&self) -> &ModulePackages {
        self.ecs().resource::<ModulePackages>()
    }

    pub(crate) fn module_packages_mut(&mut self) -> &mut ModulePackages {
        self.ecs_mut().resource_mut::<ModulePackages>().into_inner()
    }

    pub(crate) fn inventory_flags(&self) -> &InventoryFlags {
        self.ecs().resource::<InventoryFlags>()
    }

    pub(crate) fn inventory_flags_mut(&mut self) -> &mut InventoryFlags {
        self.ecs_mut().resource_mut::<InventoryFlags>().into_inner()
    }

    pub(crate) fn script_delivery(&self) -> &ScriptDelivery {
        self.ecs().resource::<ScriptDelivery>()
    }

    pub(crate) fn script_delivery_mut(&mut self) -> &mut ScriptDelivery {
        self.ecs_mut().resource_mut::<ScriptDelivery>().into_inner()
    }

    pub(crate) fn notes_mut(&mut self) -> &mut WorldNotes {
        self.ecs_mut().resource_mut::<WorldNotes>().into_inner()
    }

    pub(crate) fn pending_game_load(&self) -> &PendingGameLoad {
        self.ecs().resource::<PendingGameLoad>()
    }

    pub(crate) fn pending_game_load_mut(&mut self) -> &mut PendingGameLoad {
        self.ecs_mut().resource_mut::<PendingGameLoad>().into_inner()
    }
}
