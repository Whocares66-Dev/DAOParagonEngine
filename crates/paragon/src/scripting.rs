//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-script`'s `World`) kept as a resource beside the entities, its events dispatched each
//! frame, and each creature's current command carried out on its entity: an animation played
//! from its clips for its length and loops, a wait waited. A command Paragon cannot carry out yet
//! ends at once as failed (`COMMAND_FAILED`), so a queue never stalls on it.
//!
//! The scripts are the install's, decoded by core (DAOLib #166); while the script functions they
//! call are being filled in (#11), the ambient stand-in (`ambient.rs`) gives the commands the
//! ambient system would.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{ItemInt, ItemText};
use paragon_script::{
    ATTACK, AnimationStep, CommandData, FLY, JUMP_TO_LOCATION, JUMP_TO_OBJECT, LOOPING, MOVE_TO_LOCATION,
    MOVE_TO_OBJECT, MOVE_TO_POINTS, PLAY_ANIMATION, PlayingAnimation, SHEATHING, START_CONVERSATION, SUCCESSFUL,
    SWITCH_WEAPON_SETS, TURN, USE_ABILITY, USE_OBJECT, WAIT, World,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// script.ldf's `COMMAND_FAILED`.
const FAILED: i32 = -1;

/// The world as the scripts see it.
#[derive(Resource, Default)]
pub struct ScriptWorld(pub World);

/// The script world of a new game: its module takes the campaign's script and variables (the
/// single player campaign's `modules/single player/singleplayer.cif`, core's campaign::CampaignOf,
/// DAOLib #168): sp_module, which MODULE_LOAD and MODULE_START go to.
pub fn world_of_campaign(game: &std::path::Path, install: &daolib_sys::Index) -> World {
    let _phase = daolib_sys::profile::phase("world_of_campaign");
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    if let (Some(h), Some(t)) = (
        world.get_mut(hero),
        crate::world::area::template_script(install, "default_player.utc"),
    ) {
        h.script = t.script;
        h.locals = t.locals;
        // The template load's sound set (0x006C06F0): default_player's, until character creation's SetSoundSet.
        paragon_script::load_sound_set(&mut world, hero, &t.sound_set);
    }
    let file = game.join("modules").join("single player").join("singleplayer.cif");
    let campaign = std::fs::read(&file)
        .map_err(|e| e.to_string())
        .and_then(|b| daolib_sys::Campaign::parse(&b).map_err(|e| e.to_string()));
    match campaign {
        Ok(campaign) => {
            // The module's name (module +0x230, `CCModule::ForScript_GetName`): the constructor's argument (CCModule 0x00604410
            // assigns it at 0x006046DA), the load request's module name (its one caller, 0x006C7AB6), which the start menu's
            // New Game gives as `LoadModule single player` (GuiFSCommand::LoadModule compares it with u"single player",
            // 0x0051B97D). That the request carries LoadModule's argument unchanged is inferred [I]: character creation's
            // backgrounds box, which vanilla shows, needs this name with its case (CharGen.as: `== "single player"`). The
            // list scripts' runner compares it without case (0x006FBC58 → 0x004C0350).
            world.module_name = "single player".into();
            let module = world.module();
            if let Some(m) = world.get_mut(module) {
                m.script = campaign.script.clone();
                for (name, kind, value) in campaign.variables {
                    use daolib_sys::CampaignValue as V;
                    match (kind, value) {
                        (1, V::Int(i)) => _ = m.locals.ints.insert(name, i),
                        (1, _) => _ = m.locals.ints.insert(name, 0),
                        (2, V::Float(f)) => _ = m.locals.floats.insert(name, f),
                        (2, _) => _ = m.locals.floats.insert(name, 0.0),
                        (3, V::Text(t)) => _ = m.locals.strings.insert(name, t),
                        (3, _) => _ = m.locals.strings.insert(name, String::new()),
                        (12, V::Text(t)) => _ = m.locals.resources.insert(name, t),
                        (12, _) => _ = m.locals.resources.insert(name, String::new()),
                        _ => {}
                    }
                }
            }
            // The area lists GetObjectByTag is bounded by (World::by_tag): each area's list, the
            // tree's top-level group (pre01al_kings_camp: pre100ar_kings_camp alone;
            // pre04al_kings_camp_night: the night camp and charge_betrayal_ostagar).
            let lists = campaign.areas.len();
            world.set_packages(campaign.packages.clone());
            world.set_area_lists(campaign.areas.into_iter().flat_map(|a| {
                [(a.resref, a.list.clone()), (a.tag, a.list)]
                    .into_iter()
                    .filter(|(name, _)| !name.is_empty())
            }));
            // The world's maps and their pins, objects of the module from the start (SetWorldMapPrimary is among the first things
            // sp_module_start does); they are made in the same order each time, so their ids are the same in a saved game.
            world.add_world_maps(crate::world::worldmap_files::map_defs(install));
            info!(
                "campaign: module script {}, starts in {}, {lists} areas in lists",
                campaign.script, campaign.entry_area
            );
        }
        Err(e) => warn!("{}: {e}", file.display()),
    }
    world
}

/// The graphics detail option into the script world (`GetGraphicsDetailLevel`, 0x00654CE0): the player's DragonAge.ini
/// with Paragon's kept changes over it (options.rs), read once; set again whenever the world is a new one (a load).
fn graphics_detail(mut world: ResMut<ScriptWorld>, mut level: Local<Option<i32>>) {
    let level = *level
        .get_or_insert_with(|| crate::ui::options::Options::load().number("VideoOptions.GraphicsDetailLevel") as i32);
    if world.0.interface.graphics_detail_level != level {
        world.0.interface.graphics_detail_level = level;
    }
}

/// What the scripts did lately, numbered from 1: events delivered and commands begun and ended,
/// the last thousand kept (for the remote control's `paragon/trace`).
#[derive(Resource, Default)]
pub struct ScriptTrace {
    lines: std::collections::VecDeque<(u64, String)>,
    next: u64,
}

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl ScriptTrace {
    pub fn push(&mut self, line: String) {
        self.next += 1;
        self.lines.push_back((self.next, line));
        if self.lines.len() > 1000 {
            self.lines.pop_front();
        }
    }

    /// The lines after the `after`th.
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &str)> {
        self.lines
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, l)| (*n, l.as_str()))
    }

    pub fn last(&self) -> u64 {
        self.next
    }
}

/// The scripts read so far, by name, shared by the event dispatcher and the conversations.
#[derive(Resource, Default)]
pub struct ScriptCache(HashMap<String, Option<Arc<paragon_script::Script>>>);

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a
/// conversation's condition or action (0x00A31E70): the int it returns, if it returns one.
pub fn run_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    use paragon_script::Scripts as _;
    let stem = name.strip_suffix(".ncs").unwrap_or(name);
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let mut machine = paragon_script::Machine::default();
    machine.caller = caller;
    let result = machine.run(&script, &mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    result.map_err(|e| e.to_string())?;
    Ok(machine.stack().first().and_then(paragon_script::Value::int))
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    event: paragon_script::EventData,
) -> Result<Vec<String>, String> {
    use paragon_script::Scripts as _;
    let name = world.0.get(target).map(|o| o.script.clone()).unwrap_or_default();
    if name.is_empty() {
        return Err(format!("object {target} has no script"));
    }
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(&name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let result = paragon_script::run_event(&mut functions, &script, target, event);
    let log = std::mem::take(&mut functions.log);
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

// The remote control's paragon/use_item and paragon/levelup call these (the interface will too).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub mod spending;

/// A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's
/// reading of GUICharGen): each choice an event run at once on the module, the module its creator
/// and the hero object 0, in the screen's order: start, gender, race, class, background, voice,
/// attributes, abilities, name, end. sys_chargen (through sp_module and module_core) applies each
/// to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
/// origin's area (World.area_transition) once the dispatcher delivers it.
pub struct Chargen {
    pub gender: i32,
    /// RACE_*: 1 dwarf, 2 elf, 3 human.
    pub race: i32,
    /// CLASS_*: 1 warrior, 2 wizard, 3 rogue.
    pub class: i32,
    /// BACKGROUND_*: 1 Dalish, 2 commoner, 3 city, 4 magi, 5 noble.
    pub background: i32,
    /// A playersoundsets resource; empty for none chosen.
    pub sound_set: String,
    /// Points spent per attribute (PROPERTY_*: 1 Str, 2 Dex, 3 Will, 4 Mag, 5 Int, 6 Con).
    pub attributes: Vec<(i32, i32)>,
    /// Abilities taken (talents, spells, skills).
    pub abilities: Vec<i32>,
    pub name: String,
    /// The movie's exit point, as its CharGenEnd gives it; none where no movie ended creation.
    pub exit: Option<i32>,
}

impl Chargen {
    /// `CharGenEnd`'s int 1, the movie's exit point (DAOLib dev/CHARGEN.md, "CharGenEnd's int 1"): 1 BASIC, the Quick Play,
    /// where sys_chargen levels the character automatically (`AL_DoAutoLevelUp` spends the points left by its tables); 2
    /// ADVANCED, every page, where the player has spent them and nothing is levelled for him. A character with nothing
    /// spent by its maker is a Quick Play's.
    pub fn exit_point(&self) -> i32 {
        if let Some(exit) = self.exit {
            exit
        } else if self.attributes.is_empty() && self.abilities.is_empty() {
            1
        } else {
            2
        }
    }
}

pub fn make_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let mut log = Vec::new();
    for kind in [
        CHARGEN_START,
        CHARGEN_GENDER,
        CHARGEN_RACE,
        CHARGEN_CLASS,
        CHARGEN_BACKGROUND,
    ] {
        let (ints, strings) = chargen_choice(c, kind);
        log.extend(chargen_event(world, install, cache, talks, kind, ints, strings)?);
    }
    log.extend(finish_character(world, install, cache, talks, c)?);
    Ok(log)
}

/// The creation screen's events, by the script event's number (EVENT_TYPE_CHARGEN_*).
pub const CHARGEN_START: i32 = 44;
pub const CHARGEN_RACE: i32 = 46;
pub const CHARGEN_CLASS: i32 = 47;
pub const CHARGEN_GENDER: i32 = 54;
pub const CHARGEN_BACKGROUND: i32 = 55;

/// What a choice's event carries (its ints and strings) for a character's choices.
pub fn chargen_choice(c: &Chargen, kind: i32) -> (Vec<i32>, Vec<String>) {
    let ints = match kind {
        CHARGEN_START => vec![0],
        CHARGEN_GENDER => vec![c.gender],
        CHARGEN_RACE => vec![c.race, 1],
        CHARGEN_CLASS => vec![c.class, 1],
        CHARGEN_BACKGROUND => vec![c.background, 1],
        _ => vec![],
    };
    (ints, vec![])
}

/// One of the creation screen's events run at once on the module: the engine raises each as the screen's message arrives,
/// and sys_chargen applies it to the hero, from which the paperdoll is made again (DAOLib dev/CHARGEN.md).
pub fn chargen_event(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let hero = world.0.hero();
    chargen_event_on(world, install, cache, talks, hero, kind, ints, strings)
}

/// The same for the creature the screen works on: the hero in creation, the creature levelling up in the level-up screen
/// (the engine's events carry the message's creature as object 0).
#[allow(clippy::too_many_arguments)]
pub fn chargen_event_on(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    creature: u32,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let module = world.0.module();
    let mut e = paragon_script::EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = vec![creature];
    e.ints = ints;
    e.strings = strings;
    event_now(world, install, cache, talks, module, e).map_err(|e| format!("event {kind}: {e}"))
}

/// The rest of a character's making, after its choices of gender, race, class and background (which the screen has run as
/// they were made, or `make_character` does first): the voice, the attributes, the abilities, the name and the end.
pub fn finish_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let module = world.0.module();
    let hero = world.0.hero();
    let event = |kind: i32, ints: Vec<i32>, strings: Vec<String>| {
        let mut e = paragon_script::EventData::new(kind);
        e.creator = module;
        e.target = module;
        e.objects = vec![hero];
        e.ints = ints;
        e.strings = strings;
        e
    };
    let mut steps = Vec::new();
    if !c.sound_set.is_empty() {
        steps.push(event(48, vec![], vec![c.sound_set.clone()]));
    }
    steps.extend(c.attributes.iter().map(|(a, p)| event(50, vec![*a, *p], vec![])));
    // int 1 is 0 for a skill, talent or spell (sys_chargen spends properties 35 / 36), 1 only for a specialization.
    steps.extend(c.abilities.iter().map(|a| event(51, vec![*a, 0], vec![])));
    let name = if c.name.is_empty() {
        "Hero".to_owned()
    } else {
        c.name.clone()
    };
    steps.push(event(49, vec![], vec![name]));
    let mut log = Vec::new();
    for step in steps {
        let kind = step.kind;
        log.extend(event_now(world, install, cache, talks, module, step).map_err(|e| format!("event {kind}: {e}"))?);
    }
    log.extend(end_character(world, install, cache, talks, c.exit_point())?);
    Ok(log)
}

/// Creation's end (`CharGenEnd`, 0x007FCA90): CHARGEN_END in create mode with the movie's exit point, and the hero joined to
/// the party.
pub fn end_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    exit: i32,
) -> Result<Vec<String>, String> {
    let log = chargen_event(world, install, cache, talks, 59, vec![0, exit], Vec::new())?;
    // Chargen's end joins the hero to the empty active party (0x0069DF10 -> SetFollowerState(hero,
    // ACTIVE) 0x0069E015): leader and selection.
    paragon_script::join_new_game(&mut world.0);
    Ok(log)
}

/// A plot's flag as the engine reads it for a conversation's condition (0x007F0D30, the plot's
/// script always called): a stored flag as kept, a defined one (128 and up) the plot script's
/// answer, the script run as the hero with `owner` as the event's object 0 (paragon-script's
/// plots.rs, after DAOLib dev/PLOTS.md).
pub fn plot_flag(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    owner: u32,
) -> bool {
    with_functions(world, install, cache, talks, |f| f.plot_flag(plot, flag, owner, true))
}

/// A plot's flag set as the engine sets it for a conversation's action (0x007F0560): the plot's
/// script told first, then a stored flag kept.
#[allow(clippy::too_many_arguments)]
pub fn set_plot_flag(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    value: bool,
    owner: u32,
) {
    with_functions(world, install, cache, talks, |f| {
        f.set_plot_flag(plot, flag, value, owner, true)
    });
}

/// The script functions over the world with the install's scripts and data, for one call; what
/// the scripts print, logged.
pub(crate) fn with_functions<T>(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    call: impl FnOnce(&mut paragon_script::Functions<'_>) -> T,
) -> T {
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    answer
}

/// The creatures' own clock, in seconds: the world's (`World::now`), which stands while the world is held (a script's cutscene).
/// A command's sub-actions advance by the creature's Update dt, its `ObjectTimer` (+0x2B8) refreshed once per Update
/// (0x006FA1D0 at 0x006BE58D): the world-clock milliseconds since that creature's last Update (DAOLib dev/TURN_BASED.md, "How
/// often a creature's command runs"). In a cut the world timer holds and no creature is updated (0x005D5540(1); the AIMaster
/// pass 0x0064B010 not run: dev/CUTSCENES.md, "What 0x005D5540 does and what a cut holds"), so a command's waits, its clip
/// ends, the approach's timeout and the stall counter stand, and go on after the cut from where they stood. Every Performer
/// timer is on this one clock; the animation players play on the frame's.
pub(crate) fn creature_clock(world: &ScriptWorld) -> f32 {
    world.0.now as f32
}

/// The object an entity is in the script world.
#[derive(Component, Clone, Copy)]
pub struct ScriptObject(pub u32);

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// The override tree of an effect's creator, loaded into this creature's trees while the effect shows
    /// (`CCCreature::vfunction29` 0x006B9170 through `0x006B5B30`(1, name, 0)), and its clips by row: a row the tree has is
    /// played from it, not from the creature's own trees (`load_row`).
    borrowed: Option<String>,
    borrowed_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    until: Option<f32>,
    /// Its PlayAnimation under way, stepped each time `until` is reached (paragon_script's
    /// PlayingAnimation).
    animation: Option<PlayingAnimation>,
    /// Whether what it is doing is a move along its walker's path, done when the path is.
    moving: bool,
    /// Its attack command under way (S5, `Attacking::carry_out`).
    attack: Option<AttackState>,
    /// The placeable a use-object command walks to, used when the walk ends.
    using: Option<(u32, Vec2)>,
    /// A move to an object's timeout: when it fails as COMMAND_FAILED_TIMEOUT (-10), from the command's float 5.
    deadline: Option<f32>,
    /// The one a start-conversation command walks to, and the dialog named, spoken to when the
    /// walk ends.
    talking: Option<(u32, String)>,
    /// Whether its weapons hang drawn (the drawn state the scripts keep, `weapons_unsheathed`).
    drawn: bool,
    /// #34: where its move to a location is going, so a move retargeted in place (the party
    /// follow's, a click's) is found its way again.
    goal: Option<Vec3>,
    /// #34: its run cycle and the rate it plays at (its running speed over the cycle's), for a
    /// move that runs (the follow's always, a click's as the party's toggle says).
    pub run: Option<(AnimationNodeIndex, f32)>,
    /// #34: when a move to a location whose start a group move put off (paragon-script's
    /// MOVE_DELAY) sets off.
    start_at: Option<f32>,
    /// A walk's path search still answering 4, still searching (RequestPath 0x0073EA80, once an update from the move
    /// update 0x007A9130): the goal it keeps, the calls it has had and what the walk is for; asked again each update
    /// until its answer is due ([`step_search`], `Route::call`).
    searching: Option<Searching>,
    /// How long its move has stood (the move update's counter, `paragon_script::Stall`): a walker its controller holds
    /// against a wall or a creature fails its move as the engine's does (#72).
    stall: paragon_script::Stall,
    /// Its movement controller's blocked state, a creature in its way (`[creature+0xA40]`'s +0 and +4, 0x007A3A20): ticked
    /// each frame (0x006BB890), read by its walks' move update (`paragon_script::in_way`).
    blocked: paragon_script::in_way::Blocked,
    /// Where a walk dropped by a wait for a creature in its way was going (0x006A2A20 zeroes the path, the sub-action keeps
    /// its goal): its search afresh goes there.
    held: Option<Vec3>,
    /// Its stances: exploring's pause and walk, and combat's (its combat trees' pause and run, and
    /// the run's ground speed and its cycle's), swapped in as it enters and leaves combat (`stance`).
    pub exploring: Option<Stance>,
    pub fighting: Option<Stance>,
    in_combat: bool,
    /// The stance the engine's last call of 0x006A7F30 asked for (its combat trees, the movement controller's +0xF9 and
    /// Game_CbtSpeed on, or the exploring ones): set where the engine calls it (`stance`, `sheathing`, `move_weapons`), applied
    /// by `stance` to `in_combat`.
    stance_wanted: bool,
    /// Whether `stance_wanted` has been given its first value (the creature's load, 0x006BDC70 calling 0x006A7F30 with
    /// the combat state, or 0x006A8580(1, 0) with WeaponsDrawn).
    stance_known: bool,
    /// The combat state as `stance` last saw it, for the engine's enter and leave (0x006ABA40, 0x006ABBF0).
    combat_seen: bool,
    /// Its idle twitch: when the next is due (0 before the first is set), when the one playing
    /// hands back to the pause, and the generator that picks it (`idle_twitch`).
    twitch_next: f32,
    twitching: Option<f32>,
    rng: u32,
    /// Its draw and sheathing clips' events that move its weapons (3 EquipR, 4 EquipL, 5 UnequipR,
    /// 6 UnequipL), by animation row, each its time in seconds and id (`weapon_events`).
    pub events: HashMap<i32, Vec<(f32, i32)>>,
    /// The clip of its draw or sheathing under way: when it began, its row, and how many of the row's
    /// events have fired (`move_weapons`).
    drawing: Option<(f32, i32, usize)>,
    /// Its swings' events by row (`swing_events`), whether it fights with two weapons (a DW style:
    /// each hand's swing has its own rows), and the last swing it picked (its key and index).
    pub swing_events: HashMap<i32, SwingEvents>,
    /// Its cast clips' events by row (`cast_events`: 7, 9, 10).
    pub cast_events: HashMap<i32, [Option<f32>; 3]>,
    pub dual_wield: bool,
    last_swing: Option<(bool, u8, usize)>,
    /// The override layer playing over what it does (a hit's flinch, anim_base 103): its node, when it
    /// began and its length (`additive_animations`).
    flinch: Option<(AnimationNodeIndex, f32, f32)>,
    /// The upper body's equip or unequip (anim_combat 108, 109) while the legs move: the same kind of layer.
    upper: Option<(AnimationNodeIndex, f32, f32)>,
    /// A Sheathing command waiting out its delay (the draw's 0 to 99 ms, the sheathing's 1 to 3 s).
    deferred: Option<CommandData>,
    /// The run cycle's events that choose the stop clip's foot (25 MvmtSetTransition: its time and
    /// whether the transition named is the left foot's, `runpausefl`), and the cycle's length.
    pub stop_events: Vec<(f32, bool)>,
    /// Where a turned start's clip leaves the run cycle (its MvmtSetOffset event, in seconds), by row.
    pub offsets: HashMap<i32, f32>,
    pub run_length: f32,
    /// When the one-shot under way (a run's stop clip, a cast's end) hands back to the pause, and that clip: the hand-back
    /// is the clip's own TransitionTo, so it comes whatever the creature's command or stance, unless another clip has
    /// taken over meanwhile.
    stopping: Option<(f32, AnimationNodeIndex, Duration)>,
    /// A swing of its own missed at this target and reached its reaction event: the target's evade is asked
    /// (`evade`).
    evade_for: Option<u32>,
    /// How it wields as its model was built (table 102's WeaponWield: 1 one weapon, 2 two, 3 two-handed): the stand-in for
    /// a creature whose weapons the script world does not hold (spawned from a template, not equipped there).
    pub wield: i32,
    /// A deathblow it gives, under way (`deathblow`).
    blow: Option<Blow>,
    /// The pose of an effect it stands under (`effect_poses`).
    pose: Option<Pose>,
    /// A one-shot row played on it outside its commands (`PlayRow`, a conversation line's gesture): when it ends, its node,
    /// and the row its TransitionTo goes on to (`play_rows`).
    gesture: Option<(f32, AnimationNodeIndex, i32)>,
}

/// A deathblow under way, on the attacker (CommandDeathBlow, its start 0x00745E10 and sub-action 37: lib-agent-2).
struct Blow {
    command: u64,
    /// When the attacker's clip ends.
    until: f32,
}

/// The movement tree's transition clips (movement.anb's Transition node; lib-agent-2, animmove and
/// anim2-move): the stops of a run, `runpausefl` (anim_base 74) and `runpausefr` (75), which play in
/// place as the creature comes to rest, on the foot that is down; the starts of a run, `pauserunf` (84,
/// 0.2 s) and the turned ones, 91 and 87 (right 90, 180) and 92 and 88 (left); and the standing turns,
/// `turnr90` (59) and `turnl90` (61).
pub const TRANSITIONS: [i32; 9] = [74, 75, 84, 87, 88, 91, 92, 59, 61];

/// Where a start clip leaves the cycle it hands to: its MvmtSetOffset event (26), the string a number
/// of frames at 30 a second, in seconds; 0 for none.
pub fn start_offset(install: &daolib_sys::Index, file: &str) -> f32 {
    let _phase = daolib_sys::profile::phase("start_offset");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.id == 26)
        .and_then(|e| e.text.trim().parse::<f32>().ok())
        .map_or(0.0, |frames| frames / 30.0)
}

/// A run cycle's events that pick its stop clip (25 MvmtSetTransition, its text the transition's name:
/// `runpausefl` the left foot's, `runpausefr` the right's), each its time and whether it is the left.
pub fn stop_events(install: &daolib_sys::Index, run_file: &str) -> Vec<(f32, bool)> {
    let _phase = daolib_sys::profile::phase("stop_events");
    let stem = run_file.strip_suffix(".ani").unwrap_or(run_file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == 25 && e.text.starts_with("runpausef"))
        .map(|e| (e.time as f32, e.text.ends_with("fl")))
        .collect()
}

/// The draw and the sheathing of anim_combat: 100 enter, 101 exit, and 177, 178 their quick ones, which
/// the commands use while the combat state is set (lib-agent-2, sheathe.md, sub-action 48).
pub const DRAWS: [i32; 4] = [100, 101, 177, 178];

/// A clip's events that move the weapons: 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL, each its time
/// in seconds and id, by time.
pub fn weapon_events(install: &daolib_sys::Index, file: &str) -> Vec<(f32, i32)> {
    let _phase = daolib_sys::profile::phase("weapon_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut events: Vec<(f32, i32)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| (3..=6).contains(&e.id))
        .map(|e| (e.time as f32, e.id as i32))
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events
}

/// A Sheathing command (sub-action 48: int 0 of 0 sheathes, 1 draws, any other toggles; int 1 the
/// delay in ms before it begins), as the engine runs it: done at once if the weapons are already as
/// asked; else the draw or sheathing clip of its weapon style plays, the row 100 or 101 and, while
/// the combat state is set, 177 or 178, its weapons moving at the clip's events (`move_weapons`) and
/// the command done when it ends (`carry_out`'s `until`). A creature with no such clip changes at once
/// (the engine's unarmed rows 110 and 111 are not played yet).
#[allow(clippy::too_many_arguments)]
fn sheathing(
    world: &mut paragon_script::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut AnimationTransitions,
    object: u32,
    command: &CommandData,
    now: f32,
    waited: bool,
) {
    let wait = command.ints.get(1).copied().unwrap_or(0).max(0) as f32 / 1000.0;
    if !waited && wait > 0.0 {
        performer.deferred = Some(command.clone());
        performer.until = Some(now + wait);
        return;
    }
    let (was, fighting) = world.get(object).map_or((false, false), |o| {
        (
            o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0,
            o.state.get("combat_state").copied().unwrap_or(0) != 0,
        )
    });
    let drawn = match command.ints.first().copied().unwrap_or(0) {
        0 => false,
        1 => true,
        _ => !was,
    };
    if drawn == was {
        world.complete(object, SUCCESSFUL);
        return;
    }
    if let Some(o) = world.get_mut(object) {
        o.state.insert("weapons_unsheathed", i32::from(drawn));
    }
    let row = match (drawn, fighting) {
        (true, true) => 177,
        (true, false) => 100,
        (false, true) => 178,
        (false, false) => 101,
    };
    // CCCreature::Play (0x006AA7E0) calls 0x006A7F30 for rows 100 and 110 (1) and 101 and 111 (0); a row the creature
    // lacks goes to 0x006A7F30(drawn) at once (sub-action 48, 0x007A26E0). Combat's 177 and 178 change no stance.
    if matches!(row, 100 | 101) || !performer.clips.contains_key(&row) {
        performer.stance_wanted = drawn;
    }
    match performer.clips.get(&row).copied() {
        Some((node, seconds)) => {
            transitions.play(player, node, BLEND);
            performer.drawing = Some((now, row, 0));
            // The weapons follow the clip's events, not `stance`'s.
            performer.drawn = drawn;
            performer.until = Some(now + seconds);
        }
        None => world.complete(object, SUCCESSFUL),
    }
}

/// The weapons of a draw or sheathing clip under way moved at its events: each hand's to its drawn
/// node at its Equip, to its sheathed node at its Unequip (HandleEquipAnimationEvent).
fn move_weapons(
    world: Res<ScriptWorld>,
    mut commands: Commands,
    mut creatures: Query<(Entity, &ScriptObject, &mut Performer)>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    let now = creature_clock(&world);
    for (entity, &ScriptObject(object), mut performer) in &mut creatures {
        let weapons = weapons.of(entity);
        let Some((began, row, mut fired)) = performer.drawing else {
            continue;
        };
        let length = performer.clips.get(&row).map_or(0.0, |c| c.1);
        let seen = now - began;
        let events = performer.events.get(&row).cloned().unwrap_or_default();
        while let Some(&(at, id)) = events.get(fired) {
            if at > seen {
                break;
            }
            fired += 1;
            for w in weapons.iter().flat_map(|w| &w.0) {
                if w.right != matches!(id, 3 | 5) {
                    continue;
                }
                let (node, place) = if id <= 4 {
                    w.drawn.unwrap_or(w.sheathed)
                } else {
                    w.sheathed
                };
                commands.entity(w.holder).insert((ChildOf(node), place));
            }
        }
        performer.drawing = (seen < length).then_some((began, row, fired));
        // The moving sheathe's overlay over (109 unequip): CCCreature's animation-done hook (0x006AA8F0, inferred as that
        // hook) calls 0x006A7F30(0) once it is out of combat with its weapons sheathed.
        if row == 109 && performer.drawing.is_none() {
            let (state, unsheathed) = world.0.get(object).map_or((0, false), |o| {
                (
                    o.state.get("combat_state").copied().unwrap_or(0),
                    o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0,
                )
            });
            if state != 1 && !unsheathed {
                performer.stance_wanted = false;
            }
        }
    }
}

/// The overlay animations the scripts ask for with PlayAdditiveAnimation: anim_base 103, the hit's
/// flinch of body and face (humanoid_overlay.anb's `bdmg`, mh_o.rct_odmg_v1, 1.3 s).
pub const OVERLAYS: [i32; 3] = [103, EVADE_V1, EVADE_V2];

/// anim_combat 108 `equip` and 109 `unequip`: the draw and the sheathe of a creature on the move, the upper body's
/// override clips of its weapon style's overlay tree (lib-agent-2, ANIMATION.md "Drawing", 0x00696B50(row, 0, 3.0)).
pub const UPPER: [i32; 2] = [108, 109];

/// The overlay tree of a weapon style's tree (`ow.anb` has `owoverlay.anb`, `staff.anb` `staffoverlay.anb`).
pub fn overlay_tree(style: &str) -> String {
    format!("{}overlay.anb", style.strip_suffix(".anb").unwrap_or(style))
}

/// anim_combat's Evade v1 and v2 (rows 181 and 176): the target's block or dodge on a miss. The clip is the weapon style's
/// (`rct_ow_block`, `rct_sw_block`, `rct_tw_block_v2`, `rct_dw_block`, else `rct_ev_v1`; lib-agent-2, anim2hit 3).
pub const EVADE_V1: i32 = 181;
pub const EVADE_V2: i32 = 176;
/// The angle within which a target must face its attacker to evade (0x006AAE20: 30 degrees).
const EVADE_FACING: f32 = 30.0;

/// An override layer (the hit's flinch, row 103) rises linearly from 0 to weight 1 over 0.20 s (blend rate 5.0, `0x00659300` to
/// `0x00696B50`; lib-agent-2, layer2) and then holds the clip's pose on the bones it keys. No fade-out was found in the exe (the sampler
/// `0x00549E30` gives W >= 1 the override alone): the layer is let go when the clip ends, its fall unresolved.
const OVERRIDE_WEIGHT: f32 = 1.0;
const OVERRIDE_RISE: f32 = 0.20;
/// The equip overlay's (rows 108, 109) fall: a stand-in.
const UPPER_FALL: f32 = 0.35;

/// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`,
/// lib-agent-2 anim2-hits: the hit reaction, row 103, an override clip that keys only the body and
/// face bones it moves): played once on a node of its own (the transitions leave it be), weighed in
/// and out over the base clips.
fn additive_animations(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &mut AnimationPlayer)>,
) {
    let now = creature_clock(&world);
    let asked = std::mem::take(&mut world.0.additive_animations);
    for (object, mut performer, mut player) in &mut creatures {
        for (_, row) in asked.iter().filter(|(o, _)| *o == object.0) {
            if let Some(&(node, length)) = performer.clips.get(row) {
                if let Some((old, ..)) = performer.flinch.take() {
                    player.stop(old);
                }
                player.play(node).set_weight(0.0);
                performer.flinch = Some((node, now, length));
                info!(
                    "{now:.2} s: object {} plays additive row {row} ({length:.2} s)",
                    object.0
                );
            } else {
                debug!("{now:.2} s: object {} has no clip for additive row {row}", object.0);
            }
        }
        for slot in [0, 1] {
            let layer = if slot == 0 { performer.flinch } else { performer.upper };
            let Some((node, began, length)) = layer else {
                continue;
            };
            let t = now - began;
            if t >= length {
                player.stop(node);
                if slot == 0 {
                    performer.flinch = None;
                } else {
                    performer.upper = None;
                }
            } else if let Some(active) = player.animation_mut(node) {
                let rise = (t / OVERRIDE_RISE).min(1.0);
                // The flinch holds to the clip's end; the equip overlay (`upper`) keeps its stand-in fall.
                let fall = if slot == 0 {
                    1.0
                } else {
                    ((length - t) / UPPER_FALL).min(1.0)
                };
                active.set_weight(OVERRIDE_WEIGHT * rise.min(fall));
            }
        }
    }
    // What was asked of a creature without clips for it is let go.
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the attacker's swing clip reached its event 2 with
/// the blow a miss. The gate (cbt-ev, "Q3", read at 0x006AAE9E to 0x006AAF4E), after the clip and facing: the target is
/// idle (no command) and the attacker's own queue is empty (its count includes the command under way, so an attacker mid-attack
/// never finds it so: inferred); or its own attack command is in its Swing sub-action (1: `0x0073C7B0`), aimed at this attacker, with a
/// melee weapon, and both its hands' results still 0 or 3 (no result yet, or a miss). Never while it walks up (sub-actions 4, 50, 39),
/// turns or uses an ability. The attacker's melee reach (`0x006A3DC0`) is implied by a melee swing having reached its event 2.
/// The target must face the attacker within 30 degrees. Then Evade v1 (181) or v2 (176) by the parity of rand(): the engine adds a
/// PlayAnimation command in front with override 2 (`0x0073D150`: flags 1, 0, 2 call `ClearAllCommands(1, 0)` first), so the target's
/// whole queue is cleared (its own swing cancelled, -2) and the evade is its one command.
fn evade(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &crate::world::level::Walker)>,
) {
    let now = creature_clock(&world);
    let asked: Vec<(u32, u32)> = creatures
        .iter_mut()
        .filter_map(|(object, mut performer, ..)| performer.evade_for.take().map(|t| (object.0, t)))
        .collect();
    for (attacker, target) in asked {
        let Some(from) = world.0.get(attacker).map(|o| Vec2::new(o.position[0], o.position[1])) else {
            continue;
        };
        let attacker_queue = world
            .0
            .get(attacker)
            .map_or(0, |o| o.commands.len() + usize::from(o.current.is_some()));
        for (object, mut performer, walker) in &mut creatures {
            if object.0 != target || world.0.creature_dead(target) || world.0.update_held(target) {
                continue;
            }
            let Some(o) = world.0.get(target) else { continue };
            let allowed = if o.current.is_none() {
                attacker_queue == 0
            } else if o.current.as_ref().is_some_and(|c| c.kind == ATTACK) {
                performer.attack.as_ref().is_some_and(|a| {
                    a.target == attacker
                        && a.swing
                            .as_ref()
                            .is_some_and(|s| s.melee && s.swing.hands.iter().all(|h| matches!(h.result, 0 | 3)))
                })
            } else {
                false
            };
            // The clip must be the tree's own: a creature without an evade node (wolf, ogre) resolves row 181 to its pause.
            let has_clip = performer.clips.get(&EVADE_V1).is_some_and(|c| c.0 != performer.pause);
            if !allowed || !has_clip {
                continue;
            }
            let here = Vec2::new(o.position[0], o.position[1]);
            let to = from - here;
            let facing = Vec2::new(-walker.facing.sin(), walker.facing.cos());
            if to.length_squared() < 1e-6 || facing.angle_to(to).abs().to_degrees() > EVADE_FACING {
                continue;
            }
            let row = if performer.random() & 1 == 0 {
                EVADE_V2
            } else {
                EVADE_V1
            };
            let row = if performer.clips.contains_key(&row) {
                row
            } else {
                EVADE_V1
            };
            // QueueNewCommand's own path: add behaviour 2 clears hard, through the scripts' ClearAllCommands.
            paragon_script::queue_command_front(
                &mut world.0,
                target,
                CommandData {
                    kind: PLAY_ANIMATION,
                    ints: vec![row, 1, 0],
                    ..CommandData::default()
                },
                2,
            );
            info!("{now:.2} s: object {target} evades {attacker} (row {row})");
        }
    }
}

/// The deathblow's rows: table 102 `syncdeathanimations`, whose rows give the attacker's clip (CastAnim) and the target's (React).
const TABLE_SYNC_DEATH: i32 = 102;
/// The attacker's animation where no row of table 102 fits (anim_base 107, Attack v1).
const DEATHBLOW_DEFAULT_CAST: i32 = 107;

/// CommandDeathBlow (type 38, on the attacker alone: the scripts queue it at the front after SetAttackResult 4, combat_h.nss:957),
/// its start handler 0x00745E10 (DAOLib dev/ANIMATION.md, "The deathblow", and the Deathblow entry above it; lib-agent-2,
/// 2026-10-23): a row of table 102 syncdeathanimations by `paragon_script::deathblow_row` (the exact match, `rand() % n` among
/// several), the plain death (no row) for a target already in ExecuteEffect (the guard 0x0073C5F0 at 0x00745F54-0x00745F68).
/// The kill lands here, at the start: a type-7 death effect on the target, the attacker its creator, its ints the row and 1
/// (`Functions::deathblow_death`, 0x007461C3-0x00746234 through 0x007A1A20), whose handler 0x007A12E0 raises APPLY_EFFECT and
/// queues the target's ExecuteEffect (32), which plays the row's React (`die`, from the effect's animation). No animation
/// event and no scripted damage: event 30 only paints a visual effect (0x006A62F0). The target is given no command and is
/// neither moved nor turned; the attacker plays the row's CastAnim (sub-action 37, 0x007A5FC0) where it stands, turned to the
/// target. Its placement record (0x0074639D's 0.15 s) reaches only the root-motion object, whose update (0x00A65ED0) moves a
/// creature for a clip with a gob track (field 4008) alone, which no deathblow clip has (DAOLib dev/ANIMATION.md, "Who carries
/// out the placement"): in vanilla the attacker moved 0.004 m across a deathblow (#298, Eluvian). No row: the attacker plays
/// 107 and the target dies table 103's
/// row 1. Not done: the large creatures' own spots (tables 118 to 122) and the slow motion (0x00745DF0).
#[allow(clippy::type_complexity)]
fn deathblow(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &mut Transform,
    )>,
) {
    use paragon_script::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    // The deathblows begun this frame: attacker, its command and the target.
    let starts: Vec<(u32, u64, u32, i32)> = creatures
        .iter()
        .filter_map(|(object, performer, ..)| {
            // A finished deathblow (its sub-actions done, waiting for its next step) is not begun again.
            let c = world.0.under_way(object.0)?;
            (c.kind == paragon_script::DEATHBLOW && performer.blow.is_none()).then(|| {
                (
                    object.0,
                    c.id,
                    c.objects.first().copied().unwrap_or(paragon_script::OBJECT_INVALID),
                    c.ints.first().copied().unwrap_or(0),
                )
            })
        })
        .collect();
    for (attacker, command, target, kind) in starts {
        let target_ok = world
            .0
            .get(target)
            .is_some_and(|o| o.kind == paragon_script::ObjectType::Creature)
            && !world.0.creature_dead(target)
            && target != attacker;
        let (from, wield) = creatures
            .iter()
            .find(|c| c.0.0 == attacker)
            .map_or((Vec2::ZERO, 1), |c| (c.8.translation.truncate(), c.1.wield));
        // A creature with nothing equipped in the script world (a bare model; placed and created creatures carry their
        // template's items, level.rs give_template_items and objects.rs create_object) is taken as wielding a blade in the
        // style its model was built in, where the engine would find no row for an empty hand.
        let look = creatures.iter().find(|c| c.0.0 == target).map(|c| c.7.appearance);
        // The guard 0x0073C5F0 (0x00745F54): a target already in ExecuteEffect (command 32) gets the plain death.
        let executing = executing_effect(&world.0, target);
        let standin = world
            .0
            .get(attacker)
            .is_some_and(|o| o.equipped.is_empty())
            .then_some((1, wield));
        // The row: the script's type, else table 102's exact match (paragon_script::deathblow_row, lib-agent-2 cbt-db: the start handler
        // 0x00745E10), the gore option taken as on (the game's default; its byte, 0x00838210, is not identified). None: the attacker
        // plays animation 107 and the target dies the plain table-103 row 1 death.
        let row = {
            let mut rand = || {
                creatures
                    .iter_mut()
                    .find(|c| c.0.0 == attacker)
                    .map_or(0, |mut c| c.1.random())
            };
            let mut functions = paragon_script::Functions::new(&mut world.0);
            functions.data = Some(&data);
            let (row, why) = if !target_ok {
                (0, "no target".into())
            } else if executing {
                (0, "the target in ExecuteEffect".into())
            } else {
                paragon_script::deathblow_row(&functions, attacker, target, kind, true, standin, look, &mut rand)
            };
            info!("{now:.2} s: object {attacker}'s deathblow row {row} ({why})");
            row
        };
        if target_ok {
            // The kill, at the start (0x007461C3-0x00746234): the target's death effect, its APPLY_EFFECT run on its script.
            with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                f.deathblow_death(attacker, target, row)
            });
        }
        let cast = if row > 0 {
            data.m2da_int(TABLE_SYNC_DEATH, "CastAnim", row, "").unwrap_or(0)
        } else {
            DEATHBLOW_DEFAULT_CAST
        };
        if target_ok {
            world.0.melee.release(target, None);
        }
        let to = creatures
            .iter()
            .find(|c| c.0.0 == target)
            .map_or(from, |c| c.8.translation.truncate());
        let chosen = if target_ok {
            creatures
                .iter_mut()
                .find(|c| c.0.0 == attacker)
                .and_then(|mut c| load_row(&install.0, &mut graphs, &mut clip_assets, c.5, c.6, c.7, &mut c.1, cast))
        } else {
            None
        };
        let Some((cast_node, cast_len)) = chosen else {
            // No clip to play: the command done.
            world.0.complete(attacker, if target_ok { SUCCESSFUL } else { FAILED });
            info!("{now:.2} s: object {attacker}'s deathblow on {target} has no clip (row {row}, cast {cast})");
            continue;
        };
        if let Some(mut c) = creatures.iter_mut().find(|c| c.0.0 == attacker) {
            let p = &mut *c.1;
            p.attack = None;
            p.until = None;
            p.moving = false;
            p.blow = Some(Blow {
                command,
                until: now + cast_len,
            });
            c.4.path.clear();
            c.4.next = 0;
            c.4.speed = 0.0;
            c.4.running = false;
            c.3.play(&mut c.2, cast_node, BLEND);
            // Turned to the target from where it stands.
            c.4.facing = f32::atan2(-(to.x - from.x), to.y - from.y);
        }
        info!(
            "{now:.2} s: object {attacker} deathblows {target}: row {row}, cast {cast} ({cast_len:.2} s), the kill at its start"
        );
    }
    // The blows under way: their end.
    for (object, mut performer, mut player, mut transitions, _, _, _, _, _) in &mut creatures {
        if let Some(blow) = performer.blow.as_ref()
            && now >= blow.until
        {
            let command = blow.command;
            performer.blow = None;
            if world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id) == Some(command) {
                world.0.complete(object.0, SUCCESSFUL);
            }
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
    }
}

/// The pose of the effect a creature stands under (sub-action 51 of ExecuteEffect, `0x007AAC10`: lib-agent-2, cbt-kd).
struct Pose {
    /// The effect type shown (the engine's cmd.int[0]): a different top effect starts its own pose.
    kind: i32,
    /// The animation row playing now, and when a one-shot's step ends (its TransitionTo then takes over).
    row: i32,
    step_end: Option<f32>,
    /// The end clip (a knockdown's getup) under way: when it is done.
    ending: Option<f32>,
    /// The row's clip as its ability impacts are raised from it (`PoseClip`).
    clip: PoseClip,
}

/// The clip a pose plays, for its ability impacts: its animation events 7 (`ANIMATION_EVENT_ABILITY_IMPACT`), each its
/// seconds into the clip and its string, in time order; its length and whether it loops; when it began, on the creature
/// clock; and how far into it the impacts have been raised (seconds since it began, below 0 before the first tick).
#[derive(Default)]
struct PoseClip {
    impacts: Vec<(f32, String)>,
    length: f32,
    repeat: bool,
    started: f32,
    raised: f32,
}

impl PoseClip {
    fn new(
        install: &daolib_sys::Index,
        tree: &crate::world::level::ClipTree,
        row: i32,
        length: f32,
        repeat: bool,
        now: f32,
    ) -> Self {
        Self {
            impacts: ability_impacts(install, tree, row),
            length,
            repeat,
            started: now,
            raised: -1.0,
        }
    }

    /// The impacts the clip has passed since the last call, up to `now`: each event once, and once a cycle for a loop;
    /// a one-shot's past its end are not replayed.
    fn passed(&mut self, now: f32) -> Vec<String> {
        let to = now - self.started;
        let from = self.raised;
        if to <= from {
            return Vec::new();
        }
        self.raised = to;
        let mut out = Vec::new();
        if self.repeat && self.length > 0.05 {
            let first = (from.max(0.0) / self.length).floor() as i64;
            let last = (to / self.length).floor() as i64;
            for cycle in first..=last {
                let base = cycle as f32 * self.length;
                for (at, text) in &self.impacts {
                    let t = base + at;
                    if t > from && t <= to {
                        out.push(text.clone());
                    }
                }
            }
        } else {
            for (at, text) in &self.impacts {
                if *at > from && *at <= to {
                    out.push(text.clone());
                }
            }
        }
        out
    }
}

/// A clip's ability impacts (its `.evt`'s event 7, "Ability Cast Impact"), as the swings' and the casts' events are
/// read (`swing_events`, `cast_events`): for the creature's clip of an animation row, each its seconds and its string,
/// in time order; none for a creature with no clip for the row. Werewolf A's Overwhelm (`c_shka.tal_ovlm_en_w`, row
/// 2019) has six (0.00, 0.60, 1.43, 1.90, 2.53, 3.13 s), its loop (2053) two a cycle (0.27, 0.77) and its exit (2054)
/// two (0.23, 0.97).
fn ability_impacts(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, row: i32) -> Vec<(f32, String)> {
    install
        .anim_clip(tree.appearance, tree.gender, row)
        .map_or_else(Vec::new, |file| ability_impacts_of(install, &file))
}

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
fn ability_impacts_of(install: &daolib_sys::Index, file: &str) -> Vec<(f32, String)> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut impacts: Vec<(f32, String)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == paragon_script::ANIMATION_EVENT_ABILITY_IMPACT)
        .map(|e| (e.time as f32, e.text))
        .collect();
    impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    impacts
}

/// The ability impacts a creature's pose has passed, raised (`paragon_script::animation_impact`,
/// `CCCreature::RaiseAbilityImpact` 0x006AF430, from `CCCreature::OnAnimationEvent` 0x006C0BF0's case 7).
fn raise_pose_impacts(
    world: &mut paragon_script::World,
    data: &InstallData<'_>,
    object: u32,
    pose: &mut Pose,
    now: f32,
) {
    for text in pose.clip.passed(now) {
        if paragon_script::animation_impact(world, Some(data), object, &text) {
            debug!(
                "{now:.2} s: object {object}'s effect clip (row {}) raises its ability impact",
                pose.row
            );
        }
    }
}

/// The native paralysis (EFFECT_TYPE_PARALYZE 8): priority 998 from its handler (`0x007A05B0`), no clip, the animation paused.
const EFFECT_PARALYZE: i32 = 8;
/// EFFECT_TYPE_KNOCKDOWN (effects.gda 1014, Animation 148).
const EFFECT_KNOCKDOWN: i32 = 1014;

/// The fade into an effect's pose as it begins: a knockdown's fall at 3.0 (seen in play, Eluvian's animation.played:
/// 148 at blend 3.0), the rest at the commands' 2.5 (a stun's dazed loop was seen at -2.0, a fifth of its step: not done).
fn start_blend(kind: i32) -> Duration {
    if kind == EFFECT_KNOCKDOWN {
        TRANSITION_BLEND
    } else {
        BLEND
    }
}
/// The effect types that are deaths (EFFECT_TYPE_DEATH, FEIGN_DEATH, SIMULATE_DEATH): `die` shows those.
const DEATH_EFFECTS: [i32; 3] = [7, 1041, 1045];
/// anim_base's pause.
const PAUSE_ROW: i32 = 1;

/// What a creature's top-priority effect shows (`creature+0x158`, then `0x00A65380`'s priority): its type and animation row, from the
/// creature's effects with an animation (the effect's own, else effects.gda's) and a priority above 0; the native paralysis shows no row.
/// With them the effect's ability (+0x44) and its object 1 (the partner), which `CCCreature::FillCastRecordFromEffect`
/// 0x006A3B90 writes into the cast record.
fn top_effect(
    world: &paragon_script::World,
    object: u32,
    data: &impl paragon_script::Data,
) -> Option<(i32, i32, i32, u32, u32)> {
    let o = world.get(object)?;
    o.effects
        .iter()
        .filter(|e| !e.invalid && !DEATH_EFFECTS.contains(&e.kind))
        .filter_map(|e| {
            let partner = e.objects.get(1).copied().unwrap_or(paragon_script::OBJECT_INVALID);
            // The same rank the queuing compares by (`CGameEffect::GetAnimationPriority` 0x00A65380).
            let priority = paragon_script::animation_priority(Some(data), e);
            if priority <= 0 {
                return None;
            }
            let animation = if e.kind == EFFECT_PARALYZE { 0 } else { e.animation };
            Some((priority, e.kind, animation, e.ability, partner, e.creator))
        })
        .max_by_key(|(priority, ..)| *priority)
        .map(|(_, kind, animation, ability, partner, creator)| (kind, animation, ability, partner, creator))
}

/// The effects' poses (lib-agent-2, cbt-kd, sub-action 51; the world says "look again" in `effect_poses`, the list `effects` is the one
/// truth). Each tick the creature shows the animation of its top-priority effect: a loop (stun, spell sleep: dazed) or a one-shot whose
/// TransitionTo follows (a knockdown: talent_chargereaction 148, 1.37 s, then the loop 151 while the effect stands); paralysis shows no
/// clip, the animation paused where it is and resumed at removal. When the effect is gone the engine plays TransitionTo of the clip shown
/// (and once more if that is a loop), the pause where there is none: a knockdown 151 to the getup 152 (2.13 s), a stun or a slip to
/// the pause, crossfaded over a fifth of its length. While the pose lasts the creature's commands wait (their host state is dropped, so a
/// move or an attack begins again after it); the effects' rules are not touched. A creature whose trees lack the row shows nothing.
#[allow(clippy::type_complexity)]
fn effect_poses(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &mut Transform,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    bodies: Query<(&ScriptObject, &crate::world::level::ClipTree), With<Performer>>,
) {
    use paragon_script::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    let asked: std::collections::HashSet<u32> = std::mem::take(&mut world.0.effect_poses)
        .into_iter()
        .map(|(o, ..)| o)
        .collect();
    let looping = |row: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0;
    let transition = |row: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0);
    let mut bodied = std::collections::HashSet::new();
    for (object, mut performer, mut player, mut transitions, mut walker, graph, rest, tree, mut at) in &mut creatures {
        bodied.insert(object.0);
        // The update's own 32 for a standing effect, and a 32 in front begun (`start_execute_effect`).
        if start_execute_effect(&mut world.0, object.0, &data) {
            trace_lines.push(format!("{now:.2} s: object {} begins command 32", object.0));
        }
        let executing = executing_effect(&world.0, object.0);
        if performer.pose.is_none() && !asked.contains(&object.0) && !executing {
            continue;
        }
        if world.0.creature_dead(object.0) {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The pose is the 32's sub-action: with no 32 under way (an effect over a static command of another kind, or the
        // 32 ended under it: SetActive(FALSE)'s ClearAllCommands(1, 1)) nothing shows the effect. The 32's end
        // (`Commands::ExecuteEffectEnd` 0x00747250) resumes a paralysed creature's animation; the update queues a new 32
        // while the effect stands, whose first tick takes the effect as new and shows it again.
        if !executing {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The clip shown so far raises the ability impacts it has passed (event 7 -> 0x006AF430), before a step's end
        // hands over to the next clip.
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        let top = top_effect(&world.0, object.0, &data);
        let shown = performer.pose.as_ref().map(|p| (p.kind, p.row, p.step_end, p.ending));
        match (top, shown) {
            // The same effect still tops: a one-shot's step ends and its TransitionTo takes over.
            (Some((kind, ..)), Some((shown, row, Some(end), None))) if kind == shown && now >= end => {
                let next = transition(row);
                let made = if next == 0 {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        next,
                    )
                };
                if let Some((node, length)) = made {
                    let repeat = looping(next);
                    let play = transitions.play(&mut player, node, TRANSITION_BLEND);
                    if repeat {
                        play.repeat();
                    }
                    performer.pose = Some(Pose {
                        kind: shown,
                        row: next,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: PoseClip::new(&install.0, tree, next, length, repeat, now),
                    });
                } else if let Some(p) = performer.pose.as_mut() {
                    p.step_end = None;
                }
            }
            (Some((kind, ..)), Some((shown, _, _, None))) if kind == shown => {}
            // An effect tops that is not shown: its start.
            (Some((kind, animation, ability, partner, creator)), shown) => {
                if shown.is_some_and(|p| p.0 == EFFECT_PARALYZE) {
                    player.resume_all();
                }
                // The cast record (#262). A pose begun from none is ExecuteEffect's start: the command 32 is queued at
                // the front clearing the queue, and the command under way, or the last one, ended through
                // `Commands::EndShared` 0x00746900, which resets the record (`CastRecord::Reset` 0x00695420: no
                // ability, the counter 1) [I: that nothing writes the record between that end and the 32's first tick].
                // A pose that replaces another is the same 32 going on, the counter kept. Then sub-action 51 fills it
                // from the effect shown (`CCCreature::FillCastRecordFromEffect` 0x006A3B90 at 0x007AB171; not for the
                // native paralysis, whose branch shows no clip).
                if shown.is_none() {
                    paragon_script::reset_cast_record(&mut world.0, object.0);
                }
                if kind != EFFECT_PARALYZE {
                    paragon_script::effect_shown(&mut world.0, object.0, ability, partner);
                }
                performer.pose = None;
                // The effect's creator, another creature, lends its override tree (`CCCreature::vfunction29` 0x006B9170:
                // `0x006A51C0` answers the name, the appearance record's OverrideTree 0xD56E6E09 at +0x60 of the cache entry
                // `AppearanceCache::AppearanceEntry` 0x007483E0, and `0x006B5B30`(1, name, 0) loads it with slot 0x8C into
                // this creature's trees, once per effect: the effect's flag 1). Released at the effect's end,
                // `vfunction30` 0x006B9330 [inferred: that moment, the end clip needs the tree to the end].
                let lent = (creator != object.0)
                    .then(|| {
                        bodies.iter().find(|(o, _)| o.0 == creator).and_then(|(_, t)| {
                            data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", t.appearance, "")
                        })
                    })
                    .flatten()
                    .filter(|name| !name.is_empty());
                if performer.borrowed != lent {
                    performer.borrowed_clips.clear();
                    performer.borrowed = lent;
                }
                // The commands wait and begin again after the pose.
                let p = &mut *performer;
                p.attack = None;
                p.until = None;
                p.moving = false;
                p.animation = None;
                p.start_at = None;
                p.searching = None;
                walker.path.clear();
                walker.next = 0;
                walker.speed = 0.0;
                walker.running = false;
                walker.turning = None;
                if kind == EFFECT_PARALYZE {
                    player.pause_all();
                    performer.pose = Some(Pose {
                        kind,
                        row: 0,
                        step_end: None,
                        ending: None,
                        clip: PoseClip::default(),
                    });
                } else if let Some((node, length)) = load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    animation,
                ) {
                    let repeat = looping(animation);
                    let play = transitions.play(&mut player, node, start_blend(kind));
                    if repeat {
                        play.repeat();
                    }
                    // A one-shot's holder is placed by its partner as the clip begins (sub-action 51's 0x007A7290, its
                    // effect's int 3 and flag 0 both 0; DAOLib dev/ANIMATION.md, "Sync abilities"): turned to its partner
                    // (0x00695750 → MovementController::SetDesiredFacing 0x00A638B0). Its place is only stored: 0x00695720
                    // writes the root-motion object's target (AnimBase+0x80, +0x50) and warp flag (+0x68), which its
                    // update 0x00A65ED0 (from CCCreature 0x006A3150) uses only for a clip holding a gob track (field
                    // 4008, 0x00A38F20) or with byte +0x6A set (death, a swing's lunge). No knockdown or deathblow clip has
                    // one (#298, %TEMP%\pa2-root-motion-master.md), so the holder is not moved: sliding it carried
                    // victims through walls and below floors. INFERRED (#169): another sync victim's clip with field
                    // 4008 is not looked for; none is moved.
                    let placed = if repeat {
                        None
                    } else {
                        world
                            .0
                            .get(object.0)
                            .and_then(|o| o.effects.iter().find(|e| e.kind == kind && !e.invalid))
                            .and_then(|e| paragon_script::sync::placement(&world.0, &data, object.0, e))
                    };
                    if let Some(facing) = placed.and_then(|p| p.facing) {
                        walker.facing = facing.to_radians();
                        at.rotation = Quat::from_rotation_z(walker.facing);
                    }
                    performer.pose = Some(Pose {
                        kind,
                        row: animation,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: PoseClip::new(&install.0, tree, animation, length, repeat, now),
                    });
                    debug!(
                        "{now:.2} s: object {} shows effect {kind}: row {animation} ({length:.2} s)",
                        object.0
                    );
                }
            }
            // The effect is gone while a one-shot's step plays: the step plays out first (sub-action 51 plays the knockdown's
            // fall, 148, for its whole 1,367 ms however short the script's RandomFloat made the effect; DAOLib 9d2d229,
            // ANIMATION.md "The knockdown's own duration is the script's"), the creature held meanwhile.
            (None, Some((kind, _, Some(end), None))) if kind != EFFECT_PARALYZE && now < end => {}
            // The effect is gone: the paralysis resumes; a clip's TransitionTo, once more past a loop, plays out.
            (None, Some((kind, row, _, None))) => {
                if kind == EFFECT_PARALYZE {
                    // Slot 0x4C(0), the animation resumed (0x007AB62D); the 32 ends on the next tick (`end_execute_effect`).
                    player.resume_all();
                    performer.pose = None;
                    continue;
                }
                let mut end = transition(row);
                if end != 0 && looping(end) {
                    end = transition(end);
                }
                if end == 0 {
                    end = PAUSE_ROW;
                }
                let made = if looping(end) {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        end,
                    )
                };
                if let Some((node, length)) = made {
                    transitions.play(&mut player, node, TRANSITION_BLEND);
                    performer.pose = Some(Pose {
                        kind,
                        row: end,
                        step_end: None,
                        ending: Some(now + length),
                        clip: PoseClip::new(&install.0, tree, end, length, false, now),
                    });
                    debug!("{now:.2} s: object {} gets up: row {end} ({length:.2} s)", object.0);
                } else {
                    // A loop's end: a crossfade over 20% of the pause clip's length (blend -2.0, `0x00694FE0`).
                    let fade = performer
                        .clips
                        .get(&PAUSE_ROW)
                        .map_or(BLEND, |&(_, length)| Duration::from_secs_f32((length * 0.2).max(0.05)));
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, fade).repeat();
                    performer.pose = None;
                }
            }
            (None, Some((_, _, _, Some(done)))) => {
                if now >= done {
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, TRANSITION_BLEND).repeat();
                    performer.pose = None;
                }
            }
            (None, None) => {}
        }
        // A clip begun this tick raises its impacts at 0 s at once (Werewolf A's Overwhelm has one at 0.00 s).
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        // Sub-action 51 answers 1 with no effect left to show and its end clip played (0x007AB5D8-0x007AB7F0: no type
        // shown, or 0x007A5E80's step out, or a loop's end crossfaded at once); the command, with no sub-action left, ends
        // in success at the next step (StepCommands' head, `end_finished_commands`).
        if performer.pose.is_none() {
            performer.borrowed = None;
            performer.borrowed_clips.clear();
        }
        if performer.pose.is_none() && !shows_an_effect(&world.0, object.0, &data) {
            end_execute_effect(&mut world.0, object.0, now, &mut trace_lines);
        }
    }
    // A creature with no body to pose shows nothing: its 32 ends once no effect is left to show.
    let bodiless: Vec<u32> = world
        .0
        .ids()
        .into_iter()
        .filter(|&o| !bodied.contains(&o) && !world.0.creature_dead(o))
        .collect();
    for o in bodiless {
        if start_execute_effect(&mut world.0, o, &data) {
            trace_lines.push(format!("{now:.2} s: object {o} begins command 32"));
        }
        if executing_effect(&world.0, o) && !shows_an_effect(&world.0, o, &data) {
            end_execute_effect(&mut world.0, o, now, &mut trace_lines);
        }
    }
}

/// Whether sub-action 51 still has an effect to show (0x004621C0's top, compared at 0x007AACB7): any valid effect with an
/// animation priority above 0, the deaths too, which `die` draws rather than the pose (a feign death holds its 32).
fn shows_an_effect(world: &paragon_script::World, object: u32, data: &dyn paragon_script::Data) -> bool {
    world
        .get(object)
        .is_some_and(|o| paragon_script::top_animation_effect(Some(data), o).is_some())
}

/// Whether the creature's command under way is ExecuteEffect (32), its sub-action 51 still on the list (a finished 32
/// waits for its next step's end: `World::under_way`).
fn executing_effect(world: &paragon_script::World, object: u32) -> bool {
    world
        .under_way(object)
        .is_some_and(|c| c.kind == paragon_script::EXECUTE_EFFECT)
}

/// A creature's update and step for its 32: `CCCreature::Update` (0x006BE6FF-0x006BE720) queues one for a standing top
/// effect where it has none (`paragon_script::update_execute_effect`; not for a creature whose update is held, a
/// conversation's or a cut's, nor an inactive one, whose update is taken not to run [I]); then a 32 first in a queue with
/// nothing under way is begun, as `CCObject::StepCommands` (0x0073D320) begins the next command, where `carry_out` has not
/// (a creature it passed by this frame). Whether it began one.
fn start_execute_effect(world: &mut paragon_script::World, object: u32, data: &dyn paragon_script::Data) -> bool {
    let updated = world.get(object).is_some_and(|o| o.active) && !world.update_held(object);
    if updated {
        paragon_script::update_execute_effect(world, Some(data), object);
    }
    let next = world
        .get(object)
        .filter(|o| o.current.is_none())
        .and_then(|o| o.commands.front())
        .is_some_and(|c| c.kind == paragon_script::EXECUTE_EFFECT);
    if next {
        world.start_next(object);
    }
    next
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`World::complete`; `Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900: its COMMAND_COMPLETE
/// and the cast record's reset, 0x00695420, in the world's end).
fn end_execute_effect(world: &mut paragon_script::World, object: u32, now: f32, trace: &mut ScriptTrace) {
    if !executing_effect(world, object) {
        return;
    }
    world.complete(object, SUCCESSFUL);
    trace.push(format!("{now:.2} s: object {object} finishes command 32"));
}

/// A creature made active with an animation (SetObjectActive's nAnimation: the wisps' 1, the rage demon's 648 by
/// WR_SetObjectActive where apr_base BHasAppearAnim says so) plays its clip at once, as the engine's slot 44 does with an
/// instant blend (0x006618B0; DAOLib PARTY.md:16). The script world has queued the static Wait that holds the creature for
/// 80 % of the clip, and a Wait plays nothing over it.
#[allow(clippy::type_complexity)]
fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    if world.0.appear_clips.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.appear_clips);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some(&(_, row)) = asked.iter().rev().find(|(o, _)| *o == object.0) else {
            continue;
        };
        if let Some((node, length)) = load_row(
            &install.0,
            &mut graphs,
            &mut clip_assets,
            graph,
            rest,
            tree,
            &mut performer,
            row,
        ) {
            transitions.play(&mut player, node, Duration::ZERO);
            debug!("object {} appears: row {row} ({length:.2} s)", object.0);
        }
    }
}

/// A row of the animation tables played on a creature outside its commands, through its slot 44 (0x006AA7E0, then
/// 0x0069B3D0) as a conversation's line with no cut asks it: ShowLine (0x0068E250, at 0x0068E973) plays the line's
/// ConversationLineAnimation at speed 1.0 with the blend code -2.0, a fade over a fifth of the clip's length, and the reply
/// taken after a line marked RevertAnim (0x0068D8F0, at 0x0068D98C) plays row 1, the pause, the same way (lib-agent-2,
/// DAOLib dev/ANIMATION.md, "Conversation gestures on a line with no cut"). No command is queued: nothing ends it but
/// the next clip. The same clip again does nothing.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRow {
    pub object: u32,
    pub row: i32,
}

/// The animation tables' Type of a one-shot row (anim_base: the gestures 808 to 814, 823 to 843; the talk loops are 5).
const ROW_TYPE_ONE_SHOT: i32 = 4;

/// The rows asked by `PlayRow` played, and a one-shot of them, done, handed to its TransitionTo as the animation set's Done
/// does (0x00696C50, at 3.0: `TRANSITION_BLEND`): a gesture back to the pause, an enter clip on to its loop (800 to 802).
/// A row of Type 4 is a one-shot, any other loops (inferred from the rows: the talk loops are 5, and the trees' nodes'
/// Flags agree, lib-agent-2).
#[allow(clippy::type_complexity)]
fn play_rows(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    mut asked: MessageReader<PlayRow>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    use paragon_script::Data;
    let asked: Vec<PlayRow> = asked.read().copied().collect();
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let (row, blend) = match asked.iter().rev().find(|a| a.object == object.0) {
            Some(a) => (a.row, None),
            None => match performer.gesture {
                Some((end, node, next)) if now >= end => {
                    performer.gesture = None;
                    if transitions.get_main_animation() != Some(node) || world.0.creature_dead(object.0) {
                        continue;
                    }
                    (next, Some(TRANSITION_BLEND))
                }
                _ => continue,
            },
        };
        let (node, length) = if row == 1 {
            let length = install
                .0
                .anim_clip(tree.appearance, tree.gender, 1)
                .and_then(|f| crate::creature::anim::read_clip(&install.0, &f).ok())
                .map_or(0.0, |c| c.length);
            (performer.pause, length)
        } else {
            match load_row(
                &install.0,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                tree,
                &mut performer,
                row,
            ) {
                Some(found) => found,
                None => continue,
            }
        };
        if transitions.get_main_animation() == Some(node) {
            continue;
        }
        let blend = blend.unwrap_or(Duration::from_secs_f32(0.2 * length));
        let one_shot = row != 1 && data.m2da_int(TABLE_ANIMATIONS, "Type", row, "") == Some(ROW_TYPE_ONE_SHOT);
        let playing = transitions.play(&mut player, node, blend);
        if one_shot {
            let next = data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(1);
            performer.gesture = Some((now + length, node, if next > 0 { next } else { 1 }));
        } else {
            playing.repeat();
            performer.gesture = None;
        }
        performer.stopping = None;
        debug!("object {} plays row {row} ({length:.2} s)", object.0);
    }
}

/// The pause's twitches, anim_base rows 640 to 644 (pausetwitch_v1 to v5): one-shot clips the engine
/// picks among at random, not the trees.
pub const TWITCHES: [i32; 5] = [640, 641, 642, 643, 644];

/// The engine's idle twitch (lib-agent-2, animidle 1.2: CCCreature's idle update, 0x006AB6E0): a
/// creature out of combat with its weapons sheathed, standing in its pause with no command, plays
/// one of the twitches, row 640 + rand() % 5, when a countdown ends (a party member's 12 s and up to
/// 6 s more, others' 10 s and up to half again), and the pause comes back over the last 0.4 s of the
/// clip. Not yet: a hostile's 6 s.
///
/// The same countdown's end first brings the weapons back to the creature's WeaponsDrawn, the area instance's (0x006A8580(0,
/// 0), read 2026-10-23 in Ghidra): drawn otherwise, a Sheathing is queued at the back, a draw (int 0 = 1) where WeaponsDrawn says so,
/// else the toggle (2), with no delay, and no twitch is played; so a sheathe lost after a fight (the queue cleared, a click)
/// comes once the creature stands idle. Only a sheathed creature twitches (0x007C34C0).
fn idle_twitch(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut crate::world::level::Walker,
    )>,
) {
    let now = creature_clock(&world);
    let party = paragon_script::members_in_order(&world.0);
    for (object, mut performer, mut player, mut transitions, mut walker) in &mut creatures {
        // A run's start clip over: the cycle takes up (a move cancelled meanwhile has its pause
        // from the command's end).
        if let Some((_, end)) = walker.start
            && now >= end
        {
            walker.start = None;
            if performer.moving
                && let Some((cycle, rate)) = performer.cycle(walker.running)
            {
                transitions
                    .play(&mut player, cycle, MOVE_BLEND)
                    .repeat()
                    .set_speed(rate)
                    // Without the events between (a cycle still fading out may stand later than the offset: seeking it
                    // back with seek_to panicked bevy_animation's event step).
                    .set_seek_time(walker.start_offset);
            }
        }
        // A one-shot's end hands back to the pause (the animation set's Done, 0x00696C50, at 3.0: the game's Pause after a
        // cast's end comes 0.8 s after Cast Direct end 290 while the caster's AI Wait runs, Eluvian's animation.played).
        if let Some((back, clip, blend)) = performer.stopping
            && now >= back
        {
            performer.stopping = None;
            if transitions.get_main_animation() == Some(clip) && !world.0.creature_dead(object.0) {
                let pause = performer.pause;
                transitions.play(&mut player, pause, blend).repeat();
            }
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        let standing = !world.0.creature_dead(object.0)
            && o.current.is_none()
            && o.commands.is_empty()
            && !world.0.update_held(object.0)
            && !performer.moving
            && performer.until.is_none()
            && performer.attack.is_none()
            && performer.animation.is_none()
            // Out of combat by the combat state (0x006A2580), not by the stance: a drawn creature keeps the combat trees.
            && o.state.get("combat_state").copied().unwrap_or(0) != 1
            && performer.start_at.is_none()
            && performer.searching.is_none();
        let drawn = o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0;
        let template_drawn = o.state.get("weapons_drawn").copied().unwrap_or(0) != 0;
        if !standing {
            performer.twitching = None;
            performer.twitch_next = 0.0;
            continue;
        }
        if performer.stopping.is_some() {
            continue;
        }
        if let Some(back) = performer.twitching {
            if now >= back {
                performer.twitching = None;
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
            continue;
        }
        // Only in its pause: the idle update returns early unless its current base animation is row 1
        // (0x006956B0 == 1, animidle 1.2). A loop a PlayAnimation left going (COMMAND_LOOPING: Lily's
        // prayer, 652) is not the pause, and stays.
        if transitions.get_main_animation() != Some(performer.pause) {
            performer.twitch_next = 0.0;
            continue;
        }
        if performer.twitch_next == 0.0 {
            let base = if party.contains(&object.0) { 12.0 } else { 10.0 };
            let more = if party.contains(&object.0) { 6.0 } else { base * 0.5 };
            let r = (performer.random() % 1000) as f32 / 1000.0;
            performer.twitch_next = now + base + more * r;
            continue;
        }
        if now < performer.twitch_next {
            continue;
        }
        performer.twitch_next = 0.0;
        if drawn != template_drawn {
            world.0.add_command(
                object.0,
                CommandData {
                    kind: SHEATHING,
                    ints: vec![if template_drawn { 1 } else { 2 }, 0],
                    ..CommandData::default()
                },
            );
            continue;
        }
        if drawn {
            continue;
        }
        let row = TWITCHES[(performer.random() % 5) as usize];
        if let Some(&(node, seconds)) = performer.clips.get(&row) {
            transitions.play(&mut player, node, BLEND);
            performer.twitching = Some(now + (seconds - BLEND.as_secs_f32()).max(0.1));
        }
    }
}

/// A stance's idle, its move cycle at its rate, and the move's ground speed and its cycle's; and
/// its run's (#34; combat's is its run again, the combat trees having one cycle).
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pause: AnimationNodeIndex,
    pub walk: Option<(AnimationNodeIndex, f32)>,
    pub speed: f32,
    pub clip_speed: f32,
    pub run: Option<(AnimationNodeIndex, f32)>,
    pub run_speed: f32,
    pub run_clip_speed: f32,
}

/// #34, #277: flag 1 (run) of the sub-action a command walks by, as each command's start sets it (read 2026-10-25):
/// - a move to a location (sub-action 14 on a copy of the command's data), to an object (0x00746F00, sub-action 4 or 15
///   on a copy) and to several places (sub-action 52 on a copy, 0x007457C0): the command's flag 1, the script's bRun
///   (CommandMoveToLocation's int 0 holds it too, Paragon's own), the follow's always 1 (DAOLib dev/PARTY.md:344);
/// - an attack (`Commands::AttackStep` 0x00742FD0): 1 for the melee approach (sub-action 4); the ranged one (15) sets
///   none, which the attack's approach gives itself, so this is the melee's;
/// - an ability (0x00743F50): 1 for each approach, 4, 14 and 15;
/// - a use (`Commands::UseObjectStart` 0x00745920, sub-action 4) and a conversation (0x007452A0, sub-action 15 or 14): 1;
/// - an interaction's reposition (0x00743690, sub-action 15 or 14) sets none, and nothing else walks.
fn run_flag(command: &CommandData) -> bool {
    match command.kind {
        MOVE_TO_LOCATION => command.flag(paragon_script::FLAG_RUN) || command.ints.first().is_some_and(|r| *r != 0),
        MOVE_TO_OBJECT | MOVE_TO_POINTS => command.flag(paragon_script::FLAG_RUN),
        ATTACK | USE_ABILITY | USE_OBJECT | START_CONVERSATION => true,
        _ => false,
    }
}

/// #277: whether a walk runs, as the move update decides it when it starts the walk on a new path
/// (`CSSubActionHandler::MoveUpdate` 0x007A9130, at 0x007A9370..0x007A93D0): `SetMoving(run)` (0x00A639C0: movement
/// state 2, run, else 1, walk) with run = (the sub-action's flag 1, or the creature's combat state, the first dword of
/// its combat data +0xC60, non-zero) and its byte +0xB25 clear and the path long ([`long_way`] with 2.0). In combat the
/// speed is the combat one whichever (`Mover::GetSpeed` 0x00A63120 takes Game_CbtSpeed for states 1 and 2 once the
/// combat trees are on, 0x00A631D0 from 0x006A7F30), which the stance's walk and run both are here.
/// Byte +0xB25 is the controller's +0xF5, written only by its constructor, so it never blocks a run (DAOLib dc0d73b).
fn runs(flag: bool, fighting: bool, path: &[Vec3]) -> bool {
    (flag || fighting) && long_way(path, 2.0)
}

/// The walk-or-run length test, 0x00A62E00(limit) (the creature's MovementPath at [creature+0xA40], ID 33580; DAOLib PATHFINDING.md), on a path whose first point is where
/// the walk starts (INFERRED: the engine's path holds its start as Paragon's does, `walker.next` being 1): 5 points or
/// more is long; under 2 is not; else the start (MovementPath +0x60, `SetStart` 0x00A62990) more
/// than `limit` from the goal (+0x30, `SetGoal` 0x00A629C0) on the ground, or the squares of the legs' ground lengths
/// summed past limit squared (sic: the squares summed, 0x00A62EA8..0x00A62F16), each leg added and tested in turn.
fn long_way(path: &[Vec3], limit: f32) -> bool {
    let n = path.len();
    if n >= 5 {
        return true;
    }
    if n < 2 {
        return false;
    }
    let limit = limit * limit;
    if path[0].truncate().distance_squared(path[n - 1].truncate()) > limit {
        return true;
    }
    let mut sum = 0.0;
    for leg in path.windows(2) {
        sum += leg[0].truncate().distance_squared(leg[1].truncate());
        if sum > limit {
            return true;
        }
    }
    false
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips,
            borrowed: None,
            borrowed_clips: HashMap::default(),
            walk: None,
            until: None,
            animation: None,
            moving: false,
            attack: None,
            using: None,
            deadline: None,
            talking: None,
            drawn: false,
            goal: None,
            run: None,
            start_at: None,
            searching: None,
            stall: paragon_script::Stall::default(),
            blocked: paragon_script::in_way::Blocked::Clear,
            held: None,
            exploring: None,
            fighting: None,
            in_combat: false,
            stance_wanted: false,
            stance_known: false,
            combat_seen: false,
            twitch_next: 0.0,
            twitching: None,
            rng: 0x9E37_79B9,
            events: HashMap::default(),
            swing_events: HashMap::default(),
            cast_events: HashMap::default(),
            dual_wield: false,
            last_swing: None,
            flinch: None,
            upper: None,
            drawing: None,
            deferred: None,
            stop_events: Vec::new(),
            offsets: HashMap::default(),
            run_length: 0.0,
            stopping: None,
            evade_for: None,
            wield: 1,
            pose: None,
            blow: None,
            gesture: None,
        }
    }

    /// A figure drawn again (the hero's shape changed, `level::redraw_hero`): the new figure's clips, cycles, stances and
    /// their events taken, everything the creature is doing kept (its commands' state, its pose, its draw), which
    /// names animations by row. The clips playing on the old graph (the flinch, the upper body's, a stop handing back to the pause) are dropped with it.
    pub fn refigure(&mut self, figure: Performer) {
        self.pause = figure.pause;
        self.clips = figure.clips;
        self.walk = figure.walk;
        self.run = figure.run;
        self.exploring = figure.exploring;
        self.fighting = figure.fighting;
        self.events = figure.events;
        self.swing_events = figure.swing_events;
        self.cast_events = figure.cast_events;
        self.dual_wield = figure.dual_wield;
        self.stop_events = figure.stop_events;
        self.offsets = figure.offsets;
        self.run_length = figure.run_length;
        self.wield = figure.wield;
        self.flinch = None;
        self.upper = None;
        self.stopping = None;
    }

    /// The next of a small generator (xorshift), for the picks the engine makes with rand().
    fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    /// The row of a swing's clip (the engine's picker, 0x00A3AFE0, lib-agent-2 anim2-hits): of the
    /// rows of its result that fit the hands that landed (`mask`: 1 the main hand's, 2 the off hand's,
    /// 3 both), at random, never the one it last swung for the same key (with more than two, nor the one
    /// before it). The pool is the table's, whatever clips the creature has: a row it has no clip for plays Attack v1
    /// (`0x006A41A0`'s fallback to row 107, DAOLib dev/ANIMATION.md), so the rage demon, with no v5, swings v1 for two picks in six.
    fn pick_swing(&mut self, missed: bool, mask: u8) -> i32 {
        let pool: Vec<i32> = if missed { &MISS_ROWS[..] } else { &HIT_ROWS[..] }
            .iter()
            .filter(|(_, wield)| wield & mask != 0)
            .map(|(row, _)| *row)
            .collect();
        let n = pool.len();
        if n <= 1 {
            return pool.first().copied().unwrap_or(ATTACK_SWING);
        }
        let index = match self.last_swing {
            Some((m, k, last)) if m == missed && k == mask => {
                if n == 2 {
                    (last + 1) % 2
                } else {
                    (last + 1 + self.random() as usize % (n - 2)) % n
                }
            }
            _ => self.random() as usize % n,
        };
        self.last_swing = Some((missed, mask, index));
        pool[index]
    }

    /// The stop clip a run ends in, on the foot the run cycle's last event named (animmove: the
    /// cycle's MvmtSetTransition events pick `runpausefl` or `runpausefr` as the foot that is down;
    /// rows 74 and 75 of movement.anb), its node and seconds; none outside the non-combat trees.
    fn stop_clip(&self, player: &AnimationPlayer) -> Option<(AnimationNodeIndex, f32)> {
        if self.in_combat || self.stop_events.is_empty() || self.run_length <= 0.0 {
            return None;
        }
        let (run, _) = self.run?;
        let phase = player.animation(run)?.seek_time() % self.run_length;
        let left = self
            .stop_events
            .iter()
            .rev()
            .find(|e| e.0 <= phase)
            .or(self.stop_events.last())?
            .1;
        self.clips.get(&if left { 74 } else { 75 }).copied()
    }

    /// A move's start (animmove, mode 4, and anim2-move): a run begun standing, out of combat, plays a
    /// start clip and the cycle follows when it ends (`idle_twitch`'s hand-over): `pauserunf` (anim_base
    /// 84) for a way within 45 degrees of the facing, the 90 degree starts (91 right, 92 left) up to
    /// 157.5, the 180 degree ones (87, 88) beyond; the cycle then takes up at the offset the start's
    /// MvmtSetOffset gives. A walk has no start clip (85 has no node): the cycle plays at once.
    fn begin_move(
        &self,
        walker: &mut crate::world::level::Walker,
        player: &mut AnimationPlayer,
        transitions: &mut AnimationTransitions,
        now: f32,
        way: Option<Vec2>,
    ) {
        let Some((cycle, rate)) = self.cycle(walker.running) else {
            return;
        };
        if walker.running && walker.speed < 0.01 && !self.in_combat {
            let angle = way.filter(|w| w.length_squared() > 1e-6).map_or(0.0, |w| {
                let to = f32::atan2(-w.x, w.y);
                (to - walker.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
            });
            let degrees = angle.abs().to_degrees();
            let left = angle > 0.0;
            let row = if degrees < 45.0 {
                84
            } else if degrees < 157.5 {
                if left { 92 } else { 91 }
            } else if left {
                88
            } else {
                87
            };
            if let Some(&(node, seconds)) = self.clips.get(&row) {
                transitions.play(player, node, MOVE_BLEND);
                walker.start = Some((node, now + seconds));
                walker.start_offset = self.offsets.get(&row).copied().unwrap_or(0.0);
                walker.hold_until = now + seconds + 0.06;
                return;
            }
        }
        transitions.play(player, cycle, MOVE_BLEND).repeat().set_speed(rate);
    }

    /// #34: the cycle a move plays, its run's where it runs and has one.
    fn cycle(&self, running: bool) -> Option<(AnimationNodeIndex, f32)> {
        if running { self.run.or(self.walk) } else { self.walk }
    }
}

/// The blend from one animation into the next: a play call's rate in weight a second, so a fade
/// lasts 1 / rate, and the commands' default rate is 2.5, 0.4 s (lib-agent-2, animfade: sub-action 37
/// at 0x007A4558; the .tbi's per-pair Bezier curves, 0.43 to 0.6 s over seven pairs, are not
/// played yet).
const BLEND: Duration = Duration::from_millis(400);

/// A clip's TransitionTo when it is done (the animation set's Done handler, 0x00696C50): blend 3.0, 1/3 s. Seen in play
/// (Eluvian's animation.played): Aim 249 -> Aim Loop 242, Fire 243 -> Withdraw 248 -> Pause 1, Cast Direct 246 -> Cast
/// Direct end 290 -> Pause, the knockdown's 148 -> 151 -> 152 -> Pause, every one at 3.0 where the commands' own plays are
/// at 2.5.
const TRANSITION_BLEND: Duration = Duration::from_nanos(333_333_333);

/// The movement tree's blend (rate 4.0, 0.25 s: animmove, MovementAnimController's [+0x50]), for its
/// cycles and the pause it goes back to.
const MOVE_BLEND: Duration = Duration::from_millis(250);

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptWorld>()
            .init_resource::<ScriptCache>()
            .init_resource::<ScriptTrace>()
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<PlayRow>()
            .add_systems(
                Update,
                (
                    graphics_detail,
                    ambient_continue,
                    run_scripts,
                    use_abilities,
                    fetch_clips,
                    carry_out,
                    evade,
                    effect_poses,
                    appear_clips,
                    play_rows,
                    deathblow,
                    die,
                    places_to_world,
                    crate::movement::creature_stamps::sync,
                    crate::save::savegame::end_loading,
                    validate_attack_targets,
                    crate::save::capture::autosave,
                )
                    .chain(),
            )
            .add_systems(Update, mark_named_nodes.before(places_to_world))
            .add_systems(
                Update,
                (
                    test_move,
                    new_game,
                    show_active,
                    stance,
                    idle_twitch,
                    move_weapons,
                    additive_animations,
                    trace_clips.run_if(|| std::env::var_os("PARAGON_ANIM_TRACE").is_some()),
                    fade_corpses,
                    tutorial_pause,
                    load_step_pause,
                    lod_bands,
                    #[cfg(feature = "gui")]
                    tutorial_option,
                ),
            );
    }
}

/// The LodManager's band pass (0x006184E0, tick 0x00619060; DAOLib dev/PARTY.md:529 on), every 1/3 s of game time
/// (0x00B03C10): each creature's 3-D distance from the camera's point to its model, where it is drawn (another area or no model counts
/// 1000; 0x006170F0), the point the area's layout keeps (`[area +0x658]+0x550`, 0x006170B0): a cutscene's camera
/// (0x0068D787, DAOLib dev/CUTSCENES.md), and in play the explore camera's focus, not its eye (seen in play,
/// 2026-10-23, Eluvian's frame capture in the camp: in the tactical view Bodahn, 2 m from the hero and 19 m from the
/// eye, kept his level 0 models, and Shale, 13 m from the panned focus and 6 m from the hero, had his level 2 head;
/// the writer in explore is not read [I]), the band of it (`paragon_script::band_of`: 10 and 29 m, a cutscene 19 and 39), stored on the
/// creature; a change runs UpdateAILevel at once (`set_band`), and the band is the level of detail its models are drawn
/// at (model_lod.rs). The distance (0x006170F0, read 2026-10-23) is x1.5 for a creature under 0.7 of a man's size and
/// x0.5 over 2, the size sqrt((2 PerSpace)^2 + Height^2) of its apr_base row (Height_F for a woman: CAppearance
/// 0x00748A40 and 0x007484A0, by the columns' hashes) over 1.8848; x1.2 for a dead creature that is not the party's.
/// In explore (game mode 0) a creature of LOD class 0, a party member (CCObject +0x240: 2 at construction, 0 when added
/// to the party, 0x00637560, or made a non-party follower, ForScript_AddNonPartyFollower 0x006342E0; 1 when removed,
/// 0x006377E0, or its appearance set, CCCreature::SetAppearance; the active party taken for the class 0 here, a
/// non-party follower not yet [I]), within
/// band 2's outer edge is band 0 whatever its distance (0x00618A90). Not modelled: the x0.5 for an object whose slot
/// 0x24 gives +0x638 = 1 [I for its meaning]; the bands' cost cap.
fn lod_bands(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    game_camera: Option<Res<crate::input::camera::GameCamera>>,
    cameras: Query<&Transform, With<crate::render::render_path::PathCamera>>,
    figures: Query<(&ScriptObject, Option<&crate::world::level::ClipTree>, &Transform)>,
    mut since: Local<f32>,
    mut sizes: Local<HashMap<(i32, i32), f32>>,
) {
    *since += time.delta_secs();
    if *since < paragon_script::BAND_PERIOD {
        return;
    }
    *since = 0.0;
    let Ok(camera) = cameras.single() else { return };
    let cutscene = world.0.interface.game_mode == 5;
    let eye = match game_camera.as_ref().and_then(|c| c.eye_and_focus()) {
        Some((_, focus)) if !cutscene => focus,
        _ => crate::audio::mixer::to_game(camera.translation),
    };
    let explore = world.0.interface.game_mode == 0;
    let area = world.0.get(paragon_script::controlled(&world.0)).map(|c| c.area);
    // Each drawn creature's look and its model's place: where it is drawn, which a cut moves while the object's own
    // position stays where the cut found it (#345: Gorim, his object 10 m off at the conversation's start, drew his level
    // 2 armour in close shots).
    let shown: HashMap<u32, (Option<(i32, i32)>, Vec3)> = figures
        .iter()
        .map(|(o, tree, at)| (o.0, (tree.map(|t| (t.appearance, t.gender)), at.translation)))
        .collect();
    let party = paragon_script::party_members(&world.0);
    for id in world.0.ids() {
        let Some(o) = world
            .0
            .get(id)
            .filter(|o| o.kind == paragon_script::ObjectType::Creature)
        else {
            continue;
        };
        let mut distance = match shown.get(&id) {
            Some((look, model)) if Some(o.area) == area => {
                let d = eye.distance(*model);
                let size = (*look).map_or(0.0, |(appearance, gender)| {
                    *sizes
                        .entry((appearance, gender))
                        .or_insert_with(|| crate::world::level::appearance_size(&install.0, appearance, gender))
                });
                d * size_factor(size)
            }
            _ => 1000.0,
        };
        if world.0.creature_dead(id) && !paragon_script::party_pool(&world.0).contains(&id) && id != world.0.hero() {
            distance *= 1.2;
        }
        let band = if explore && party.contains(&id) && distance <= 29.5 {
            0
        } else {
            paragon_script::band_of(distance, paragon_script::band(&world.0, id), cutscene)
        };
        paragon_script::set_band(&mut world.0, id, Some(band));
    }
}

/// The band distance's factor for a creature's size over a man's (0x006170F0: [0x00C33B10] = 1.8848, DAOLib dev/
/// PARTY.md): x1.5 under 0.7, x0.5 over 2, none for no size.
fn size_factor(size: f32) -> f32 {
    if size <= 1e-6 {
        return 1.0;
    }
    let ratio = size / 1.8848;
    if ratio < 0.7 {
        1.5
    } else if ratio > 2.0 {
        0.5
    } else {
        1.0
    }
}

/// The pause the area load's step 7 asks for (`World::load_step_pause`, 0x006C91A0..0x006C9247): paused while the load holds
/// on the world map's movie, let go as the load goes on to its POSTLOADEXIT, whoever paused (`CClientExoApp::SetPaused`
/// 0x005D6740 keeps one flag). Without it a travel's pause, taken when the map came up and kept through the load the map
/// was the screen of, outlived the journey.
fn load_step_pause(mut world: ResMut<ScriptWorld>, mut time: ResMut<Time<Virtual>>) {
    match world.0.interface.world_map.step_pause.take() {
        Some(true) if !time.is_paused() => time.pause(),
        Some(false) if time.is_paused() => {
            info!("area load: step 7 lets the pause go");
            time.unpause();
        }
        _ => {}
    }
}

/// The game is paused while the tutorials' control says it is (`TutorialControl::paused`, set by a tutorial that allows pausing
/// and let go when the list empties), as Paragon pauses for a screen (gui.rs `screen_pause`): the game's clock stops.
fn tutorial_pause(world: Res<ScriptWorld>, mut time: ResMut<Time<Virtual>>, mut ours: Local<bool>) {
    let paused = world.0.interface.tutorials.paused;
    if paused && !*ours && !time.is_paused() {
        time.pause();
        *ours = true;
    } else if !paused && *ours {
        time.unpause();
        *ours = false;
    }
}

/// The client option `ShowTutorials` (DragonAge.ini [GameOptions], gui_options.rs's `apply` loads the options) handed to the
/// tutorials' control; on until the options are loaded, as the game starts. Without the interface (PARAGON_GUI=off) there is no
/// tree, and the option stays on.
#[cfg(feature = "gui")]
fn tutorial_option(tree: Option<Res<crate::ui::gui::SharedTree>>, mut world: ResMut<ScriptWorld>) {
    let Some(tree) = tree else { return };
    let t = tree.0.lock().unwrap();
    if t.options.loaded() {
        let show = t.options.number("GameOptions.ShowTutorials") != 0.0;
        if world.0.interface.tutorials.show != show {
            world.0.interface.tutorials.show = show;
        }
    }
}

/// A figure's mesh while its corpse fades (`fade_corpses`): its enhanced material made its own.
#[derive(Component)]
pub(crate) struct Fading;

/// A decaying corpse's fade (decay.rs, the creature's alpha at +0x190, 1 to 0 over its last 2 s): drawn as the game's
/// mml_fOpacityMultiplier over its character materials, which blend while it is below 1 (the corpse is destroyed when
/// the fade ends, so nothing is put back). The vanilla path's character materials are the figure's own (level.rs makes
/// one per part); the enhanced path's are shared by key, so a fading mesh is given its own copy first.
fn fade_corpses(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    creatures: Query<(Entity, &ScriptObject)>,
    children: Query<&Children>,
    mut meshes: Query<(&mut crate::render::render_path::PathMaterials, Has<Fading>)>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, object) in &creatures {
        let Some(alpha) = world.0.get(object.0).and_then(|o| o.creature.decay.fade) else {
            continue;
        };
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, fading)) = meshes.get_mut(part) {
                fade_part(
                    &mut commands,
                    part,
                    &mut materials,
                    fading,
                    alpha,
                    &mut characters,
                    &mut standard,
                );
            }
        }
    }
}

/// One mesh faded to `alpha`: mml_fOpacityMultiplier on its vanilla character material and the enhanced material's
/// alpha, both blended. The first fade makes the materials its own (`Fading`), as the enhanced path's are shared by key,
/// and a model drawn at run time (an arrow, arrows.rs) shares its vanilla ones with those drawn with it.
pub(crate) fn fade_part(
    commands: &mut Commands,
    part: Entity,
    materials: &mut crate::render::render_path::PathMaterials,
    fading: bool,
    alpha: f32,
    characters: &mut Assets<crate::render::material::DaoCharacter>,
    standard: &mut Assets<StandardMaterial>,
) {
    if !fading {
        if let crate::render::render_path::Vanilla::Character(handle) = &materials.vanilla
            && let Some(own) = characters.get(handle).cloned()
        {
            materials.vanilla = crate::render::render_path::Vanilla::Character(characters.add(own));
        }
        if let Some(own) = standard.get(&materials.enhanced).cloned() {
            materials.enhanced = standard.add(own);
        }
        commands.entity(part).insert(Fading);
    }
    if let crate::render::render_path::Vanilla::Character(handle) = &materials.vanilla
        && let Some(mut m) = characters.get_mut(handle)
    {
        m.params.misc.x = alpha;
        m.alpha_mode = AlphaMode::Blend;
    }
    if let Some(mut m) = standard.get_mut(&materials.enhanced) {
        m.base_color.set_alpha(alpha);
        m.alpha_mode = AlphaMode::Blend;
    }
}

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object <id>
/// <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two timelines
/// of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's row table.
fn trace_clips(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &ScriptObject, &Performer, &AnimationTransitions)>,
) {
    for (entity, object, performer, transitions) in &creatures {
        let Some(main) = transitions.get_main_animation() else {
            continue;
        };
        if last.insert(entity, main) == Some(main) {
            continue;
        }
        let row = if main == performer.pause {
            Some((1, 0.0))
        } else {
            performer
                .clips
                .iter()
                .find(|(_, (node, _))| *node == main)
                .map(|(row, (_, length))| (*row, *length))
        };
        let tag = world.0.get(object.0).map_or("", |o| o.tag.as_str());
        match row {
            Some((row, length)) => info!(
                "anim {:.2} s: object {} {tag} row {row}, {length:.2} s",
                time.elapsed_secs(),
                object.0
            ),
            None => info!(
                "anim {:.2} s: object {} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs(),
                object.0
            ),
        }
    }
}

/// Where the dispatcher finds scripts: the install's `.ncs`, decoded by core (DAOLib #166) and
/// taken by the machine, each once; one that does not read or decode is named in the log once.
struct InstallScripts<'a> {
    install: &'a daolib_sys::Index,
    cache: &'a mut HashMap<String, Option<Arc<paragon_script::Script>>>,
}

impl paragon_script::Scripts for InstallScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_script::Script>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let made = load_script(self.install, &key);
        if let Err(e) = &made {
            warn!("script {key}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.cache.insert(key, made.clone());
        made
    }
}

/// A script from the install: its instructions decoded and each taken as the machine's.
fn load_script(install: &daolib_sys::Index, name: &str) -> Result<paragon_script::Script, String> {
    let ncs = install
        .read(&format!("{name}.ncs"))
        .and_then(|b| daolib_sys::Ncs::parse(&b))
        .map_err(|e| e.to_string())?;
    if !ncs.whole {
        return Err(format!("decoded only to {}", ncs.stopped));
    }
    let code = ncs
        .code
        .iter()
        .map(|i| {
            let fields = paragon_script::Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            paragon_script::op_of(&fields)
                .map(|op| paragon_script::Instruction { offset: i.offset, op })
                .map_err(|e| format!("at 0x{:x}: {e}", i.offset))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paragon_script::Script::new(name, code))
}

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number (a
/// group's file named, the table -1, is not read yet); and the talk tables.
/// The two things a creature's appearance says about its body, which are not one:
/// - `humanoid`, what the scripts' IsHumanoid answers (`ForScript_IsHumanoid`, 0x006A25A0, DAOLib
///   dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains "combat_humanoid". It gates the
///   scripts' SetAttackDuration and SetAimLoopDuration (combat_h), the weapon style and the draw and sheathe
///   (DAOLib dev/ANIMATION.md). A genlock or a hurlock is one (ModelType H).
/// - `parts_built`, apr_base's `ModelType` starting with P: the body is assembled from parts (head, armour). Only
///   the deathblow's row filter reads it (`Appearance` of syncdeathanimations; inferred: the exe's source for that
///   column was not read).
pub(crate) fn body_states(install: &daolib_sys::Index, appearance: i32) -> [(&'static str, i32); 2] {
    let text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let humanoid = text("CombatModelTree").is_some_and(|t| t.to_ascii_lowercase().contains("combat_humanoid"));
    let parts_built = text("ModelType").is_some_and(|t| t.to_ascii_lowercase().starts_with('p'));
    [
        ("humanoid", i32::from(humanoid)),
        ("parts_built", i32::from(parts_built)),
    ]
}

pub(crate) struct InstallData<'a> {
    install: &'a daolib_sys::Index,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    /// Each table's row IDs in order, as asked for (`GetM2DARowIdFromRowIndex` walks a table
    /// index by index).
    rows: RefCell<HashMap<(i32, String), Option<Rc<[i32]>>>>,
}

/// Functions over the world with the install's data tables and no scripts: what the host's own work
/// (a save's restore) needs to ask the game's tables.
pub fn with_install_data<T>(
    world: &mut World,
    install: &daolib_sys::Index,
    call: impl FnOnce(&mut paragon_script::Functions<'_>) -> T,
) -> T {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    answer
}

/// A creature given its template's items as its spawn gives them (paragon_script's
/// give_template_items): its weapons and armour equipped, its backpack's. No script runs.
pub fn give_template_items(world: &mut World, install: &daolib_sys::Index, creature: u32, utc: &str) {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    paragon_script::give_template_items(&mut functions, creature, utc);
}

/// A placeable given its template's items as its load gives them (paragon_script's give_placeable_items).
/// No script runs.
pub fn give_placeable_items(world: &mut World, install: &daolib_sys::Index, placeable: u32, utp: &str) {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    paragon_script::give_placeable_items(&mut functions, placeable, utp);
}

/// Whether a placeable's state blocks sight (its state controller's BlockVis): none where it has no
/// controller. A door's collision follows it (0x0074D350, ground.rs).
pub(crate) fn placeable_blocks(install: &daolib_sys::Index, appearance: i32, state: i32) -> Option<bool> {
    use paragon_script::Data;
    InstallData::new(install, None)
        .placeable_state(appearance, state)
        .map(|r| r[6] != 0)
}

impl<'a> InstallData<'a> {
    pub(crate) fn new(install: &'a daolib_sys::Index, talks: Option<&'a crate::conversation::dialogue::Talks>) -> Self {
        Self {
            install,
            talks,
            rows: RefCell::default(),
        }
    }

    /// The table file GetM2DA* name when their table number is -1 (DAOLib dev/script_commands/actionsys.md: the
    /// by-name fallback is used only for -1; any other number goes to the m2da_base table and the name is ignored).
    fn file_of(file: &str) -> String {
        let name = file.to_ascii_lowercase();
        if name.ends_with(".gda") {
            name
        } else {
            format!("{name}.gda")
        }
    }

    /// A cell of a table by its m2da_base number, or, for -1, of the table file named.
    fn cell(&self, table: i32, column: &str, row: i32, file: &str) -> Option<daolib_sys::Cell> {
        if table == -1 {
            return self.install.table_cell(&Self::file_of(file), row, column).ok();
        }
        self.install.worksheet_cell(table, row, column).ok()
    }

    /// A table's row IDs, by its m2da_base number or, for -1, the file named; kept.
    fn rows_of(&self, table: i32, file: &str) -> Option<Rc<[i32]>> {
        let key = (
            table,
            if table == -1 {
                Self::file_of(file)
            } else {
                String::new()
            },
        );
        self.rows
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                if table == -1 {
                    self.install.table_rows(&Self::file_of(file)).ok().map(Rc::from)
                } else {
                    self.install.worksheet_rows(table).ok().map(Rc::from)
                }
            })
            .clone()
    }
}

impl paragon_script::Data for InstallData<'_> {
    /// The add-ins' list scripts table (`M2DA::M2DA(L"PRCSCR_")`, 0x006FBA00): every prcscr_*.gda the game has, in the
    /// order it lists them (core's SortFiles, through the shim), merged as the engine merges a table (DAOLib dev/FILES.md,
    /// "Which row"): of one ID the first file's row, a file without an ID column taking no part (0x004ECA10), the rows
    /// one vector sorted by ID. A row whose AreaListName or Script cannot be read is left out, as the walk skips a
    /// failed read (0x006FBBCC, 0x006FBC1F).
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        let mut rows: Vec<(i32, String, String)> = Vec::new();
        for file in self.install.prefix_files("prcscr_").unwrap_or_default() {
            for id in self.install.table_rows(&file).unwrap_or_default() {
                if rows.iter().any(|r| r.0 == id) {
                    continue;
                }
                let text = |column| {
                    self.install
                        .table_cell(&file, id, column)
                        .ok()
                        .and_then(|c| c.text().map(str::to_owned))
                };
                if let (Some(area), Some(script)) = (text("AreaListName"), text("Script")) {
                    rows.push((id, area, script));
                }
            }
        }
        rows.sort_by_key(|r| r.0);
        rows
    }

    /// The length of the clip an animation row plays in a creature's own tree (the exe's 0x00A5F7A0): its apr_base tree's
    /// clip for the row, as the creature plays it, read from the clip file.
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        let file = self.install.anim_clip(appearance, gender, row)?;
        crate::creature::anim::read_clip(self.install, &file)
            .ok()
            .map(|clip| clip.length)
    }

    /// Whether the module has an area of this tag (command 745's check, 0x00600A40). The engine's area map is keyed by the
    /// area's tag; here a `<tag>.are` resource stands for it, the tag taken as the resref (inferred, #169).
    fn area_known(&self, tag: &str) -> Option<bool> {
        Some(self.install.read(&format!("{tag}.are")).is_ok())
    }

    /// A placeable state controller's row: placeable_types' StateController names the table
    /// (statecnt_door, ...), read by its file as the exe reads it by name.
    ///
    /// The state's row is read whole, its columns asked by their hashes, made once: perception asks it of every door
    /// for every sight test (`blocks_sight`), the most asked of the tables (#93).
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        static COLUMNS: std::sync::LazyLock<[u32; 7]> = std::sync::LazyLock::new(|| {
            [
                "Action0",
                "Success0",
                "Success0a",
                "Action1",
                "Success1",
                "Success1a",
                "BlockVis",
            ]
            .map(daolib_sys::gda_column_hash)
        });
        let name = self.install.worksheet_cell(93, appearance, "StateController").ok()?;
        let table = format!("{}.gda", name.text()?.to_ascii_lowercase());
        let row = self.install.table_row(&table, state).ok()?;
        let cell = |at: usize| {
            row.hashed(COLUMNS[at])
                .and_then(daolib_sys::Cell::number)
                .map(|n| n as i32)
        };
        Some([
            cell(0)?,
            cell(1)?,
            cell(2)?,
            cell(3)?,
            cell(4)?,
            cell(5)?,
            cell(6).unwrap_or(0),
        ])
    }

    fn plot(&self, plot: &str) -> Option<Arc<paragon_script::PlotData>> {
        crate::plots::plot(self.install, plot)
    }

    fn addin_whole(&self, uid: &str) -> bool {
        self.install.whole(uid)
    }

    fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.line_of_sight(from, to))
    }

    fn attack_line_of_sight(&self, from: [f32; 3], to: [f32; 3], ignore: u32, feet: [f32; 3]) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.attack_sight(from, to, ignore, feet))
    }

    fn room_views(&self, world: &paragon_script::World, a: u32, b: u32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.views(world, a, b))
    }

    fn ground_height(&self, at: [f32; 3]) -> Option<f32> {
        crate::movement::ground::current().map(|g| g.height(at))
    }

    fn safe_location(
        &self,
        at: [f32; 3],
        max_radius: f32,
        probe: &paragon_script::SafeProbe,
    ) -> Option<Option<[f32; 3]>> {
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_spot(&grid, at, max_radius, true, None, probe))
    }

    fn snap_location(
        &self,
        at: [f32; 3],
        max_radius: f32,
        toward: Option<[f32; 2]>,
        probe: &paragon_script::SafeProbe,
    ) -> Option<Option<[f32; 3]>> {
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_spot(&grid, at, max_radius, false, toward.map(Vec2::from_array), probe)
        })
    }

    fn capsule_overlaps(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.overlaps_capsule(feet, radius, height, above))
    }

    fn controllers_overlap(&self, a: paragon_script::Placed, b: paragon_script::Placed) -> Option<bool> {
        Some(crate::movement::ground::controller_geometry(a).overlaps(crate::movement::ground::controller_geometry(b)))
    }

    /// apr_base's `DecayBehaviour` (0x006A3A80): 0 and 3 decay, 1 and 2 never.
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        self.install
            .table_number("apr_base.gda", appearance, "DecayBehaviour")
            .ok()
            .map(|n| n as i32)
    }

    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.cell(table, column, row, file)?.number().map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.cell(table, column, row, file)?.number().map(|n| n as f32)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.cell(table, column, row, file)?.text().map(str::to_owned)
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    /// GetTlkTableString's gender: read by no lookup. The game answers from the one list of tables, the hero's
    /// gender having ordered it (`Talks::set_female`; DAOLib dev/FILES.md "Talk tables": the argument "changed
    /// nothing"), so there is no variant of its own and the caller falls back to `string`.
    fn string_of_gender(&self, _id: i32, _gender: i32) -> Option<String> {
        None
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        i32::try_from(self.rows_of(table, file)?.len()).ok()
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.rows_of(table, file)?.get(usize::try_from(index).ok()?).copied()
    }

    /// The row is the row's ID, as `GetM2DAInt`'s is, whatever script.ldf says ("the 0 based index
    /// of the row"): the command calls the same getter of the table (its slot 10, 0x00654700 as
    /// 0x006544F0), and ai_main_h_2 asks the AI packages' tactics 1 to `GetM2DARows`.
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.install
            .worksheet_cell_hashed(table, row, column_hash as u32)
            .ok()?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        i32::try_from(self.install.worksheet_columns(table).ok()?.len()).ok()
    }

    // -- Objects' templates (paragon-script's CreateObject; added for runtime-created objects).

    /// A `.utc`'s or `.utp`'s script, VarTable, state, abilities and conversation as an area's
    /// spawn reads them (area.rs's `template_script`), with its Tag, its appearance (a creature's
    /// Appearance Data/Appearance_Type, a placeable's Appearance) and its perception range
    /// (ranges.gda's PrimaryRange at its PerceptionClass); a creature's `humanoid` and `parts_built`
    /// states as `body_states` gives a placed one's.
    fn object_template(&self, resref: &str) -> Option<paragon_script::ObjectTemplate> {
        let t = crate::world::area::template_script(self.install, resref)?;
        let bytes = self.install.read(resref).ok()?;
        let creature = resref.ends_with(".utc");
        // Each kind by core's typed view.
        let (tag, appearance) = if creature {
            let file = daolib_sys::Creature::parse(&bytes).ok()?;
            (
                file.text(daolib_sys::CreatureText::Tag),
                file.int(daolib_sys::CreatureInt::AppearanceType),
            )
        } else if resref.ends_with(".utp") {
            let file = daolib_sys::Placeable::parse(&bytes).ok()?;
            (
                file.text(daolib_sys::PlaceableText::Tag),
                file.int(daolib_sys::PlaceableInt::Appearance),
            )
        } else {
            // CreateObject's factory makes creatures and placeables only (0x006861F0).
            return None;
        };
        let appearance = appearance.map_or(0, |v| v as i32);
        let mut state = t.state;
        if creature && appearance > 0 {
            state.extend(body_states(self.install, appearance));
        }
        Some(paragon_script::ObjectTemplate {
            tag: tag.unwrap_or_default(),
            script: t.script,
            locals: t.locals,
            state,
            abilities: t.abilities,
            perception_range: t
                .perception_class
                .and_then(|c| self.install.worksheet_cell(134, c, "PrimaryRange").ok()?.number())
                .map(|r| r as f32),
            appearance,
            dialog: t.dialog,
            sound_set: t.sound_set,
        })
    }

    /// A store's `.utm`: its values and stock (area.rs reads it; paragon-script's store.rs makes the store from it).
    fn store_template(&self, resref: &str) -> Option<paragon_script::StoreTemplate> {
        crate::world::area::store_template(self.install, resref)
    }

    // -- Items' templates (paragon-script's items.rs).

    /// An item's `.uti`: its base item, material type, stack, tag, cost, flags, ability, script
    /// and VarTable (its name, a LocString, not read yet).
    fn item_template(&self, resref: &str) -> Option<paragon_script::ItemTemplate> {
        let name = format!("{resref}.uti");
        let file = self
            .install
            .read(&name)
            .and_then(|b| daolib_sys::Item::parse(&b))
            .ok()?;
        let int = |field| file.int(field).map(|v| v as i32);
        let properties: Vec<(i32, i32)> = file
            .properties()
            .into_iter()
            .filter_map(|(id, power)| Some((id? as i32, power.map_or(1, |p| p as i32))))
            .collect();
        let base_item = int(ItemInt::BaseItem).unwrap_or(0);
        let material = int(ItemInt::Material).unwrap_or(0);
        let value = item_value(
            self.install,
            int(ItemInt::Cost).unwrap_or(0),
            material,
            base_item,
            &properties,
        );
        Some(paragon_script::ItemTemplate {
            base_item,
            material,
            material_progress: int(ItemInt::MaterialProgress).unwrap_or(0),
            // No item template of the install has a StackSize: one.
            stack: 1,
            tag: file.text(ItemText::Tag).unwrap_or_default(),
            value,
            plot: int(ItemInt::Plot).unwrap_or(0) != 0,
            unique: int(ItemInt::Unique).unwrap_or(0) != 0,
            damaged: int(ItemInt::Damaged).unwrap_or(0) != 0,
            heraldry: int(ItemInt::Heraldry).unwrap_or(0),
            ability: int(ItemInt::AbilityID).unwrap_or(-1),
            script: file.text(ItemText::Script).unwrap_or_default(),
            locals: crate::world::area::template_script(self.install, &name)
                .map(|t| t.locals)
                .unwrap_or_default(),
            properties,
            crafting_recipe: int(ItemInt::CraftingRecipeID).unwrap_or(0),
        })
    }

    /// A creature's `.utc` items: each Equip_ItemList entry's slot its struct ID, its set its
    /// SetNumber; the ItemList's in the backpack. An entry's `.uti` is its TemplateResRef, else
    /// its InventoryRes.
    fn creature_items(&self, resref: &str) -> Option<paragon_script::TemplateItems> {
        let file = self
            .install
            .read(&format!("{resref}.utc"))
            .and_then(|b| daolib_sys::Creature::parse(&b))
            .ok()?;
        Some(paragon_script::TemplateItems {
            equipped: template_item_list(file.equipped()),
            backpack: template_item_list(file.carried()),
        })
    }

    /// A placeable's `.utp` items: its ItemList, read as a creature's is (the exe's one list loader,
    /// 0x00761ec0, serves both).
    fn placeable_items(&self, resref: &str) -> Vec<paragon_script::TemplateItem> {
        self.install
            .read(&format!("{resref}.utp"))
            .and_then(|b| daolib_sys::Placeable::parse(&b))
            .map(|file| template_item_list(file.items()))
            .unwrap_or_default()
    }
}

/// A creature's or placeable's list of items (`ItemList`, `Equip_ItemList`), through the typed view: each entry's `.uti`
/// its TemplateResRef (no creature or placeable template of the install has an InventoryRes); its slot its GFF3 struct
/// ID, its set its SetNumber, its StackSize, Droppable and Stealable (a placeable's entry has the schema's TemplateResRef
/// and StackSize only, and none of the install's has the others: crates/daolib-sys/tests/templates.rs).
fn template_item_list(entries: Vec<daolib_sys::ItemEntry>) -> Vec<paragon_script::TemplateItem> {
    entries
        .into_iter()
        .filter_map(|e| {
            let resref = e.template.filter(|r| !r.is_empty())?;
            Some(paragon_script::TemplateItem {
                resref: resref.to_ascii_lowercase(),
                stack: e.stack_size.map_or(1, |v| v as i32),
                slot: e.id as i32,
                set: e.set_number.map_or(-1, |v| v as i32),
                droppable: e.droppable.is_none_or(|v| v != 0),
                stealable: e.stealable.is_some_and(|v| v != 0),
            })
        })
        .collect()
}

/// script events_h's `EVENT_TYPE_AMBIENT_CONTINUE`, and sys_ambient_h's state bits.
const AMBIENT_CONTINUE: i32 = 1026;
const AMBIENT_ENABLED: i32 = 0x01;
const AMBIENT_RUNNING: i32 = 0x40;

/// Each creature's accumulator for the engine's `EVENT_TYPE_AMBIENT_CONTINUE` check, in
/// milliseconds (CCCreature +0xC84).
#[derive(Component, Default)]
pub struct AmbientClock(f32);

/// The engine's `EVENT_TYPE_AMBIENT_CONTINUE`, as lib-agent-2 read it (CCCreature::Update, the
/// event at 0x006BE68E): each creature not a follower adds the frame's milliseconds to its own
/// clock and, past 3000, starts it again and checks: its AMBIENT_SYSTEM_STATE has ENABLED (0x01)
/// and not RUNNING (0x40), and a party member is within 50 m in x and y (0x00630120, the first
/// in the party's order). Then its script runs with the event, creator and target itself, object
/// 0 that member (delivered at once in the engine; queued for now, which this frame's dispatch
/// delivers). The party is the hero, who stands where the camera is until the player is placed.
fn ambient_continue(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    mut creatures: Query<(&ScriptObject, &mut AmbientClock)>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    let hero = world.0.hero();
    // With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the
    // game's (x, -z, y)); with one, it is that creature (places_to_world).
    if player.is_empty()
        && let Some(camera) = cameras.iter().next()
    {
        let at = camera.translation();
        if let Some(h) = world.0.get_mut(hero) {
            h.position = [at.x, -at.z, at.y];
        }
    }
    let Some(party) = world.0.get(hero).map(|h| h.position) else {
        return;
    };
    // The check is CCCreature::Update's, which a held world does not run (a cutscene: World::update_held).
    if world.0.world_held() {
        return;
    }
    let dt = time.delta_secs() * 1000.0;
    for (object, mut clock) in &mut creatures {
        clock.0 += dt;
        if clock.0 <= 3000.0 {
            continue;
        }
        clock.0 = 0.0;
        let Some(o) = world.0.get(object.0) else { continue };
        let state = o.locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0);
        let near = (o.position[0] - party[0]).powi(2) + (o.position[1] - party[1]).powi(2) < 2500.0;
        if state & AMBIENT_ENABLED == 0 || state & AMBIENT_RUNNING != 0 || !near {
            continue;
        }
        let mut event = paragon_script::EventData::new(AMBIENT_CONTINUE);
        event.target = object.0;
        event.creator = object.0;
        event.objects = vec![hero];
        let at = world.0.now;
        world.0.queue(paragon_script::Queued {
            at,
            event,
            script: None,
        });
    }
}

/// The party leaves its area: the controlled creature's EXIT to the area it is in, delivered at once, before the area is
/// written (`paragon_script::controlled_exits_area`: 0x0068B050, reached from the area-list swap's first step and from a
/// transition within the list's arrival alike).
pub(crate) fn exit_area(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    let done = paragon_script::controlled_exits_area(&mut world.0, &mut scripts, Some(&data));
    for line in done.log {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran {
        let now = world.0.now;
        match result {
            Ok(()) => trace.push(format!("{now:.2} s: event {kind} to {target}: {name}")),
            Err(e) => {
                trace.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

/// The world's clock to the game's (held in a cutscene: `World::tick`), and every event due delivered.
pub(crate) fn run_scripts(
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut door_kinds: Local<HashMap<(i32, i32), Option<bool>>>,
) {
    world.0.tick(time.elapsed_secs_f64());
    // CREATURE_SPAWN_DEAD for the creatures placed or let go since the last frame (Functions::spawn_dead).
    for object in std::mem::take(&mut world.0.spawn_dead_pending) {
        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            f.spawn_dead(object)
        });
    }
    // Perception, each frame while exploring or fighting, over the places places_to_world mirrored
    // last frame: what each creature perceives, APPEAR and DISAPPEAR queued for this dispatch.
    // Line of sight is the eye-to-eye ray (0x0067C530) through the level's collision (ground.rs),
    // asked only of a hostile newcomer, after the room test (the perceiver's room sees the newcomer's, ground.rs
    // `views`, asked of every newcomer); both clear where the level has no collision. A fight can start
    // later than with a sight always clear, behind a wall or a closed door: the AI's Nearest* uses
    // the perceived set, which is as the engine's. Not in dialogue mode (4): perception stops for
    // all while a conversation plays.
    // A hostile newcomer in another room must also pass the room walk (0x00687EC0, at 0x006B88C8) through the doors
    // registered in the hero's area, before the ray (#213: a sentinel behind a closed door was perceived, and the party
    // tried and failed to reach it for ever).
    if world.0.interface.game_mode != 4 {
        match &ground {
            Some(ground) => {
                let hero_area = world.0.get(world.0.hero()).map(|h| h.area);
                let doors: Vec<crate::world::rooms::Door> = world
                    .0
                    .ids()
                    .into_iter()
                    .filter_map(|id| world.0.get(id))
                    .filter(|o| o.kind == paragon_script::ObjectType::Placeable && Some(o.area) == hero_area)
                    .filter_map(|o| crate::world::rooms::door_of(o, &install.0, &mut door_kinds))
                    .collect();
                let blocked = |a: i32, b: i32| crate::world::rooms::pair_blocked(&doors, a, b);
                paragon_script::perceive_with(&mut world.0, &|w, a, b| ground.views(w, a, b), &|w, a, b| {
                    ground.walks(w, a, b, &blocked) && ground.sees(w, a, b)
                })
            }
            None => paragon_script::perceive(&mut world.0, &|_, _, _| true),
        }
    }
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    let done = paragon_script::dispatch(&mut world.0, &mut scripts, Some(&data));
    for line in done.log {
        info!("script: {line}");
    }
    // The temporary effects whose time is up, each with its REMOVE_EFFECT, and the deaths left to
    // the default (no death animation is played yet): the host's to ask for each frame.
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    // The deaths it finishes are DEATH (4) delivered by the host, not through the queue: traced as the queued ones are.
    let dying: Vec<u32> = functions.world.dying.iter().map(|d| d.0).collect();
    paragon_script::expire_effects(&mut functions);
    // The areas of effect's update: their first heartbeat and their end (paragon_script's aoe.rs; the creatures' own
    // crossings are interact.rs's).
    paragon_script::update_areas_of_effect(&mut functions, (time.delta_secs() * 1000.0) as u32);
    let finished: Vec<u32> = dying
        .into_iter()
        .filter(|d| !functions.world.dying.iter().any(|x| x.0 == *d))
        .collect();
    // Health and mana or stamina regenerating, as the engine's creature update does.
    paragon_script::regenerate(&mut functions, time.delta_secs());
    // The threat decay and proximity term (0x00741AC0, from CCCreature::Update).
    paragon_script::decay_threat(&mut functions, time.delta_secs() * 1000.0);
    // The dead creatures' decay (decay.rs): the fade is `creature.decay.fade`; the end destroys the creature.
    paragon_script::decay_corpses(&mut functions, time.delta_secs());
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    for creature in finished {
        let script = world.0.get(creature).map(|o| o.script.clone()).unwrap_or_default();
        trace.push(format!("{:.2} s: event 4 to {creature}: {script}", world.0.now));
    }
    // The heads of the objects' steps, at the end of their updates' world part (`CCObject::StepCommands` 0x0073D320 is
    // CCCreature::Update's last call, 0x006BE958, after the effects' ageing and the regeneration): each command whose
    // sub-actions a past frame finished ends in success, its COMMAND_COMPLETE run at once, unless the drain above
    // cleared it. The runners below (`use_abilities`, `carry_out`, `effect_poses`) then start and run what is next.
    let heads = paragon_script::end_finished_commands(&mut world.0, Some(&mut scripts), Some(&data));
    for line in heads.log {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran.into_iter().chain(heads.ran) {
        let now = world.0.now;
        match result {
            Ok(()) => trace.push(format!("{now:.2} s: event {kind} to {target}: {name}")),
            Err(e) => {
                trace.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

// sf-creatures: a creature's death played, as ExecuteEffect's sub-action 51 (0x007AAC10) plays its death effect. The death
// effect (paragon-script's effects.rs) puts it in `World::dying`; here what it was doing is dropped and the effect's animation
// (+0x34, `paragon_script::death_shown`: anim_base's Die 250 for an ordinary death, a deathblow's React) is played, then the
// loop it goes on to (the row's TransitionTo: Die's is Dead, 3) held; the death is finished (EVENT_TYPE_DEATH on its script)
// when the animation's step ends, by `play_death`. An unsync death plays `(anim, 1.0, 2.5, 0)`, its timer the clip's
// length (0x007AB1D4-0x007AB24C); a sync death (a deathblow's) goes through 0x007A7290 to 0x007A4D50, which plays the React
// at blend 3.0 (its record's +0x24 is 1.0) and sets the timer to the React's AnimationStepLength (read 2026-10-23). The
// exe's sub-action then plays Dead (3) held each tick (DAOLib dev/COMBAT.md); that the creature enters it by its clip's
// TransitionTo once the clip ends is inferred. With no clip, the death is left to paragon-script's DEATH_DELAY. A creature
// raised again (its health above 0 again: IsDead is derived from health) stands.

/// anim_base's Die and Dead (the loop it ends in).
pub const DEATHS: [i32; 2] = [DIE, DEAD];
const DIE: i32 = 250;
const DEAD: i32 = 3;

/// A creature whose death is being played: whether its loop has begun, the death's clip and the loop it goes on to.
#[derive(Component)]
pub(crate) struct Dying {
    looped: bool,
    clip: Option<AnimationNodeIndex>,
    then: Option<AnimationNodeIndex>,
}

#[allow(clippy::type_complexity)]
fn die(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut commands: Commands,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut crate::world::level::Walker,
        Option<&mut Dying>,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
) {
    use paragon_script::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    for (entity, object, mut performer, mut player, mut transitions, mut walker, dying, figure) in &mut creatures {
        let dead = world.0.creature_dead(object.0);
        match (dying, dead) {
            (None, false) => {}
            (Some(_), false) => {
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
            // The death's clip played out: its loop held.
            (Some(mut dying), true) => {
                if let (false, Some(clip), Some(then)) = (dying.looped, dying.clip, dying.then)
                    && player.animation(clip).is_none_or(|a| a.is_finished())
                {
                    transitions.play(&mut player, then, BLEND).repeat();
                    dying.looped = true;
                }
            }
            (None, true) => {
                commands.entity(entity).remove::<Casting>();
                performer.until = None;
                performer.moving = false;
                performer.attack = None;
                walker.path.clear();
                walker.next = 0;
                walker.speed = 0.0;
                // The death effect's animation and whether it is a sync death; a creature dead with none (its health
                // set to 0 alone) plays Die.
                let (row, sync) = paragon_script::death_shown(&world.0, object.0).unwrap_or((DIE, false));
                let mut clip_of = |row: i32| match figure {
                    Some((graph, rest, tree)) => load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    ),
                    None => performer.clips.get(&row).copied(),
                };
                let (shown, clip) = match clip_of(row) {
                    Some(c) => (row, Some(c)),
                    None => (DIE, clip_of(DIE)),
                };
                let after = data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", shown, "").unwrap_or(0);
                let then = (after != 0)
                    .then(|| clip_of(after))
                    .flatten()
                    .or_else(|| clip_of(DEAD))
                    .map(|c| c.0);
                if let Some((node, seconds)) = clip {
                    transitions.play(&mut player, node, if sync { TRANSITION_BLEND } else { BLEND });
                    paragon_script::play_death(&mut world.0, object.0, seconds);
                    info!(
                        "{now:.2} s: object {} dies: animation {shown}{} ({seconds:.2} s)",
                        object.0,
                        if sync { ", a sync death" } else { "" }
                    );
                } else if let Some(node) = then {
                    transitions.play(&mut player, node, BLEND).repeat();
                }
                commands.entity(entity).insert(Dying {
                    looped: clip.is_none(),
                    clip: clip.map(|c| c.0),
                    then,
                });
            }
        }
    }
}

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
fn stance(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut crate::world::level::Walker,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    let now = creature_clock(&world);
    for (entity, object, mut performer, mut walker, mut player, mut transitions) in &mut creatures {
        let weapons = weapons.of(entity);
        // Its weapons where its drawn state says (Sheathing, sub-action 48: commands.md), at once, as
        // a change the scripts make without the command moves them (the draw and the sheathing
        // clips are `sheathing`'s: it keeps `performer.drawn` as the state it sets).
        let drawn = world
            .0
            .get(object.0)
            .is_some_and(|o| o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0);
        if drawn != performer.drawn {
            performer.drawn = drawn;
            for w in weapons.iter().flat_map(|w| &w.0) {
                let (node, at) = if drawn {
                    w.drawn.unwrap_or(w.sheathed)
                } else {
                    w.sheathed
                };
                commands.entity(w.holder).insert((ChildOf(node), at));
            }
        }
        let Some(o) = world.0.get(object.0) else { continue };
        // The dead change no stance: their clips are `die`'s (Die, then Dead), which a pause of the exploring idle, played
        // as combat ended with the death, cut after 36 ms to 80 ms (#139), and no Sheathing is queued for them.
        if world.0.creature_dead(object.0) {
            continue;
        }
        let fighting = o.state.get("combat_state").copied().unwrap_or(0) != 0;
        let unsheathed = o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0;
        let template_drawn = o.state.get("weapons_drawn").copied().unwrap_or(0) != 0;
        if !performer.stance_known {
            // The creature's load: 0x006BDC70 calls 0x006A7F30(combat state == 1), and a WeaponsDrawn instance's load
            // (0x006C04C0 -> 0x006A8580(1, 0)) 0x006A7F30(1).
            performer.stance_known = true;
            performer.stance_wanted =
                o.state.get("combat_state").copied().unwrap_or(0) == 1 || (template_drawn && unsheathed);
        }
        // A humanoid (IsHumanoid: the draw and sheathe are its alone, DAOLib dev/ANIMATION.md), or one drawn
        // with weapon models, which only humanoids carry.
        let humanoid = o.state.get("humanoid").copied().unwrap_or(0) != 0 || weapons.is_some();
        let free = o.current.is_none() && o.commands.is_empty();
        let moving = performer.moving;
        let idle = o.current.is_none() && !moving && performer.until.is_none() && performer.attack.is_none();
        let edge = fighting != performer.combat_seen;
        performer.combat_seen = fighting;
        if edge && fighting {
            // CCCreature::SetCombatState's enter (0x006ABA40) calls 0x006A7F30(1) on every path.
            performer.stance_wanted = true;
        } else if edge && (!humanoid || !unsheathed) {
            // Its leave (0x006ABBF0): a non-humanoid or a sheathed creature calls 0x006A7F30(0) at once.
            performer.stance_wanted = false;
        }
        // A humanoid leaving combat with WeaponsDrawn set does nothing (0x006ABBF0): its weapons and trees stay.
        let kept = edge && !fighting && humanoid && template_drawn;
        if edge && humanoid && !kept {
            // Drawn on entering combat, sheathed on leaving it, as CCCreature::SetCombatState's enter
            // and leave (0x006ABA40, 0x006ABBF0) do it for a humanoid (lib-agent-2, 2026-10-18): a
            // Sheathing command queued, a draw only when it has no command (an attack draws at its
            // swing, `use_abilities`'s), a sheathe behind whatever it has. One under way (whose upper
            // body plays the overlay instead, no command) changes its drawn state at once. The trees follow the
            // clips: a standing sheathe's row 101 (`sheathing`) and a moving one's 109 at its end (`move_weapons`)
            // call 0x006A7F30(0), not this leave.
            if moving {
                // On the move the upper body draws or sheathes over the legs (0x006ABA40, 0x006ABBF0: row 108 or 109
                // at a 3.0 blend, no command), the weapons moving at its events; with no such clip at once.
                let was = unsheathed;
                let row = if fighting { 108 } else { 109 };
                let clip = performer.clips.get(&row).copied();
                if let Some(o) = world.0.get_mut(object.0) {
                    o.state.insert("weapons_unsheathed", i32::from(fighting));
                }
                // The draw (108) only while the sheathe (109) is at weight 0 and the other way about (lib-agent-2, layer2; rows 100 and 101 are
                // not played here).
                let opposite = if row == 108 { 109 } else { 108 };
                let blocked = performer.upper.is_some() && performer.drawing.is_some_and(|d| d.1 == opposite);
                if was != fighting
                    && !blocked
                    && let Some((node, seconds)) = clip
                {
                    player.play(node).set_weight(0.0);
                    performer.upper = Some((node, now, seconds));
                    performer.drawing = Some((now, row, 0));
                    performer.drawn = fighting;
                } else if !fighting {
                    // No overlay clip: nothing to wait for.
                    performer.stance_wanted = false;
                }
            } else if free || !fighting {
                // The command's delay: a draw's 0 to 99 ms, a sheathing's 1000 to 2999 ms (0x006ABA40,
                // 0x006ABBF0).
                let delay = if fighting {
                    performer.random() % 100
                } else {
                    1000 + performer.random() % 2000
                };
                world.0.add_command(
                    object.0,
                    CommandData {
                        kind: SHEATHING,
                        ints: vec![i32::from(fighting), delay as i32],
                        ..CommandData::default()
                    },
                );
            }
        }
        if performer.stance_wanted == performer.in_combat {
            continue;
        }
        let fighting = performer.stance_wanted;
        let Some(to) = (if fighting {
            performer.fighting
        } else {
            performer.exploring
        }) else {
            continue;
        };
        performer.in_combat = fighting;
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
        if walker.walk.is_some() {
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
        }
        walker.walk_speed = to.speed;
        walker.clip_speed = to.clip_speed;
        walker.run_speed = to.run_speed;
        walker.run_clip_speed = to.run_clip_speed;
        if idle {
            transitions.play(&mut player, to.pause, BLEND).repeat();
        }
    }
}

/// What the scripts made active (SetObjectActive) is drawn, the inactive hidden; what they
/// destroyed (DestroyObject) hidden too (sf-creatures: the entity is kept, only not drawn).
pub(crate) fn show_active(
    world: Res<ScriptWorld>,
    rooms: Res<crate::world::rooms::RoomVisibility>,
    mut objects: Query<(&ScriptObject, &mut Visibility)>,
) {
    if !world.is_changed() && !rooms.is_changed() {
        return;
    }
    for (object, mut visibility) in &mut objects {
        let active = world.0.get(object.0).map(|o| o.active);
        // An object in a room the party has never seen is not drawn (rooms.rs); its scripts and AI run on.
        let wanted = if active.unwrap_or(false) && !rooms.hidden.contains(&object.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

/// Each creature's current command carried out: finished when its last step is done (`World::complete`: a success
/// ends at the next frame's step head, `paragon_script::end_finished_commands` from `run_scripts`, a failure at once),
/// begun when there is one and nothing under way or finished.
#[allow(clippy::too_many_arguments)]
pub(crate) fn carry_out(
    time: Res<Time>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut Transform,
        &mut crate::world::level::Walker,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
) {
    let now = creature_clock(&world);
    let trace = std::env::var_os("PARAGON_SCRIPT_TRACE").is_some();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    for (object, mut performer, mut player, mut transitions, mut at, mut walker) in &mut creatures {
        // sf-creatures: the dead do nothing (their death is `die`'s); nor do a conversation's
        // participants (World.frozen), whose update the engine skips in dialogue mode, nor anyone in a
        // held world (a cutscene: World::update_held).
        if world.0.creature_dead(object.0) || world.0.update_held(object.0) {
            continue;
        }
        // The creature's movement tick (CCCreature::vfunction69 0x006BB890, the living's): its blocked state counted down in
        // the frame's ms; a wait for a creature in its way with time left drops a walk under way (0x006A2A20: the path's
        // data zeroed, the movement state 0), the creature standing where it is, its goal kept for the search after.
        if performer.blocked.tick((time.delta_secs() * 1000.0).round() as i32)
            && performer.moving
            && walker.next < walker.path.len()
        {
            performer.held = walker.path.last().copied();
            trace_lines.push(format!(
                "{now:.2} s: object {} waits for a creature in its way",
                object.0
            ));
            walker.path.clear();
            walker.next = 0;
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
        // In a deathblow's Cast, or an effect's pose: nothing else is done until it ends.
        if performer.blow.is_some() || performer.pose.is_some() {
            continue;
        }
        // S5: an attack under way goes on.
        if performer.attack.is_some() {
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: time.delta_secs() * 1000.0,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // A move or a timed command the scripts cleared (ClearAllCommands) stops where it is: its
        // command gone, or an ability begun in its place (use_abilities' to carry out, not this).
        let current = world.0.get(object.0).map(|o| o.current.as_ref().map(|c| c.kind));
        if (performer.moving
            || performer.until.is_some()
            || performer.start_at.is_some()
            || performer.searching.is_some())
            && current.is_some_and(|c| c.is_none_or(|k| k == USE_ABILITY))
        {
            performer.moving = false;
            performer.until = None;
            performer.animation = None;
            performer.start_at = None;
            performer.searching = None;
            performer.using = None;
            performer.talking = None;
            performer.held = None;
            walker.turning = None;
            performer.goal = None;
            walker.path.clear();
            walker.next = 0;
            // An ability in its place plays its own clips (`use_abilities`: its approach's walk or stand, then its conjure or
            // cast), which may have begun this frame already: a pause here would take the cast clip's place (Wynne's Arcane
            // Bolt ordered over her AI's Wait played Cast Direct end 290 and never Cast Direct 246).
            if current == Some(None) {
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
        }
        // #34: a move whose start a group move put off (0x006ADF70's delay) sets off when it is
        // due, its way found as a retargeted move's is (below), to where its command says then.
        if let Some(due) = performer.start_at {
            if now < due {
                continue;
            }
            performer.start_at = None;
            performer.moving = true;
            performer.goal = Some(at.translation);
            {
                let way = walker
                    .path
                    .get(walker.next)
                    .map(|t| t.truncate() - at.translation.truncate());
                performer.begin_move(&mut walker, &mut player, &mut transitions, now, way);
            }
        }
        // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath
        // once an update, the search keeping its ends): neither walking nor counting the standing until it answers
        // ([`step_search`]). A door opened meanwhile (the use before it, whose USE the door's script answers at the next
        // update's event pass) is open to it (#259, #263).
        if performer.searching.is_some() {
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's
        // on a move under way): the same command, its way found again from where it is, run or
        // walked as it now says; none found, it fails as a move with no way does.
        // A walker waiting for a creature in its way takes no new goal until the wait is out: the move update answers 0 at
        // its head in state 4, flag 3 or not (0x007A9190).
        if performer.moving
            && !matches!(performer.blocked, paragon_script::in_way::Blocked::Waiting(_))
            && let Some(goal) = performer.goal
            && let Some(to) = world.0.get(object.0).and_then(|o| {
                o.current
                    .as_ref()
                    .filter(|c| c.kind == MOVE_TO_LOCATION)
                    .and_then(|c| c.location)
            })
            && Vec3::from_array(to.position).truncate().distance(goal.truncate()) > 0.01
        {
            let to = Vec3::from_array(to.position);
            performer.goal = Some(to);
            performer.deadline = None;
            // Run or walk is decided again on the new path (`step_search`'s Move, #277).
            let id = world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id);
            // The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226, "What
            // the move does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed,
            // the movement state not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0;
            // 0x00A62890 puts a new empty path object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new
            // search, call 1 in this update. Its straight walk (Direct, before the driver) answers 1 at once, so a
            // re-follow over open ground walks on now; a search whose answer is not due (the setup's 4, DAOLib
            // dev/PATHFINDING.md "Every walk's search, its answers and a retarget") holds it 1 or 2 updates
            // ([`step_search`]). Meanwhile the engine steers nothing; here the walker goes on along its old path rather
            // than dropping to a stand and an idle blend for those updates (inferred: whether the cycle plays in place
            // is not read; the follower is not made to stop visibly).
            performer.searching = id.map(|command| Searching {
                command,
                goal: to,
                calls: 0,
                then: Then::Move {
                    location: true,
                    retarget: true,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // Out of a move, no standing is counted: the next move's count starts from nothing.
        if !performer.moving {
            performer.stall = paragon_script::Stall::default();
        }
        // A move is done when its path is walked and the creature has stopped.
        if performer.moving {
            if performer.deadline.is_some_and(|t| now >= t) {
                performer.deadline = None;
                performer.moving = false;
                performer.goal = None;
                walker.path.clear();
                walker.next = 0;
                world.0.complete(object.0, TIMEOUT);
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
                trace_lines.push(format!("{now:.2} s: object {} times out", object.0));
                continue;
            }
            // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
            // `paragon_script::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head
            // (0x007A9190): nothing walks, no standing is counted, no arrival. Not ported: that answer's -8 when 0x007A2AE0
            // says the command is done, and 0x007A3B90 (0x007A961A), which in a conversation (mode 4) holds a walker about
            // to step into the dialogue's rectangle in state 4 with the timer 0x7FFFFFFF.
            if matches!(performer.blocked, paragon_script::in_way::Blocked::Waiting(_)) {
                continue;
            }
            // State 2: its way searched afresh to the same goal (0x007A9190 forces flag 3; 0x007A9240), the standing
            // count kept (0x007A9250 resets it only for another state).
            if performer.blocked == paragon_script::in_way::Blocked::Repath
                && let Some(goal) = performer.held.take().or_else(|| walker.path.last().copied())
                && let Some(command) = world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id)
            {
                trace_lines.push(format!("{now:.2} s: object {} searches its way again", object.0));
                performer.searching = Some(Searching {
                    command,
                    goal,
                    calls: 0,
                    then: Then::Repath,
                });
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                step_search(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    grid.as_deref(),
                    object.0,
                    &mut body,
                    now,
                );
                continue;
            }
            // The walk part's look at who is in its way (0x007A95DF: out of combat 0x007A3810, then 0x007A3A20 on 1; in
            // combat 0x007A8FF0), from the walker's place toward its next waypoint. A follow move (flag 12) the controlled
            // creature blocks is stopped and done (0x006A9430(1), the move update's 1): its path dropped, it ends below as
            // an arrival does, once stopped.
            if let Some(next) = walker.path.get(walker.next).copied() {
                let follow = world
                    .0
                    .get(object.0)
                    .and_then(|o| o.current.as_ref())
                    .is_some_and(|c| c.flag(paragon_script::in_way::FLAG_FOLLOW));
                let in_combat = fighting(&world.0, object.0);
                let data = InstallData::new(&install.0, None);
                let mut f = paragon_script::Functions::new(&mut world.0);
                f.data = Some(&data);
                let verdict = paragon_script::in_way::step(
                    &mut f,
                    object.0,
                    at.translation.to_array(),
                    (next - at.translation).to_array(),
                    follow,
                    in_combat,
                    &mut performer.blocked,
                    &|w, o| fighting(w, o),
                    // The rooms' visibility (the candidates' room mask, as perception's; every room without a ground).
                    &|w, a, b| ground.as_deref().is_none_or(|g| g.views(w, a, b)),
                );
                match verdict {
                    paragon_script::in_way::Verdict::Done => {
                        walker.path.clear();
                        walker.next = 0;
                        trace_lines.push(format!("{now:.2} s: object {} met the controlled creature", object.0));
                    }
                    paragon_script::in_way::Verdict::Blocked => {
                        trace_lines.push(format!(
                            "{now:.2} s: object {} blocked: {:?}",
                            object.0, performer.blocked
                        ));
                    }
                    _ => {}
                }
            }
            // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in
            // the move update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under
            // 300 ms (2 s out of combat) (DAOLib dev/TURN_BASED.md, `Stall`); a use's walk is ApproachMelee's, the same
            // update. INFERRED: a move to an object's update (sub-action 52's 0x007A9BD0 also calls 0x007A9130; the
            // command's sub-action for a move to an object is not read) counts the same way.
            if walker.next < walker.path.len()
                && performer.stall.stood(
                    at.translation.truncate().to_array(),
                    time.delta_secs() * 1000.0,
                    fighting(&world.0, object.0),
                    paragon_script::ai_level(&world.0, object.0),
                )
            {
                performer.deadline = None;
                performer.moving = false;
                performer.goal = None;
                // A use's walk held short of its spot (the creature's capsule against the placeable's collision: the
                // Fade's jump portals at the end of a narrow bridge) but in slot 33's arrival (0x0074D0A0: within 1.0 of
                // the placeable's centre, or no farther from it than the spot is) has arrived: the use goes ahead rather
                // than the stuck counter's -4. INFERRED: that the engine tests arrival on each update of the approach, not
                // only at the walk's end (DAOLib dev/PLACEABLES.md (a) gives the test and "the walk itself ends within
                // 0.05 of the spot"; the update that applies it is not read).
                let arrived = performer.using.is_some_and(|(target, spot)| {
                    let here = at.translation.truncate();
                    world.0.get(target).is_some_and(|o| {
                        let c = Vec2::new(o.position[0], o.position[1]);
                        here.distance(c) <= 1.0 || here.distance(c) <= spot.distance(c)
                    })
                });
                if arrived && let Some((target, _)) = performer.using.take() {
                    performer.talking = None;
                    walker.path.clear();
                    walker.next = 0;
                    use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
                    world.0.complete(object.0, SUCCESSFUL);
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, BLEND).repeat();
                    trace_lines.push(format!("{now:.2} s: object {} arrives (held short)", object.0));
                    continue;
                }
                performer.using = None;
                performer.talking = None;
                walker.path.clear();
                walker.next = 0;
                world.0.complete(object.0, -4);
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
                trace_lines.push(format!("{now:.2} s: object {} stood too long", object.0));
                continue;
            }
            if walker.next < walker.path.len() || walker.speed > 0.01 || walker.turning.is_some() {
                continue;
            }
            performer.deadline = None;
            performer.moving = false;
            performer.goal = None;
            // A use's walk ended: ApproachMelee (0x007AA560) is done only on arrival (the spot within 0.05 m, or slot 33's
            // test, 0x0074D0A0: within 1.0 of the placeable's centre, or no farther from it than the spot is); a walk
            // that stops short (a path to the nearest point of an unreachable place: the answer 1 with a path that
            // stops short, DAOLib dev/PATHFINDING.md section 8) leaves the user standing, and the move update's stuck
            // counter ends the command with -4, INVALID_PATH (dev/PLACEABLES.md (c); dev/TURN_BASED.md "When the approach
            // would not arrive"), with no use sent. The counter's 1 s of standing is not waited out here.
            let mut status = SUCCESSFUL;
            if let Some((target, spot)) = performer.using.take() {
                let here = at.translation.truncate();
                let centre = world.0.get(target).map(|o| Vec2::new(o.position[0], o.position[1]));
                let arrived = centre.is_none_or(|c| {
                    here.distance(c) <= 1.0 || here.distance(c) <= spot.distance(c) || here.distance(spot) < 0.05
                });
                if arrived {
                    use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
                } else {
                    status = -4;
                }
            }
            if let Some((target, file)) = performer.talking.take() {
                speak_to(&mut world.0, target, object.0, file);
            }
            world.0.complete(object.0, status);
            trace_lines.push(format!("{now:.2} s: object {} arrives", object.0));
            if trace {
                info!("{now:.2} s: object {} arrives", object.0);
            }
            // A run ends in its stop clip, in place; a walk crossfades to the pause (the movement tree
            // has no walk stop).
            let stop = if walker.running {
                performer.stop_clip(&player)
            } else {
                None
            };
            if let Some((node, seconds)) = stop {
                transitions.play(&mut player, node, MOVE_BLEND);
                performer.stopping = Some((now + (seconds - BLEND.as_secs_f32()).max(0.1), node, BLEND));
            } else {
                let pause = performer.pause;
                transitions.play(&mut player, pause, MOVE_BLEND).repeat();
            }
        }
        if let Some(until) = performer.until {
            if now < until {
                continue;
            }
            performer.until = None;
            if performer.animation.is_some() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                let ended = step_animation(
                    &mut world.0,
                    &install.0,
                    object.0,
                    &mut body,
                    now,
                    &mut trace_lines,
                    trace,
                );
                if !ended {
                    continue;
                }
            } else if let Some(command) = performer.deferred.take() {
                sheathing(
                    &mut world.0,
                    &mut performer,
                    &mut player,
                    &mut transitions,
                    object.0,
                    &command,
                    now,
                    true,
                );
                continue;
            } else {
                world.0.complete(object.0, SUCCESSFUL);
                trace_lines.push(format!("{now:.2} s: object {} completes its command", object.0));
                if trace {
                    info!("{now:.2} s: object {} completes its command", object.0);
                }
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
        }
        // A command a load put back as under way resumes from its saved sub-actions: the engine's restore calls no start
        // handler (0x00747100; DAOLib dev/SAVES.md :92).
        let resumed = world
            .0
            .get_mut(object.0)
            .filter(|o| o.current.is_some())
            .and_then(|o| o.resumed.take());
        // A 32 already under way is its sub-action 51's (0x007AAC10), which `effect_poses` carries out, and was begun once
        // (by `start_execute_effect` or below). It is not begun again each frame: one whose effect shows no pose here (a
        // SimulateDeath, which `die` draws; any effect with no clip) came this far every frame, and its "begins command
        // 32" filled the trace every 0.05 s (#240).
        if executing_effect(&world.0, object.0) {
            continue;
        }
        let Some(mut command) = world.0.start_next(object.0).cloned() else {
            continue;
        };
        let mut resume_elapsed = 0.0;
        if let Some(subs) = resumed {
            match resume_of(&command, &subs) {
                Resume::Complete => {
                    // No sub-action left: the first step ends the command with success (StepCommands).
                    world.0.complete(object.0, SUCCESSFUL);
                    trace_lines.push(format!(
                        "{now:.2} s: object {} resumes a command with no sub-action left",
                        object.0
                    ));
                    continue;
                }
                Resume::Wait(seconds) | Resume::Hold(seconds) => {
                    performer.until = Some(now + seconds);
                    trace_lines.push(format!(
                        "{now:.2} s: object {} resumes its wait, {seconds:.2} s left",
                        object.0
                    ));
                    continue;
                }
                Resume::Animation(elapsed) => resume_elapsed = elapsed,
                Resume::Waypoint(index) => {
                    if let Some(first) = command.ints.get_mut(1) {
                        *first = index;
                    }
                }
                // Set up again, or run from its top: the handler's own first step (moves and turns re-path from where
                // the creature stands, a one-tick step runs whole).
                Resume::Begin => {}
            }
        }
        // #34, #277: run or walked is decided as each walk's path comes (`runs`); until then it walks.
        walker.running = false;
        // S5: a use-ability command is carried out by `use_abilities`, from the next frame.
        if command.kind == USE_ABILITY {
            continue;
        }
        trace_lines.push(format!(
            "{now:.2} s: object {} begins command {} {:?} {:?}",
            object.0, command.kind, command.ints, command.floats
        ));
        if trace {
            info!(
                "{now:.2} s: object {} begins command {} {:?} {:?}",
                object.0, command.kind, command.ints, command.floats
            );
        }
        // ExecuteEffect (32): its start (0x00742B70) adds sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10),
        // which `effect_poses` carries out and ends.
        if command.kind == paragon_script::EXECUTE_EFFECT {
            continue;
        }
        // S5: an attack, begun here and carried out each frame by `Attacking::carry_out`.
        if command.kind == ATTACK {
            // Still sheathed when the swing starts, it draws (sub-action 50: lib-agent-2), at once. The draw
            // (sub-action 48, row 100 out of combat state) calls 0x006A7F30(1) through CCCreature::Play: its combat trees.
            if let Some(o) = world.0.get_mut(object.0) {
                if o.state.get("weapons_unsheathed").copied().unwrap_or(0) == 0
                    && o.state.get("combat_state").copied().unwrap_or(0) == 0
                {
                    performer.stance_wanted = true;
                }
                o.state.insert("weapons_unsheathed", 1);
            }
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            performer.attack = Some(AttackState {
                command: command.id,
                target,
                started: now,
                timeout: approach_timeout(&command),
                goal: None,
                search: None,
                stall: Default::default(),
                band: None,
                swing: None,
            });
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: time.delta_secs() * 1000.0,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // A conversation, as CommandStartConversation's start does it (0x007452A0, commands.md): the
        // speaker walks within reach of the target, then EVENT_TYPE_DIALOGUE (18) is run on the
        // target's script, its creator the speaker and resource 0 the dialog named (rules_core's
        // UT_Talk begins it). Reach: a creature's (InteractRadius 0) is max(3, PerSpace + 1), taken
        // as 3; a placeable's is a spot before it, here the walkable ground nearest it.
        if command.kind == START_CONVERSATION {
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            let file = command.strings.first().cloned().unwrap_or_default();
            let Some(there) = world.0.get(target).map(|o| (Vec3::from_array(o.position), o.kind)) else {
                // The exe faults on a missing target (no check at 0x00745355).
                world.0.complete(object.0, FAILED);
                continue;
            };
            let here = at.translation;
            let placeable = there.1 == paragon_script::ObjectType::Placeable;
            if !placeable && here.truncate().distance(there.0.truncate()) <= TALK_REACH {
                speak_to(&mut world.0, target, object.0, file);
                continue;
            }
            // The walk is sub-action 15 to a creature, 14 to a placeable's spot (0x007452A0), each running the move
            // update 0x007A9130 from its first run (0x007AA200, 0x007A99B0): its search answers as a move's
            // ([`step_search`]), a door's 6 failing the command with -9 for the scripts to open the door.
            performer.searching = Some(Searching {
                command: command.id,
                goal: there.0,
                calls: 0,
                then: Then::Talk {
                    target,
                    file,
                    reach: (!placeable).then_some((there.0.truncate(), TALK_REACH)),
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A turn to a facing (the game's degrees, as GetFacing gives them): turned toward at the
        // mover's rate (sub-action 42, TurnToward: commands.md), done once faced.
        if command.kind == TURN {
            // CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the engine's.
            let to = paragon_script::mirror_facing(command.floats.first().copied().unwrap_or(0.0)).to_radians();
            walker.turning = Some(to);
            performer.moving = true;
            // A creature standing out of combat that turns more than 30 degrees steps the turn clip
            // (anim_base 61 turnl90 to the left, 59 turnr90 to the right) at a rate that makes it
            // take angle / 120 s, at most 1.3, the model itself turning by the mover's fast turn
            // (animmove, anim2-move); the pause fades it out when the facing is reached.
            walker.running = false;
            let angle =
                (to - walker.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            let degrees = angle.abs().to_degrees();
            if degrees > 30.0
                && !performer.in_combat
                && let Some(&(node, seconds)) = performer.clips.get(&if angle > 0.0 { 61 } else { 59 })
            {
                let rate = (120.0 * seconds / degrees).min(1.3);
                transitions.play(&mut player, node, MOVE_BLEND).set_speed(rate);
            }
            continue;
        }
        // Sheathing (sub-action 48, commands.md): see `sheathing`.
        if command.kind == SHEATHING {
            sheathing(
                &mut world.0,
                &mut performer,
                &mut player,
                &mut transitions,
                object.0,
                &command,
                now,
                false,
            );
            continue;
        }
        // A weapon switch (sub-action 22, ForScript_SwitchWeaponSet): the set made active, the drawn
        // state kept. Not yet: the new set's models drawn on the creature.
        if command.kind == SWITCH_WEAPON_SETS {
            let set = command.ints.first().copied().unwrap_or(-1);
            with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_script::switch_weapon_set(f, object.0, set);
            });
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A flight (sub-action 47, commands.md): done once at the place and facing. Stand-in: put
        // there at once, the fly animations not read.
        if command.kind == FLY {
            if let Some(l) = command.location {
                at.translation = Vec3::from_array(l.position);
                walker.facing = l.facing.to_radians();
                at.rotation = Quat::from_rotation_z(walker.facing);
                walker.path.clear();
                walker.next = 0;
            }
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A move through several places, from the one asked (looping is not done): a path over the
        // grid through each.
        if command.kind == MOVE_TO_POINTS {
            let first = command.ints.get(1).copied().unwrap_or(0).max(0) as usize;
            let goals: Vec<Vec2> = command
                .locations
                .iter()
                .skip(first)
                .map(|l| Vec2::new(l.position[0], l.position[1]))
                .collect();
            // Sub-action 52 (0x007A9BD0) runs the move update 0x007A9130 to its current point (vector 5 + int 5) from its
            // first run: the first leg's search answers as a move's ([`step_search`]), its 6 the sub-action's -9 (the
            // update sets flag 4 and answers -9, and 0x007A9F4D returns it). The legs after it are searched at once when
            // the first is due, and one that has no path fails the move with -4 before it walks (inferred, Paragon's: the
            // engine searches each next leg ahead while the current one is walked, with the update's flags 9; a 6 there
            // does not fail the command, the next run searches the current point again, and the 6 ends it only when that
            // point's leg is searched afresh as the current one, DAOLib dev/PATHFINDING.md "Every walk's search, its
            // answers and a retarget", the order inferred).
            let Some((&first, rest)) = goals.split_first() else {
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            };
            performer.searching = Some(Searching {
                command: command.id,
                goal: first.extend(0.0),
                calls: 0,
                then: Then::Points { rest: rest.to_vec() },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A use of an object (CommandUseObject, a click on a placeable), as lib-agent-2 read the
        // engine (sub-actions 4 and 21): a walk to its melee-ring spot (doors::use_spot: the placeable's patch
        // for its state turned by its facing, a 0.5 m margin, the user's PersonalSpace and its InteractRadius
        // out), then EVENT_TYPE_USE queued to it, the user its creator, int 0 whether the user is on its front
        // side; no animation, and the command done once USE is queued. Arrival is any of: within 1.0 of the
        // placeable's centre, no farther from it than the spot is, or on the spot (0x0074D0A0). A path barred by a
        // door (answer 6) ends the command with -9 and the blocker (find_route), the scripts' to answer. Not
        // checked: line of sight, the state's actions.
        if command.kind == USE_OBJECT {
            let Some(target) = command.objects.first().copied() else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let Some(there) = world.0.get(target).map(|o| Vec3::from_array(o.position)) else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let here = at.translation;
            // The action asked for, kept on the placeable for GetPlaceableAction (the engine's
            // +0x68C), whatever the walk's end.
            let action = command.ints.first().copied().unwrap_or(0);
            if let Some(p) = world.0.get_mut(target) {
                p.state.insert("placeable_action", action);
            }
            let personal_space = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_script::per_space(f, object.0)
            });
            let ask = |world: &ScriptWorld, retry: bool| {
                grid.as_ref().map_or(Some(there.truncate()), |g| {
                    let target = world.0.get(target)?;
                    let ground = crate::movement::ground::current();
                    crate::world::doors::use_spot(
                        &install.0,
                        &g.0,
                        target,
                        ground.as_ref(),
                        here,
                        personal_space,
                        retry,
                    )
                })
            };
            let Some(spot) = ask(&world, false) else {
                // COMMAND_FAILED_NO_SPACE_IN_MELEE_RING.
                world.0.complete(object.0, -5);
                continue;
            };
            let from_centre = here.truncate().distance(there.truncate());
            if from_centre <= 1.0
                || from_centre <= spot.distance(there.truncate())
                || here.truncate().distance(spot) < 0.05
            {
                use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            // ApproachMelee's first run goes on to the move update 0x007A9130 (0x007AA7BA), whose search answers as a
            // move's ([`step_search`]); a -9 there whose blocker is the target asks the spot again.
            performer.searching = Some(Searching {
                command: command.id,
                goal: spot.extend(0.0),
                calls: 0,
                then: Then::Use {
                    target,
                    personal_space,
                    retried: false,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A move to an object (0x00746F00, commands.md): to a placeable, its use spot (here the
        // walkable ground nearest it, as for a use); to anything else, within float 0's range of it
        // (ApproachRanged), or, where float 4 is set (MoveAwayFromObject), to the point
        // `flee_goal` finds (0x007A5450, read: a straight walk to a point float 4 from the target, else no path).
        if command.kind == MOVE_TO_OBJECT
            && let Some(target) = command.objects.first().and_then(|o| world.0.get(*o))
        {
            let there = Vec3::from_array(target.position).truncate();
            let placeable = target.kind == paragon_script::ObjectType::Placeable;
            let here = at.translation.truncate();
            let range = command.floats.first().copied().unwrap_or(0.0);
            let away = command.floats.get(4).copied().unwrap_or(0.0);
            // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
            let flee = (!placeable && away != 0.0).then(|| {
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_script::per_space(f, object.0)
                })
            });
            // The approach (sub-action 4 to a placeable, 15 to anything else: 0x00746F00) runs the move update 0x007A9130
            // from its first run (0x007AA7BA, 0x007AA200): a search, as a move's ([`step_search`]), unless the creature
            // is in range already or flees (0x007A5450's straight walk: the goal's RequestPath answers 1 at once).
            let deadline = command.floats.get(5).copied().filter(|t| *t > 0.0).map(|t| now + t);
            if placeable || (flee.is_none() && here.distance(there) > range) {
                performer.searching = Some(Searching {
                    command: command.id,
                    goal: there.extend(0.0),
                    calls: 0,
                    then: Then::Object {
                        within: (!placeable).then_some((there, range)),
                        deadline,
                    },
                });
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                step_search(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    grid.as_deref(),
                    object.0,
                    &mut body,
                    now,
                );
                continue;
            }
            let path = grid.as_ref().and_then(|g| {
                if let Some(space) = flee {
                    // The mover as the pathfinder sees it, its class too: a ghost (the wisps) minds no creature's stamp (kind 6).
                    let mover = mover_of(&install.0, &world.0, object.0);
                    // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and puts it
                    // back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3); the target's is not lifted (DAOLib
                    // dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is kind 6 and the straight
                    // walk (Direct 0x00A626F0) fails at its first sample.
                    let lifted = g.0.lifted(object.0);
                    let grid = lifted.as_ref().unwrap_or(&g.0);
                    let goal = paragon_script::flee_goal(
                        here.to_array(),
                        there.to_array(),
                        away,
                        space,
                        &mut |n| world.0.random_below(n),
                        &|p, strict| grid.is_free_with(Vec2::from_array(p), space * 0.5, false, strict),
                        &|p| grid.direct(here, Vec2::from_array(p), mover),
                    )?;
                    let goal = Vec2::from_array(goal);
                    Some(vec![at.translation, goal.extend(g.0.ground(goal))])
                } else {
                    Some(vec![at.translation])
                }
            });
            match path {
                Some(path) if path.len() >= 2 => {
                    walker.running = runs(run_flag(&command), fighting(&world.0, object.0), &path);
                    walker.path = path;
                    walker.next = 1;
                    performer.moving = true;
                    // The approach's timeout, only where the command carries one in its float 5 (DAOLib dev/TURN_BASED.md,
                    // "What ends an approach otherwise": from the approach's first run, -10 when it runs out).
                    performer.deadline = deadline;
                    if let Some((walk, rate)) = performer.cycle(walker.running) {
                        transitions.play(&mut player, walk, MOVE_BLEND).repeat().set_speed(rate);
                    }
                }
                Some(_) => world.0.complete(object.0, SUCCESSFUL),
                None => world.0.complete_no_path(object.0),
            }
            continue;
        }
        // Moves and jumps: to a location's place, or to an object's.
        if matches!(
            command.kind,
            MOVE_TO_LOCATION | MOVE_TO_OBJECT | JUMP_TO_LOCATION | JUMP_TO_OBJECT
        ) {
            let target = match command.kind {
                MOVE_TO_LOCATION | JUMP_TO_LOCATION => command.location.map(|l| l.position),
                _ => command
                    .objects
                    .first()
                    .and_then(|o| world.0.get(*o))
                    .map(|o| o.position),
            };
            let Some(target) = target.map(Vec3::from_array) else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            // A jump (0x007A4100 to a location, 20 m; JumpToObject's, 5 m; lib-agent-2-jumpz.md): to
            // GetSafeLocation's point about the target, reachable, on the ground; with none the command
            // fails and the creature stays. Without a grid, the target as given. A jump to an object
            // aims at `jump_spot` (0x006AA440): a follower sent to the controlled creature takes its
            // slot of the arrival formation, another creature target a spot at both personal spaces.
            if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
                let target = match (command.kind, command.objects.first()) {
                    (JUMP_TO_OBJECT, Some(&to)) => {
                        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                            paragon_script::jump_spot(f, object.0, to)
                        })
                        .map_or(target, Vec3::from_array)
                    }
                    _ => target,
                };
                let reach = if command.kind == JUMP_TO_LOCATION { 20.0 } else { 5.0 };
                // Both executors call GetSafeLocation with creatureCheck 1 (0x007A4100 and JumpToObject's, DAOLib
                // dev/PATHFINDING.md section 8B): the spot is clear of the other creatures' discs, so a party sent to
                // one waypoint stands apart, not stacked.
                let probe = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.safe_probe(object.0, true)
                });
                let target = match grid.as_ref() {
                    Some(g) => {
                        match crate::movement::walk::safe_spot(&g.0, target.to_array(), reach, true, None, &probe) {
                            Some(spot) => Vec3::from_array(spot),
                            None => {
                                world.0.complete(object.0, FAILED);
                                continue;
                            }
                        }
                    }
                    None => target,
                };
                // The jump ends in SetPosition, whose snap (0x006B1790, placement.rs) moves the creature off a shape or
                // another creature's controller its capsule would overlap there.
                let target = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.snap_placement(object.0, target.to_array())
                });
                let target = Vec3::from_array(target);
                at.translation = target;
                // SetPositionBase stores the place at once: the next creature's jump this frame (a party sent to one
                // waypoint) reads it among the creatures' discs.
                if let Some(o) = world.0.get_mut(object.0) {
                    o.position = target.to_array();
                }
                // The jump commands re-attach the creature's own areas of effect (0x006B3070, DAOLib
                // dev/script_commands/aoe.md): they are set where it landed, as walking never does.
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.carry_attached(object.0);
                });
                walker.path.clear();
                walker.next = 0;
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            // #34: a group move's member sets off after its delay (paragon-script's MOVE_DELAY).
            let delay = command.ints.get(paragon_script::MOVE_DELAY).copied().unwrap_or(0);
            if command.kind == MOVE_TO_LOCATION && delay > 0 {
                performer.start_at = Some(now + delay as f32 / 1000.0);
                continue;
            }
            // The first call of the move's search, in the start's own update (sub-action 14's first run goes on to the move
            // update, 0x007A9BB9): an answer due on a later call is answer 4 now, asked again on the next update.
            performer.searching = Some(Searching {
                command: command.id,
                goal: target,
                calls: 0,
                then: Then::Move {
                    location: command.kind == MOVE_TO_LOCATION,
                    retarget: false,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A PlayAnimation, stepped as the exe's sub-action runs it (step_animation); it may end
        // on its first step.
        if command.kind == PLAY_ANIMATION {
            performer.animation = Some(PlayingAnimation::new(&command));
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_animation(
                &mut world.0,
                &install.0,
                object.0,
                &mut body,
                now,
                &mut trace_lines,
                trace,
            );
            // Resumed: the clip plays again from its start, the step's time what was left of it.
            if let Some(until) = performer.until.filter(|_| resume_elapsed > 0.0) {
                performer.until = Some((until - resume_elapsed).max(now));
            }
            continue;
        }
        // A deathblow is `deathblow`'s, from the next frame.
        if command.kind == paragon_script::DEATHBLOW {
            continue;
        }
        match begin(&command, now) {
            Some((until, node)) => {
                if let Some(node) = node {
                    transitions.play(&mut player, node, BLEND).repeat();
                }
                performer.until = Some(until);
            }
            None => world.0.complete(object.0, FAILED),
        }
    }
    projectile_sounds.write_batch(shots);
    arrows_seen.write_batch(arrows);
}

/// PARAGON_NEW_GAME="race,gender,class,background[,name]": the hero made as character creation
/// makes one (make_character), a second in, its origin's area then asked for by the scripts.
fn new_game(
    time: Res<Time>,
    mut done: Local<bool>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>,
) {
    if *done || time.elapsed_secs() < 1.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_NEW_GAME") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    let int = |i: usize, default: i32| parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
    let c = Chargen {
        race: int(0, 3),
        gender: int(1, 1),
        class: int(2, 2),
        background: int(3, 4),
        sound_set: String::new(),
        attributes: Vec::new(),
        abilities: Vec::new(),
        name: parts.get(4).map_or(String::new(), |n| (*n).to_owned()),
        exit: None,
    };
    match make_character(&mut world, &install.0, &mut cache, talks.as_deref(), &c) {
        Ok(_) => info!(
            "new game: race {}, class {}, background {} made",
            c.race, c.class, c.background
        ),
        Err(e) => warn!("new game: {e}"),
    }
    // Creation is over, and the intro cutscene sp_module_start loaded plays before it (the game's own ends as the
    // screen opens, gui_stage::end_intro): ended here, or it plays on through the origin's first conversation (#141).
    if let Some(playing) = cutscenes.playing.as_mut()
        && !playing.is_line_cut()
        && !playing.ended
    {
        playing.ended = true;
        info!("new game: the intro cutscene {} ended", playing.name);
    }
}

// ---------------------------------------------------------------------------------------------
// S5: the attack command (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How
// close a melee attack strikes from"). One command is one swing: the attacker walks into reach
// of its target, turns to face it, the scripts resolve the blow in COMMAND_PENDING
// (`paragon_script::attack_pending`), the swing plays, its impact sends the attacker
// ATTACK_IMPACT per hand (`paragon_script::attack_impact`), and the command ends with
// COMMAND_SUCCESSFUL, after which the AI queues the next. Stand-ins, each marked below: every
// attacker is melee (a ranged weapon's bitm_base Range needs items, which Paragon does not equip
// yet); the approach walks to the attacker's place on the target's melee ring (melee_ring.rs;
// the places' layout is read, DAOLib dev/TURN_BASED.md:201-247); the turn to face is at
// once (the engine turns to within a degree); the swing is anim_combat's Attack v1 or Miss v1 (the
// engine's pick by the results, 0x0069F530, is not read); and the impact comes at a fixed
// fraction of the swing where the clip's file cannot be read (the engine's is the clip's animation event 1).
// ---------------------------------------------------------------------------------------------

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
const ATTACK_SWING: i32 = 107;
/// The swings a creature is given clips for (level.rs).
pub const SWINGS: [i32; 10] = [107, 106, 138, 139, 140, 102, 105, 182, 191, 192];

/// The swings' rows and the weapon hands they are for (nosynccombatanims, table 104: WeaponWield 1
/// the main hand's, 2 the off hand's, as a dual wielder's "|Left" clips): the hits, then the misses.
const HIT_ROWS: [(i32, u8); 6] = [(107, 1), (106, 1), (138, 1), (139, 2), (140, 2), (102, 2)];
const MISS_ROWS: [(i32, u8); 4] = [(105, 1), (182, 1), (191, 2), (192, 2)];

/// A swing clip's events: when the blow lands (1 AttackImpact) and when its target reacts (2
/// AttackImpactReaction), seconds into the clip. Every `mh_c.*_atk_v*` clip has event 1, the two-handers' too
/// (tw_atk_v1 to v3 at 1.27, 1.20, 1.07 s, sw_atk_v1 and v2 at 0.97 and 1.20: lib-agent-2, cbt-ev Q4, which corrects
/// ANIMATION.md); the half-swing stand-in is only for a clip whose file cannot be read.
pub fn swing_events(install: &daolib_sys::Index, file: &str) -> SwingEvents {
    let _phase = daolib_sys::profile::phase("swing_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    SwingEvents::of(&events)
}

/// A swing clip's events as the swing uses them: every AttackImpact (event 1) with the hand it is for, in time order, and
/// the first AttackImpactReaction (event 2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwingEvents {
    /// Seconds into the clip and the hand (0 main, 1 off) of each event 1. A clip may carry several: the rage demon's
    /// atk_v3 has a "|Left" one at 0.53 s and a plain one at 1.17 s.
    pub impacts: Vec<(f32, usize)>,
    pub react: Option<f32>,
}

impl SwingEvents {
    pub fn of(events: &[daolib_sys::ClipEvent]) -> SwingEvents {
        let mut impacts: Vec<(f32, usize)> = events
            .iter()
            .filter(|e| e.id == 1)
            .map(|e| (e.time as f32, paragon_script::impact_hand(&e.text)))
            .collect();
        impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let react = events.iter().find(|e| e.id == 2).map(|e| e.time as f32);
        SwingEvents { impacts, react }
    }
}
/// A swing's length when neither the scripts (SetAttackDuration) nor a clip gives one.
const SWING_SECONDS: f32 = 1.5;
/// Stand-in, for a clip with no readable event 1: the impact at this fraction of the swing.
const IMPACT_AT: f32 = 0.5;
/// How far the target may move from where the approach was walking before a new path is found.
const REPATH: f32 = 0.5;
/// A melee approach is found again when its place has moved: by any amount while the place is within
/// this far of the walker, else by more than `PLACE_FAR_MOVE` (the exe's `0x007A50F0`, floats
/// `0x00C0F6BC` and `0x00C0F6C0`; DAOLib dev/TURN_BASED.md, "An approach"). The 0.05 m of "any amount" is
/// ours, against the floating point's noise.
const PLACE_NEAR: f32 = 4.0;
const PLACE_FAR_MOVE: f32 = 1.5;
const PLACE_NOISE: f32 = 0.05;
/// `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
const NO_SPACE: i32 = -5;
/// COMMAND_FAILED_NO_LINE_OF_SIGHT: a ranged approach given up for want of a sight (DAOLib dev/ABILITIES.md).
const NO_SIGHT: i32 = -6;
// A melee approach's arrival is `paragon_script::on_place` (the move update's WithinBand of the place, 0x007A9130);
// InMeleeReach is only its early way out (0x007AA749 on the first run, 0x007AA8CF before each re-path): a wolf's
// place (its `MeleeRingOffset` 0.4 in the stand radius) lies outside InMeleeReach by design, and the swing's
// InStrikingReach, a metre wider, lets the blow land from there (DAOLib dev/TURN_BASED.md).

/// Whether the approach's standing limit is the one second (`Stall::stood`'s `quick`): the combat data's first dword, the
/// combat state (`CCCreature::SetCombatState` 0x006AE0A0 stores it there), and the byte at +0xCFC both set, else doubled
/// (`0x007A9130`, `0x007A9812`-`0x007A9830`). The byte (`CCCreature::UpdateByte0xCFC` `0x006A42E0`, read whole) is
/// cleared; then, the creature's model object (`0x006958D0`: the `+0x70` holder's slot `0x60`, its `[+0x18]+4`) being
/// non-null (else it stays clear and nothing more is asked), it is set when that object's flag word has bit 0x20 (slot
/// `0xA4`, `0x0054F850` on GraphicsStructures::Object's +8 vtable: Object+0x260), or the `CAppearance` (`+0x7B0`) has
/// apr_base row 14 (`+0x58`: Wisp), or the visual effect whose id is at `+0xA08` (the selection ring `0x006A5F90` places,
/// `vfx_base` 30002 and up, from `0x006AAC50`) has that bit. The byte also lets the creature skip the update throttle
/// (`0x006A5200`). That bit 0x20 is the model drawn (as an emitter's `UpdateOnlyWhenVisible` reads it, DAOLib
/// dev/EFFECTS.md) is [I]; every creature here is taken as drawn, so the byte is set and the combat state decides.
fn fighting(world: &paragon_script::World, object: u32) -> bool {
    world
        .get(object)
        .and_then(|o| o.state.get("combat_state"))
        .is_some_and(|s| *s != 0)
}

/// Whether the path to `goal` is to be found again for a goal now at `now`.
fn goal_moved(goal: Option<Vec2>, here: Vec2, now: Vec2, melee: bool) -> bool {
    let Some(goal) = goal else {
        return true;
    };
    let moved = goal.distance(now);
    if !melee {
        moved > REPATH
    } else if here.distance(now) < PLACE_NEAR {
        moved > PLACE_NOISE
    } else {
        moved > PLACE_FAR_MOVE
    }
}

/// Whether a point may be a place on a melee ring for an attacker of PersonalSpace `space` (the exe's fit test,
/// `MeleeRing::PointFits` 0x007CB0E0: ground under a 60 degree slope, and no cell within the attacker's PersonalSpace
/// unwalkable or under a creature's stamp: IsFree 0x00A46FC0 with flags 1 and 0, `WalkGrid::is_free_with`; the radius is the
/// claim's `space`, passed by `MeleeRing::Claim` 0x007CC2B0 through `MeleeRing::StandPoint` 0x007CBA90, read 2026-10-24; the
/// slope is not tested). Any point where the level has no walk grid.
fn ring_fits(grid: Option<&crate::movement::walk::Grid>, p: [f32; 2], space: f32) -> bool {
    let Some(g) = grid else {
        return true;
    };
    g.0.is_free_with(Vec2::from_array(p), space, true, false)
}

/// The walls of a melee ring as `CCCreature::RefreshMeleeRing` (0x006AC510) asks the walk grid for them: the whole ring clear
/// (0x00A46FC0 with the ring's radius and flags 0 and 0) and a place's wedge clear (0x00A471E0, `WalkGrid::triangle_clear`).
/// Open everywhere where the level has no walk grid (as `ring_fits`).
fn ring_walls_refresh(grid: Option<&crate::movement::walk::Grid>, f: &mut paragon_script::Functions<'_>) {
    let ring_clear = |c: [f32; 2], r: f32| grid.is_none_or(|g| g.0.is_free_with(Vec2::from_array(c), r, false, false));
    let wedge_clear = |t: [[f32; 2]; 3]| grid.is_none_or(|g| g.0.triangle_clear(t.map(Vec2::from_array)));
    paragon_script::refresh_melee_bodies(
        f,
        &paragon_script::RingWalls {
            ring_clear: &ring_clear,
            wedge_clear: &wedge_clear,
        },
    );
}

/// The pathfinder's mover for a creature: its size is the creature's personal space (apr_base's PerSpace by its
/// appearance, `paragon_script::per_space`: the exe's vslot 0x9C, DAOLib's dev/PATHFINDING.md section 2), whether it is
/// wide follows from it (`Mover::is_wide`, section 12), and its class is the ghost flag (`creature+0xC90`: which of the
/// creature stamps it minds, `crate::movement::creature_stamps`).
pub(crate) fn mover_of(
    install: &daolib_sys::Index,
    world: &paragon_script::World,
    object: u32,
) -> crate::movement::walkgrid::Mover {
    let data = InstallData::new(install, None);
    let o = world.get(object);
    crate::movement::walkgrid::Mover {
        size: paragon_script::per_space_of(Some(&data), o.map_or(0, |o| o.appearance)),
        class: u8::from(o.is_some_and(crate::movement::creature_stamps::is_ghost)),
        // RequestPath's limit (0x0073EDEA): 0.003 s, twice that over AI level 3, counted in expansions.
        budget: Some(
            crate::movement::walkgrid::EXPANSIONS_IN_3_MS
                * if paragon_script::ai_level(world, object) <= 3 {
                    1
                } else {
                    2
                },
        ),
    }
}

/// A path for a creature, RequestPath's ends included (`WalkGrid::find_route_on`, 0x0073EA80): a start that was not
/// free and was moved by NearestFree puts the creature there, as SetPosition does (the script world's `placed`,
/// applied to its drawn place in the next frame by `places_to_world`).
fn find_route(
    world: &mut paragon_script::World,
    install: &daolib_sys::Index,
    grid: &crate::movement::walk::Grid,
    object: u32,
    from: Vec2,
    to: Vec2,
) -> Option<Vec<Vec3>> {
    match request_path(world, install, grid, object, from, to) {
        PathAnswer::Path { points, .. } => Some(points),
        PathAnswer::NoPath | PathAnswer::Barred { .. } => None,
    }
}

/// What a walker's path search answers ([`request_path`]).
enum PathAnswer {
    /// A path, the start first (one point: already there), first walked on the search's `call`th call (the first
    /// leg's 3, or the straight walk's 1 on the first: [`crate::movement::walkgrid::Route::call`]).
    Path { points: Vec<Vec3>, call: usize },
    /// No path (the answers 5 and 8, as `complete_no_path` ends a command with -4).
    NoPath,
    /// The answer 6, a shut door on the way (the creature's PathBlocker noted), on the search's `call`th call
    /// ([`crate::movement::walkgrid::Route::call`]).
    Barred { call: usize },
}

impl PathAnswer {
    /// The call of the search on which this answer comes: before it the walker's search answers 4, still searching
    /// (the setup's calls, 0x00A4D8E0, and the legs before a door's), and the move update neither walks nor counts the
    /// standing (0x007A9240 returns 0).
    fn call(&self) -> usize {
        match self {
            PathAnswer::Path { call, .. } | PathAnswer::Barred { call } => *call,
            PathAnswer::NoPath => 1,
        }
    }

    /// Whether a search that has had `calls` calls gives this answer now; else it answers 4.
    fn due(&self, calls: usize) -> bool {
        calls >= self.call()
    }

    /// The answer of a route ([`crate::movement::walkgrid::WalkGrid::find_route_on`]): none is no path, a barred one the 6.
    #[cfg(test)]
    fn of(route: Option<crate::movement::walkgrid::Route>) -> PathAnswer {
        match route {
            None => PathAnswer::NoPath,
            Some(r) if r.barred.is_some() => PathAnswer::Barred { call: r.call },
            Some(r) => PathAnswer::Path {
                points: r.points,
                call: r.call,
            },
        }
    }
}

/// What a walk is for, done once its search answers ([`step_search`]): the sub-action's own end of the move update's
/// answer.
enum Then {
    /// A move to a location (`location`, its goal kept for a retarget in place) or to a creature: sub-action 14 or 15.
    /// `retarget`: a move under way given a new goal in place, its walker going on along the old path while the new
    /// search answers 4, the new path swapped in when due.
    Move { location: bool, retarget: bool },
    /// A use's walk to its spot (ApproachMelee 0x007AA560), then sub-action 21's use; `retried` once the spot was asked
    /// again for a barred path whose blocker is the target.
    Use {
        target: u32,
        personal_space: f32,
        retried: bool,
    },
    /// A conversation's walk (sub-action 15, or 14 to a placeable), then sub-action 12's EVENT_TYPE_DIALOGUE; `reach`
    /// ends a walk to a creature within its reach.
    Talk {
        target: u32,
        file: String,
        reach: Option<(Vec2, f32)>,
    },
    /// A move to an object (sub-action 4 to a placeable, 15 to anything else), `within` its range of a creature, with
    /// its approach's `deadline`.
    Object {
        within: Option<(Vec2, f32)>,
        deadline: Option<f32>,
    },
    /// A move through several points (sub-action 52): the points after the first.
    Points { rest: Vec<Vec2> },
    /// A walk under way searched afresh to its goal for a creature in its way (state 2, the move update 0x007A9190): the
    /// same sub-action walks on along the new path, its standing count kept.
    Repath,
}

/// A walk's path search under way ([`Performer::searching`]).
struct Searching {
    /// The command whose sub-action asked: a search outlives no command.
    command: u64,
    /// The search's goal (its ends are kept while it answers 4: RequestPath 0x0073EA80 takes the controller's own
    /// start and goal while 0x0073D6E0 says a search is under way).
    goal: Vec3,
    /// The calls it has had.
    calls: usize,
    then: Then,
}

/// One update of a walk's search: the move update 0x007A9130 calls RequestPath 0x0073EA80 once (DAOLib
/// dev/PATHFINDING.md, "The move update's calls of RequestPath"). While the answer is not due ([`PathAnswer::call`]) it
/// answers 4: the walker stands, its standing not counted, and asks again on the next update from the same start. Once
/// due: a path is walked (the answers 1 and 3 walk, 0x007A935F); a 6 stops the walker and fails the command with -9 and
/// the creature's PathBlocker (0x007A92F8), the scripts' to answer (AI_DeterminePathBlockedAction's use of the door
/// and the command put back, DAOLib dev/PLACEABLES.md (b)); a 5 or 8 fails it with -4. The search reads the live grid at
/// each call, so a door opened by its USE before the call that would have barred it is open (#259, #263).
#[allow(clippy::too_many_arguments)]
fn step_search(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
) {
    let Some(mut search) = body.performer.searching.take() else {
        return;
    };
    let Some(command) = world.0.get(object).and_then(|o| o.current.as_ref()) else {
        return;
    };
    if command.id != search.command {
        return;
    }
    // #277: the sub-action's flag 1 and the combat state, for the run decided on the path found (`runs`).
    let (flag, fighting) = (run_flag(command), fighting(&world.0, object));
    // A move to a location retargeted while its search runs (the follow's, flag 3) starts a new search (0x007A9240:
    // MovementController::Free 0x00A625B0, then RequestPath afresh).
    if let Then::Move { location: true, .. } = search.then
        && let Some(to) = command.location.map(|l| Vec3::from_array(l.position))
        && to.truncate().distance(search.goal.truncate()) > 0.01
    {
        search.goal = to;
        search.calls = 0;
    }
    // ApproachMelee's and ApproachRanged's later runs give -10 for a timeout run out before the move update
    // (0x007A2210); the first run does not test it.
    if let Then::Object {
        deadline: Some(deadline),
        ..
    } = search.then
        && search.calls > 0
        && now >= deadline
    {
        world.0.complete(object, TIMEOUT);
        return;
    }
    search.calls += 1;
    // A fresh search (flag 3, or state 2) settles the blocked state for 200 ms (0x007A92A1-0x007A92A7). INFERRED for the
    // walks whose first run sets no flag 3 (the goal choosers of sub-actions 4 and 15 are taken to set it as 0x007A6CA0
    // does for 14).
    if search.calls == 1 {
        body.performer.blocked.searched();
    }
    let here = body.at.translation;
    let answer = grid.map_or(PathAnswer::NoPath, |g| {
        request_path(
            &mut world.0,
            install,
            g,
            object,
            here.truncate(),
            search.goal.truncate(),
        )
    });
    let retarget = matches!(search.then, Then::Move { retarget: true, .. });
    if !answer.due(search.calls) {
        if !retarget {
            body.walker.path.clear();
            body.walker.next = 0;
        }
        body.performer.searching = Some(search);
        return;
    }
    // A move under way that fails stops where it is, its pause playing (the retarget's: 0x00A62BC0, 0x006A9430).
    let fail = |world: &mut ScriptWorld, body: &mut Body<'_>| {
        body.performer.using = None;
        body.performer.talking = None;
        if body.performer.moving {
            body.performer.moving = false;
            body.performer.goal = None;
            body.stand();
        }
        world.0.complete_no_path(object);
    };
    let points = match answer {
        PathAnswer::Path { points, .. } => points,
        PathAnswer::Barred { .. } => {
            // ApproachMelee (0x007AA560, 0x007AA7D1): a -9 whose blocker (CCCreature::PathBlocker 0x006A7E10) is the
            // target itself, not a creature, asks the spot again with the 5th argument set (it skips the first
            // candidate's test; the far side's spot taken here, UseRing::retry, is inferred) and answers 0; the new
            // goal's search (flag 3, set by 0x007A6CA0 when its chooser succeeds, 0x007A6D82) starts on the next update.
            // A known difference: asked once here; the engine asks again on every such -9, and its int 3 = 1500 is a
            // countdown in ms between re-asks of the spot (5th argument 0) on the later runs, not ported.
            if let Then::Use {
                target,
                personal_space,
                retried: false,
            } = search.then
                && world.0.path_blockers.get(&object) == Some(&target)
                && let Some(g) = grid
                && let Some(spot) = world.0.get(target).and_then(|t| {
                    let ground = crate::movement::ground::current();
                    crate::world::doors::use_spot(install, &g.0, t, ground.as_ref(), here, personal_space, true)
                })
            {
                body.performer.searching = Some(Searching {
                    command: search.command,
                    goal: spot.extend(0.0),
                    calls: 0,
                    then: Then::Use {
                        target,
                        personal_space,
                        retried: true,
                    },
                });
                return;
            }
            fail(world, body);
            return;
        }
        PathAnswer::NoPath => {
            fail(world, body);
            return;
        }
    };
    let performer = &mut *body.performer;
    let walker = &mut *body.walker;
    match search.then {
        Then::Move { location, retarget } => {
            if retarget {
                // The new path in place of the old, the walk going on (the clip as it plays); none to walk, the move
                // ends as it arrives (its stop as a move's arrival plays it).
                performer.moving = true;
                performer.goal = location.then_some(search.goal);
                if points.len() < 2 {
                    walker.path.clear();
                    walker.next = 0;
                } else {
                    // #277: run or walk decided again on the new path (INFERRED: the flag-3 stop 0x006A9430 leaves the
                    // controller not moving, so the move update's SetMoving runs again, 0x007A9370).
                    walker.running = runs(flag, fighting, &points);
                    walker.path = points;
                    walker.next = 1;
                    // A new path starts the standing count again (0x007A9130).
                    performer.stall.restart(here.truncate().to_array());
                }
                return;
            }
            if points.len() < 2 {
                // Already there.
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // #34: kept for a retarget in place.
            performer.goal = location.then_some(search.goal);
            // A new path starts the standing count again (0x007A9130).
            performer.stall.restart(here.truncate().to_array());
            let way = walker.path.get(walker.next).map(|t| t.truncate() - here.truncate());
            performer.begin_move(walker, body.player, body.transitions, now, way);
        }
        Then::Use { target, .. } => {
            let spot = search.goal.truncate();
            if points.len() < 2 {
                // Already on the spot.
                use_placeable(world, install, cache, talks, target, object);
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            performer.using = Some((target, spot));
            if let Some((walk, rate)) = performer.cycle(walker.running) {
                body.transitions
                    .play(body.player, walk, MOVE_BLEND)
                    .repeat()
                    .set_speed(rate);
            }
        }
        Then::Talk { target, file, reach } => {
            // #277: decided on the path to the goal, before it is cut where the range is reached (the engine's goal,
            // MovementPath +0x30, is the chooser's, the band stopping the walk short of it).
            walker.running = runs(flag, fighting, &points);
            let points = match reach {
                Some((there, range)) => within(points, there, range),
                None => points,
            };
            if points.len() < 2 {
                speak_to(&mut world.0, target, object, file);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            performer.talking = Some((target, file));
            if let Some((walk, rate)) = performer.cycle(walker.running) {
                body.transitions
                    .play(body.player, walk, MOVE_BLEND)
                    .repeat()
                    .set_speed(rate);
            }
        }
        Then::Object {
            within: range,
            deadline,
        } => {
            // #277: decided on the path to the goal, before it is cut where the range is reached.
            walker.running = runs(flag, fighting, &points);
            let points = match range {
                Some((there, range)) => within(points, there, range),
                None => points,
            };
            if points.len() < 2 {
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            performer.deadline = deadline;
            if let Some((walk, rate)) = performer.cycle(walker.running) {
                body.transitions
                    .play(body.player, walk, MOVE_BLEND)
                    .repeat()
                    .set_speed(rate);
            }
        }
        Then::Repath => {
            if points.len() < 2 {
                // Already there: the walk ends as it arrives.
                walker.path.clear();
                walker.next = 0;
                return;
            }
            // #277: a search afresh (state 2's forced flag 3) decides again, as a retarget does (INFERRED, as there).
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            let way = walker.path.get(walker.next).map(|t| t.truncate() - here.truncate());
            performer.begin_move(walker, body.player, body.transitions, now, way);
        }
        Then::Points { rest } => {
            let mut path = points;
            let mut from = search.goal.truncate();
            let mut whole = true;
            for goal in rest {
                match grid.and_then(|g| find_route(&mut world.0, install, g, object, from, goal)) {
                    Some(leg) => {
                        path.extend(leg.into_iter().skip(usize::from(!path.is_empty())));
                        from = goal;
                    }
                    None => whole = false,
                }
            }
            if !whole || path.len() < 2 {
                world.0.complete(object, if whole { SUCCESSFUL } else { -4 });
                return;
            }
            // #277: INFERRED: decided once on the whole way (sub-action 52, 0x007A9BD0, which calls the move update at
            // 0x007A9E46 and 0x007AA05D, is not read: whether it decides again at each place).
            walker.running = runs(flag, fighting, &path);
            walker.path = path;
            walker.next = 1;
            performer.moving = true;
            if let Some((walk, rate)) = performer.cycle(walker.running) {
                body.transitions
                    .play(body.player, walk, MOVE_BLEND)
                    .repeat()
                    .set_speed(rate);
            }
        }
    }
}

/// [`find_route`] with the answer 6's call kept, for a caller that asks again each update while the search answers 4.
fn request_path(
    world: &mut paragon_script::World,
    install: &daolib_sys::Index,
    grid: &crate::movement::walk::Grid,
    object: u32,
    from: Vec2,
    to: Vec2,
) -> PathAnswer {
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.path_blockers.remove(&object);
    // RequestPath lifts the mover's own stamp before it searches and puts it back after, whatever the answer (0x0073ED63,
    // 0x0073EF7B): its search reads the grid without it, and the stamp stays as the creature's life leaves it.
    let lifted = grid.0.lifted(object);
    let Some(route) = lifted.as_ref().unwrap_or(&grid.0).find_route_on(
        from,
        to,
        mover_of(install, world, object),
        crate::movement::ground::current().as_ref(),
    ) else {
        return PathAnswer::NoPath;
    };
    if let Some(barred) = route.barred {
        // Answer 6: no path; the creature's PathBlocker names the placeable over the barred cell, the object
        // COMMAND_COMPLETE (-9) then carries (a stand-in cell of the stamps, see WalkGrid::stamper).
        let (row, column) = grid.0.cell_of(barred);
        let blocker = grid.0.stamper(row, column).unwrap_or(paragon_script::OBJECT_INVALID);
        world.path_blockers.insert(object, blocker);
        debug!("object {object}: path from {from:?} to {to:?} barred at {barred:?}, blocker {blocker}");
        return PathAnswer::Barred { call: route.call };
    }
    if let Some(start) = route.moved_start {
        if let Some(o) = world.get_mut(object) {
            o.position = [start.x, start.y, route.points[0].z];
        }
        if !world.placed.contains(&object) {
            world.placed.push(object);
        }
    }
    PathAnswer::Path {
        points: route.points,
        call: route.call,
    }
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot`): none where
/// the ring has no room.
fn melee_place(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&crate::movement::walk::Grid>,
    attacker: u32,
    target: u32,
) -> Option<Vec2> {
    with_functions(world, install, cache, talks, |f| {
        let space = paragon_script::per_space(f, attacker);
        paragon_script::melee_ring_spot(f, attacker, target, true, &|p| ring_fits(grid, p, space))
    })
    .map(Vec2::from_array)
}
/// An approach's timeout (`COMMAND_FAILED_TIMEOUT`, -10), only where the command carries one in its float 5 (DAOLib
/// dev/TURN_BASED.md, "What ends an approach otherwise": `WR_AddCommand` gives the AI's commands 10 s, 5 s or 1 s and
/// followers' none; counted from the approach's first run, the creature's +0xCEC). With none, nothing but the standing
/// counter (-4) and the ring (-5) end it. Seen in play: the AI's attacks and abilities ending -10 after 1.00 s.
fn approach_timeout(command: &CommandData) -> Option<f32> {
    command.floats.get(5).copied().filter(|t| *t > 0.0)
}
const TIMEOUT: i32 = -10;

/// A creature's attack command under way.
struct AttackState {
    /// The command's id, to see it has not been cleared under the attack.
    command: u64,
    target: u32,
    started: f32,
    /// The approach's timeout, the command's float 5 ([`approach_timeout`]).
    timeout: Option<f32>,
    /// Where the approach is walking to (its place on the target's melee ring when the path was found).
    goal: Option<Vec2>,
    /// A path search still answering 4 (RequestPath 0x0073EA80 called once an update by the move update 0x007A9130):
    /// the goal it keeps (new ends only when the walker is idle) and the calls it has had ([`request_path`]).
    search: Option<(Vec2, usize)>,
    /// How long the walker has stood (the approach's counter, `paragon_script::Stall`).
    stall: paragon_script::Stall,
    /// A ranged approach's band (sub-action 15, DAOLib dev/TURN_BASED.md:194; the AIMaster time slice :209): the target's place stored at the first run (vec 1)
    /// and the sub-action's float 2, written then as range - least and after that only by the cut, never by a re-path.
    band: Option<(Vec2, f32)>,
    swing: Option<SwingState>,
}

/// anim_base's `Aim` and `Fire`, the steps 37 of a ranged shot (`0x007A4DD0`, DAOLib src/dao/Animation.cpp).
const AIM: i32 = 249;
const FIRE: i32 = 243;
/// anim_base's `Withdraw`, Fire's `TransitionTo` (Fire 243 -> 248 -> 1, the pause, which loops): the Fire step runs on into it
/// (`AnimationStepLength`, 0x006957A0: the clip plus what it runs on into, up to the first loop; DAOLib dev/ANIMATION.md and
/// src/dao/Animation.cpp). Bow: Fire 0.433 s + Withdraw 0.333 s = the 766 ms seen in play.
const WITHDRAW: i32 = 248;
/// anim_base's `Aim Loop`, Aim's TransitionTo (a loop): what a shot holds through SetAimLoopDuration's wait. Seen in play
/// (Eluvian's animation.played, a bandit archer at 8 m): Aim 249 at 1.044 for 1.50 s, Aim Loop 242 for 0.30 s, Fire 243 for
/// 0.43 s, Withdraw 248 for 0.33 s, Pause; the arrow's attack_impact about 0.1 s after Fire begins.
const AIM_LOOP: i32 = 242;

/// The swing played: the scripts' results, when it lands and when it ends.
struct SwingState {
    swing: paragon_script::Swing,
    /// A melee swing (the evade's gate: not a shot).
    melee: bool,
    /// The clip's AttackImpactReaction (event 2): when the target reacts to a miss, and whether it has.
    react_at: Option<f32>,
    reacted: bool,
    /// The blows of the swing, each at its clip event (a shot's one arrow: every hand).
    impacts: Vec<Impact>,
    until: f32,
    /// The clips that follow the first, in order: when each begins, its animation row (found in the figure's clips when it
    /// plays), whether it loops and its fade in (a shot's Aim Loop, Fire and Withdraw).
    steps: Vec<(f32, i32, bool, Duration)>,
    /// A shot's projectile, for its sounds: none for a swing or a weapon without one.
    shot: Option<Shot>,
}

/// One AttackImpact of a swing: when it falls, the hand whose record it raises (none: every hand's, a shot's), and whether it has.
struct Impact {
    at: f32,
    hand: Option<usize>,
    done: bool,
}

/// A ranged attack's projectile, heard (creature_sound's `ProjectileSound`): its prj_base row, when it leaves (Fire's
/// ProjectileFire event), how long it flies, and whether it has left.
struct Shot {
    row: i32,
    launch_at: f32,
    seconds: f32,
    launched: bool,
    /// The row's flight, and the distance the arrow must fly before its static test runs (`arrow_sweep_skip`).
    flight: Option<paragon_script::Flight>,
    skip: f32,
    /// The arrow in flight once launched, the time of its last step, whether it has reached its aim, and where it was
    /// stopped by a wall or an object (the host draws it stuck there: `ProjectilePhase::Arrived`).
    arrow: Option<paragon_script::Arrow>,
    last: f32,
    arrived: bool,
    stuck: Option<paragon_script::ArrowStop>,
    /// A miss's fixed destination (`paragon_script::miss_destination`, 0x007E76D0): the arrow flies straight at it, not at the
    /// target, and its impact comes where a wall stops it (DAOLib dev/COMBAT.md:177).
    miss: Option<[f32; 3]>,
    /// When the arrow is made and held at the shooter's Prop01 (the shot's ProjectileLoad, 0x007E6F70), and whether it is:
    /// drawn from then (arrows.rs).
    load_at: Option<f32>,
    held: bool,
}

impl Shot {
    /// The arrow's own key among the shooter's (arrows.rs): its launch time.
    fn key(&self) -> u32 {
        self.launch_at.to_bits()
    }
}

/// Stand-in where the shooter has no Prop01 node posed (`CreatureData::prop01` is the arrow's launch, 0x007E80E0): its
/// height measured from vanilla's sweep watch (DAOLib #229, hurlock archers: the first rays at z 0.92 to 0.95).
const ARROW_LAUNCH_HEIGHT: f32 = 0.95;
/// Stand-in where the target has no CrustHook1 posed (`crust_nodes`, the aim's hook, 0x007E6F00): measured the same way
/// (rays ending at z 1.35 to 1.40 over a human hero's feet).
const ARROW_AIM_HEIGHT: f32 = 1.4;

/// The aim point of an arrow at a target: its CrustHook1 as the host last posed it (the hook the projectile sets as its aim,
/// 0x007E6F4A), else its feet plus the stand-in height. None where the target is gone.
fn arrow_aim_of(world: &World, target: u32) -> Option<[f32; 3]> {
    world.get(target).map(|o| {
        o.creature.crust_nodes.iter().find(|(id, _)| *id == 1).map_or(
            [o.position[0], o.position[1], o.position[2] + ARROW_AIM_HEIGHT],
            |(_, at)| *at,
        )
    })
}

/// Whether a ranged use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach
/// (sub-action 15) and a projectile ability's (the same sub-action, its flag 7): a creature target by the eye-to-eye
/// ray of the attack's own ends (mask 0x24, creatures not blocking); a placeable by the placeable branch's ray (mask 4, `Ground::placeable_clear`),
/// from the attacker's eye to its place. Clear where the level has no collision.
fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    world: &World,
    attacker: u32,
    target: u32,
    ends: Option<([f32; 3], [f32; 3])>,
) -> bool {
    ground.is_none_or(|g| match (world.get(attacker), world.get(target)) {
        // A creature target: the attack's own ray (`paragon_script::attack_sight_ends`), not perception's.
        (Some(_), Some(t)) if ends.is_some() => {
            let (from, to) = ends.unwrap_or_default();
            g.attack_sight(from, to, target, t.position)
        }
        (Some(a), Some(t)) if t.kind != paragon_script::ObjectType::Creature => g.placeable_clear(
            [a.position[0], a.position[1], a.position[2] + paragon_script::EYE_HEIGHT],
            t.position,
            target,
        ),
        _ => g.sees(world, attacker, target),
    })
}

/// What an attack needs of the frame besides the attacker's own components.
struct Attacking<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    ms: f32,
    grid: Option<&'a crate::movement::walk::Grid>,
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    trace: &'a mut ScriptTrace,
    log: bool,
    /// The projectiles' sounds of the frame, written once the creatures are done.
    shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    /// The arrows of the frame, for their drawing (arrows.rs).
    arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
}

impl Attacking<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    /// The attack ends with a status: the command completed (if it is still the one under way),
    /// the creature stopped and standing.
    fn end(&mut self, object: u32, status: i32, body: &mut Body<'_>) {
        let command = body.performer.attack.take().map(|a| a.command);
        self.world.0.melee.release(object, None);
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if command.is_some() && command == current {
            self.world.0.complete(object, status);
        }
        body.stand();
        let now = self.now;
        self.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    }

    /// One frame of a creature's attack: its approach, its swing, or its end.
    fn carry_out(&mut self, object: u32, body: &mut Body<'_>) {
        let now = self.now;
        let Some(state) = body.performer.attack.as_mut() else {
            return;
        };
        let target = state.target;
        // Cleared under it (ClearAllCommands, a deathblow put in front): nothing more to do.
        let current = self
            .world
            .0
            .get(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| (c.id, c.kind));
        if current.map(|c| c.0) != Some(state.command) {
            body.performer.attack = None;
            self.world.0.melee.release(object, None);
            // An ability put in its place plays its own clips, perhaps already this frame (`use_abilities`): standing here
            // would put the pause over its cast (Wynne's Glyph of Paralysis ordered over her attack showed no Cast Area 247).
            // So does an ExecuteEffect (its effect's pose, `effect_poses`).
            if current.is_some_and(|c| c.1 == USE_ABILITY || c.1 == paragon_script::EXECUTE_EFFECT) {
                body.walker.path.clear();
                body.walker.next = 0;
            } else {
                body.stand();
            }
            self.say(format!("{now:.2} s: object {object}'s attack is cleared"));
            return;
        }
        // The swing: its impact (stand-in: at a fixed fraction of it), then its end.
        if let Some(s) = state.swing.as_mut() {
            while let Some(&(at, row, repeat, blend)) = s.steps.first()
                && now >= at
            {
                s.steps.remove(0);
                if let Some(&(node, _)) = body.performer.clips.get(&row) {
                    let active = body.transitions.play(body.player, node, blend);
                    if repeat {
                        active.repeat();
                    }
                }
            }
            if !s.reacted
                && let Some(at) = s.react_at
                && now >= at
            {
                s.reacted = true;
                if s.swing.missed() {
                    body.performer.evade_for = Some(target);
                }
            }
            // Made at the shot's ProjectileLoad and held at the hand until it leaves (0x007E6F70; HideLaunch, the
            // alpha 0 while held, is off for arrows and bolts).
            if let Some(shot) = s.shot.as_mut()
                && !shot.launched
                && shot.load_at.is_some_and(|t| now >= t)
                && now < shot.launch_at
            {
                shot.held = true;
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key(),
                    row: shot.row,
                    phase: crate::render::arrows::ArrowPhase::Held,
                });
            }
            if let Some(shot) = s.shot.as_mut()
                && !shot.launched
                && now >= shot.launch_at
            {
                shot.launched = true;
                shot.last = now;
                let speed = shot.flight.map_or(60.0, |f| f.initial);
                shot.arrow = self.world.0.get(object).map(|o| {
                    paragon_script::Arrow::new(
                        o.creature.prop01.unwrap_or([
                            o.position[0],
                            o.position[1],
                            o.position[2] + ARROW_LAUNCH_HEIGHT,
                        ]),
                        speed,
                    )
                });
                // A miss (result 3 alone) is retargeted at the release (0x007E822A -> 0x007E76D0): a fixed point past the target.
                if s.swing.hands[0].result == paragon_script::RESULT_MISS
                    && let (Some(arrow), Some(aim)) = (shot.arrow, arrow_aim_of(&self.world.0, target))
                {
                    let angle = self.world.0.random_below(180) as f32;
                    let unit = self.world.0.random_below(32768) as f32 / 32767.0;
                    shot.miss = Some(paragon_script::miss_destination(arrow.at, aim, angle, unit));
                    // The impact comes when the arrow stops, not at the planned time.
                    for i in s.impacts.iter_mut() {
                        i.at = f32::INFINITY;
                    }
                }
                // Projectile Fire spends a real arrow and makes ammunition where the slot is empty.
                with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_script::shot_fired(f, object)
                });
                let at = |id: u32| {
                    self.world
                        .0
                        .get(id)
                        .map(|o| Vec3::from_array(o.position) + Vec3::Z * PROJECTILE_HEIGHT)
                };
                if let (Some(from), Some(to)) = (at(object), at(target)) {
                    self.shots.push(crate::audio::creature_sound::ProjectileSound {
                        shooter: object,
                        target,
                        row: shot.row,
                        phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                            from,
                            to,
                            seconds: shot.seconds,
                        },
                    });
                }
            }
            // The arrow's steps (0x007E9170, DAOLib dev/COMBAT.md:152): each frame it re-reads its aim, moves toward it at the
            // flight's speed and sweeps the step (0x007E8C10, `paragon_script::Arrow::step`); a stop makes the swing's hits BLOCKED
            // and the impact comes at once, at the hit point. At the planned impact an arrow not yet there finishes its path.
            if let Some(shot) = s.shot.as_mut()
                && shot.launched
                && !shot.arrived
                && shot.stuck.is_none()
                && let Some(mut arrow) = shot.arrow
                && let Some(aim) = shot.miss.or_else(|| arrow_aim_of(&self.world.0, target))
            {
                let due = shot.miss.is_none() && s.impacts.first().is_some_and(|i| now >= i.at);
                let dt = (now - shot.last).max(0.0);
                shot.last = now;
                let ground = self.ground;
                let ray = |a: [f32; 3], b: [f32; 3], m: u32| ground.and_then(|g| g.arrow_ray(a, b, m));
                // With a miss's target id -1 the original target is not excluded from the sweep (0x007E8CF9).
                let ignored = if shot.miss.is_some() {
                    paragon_script::OBJECT_INVALID
                } else {
                    target
                };
                let before = Vec3::from_array(arrow.at);
                let (stop, arrived) = match shot.flight.as_ref().filter(|_| !due) {
                    Some(flight) => arrow.fly(flight, dt, aim, shot.skip, object, ignored, ray),
                    // At the planned impact (or with no row read) the arrow finishes its path in one step.
                    None => arrow.step(aim, f32::MAX, shot.skip, object, ignored, ray),
                };
                shot.arrow = Some(arrow);
                shot.arrived = arrived || due;
                // Its drawing: turned along its flight (0x007E9170), the step's way, or toward its aim before it moves.
                let at = Vec3::from_array(arrow.at);
                let heading = (at - before)
                    .try_normalize()
                    .or_else(|| (Vec3::from_array(aim) - at).try_normalize())
                    .unwrap_or(Vec3::Y);
                let phase = if stop.is_some() || shot.arrived {
                    // At the arrival (0x007E90B0) it sticks into the object it ends on when there is one (0x007E79D0): a
                    // creature hit (the attack's target), or an object a stop struck, kept where it stopped (its result 5,
                    // or a miss's 3). A wall leaves no object (the stop's id unwritten, a float's bits: no object); a
                    // miss's flight has none (its target -1).
                    let (target, kept) = match stop {
                        Some(stop) => (stop.object, true),
                        None if shot.miss.is_some() => (None, true),
                        None => (Some(target), false),
                    };
                    crate::render::arrows::ArrowPhase::Arrived {
                        at,
                        heading,
                        target,
                        kept,
                    }
                } else {
                    crate::render::arrows::ArrowPhase::Flying { at, heading }
                };
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key(),
                    row: shot.row,
                    phase,
                });
                if shot.miss.is_some() {
                    // The command goes on while the arrow flies; one past 1000 m is removed with no impact (0x007E9630).
                    s.until = s.until.max(now + 0.1);
                    if arrived && stop.is_none() {
                        for i in s.impacts.iter_mut() {
                            i.done = true;
                        }
                    }
                }
                if let Some(stop) = stop {
                    shot.stuck = Some(stop);
                    // A wall's surface sounds at the static hit, before the arrival (0x007E8CCE calls 0x007E67F0).
                    if let Some(surface) = stop.surface {
                        self.shots.push(crate::audio::creature_sound::ProjectileSound {
                            shooter: object,
                            target,
                            row: shot.row,
                            phase: crate::audio::creature_sound::ProjectilePhase::Wall {
                                at: Vec3::from_array(stop.point),
                                surface,
                            },
                        });
                    }
                    // A miss stays a miss (only a non-3 becomes 5); a wall behind it is struck all the same.
                    if shot.miss.is_none() {
                        paragon_script::block_arrow(&mut s.swing);
                    }
                    for i in s.impacts.iter_mut().filter(|i| !i.done) {
                        i.at = i.at.min(now);
                    }
                    let line = format!(
                        "{now:.2} s: object {object}'s arrow is stopped at {:?} by {:?}, {:.1} m flown",
                        stop.point, stop.object, arrow.flown
                    );
                    self.say(line);
                }
            }
            for i in 0..s.impacts.len() {
                if s.impacts[i].done || now < s.impacts[i].at {
                    continue;
                }
                s.impacts[i].done = true;
                // An impact raises the blow of its own hand; a hand with no record raises none (the demon's "|Left" clips).
                let blow = s.impacts[i]
                    .hand
                    .map_or_else(|| s.swing.clone(), |h| s.swing.of_hand(h));
                if let Some(shot) = s.shot.as_ref() {
                    // The arrow's impact is the target's when it struck it (0x007E90B0; a miss flies past, a block stops short).
                    let hit = blow.hands.first().is_some_and(|h| !matches!(h.result, 0 | 3 | 5 | 8));
                    self.shots.push(crate::audio::creature_sound::ProjectileSound {
                        shooter: object,
                        target,
                        row: shot.row,
                        phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit },
                    });
                }
                paragon_script::attack_impact(&mut self.world.0, object, target, &blow);
                // The weapons' on-hit events of the landed blows (item_props.rs).
                let data = InstallData::new(self.install, self.talks);
                let mut functions = paragon_script::Functions::new(&mut self.world.0);
                functions.data = Some(&data);
                paragon_script::landed_blow(&mut functions, object, target, &blow, s.shot.is_some());
                let results: Vec<i32> = blow.hands.iter().map(|h| h.result).collect();
                self.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
            }
            if now >= s.until {
                self.end(object, SUCCESSFUL, body);
            }
            return;
        }
        // The target gone or dead: COMMAND_FAILED_TARGET_DESTROYED.
        let Some(there) = self
            .world
            .0
            .get(target)
            .filter(|_| !self.world.0.creature_dead(target))
            .map(|o| Vec3::from_array(o.position))
        else {
            self.end(object, paragon_script::TARGET_DESTROYED, body);
            return;
        };
        let here = body.at.translation;
        // The approach is the weapon's: sub-action 15 (0x007AA200) for a ranged weapon, in range when the target is
        // within its Range (the attack command's own test, `ranged_range`), else a walk toward the target; else
        // sub-action 4 (0x007AA560), the target asked for the attacker's place on its melee ring on every update,
        // claiming it (-5 where the ring has no room); in reach is InMeleeReach, the centres within both spaces and
        // 1.2 m and the attacker within 1.25 m of the place; else it walks to the place, found again as
        // `goal_moved` says.
        let ranged = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_script::ranged_range(f, object)
        });
        let (arrived, goal) = if let Some(range) = ranged {
            // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the
            // level's collision. In the band without one the stop distance is cut by 1 m an update and the walk goes
            // on; once a cut would bring it to both spaces the walk is given up as an arrival (`paragon_script::sight_cut`):
            // the move update 0x007A9130, called by sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when
            // the flags' bit 4 is set (0x007A973E, 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach
            // answers 1 and the attack goes on to its turn and its shot step, which tests the sight again (below).
            // A creature target: the eye-to-eye ray (mask 0x24, creatures not blocking); a placeable: the placeable
            // branch's ray (mask 4, `Ground::placeable_clear`), from the attacker's eye to its place.
            let ends = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_script::attack_sight_ends(f, object, target)
            });
            let sight = shot_sight(self.ground, &self.world.0, object, target, ends);
            let spaces = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_script::ranged_spaces(f, object, target)
            });
            // The first run stores the target's place (vec 1) and sets float 2 = range - least (0x007AA2B4..0x007AA3D5); the
            // band test measures to that stored place, not the moving target, and float 2 is only ever cut after that.
            let (vec1, float2) = *state.band.get_or_insert((there.truncate(), range - spaces));
            let within = paragon_script::within_band(here.truncate().to_array(), vec1.to_array(), float2, 0.0);
            let (arrived, new_float2, gave_up) = paragon_script::ranged_run(within, sight, float2, spaces);
            state.band = Some((vec1, new_float2));
            (arrived || gave_up, there.truncate())
        } else {
            let Some(place) = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid,
                object,
                target,
            ) else {
                self.end(object, NO_SPACE, body);
                return;
            };
            let arrived = paragon_script::on_place(here.truncate().to_array(), place.to_array())
                || with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_script::in_melee_reach(f, object, target, place.to_array())
                });
            (arrived, place)
        };
        if !arrived {
            if state.timeout.is_some_and(|t| now - state.started > t) {
                self.end(object, TIMEOUT, body);
                return;
            }
            let walked = body.walker.next >= body.walker.path.len();
            let moved = goal_moved(state.goal, here.truncate(), goal, ranged.is_none());
            if state.search.is_some() || walked || moved {
                // A search under way keeps its goal (RequestPath 0x0073EA80: new ends only when the walker is idle) and
                // has one call more each update. Its answer 6 comes from the leg that ends on the door (0x00A4D1F0), on
                // the call `Route::call` says, and a path's first walk on its first leg's call (after the setup's calls,
                // 0x00A4D8E0; a straight walk's on the first); until then it answers 4, and the move update (0x007A9130) neither walks nor
                // counts the standing (it returns before 0x007A93D5) and asks again on the next update. So a door opened
                // meanwhile is not in the way: the use before the attack (AI_DeterminePathBlockedAction,
                // ai_main_h_2.nss:240, puts CommandUseObject and then the previous command) ends as EVENT_TYPE_USE is
                // queued (sub-action 21, DAOLib dev/PLACEABLES.md (b)), and the door's script opens it at the next update's
                // event pass (AIMaster::Update before the objects' updates, 0x0064B010), before the search's next call.
                let (goal, calls) = state.search.map_or((goal, 1), |(g, c)| (g, c + 1));
                let answer = self.grid.map_or(PathAnswer::NoPath, |g| {
                    request_path(&mut self.world.0, self.install, g, object, here.truncate(), goal)
                });
                if !answer.due(calls) {
                    state.search = Some((goal, calls));
                    body.walker.path.clear();
                    body.walker.next = 0;
                    return;
                }
                state.search = None;
                match answer {
                    PathAnswer::Path { points: path, .. } if path.len() >= 2 => {
                        // #277: run or walk, decided where the walk starts (the move update's SetMoving, 0x007A93D0, is
                        // called when NextWaypoint answers 0 or the controller is not moving, 0x00A630E0): the melee
                        // approach's flag 1 is set, the ranged one's not (`Commands::AttackStep` 0x00742FD0), so a ranged
                        // approach runs only in combat. A path found again while walking keeps the walk's state
                        // (INFERRED: 0x00A630E0's flags +0x75/+0x76 read as "moving").
                        if walked {
                            body.walker.running = runs(ranged.is_none(), fighting(&self.world.0, object), &path);
                            self.say(format!(
                                "{now:.2} s: object {object} {} its approach ({} points, ranged {}, speeds {:.2}/{:.2})",
                                if body.walker.running { "runs" } else { "walks" },
                                path.len(),
                                ranged.is_some(),
                                body.walker.walk_speed,
                                body.walker.run_speed,
                            ));
                        }
                        if state.goal.is_none()
                            // `Performer::cycle`, its fields apart (the attack's state is borrowed).
                            && let Some((walk, rate)) = if body.walker.running {
                                body.performer.run.or(body.performer.walk)
                            } else {
                                body.performer.walk
                            }
                        {
                            body.transitions
                                .play(body.player, walk, MOVE_BLEND)
                                .repeat()
                                .set_speed(rate);
                        }
                        state.goal = Some(goal);
                        state.stall.restart(here.truncate().to_array());
                        body.walker.path = path;
                        body.walker.next = 1;
                    }
                    _ => {
                        self.end(object, self.world.0.no_path_status(object), body);
                        return;
                    }
                }
            }
            // Standing too long fails the approach (0x007A9130): -4 as no path does.
            if state.stall.stood(
                here.truncate().to_array(),
                self.ms,
                fighting(&self.world.0, object),
                paragon_script::ai_level(&self.world.0, object),
            ) {
                self.end(object, -4, body);
            }
            return;
        }
        // In reach: stop, face the target (stand-in: at once), and let the scripts resolve the
        // blow.
        body.walker.path.clear();
        body.walker.next = 0;
        let way = there.truncate() - here.truncate();
        if way.length_squared() > 1e-6 {
            body.walker.facing = f32::atan2(-way.x, way.y);
        }
        let resolved = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_script::attack_pending(f, object, target, ranged.is_some())
        });
        let swing = match resolved {
            Ok(swing) => swing,
            Err(status) => {
                self.end(object, status, body);
                return;
            }
        };
        if ranged.is_some() {
            // The shot's step (sub-action 2, 0x007A6490) runs COMMAND_PENDING and then 0x007A4DD0, which queues the Aim, the
            // aim and the Fire (37, 6, 37) only when `Combat::LineOfSight` (0x0067C750, no start point given) sees the
            // target. Unseen, nothing is queued: the step answers 1, the command has no sub-actions left and ends with
            // success at the next step (StepCommands 0x0073D320, ClearCurrentCommand(1, ...)), no shot made.
            let ends = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_script::attack_sight_ends(f, object, target)
            });
            if !shot_sight(self.ground, &self.world.0, object, target, ends) {
                self.end(object, SUCCESSFUL, body);
                return;
            }
            self.shoot(object, target, swing, body);
            return;
        }
        // The swing's clip (stand-in: Attack v1, or Miss v1 when every hand misses) and length:
        // the scripts' SetAttackDuration for a humanoid (taken as armed: weapons are not equipped
        // yet), else the clip's own less a fifth, else a default.
        // Which hands landed, for a dual wielder (0x006A40D0): bit 0 the main hand, bit 1 the off hand's.
        let landed = |h: usize| matches!(swing.hands[h].result, 1 | 2 | 3 | 9);
        let mask = if body.performer.dual_wield {
            u8::from(landed(0)) | (u8::from(landed(1)) << 1)
        } else {
            3
        };
        let row = body.performer.pick_swing(swing.missed(), mask.max(1));
        let clips = &body.performer.clips;
        // The row played: the picked one, else Attack v1 (the creature has no clip for the pick).
        let row = if clips.contains_key(&row) { row } else { ATTACK_SWING };
        let clip = clips.get(&row).copied();
        let humanoid = self
            .world
            .0
            .get(object)
            .and_then(|o| o.state.get("humanoid"))
            .is_some_and(|h| *h != 0);
        // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0, `paragon_script::swing_timing`).
        let timing = paragon_script::swing_timing(
            swing.duration,
            clip.map(|(_, length)| length),
            humanoid,
            SWING_SECONDS,
            BLEND.as_secs_f32(),
        );
        let (seconds, speed) = (timing.seconds, timing.speed);
        let fade = Duration::from_secs_f32(timing.fade);
        let pause = body.performer.pause;
        match clip {
            Some((node, _)) => _ = body.transitions.play(body.player, node, fade).set_speed(speed),
            None => _ = body.transitions.play(body.player, pause, BLEND).repeat(),
        }
        // The blow lands at the clip's AttackImpact event, over the speed (the two-handed swings' too: event 1 at
        // 1.07 to 1.27 s); a clip whose events cannot be read at a fraction of the swing.
        let events = body.performer.swing_events.get(&row);
        let impacts: Vec<Impact> = match events.filter(|e| !e.impacts.is_empty()) {
            Some(e) => e
                .impacts
                .iter()
                .map(|&(t, hand)| Impact {
                    at: now + t / speed,
                    hand: Some(hand),
                    done: false,
                })
                .collect(),
            None => vec![Impact {
                at: now + seconds * IMPACT_AT,
                hand: Some(0),
                done: false,
            }],
        };
        let react = events.and_then(|e| e.react).map(|t| t / speed);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} swings at {target}: {results:?} for {seconds:.2} s, row {row}"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                melee: true,
                react_at: react.map(|t| now + t),
                reacted: false,
                impacts,
                until: now + seconds,
                steps: Vec::new(),
                shot: None,
            });
        }
    }
}

impl Attacking<'_> {
    /// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2 then the
    /// steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp): `Aim` (249) for the scripts' attack time where they
    /// set one (SetAttackDuration, for a humanoid), else at its own length; the aim wait, SetAimLoopDuration's
    /// seconds; then `Fire` (243) at its own length. A creature with no clip for a step spends no time on it.
    /// Stand-in: the impact is made at Fire's ProjectileFire event (else half of it) rather than by an arrow in
    /// flight (the weapon's ammunition is not read for its projectile).
    fn shoot(&mut self, object: u32, target: u32, swing: paragon_script::Swing, body: &mut Body<'_>) {
        let now = self.now;
        let clips = &body.performer.clips;
        let (aim, fire) = (clips.get(&AIM).copied(), clips.get(&FIRE).copied());
        let aim_seconds = match (swing.duration.filter(|d| *d > 0.0), aim) {
            (Some(d), _) => d,
            (None, Some((_, length))) => length,
            (None, None) => 0.0,
        };
        let aim_speed = match (swing.duration.filter(|d| *d > 0.0), aim) {
            (Some(d), Some((_, length))) => (length / d).max(0.1),
            _ => 1.0,
        };
        let wait = swing.aim_loop.unwrap_or(0.0).max(0.0);
        let fire_at = now + aim_seconds + wait;
        // The Fire step is the clip and its Withdraw (StepLength); the shot ends with it. The projectile leaves at Fire's own
        // ProjectileFire event.
        let fire_clip = fire.map_or(0.0, |(_, length)| length);
        let withdraw = if fire.is_some() {
            clips.get(&WITHDRAW).map_or(0.0, |(_, length)| *length)
        } else {
            0.0
        };
        let fire_seconds = fire_clip + withdraw;
        let launched = body
            .performer
            .cast_events
            .get(&FIRE)
            .and_then(|e| e[2])
            .unwrap_or(fire_clip * IMPACT_AT);
        // The arrow is made at the shot's ProjectileLoad event (9), Aim's (played at its speed) or else Fire's, and held
        // at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
        let load_at = match (
            body.performer.cast_events.get(&AIM).and_then(|e| e[1]),
            body.performer.cast_events.get(&FIRE).and_then(|e| e[1]),
        ) {
            (Some(t), _) if aim.is_some() => Some(now + t / aim_speed),
            (_, Some(t)) => Some(fire_at + t),
            _ => None,
        };
        // The projectile's flight (prj_base's, the weapon's projectile) from the launch to the blow.
        let (flight, row, arrow_flight, arrow_skip) =
            with_functions(self.world, self.install, self.cache, self.talks, |f| {
                (
                    paragon_script::ranged_flight_seconds(f, object, target),
                    paragon_script::ranged_projectile(f, object),
                    paragon_script::ranged_flight(f, object),
                    paragon_script::arrow_sweep_skip(paragon_script::per_space(f, object)),
                )
            });
        // What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each a
        // clip's TransitionTo (the animation set's, at 3.0), Fire the step's own play.
        let mut steps = Vec::new();
        if wait > 0.0 && aim.is_some() && clips.contains_key(&AIM_LOOP) {
            steps.push((now + aim_seconds, AIM_LOOP, true, TRANSITION_BLEND));
        }
        if let Some((_, length)) = fire {
            steps.push((fire_at, FIRE, false, BLEND));
            if clips.contains_key(&WITHDRAW) {
                steps.push((fire_at + length, WITHDRAW, false, TRANSITION_BLEND));
            }
        }
        let pause = body.performer.pause;
        match aim {
            Some((node, _)) => _ = body.transitions.play(body.player, node, BLEND).set_speed(aim_speed),
            None => _ = body.transitions.play(body.player, pause, BLEND).repeat(),
        }
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {aim_seconds:.2} s, wait {wait:.2} s, fire {fire_seconds:.2} s"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                melee: false,
                react_at: None,
                reacted: false,
                impacts: vec![Impact {
                    at: fire_at + launched + flight,
                    hand: None,
                    done: false,
                }],
                until: (fire_at + fire_seconds).max(fire_at + launched + flight),
                steps,
                shot: row.map(|row| Shot {
                    row,
                    launch_at: fire_at + launched,
                    seconds: flight,
                    launched: false,
                    flight: arrow_flight,
                    skip: arrow_skip,
                    arrow: None,
                    last: 0.0,
                    arrived: false,
                    stuck: None,
                    miss: None,
                    load_at,
                    held: false,
                }),
            });
        }
    }
}

/// An attacker's own components for the frame.
struct Body<'a> {
    performer: &'a mut Performer,
    player: &'a mut AnimationPlayer,
    transitions: &'a mut AnimationTransitions,
    at: &'a Transform,
    walker: &'a mut crate::world::level::Walker,
}

impl Body<'_> {
    /// Stopped where it is, its pause playing.
    fn stand(&mut self) {
        self.walker.path.clear();
        self.walker.next = 0;
        let pause = self.performer.pause;
        self.transitions.play(self.player, pause, BLEND).repeat();
    }
}

// ---------------------------------------------------------------------------------------------
// S5: abilities (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
// command's timed phases"). One CommandUseAbility is one use, carried out by `use_abilities` for
// the hero and the placed creatures alike (the hero has no Performer: its clips are not loaded,
// and its use is timed without them). Its phases: the checks (`paragon_script::can_use`, the
// queuing step 0x00743F50); the approach, into melee reach for a Range 0 ability, else to
// ranges.gda's PrimaryRange (line of sight taken as clear: the level's ray test isn't wired); the
// turn (stand-in: at once); COMMAND_PENDING on the caster's script (`ability_pending`); the
// conjure, ConjureAnim and loops of its loop clip (`conjure_seconds`); ABILITY_CAST_START on
// ability_core (`cast_start`: the scripts take the cost); the cast, CastAnim, whose impact comes
// at a fixed fraction of it (stand-in: the engine's is the clip's animation event, which Paragon's
// clips do not carry); at the impact, for an ability with a projectile, PROJECTILE_LAUNCHED
// (`projectile_launched`: the scripts set the cooldown) and a projectile flying to the target's
// place as it was at the launch (a small glowing ball, its model not drawn; prj_base's speeds
// integrated simply, `Flight`), whose arrival queues ABILITY_CAST_IMPACT (`cast_impact`); without
// one, CAST_IMPACT at once. The command completes at the step after the cast ends (`CastPhase::Done`), the projectile flying on
// (read: the engine's projectile is an object of its own, made by the creature's slot 61 `0x006B6F60`; DAOLib
// dev/ANIMATION.md:1132, dev/COMBAT.md:161 and dev/ABILITIES.md:91). An aimed ability (abi_base Flags
// & 1, a bow talent) is shot as a ranged attack is: Aim, its loop, Fire and Withdraw (`CastPhase::Aimed`).
// ---------------------------------------------------------------------------------------------

/// anim_base's conjure starts (Direct, Area), their loops (the starts' TransitionTo) and the casts
/// (Direct, Area): the clips a creature is given for its abilities (level.rs); and a ranged attack's shot, `Aim`
/// (249) and `Fire` (243).
pub const CASTS: [i32; 12] = [244, 264, 246, 245, 265, 247, 290, 291, AIM, AIM_LOOP, FIRE, WITHDRAW];

/// A cast clip's events (anim2-cast): when the projectile is made (9 Projectile Load), launched (10
/// Projectile Fire) and an area cast lands (7 Ability Cast Impact), seconds into the clip.
pub fn cast_events(install: &daolib_sys::Index, file: &str) -> [Option<f32>; 3] {
    let _phase = daolib_sys::profile::phase("cast_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    let first = |id: u32| events.iter().find(|e| e.id == id).map(|e| e.time as f32);
    [first(7), first(9), first(10)]
}
/// A clip's length when the creature has none loaded for it (the hero's are not loaded): the
/// cast 246's 1,707 ms seen in play (dev/TURN_BASED.md); a conjure clip's taken as a second (not
/// read).
const CAST_SECONDS: f32 = 1.707;
const CONJURE_CLIP_SECONDS: f32 = 1.0;
/// A node's length, in ms, where the creature's trees have none for a named animation row: 0x00A5F7A0 falls to
/// 0x00A5EE50, which asks the model (`GraphicsStructures::Object` slot 27, 0x00547210) by the row's AnimName with an
/// empty root tree's name, so each of its trees is asked (`ModelAnimationTree` 0x00813E60, which starts at -1.0 and
/// keeps it on a missing name); -1.0 s, times 1000 (0x00A5EEA0) (DAOLib 26f1d38, dev/ANIMATION.md "Its length";
/// inferred: that the Object's +0x180 holds those ModelAnimationTrees). The arcane horror's Cast Area (247,
/// `c_rah.a_end` 2.267 s) runs on into Cast Area end (291), which its trees lack: 2267 - 1000 = 1267, so its casts last
/// 1014 ms, as vanilla's 1.05 to 1.15 s with the step's lag (#213).
const MISSING_NODE_MS: i32 = -1000;

/// Whether one of the creature's own trees (its weapon set's tree, then apr_base's columns, a female's `_fem` tree first
/// as core's `FemaleTree`) has a node for the row by its own AnimName, with no Replacement taken: the exe's test before a
/// node's length (0x00A5E390, as `HasAnimation` 0x00694E70, over each tree of the animation set, the weapon set's among
/// them: DAOLib dev/ANIMATION.md, "Drawing", 0x006C1812 -> 0x006B78D0). #304: without the weapon set's tree every melee
/// talent's cast row (WS's `talent_charge` 147, Shield Bash; `talent_flurry` 2001, Assault) counted as missing, so the
/// hurlocks' talents lasted -0.8 s and struck at once, where vanilla's last 1.25 s and 2.75 s.
fn has_own_node(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, row: i32) -> bool {
    let (appearance, gender) = (tree.appearance, tree.gender);
    if tree
        .style
        .is_some_and(|style| install.anim_clip_in_tree(style, row).is_some())
    {
        return true;
    }
    const TREES: [&str; 7] = [
        "OverrideTree",
        "AmbientOverride",
        "ModelTree",
        "MovementTree",
        "OverlayTree",
        "CombatModelTree",
        "CombatMoveTree",
    ];
    TREES.iter().any(|column| {
        let Some(name) = install
            .worksheet_cell(TABLE_APPEARANCE_ROWS, appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .filter(|n| !n.is_empty())
        else {
            return false;
        };
        let female = (gender == 2).then(|| {
            let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
            format!("{stem}_fem.anb")
        });
        female
            .and_then(|f| install.anim_clip_in_tree(&f, row))
            .or_else(|| install.anim_clip_in_tree(&name, row))
            .is_some()
    })
}

/// `CCCreature::AnimationStepLength` (0x006957A0), in integer ms: a looping row's own node length (`node`); else the
/// node lengths along `TransitionTo` (`next`) up to the first looping row (`looping`; `pause` is one), five at most,
/// the loop not counted. Not modelled: the branch before the sum, where 0x00A5E500 answers for the row (a sync pair: an
/// entry of the animation set's +0x68 list, by id) with property 0x1F or 0x20 (0x00A38780) and the length of another
/// animation is added (0x006A9140, 0x006BF8A0, which look up a partner creature; unread). Inferred that no cast or
/// taunt takes it: the arcane horror's 246, 247 and 292 fit vanilla's times without it, as its 149 (0.05 s) does.
fn animation_step_length_ms(
    row: i32,
    node: &dyn Fn(i32) -> i32,
    looping: &dyn Fn(i32) -> bool,
    next: &dyn Fn(i32) -> i32,
) -> i32 {
    if looping(row) {
        return node(row);
    }
    let (mut sum, mut at) = (0, row);
    for _ in 0..5 {
        sum += node(at);
        at = next(at);
        if looping(at) {
            break;
        }
    }
    sum
}
/// The projectile drawn: its radius in metres and the height above the feet it flies at (neither
/// read).
const PROJECTILE_RADIUS: f32 = 0.12;
/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;
const PROJECTILE_HEIGHT: f32 = 1.4;

/// A creature's use-ability command under way.
#[derive(Component, Clone, Copy)]
pub struct Casting {
    command: u64,
    ability: i32,
    /// The target, OBJECT_INVALID for a ground target.
    target: u32,
    /// The ground target's place (the command's vector), the game's coordinates.
    point: Vec3,
    /// The item an item ability is used from (the command's object 1, or found by its string's tag), else OBJECT_INVALID.
    item: u32,
    row: paragon_script::AbilityRow,
    /// The distance between centres it is used from; none for the caster itself.
    reach: Option<f32>,
    /// Used from its place on the target's melee ring (`Range` 0 at another object: the UseAbility
    /// step queues sub-action 4, 0x00743F50; DAOLib dev/TURN_BASED.md), not from `reach` alone.
    melee: bool,
    /// Loops of the conjure's loop clip and that clip's row (`AbilityRow::conjure_loops`).
    loops: i32,
    loop_anim: Option<i32>,
    flight: Option<paragon_script::Flight>,
    started: f32,
    /// The approach's timeout, the command's float 5 ([`approach_timeout`]).
    timeout: Option<f32>,
    goal: Option<Vec2>,
    /// A ranged approach's band, as an attack's (`AttackState::band`): the target's place stored at the first run and float 2.
    band: Option<(Vec2, f32)>,
    /// A path search still answering 4, as an attack's (`AttackState::search`): its goal and the calls it has had.
    search: Option<(Vec2, usize)>,
    /// How long the walker has stood in the approach (`paragon_script::Stall`).
    stall: paragon_script::Stall,
    phase: CastPhase,
}

impl Casting {
    /// The ability this use is conjuring, none before or past its conjure: what `CanUseAbility`'s last test asks
    /// (395779, "Ability is being cast"; DAOLib dev/ABILITIES.md, "Why an ability is greyed").
    pub fn conjuring(&self) -> Option<i32> {
        matches!(self.phase, CastPhase::Conjure { .. }).then_some(self.ability)
    }
}

/// The ability a creature's use is conjuring now ([`Casting::conjuring`]).
pub fn conjuring_of(casts: &Query<(&ScriptObject, &Casting)>, o: u32) -> Option<i32> {
    casts.iter().find(|(s, _)| s.0 == o).and_then(|(_, c)| c.conjuring())
}

/// The impacts a cast raises, on the creature clock, in time order, and how many are raised: one for a clip with one
/// event (or a stand-in's), each event 7 of a clip of the creature's own that has several (#304: Assault's four). Held
/// in place, so the use stays `Copy`; no cast clip read has more than six (Werewolf A's Overwhelm), and any past the
/// eighth would be dropped.
#[derive(Clone, Copy)]
struct Impacts {
    at: [f32; 8],
    len: u8,
    raised: u8,
}

impl Impacts {
    fn at(times: impl IntoIterator<Item = f32>) -> Self {
        let mut impacts = Self {
            at: [0.0; 8],
            len: 0,
            raised: 0,
        };
        for t in times.into_iter().take(8) {
            impacts.at[usize::from(impacts.len)] = t;
            impacts.len += 1;
        }
        impacts
    }

    /// How many fall due by `now` that are not raised yet, taken as raised.
    fn due(&mut self, now: f32) -> usize {
        let before = self.raised;
        while self.raised < self.len && self.at[usize::from(self.raised)] <= now {
            self.raised += 1;
        }
        usize::from(self.raised - before)
    }
}

/// A cast row a creature has no clip loaded for, timed from its own trees' clip (`Abilities::own_cast_timing`): the
/// command's seconds, the clip's events 7, 9 and 10 (`cast_events`), and each of its ability impacts' seconds.
struct OwnCast {
    command: f32,
    events: [Option<f32>; 3],
    impacts: Vec<f32>,
}

/// The clip of a cast row in a creature's own trees: its weapon set's first, then apr_base's; none where core's lookup
/// falls back to the pause (not a cast). The weapon set's tree is in the creature's animation set (0x006C1812 ->
/// 0x006B78D0, DAOLib dev/ANIMATION.md "Drawing"; `HasAnimation` 0x00694E70 asks each of its trees), and the talents'
/// cast rows are there (#304). Inferred (#169): the weapon set's tree before the base trees for a row both have, as
/// level.rs loads the swings and casts.
fn own_cast_clip(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, row: i32) -> Option<String> {
    if let Some(file) = tree.style.and_then(|style| install.anim_clip_in_tree(style, row)) {
        return Some(file);
    }
    let file = install.anim_clip(tree.appearance, tree.gender, row)?;
    (install.anim_clip(tree.appearance, tree.gender, 1).as_deref() != Some(file.as_str())).then_some(file)
}

#[derive(Clone, Copy)]
enum CastPhase {
    Approach,
    /// The conjure, until when, and when its loop clip takes over from its start.
    Conjure {
        until: f32,
        loop_from: Option<(f32, i32)>,
    },
    /// The cast: when it strikes (or launches), and when it ends.
    Cast {
        impacts: Impacts,
        until: f32,
        /// When the cast clip is done and the clip that follows it (cast-end, anim2-cast) takes
        /// over, its node and when it is over.
        then: Option<(f32, i32, f32, bool)>,
    },
    /// An aimed ability's shot (abi_base `Flags` & 1, a bow talent: after the conjure `0x007A4DD0` queues sub-action 37
    /// playing Aim 249, the aim 6 and 37 playing Fire 243 before the use; DAOLib dev/ABILITIES.md): when the aim's loop,
    /// Fire and Withdraw begin (each none once begun, or where the creature has no clip), when it strikes, and when it ends.
    Aimed {
        loop_at: Option<f32>,
        fire_at: Option<f32>,
        withdraw_at: Option<f32>,
        impact_at: f32,
        impacted: bool,
        until: f32,
    },
    /// Every sub-action done (the last one, 8 or 37, has answered 1 and been taken off the list); the command ends with
    /// success at the creature's next step, not in this one (DAOLib 5996ac5, dev/script_commands/commands.md "Running a
    /// command", dev/TURN_BASED.md). `CCObject::RunCurrentCommand` (0x0073CB60) returns the last handler's answer,
    /// starting at 1: after a 1 it walks the list again from its head (0x0073CC84), so sub-actions finishing together all
    /// run in one call, and a 0 stops it with the frame's time spent (0x0073CC9D). Its 1 does not itself end anything:
    /// `CCObject::StepCommands` (0x0073D320) ends a current command with no sub-actions left (+0x14 == 0) through
    /// `ClearCurrentCommand(1, 1, 1, 0)` at the head of its next run. The events queued meanwhile run first: the world
    /// pass runs `AIMaster::Update` (0x0064AF00, `AIMaster::UpdateState` 0x0064AE30) before the objects' updates, and an
    /// impact queued with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0 -> `AddEventNow` 0x0064A630, a list
    /// insert; DAOLib 5996ac5 dev/COMBAT.md:35) is delivered at that drain. So a CastAnim 0 use's impact (sub-action 8,
    /// 0x007A7440; dev/ABILITIES.md) runs while the use is still current, and an ExecuteEffect its script queues
    /// (Overwhelm's grab) clears it (-2) before it can end. The world holds the command as finished (`World::complete`,
    /// `World::finished`), and its step's head ends it (`paragon_script::end_finished_commands`, from `run_scripts` after
    /// the frame's drain), as every command's end is; the use waits here for that end, with the cast-end clip still to
    /// hand back to the pause (`Abilities::ended`'s `until`).
    /// Inferred: the creature's next step is taken as the next frame. The AIMaster's time slice (DAOLib
    /// dev/TURN_BASED.md:209, per-AI-level budgets) can leave a creature un-updated for a frame, which is not modelled.
    /// Inferred: that the finished sub-action is taken off the list by 0x00745240 and 0x0073C810 (called where
    /// RunCurrentCommand takes a 1), from their place in the runner; neither is read.
    Done {
        keep: Option<(f32, AnimationNodeIndex)>,
    },
}

/// A projectile in flight (the engine's object made by the creature's slot 61, `0x006B6F60`).
#[derive(Component)]
pub struct Projectile {
    caster: u32,
    ability: i32,
    /// The item of an item ability (a grenade): carried to the impact.
    item: u32,
    /// The caster's cast record's result as the launch took it (`paragon_script::launch_record`, 0x006B6F60): the
    /// arrival's int 1.
    result: i32,
    /// Its prj_base row.
    row: i32,
    /// The caster's hook it is held at (abi_base's Crust_ID; 0 the node Prop01).
    crust: i32,
    /// Where it flies from, in the game's coordinates: where the caster held it.
    start: Vec3,
    target: u32,
    from: Vec3,
    to: Vec3,
    flight: paragon_script::Flight,
    launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's length
    /// and as the bound past which a flight that never moves is ended; the arrival itself is the per-frame flight's.
    arrives: f32,
    /// The running speed (the exe's velocity length, +0x450), the metres flown along the ground and the game time of
    /// the last step: `CProjectile::UpdateFlying` (0x007E9170) steps by each frame's own dt.
    speed: f32,
    travelled: f32,
    last: f32,
    /// When it has struck: its target's health then, so the next frame (after the dispatcher has
    /// run the impact) can say what it did.
    struck: Option<Option<f32>>,
}

/// A depletable's current value as the scripts left it (PROPERTY_VALUE_CURRENT, 3), for the
/// trace: 7 health, 8 mana or stamina.
fn current_of(world: &World, object: u32, property: i32) -> Option<f32> {
    world.get(object)?.properties.get(&(property, 3)).copied()
}

/// What an ability's frame needs besides the caster's own components.
struct Abilities<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    ms: f32,
    grid: Option<&'a crate::movement::walk::Grid>,
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    trace: &'a mut ScriptTrace,
    log: bool,
}

/// A caster's own components for the frame: its clips and players where it has them.
struct Caster<'a> {
    at: &'a Transform,
    /// The trees its animations are looked up by (its weapon set's among them), where it has a body.
    tree: Option<crate::world::level::ClipTree>,
    walker: &'a mut crate::world::level::Walker,
    performer: Option<&'a mut Performer>,
    player: Option<&'a mut AnimationPlayer>,
    transitions: Option<&'a mut AnimationTransitions>,
}

impl Caster<'_> {
    /// The clip of an animation row and its length, where the creature has one loaded.
    fn clip(&self, row: i32) -> Option<(AnimationNodeIndex, f32)> {
        self.performer.as_ref()?.clips.get(&row).copied()
    }

    /// The events of a cast clip's row (`cast_events`).
    fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&row).copied())
            .unwrap_or_default()
    }

    fn play(&mut self, node: AnimationNodeIndex, repeat: bool) {
        self.play_with(node, repeat, BLEND);
    }

    /// `play` at another blend: a TransitionTo's (`TRANSITION_BLEND`).
    fn play_with(&mut self, node: AnimationNodeIndex, repeat: bool, blend: Duration) {
        if let (Some(player), Some(transitions)) = (self.player.as_deref_mut(), self.transitions.as_deref_mut()) {
            let active = transitions.play(player, node, blend);
            if repeat {
                active.repeat();
            }
        }
    }

    /// Stopped where it is, its pause playing (a Performer's; the hero's walk.rs plays its own).
    fn stand(&mut self) {
        self.walker.path.clear();
        self.walker.next = 0;
        if let Some(pause) = self.performer.as_ref().map(|p| p.pause) {
            self.play(pause, true);
        }
    }

    fn face(&mut self, there: Vec3) {
        let way = there.truncate() - self.at.translation.truncate();
        if way.length_squared() > 1e-6 {
            self.walker.facing = f32::atan2(-way.x, way.y);
        }
    }
}

/// CCCreature::Update's validation of the combat data's +4 (0x006BE7FF to 0x007C3490), once a frame.
fn validate_attack_targets(mut world: ResMut<ScriptWorld>) {
    world.0.validate_attack_targets();
}

impl Abilities<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn with<T>(&mut self, call: impl FnOnce(&mut paragon_script::Functions<'_>) -> T) -> T {
        with_functions(self.world, self.install, self.cache, self.talks, call)
    }

    /// The use begun: the checks, then its state; or the command ended at once.
    fn begin(&mut self, object: u32, command: &CommandData) -> Option<Casting> {
        let now = self.now;
        let ability = command.ints.first().copied().unwrap_or(0);
        let target = command
            .objects
            .first()
            .copied()
            .unwrap_or(paragon_script::OBJECT_INVALID);
        let point = command.location.map_or(Vec3::ZERO, |l| Vec3::from_array(l.position));
        // The item an item ability is used from: the command's object 1, else found by its string 0's tag (CommandUseAbility's
        // sAbilitySourceItemTag; the UseAbility step, 0x00743F50).
        let given = command
            .objects
            .get(1)
            .copied()
            .unwrap_or(paragon_script::OBJECT_INVALID);
        let tag = command.strings.first().cloned().unwrap_or_default();
        self.say(format!(
            "{now:.2} s: object {object} begins command {USE_ABILITY} {:?} {:?}: ability {ability} at {target}{}",
            command.ints,
            command.floats,
            if tag.is_empty() {
                String::new()
            } else {
                format!(" with item {tag:?}")
            }
        ));
        let checked = self.with(|f| {
            let (mut row, item) = paragon_script::can_use_item(f, object, ability, &tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = paragon_script::ability_projectile(f, object, &row);
            // The engine's target test (0x00742E00) for a target given: a neutral one is no hostile ability's, and the
            // command ends at once with no mana spent. A command with no target is left to ability_core, as before.
            if target != paragon_script::OBJECT_INVALID
                && !paragon_script::target_valid(f.world, object, target, row.target_type)
            {
                return Err(-1);
            }
            let reach = if target == object {
                None
            } else if row.range == 0 && f.world.get(target).is_some() {
                Some(paragon_script::reach(f, object, target))
            } else if row.range == 0 && target == paragon_script::OBJECT_INVALID && command.location.is_some() {
                // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05 m of
                // the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
                Some(0.0)
            } else {
                Some(f.data.and_then(|d| row.reach(d)).unwrap_or(paragon_script::MAX_RANGE))
            };
            let (loops, loop_anim, flight) = f.data.map_or((0, None, None), |d| {
                (
                    row.conjure_loops(d),
                    row.conjure_loop_anim(d),
                    paragon_script::Flight::read(d, row.projectile),
                )
            });
            Ok((row, item, reach, loops, loop_anim, flight))
        });
        let (row, item, reach, loops, loop_anim, flight) = match checked {
            Ok(c) => c,
            Err(status) => {
                self.world.0.complete(object, status);
                // Why: the checks' own reason, else the target's validity for the ability's TargetType.
                let why = self.with(|f| {
                    paragon_script::check_use_why(f.world, f.data, object, ability, &tag, given)
                        .err()
                        .map_or_else(
                            || "the target is not valid for the ability's target type".to_owned(),
                            |e| e.1,
                        )
                });
                self.say(format!(
                    "{now:.2} s: object {object} may not use ability {ability}: {status} ({why})"
                ));
                return None;
            }
        };
        // The step's checks passed: it writes the target at the creature's combat data +4 (0x00744204), before the approach.
        self.world.0.ability_target_written(object, target);
        let melee = target != object && row.range == 0 && self.world.0.get(target).is_some();
        Some(Casting {
            command: command.id,
            ability,
            target,
            point,
            item,
            row,
            reach,
            melee,
            loops,
            loop_anim,
            flight,
            started: now,
            timeout: approach_timeout(command),
            goal: None,
            band: None,
            search: None,
            stall: Default::default(),
            phase: CastPhase::Approach,
        })
    }

    /// The use fails with a status (a sub-action's answer other than 0 or 1): the command ended at once if still the one
    /// under way (StepCommands 0x0073D3C3-0x0073D436), the creature standing. The end handler's clearing of a party
    /// member's target (0x00746D32) is the world's, at every end of a use (`World::command_completed`).
    fn end(&mut self, object: u32, state: &Casting, status: i32, body: &mut Caster<'_>) {
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(state.command) {
            self.world.0.complete(object, status);
        }
        self.ended(object, state, body, None, None);
        let now = self.now;
        self.say(format!(
            "{now:.2} s: object {object} ends ability {}: {status}",
            state.ability
        ));
    }

    /// Every sub-action of the use done (the last, 8 or 37, has answered 1): the command stays current, finished, and
    /// ends in success at the creature's next step unless something clears it first (`World::complete`;
    /// `CastPhase::Done`), with `keep` the cast-end clip still to hand back to the pause.
    fn finish(&mut self, object: u32, state: &mut Casting, keep: Option<(f32, AnimationNodeIndex)>) {
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(state.command) {
            self.world.0.complete(object, SUCCESSFUL);
        }
        state.phase = CastPhase::Done { keep };
    }

    /// The host's side of the use's end, however it ended: its melee place and conjure effect let go (the command's
    /// end, 0x00746BA0), and its body handed on: to `after`, a command that has taken over and plays its own clips (an
    /// attack's walk or swing, an ExecuteEffect's pose), with only its walk dropped; else with `until` a clip still
    /// playing (the cast's end) handing back to the pause at that time (a `Performer`'s `stopping`); else the pause now.
    fn ended(
        &mut self,
        object: u32,
        state: &Casting,
        body: &mut Caster<'_>,
        until: Option<(f32, AnimationNodeIndex)>,
        after: Option<i32>,
    ) {
        self.world.0.melee.release(object, None);
        self.end_conjure_effect(object, state);
        if after.is_some_and(|k| k == ATTACK || k == paragon_script::EXECUTE_EFFECT) {
            body.walker.path.clear();
            body.walker.next = 0;
            return;
        }
        match (until, body.performer.as_deref_mut()) {
            (Some((until, clip)), Some(performer)) => {
                body.walker.path.clear();
                body.walker.next = 0;
                performer.stopping = Some((until, clip, TRANSITION_BLEND));
            }
            _ => body.stand(),
        }
    }

    /// The use's conjure effect taken off its caster as the use ends, interrupted or not (the
    /// command's end, 0x00746BA0): an interrupted conjure's goes to its cessation at once.
    fn end_conjure_effect(&mut self, object: u32, state: &Casting) {
        let (row, ability) = (state.row.conjure_vfx, state.ability);
        if row > 0 {
            self.with(|f| paragon_script::remove_visual_effects(f, object, row, ability));
        }
    }

    /// Where the use is aimed: the target's place, else the ground point; none for a target gone
    /// or dead.
    fn aim(&self, state: &Casting) -> Option<Vec3> {
        if state.target == paragon_script::OBJECT_INVALID {
            return Some(state.point);
        }
        self.world
            .0
            .get(state.target)
            .filter(|_| !self.world.0.creature_dead(state.target))
            .map(|o| Vec3::from_array(o.position))
    }

    /// One frame of a use: the state while it goes on, and the projectile it launched this frame.
    fn carry_out(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let current = self
            .world
            .0
            .get(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| (c.id, c.kind));
        if current.map(|c| c.0) != Some(state.command) {
            // Ended: by its step's head, in success, its sub-actions done (`CastPhase::Done`), or cleared before. An
            // attack put in its place plays its own walk or swing, perhaps already this frame (`carry_out`); an
            // ExecuteEffect, the use's own impact having queued it (Overwhelm's grab on its caster), its effect's pose.
            let (keep, how) = match state.phase {
                CastPhase::Done { keep } => (keep, "has ended"),
                _ => (None, "is cleared"),
            };
            self.ended(object, &state, body, keep, current.map(|c| c.1));
            self.say(format!("{now:.2} s: object {object}'s ability {} {how}", state.ability));
            return (None, None);
        }
        match state.phase {
            CastPhase::Approach => self.approach(object, state, body),
            // Its sub-actions done, still current: it waits for its next step's head (0x0073D320) to end it.
            CastPhase::Done { .. } => (Some(state), None),
            CastPhase::Aimed {
                mut loop_at,
                mut fire_at,
                mut withdraw_at,
                impact_at,
                mut impacted,
                until,
            } => {
                for (at, row, repeat, blend) in [
                    (&mut loop_at, AIM_LOOP, true, TRANSITION_BLEND),
                    (&mut fire_at, FIRE, false, BLEND),
                    (&mut withdraw_at, WITHDRAW, false, TRANSITION_BLEND),
                ] {
                    if at.is_some_and(|t| now >= t) {
                        *at = None;
                        if let Some((node, _)) = body.clip(row) {
                            body.play_with(node, repeat, blend);
                        }
                    }
                }
                let mut launched = None;
                if !impacted && now >= impact_at {
                    impacted = true;
                    launched = self.impact(object, &state, body);
                }
                state.phase = CastPhase::Aimed {
                    loop_at,
                    fire_at,
                    withdraw_at,
                    impact_at,
                    impacted,
                    until,
                };
                if now >= until {
                    self.finish(object, &mut state, None);
                }
                (Some(state), launched)
            }
            CastPhase::Conjure { until, loop_from } => {
                if let Some((from, row)) = loop_from
                    && now >= from
                {
                    if let Some((node, _)) = body.clip(row) {
                        body.play_with(node, true, TRANSITION_BLEND);
                    }
                    state.phase = CastPhase::Conjure { until, loop_from: None };
                }
                if now < until {
                    return (Some(state), None);
                }
                self.cast(object, state, body)
            }
            CastPhase::Cast {
                mut impacts,
                until,
                then,
            } => {
                let mut launched = None;
                let mut then = then;
                for _ in 0..impacts.due(now) {
                    launched = self.impact(object, &state, body).or(launched);
                }
                state.phase = CastPhase::Cast { impacts, until, then };
                // The cast clip done, the clip that follows it plays (the animation set's Done handler
                // plays a finished clip's TransitionTo, 0x00696C50).
                if let Some((at, row, length, false)) = then
                    && now >= at
                {
                    if let Some((node, _)) = body.clip(row) {
                        body.play_with(node, false, TRANSITION_BLEND);
                    }
                    then = Some((at, row, length, true));
                    state.phase = CastPhase::Cast { impacts, until, then };
                }
                if now >= until {
                    // The command is done a fifth of the cast and its end early; the end plays on and
                    // hands back to the pause when it is over (Done, 0x00696C50). It ends at the next step
                    // (`CastPhase::Done`).
                    let keep = match then {
                        Some((at, row, length, true)) => body.clip(row).map(|(node, _)| (at + length, node)),
                        _ => None,
                    };
                    self.finish(object, &mut state, keep);
                }
                (Some(state), launched)
            }
        }
    }

    /// The approach into range, then COMMAND_PENDING and the conjure.
    fn approach(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let (ability, target, point) = (state.ability, state.target, state.point.to_array());
        let Some(there) = self.aim(&state) else {
            self.end(object, &state, paragon_script::TARGET_DESTROYED, body);
            return (None, None);
        };
        let here = body.at.translation;
        // A melee use walks to its place on the target's melee ring, as an attack does (-5 where the
        // ring has no room); any other to within its reach.
        let (arrived, goal) = if state.melee {
            let place = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid,
                object,
                target,
            );
            let Some(place) = place else {
                self.end(object, &state, NO_SPACE, body);
                return (None, None);
            };
            let arrived = paragon_script::on_place(here.truncate().to_array(), place.to_array())
                || self.with(|f| paragon_script::in_melee_reach(f, object, target, place.to_array()));
            (arrived, place)
        } else if let Some(reach) = state.reach {
            // The same sub-action 15 as an attack's (0x007AA200, flag 7 for a projectile: DAOLib dev/ABILITIES.md; the band and its cut,
            // dev/TURN_BASED.md:194): within the band of the target's place stored at the first run, and with a line of sight too,
            // else float 2 is cut a metre a run; given up (-6, no line of sight) where a cut would reach both spaces.
            let ends = self.with(|f| paragon_script::attack_sight_ends(f, object, state.target));
            let sees = state.row.projectile == 0
                || state.target == paragon_script::OBJECT_INVALID
                || shot_sight(self.ground, &self.world.0, object, state.target, ends);
            let spaces = self.with(|f| paragon_script::ranged_spaces(f, object, state.target));
            // The least distance of an ability's approach is 0, so float 2 starts as the range.
            let (vec1, float2) = *state.band.get_or_insert((there.truncate(), reach));
            let within = paragon_script::within_band(here.truncate().to_array(), vec1.to_array(), float2, 0.0);
            let (arrived, new_float2, gave_up) = paragon_script::ranged_run(within, sees, float2, spaces);
            state.band = Some((vec1, new_float2));
            if gave_up {
                self.end(object, &state, NO_SIGHT, body);
                return (None, None);
            }
            (arrived, there.truncate())
        } else {
            (true, there.truncate())
        };
        if !arrived {
            if state.timeout.is_some_and(|t| now - state.started > t) {
                self.end(object, &state, TIMEOUT, body);
                return (None, None);
            }
            let walked = body.walker.next >= body.walker.path.len();
            let moved = goal_moved(state.goal, here.truncate(), goal, state.melee);
            if state.search.is_some() || walked || moved {
                // The ability's approach (sub-action 4, 15 or 14: 0x00743F50, DAOLib dev/ABILITIES.md) runs the move update
                // 0x007A9130 as an attack's does: a search under way keeps its goal and has one call more each update,
                // answering 4 (the walker standing, its standing not counted) until its answer is due ([`PathAnswer::call`]:
                // a path's first leg, a door's leg), so a door opened meanwhile is open to it (#263).
                let (goal, calls) = state.search.map_or((goal, 1), |(g, c)| (g, c + 1));
                let answer = self.grid.map_or(PathAnswer::NoPath, |g| {
                    request_path(&mut self.world.0, self.install, g, object, here.truncate(), goal)
                });
                if !answer.due(calls) {
                    state.search = Some((goal, calls));
                    body.walker.path.clear();
                    body.walker.next = 0;
                    return (Some(state), None);
                }
                state.search = None;
                match answer {
                    PathAnswer::Path { points: path, .. } if path.len() >= 2 => {
                        // #277: each approach of an ability has flag 1 set (0x00743F50), so it runs on a long path; decided
                        // where the walk starts, kept while walking (as the attack's approach, INFERRED there too).
                        if walked {
                            body.walker.running = runs(true, fighting(&self.world.0, object), &path);
                        }
                        let running = body.walker.running;
                        if state.goal.is_none()
                            && let Some((walk, rate)) = body.performer.as_ref().and_then(|p| p.cycle(running))
                            && let (Some(player), Some(transitions)) =
                                (body.player.as_deref_mut(), body.transitions.as_deref_mut())
                        {
                            transitions.play(player, walk, MOVE_BLEND).repeat().set_speed(rate);
                        }
                        state.goal = Some(goal);
                        state.stall.restart(here.truncate().to_array());
                        body.walker.path = path;
                        body.walker.next = 1;
                    }
                    _ => {
                        self.end(object, &state, self.world.0.no_path_status(object), body);
                        return (None, None);
                    }
                }
            }
            // Standing too long fails the approach (0x007A9130): -4 as no path does.
            if state.stall.stood(
                here.truncate().to_array(),
                self.ms,
                fighting(&self.world.0, object),
                paragon_script::ai_level(&self.world.0, object),
            ) {
                self.end(object, &state, -4, body);
                return (None, None);
            }
            return (Some(state), None);
        }
        // In range: stop, face (stand-in: at once), and ask the scripts.
        body.stand();
        body.face(there);
        let mana = current_of(&self.world.0, object, 8);
        let pending = self.with(|f| paragon_script::ability_pending(f, object, ability, target, state.item, point));
        if let Err(status) = pending {
            self.say(format!(
                "{now:.2} s: object {object}: COMMAND_PENDING refuses ability {ability}"
            ));
            self.end(object, &state, status, body);
            return (None, None);
        }
        self.say(format!(
            "{now:.2} s: object {object}: COMMAND_PENDING allows ability {ability} (mana {mana:?})"
        ));
        // The conjure: its start clip, then its loop clip `loops` times.
        let start = body.clip(state.row.conjure_anim);
        let looped = state.loop_anim.and_then(|r| body.clip(r));
        let command_time = self
            .world
            .0
            .get(object)
            .and_then(|o| o.current.as_ref())
            .and_then(|c| c.floats.first().copied())
            .unwrap_or(-1.0);
        let seconds = if state.row.conjure_anim > 0 {
            paragon_script::conjure_seconds(
                start.map_or(CONJURE_CLIP_SECONDS, |c| c.1),
                Some(looped.map_or(CONJURE_CLIP_SECONDS, |c| c.1)),
                state.loops,
                command_time,
            )
        } else {
            // No ConjureAnim: the builder's conjure block is skipped whole (0x00743F50), whatever the command's time.
            0.0
        };
        // The conjure's visual effect (ConjureVFX): temporary on the caster for the conjure's
        // length, started with the conjure where it has an animation (0x007A66A0), so its
        // duration loops till the cast and its cessation plays then.
        if state.row.conjure_vfx > 0 && state.row.conjure_anim > 0 {
            let (row, ability) = (state.row.conjure_vfx, state.ability);
            let temporary = paragon_script::DURATION_TEMPORARY;
            self.with(|f| paragon_script::apply_visual_effect(f, object, row, temporary, seconds, ability));
        }
        if seconds > 0.0 {
            if let Some((node, _)) = start {
                body.play(node, false);
            }
            let loop_from = match (start, looped, state.loop_anim) {
                (Some((_, length)), Some(_), Some(row)) if length < seconds => Some((now + length, row)),
                _ => None,
            };
            self.say(format!(
                "{now:.2} s: object {object} conjures ability {ability} for {seconds:.2} s"
            ));
            state.phase = CastPhase::Conjure {
                until: now + seconds,
                loop_from,
            };
            return (Some(state), None);
        }
        self.cast(object, state, body)
    }

    /// Sub-action 8: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    fn cast(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let (ability, target, point) = (state.ability, state.target, state.point.to_array());
        let mana = current_of(&self.world.0, object, 8);
        // Sub-action 8's checks before CAST_START (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md, "The instant impact with
        // CastAnim 0 and the other answers of sub-action 8"): a `Range` 0 ability at another object fails with -1 where
        // that object is a creature out of striking reach (`CCCreature::InStrikingReach` 0x006A3DC0; the ring is not
        // asked again), at 0x007A74FE-0x007A7553.
        if target != object
            && target != paragon_script::OBJECT_INVALID
            && state.row.range == 0
            && self.world.0.get(target).is_some()
            && !self.with(|f| paragon_script::in_striking_reach(f, object, target))
        {
            self.say(format!(
                "{now:.2} s: object {object}'s target {target} is out of striking reach for ability {ability}"
            ));
            self.end(object, &state, -1, body);
            return (None, None);
        }
        if let Err(status) = self.with(|f| paragon_script::cast_start(f, object, ability, target, state.item, point)) {
            self.end(object, &state, status, body);
            return (None, None);
        }
        let after = current_of(&self.world.0, object, 8);
        self.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_START {ability} on ability_core (mana {mana:?} -> {after:?})"
        ));
        if state.row.flags & 1 != 0
            && let Some((aim, aim_length)) = body.clip(AIM)
        {
            return self.aimed(object, state, body, aim, aim_length);
        }
        // With CastAnim 0 the impact is raised at once only when the step's flag 1 is set, that is `Flags` & 1 clear
        // (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md). Inferred: an aimed ability (`Flags` & 1) whose caster has no Aim
        // clip (the hero, timed without clips) comes here and gets the instant impact anyway, as the stand-in for its
        // shot's own impact, which the exe raises from the shot's clips.
        let clip = (state.row.cast_anim > 0).then(|| body.clip(state.row.cast_anim));
        // The impact comes from the cast animation's own event (0x007A7440, DAOLib dev/ABILITIES.md): a body whose
        // animation set has no such clip plays nothing, so the use ends at once with the cost paid and no impact,
        // no projectile and no cooldown (Eluvian: Arcane Bolt as a mouse or a stone golem). Only the rows a creature
        // is given clips for (`CASTS`): any other row's clip is not loaded, and its cast is timed by a stand-in.
        if matches!(clip, Some(None)) && body.performer.is_some() && CASTS.contains(&state.row.cast_anim) {
            self.say(format!(
                "{now:.2} s: object {object} has no cast clip (row {}) for ability {ability}: no impact",
                state.row.cast_anim
            ));
            // Sub-action 8 has returned 1: the use ends at the next step (`CastPhase::Done`).
            self.finish(object, &mut state, None);
            return (Some(state), None);
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt stand-in: `own_cast_timing`.
        // Loaded on demand too (`fetch_clips`, #304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (clip.is_some() && !CASTS.contains(&state.row.cast_anim))
            .then(|| self.own_cast_timing(object, state.row.cast_anim, body.tree))
            .flatten();
        let seconds = match clip {
            Some(Some((node, length))) => {
                body.play(node, false);
                own.as_ref().map_or(length, |own| own.command)
            }
            Some(None) => own.as_ref().map_or(CAST_SECONDS, |own| own.command),
            None => 0.0,
        };
        self.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {seconds:.2} s"
        ));
        // The cast clip and what follows it (cast-end 290 and 291 after the direct and the area cast:
        // the clip's TransitionTo), the command lasting four fifths of the two; the impact at the
        // clip's event: the projectile's launch (10), else its making (9), else the area's (7).
        let end_row = match state.row.cast_anim {
            246 => 290,
            247 => 291,
            _ => 0,
        };
        let end = (end_row > 0).then(|| body.clip(end_row)).flatten();
        let events = own
            .as_ref()
            .map_or_else(|| body.cast_events(state.row.cast_anim), |own| own.events);
        let at = if state.flight.is_some() {
            events[2].or(events[1])
        } else {
            events[1].or(events[0])
        };
        // A clip of the creature's own trees with no projectile raises each of its event 7s (#304: Assault's four).
        let impacts = match own.as_ref() {
            Some(own) if state.flight.is_none() && events[1].is_none() && !own.impacts.is_empty() => {
                Impacts::at(own.impacts.iter().map(|t| now + t))
            }
            _ => Impacts::at([now + at.unwrap_or(seconds * IMPACT_AT)]),
        };
        // A loaded cast clip: the command lasts sub-action 37's time, four fifths of the cast's step length over the
        // creature's own trees, a missing node counting -1 s (`cast_command_seconds`); the arcane horror's Cast Area has
        // no Cast Area end, so its area casts end at 1.01 s, not at its 2.27 s clip's end (#213; DAOLib 26f1d38). A time
        // of 0 or less leaves no time (0x007A1AE0, signed), so sub-action 37 reaches its phase switch in the run that
        // played the clip; that a cast then ends at its next step, its impact not raised if not yet due, is inferred.
        let loaded = |r: i32| body.clip(r).map(|(_, length)| length);
        let timed = matches!(clip, Some(Some(_)))
            .then(|| self.cast_command_seconds(object, state.row.cast_anim, Some(&loaded), body.tree))
            .flatten();
        let (command, then) = match (clip, end) {
            (Some(Some((_, length))), Some((_, end_length))) => (
                timed.unwrap_or(0.8 * (length + end_length)),
                Some((now + length, end_row, end_length, false)),
            ),
            _ => (timed.unwrap_or(seconds), None),
        };
        state.phase = CastPhase::Cast {
            impacts,
            until: now + command,
            then,
        };
        // With no cast clip, the impact and the last sub-action's answer come in this same frame, the end at the next step.
        self.carry_out(object, state, body)
    }

    /// How long the use command of a cast row a creature has no loaded clip for lasts, and the cast clip's events, from
    /// the files. The cast is sub-action 37 with flag 3 (0x007A767F), whose duration is `L - L * 20 / 100` in integer
    /// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L being `AnimationStepLength` (0x006957A0): the cast clip plus
    /// its TransitionTo chain up to the first looping clip (DAOLib dev/ANIMATION.md, "Sub-action 8, the use"; dev/PARTY.md
    /// "Activating with an animation queues a Wait" has the other length, the single clip). Each clip is the creature's
    /// own (`InstallData::animation_length`, 0x00A5F7A0). None where the tree has no clip of its own for the row (core's
    /// lookup then falls back to the pause, which is not a cast).
    /// The clip is looked up in the weapon set's tree first, then in apr_base's (#304; the order between the two for a
    /// row both have is not read, as for the swings and casts level.rs loads: inferred, #169). With the clip's ability
    /// impacts (event 7), each raised in its turn (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 7 ->
    /// `RaiseAbilityImpact` 0x006AF430): Assault's `sw_tal_aslt` has four, at 0.60, 1.23, 1.80 and 2.43 s, vanilla's
    /// four ABILITY_CAST_IMPACTs at those times with nHit 1 to 4 (Eluvian, #304).
    fn own_cast_timing(&self, object: u32, row: i32, tree: Option<crate::world::level::ClipTree>) -> Option<OwnCast> {
        let tree = tree.or_else(|| self.clip_tree(object))?;
        let file = own_cast_clip(self.install, &tree, row)?;
        let command = self.cast_command_seconds(object, row, None, Some(tree))?;
        let impacts = ability_impacts_of(self.install, &file)
            .into_iter()
            .map(|(at, _)| at)
            .collect();
        Some(OwnCast {
            command,
            events: cast_events(self.install, &file),
            impacts,
        })
    }

    /// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and
    /// gender, no weapon set.
    fn clip_tree(&self, object: u32) -> Option<crate::world::level::ClipTree> {
        let o = self.world.0.get(object)?;
        Some(crate::world::level::ClipTree {
            appearance: o.appearance,
            gender: o.state.get("gender").copied().unwrap_or(1),
            style: None,
        })
    }

    /// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F): `L - L * 20 / 100` integer
    /// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L the cast row's `AnimationStepLength` (0x006957A0,
    /// [`animation_step_length_ms`]) over the creature's own nodes. `loaded` answers for the rows a creature is given
    /// clips for (`CASTS`, its own nodes in its trees and its weapon style's, the pause fallback dropped: level.rs);
    /// any other row is looked up in its apr_base trees. None for an object without a body's data.
    fn cast_command_seconds(
        &self,
        object: u32,
        row: i32,
        loaded: Option<&dyn Fn(i32) -> Option<f32>>,
        tree: Option<crate::world::level::ClipTree>,
    ) -> Option<f32> {
        use paragon_script::Data;
        let tree = tree.or_else(|| self.clip_tree(object))?;
        let (appearance, gender) = (tree.appearance, tree.gender);
        let data = InstallData::new(self.install, self.talks);
        let node = |r: i32| -> i32 {
            if r == 0 {
                return 0;
            }
            let own = match loaded.filter(|_| CASTS.contains(&r)) {
                Some(loaded) => loaded(r),
                // The weapon set's node first (#304), then apr_base's trees'.
                None => match tree.style.and_then(|style| self.install.anim_clip_in_tree(style, r)) {
                    Some(file) => Some(
                        crate::creature::anim::read_clip(self.install, &file)
                            .ok()
                            .map_or(0.0, |clip| clip.length),
                    ),
                    None => has_own_node(self.install, &tree, r)
                        .then(|| data.animation_length(appearance, gender, r))
                        .map(|length| length.unwrap_or(0.0)),
                },
            };
            if let Some(seconds) = own {
                return (seconds * 1000.0) as i32;
            }
            // No node of its own in the creature's trees: 0x00A5F7A0 asks the model by the row's AnimName (0x005CB720,
            // 0x00A5EE50) with an empty root tree's name, every tree answering -1.0 s for it, x 1000
            // (`MISSING_NODE_MS`); a row without an AnimName answers 0.
            let named = data
                .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
                .is_some_and(|n| !n.is_empty());
            if named { MISSING_NODE_MS } else { 0 }
        };
        let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
        let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
        let step = animation_step_length_ms(row, &node, &looping, &next);
        Some((step - step * 20 / 100) as f32 / 1000.0)
    }

    /// An aimed ability's shot (`CastPhase::Aimed`), its steps as a ranged attack's (`Attacking::shoot`): Aim at its own
    /// length (the game plays a talent's at speed 1.0), the aim's loop for SetAimLoopDuration's seconds where the
    /// talent's scripts set one, Fire, its impact at Fire's ProjectileFire event (else half of it), then Withdraw.
    fn aimed(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
        aim: AnimationNodeIndex,
        aim_length: f32,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let wait = self
            .world
            .0
            .get(object)
            .and_then(|o| o.creature.attack.aim_loop)
            .unwrap_or(0.0)
            .max(0.0);
        let fire = body.clip(FIRE);
        let fire_at = now + aim_length + wait;
        let fire_length = fire.map_or(0.0, |(_, length)| length);
        let withdraw = body.clip(WITHDRAW).filter(|_| fire.is_some());
        let launched = body
            .performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&FIRE))
            .and_then(|e| e[2])
            .unwrap_or(fire_length * IMPACT_AT);
        body.play(aim, false);
        self.say(format!(
            "{now:.2} s: object {object} aims ability {}: aim {aim_length:.2} s, wait {wait:.2} s, fire {:.2} s",
            state.ability,
            fire_length + withdraw.map_or(0.0, |(_, length)| length)
        ));
        state.phase = CastPhase::Aimed {
            loop_at: (wait > 0.0 && body.clip(AIM_LOOP).is_some()).then_some(now + aim_length),
            fire_at: fire.map(|_| fire_at),
            withdraw_at: withdraw.map(|_| fire_at + fire_length),
            impact_at: fire_at + launched,
            impacted: false,
            until: fire_at + fire_length + withdraw.map_or(0.0, |(_, length)| length),
        };
        self.carry_out(object, state, body)
    }

    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    fn impact(&mut self, object: u32, state: &Casting, body: &Caster<'_>) -> Option<Projectile> {
        let now = self.now;
        let (ability, target) = (state.ability, state.target);
        let to = self.aim(state).unwrap_or(state.point);
        if let Some(flight) = state.flight {
            let point = to.to_array();
            self.with(|f| {
                if state.row.flags & 1 != 0 {
                    // A weapon-path projectile (an archer's talent): its arrow is spent as an attack's is.
                    paragon_script::shot_fired(f, object);
                }
                paragon_script::projectile_launched(f, object, ability, target, state.item, point)
            });
            // The launch hands the caster's cast record on to the projectile and resets the caster's (0x006B6F60).
            let result = paragon_script::launch_record(&mut self.world.0, object).resistance;
            let from = body.at.translation;
            let distance = from.truncate().distance(to.truncate());
            let seconds = flight.seconds_to(distance);
            self.say(format!(
                "{now:.2} s: object {object} launches projectile {} of ability {ability} at {target}: {distance:.1} m, {seconds:.2} s",
                state.row.projectile
            ));
            return Some(Projectile {
                caster: object,
                ability,
                item: state.item,
                result,
                row: state.row.projectile,
                crust: state.row.crust,
                start: from + Vec3::Z * PROJECTILE_HEIGHT,
                target,
                from,
                to,
                flight,
                launched: now,
                arrives: now + seconds,
                speed: flight.initial,
                travelled: 0.0,
                last: now,
                struck: None,
            });
        }
        let health = current_of(&self.world.0, target, 7);
        if state.row.cast_anim > 0 {
            // A cast clip's impact is its animation's (its event 7, or event 9 with no projectile: 0x006B6F60 goes to
            // 0x006AF430(0)), raised from the cast record SetAbilityResult filled, `nHit` from 1; none when the record
            // is empty (ABILITIES.md, ANIMATION.md "Impact timing"). [inferred: the cast's event 7 string is not
            // carried here, so the impact has no int 3, as 0x006AF430(0)'s]
            let data = InstallData::new(self.install, self.talks);
            let raised = paragon_script::animation_impact(&mut self.world.0, Some(&data), object, "");
            self.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return None;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), nHit 0.
        paragon_script::cast_impact(
            &mut self.world.0,
            object,
            ability,
            target,
            state.item,
            to.to_array(),
            &[],
        );
        self.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} queued at {target} (health {health:?})"
        ));
        None
    }
}

/// Each creature's use-ability command carried out (S5: abilities), and each projectile flown.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn use_abilities(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut trace_lines: ResMut<ScriptTrace>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut casters: Query<(
        Entity,
        &ScriptObject,
        &Transform,
        &mut crate::world::level::Walker,
        Option<&mut Performer>,
        Option<&mut AnimationPlayer>,
        Option<&mut AnimationTransitions>,
        Option<&Casting>,
        Option<&ChildOf>,
        Option<&crate::world::level::ClipTree>,
    )>,
    mut projectiles: Query<
        (
            Entity,
            &mut Projectile,
            &mut Transform,
            Has<crate::render::vfx::ModelEffect>,
        ),
        Without<ScriptObject>,
    >,
    (children, hooks, names, globals, roots): (
        Query<&Children>,
        Query<&crate::render::vfx::CrustHook>,
        Query<&Name>,
        Query<&GlobalTransform>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    let now = creature_clock(&world);
    let mut abilities = Abilities {
        ground: ground.as_deref(),
        now,
        ms: time.delta_secs() * 1000.0,
        grid: grid.as_deref(),
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
        trace: &mut trace_lines,
        log: std::env::var_os("PARAGON_SCRIPT_TRACE").is_some(),
    };
    // The melee rings: places whose holders have stopped attacking their owner are let go, and the
    // creatures their owners perceive are recorded on the places they stand on.
    paragon_script::sweep_melee_rings(&mut abilities.world.0);
    let grid = abilities.grid;
    abilities.with(|f| ring_walls_refresh(grid, f));
    // The projectiles: each flies on, strikes on arriving, and says what it did the frame after.
    for (entity, mut p, mut at, drawn_as_model) in &mut projectiles {
        if let Some(health) = p.struck {
            let after = current_of(&abilities.world.0, p.target, 7);
            let line = format!(
                "{now:.2} s: projectile of ability {} struck {}: health {health:?} -> {after:?}",
                p.ability, p.target
            );
            abilities.say(line);
            if drawn_as_model {
                // It stays where it stopped and is removed as CProjectile's states 3 and 4 do
                // (vfx.rs's Landed): prj_base's ImpactTimeout and AlphaFade.
                commands
                    .entity(entity)
                    .remove::<Projectile>()
                    .insert(crate::render::vfx::Landed::of_row(&install.0, p.row));
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        }
        // One frame of the flight, by the game clock's dt (a pause stops it): the speed from the running one, the
        // position moved by it, and the arrival where the remainder is within the step (0x007E9170).
        let dt = (now - p.last).max(0.0);
        p.last = now;
        let total = p.from.truncate().distance(p.to.truncate()).max(1e-3);
        p.speed = p.flight.step(p.speed, dt);
        let step = p.speed * dt;
        let arrived = total - p.travelled <= step || now >= p.arrives + 10.0;
        p.travelled = if arrived { total } else { p.travelled + step };
        let along = (p.travelled / total).min(1.0);
        at.translation = p.start.lerp(p.to + Vec3::Z * PROJECTILE_HEIGHT, along);
        if arrived {
            let health = current_of(&abilities.world.0, p.target, 7);
            paragon_script::cast_impact_with(
                &mut abilities.world.0,
                p.caster,
                p.ability,
                p.target,
                p.item,
                p.to.to_array(),
                &[],
                p.result,
            );
            let line = format!(
                "{now:.2} s: projectile of ability {} arrives at {}: ABILITY_CAST_IMPACT queued (at {:.1} m/s)",
                p.ability, p.target, p.speed
            );
            abilities.say(line);
            p.struck = Some(health);
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit: true },
            });
            if !drawn_as_model {
                at.scale = Vec3::ZERO;
            }
        }
    }
    for (entity, object, at, mut walker, performer, player, transitions, casting, parent, tree) in &mut casters {
        let object = object.0;
        if abilities.world.0.update_held(object) {
            continue;
        }
        let state = match casting {
            Some(c) => *c,
            None => {
                // The hero takes a use from its queue itself (carry_out does not run its
                // commands); a placed creature's carry_out has taken it as current already.
                let front = abilities
                    .world
                    .0
                    .get(object)
                    .filter(|o| o.current.is_none())
                    .and_then(|o| o.commands.front())
                    .map(|c| c.kind);
                if front == Some(USE_ABILITY) {
                    abilities.world.0.start_next(object);
                }
                // A use whose sub-actions are done waits for its step's end and is not begun again (`under_way`).
                let Some(command) = abilities
                    .world
                    .0
                    .under_way(object)
                    .cloned()
                    .filter(|c| c.kind == USE_ABILITY)
                else {
                    continue;
                };
                let Some(state) = abilities.begin(object, &command) else {
                    continue;
                };
                state
            }
        };
        let mut body = Caster {
            at,
            tree: tree.copied(),
            walker: &mut walker,
            performer: performer.map(Mut::into_inner),
            player: player.map(Mut::into_inner),
            transitions: transitions.map(Mut::into_inner),
        };
        let (left, launched) = abilities.carry_out(object, state, &mut body);
        // A shape taken this frame (level.rs "changes shape") despawns the creature under the cast: the command is dropped
        // by the app's error handler (figure.rs), not each caller's `try_` form (#250: Howe's blood mage).
        match left {
            Some(s) => _ = commands.entity(entity).insert(s),
            None => _ = commands.entity(entity).remove::<Casting>(),
        }
        if let Some(mut p) = launched {
            // Released from where the caster held it (0x007E80E0 reads the hold node's place).
            if let Some(hold) =
                crate::render::vfx::hold_point(entity, p.crust, &children, &hooks, &names, &globals, to_level)
            {
                p.start = hold;
            }
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                    from: p.start,
                    to: p.to + Vec3::Z * PROJECTILE_HEIGHT,
                    seconds: p.arrives - p.launched,
                },
            });
            // Its look: prj_base's ModelName, an effect's model, played on it as it flies and
            // facing its way (vfx.rs); a sphere where it names none.
            let model = (p.row > 0)
                .then(|| install.0.worksheet_cell(PROJECTILES, p.row, "ModelName").ok())
                .flatten()
                .and_then(|c| c.text().map(str::to_owned))
                .filter(|m| !m.trim().is_empty());
            if let Some(model) = model {
                let way = (p.to - p.from).truncate();
                let turn = Quat::from_rotation_z(-way.x.atan2(way.y));
                let start = Transform::from_translation(p.start).with_rotation(turn);
                let mut spawned = commands.spawn((
                    Name::new(format!("projectile {model}")),
                    p,
                    start,
                    Visibility::default(),
                    crate::render::vfx::ModelEffect(model),
                ));
                if let Some(parent) = parent {
                    spawned.insert(ChildOf(parent.parent()));
                }
                continue;
            }
            let mesh = meshes.add(Sphere::new(PROJECTILE_RADIUS));
            let material = materials.add(StandardMaterial {
                base_color: Color::srgb(0.6, 0.7, 1.0),
                emissive: LinearRgba::rgb(4.0, 6.0, 12.0),
                unlit: true,
                ..default()
            });
            let start = Transform::from_translation(p.start);
            let mut spawned = commands.spawn((
                Name::new("projectile"),
                p,
                start,
                Mesh3d(mesh),
                MeshMaterial3d(material),
            ));
            if let Some(parent) = parent {
                spawned.insert(ChildOf(parent.parent()));
            }
        }
    }
}

/// PARAGON_MOVE="tag,x,y": the creature of that tag is given CommandMoveToLocation to (x, y) in the
/// game's coordinates once the area is up, for trying moves where no script asks for one.
fn test_move(mut world: ResMut<ScriptWorld>, time: Res<Time>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_MOVE") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').collect();
    let (Some(tag), Some(x), Some(y)) = (
        parts.first(),
        parts.get(1).and_then(|v| v.trim().parse::<f32>().ok()),
        parts.get(2).and_then(|v| v.trim().parse::<f32>().ok()),
    ) else {
        warn!("PARAGON_MOVE wants \"tag,x,y\"");
        return;
    };
    let Some(object) = world.0.by_tag(tag, 0) else {
        warn!("PARAGON_MOVE: no object tagged {tag}");
        return;
    };
    let area = world.0.get(object).map_or(0, |o| o.area);
    if let Some(o) = world.0.get_mut(object) {
        o.commands.clear();
    }
    world.0.add_command(
        object,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(paragon_script::Location {
                area,
                position: [x, y, 0.0],
                facing: 0.0,
                orientation: None,
            }),
            ..CommandData::default()
        },
    );
    info!("PARAGON_MOVE: {tag} (object {object}) to {x}, {y}");
}

/// Each creature's place and facing into the script world, as it moves (GetPosition, GetLocation,
/// the nearest objects); first, a creature a script placed or turned (SetPosition, SetFacing, ...:
/// the world's `placed`) is moved there, so the script's place is not lost to the drawn one (#22:
/// Mouse's human form set where the mouse is, bhm600cr_mouse's EVENT_TYPE_DIALOGUE). A creature a cut is playing
/// keeps its own place: the cut drives its model's place, not the object's (0x007CF450 sets the model's, not the
/// object's +0x120; DAOLib dev/CUTSCENES.md, "The actors"), so a script asks it where it was bound or where a script
/// put it, and the cut's release (0x007E10A0) can tell a creature a script moved from one it did not.
fn places_to_world(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Transform,
        Option<&mut crate::world::level::Walker>,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    (parents, hooks, named, roots): (
        Query<&ChildOf>,
        Query<(Entity, &crate::render::vfx::CrustHook, &GlobalTransform)>,
        Query<(Entity, &NamedNode, &GlobalTransform)>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    // The nodes read below, each given to the object whose model holds it: from the nodes up, not down every node of
    // every model each frame (#333).
    let mut nodes: HashMap<Entity, ModelPlaces> = HashMap::default();
    let owner = |node: Entity| {
        std::iter::successors(Some(node), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| creatures.contains(*e))
    };
    for (node, hook, global) in &hooks {
        if let Some(object) = owner(node) {
            let at = to_level.transform_point3(global.translation()).to_array();
            nodes.entry(object).or_default().crust.push((i32::from(hook.0), at));
        }
    }
    for (node, name, global) in &named {
        if let Some(object) = owner(node) {
            let places = nodes.entry(object).or_default();
            let slot = match name {
                NamedNode::Head => &mut places.head,
                NamedNode::Prop01 => &mut places.prop01,
            };
            slot.get_or_insert(to_level.transform_point3(global.translation()));
        }
    }
    let placed = std::mem::take(&mut world.0.placed);
    for (entity, object, mut at, walker, acting) in &mut creatures {
        let Some(o) = world.0.get_mut(object.0) else { continue };
        if placed.contains(&object.0) {
            at.translation = Vec3::from_array(o.position);
            at.rotation = Quat::from_rotation_z(o.facing.to_radians());
            if let Some(mut walker) = walker {
                walker.facing = o.facing.to_radians();
            }
            continue;
        }
        if !acting {
            o.position = at.translation.to_array();
            o.facing = at.rotation.to_euler(EulerRot::ZYX).0.to_degrees();
        }
        let ModelPlaces {
            mut crust,
            head,
            prop01,
        } = nodes.remove(&entity).unwrap_or_default();
        // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
        // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader finds
        // a hook by its id).
        crust.sort_by_key(|(id, _)| *id);
        o.creature.crust_nodes = crust;
        // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
        o.creature.head = head.map(|h| h.z - at.translation.z);
        // Its node Prop01, where a plain ranged attack's arrow is held (as `crate::render::vfx::hold_point` finds it, crust 0).
        o.creature.prop01 = prop01.map(|p| p.to_array());
    }
}

/// The places of an object's model's nodes that `places_to_world` gives the script world, in the level's space.
#[derive(Default)]
struct ModelPlaces {
    crust: Vec<(i32, [f32; 3])>,
    head: Option<Vec3>,
    prop01: Option<Vec3>,
}

/// A model node `places_to_world` reads by its name, marked as the node is made.
#[derive(Component, Clone, Copy)]
pub(crate) enum NamedNode {
    Head,
    Prop01,
}

/// The nodes named `head` and `Prop01` (in any case), marked once as they are named.
fn mark_named_nodes(mut commands: Commands, named: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &named {
        let node = if name.as_str().eq_ignore_ascii_case("head") {
            NamedNode::Head
        } else if name.as_str().eq_ignore_ascii_case("Prop01") {
            NamedNode::Prop01
        } else {
            continue;
        };
        commands.entity(entity).insert(node);
    }
}

/// How near a creature the one who starts a conversation with it walks: max(3, PerSpace + 1), the
/// creatures' PerSpace being under 2 (commands.md, CommandStartConversation).
const TALK_REACH: f32 = 3.0;

/// A path cut where it first comes within `range` of `target`: a move that stops in reach.
fn within(path: Vec<Vec3>, target: Vec2, range: f32) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::with_capacity(path.len());
    for p in path {
        if let Some(&from) = out.last()
            && p.truncate().distance(target) <= range
        {
            // Into the last leg as far as the edge of reach.
            let (a, b) = (from.truncate(), p.truncate());
            let t = (1..=16)
                .map(|step| step as f32 / 16.0)
                .find(|&s| a.lerp(b, s).distance(target) <= range)
                .unwrap_or(1.0);
            out.push(from.lerp(p, t));
            return out;
        }
        out.push(p);
    }
    out
}

/// EVENT_TYPE_DIALOGUE (18) run on a creature's or placeable's script, as a start-conversation
/// command's sub-action 12 runs it: its creator the speaker, resource 0 the dialog named; the
/// command done with success.
fn speak_to(world: &mut paragon_script::World, target: u32, speaker: u32, file: String) {
    let mut e = paragon_script::EventData::new(18);
    e.target = target;
    e.creator = speaker;
    e.resources = vec![file];
    let at = world.now;
    world.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    world.complete(speaker, SUCCESSFUL);
}

/// EVENT_TYPE_USE (14) to a placeable, its user the creator, int 0 1 where the user is on its
/// front side (the scripts' bVariation: a door swings away from its user). Its front is taken as
/// its model's +y turned by its facing. A body bag whose creature is still there is filled first, on any
/// use (0x006B9620, before the action check of sub-action 21: `paragon_script::fill_body_bag`).
fn use_placeable(
    script: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    user: u32,
) {
    with_functions(script, install, cache, talks, |f| {
        paragon_script::fill_body_bag(f, target)
    });
    let world = &mut script.0;
    let front = match (world.get(target), world.get(user)) {
        (Some(p), Some(u)) => {
            let facing = p.facing.to_radians();
            let ahead = Vec2::new(-facing.sin(), facing.cos());
            let to_user = Vec2::new(u.position[0] - p.position[0], u.position[1] - p.position[1]);
            ahead.dot(to_user) > 0.0
        }
        _ => true,
    };
    let mut e = paragon_script::EventData::new(14);
    e.target = target;
    e.creator = user;
    e.ints = vec![i32::from(front)];
    let at = world.now;
    world.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    info!("use {}", world.get(target).map_or("?", |o| o.tag.as_str()));
}

/// The animation tables' number among the m2da tables (anim_base): `TransitionTo` is a row's next.
const TABLE_ANIMATIONS: i32 = 0;
/// apr_base, the appearances.
const TABLE_APPEARANCE_ROWS: i32 = 2;

/// The clips of the PlayAnimation a creature is about to begin, made as it is asked, from its
/// appearance's trees (core's anb::ClipOf): the animation and what its `TransitionTo`s lead on to
/// (650 "Crouch Pray Enter", 652 its loop, 654 its exit), added to its graph and to its
/// `Performer`. The exe looks a clip up by the animation's row when the command runs, so a pattern
/// set by a script at run time (Lily's, 32, by bhm000ar_generic_area's Ambient_Start) is played as
/// one in the template is; Paragon once loaded the template's pattern's clips with the creature and
/// so played none of the other.
#[allow(clippy::type_complexity)]
fn fetch_clips(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    use paragon_script::Data;
    for (object, mut performer, graph, rest, tree) in &mut creatures {
        if performer.animation.is_some() {
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        let Some(command) = o
            .current
            .as_ref()
            .or(o.commands.front())
            .filter(|c| c.kind == PLAY_ANIMATION || c.kind == USE_ABILITY)
        else {
            continue;
        };
        let data = InstallData::new(&install.0, None);
        // A PlayAnimation's row; an ability's conjure and cast rows (its CastAnim, the talents' `sw_tal_*` among them,
        // which the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
        let first = command.ints.first().copied().unwrap_or(0);
        let starts = if command.kind == PLAY_ANIMATION {
            vec![first]
        } else {
            paragon_script::AbilityRow::read(&data, first)
                .map(|r| vec![r.conjure_anim, r.cast_anim])
                .unwrap_or_default()
        };
        for mut row in starts {
            // The chain of rows, a loop's exit and a one-shot's next, as far as the exe's sub-action goes (two).
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                );
                row = data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0);
            }
        }
    }
}

/// A creature's clip for an animation row, made from its appearance's trees (core's anb::ClipOf) and added to its graph and its
/// `Performer` if it is not there; its node and seconds, or none for a creature with no clip for the row.
#[allow(clippy::too_many_arguments)]
fn load_row(
    install: &daolib_sys::Index,
    graphs: &mut Assets<AnimationGraph>,
    clip_assets: &mut Assets<AnimationClip>,
    graph: &AnimationGraphHandle,
    rest: &crate::world::level::ClipRest,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    // The creator's override tree, loaded while the effect shows, is searched first [inferred: the pool's order; the
    // humanoid's own trees have no clip for the monster's grab rows, which the override tree holds].
    let borrowed = performer
        .borrowed
        .as_deref()
        .and_then(|name| install.anim_clip_in_tree(name, row));
    if borrowed.is_some() {
        if let Some(&have) = performer.borrowed_clips.get(&row) {
            return Some(have);
        }
    } else if let Some(&have) = performer.clips.get(&row) {
        return Some(have);
    }
    let from_partner = borrowed.is_some();
    // The weapon set's tree first, as HasAnimation asks each tree of the creature's set (0x00694E70; the order between
    // the two for a row both have is inferred, #169, as `own_cast_clip`'s).
    let file = borrowed
        .or_else(|| tree.style.and_then(|style| install.anim_clip_in_tree(style, row)))
        .or_else(|| install.anim_clip(tree.appearance, tree.gender, row))?;
    let clip = crate::creature::anim::read_clip(install, &file).ok()?;
    let mut animations = graphs.get_mut(&graph.0)?;
    let (mut made, _) = crate::creature::anim::bevy_clip(&clip, &rest.0);
    crate::audio::creature_sound::add_events(install, &file, &mut made);
    let root = animations.root;
    let node = animations.add_clip(clip_assets.add(made), 1.0, root);
    if from_partner {
        performer.borrowed_clips.insert(row, (node, clip.length));
    } else {
        performer.clips.insert(row, (node, clip.length));
        performer
            .cast_events
            .entry(row)
            .or_insert_with(|| cast_events(install, &file));
    }
    Some((node, clip.length))
}

/// One step of a creature's PlayAnimation under way (paragon_script's PlayingAnimation, the exe's
/// sub-action 37): the clip it asks for played, looping, and its next step timed; or the command
/// ended with its status. A COMMAND_LOOPING end leaves the loop playing (the exe's end handler does
/// not stop it, inferred); any other end goes back to the pause. Whether it ended.
fn step_animation(
    world: &mut World,
    install: &daolib_sys::Index,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
    trace_lines: &mut ScriptTrace,
    trace: bool,
) -> bool {
    let Some(mut playing) = body.performer.animation.take() else {
        return true;
    };
    let data = InstallData::new(install, None);
    let clips = &body.performer.clips;
    let (appearance, gender) = world
        .get(object)
        .map_or((0, 1), |o| (o.appearance, o.state.get("gender").copied().unwrap_or(1)));
    let borrowed = body.performer.borrowed.as_deref();
    // The clip played may be a Replacement's (core's lookup, for the picture), but the step is timed by the creature's own
    // node (0x00A5F7A0 takes no Replacement): one its trees lack has the length -1 s (`MISSING_NODE_MS`), so the step is
    // untimed and the command ends at its next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its
    // trees lack) ends in 0.05 s (#213).
    let own = |a: i32| {
        borrowed.is_some_and(|tree| install.anim_clip_in_tree(tree, a).is_some())
            || has_own_node(
                install,
                &crate::world::level::ClipTree {
                    appearance,
                    gender,
                    style: None,
                },
                a,
            )
    };
    let length = |a: i32| match clips.get(&a) {
        Some(&(_, seconds)) if own(a) => seconds,
        _ => MISSING_NODE_MS as f32 / 1000.0,
    };
    match playing.step(&data, &length) {
        AnimationStep::Run { play, seconds } => {
            if let Some(&(node, _)) = play.and_then(|a| body.performer.clips.get(&a)) {
                body.transitions.play(body.player, node, BLEND).repeat();
            }
            body.performer.until = Some(now + seconds);
            body.performer.animation = Some(playing);
            false
        }
        AnimationStep::End { status, play } => {
            world.complete(object, status);
            trace_lines.push(format!("{now:.2} s: object {object} completes its animation, {status}"));
            if trace {
                info!("{now:.2} s: object {object} completes its animation, {status}");
            }
            let looped = play.and_then(|a| body.performer.clips.get(&a)).map(|&(node, _)| node);
            match looped {
                Some(node) if status == LOOPING => _ = body.transitions.play(body.player, node, BLEND).repeat(),
                _ if status == LOOPING => {}
                _ => {
                    let pause = body.performer.pause;
                    body.transitions.play(body.player, pause, BLEND).repeat();
                }
            }
            true
        }
    }
}

/// What a command put back by a load does at its first step.
#[derive(Debug, PartialEq)]
enum Resume {
    /// Its saved sub-action list is empty: it ends with success.
    Complete,
    /// A wait with so many seconds left.
    Wait(f32),
    /// An animation with so many seconds already played.
    Animation(f32),
    /// A swing or a conjure saved after its first step (flag 0 set): its set-up is skipped and only the time left counts
    /// down. No clip is restarted and the impact event is lost, as the exe's (DAOLib dev/SAVES.md :98); the creature
    /// stands in its pause for that time, the command then ending with success.
    Hold(f32),
    /// A move through points (52): the waypoint index it was at; the route is made again from where the creature stands.
    Waypoint(i32),
    /// The handler's first step as for a new command: the moves 4, 14 and 15 and the turn (the route made again from
    /// the present place, the full timeout, ended at once if in reach; the turn from the present facing), a swing or a
    /// conjure saved before its first step (flag 0 clear), a one-tick step still in the list (50, 8, 2, 48).
    Begin,
}

/// How a command with these saved sub-actions resumes. The waits' and animations' own time (sub-actions 36 and 37: the
/// duration and the elapsed milliseconds) is kept; the others are the nearest behaviour, a fresh begin, which is said.
fn resume_of(command: &CommandData, subs: &[paragon_script::Subaction]) -> Resume {
    use paragon_script::{
        SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_SWING, SUBACTION_WAIT,
    };
    if subs.is_empty() {
        return Resume::Complete;
    }
    let find = |kind: u32| subs.iter().find(|s| s.kind == kind);
    match command.kind {
        WAIT => find(SUBACTION_WAIT).map_or(Resume::Begin, |s| {
            // The duration is Length, seeded from data int 0 only where Length is 0 (0x007A20C0); the runner counts
            // TimeIndex only for a timed sub-action, so an untimed one has all its duration left.
            let (total, elapsed) = if s.length_ms > 0 {
                (s.length_ms, s.elapsed_ms)
            } else {
                (s.ints.first().copied().unwrap_or(0), 0)
            };
            Resume::Wait((total - elapsed).max(0) as f32 / 1000.0)
        }),
        // Flag 0 is the set-up's: set, the handler only counts Length - TimeIndex down (a timed one, else nothing left).
        ATTACK | USE_ABILITY => subs
            .iter()
            .find(|s| {
                matches!(s.kind, SUBACTION_SWING | SUBACTION_CONJURE) && s.flags.first().copied().unwrap_or(false)
            })
            .map_or(Resume::Begin, |s| {
                let left = if s.length_ms > 0 { s.length_ms - s.elapsed_ms } else { 0 };
                Resume::Hold(left.max(0) as f32 / 1000.0)
            }),
        MOVE_TO_POINTS => find(SUBACTION_MOVE_POINTS)
            .and_then(|s| s.ints.get(5).copied())
            .map_or(Resume::Begin, |i| Resume::Waypoint(i.max(0))),
        // Flag 0 clear: the set-up has not run, the handler plays the clip from its top.
        PLAY_ANIMATION => find(SUBACTION_ANIMATION)
            .filter(|s| s.flags.first().copied().unwrap_or(false))
            .map_or(Resume::Begin, |s| {
                Resume::Animation(s.elapsed_ms.max(0) as f32 / 1000.0)
            }),
        _ => Resume::Begin,
    }
}

/// When a Wait ends, or None for a command not carried out here.
fn begin(command: &CommandData, now: f32) -> Option<(f32, Option<AnimationNodeIndex>)> {
    match command.kind {
        WAIT => Some((now + command.floats.first().copied().unwrap_or(0.0), None)),
        _ => None,
    }
}

/// An ability's clip as the creature's own: core's lookup falls back to the creature's pause where its trees have
/// no clip for an animation (the rat's and the stone golem's have no cast), and the engine plays nothing then. A
/// clip of a cast row (`CASTS`) that is the pause itself is therefore none; any other row's is kept.
pub fn own_clip(row: i32, file: Option<String>, pause: Option<&str>) -> Option<String> {
    file.filter(|f| !CASTS.contains(&row) || Some(f.as_str()) != pause)
}

#[cfg(test)]
mod death_loot_tests {
    use super::InstallData;

    /// GetM2DA*'s table number -1 names a table file (DAOLib dev/script_commands/actionsys.md): the treasure
    /// scripts read their item tables so (`TS_DarkspawnCreNormal`), lower case with the extension.
    /// The install's own values the fight rules read (skipped where there is no install): the difficulty table's bonuses
    /// for the party (Normal +5 attack and defence, applied to CREATURE_RANK_PLAYER alone: core_difficulty_h), and the clips
    /// the engine's animation lengths give (DAOLib COMBAT.md, "An instant effect with an animation becomes temporary"; PARTY.md,
    /// "Activating with an animation queues a Wait").
    #[test]
    fn the_installs_difficulty_and_animation_lengths() {
        use paragon_script::Data as _;
        let path = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !path.join("bin_ship").exists() {
            return;
        }
        let cache = std::env::temp_dir().join("paragon-index");
        let index = daolib_sys::Index::build(&path, None, Some(&cache)).expect("index");
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_float(211, "DefenseBonus", 1, ""), Some(5.0));
        assert_eq!(data.m2da_float(211, "AttackBonus", 1, ""), Some(5.0));
        // The Harrowing's demon (apr_base 27) appears over 4.1667 s (row 648); a male human's knockdown clip is 1.367 s.
        let appear = data.animation_length(27, 1, 648).expect("the demon's appear clip");
        assert!((appear - 4.1667).abs() < 0.01, "{appear}");
        let fall = data.animation_length(1, 1, 148).expect("a human's knockdown clip");
        assert!((fall - 1.367).abs() < 0.01, "{fall}");
        // The Harrowing's rage demon is knocked down for 1.166 s in the original (Eluvian, ability 90019): its own tree's clip.
        let demon_fall = data.animation_length(27, 1, 148).expect("the demon's knockdown clip");
        assert!((demon_fall - 7.0 / 6.0).abs() < 0.01, "{demon_fall}");
        // The Harrowing bear's Rage (CastAnim 2023): its cast impact is the clip's event (1.25 s in Eluvian).
        let file = index.anim_clip(9, 1, 2023).expect("the bear's rage file");
        let impact = crate::scripting::cast_events(&index, &file)[0].expect("the rage clip's cast impact event");
        assert!((impact - 1.25).abs() < 0.1, "{impact}");
    }

    #[test]
    fn a_table_named_by_a_script_is_its_gda_file() {
        assert_eq!(
            InstallData::file_of("TS_DarkspawnCreNormal"),
            "ts_darkspawncrenormal.gda"
        );
        assert_eq!(InstallData::file_of("ts_x.GDA"), "ts_x.gda");
    }

    #[test]
    fn a_cast_clip_that_is_the_pause_is_none() {
        use super::{CASTS, own_clip};
        let cast = CASTS[2];
        assert_eq!(
            own_clip(cast, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")),
            None
        );
        assert_eq!(
            own_clip(cast, Some("c_golema.ua_acast.ani".into()), Some("c_golema.dormant.ani")).as_deref(),
            Some("c_golema.ua_acast.ani")
        );
        // Another row (a swing) is kept even where it is the pause's file.
        assert_eq!(
            own_clip(100, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")).as_deref(),
            Some("c_rat.pause.ani")
        );
        assert_eq!(own_clip(cast, None, Some("p.ani")), None);
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;
    use paragon_script::{
        SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_PENDING, SUBACTION_SWING,
        SUBACTION_WAIT, Subaction,
    };

    fn sub(kind: u32, elapsed_ms: i32, length_ms: i32) -> Subaction {
        Subaction {
            kind,
            elapsed_ms,
            length_ms,
            ..Subaction::default()
        }
    }

    fn flagged(s: Subaction) -> Subaction {
        Subaction { flags: vec![true], ..s }
    }

    fn of(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// A command put back by a load resumes from its saved sub-actions (DAOLib dev/SAVES.md :92): an empty list ends it
    /// with success, a wait and an animation keep their elapsed time, the rest begins again.
    #[test]
    fn a_resumed_command_goes_on_from_its_sub_actions() {
        assert_eq!(resume_of(&of(WAIT), &[]), Resume::Complete);
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 400, 1000)]),
            Resume::Wait(0.6)
        );
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 2000, 1000)]),
            Resume::Wait(0.0)
        );
        let untimed = Subaction {
            ints: vec![1500],
            ..sub(SUBACTION_WAIT, 500, 0)
        };
        assert_eq!(
            resume_of(&of(WAIT), &[untimed]),
            Resume::Wait(1.5),
            "the duration from the data where none is kept, none of it spent (the runner counts only a timed one)"
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[flagged(sub(SUBACTION_ANIMATION, 1250, 3000))]),
            Resume::Animation(1.25)
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_ANIMATION, 1250, 3000)]),
            Resume::Begin,
            "flag 0 clear: set up from the top"
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_WAIT, 0, 0)]),
            Resume::Begin
        );
        assert_eq!(resume_of(&of(ATTACK), &[sub(SUBACTION_PENDING, 0, 0)]), Resume::Begin);
    }

    /// A swing or a conjure saved after its first step only counts its time down, with no impact; before it, it runs
    /// normally (DAOLib dev/SAVES.md :98).
    #[test]
    fn a_swing_or_conjure_waits_out_its_time_with_no_impact() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 300, 1000))]),
            Resume::Hold(0.7)
        );
        assert_eq!(
            resume_of(&of(USE_ABILITY), &[flagged(sub(SUBACTION_CONJURE, 2500, 2000))]),
            Resume::Hold(0.0)
        );
        assert_eq!(
            resume_of(&of(ATTACK), &[sub(SUBACTION_SWING, 0, 0)]),
            Resume::Begin,
            "saved before its first step: PENDING and the clip, as new"
        );
        // A one-tick step in front of it is not a swing; the swing behind it decides.
        assert_eq!(
            resume_of(
                &of(ATTACK),
                &[sub(SUBACTION_PENDING, 0, 0), flagged(sub(SUBACTION_SWING, 100, 400))]
            ),
            Resume::Hold(0.3)
        );
        for one_tick in [50, 8, 2, 48] {
            assert_eq!(resume_of(&of(USE_ABILITY), &[sub(one_tick, 0, 0)]), Resume::Begin);
        }
    }

    /// The moves set up again (their flag 0 is blanked in the save), the turn keeps its flag and turns on from the
    /// present facing; the move through points keeps its waypoint index.
    #[test]
    fn moves_and_turns_begin_again_and_points_keep_their_index() {
        for (command, sub_kind) in [
            (MOVE_TO_LOCATION, 14),
            (MOVE_TO_OBJECT, 4),
            (MOVE_TO_OBJECT, 15),
            (TURN, 42),
        ] {
            assert_eq!(resume_of(&of(command), &[sub(sub_kind, 700, 0)]), Resume::Begin);
        }
        let points = Subaction {
            ints: vec![0, 0, 0, 0, 0, 2],
            ..sub(SUBACTION_MOVE_POINTS, 0, 0)
        };
        assert_eq!(resume_of(&of(MOVE_TO_POINTS), &[points]), Resume::Waypoint(2));
    }
}

/// The hero character creation makes, against what the game itself makes (Eluvian's `chargen` over a new game, 2026-10-21,
/// the same choices each time: the scripts' own starting equipment and points, the player's spending of them as the screen
/// sends it). Skipped where there is no install.
#[cfg(test)]
mod chargen_tests {
    use super::*;
    use std::path::PathBuf;

    fn game() -> Option<PathBuf> {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        game.join("bin_ship").exists().then_some(game)
    }

    /// The hero a creation makes, its world kept.
    fn made(c: &Chargen) -> Option<(ScriptWorld, daolib_sys::Index)> {
        let game = game()?;
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let mut world = ScriptWorld(world_of_campaign(&game, &install));
        let mut cache = ScriptCache::default();
        make_character(&mut world, &install, &mut cache, None, c).expect("made");
        // What the end of creation queued for the module (MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
        // origin's area), delivered as the frame's dispatcher does.
        let mut scripts = InstallScripts {
            install: &install,
            cache: &mut cache.0,
        };
        let data = InstallData::new(&install, None);
        paragon_script::dispatch(&mut world.0, &mut scripts, Some(&data));
        Some((world, install))
    }

    fn base(world: &ScriptWorld, property: i32) -> f32 {
        paragon_script::property(&world.0, world.0.hero(), property, 2)
    }

    /// What a made hero is, to compare.
    #[derive(Debug, PartialEq)]
    struct Hero {
        attributes: [f32; 6],
        health: f32,
        mana: f32,
        points: [f32; 4],
        level: f32,
        experience: f32,
        background: f32,
        class: f32,
        abilities: Vec<i32>,
        equipped: Vec<(i32, String)>,
        other_set: Vec<((i32, i32), String)>,
        backpack: Vec<(String, i32)>,
        flags: Vec<i32>,
        tactics: (i32, u8, u8, bool),
        start: Option<(String, String)>,
        name: String,
        tag: String,
        party: Vec<u32>,
        appearance: i32,
    }

    fn hero_of(world: &ScriptWorld) -> Hero {
        let w = &world.0;
        let hero = w.hero();
        let o = w.get(hero).unwrap();
        let resref = |i: u32| w.get(i).map(|o| o.resref.clone()).unwrap_or_default();
        let mut abilities: Vec<i32> = o.abilities.iter().copied().collect();
        abilities.sort_unstable();
        let mut equipped: Vec<(i32, String)> = o.equipped.iter().map(|(s, i)| (*s, resref(*i))).collect();
        equipped.sort();
        let other_set = o.weapon_sets.iter().map(|(k, i)| (*k, resref(*i))).collect();
        let backpack = w
            .backpack(hero)
            .iter()
            .filter(|i| !resref(**i).starts_with("gen_im_cft"))
            .map(|i| {
                (
                    resref(*i),
                    w.get(*i).and_then(|o| o.item.as_ref()).map_or(0, |i| i.stack),
                )
            })
            .collect();
        // PLT_GEN00PT_BACKGROUNDS, by its GUID.
        let flags = (0..300)
            .filter(|f| w.plot_flag("C9736A91F42440758E570D9ECD796597", *f))
            .collect();
        Hero {
            attributes: [1, 2, 3, 4, 5, 6].map(|p| base(world, p)),
            health: base(world, 7),
            mana: base(world, 8),
            points: [34, 35, 36, 38].map(|p| base(world, p)),
            level: base(world, 12),
            experience: base(world, 13),
            background: base(world, 37),
            class: base(world, 27),
            abilities,
            equipped,
            other_set,
            backpack,
            flags,
            tactics: (
                o.creature.num_tactics,
                o.creature.tactic_preset_type,
                o.creature.tactic_preset_index,
                o.creature.tactic_dirty,
            ),
            start: w.area_transition.clone(),
            name: o.strings.get("name").cloned().unwrap_or_default(),
            tag: o.tag.clone(),
            party: paragon_script::party_members(w),
            appearance: o.appearance,
        }
    }

    /// What the game makes of each origin's hero (Eluvian's `chargen`, the choices below, read once the area has begun):
    /// the attributes, health and mana the class and race give and the player's points added, no point left, the abilities
    /// with the background's and the race's, the items the origin's row gives (the poultices one stack), the one plot flag
    /// of the background, the creature's tactics and where the origin begins.
    #[test]
    fn each_origin_makes_the_games_hero() {
        let poultices = || vec![("gen_im_qck_health_101".to_owned(), 3)];
        let worn = |list: &[(i32, &str)]| list.iter().map(|(s, r)| (*s, (*r).to_owned())).collect::<Vec<_>>();
        struct Origin {
            name: &'static str,
            c: Chargen,
            attributes: [f32; 6],
            health: f32,
            mana: f32,
            abilities: Vec<i32>,
            equipped: Vec<(i32, String)>,
            sets: Vec<((i32, i32), &'static str)>,
            backpack: Vec<(String, i32)>,
            flag: i32,
            tactics: i32,
            area: &'static str,
            appearance: i32,
        }
        let origins = [
            Origin {
                name: "human mage",
                c: chargen(3, 1, 2, 4, &[(4, 3), (3, 2)], &[100011, 10001, 10104]),
                attributes: [11.0, 11.0, 16.0, 19.0, 12.0, 10.0],
                health: 85.0,
                mana: 115.0,
                abilities: vec![4001, 4002, 4023, 10001, 10104, 100011, 100061, 100110, 200254],
                equipped: worn(&[(4, "gen_im_cth_mag_app"), (6, "gen_im_arm_bot_lgt_ltr")]),
                sets: vec![],
                backpack: vec![],
                flag: 0,
                tactics: 3,
                area: "bhm500ar_tower_harrowing",
                appearance: 15,
            },
            Origin {
                name: "human noble warrior",
                c: chargen(3, 1, 1, 5, &[(1, 3), (6, 2)], &[100011, 14, 3028]),
                attributes: [18.0, 14.0, 10.0, 11.0, 11.0, 15.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 617, 3028, 4001, 4002, 4022, 100011, 100100, 100101],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_lsw_lsw"),
                    (1, "gen_im_arm_shd_sml_wdn"),
                    (4, "gen_im_arm_cht_lgt_rlr"),
                    (6, "gen_im_arm_bot_lgt_rlr"),
                    (7, "gen_im_arm_glv_lgt_rlr"),
                ]),
                sets: vec![((1, 0), "gen_im_wep_rng_sbw_sbw")],
                backpack: poultices(),
                flag: 7,
                tactics: 2,
                area: "bhn100ar_castle_cousland",
                appearance: 15,
            },
            Origin {
                name: "dalish elf rogue",
                c: chargen(2, 2, 3, 1, &[(2, 3), (5, 2)], &[100011, 3026, 100075]),
                attributes: [10.0, 17.0, 14.0, 12.0, 16.0, 10.0],
                health: 90.0,
                mana: 90.0,
                abilities: vec![603, 3026, 4001, 4002, 4020, 100011, 100051, 100071, 100075],
                equipped: worn(&[
                    (0, "gen_im_wep_rng_sbw_sbw"),
                    (4, "gen_im_arm_cht_lgt_dal"),
                    (6, "gen_im_arm_bot_lgt_dal"),
                    (7, "gen_im_arm_glv_lgt_dal"),
                ]),
                sets: vec![((1, 0), "gen_im_wep_mel_dag_dar"), ((1, 1), "gen_im_wep_mel_dag_dar")],
                backpack: poultices(),
                flag: 4,
                tactics: 2,
                area: "bed100ar_forest_clearing",
                appearance: 2,
            },
            Origin {
                name: "dwarf noble rogue",
                c: chargen(1, 1, 3, 5, &[(2, 3), (5, 2)], &[100011, 3026, 100075]),
                attributes: [11.0, 18.0, 12.0, 10.0, 16.0, 12.0],
                health: 90.0,
                mana: 90.0,
                abilities: vec![603, 3026, 3080, 4001, 4002, 4020, 100011, 100071, 100075, 100100],
                equipped: worn(&[
                    (4, "gen_im_arm_cht_med_dwi"),
                    (6, "gen_im_arm_bot_med_dwi"),
                    (7, "gen_im_arm_glv_med_dwi"),
                ]),
                sets: vec![],
                backpack: poultices(),
                flag: 2,
                tactics: 2,
                area: "bdn120ar_royal_palace",
                appearance: 3,
            },
            Origin {
                name: "dwarf commoner warrior",
                c: chargen(1, 1, 1, 2, &[(1, 3), (6, 2)], &[100011, 14, 3028]),
                attributes: [18.0, 14.0, 10.0, 10.0, 10.0, 17.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 3028, 3044, 3080, 4001, 4002, 4022, 100011, 100021, 100100],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_dag_dag"),
                    (1, "gen_im_wep_mel_dag_dag"),
                    (4, "gen_im_arm_cht_lgt_dus"),
                    (6, "gen_im_arm_bot_lgt_dus"),
                    (7, "gen_im_arm_glv_lgt_dus"),
                ]),
                sets: vec![],
                backpack: poultices(),
                flag: 1,
                tactics: 2,
                area: "bdc200ar_slums",
                appearance: 3,
            },
            // The game's hero, read once the origin's area has begun, wears the clothing its script puts on him; here
            // the template's own items, which that script then changes.
            Origin {
                name: "city elf warrior",
                c: chargen(2, 1, 1, 3, &[(1, 3), (6, 2)], &[100061, 14, 3028]),
                attributes: [17.0, 13.0, 12.0, 12.0, 10.0, 15.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 3028, 3044, 4001, 4002, 4022, 100011, 100061, 100100],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_dag_dag"),
                    (1, "gen_im_wep_mel_dag_dag"),
                    (4, "gen_im_arm_cht_lgt_ltr"),
                    (6, "gen_im_arm_bot_lgt_ltr"),
                    (7, "gen_im_arm_glv_lgt_ltr"),
                ]),
                backpack: vec![
                    ("gen_im_cth_com_f02".to_owned(), 1),
                    ("gen_im_qck_health_101".to_owned(), 3),
                ],
                sets: vec![],
                flag: 3,
                tactics: 2,
                area: "bec110ar_players_house",
                appearance: 2,
            },
        ];
        for o in origins {
            let Some((world, _)) = made(&o.c) else { return };
            let h = hero_of(&world);
            let at = |what: &str| format!("{}: {what}", o.name);
            assert_eq!(h.attributes, o.attributes, "{}", at("attributes"));
            assert_eq!((h.health, h.mana), (o.health, o.mana), "{}", at("health and mana"));
            assert_eq!(h.points, [0.0; 4], "{}", at("points left"));
            assert_eq!((h.level, h.experience), (1.0, 0.0), "{}", at("level"));
            assert_eq!(h.abilities, o.abilities, "{}", at("abilities"));
            // Made ammunition has no template: the game's own listing leaves it out.
            let worn: Vec<_> = h.equipped.iter().filter(|(_, r)| !r.is_empty()).cloned().collect();
            assert_eq!(worn, o.equipped, "{}", at("worn"));
            let sets: Vec<_> = h
                .other_set
                .iter()
                .filter(|(_, r)| !r.is_empty())
                .map(|(k, r)| (*k, r.as_str()))
                .collect();
            assert_eq!(sets, o.sets, "{}", at("the other weapon set"));
            assert_eq!(h.backpack, o.backpack, "{}", at("backpack"));
            assert_eq!(h.flags, [o.flag], "{}", at("background flags"));
            assert_eq!(h.tactics.0, o.tactics, "{}", at("tactics slots"));
            assert_eq!(h.tactics.1, 2, "{}", at("a predefined tactics preset"));
            assert_eq!(
                h.start.as_ref().map(|s| s.0.as_str()),
                Some(o.area),
                "{}",
                at("the origin's area")
            );
            assert_eq!(
                (h.name.as_str(), h.tag.as_str()),
                ("Tester", "player"),
                "{}",
                at("name")
            );
            assert_eq!(h.party, [world.0.hero()], "{}", at("party"));
            assert_eq!(h.appearance, o.appearance, "{}", at("appearance"));
        }
    }

    /// The Quick Play (nothing spent by the maker) ends the screen with exit point 1, where sys_chargen spends the points
    /// left by its tables; the pages' (every point spent by the player) with 2, where it spends none: a character made with
    /// his points spent must not have them spent again.
    #[test]
    fn creation_ends_with_the_movies_exit_point() {
        assert_eq!(chargen(3, 1, 2, 4, &[], &[]).exit_point(), 1);
        assert_eq!(chargen(3, 1, 2, 4, &[(4, 5)], &[]).exit_point(), 2);
        assert_eq!(chargen(3, 1, 2, 4, &[], &[100011]).exit_point(), 2);
    }

    fn chargen(
        race: i32,
        gender: i32,
        class: i32,
        background: i32,
        attributes: &[(i32, i32)],
        abilities: &[i32],
    ) -> Chargen {
        Chargen {
            gender,
            race,
            class,
            background,
            sound_set: String::new(),
            attributes: attributes.to_vec(),
            abilities: abilities.to_vec(),
            name: "Tester".into(),
            exit: None,
        }
    }
}

/// The rage demon's swing clips, with the events the game's files give them (c_ragedemon.atk_v*.evt, read through ghilana
/// 2026-10-21): only a plain event 1 strikes with the main hand, so a demon swings five clips and strikes with two of
/// them (Eluvian, the Harrowing: 13 of 25 swings with an impact, at 0.78 to 0.81 s and 1.17 to 1.20 s).
#[cfg(test)]
mod swing_event_tests {
    use super::*;

    fn event(time: f64, id: u32, text: &str) -> daolib_sys::ClipEvent {
        daolib_sys::ClipEvent {
            time,
            id,
            target: 1,
            text: text.into(),
        }
    }

    #[test]
    fn a_left_impact_belongs_to_the_off_hand() {
        let v1 = SwingEvents::of(&[event(0.83, 19, " "), event(0.97, 1, "|Left")]);
        assert_eq!(v1.impacts, [(0.97, 1)]);
        let v3 = SwingEvents::of(&[event(0.53, 1, "|Left"), event(1.07, 19, ""), event(1.17, 1, "")]);
        assert_eq!(v3.impacts, [(0.53, 1), (1.17, 0)]);
        let v6 = SwingEvents::of(&[event(0.87, 7, ""), event(0.9, 19, "|Left")]);
        assert!(v6.impacts.is_empty());
    }

    #[test]
    fn impacts_come_in_time_order_and_react_is_the_first_event_2() {
        let e = SwingEvents::of(&[
            event(1.2, 1, ""),
            event(0.8, 2, ""),
            event(0.87, 2, ""),
            event(0.5, 1, "|Left"),
        ]);
        assert_eq!(e.impacts, [(0.5, 1), (1.2, 0)]);
        assert_eq!(e.react, Some(0.8));
    }

    /// A pose's clip raises each of its impact events once as its time passes them, frame by frame, and a loop once a
    /// cycle: Werewolf A's Overwhelm enter (3.567 s, six events 7) and its loop (1.1 s, two), as the game's files have
    /// them (#262).
    fn clip(impacts: &[(f32, &str)], length: f32, repeat: bool) -> PoseClip {
        PoseClip {
            impacts: impacts.iter().map(|&(t, s)| (t, s.to_owned())).collect(),
            length,
            repeat,
            started: 10.0,
            raised: -1.0,
        }
    }

    #[test]
    fn a_pose_clip_raises_each_impact_as_it_passes() {
        let enter = [
            (0.0, ""),
            (0.6, ""),
            (1.43, "|PlayHit"),
            (1.9, "|PlayHit"),
            (2.53, ""),
            (3.13, ""),
        ];
        let mut c = clip(&enter, 3.567, false);
        // The first tick, at its start, gives the one at 0 s.
        assert_eq!(c.passed(10.0), [""]);
        let mut count = 1;
        let mut t = 10.0;
        while t < 15.0 {
            t += 1.0 / 60.0;
            count += c.passed(t).len();
        }
        assert_eq!(count, 6, "a one-shot's events once, none after its end");
        let mut l = clip(&[(0.27, "|PlayHit"), (0.77, "|PlayHit")], 1.1, true);
        let mut count = 0;
        let mut t = 10.0;
        while t < 10.0 + 3.3 - 1e-3 {
            count += l.passed(t).len();
            t += 1.0 / 30.0;
        }
        assert_eq!(count, 6, "three cycles of the loop, two each");
        // A long frame passes several at once.
        let mut l = clip(&[(0.27, ""), (0.77, "")], 1.1, true);
        assert_eq!(l.passed(10.0 + 2.2).len(), 4);
    }

    /// A creature with only a main-hand record strikes at a plain impact and not at a "|Left" one.
    #[test]
    fn a_hand_with_no_record_strikes_nothing() {
        let swing = paragon_script::Swing {
            hands: [
                paragon_script::Hand {
                    result: 1,
                    target: 2,
                    effect: 106,
                },
                paragon_script::Hand::default(),
            ],
            duration: None,
            aim_loop: None,
            left: false,
        };
        assert_eq!(swing.of_hand(0).hands[0].result, 1);
        assert_eq!(swing.of_hand(1).hands[0].result, 0);
        assert_eq!(swing.of_hand(1).hands[1].result, 0);
    }
}

/// An item's value (`ItemCost`, +0x5A8) as its template load computes it (0x00755430, read by lib-agent-2): the
/// template's `Cost` times materialrules' `CostMultiplier` for the material type's `Material` (1.0 where none), truncated,
/// plus itemprps' `BaseCost` times the power for each property, then for ammunition (bitm_base `Type` 7) `max(1, trunc(v *
/// 0.33))`. The runes' own values are added too in the exe; no template names a rune here. It is a per-unit value, the
/// stack no factor. A saved item keeps the value the save gave (the loader copies field 1001 as it is).
fn item_value(
    install: &daolib_sys::Index,
    cost: i32,
    material_type: i32,
    base_item: i32,
    properties: &[(i32, i32)],
) -> i32 {
    let number =
        |table: i32, row: i32, column: &str| install.worksheet_cell(table, row, column).ok().and_then(|c| c.number());
    let multiplier = number(89, material_type, "Material")
        .and_then(|m| number(159, m as i32, "CostMultiplier"))
        .unwrap_or(1.0);
    let costs: Vec<(i32, i32)> = properties
        .iter()
        .map(|&(id, power)| (number(107, id, "BaseCost").unwrap_or(0.0) as i32, power))
        .collect();
    value_of(cost, multiplier, &costs, number(6, base_item, "Type") == Some(7.0))
}

/// The arithmetic of [`item_value`]: `costs` are (BaseCost, power) of the properties.
fn value_of(cost: i32, multiplier: f64, costs: &[(i32, i32)], ammunition: bool) -> i32 {
    let mut value = (f64::from(cost) * multiplier) as i32;
    for &(base, power) in costs {
        value = value.saturating_add(base.saturating_mul(power));
    }
    if ammunition && value > 0 {
        value = ((f64::from(value) * 0.33) as i32).max(1);
    }
    value
}

#[cfg(test)]
mod item_value_tests {
    use super::value_of;

    #[test]
    fn an_items_value_follows_the_template_loads_formula() {
        // lib-agent-2's check: Cost 3000, Drakeskin x18, one property of BaseCost 2500 at power 5.
        assert_eq!(value_of(3000, 18.0, &[(2500, 5)], false), 66500);
        // 34 arrows in a save: 4000 x 0.33 = 1320; the stack is no factor. A cheap arrow is worth at least 1.
        assert_eq!(value_of(0, 1.0, &[(4000, 1)], true), 1320);
        assert_eq!(value_of(1, 1.0, &[], true), 1);
        assert_eq!(value_of(0, 1.0, &[], true), 0);
    }
}

#[cfg(test)]
mod step_length_tests {
    use super::{MISSING_NODE_MS, animation_step_length_ms, has_own_node};

    /// AnimationStepLength (0x006957A0) over the arcane horror's casts, its nodes' lengths from its files: Cast Direct
    /// (246, 1300 ms) runs on into Cast Direct end (290, 767 ms), Cast Area (247, 2267 ms) into Cast Area end (291), which it
    /// lacks (-1000 ms), both to the pause (1, a loop). Four fifths of each are sub-action 37's 1654 ms and 1014 ms, as
    /// vanilla's horror's Spirit Blasts last 1.69 to 1.79 s and its area casts 1.05 to 1.15 s (#213).
    #[test]
    fn a_missing_node_counts_minus_a_second() {
        let node = |r: i32| match r {
            246 => 1300,
            290 => 767,
            247 => 2267,
            291 => MISSING_NODE_MS,
            1 => 1267,
            _ => 0,
        };
        let looping = |r: i32| r == 1;
        let next = |r: i32| match r {
            246 => 290,
            247 => 291,
            290 | 291 => 1,
            _ => 0,
        };
        let cut = |l: i32| l - l * 20 / 100;
        assert_eq!(animation_step_length_ms(246, &node, &looping, &next), 2067);
        assert_eq!(cut(2067), 1654);
        assert_eq!(animation_step_length_ms(247, &node, &looping, &next), 1267);
        assert_eq!(cut(1267), 1014);
        // A loop answers its own length; a chain stops after five nodes.
        assert_eq!(animation_step_length_ms(1, &node, &looping, &next), 1267);
        let endless = |r: i32| r + 1;
        assert_eq!(animation_step_length_ms(10, &|_| 100, &|_| false, &endless), 500);
    }

    /// The arcane horror's own nodes (apr_base row 12, `c_arcanea_*.anb`): Cast Area 247 and Cast Direct end 290, but not
    /// Cast Area end 291 nor Talent: Threaten 149 (its taunt), which core's lookup would give the pause for.
    #[test]
    fn the_arcane_horrors_own_nodes() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let horror = crate::world::level::ClipTree {
            appearance: 12,
            gender: 1,
            style: None,
        };
        assert!(has_own_node(&install, &horror, 247));
        assert!(has_own_node(&install, &horror, 290));
        assert!(!has_own_node(&install, &horror, 291));
        assert!(!has_own_node(&install, &horror, 149));
    }
}

#[cfg(test)]
mod clock_tests {
    use super::{ScriptWorld, creature_clock};

    /// A creature's command timers run on the world's clock, which stands while a script's cutscene holds the world (the
    /// creature's Update dt is world time, DAOLib dev/TURN_BASED.md; a cut holds the world timer and every Update, dev/CUTSCENES.md):
    /// a wait due 2 s after it began, 1 s before a 5 s cut, is still 1 s off after it, not done at once.
    #[test]
    fn a_commands_wait_stands_through_a_cutscene() {
        let mut world = ScriptWorld(paragon_script::World::default());
        world.0.tick(10.0);
        let until = creature_clock(&world) + 2.0;
        world.0.tick(11.0);
        world.0.set_game_mode(paragon_script::GM_CUTSCENE, true);
        world.0.tick(13.0);
        world.0.tick(16.0);
        assert_eq!(creature_clock(&world), 11.0, "the clock stands in the cut");
        world.0.set_game_mode(0, true);
        world.0.tick(16.5);
        assert!(
            creature_clock(&world) < until,
            "half a second after the cut, the wait goes on"
        );
        world.0.tick(17.0);
        assert!(creature_clock(&world) >= until, "and ends 1 s after it");
    }
}

#[cfg(test)]
mod acting_places {
    use super::*;
    use paragon_script::ObjectType;

    /// A creature a cut plays keeps its own place in the script world while its drawing moves (0x007CF450: the
    /// cut sets the model's place, not the object's +0x120); one a script places is moved there all the same, and
    /// one no cut plays follows its drawing (#218).
    #[test]
    fn an_acting_creature_keeps_its_own_place() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, places_to_world);
        let (acting, walking) = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(ObjectType::Area, "area", "area", w.module(), [0.0; 3]);
            let a = w.add(ObjectType::Creature, "teagan", "teagan", area, [1.0, 2.0, 3.0]);
            let b = w.add(ObjectType::Creature, "perth", "perth", area, [1.0, 2.0, 3.0]);
            (a, b)
        };
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = app
            .world_mut()
            .spawn((ScriptObject(acting), moved, crate::conversation::cutscene::Acting))
            .id();
        app.world_mut().spawn((ScriptObject(walking), moved));
        app.update();
        let place = |app: &App, o: u32| app.world().resource::<ScriptWorld>().0.get(o).unwrap().position;
        assert_eq!(place(&app, acting), [1.0, 2.0, 3.0]);
        assert_eq!(place(&app, walking), [9.0, 9.0, 0.0]);
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            w.get_mut(acting).unwrap().position = [5.0, 6.0, 7.0];
            w.placed.push(acting);
        }
        app.update();
        assert_eq!(place(&app, acting), [5.0, 6.0, 7.0]);
        assert_eq!(
            app.world().get::<Transform>(drawn).unwrap().translation,
            Vec3::new(5.0, 6.0, 7.0)
        );
    }
}

#[cfg(test)]
mod execute_effect_tests {
    use super::*;
    use paragon_script::{CommandData, EXECUTE_EFFECT, EffectData, ObjectType};

    /// effects.gda's stun (1027: Priority 1, its loop 271) and feign death (1041: Priority 997).
    struct Rows;

    impl paragon_script::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1027) => Some(1),
                (136, "Priority", 1041) => Some(997),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    fn effect(id: i32, kind: i32, animation: i32) -> EffectData {
        EffectData {
            id,
            kind,
            animation,
            duration_type: paragon_script::DURATION_TEMPORARY,
            ..EffectData::default()
        }
    }

    /// #240: a 32 is begun once. The update queues it for a standing effect (0x006BE6FF) and it is begun; while it is under
    /// way (`executing_effect`, on which `carry_out` now passes the creature by) nothing begins it again, frame after
    /// frame, for a feign death (whose pose `die` draws) as for any effect. A dead creature keeps its death's 32 current
    /// too (DAOLib dev/COMBAT.md, "The death command": sub-action 51 never finishes for a death).
    #[test]
    fn a_32_under_way_is_begun_once() {
        let mut world = paragon_script::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        world.get_mut(c).unwrap().effects.push(effect(1, 1041, 250));
        assert!(start_execute_effect(&mut world, c, &Rows));
        for _ in 0..5 {
            assert!(executing_effect(&world, c));
            assert!(!start_execute_effect(&mut world, c, &Rows));
        }
        assert_eq!(world.get(c).unwrap().commands.len(), 0);
    }

    /// Sub-action 51 (0x007AAC10) holds its 32 while the creature has an effect to show, and answers 1 once none is left:
    /// the 32 then ends in success (StepCommands 0x0073D320), its COMMAND_COMPLETE (int 0 32, int 1 1) queued and the cast
    /// record reset (Commands::EndShared 0x00746900). A feign death holds it too, though `die` draws it.
    #[test]
    fn execute_effect_ends_when_no_effect_is_left_to_show() {
        let mut world = paragon_script::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        world.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                is_static: true,
                ..CommandData::default()
            },
        );
        world.get_mut(c).unwrap().effects.push(effect(1, 1027, 271));
        start_execute_effect(&mut world, c, &Rows);
        assert!(executing_effect(&world, c));
        assert!(shows_an_effect(&world, c, &Rows));
        let mut trace = ScriptTrace::default();
        // Ended under its standing effect, the 32 comes back on the next update (CCCreature::Update 0x006BE6FF).
        world.complete(c, paragon_script::CLEARED);
        start_execute_effect(&mut world, c, &Rows);
        assert!(executing_effect(&world, c));
        while world.next_due_to().is_some() {}
        world.get_mut(c).unwrap().effects.clear();
        world.get_mut(c).unwrap().effects.push(effect(2, 1041, 250));
        assert!(shows_an_effect(&world, c, &Rows), "a feign death holds the 32");
        world.get_mut(c).unwrap().effects.clear();
        assert!(!shows_an_effect(&world, c, &Rows));
        end_execute_effect(&mut world, c, 1.0, &mut trace);
        // Sub-action 51 done: the 32 is current, finished, until the next step's head ends it.
        assert!(world.finished(c) && !executing_effect(&world, c));
        assert!(world.next_due_to().is_none());
        world.advance_step();
        let o = world.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(EXECUTE_EFFECT));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.kind, paragon_script::COMMAND_COMPLETE);
        assert_eq!(q.event.ints[..2], [EXECUTE_EFFECT, SUCCESSFUL]);
        // Only a 32 under way is ended.
        world.add_command(
            c,
            CommandData {
                kind: paragon_script::WAIT,
                ..CommandData::default()
            },
        );
        start_execute_effect(&mut world, c, &Rows);
        assert!(
            world.get(c).unwrap().current.is_none(),
            "a Wait first is not the 32's to begin"
        );
        world.start_next(c);
        end_execute_effect(&mut world, c, 2.0, &mut trace);
        assert_eq!(
            world.get(c).unwrap().current.as_ref().map(|p| p.kind),
            Some(paragon_script::WAIT)
        );
    }
}

#[cfg(test)]
mod search_tests {
    use super::PathAnswer;
    use crate::movement::walkgrid::Mover;
    use crate::movement::walkgrid::tests::row_of_blocks;

    /// The answers a walk's search gives update by update (one RequestPath call each, the move update 0x007A9130), over
    /// the grid as it is at each call; the call they come on and what they are.
    fn calls(
        grid: impl Fn(usize) -> crate::movement::walkgrid::WalkGrid,
        from: (i32, i32),
        to: (i32, i32),
    ) -> (usize, PathAnswer) {
        for call in 1..20 {
            let g = grid(call);
            let (a, b) = (g.centre(from.0, from.1).truncate(), g.centre(to.0, to.1).truncate());
            let answer = PathAnswer::of(g.find_route(a, b, Mover::default()));
            if answer.due(call) {
                return (call, answer);
            }
        }
        panic!("no answer in 20 calls");
    }

    fn walled(door: Option<(i32, i32)>) -> crate::movement::walkgrid::WalkGrid {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, 8);
        }
        if let Some((open, gap)) = door {
            g.set_kind(2, 8, open as u8);
            g.set_kind(3, 8, open as u8);
            if gap > 0 {
                g.set_kind(gap, 8, 1);
            }
        }
        g
    }

    /// A shut door on the way: the search answers 4 until the leg that ends on it (0x00A4D1F0, call 3 or later on a
    /// one-level grid), then 6, no path (#263).
    #[test]
    fn a_shut_door_bars_the_walk_only_on_its_legs_call() {
        let (call, answer) = calls(|_| walled(Some((7, 0))), (2, 1), (2, 23));
        assert!(matches!(answer, PathAnswer::Barred { .. }));
        assert!(call >= 3, "{call}");
    }

    /// The door opened by its USE in the event pass of the update after the search's first call (DAOLib
    /// dev/PLACEABLES.md (b), frame N+1's drain before the objects' updates): the search's second call reads the open
    /// grid and walks, no 6 and no second order.
    #[test]
    fn a_door_opened_after_the_first_call_is_walked_through() {
        let (call, answer) = calls(|c| walled(Some((if c >= 2 { 1 } else { 7 }, 0))), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() >= 2));
        assert_eq!(call, 2);
    }

    /// No door: a detour's path is walked on its first leg's call, the setup's call before it answering 4 (0x00A4D8E0,
    /// then the leg's 3, 0x007A935F walks it); a straight walk on the first call (0x00A4BB80's 1).
    #[test]
    fn a_detour_waits_out_the_setup_and_a_straight_walk_does_not() {
        let (call, answer) = calls(|_| walled(Some((8, 20))), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() > 2));
        assert_eq!(call, 2);
        let (call, answer) = calls(|_| row_of_blocks(), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() == 2));
        assert_eq!(call, 1);
    }
}

/// A use whose sub-actions are done ends at the creature's next step, after the events queued meanwhile have run
/// (`CastPhase::Done`: RunCurrentCommand 0x0073CB60, StepCommands 0x0073D320, the world pass running AIMaster::Update
/// 0x0064AF00 before the objects). Skipped where there is no install (the frame's `Abilities` borrows an index).
#[cfg(test)]
mod cast_end_tests {
    use super::*;
    use paragon_script::{CLEARED, COMMAND_COMPLETE, EXECUTE_EFFECT, ObjectType};

    fn install() -> Option<daolib_sys::Index> {
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        game.join("bin_ship").exists().then(|| {
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index")
        })
    }

    /// A caster with Overwhelm (90129, CastAnim 0) under way at a target, its use at the cast.
    fn casting(world: &mut World) -> (u32, u32, Casting) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let caster = world.add(ObjectType::Creature, "caster", "", area, [0.0; 3]);
        let target = world.add(ObjectType::Creature, "target", "", area, [1.0, 0.0, 0.0]);
        world.add_command(
            caster,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![90129],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster);
        let command = world.get(caster).unwrap().current.as_ref().unwrap().id;
        let state = Casting {
            command,
            ability: 90129,
            target,
            point: Vec3::ZERO,
            item: paragon_script::OBJECT_INVALID,
            row: paragon_script::AbilityRow::default(),
            reach: Some(1.0),
            melee: true,
            loops: 0,
            loop_anim: None,
            flight: None,
            started: 0.0,
            timeout: None,
            goal: None,
            band: None,
            search: None,
            stall: Default::default(),
            // CastAnim 0: no clip, so the impact and the end of the sub-actions come at once (0x007A7440).
            phase: CastPhase::Cast {
                impacts: Impacts::at([0.0]),
                until: 0.0,
                then: None,
            },
        };
        (caster, target, state)
    }

    /// One frame of the use, as `use_abilities` runs it.
    fn frame(world: &mut ScriptWorld, install: &daolib_sys::Index, object: u32, state: Casting) -> Option<Casting> {
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: world.0.now as f32,
            ms: 16.0,
            grid: None,
            world,
            install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        abilities.carry_out(object, state, &mut body).0
    }

    /// The events due now, as the next frame's dispatcher takes them: (kind, ints).
    fn due(world: &mut World) -> Vec<(i32, Vec<i32>)> {
        std::iter::from_fn(|| world.next_due_to())
            .map(|(_, q)| (q.event.kind, q.event.ints))
            .collect()
    }

    #[test]
    fn a_use_with_no_cast_anim_is_current_when_its_impact_runs() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        // The frame of the cast: the impact queued, the use still current, no COMMAND_COMPLETE yet.
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(matches!(state.phase, CastPhase::Done { keep: None }));
        assert_eq!(
            world.0.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(USE_ABILITY)
        );
        let events = due(&mut world.0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, paragon_script::ABILITY_CAST_IMPACT);
        // The impact's script queues ExecuteEffect in front (slot 0x1C, add behaviour 2): the use is cleared under it.
        let execute = CommandData {
            kind: EXECUTE_EFFECT,
            is_static: true,
            ..CommandData::default()
        };
        paragon_script::queue_command_front(&mut world.0, caster, execute, 2);
        // The next step's head finds it cleared: nothing to end.
        world.0.advance_step();
        assert!(frame(&mut world, &install, caster, state).is_none());
        let completes: Vec<_> = due(&mut world.0)
            .into_iter()
            .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
            .collect();
        assert_eq!(completes.len(), 1);
        assert_eq!(completes[0].1[..2], [USE_ABILITY, CLEARED]);
    }

    /// Sub-action 8 fails a `Range` 0 use with -1, before CAST_START, where its creature target is out of striking reach
    /// (0x007A74FE-0x007A7553, `InStrikingReach` 0x006A3DC0).
    #[test]
    fn a_melee_use_out_of_striking_reach_fails_before_its_cast_start() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, target, state) = casting(&mut world.0);
        world.0.get_mut(target).unwrap().position = [10.0, 0.0, 0.0];
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        assert!(abilities.cast(caster, state, &mut body).0.is_none());
        let events = due(&mut world.0);
        assert!(
            events
                .iter()
                .all(|(kind, _)| *kind != paragon_script::ABILITY_CAST_START)
        );
        let complete = events
            .iter()
            .find(|(kind, _)| *kind == COMMAND_COMPLETE)
            .expect("the use completed");
        assert_eq!(complete.1[..2], [USE_ABILITY, -1]);
    }

    /// #304: a hurlock with mace and shield (apr_base 16, WS.anb) has its talents' cast rows in its weapon set's tree, as
    /// vanilla's casts show (Eluvian, Arl Eamon's estate): Shield Bash (CastAnim 147, `sw_tal_sbash` 1.567 s) began at
    /// 4.17 s, struck at 5.15 s and ended at 5.44 s; Assault (2001, `sw_tal_aslt` 3.433 s) began at 4.14 s, struck at 4.74,
    /// 5.37, 5.96 and 6.57 s and ended at 6.91 s. Both commands last four fifths of the clip (sub-action 37, 0x007A44AE),
    /// the impacts at the clip's events 7. Without the weapon set's tree both lasted -0.8 s and struck once at once.
    #[test]
    fn a_hurlocks_talents_are_timed_by_its_weapon_sets_clips() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let hurlock = crate::world::level::ClipTree {
            appearance: 16,
            gender: 1,
            style: Some("ws.anb"),
        };
        let bash = abilities
            .own_cast_timing(1, 147, Some(hurlock))
            .expect("WS.anb's talent_charge");
        assert!((bash.command - 1.253).abs() < 0.01, "{}", bash.command);
        assert_eq!(bash.impacts.len(), 1);
        assert!((bash.impacts[0] - 0.967).abs() < 0.01, "{:?}", bash.impacts);
        let assault = abilities
            .own_cast_timing(1, 2001, Some(hurlock))
            .expect("WS.anb's talent_flurry");
        assert!((assault.command - 2.746).abs() < 0.01, "{}", assault.command);
        let expected = [0.60, 1.23, 1.80, 2.43];
        assert_eq!(assault.impacts.len(), expected.len(), "{:?}", assault.impacts);
        for (got, want) in assault.impacts.iter().zip(expected) {
            assert!((got - want).abs() < 0.02, "{:?}", assault.impacts);
        }
        // Without its weapon set (the trees apr_base gives alone) the row is missing: the -1 s node, no clip.
        let bare = crate::world::level::ClipTree { style: None, ..hurlock };
        assert!(
            abilities
                .own_cast_timing(1, 147, Some(bare))
                .is_none_or(|own| own.command < 0.0)
        );
    }

    /// The impacts fall due in their order, each once, however many frames pass between.
    #[test]
    fn a_casts_impacts_fall_due_once_each() {
        let mut impacts = Impacts::at([0.6, 1.23, 1.8, 2.43]);
        assert_eq!(impacts.due(0.5), 0);
        assert_eq!(impacts.due(0.6), 1);
        assert_eq!(impacts.due(0.7), 0);
        assert_eq!(impacts.due(2.0), 2);
        assert_eq!(impacts.due(9.0), 1);
        assert_eq!(impacts.due(10.0), 0);
    }

    #[test]
    fn a_use_nothing_clears_ends_in_success_at_its_next_step() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // Its runner again in the same step (no head between): it still waits, ended by nothing.
        let state = frame(&mut world, &install, caster, state).expect("still waiting");
        assert!(world.0.finished(caster));
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // The next step's head ends it (`end_finished_commands`, from `run_scripts`), then the runner lets it go.
        world.0.advance_step();
        assert!(world.0.get(caster).unwrap().current.is_none());
        assert!(frame(&mut world, &install, caster, state).is_none());
        let completes: Vec<_> = due(&mut world.0)
            .into_iter()
            .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
            .collect();
        assert_eq!(completes.len(), 1);
        assert_eq!(completes[0].1[..2], [USE_ABILITY, SUCCESSFUL]);
    }
}

/// #277: which walks run (`run_flag`, `runs`, `long_way`: the move update 0x007A9130 and 0x00A62E00).
#[cfg(test)]
mod run_tests {
    use super::*;

    fn command(kind: i32, run: bool) -> CommandData {
        let mut c = CommandData {
            kind,
            ..CommandData::default()
        };
        c.set_flag(paragon_script::FLAG_RUN, run);
        c
    }

    fn line(points: &[(f32, f32)]) -> Vec<Vec3> {
        points.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
    }

    #[test]
    fn each_command_carries_its_flag() {
        // The approaches each start sets flag 1 on: the melee attack, the abilities, the use, the conversation.
        for kind in [ATTACK, USE_ABILITY, USE_OBJECT, START_CONVERSATION] {
            assert!(run_flag(&command(kind, false)), "{kind}");
        }
        // The moves carry the script's bRun.
        for kind in [MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS] {
            assert!(run_flag(&command(kind, true)), "{kind}");
            assert!(!run_flag(&command(kind, false)), "{kind}");
        }
        // The interaction's reposition sets none.
        assert!(!run_flag(&command(paragon_script::INTERACT, false)));
    }

    #[test]
    fn a_long_way_is_five_points_or_more_than_two_metres() {
        assert!(!long_way(&line(&[(0.0, 0.0)]), 2.0));
        // Two points: the start more than 2 m from the goal.
        assert!(long_way(&line(&[(0.0, 0.0), (2.1, 0.0)]), 2.0));
        assert!(!long_way(&line(&[(0.0, 0.0), (1.9, 0.0)]), 2.0));
        // Height does not count.
        assert!(!long_way(&[Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0)], 2.0));
        // Five points, however short.
        assert!(long_way(
            &line(&[(0.0, 0.0), (0.1, 0.0), (0.2, 0.0), (0.3, 0.0), (0.4, 0.0)]),
            2.0
        ));
        // The goal near the start, the legs' squares summed past 4: 1.5^2 * 2 = 4.5.
        assert!(long_way(&line(&[(0.0, 0.0), (1.5, 0.0), (0.0, 0.1)]), 2.0));
        // Their lengths summed are 2.4 m, past 2, but their squares 1.44 + 1.44 = 2.88, under 4: not long (sic).
        assert!(!long_way(&line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0)]), 2.0));
    }

    #[test]
    fn a_walk_runs_on_its_flag_or_in_combat_when_long() {
        let far = line(&[(0.0, 0.0), (10.0, 0.0)]);
        let near = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(runs(true, false, &far));
        assert!(runs(false, true, &far));
        assert!(!runs(false, false, &far));
        assert!(!runs(true, true, &near));
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{Drawn, change_shape, dangling, draw};
    use crate::world::level::Weapons;
    use paragon_script::ObjectType;

    /// A creature in the script world and drawn, with what its commands keep on its entity.
    fn creature(app: &mut App) -> (Entity, u32) {
        let id = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
            w.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
        };
        let node = AnimationNodeIndex::new(1);
        let entity = app
            .world_mut()
            .spawn((
                ScriptObject(id),
                Performer::new(node, HashMap::default()),
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                AnimationTransitions::new(),
                Transform::IDENTITY,
            ))
            .id();
        (entity, id)
    }

    fn set(app: &mut App, id: u32, key: &'static str, value: i32) {
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .get_mut(id)
            .unwrap()
            .state
            .insert(key, value);
    }

    fn holder_parent(app: &App, drawn: &Drawn) -> Entity {
        app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent()
    }

    /// Combat with weapons drawn, and the creature changes shape in it and back (the Fade's mouse wields nothing, 6855be8):
    /// its stance moves the holders of the figure it has, and none of an old one.
    #[test]
    fn a_stance_runs_through_shape_changes_in_combat() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, stance);
        let (entity, id) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 1);
        set(&mut app, id, "combat_state", 1);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        // The mouse: nothing wielded; the fight goes on and ends.
        change_shape(app.world_mut(), entity, false);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 0);
        set(&mut app, id, "combat_state", 0);
        app.update();
        // And a man again: sheathed, then drawn once more in a fight.
        let drawn = change_shape(app.world_mut(), entity, true);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 1);
        app.update();
        assert!(
            drawn.bones.contains(&holder_parent(&app, &drawn)),
            "the new figure's holder hangs on a node of its own figure"
        );
        assert!(app.world().get::<Weapons>(drawn.figure).is_some());
        assert!(dangling(app.world_mut()).is_empty());
    }

    /// A weapon's draw clip under way (its events at 0 and 0.5 s of a 1 s clip) when the shape changes: the events that come
    /// after find the new figure's list, or none.
    #[test]
    fn a_draw_under_way_goes_on_through_a_shape_change() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, move_weapons);
        let (entity, _) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(101, (AnimationNodeIndex::new(2), 1.0));
            performer.events.insert(101, vec![(0.0, 3), (0.5, 5)]);
            performer.drawing = Some((0.0, 101, 0));
        }
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        let drawn = change_shape(app.world_mut(), entity, true);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(1.0);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "the second event sheathes the new figure's"
        );
        let drawn = change_shape(app.world_mut(), entity, false);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(2.0);
        app.update();
        assert!(dangling(app.world_mut()).is_empty());
        assert!(app.world().get::<Weapons>(drawn.figure).is_none());
    }
}
