//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) and keeps it beside Bevy's
//! entities; the script functions read and change it.

use std::collections::{HashMap, VecDeque};

use crate::commands::{CommandData, Location};
use crate::effects::EffectData;
use crate::events::{EventData, Queued};
use crate::value::OBJECT_INVALID;

/// script.ldf's `EVENT_TYPE_GAMEMODE_CHANGE`, raised to the module when the game mode changes.
pub const GAMEMODE_CHANGE: i32 = 60;

/// An object's type, as `GetObjectType` answers it: script.ldf's `OBJECT_TYPE_*`, one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectType {
    Module,
    Area,
    Store,
    Creature,
    Item,
    Trigger,
    Placeable,
    Waypoint,
    Sound,
    Party,
}

impl ObjectType {
    /// Its `OBJECT_TYPE_*` value (script.ldf).
    pub fn bit(self) -> i32 {
        match self {
            ObjectType::Module => 4,
            ObjectType::Area => 8,
            ObjectType::Store => 16,
            ObjectType::Creature => 32,
            ObjectType::Item => 64,
            ObjectType::Trigger => 128,
            ObjectType::Placeable => 512,
            ObjectType::Waypoint => 4096,
            ObjectType::Sound => 16384,
            ObjectType::Party => 32768,
        }
    }
}

/// An object's local variables by name, as `GetLocal*` and `SetLocal*` keep them: its template's
/// VarTable's, then what scripts set. A variable never set reads as its type's zero.
#[derive(Clone, Debug, Default)]
pub struct Locals {
    pub ints: HashMap<String, i32>,
    pub floats: HashMap<String, f32>,
    pub strings: HashMap<String, String>,
    pub objects: HashMap<String, u32>,
    pub events: HashMap<String, EventData>,
    pub effects: HashMap<String, EffectData>,
    /// Resources by name (`GetLocalResource`), held as their names.
    pub resources: HashMap<String, String>,
    pub locations: HashMap<String, Location>,
    /// Players and item properties by name, as the handles the scripts gave (objects.rs).
    pub players: HashMap<String, crate::value::Value>,
    pub commands: HashMap<String, CommandData>,
    pub item_properties: HashMap<String, crate::value::Value>,
}

/// One of the game's objects.
#[derive(Clone, Debug)]
pub struct Object {
    pub id: u32,
    pub kind: ObjectType,
    pub tag: String,
    /// Its template's name (a `.utc`, `.utp`, ... without the extension).
    pub resref: String,
    /// The area it is in; the module's own id for an area, none for the module.
    pub area: u32,
    /// Where it is, in the game's axes (z up).
    pub position: [f32; 3],
    /// Its facing as `GetFacing` gives it.
    pub facing: f32,
    pub active: bool,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
    /// Its commands waiting, and the one under way.
    pub commands: VecDeque<CommandData>,
    pub current: Option<CommandData>,
    /// The command it last finished (`GetPreviousCommand`).
    pub previous: Option<CommandData>,
    /// What `SetCommandResult` last set.
    pub command_result: i32,
    pub dead: bool,
    /// Its row of apr_base (a creature's appearance), 0 for none.
    pub appearance: i32,
    /// Its state by name (group, team, combat state, rank, ...: creature.rs), the template's
    /// where the host gives it.
    pub state: HashMap<&'static str, i32>,
    /// Where it roams about and how far.
    pub roam: Option<Location>,
    pub roam_radius: f32,
    /// How bloodied it is (`SetCreatureGoreLevel`), 0 to 1.
    pub gore: f32,
    /// The abilities it has.
    pub abilities: std::collections::HashSet<i32>,
    /// The event types its script is not sent (EnablevEvent).
    pub disabled_events: std::collections::HashSet<i32>,
    /// The effects on it (their ids the game's, effects.rs).
    pub effects: Vec<EffectData>,
    /// Its properties (properties.gda's rows) by (property, value type: total, base, current,
    /// modifier), as `SetCreatureProperty` sets them; 0 where never set, a total or a current
    /// never set derived from the others (combat.rs's `property`).
    pub properties: HashMap<(i32, i32), f32>,
    /// Its text fields by name: its name as `SetName` gave it, a placeable's key tag and popup
    /// text (objects.rs), the template's where the host gives them.
    pub strings: HashMap<&'static str, String>,
    /// When `DestroyObject` is to remove it, in the world's seconds.
    pub destroy_at: Option<f64>,
    /// Its threat table, cooldowns, perception list, tactics and heartbeat (combat.rs, party.rs).
    pub creature: crate::combat::CreatureData,
    /// An item's own values (items.rs); none for any other object.
    pub item: Option<crate::items::ItemData>,
    /// A creature's equipped items by slot (`INVENTORY_SLOT_*`): its active weapon set's.
    pub equipped: std::collections::BTreeMap<i32, u32>,
    /// The weapons of its weapon sets not active, by (set, slot).
    pub weapon_sets: std::collections::BTreeMap<(i32, i32), u32>,
    /// What it holds and has not equipped: a creature's backpack, a placeable's or a store's
    /// contents, in the order they came.
    pub inventory: Vec<u32>,
}

/// What an engine structure's handle stands for.
#[derive(Clone, Debug)]
pub enum EngineData {
    Event(EventData),
    Location(Location),
    Command(CommandData),
    Effect(EffectData),
}

/// Every object, by id; the engine structures the scripts hold, by handle; the events waiting.
#[derive(Debug)]
pub struct World {
    objects: HashMap<u32, Object>,
    next: u32,
    module: u32,
    /// The game's time in seconds, which the host moves on.
    pub now: f64,
    /// The scripts' random numbers' state (`Random`, `RandomFloat`; xorshift), which the host may
    /// seed; carried from one script run to the next.
    pub random: u64,
    /// The events waiting: the order queued, the object each is delivered to, the event.
    queue: Vec<(u64, u32, Queued)>,
    queued: u64,
    // Handles are never freed yet: a script's stack, a saved action or a local may hold one, and
    // what holds them is not tracked. Bounded by what the scripts make; to be collected later.
    engines: HashMap<u64, EngineData>,
    next_engine: u64,
    next_command: u64,
    hero: u32,
    party: u32,
    /// The cutscene a script loaded (LoadCutscene), for the host to play and end.
    pub cutscene: Option<String>,
    /// Its replacements: each actor's mapping tag and the object that plays it.
    pub cutscene_replacements: Vec<(String, u32)>,
    /// Conversations the scripts asked for (BeginConversation): initiator, target (whose
    /// conversation it is), and the conversation named ("" for the target's own). The host takes
    /// them.
    pub conversations: Vec<(u32, u32, String)>,
    /// The conversation lines spoken whose Visibility is 2, offered once in a game, by their text's
    /// string reference: the engine keeps them on the player (PlayLine's 0x007F1700 adds a line's
    /// text id to a list at +0x2F0 of the player object, IsLineAvailable's 0x007F0C80 refuses one
    /// in it). The host's conversations keep and read them (paragon's dialogue.rs).
    pub lines_spoken: std::collections::HashSet<u32>,
    /// The objects a script placed or turned (SetPosition, SetLocation, SetFacing,
    /// SetOrientation, SetFacingPosition, SetFacingObject) since the host last took them, so it
    /// moves what shows them to the script's place and facing instead of reading its own back.
    pub placed: Vec<u32>,
    /// Objects listening to another's events: (target, listener, event type).
    listeners: Vec<(u32, u32, i32)>,
    /// The plot flags set, by plot and flag.
    /// Each plot's stored flags (0 to 127, flag n bit n % 32 of word n / 32), by its GUID (or the
    /// name it was asked by, for a plot the host doesn't know), lowercase; the file's until set.
    plots: HashMap<String, [u32; 4]>,
    /// How deep plot scripts are asking one another (plots.rs).
    pub(crate) plot_depth: u32,
    /// Groups set hostile to one another, either way round.
    hostile: HashMap<(i32, i32), bool>,
    /// What the interface, the options and the game's meta functions keep (interface.rs): the
    /// game mode, the world map, map pins, level-up flags, achievements, ...
    pub interface: crate::interface::Interface,
    /// The party's inventory slots (`GetMaxInventorySize`): sys_chargen's INVENTORY_SIZE_BASE, 70,
    /// until a script sets it.
    pub max_inventory: i32,
    /// The objects destroyed since the host last took them, so it removes what shows them.
    pub destroyed: Vec<u32>,
    /// The area transition a script asked for (`DoAreaTransition`): the area's tag and the
    /// waypoint's, for the host to carry out.
    pub area_transition: Option<(String, String)>,
    /// The plot actions control (objects.rs).
    pub plot_actions: crate::objects::PlotActions,
    /// Who the player controls and who follows outside the party (party.rs).
    pub party_state: crate::party::PartyData,
    /// The effect events being run at once (effects.rs): the applied effect's validity, the
    /// effects being removed, how deep.
    pub(crate) effect_events: crate::effects::Running,
    /// properties.gda's rows, read once (properties.rs).
    pub(crate) property_rows: Option<std::sync::Arc<crate::properties::Rows>>,
    /// Creatures a death effect took, for the host to play their death (effects.rs): the
    /// creature, its killer and when. `expire_effects` finishes each `effects::DEATH_DELAY` after
    /// that; a host playing the death animation moves the time with `play_death`.
    pub dying: Vec<(u32, u32, f64)>,
    /// Objects whose update the engine skips while a conversation plays: its owner and the
    /// player's character, or a staged cutscene's actors (CCCreature::Update returns at once for
    /// them in GM_DIALOG, 0x006BE500, lib-agent-2's reading): no commands, no effect ageing, no
    /// regeneration. The host fills it as a conversation starts and empties it as it ends.
    pub frozen: std::collections::HashSet<u32>,
}

impl Default for World {
    /// A world with its module and nothing else.
    fn default() -> Self {
        let mut world = Self {
            objects: HashMap::new(),
            next: 2,
            module: OBJECT_INVALID,
            now: 0.0,
            random: 0x9E37_79B9_7F4A_7C15,
            queue: Vec::new(),
            queued: 0,
            engines: HashMap::new(),
            next_engine: 1,
            next_command: 1,
            hero: OBJECT_INVALID,
            party: OBJECT_INVALID,
            plots: HashMap::new(),
            plot_depth: 0,
            listeners: Vec::new(),
            conversations: Vec::new(),
            lines_spoken: Default::default(),
            placed: Vec::new(),
            cutscene: None,
            cutscene_replacements: Vec::new(),
            hostile: HashMap::new(),
            interface: Default::default(),
            max_inventory: 70,
            destroyed: Vec::new(),
            area_transition: None,
            plot_actions: Default::default(),
            party_state: Default::default(),
            effect_events: Default::default(),
            property_rows: None,
            dying: Vec::new(),
            frozen: Default::default(),
        };
        world.module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, [0.0; 3]);
        // The hero (the player's creature, tag "player") and the party, which exist from the
        // start; the hero is placed where the player is.
        world.party = world.add(ObjectType::Party, "", "", OBJECT_INVALID, [0.0; 3]);
        world.hero = world.add(
            ObjectType::Creature,
            "player",
            "default_player",
            OBJECT_INVALID,
            [0.0; 3],
        );
        world
    }
}

impl World {
    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: [f32; 3]) -> u32 {
        let id = self.next;
        self.next += 1;
        self.objects.insert(
            id,
            Object {
                id,
                kind,
                tag: tag.to_owned(),
                resref: resref.to_owned(),
                area,
                position,
                facing: 0.0,
                active: true,
                script: String::new(),
                locals: Locals::default(),
                commands: VecDeque::new(),
                current: None,
                previous: None,
                command_result: 0,
                dead: false,
                appearance: 0,
                state: HashMap::new(),
                roam: None,
                roam_radius: 0.0,
                gore: 0.0,
                abilities: Default::default(),
                effects: Vec::new(),
                disabled_events: Default::default(),
                properties: HashMap::new(),
                strings: HashMap::new(),
                destroy_at: None,
                creature: Default::default(),
                item: None,
                equipped: Default::default(),
                weapon_sets: Default::default(),
                inventory: Vec::new(),
            },
        );
        id
    }

    pub fn module(&self) -> u32 {
        self.module
    }

    pub fn hero(&self) -> u32 {
        self.hero
    }

    /// An object's place or facing set by a script: kept for the host (`placed`).
    pub(crate) fn place(&mut self, object: u32) {
        if self.objects.contains_key(&object) && !self.placed.contains(&object) {
            self.placed.push(object);
        }
    }

    pub fn party(&self) -> u32 {
        self.party
    }

    /// An object listens to another's events of a type (RegisterEventListener): appended, with no
    /// check for one already there, so registering twice hears twice (0x0069B270, DAOLib
    /// dev/script_commands/events.md).
    pub fn listen(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.push((target, listener, kind));
    }

    /// Every registration of the listener for the type taken off (UnregisterEventListener).
    pub fn unlisten(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.retain(|l| *l != (target, listener, kind));
    }

    /// Who listens to a target's events of a type.
    pub fn listeners_of(&self, target: u32, kind: i32) -> Vec<u32> {
        self.listeners
            .iter()
            .filter(|(t, _, k)| *t == target && *k == kind)
            .map(|(_, l, _)| *l)
            .collect()
    }

    /// Whether a plot's stored flag is set as kept here (plots by GUID, without case), without
    /// its file's state or its script: `Functions::plot_flag` is the engine's read.
    pub fn plot_flag(&self, plot: &str, flag: i32) -> bool {
        self.plots
            .get(&plot.to_ascii_lowercase())
            .is_some_and(|w| crate::plots::stored(w, flag))
    }

    /// A plot's stored words by its key (plots.rs), `file`'s where none are kept yet.
    pub(crate) fn plot_words(&self, key: &str, file: [u32; 4]) -> [u32; 4] {
        self.plots.get(key).copied().unwrap_or(file)
    }

    pub(crate) fn set_plot_words(&mut self, key: &str, words: [u32; 4]) {
        self.plots.insert(key.to_owned(), words);
    }

    /// Whether two groups are hostile (`GetGroupHostility`, 0x0064B9A0: DAOLib
    /// dev/script_commands/reaction.md): as scripts set them; a group never to itself. The exe's
    /// matrix starts empty and module_core's MODULE_LOAD makes GROUP_HOSTILE (1) hostile to the
    /// player's (0) and to GROUP_FRIENDLY (2); those two pairs are hostile here until a script
    /// says otherwise, so a world with no module loaded has them too.
    pub fn hostile(&self, a: i32, b: i32) -> bool {
        let key = (a.min(b), a.max(b));
        a != b
            && self
                .hostile
                .get(&key)
                .copied()
                .unwrap_or(key == (0, 1) || key == (1, 2))
    }

    /// Sets two groups hostile or not (`SetGroupHostility`); a group with itself is left be.
    pub fn set_hostile(&mut self, a: i32, b: i32, hostile: bool) {
        if a != b {
            self.hostile.insert((a.min(b), a.max(b)), hostile);
        }
    }

    /// Sets a plot's stored flag as kept here, without its file's state or its script:
    /// `Functions::set_plot_flag` is the engine's write.
    pub fn set_plot_flag(&mut self, plot: &str, flag: i32, set: bool) {
        let words = self.plots.entry(plot.to_ascii_lowercase()).or_default();
        if (0..crate::plots::FIRST_DEFINED).contains(&flag) {
            let bit = 1u32 << (flag % 32);
            let word = &mut words[(flag / 32) as usize];
            *word = if set { *word | bit } else { *word & !bit };
        }
    }

    /// Every object's id.
    pub fn ids(&self) -> Vec<u32> {
        self.objects.keys().copied().collect()
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(&id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.get_mut(&id)
    }

    /// Keeps an engine structure and returns its handle (never 0, the null handle).
    pub fn keep(&mut self, data: EngineData) -> u64 {
        let id = self.next_engine;
        self.next_engine += 1;
        self.engines.insert(id, data);
        id
    }

    /// A new command's own id.
    pub(crate) fn next_command_id(&mut self) -> u64 {
        self.next_command += 1;
        self.next_command
    }

    pub fn engine(&self, id: u64) -> Option<&EngineData> {
        self.engines.get(&id)
    }

    /// A switch of the game mode, as the engine's mode controller makes it (0x00641D30, lib-agent-2's
    /// reading): the new mode set, then `EVENT_TYPE_GAMEMODE_CHANGE` (60) to the module, creator
    /// and object 0 the module, int 0 the new mode and int 1 the old; from every switch, a script's
    /// `SetGameMode` (unforced) and the engine's own for conversations and cutscenes (forced). A
    /// request for the mode already set and not forced is dropped: no switch, no event. The engine
    /// delivers the event at once; here it is queued due now, run in the same frame's dispatch.
    /// `module_core` sets each party member's combat state from it (`SetCombatStateParty`).
    pub fn set_game_mode(&mut self, mode: i32, force: bool) {
        let old = std::mem::replace(&mut self.interface.game_mode, mode);
        if (old == mode && !force) || self.module == OBJECT_INVALID {
            return;
        }
        let mut event = EventData::new(GAMEMODE_CHANGE);
        event.target = self.module;
        event.creator = self.module;
        event.objects = vec![self.module];
        event.ints = vec![mode, old];
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }

    /// Queues an event for its time, delivered to its target.
    pub fn queue(&mut self, queued: Queued) {
        let to = queued.event.target;
        self.queue_to(to, queued);
    }

    /// Queues an event for its time, delivered to `to` whatever its target field holds, as the
    /// engine's `AIMaster::AddEventDeltaTime` takes the object to run it apart from the event
    /// (PERCEPTION_APPEAR and ATTACK_IMPACT name another object as their target).
    pub fn queue_to(&mut self, to: u32, queued: Queued) {
        self.queued += 1;
        self.queue.push((self.queued, to, queued));
    }

    /// How many events wait.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// Removes an object, and says so in `destroyed`. An item leaves whoever holds it (items.rs);
    /// the items an object holds go with it.
    pub fn destroy(&mut self, id: u32) -> Option<Object> {
        let o = self.objects.remove(&id)?;
        self.destroyed.push(id);
        if let Some(item) = &o.item {
            crate::items::release(self, id, item);
        }
        let held: Vec<u32> = o
            .equipped
            .values()
            .chain(o.weapon_sets.values())
            .chain(&o.inventory)
            .copied()
            .collect();
        for item in held {
            self.destroy(item);
        }
        Some(o)
    }

    /// Removes the objects whose `destroy_at` has come.
    pub fn destroy_due(&mut self) {
        let mut due: Vec<u32> = self
            .objects
            .values()
            .filter(|o| o.destroy_at.is_some_and(|at| at <= self.now))
            .map(|o| o.id)
            .collect();
        due.sort_unstable();
        for id in due {
            self.destroy(id);
        }
    }

    /// Takes the next event due by now: the earliest, and of those the first queued. The
    /// objects due to be destroyed go first.
    pub fn next_due(&mut self) -> Option<Queued> {
        self.next_due_to().map(|(_, q)| q)
    }

    /// The next event due, as `next_due`, with the object it is delivered to.
    pub fn next_due_to(&mut self) -> Option<(u32, Queued)> {
        self.destroy_due();
        let (at, _) = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, (_, _, q))| q.at <= self.now)
            .min_by(|(_, (a, _, qa)), (_, (b, _, qb))| qa.at.total_cmp(&qb.at).then(a.cmp(b)))?;
        let (_, to, queued) = self.queue.remove(at);
        Some((to, queued))
    }

    /// The `nth` object (from 0) with a tag, in the order they were added; tags compare without
    /// case, as the toolset's do. sf-creatures (#18): those in the hero's area come first. The
    /// game lets an area list's objects go when the party moves to another list's area, so its
    /// GetObjectByTag does not find them; Paragon keeps every area visited (transition.rs), and
    /// the king's camp by night (pre100ar_kings_camp_night) has its own Duncan, archers and
    /// guards under the day camp's tags, which a first-added-first order would find instead
    /// (inferred: the exe's tag search and the lists' unloading are not read).
    pub fn by_tag(&self, tag: &str, nth: usize) -> Option<u32> {
        let here = self.get(self.hero).map(|h| h.area);
        let mut found: Vec<(bool, u32)> = self
            .objects
            .values()
            .filter(|o| o.tag.eq_ignore_ascii_case(tag))
            .map(|o| (Some(o.area) != here, o.id))
            .collect();
        found.sort_unstable();
        found.get(nth).map(|&(_, id)| id)
    }
}
