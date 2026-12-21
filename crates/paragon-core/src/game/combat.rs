//! Script functions of a creature in a fight (dev/plan.md, workstream 3): its health, mana and stamina and its other
//! properties, its threat table, what it perceives, its tactics, its weapons and its body. The fight itself is played
//! by the host (attack.rs, ability.rs, melee_ring.rs, aoe.rs, decay.rs and body_bag.rs are its rules); the functions
//! here answer from that state.

use crate::math::Vec3;
use crate::tables::{abi_base, guitypes};
use crate::world::game::Data;
use bevy_ecs::reflect::ReflectComponent;
pub mod ability;
pub mod aoe;
pub mod attack;
pub(crate) mod body_bag;
pub use body_bag::has_loot;
pub mod combat_data;
pub mod combat_state;
#[cfg(test)]
pub(crate) mod contract_support;
#[cfg(test)]
mod contract_tests;
pub mod deathblow;
pub mod decay;
#[cfg(test)]
mod ground_contract_tests;
pub mod melee_ring;
pub mod modal;
pub mod perception;
pub mod projectile_manager;
pub(crate) mod script_commands;
pub mod threat;

pub mod projectile;
#[cfg(test)]
pub(crate) mod tests;

use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::creature::group_hostility::GroupHostility;
use crate::world::creature::life;
use crate::world::properties;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::standing::Standing;

use crate::game::abilities::gate;
use crate::gui::chains;
use crate::world::properties::{BASE, TOTAL};

/// `PROPERTY_ATTRIBUTE_LEVEL`, the creature level property read for ability prerequisites and Survival tracking.
pub(crate) const LEVEL_PROPERTY: i32 = 15;

/// A creature's movement controller state (+0xB20, `MovementController::sound_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MovementState {
    Standing,
    Walking,
    Running,
    Stopping,
    StandingTurn,
    Other(u8),
}

impl MovementState {
    pub(crate) fn from_raw(state: u8) -> Self {
        match state {
            0 => Self::Standing,
            1 => Self::Walking,
            2 => Self::Running,
            3 => Self::Stopping,
            4 => Self::StandingTurn,
            other => Self::Other(other),
        }
    }

    pub(crate) fn is_moving(self) -> bool {
        self != Self::Standing
    }
}

/// script.ldf's `PROPERTY_DEPLETABLE_HEALTH` and `PROPERTY_DEPLETABLE_MANA_STAMINA` (a creature
/// has mana or stamina by its class, one property for both).
pub const HEALTH: i32 = 7;
pub const MANA_STAMINA: i32 = 8;

/// A creature's cast record as `SetAbilityResult` fills it (the exe's 0x50-byte record behind
/// creature+0xB54: DAOLib dev/script_commands/spells_combat.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastRecord {
    /// Its current command's int 0, the ability (+0).
    pub ability: i32,
    /// The target (+4): the current command's object 0 by `SetAbilityResult`, the effect's object 1 by an effect shown
    /// (`0x006A3B90`); ABILITY_CAST_IMPACT's object 2 and target field.
    pub target: u32,
    /// nResistanceCheckResult (+8), ABILITY_CAST_IMPACT's int 1.
    pub resistance: i32,
    /// The impacts' counter (+0xC): an animation's impact (`0x006AF430`) gives it as int 2 and then adds 1.
    pub hits: i32,
    /// The current command's vector 0 (+0x10), by `SetAbilityResult`: an animation's impact's location 0.
    pub point: Vec3,
    /// The current command's object 1, the item (+0x3C), by `SetAbilityResult`: an animation's impact's object 1 for an
    /// item ability.
    pub item: u32,
    /// nProjectileTarget (+0x40); what reads it is not read.
    pub projectile_target: i32,
}

impl CastRecord {
    /// The record as its constructor 0x00696690 and its reset 0x00695420 leave it: +0 0, +4 -1, +8 0x80000000, +0xC 1,
    /// +0x40 0 (the vector 0, the event string empty, the item +0x3C -1; spells_combat.md, "The record's defaults").
    pub const RESET: Self = Self {
        ability: 0,
        target: OBJECT_INVALID,
        resistance: i32::MIN,
        hits: 1,
        point: Vec3::ZERO,
        item: OBJECT_INVALID,
        projectile_target: 0,
    };
}

impl Default for CastRecord {
    fn default() -> Self {
        Self::RESET
    }
}

/// What a creature keeps of a fight and of its party life besides its properties.
#[derive(Clone, Debug, Default, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
#[require(crate::game::cast::SubActionProgress, crate::world::creature::minimap::MapIcon)]
pub struct CreatureData {
    /// Its combat record (`CCCombatData`, +0xC60): its combat state, attack target, drawn weapons, threat table, weapon
    /// set, the scripts' swing times and the kept impact effects (combat_data.rs).
    pub combat: crate::game::combat::combat_data::CombatData,
    /// Its root motion (`RootMotion`, by value at `AnimBase+0x80`): one record from the creature's making, written by
    /// every play, by a swing's lunge (`StartRootMotionLunge` 0x006A3C50) and by the controller turned off
    /// (`DisableControllerCollision` 0x006A0DF0), its flags cleared by every command's end (`EndShared`) and a clip's
    /// Done; the host steps it each frame and moves the creature by its answer (creature/root_motion.rs).
    #[reflect(ignore)]
    pub root_motion: crate::ai::movement::root_motion::Record,
    /// Its animation is paused (`AnimBase::SetAnimationPaused` 0x00A5D820: the time scale +0xEC 0, written to the
    /// model's clock and to the root motion's second rate, +0x6C of the record at +0x80): its clips and their root
    /// motion stand still together. Written by [`crate::world::creature::setters::set_animation_paused`].
    pub animation_paused: bool,
    /// What it perceives and what its perception keeps between updates (perception.rs).
    #[reflect(ignore)]
    pub perception: crate::game::combat::perception::Perception,
    /// Its level as the interface last showed it (`Attributes[15]`'s Total, creature +0x528:
    /// `RefreshCreatureAttributes` 0x0071E300 copies property 15's total there at each `AIUpdate` of a combatant, and
    /// `InitMembers` 0x006B4070 makes it 0), which the party's tracking reads
    /// ([`crate::game::creature_update::client_update`]).
    pub shown_level: f32,
    /// Its melee rings (`CCCreature+0xB44`): the places round it its melee attackers stand on, made at its model's
    /// build ([`crate::game::combat::melee_ring`]).
    #[reflect(ignore)]
    pub melee_rings: crate::game::combat::melee_ring::MeleeRings,
    /// Its movement controller's state (+0xB20) as the host last stepped it: 0 standing, 1 walking, 2 running, 3
    /// stopping, 4 a standing turn (`MovementController::sound_state`). The enter and the leave of combat read whether
    /// it is 0 ([`crate::game::combat::combat_state`]).
    pub movement_state: u8,
    /// Where it roams about (+0xCD0, SetRoamLocation's; only the position is read back): none as made, the creature's
    /// memory zeroed (`CheckRoamDistance` 0x006A2D30 reads it).
    #[reflect(ignore)]
    pub roam: Option<crate::game::commands::Location>,
    /// How far it roams (+0xCE0, SetRoamRadius's): 0 as made.
    pub roam_radius: f32,
    /// The number its clips' AnimationSignal marks last left on it (`animationSignal`, +0xCF4): 0 as made, written by
    /// event 8 of `CCCreature::OnAnimationEvent` (0x006C0BF0, the case at 0x006C0C6B;
    /// [`crate::animation::clip_events`]). The exe's one reader is the party picker's stage, which tests and clears it
    /// on each of its clones (`GameModePartyPicker::StageEntry::Update` 0x00765880) to end the clone's effect; the
    /// picker's clones here are poses of the stage's own, which keep that flag themselves
    /// ([`crate::game::party::picker_stage::crust_step`]).
    pub animation_signal: i32,
    /// A facing a script asked of its movement controller and the host's walker has yet to hand it
    /// (`MovementController::SetDesiredFacing` 0x00A638B0, called by the facing apply 0x00655170 for an active
    /// creature): the direction as the script gave it. Paragon's own: the exe's controller is the creature's member
    /// (+0xA30) and is asked inside the script's call; core's is the walker's, which takes this at its next update,
    /// before its step (`MovementController::facing_asked`, crate::ai::movement). A later ask replaces an earlier one
    /// not yet taken, as a second call would overwrite the desired facing (+0x90). Not saved: neither is the
    /// controller's.
    pub facing_asked: Option<Vec3>,
    /// The byte at creature +0xB80: seen by the party. Set when an active party member's `AddPerceived` (0x006B3240,
    /// the APPEAR path, 0x006B3291) takes this creature into its list; cleared when the controlled creature's update
    /// loses it (`UpdatePerception` 0x006B89B0, 0x006B8C2F), and at the creature's making (`InitMembers` 0x006B4070,
    /// 0x006B4163). The selection ring of a creature not in the party waits for it (`UpdateSelectionRing` 0x006AAC50).
    pub seen_by_party: bool,
    /// The byte at creature +0xA10, the cursor-targeted flag (`CCCreature::SetCursorTargeted` 0x006AAE00): set on the
    /// party's common attack target and cleared on the one before by `UpdateSelectedTargetMarker` (0x00712700,
    /// [`crate::gui::explore_target_marker::update_selected_target_marker`]); it holds between the explore updates. Its
    /// stats floaty (0x006A52CA) and its selection ring (0x006AAD8A) read it.
    pub cursor_targeted: bool,
    /// Its tactics (`CCCreature` +0xC00): present exactly while it is in the party's pool, or loaded from a save that
    /// had them (crate::ai::tactics).
    #[reflect(ignore)]
    pub tactics: Option<crate::ai::tactics::party_tactics::PartyTactics>,
    /// The heraldry and material its appearance's slots hold, as its items wrote them (equip, unequip,
    /// `SetItemHeraldry`, `SetItemMaterialType`): [`SlotLooks`](crate::animation::character::SlotLooks). The model is
    /// drawn from them again when they change (`SetAppearance` 0x006C1400); a save keeps the heraldry list (GFF4
    /// 0x3FC6).
    #[reflect(ignore)]
    pub slot_looks: crate::animation::character::SlotLooks,
    /// The inventory byte of the cut's actor it is bound as (`EC::Cutscene::Actor`'s mask, which `Actor::Bind`
    /// 0x007E36B0 hands to `ClearUnmaskedSlots` 0x007CD1C0 on its appearance, 0x007E3BD4..0x007E3BF8): the slots its
    /// appearance keeps on while the cut holds it ([`cut_keeps`](crate::animation::character::cut_keeps)). None while
    /// no cut holds it: each bind of it as a mapped actor sets it, and its release
    /// ([`crate::conversation::participants::let_go`]) clears it, as the release's `RebuildAppearanceFromEquipment`
    /// (0x006C1BF0) gives the appearance its items back.
    pub cut_worn: Option<i32>,
    /// The appearance's decapitated byte (+0x5D): set by the animation event 0x1C (`CCCreature::OnDecapitateEvent`
    /// 0x006AAC20), kept by a save (0x3FC5: `SaveToStruct` 0x00748E90, `LoadFromStruct` 0x0074A890).
    pub decapitated: bool,
    /// The appearance's head-morph name (+0x1C8), as [`set_morph_name`](crate::animation::character::set_morph_name)
    /// cuts it: its template's HeadMorph (`CAppearance::ReadFromGff3` 0x00748AE0), a save's where that has one
    /// (`LoadFromStruct` 0x0074A890, 0x3FC8), "" once character creation resets the head (`ResetHead` 0x0074BA60). A
    /// save keeps it (`SaveToStruct` 0x00748E90).
    pub morph_name: String,
    /// Its portrait record's backdrop (`PortraitProperties` +0x6C, the float attribute `PortraitTint` of the record
    /// `CCCreature::InitMembers` 0x006B4070 makes for every creature) where `GUIPaperdoll::SetPortraitBackground`
    /// (0x007FF450, [`crate::game_modes::chargen::gui_paperdoll::set_portrait_background`]) has written it; none: as
    /// its portrait renderer's making left it (`PortraitRenderer::ReadPortraitRow` 0x007F3740: its portraits row's, 1
    /// for the hero).
    pub portrait_background: Option<f32>,
    /// Its appearance before `SetAppearanceType` changed it.
    pub original_appearance: Option<i32>,
    /// The appearance's height (+0x64) as `CAppearance::SizeFromAprBase` (0x00748A40) last stored it
    /// ([`crate::world::creature::appearance::size_from_apr_base`]): its row's `Height`, `Height_F` where the
    /// appearance's gender was 2 at that call. A copy of the appearance keeps it (`CopyFrom` 0x0074A610 ends with
    /// `SetHeight` of the source's), so a later change of gender alone leaves it. None for a creature no sizing has
    /// reached (one made outside a template's or a save's load: the host's stand-ins and the tests'), whose height is
    /// its row's at its gender now.
    pub appearance_height: Option<f32>,
    /// The appearance row its animation base was built for: its template's row where a load made the base from it
    /// ([`crate::world::creature::appearance::create_anim_base`]), else the row it had when `SetAppearanceType` first met
    /// it, kept through every later change (the base is made once, and its kind byte +0x10 only by the constructors, so a hero
    /// keeps the kinds of a humanoid after it becomes a bear; DAOLib dev/CHARACTERS.md "A creature's kind mask"). It is
    /// not `original_appearance`, which `bSetAsOriginal` moves.
    pub first_appearance: Option<i32>,
    /// Its heartbeat's interval in seconds, while it beats (`InitHeartbeat`, +0xC98); the update raises
    /// EVENT_TYPE_HEARTBEAT2 (`crate::game::creature_update::raise_update_events`).
    pub heartbeat: Option<f32>,
    /// The update's own timers: the heartbeat's and the roam check's.
    #[reflect(ignore)]
    pub timers: crate::game::creature_update::UpdateTimers,
    /// Its class list (+0x544, `ClassRank`s: the class at +0x58, the rank at +0x68), in its order: a save's
    /// (SavegameCreatureClassRankList) as loaded, then as `SetClassRank` changes it (creature.rs). The first entry of a
    /// class answers for it.
    pub class_ranks: Vec<(i32, i32)>,
    /// Its attack's record: the swing's results, times and damage effects (attack.rs).
    #[reflect(ignore)]
    pub attack: crate::game::combat::attack::attack_record::AttackRecord,
    /// Its weapons' trails as `EnableWeaponTrail` last set them (0x006A01B0 keeps the flag at +0xB6D and switches the
    /// trails of its main and off hand weapons, 0x00A676F0); the host draws them (trails.rs).
    pub weapon_trail: bool,
    /// The milliseconds counted toward its next regeneration step (properties.rs).
    pub regenerate_ms: f32,
    /// Its cast record, as `SetAbilityResult` last filled it: the record exists from the creature's construction
    /// (0x00696690), in its reset state until something fills it ([`CastRecord::RESET`]).
    #[reflect(ignore)]
    pub cast: CastRecord,
    /// Its modal (sustained) abilities switched on, as `Engine_SetModalAbilityGUI` set them
    /// (effect_upkeep_h's upkeep effect does on its apply and its removal); read by
    /// `IsModalAbilityActive`. In the order they were switched on, which the modal checks walk (0x0071DEE0).
    pub modal: Vec<i32>,
    /// What the interface is to be told of its modal abilities (`SetAbilityGuiAttribute` from 0x0071DA90): the last
    /// value per ability, kept as the instance's Status is (the HUD's quickbar reads it, `ability_status`):
    /// [`AbilityGuiAttribute`](crate::game::combat::modal::AbilityGuiAttribute).
    #[reflect(ignore)]
    pub ability_gui: Vec<crate::game::combat::modal::AbilityGuiAttribute>,
    /// `AbilityUpkeepCost` (creature+0x754, value +0x760): the sum of float 0 of the held upkeep effects (0x3F8), which
    /// the effects manager hands holder slot 0x80 (0x0069EB40) after an apply or removal of one (0x007A11BD,
    /// 0x007A0A57). The scripts pass each cost negative. Not saved; 0 after a load.
    pub ability_upkeep_cost: f32,
    /// Its movement controller's speed multiplier (`MovementController` +0xD4, creature +0xB04), the product of its
    /// movement rate effects: written through the effects holder's slot 0x58 (`CCCreature::SetMovementSpeedMultiplier`
    /// 0x006A3700: `FSTP [ECX + 0xA94]` with ECX the holder's base at creature +0x70) and multiplied into the speed the
    /// controller wants (`MovementController::GetSpeed` 0x00A63120, at 0x00A6319D; `crate::ai::movement::get_speed`).
    /// None until an effect writes it: the controller's own 1.0 ([`crate::ai::movement::SPEED_MULTIPLIER_INITIAL`]).
    pub speed_multiplier: Option<f32>,
    /// Extra m/s for a follower off screen. The movement controller starts at zero
    /// (+0xDC, 0x00A633C1) and PartyFollow writes it at creature +0xB0C (0x0076050A).
    pub catch_up: f32,
    /// The `ApplyAnimationTree` calls that asked for, in order, which the host has not played (`AddAbility` 0x0071EAC0
    /// kind 0, `RemoveAbility` 0x0071EF00 kind 2); the host drains it. Nothing in Paragon plays them yet.
    #[reflect(ignore)]
    pub tree_orders: Vec<crate::world::properties::TreeOrder>,
    /// The trees applied as temporary (the creature's list at +0xCA0, which `ApplyAnimationTree` 0x006B5B30 adds a name
    /// to where its flag is set, `FUN_0054b380` for kinds 0 and 1): what `RemoveTemporaryAnimationTrees` (0x006B5D00)
    /// takes off again
    /// ([`World::remove_temporary_animation_trees`](crate::world::World::remove_temporary_animation_trees)). A
    /// deathblow's lent tree is one.
    pub temporary_trees: Vec<String>,
    /// `ApplyWieldModelTrees` (0x006B78D0) asked the body overlay's slot 0 (`SetBodyOverlayWeightSlot0(0.05)`, for an
    /// item whose EquippableSlots has bit 0x10) and the host has not yet asked it; the host takes it.
    pub wield_overlay_ask: bool,
    /// Whether `ScaleEquippedItems` has scaled its items (the exe's ItemsScaled, +0xCC4, saved as
    /// SavegameCreatureItemsScaled): a later call with level 0 does nothing (items.rs).
    pub items_scaled: bool,
    /// A loaded stats record (16209) can outlive a change to the template's combatant type.
    /// Preserve its ability lists and quickbars even if it contains no modified properties.
    pub has_saved_stats: bool,
    /// The corpse decay's state (decay.rs): the milliseconds since death (+0xC88), whether a delay was
    /// set (+0xC8C), whether the decay step has run (+0x794), and the fade's alpha (+0x190) while it runs.
    #[reflect(ignore)]
    pub decay: crate::game::combat::decay::CorpseDecay,
    /// Its pool reference (`CCCreature` +0xB60, `CreaturePoolRef`): the area pool it belongs to and whether it may be
    /// taken (world/pool.rs).
    #[reflect(ignore)]
    pub pool: Option<crate::world::pool::PoolRef>,
    /// The areas of effect and triggers it stands in (+0xBA8, a `std::vector<unsigned int>`, one record for both): set
    /// by its own crossings (0x006AE100) and by an area of effect's scan (0x007E5950) (aoe.rs); what `IsInAOE`
    /// (0x006AE2B0) and `GetCreaturesInAOE` (0x007E5E60) read.
    pub regions: Vec<u32>,
    /// What its template made it: rank, loot, combatant type, packages, kind, importance.
    #[reflect(ignore)]
    pub profile: crate::world::creature::records::Profile,
    /// Its gender and race.
    #[reflect(ignore)]
    pub identity: crate::world::creature::records::Identity,
    /// How it hides.
    #[reflect(ignore)]
    pub concealment: crate::world::creature::records::Concealment,
    /// How its movement controller meets other bodies.
    #[reflect(ignore)]
    pub controller: crate::world::creature::records::Controller,
    /// Whether it stands as a statue.
    #[reflect(ignore)]
    pub statue: crate::world::creature::records::Statue,
    /// Whether the player can take control of it.
    #[reflect(ignore)]
    pub control: crate::world::creature::records::Control,
    /// Its link to what it summoned.
    #[reflect(ignore)]
    pub summon_link: crate::world::creature::records::SummonLink,
    /// Its portrait's paralysis and poison marks (the attributes `Paralyzed` and `Poisoned`, off as
    /// `CCCreature::CCCreature` 0x006B9ED0 makes them), as [`crate::game::creature_update::refresh_pool_member_state`] last set them.
    pub paralyzed: bool,
    pub poisoned: bool,
    /// Whether the area map shows it as an ally.
    #[reflect(ignore)]
    pub ally_marker: crate::world::creature::records::AllyMarker,
    /// Its weapon set out, whether its gear may change, and its item condition result.
    #[reflect(ignore)]
    pub gear: crate::world::creature::records::Gear,
    /// Its body bag.
    #[reflect(ignore)]
    pub corpse: crate::world::creature::records::Corpse,
    /// Its sound sets.
    #[reflect(ignore)]
    pub voice: crate::world::creature::records::Voice,
    /// Its cached hostility to the party.
    #[reflect(ignore)]
    pub hostility: crate::world::creature::records::Hostility,
    /// The level of detail its model draws.
    #[reflect(ignore)]
    pub model_levels: crate::world::creature::records::ModelLevels,
    /// Its first entry (`CCCreature` +0xC54): 0 as made (`CCCreature::InitMembers` 0x006B4070, at 0x006B4551).
    pub lifecycle: crate::world::state::object::Lifecycle,
}

impl CreatureData {
    /// Whether the creature's movement controller is outside the standing state (0).
    pub(crate) fn is_moving(&self) -> bool {
        MovementState::from_raw(self.movement_state).is_moving()
    }
}

/// Runs `event` immediately on `object`'s script, printing any delivery error with `label`.
pub(crate) fn run_object_event(
    game: &mut crate::game::Game<'_>,
    object: u32,
    event: crate::scripting::events::EventData,
    label: impl std::fmt::Display,
) {
    if let Err(error) = crate::scripting::delivery::run_on_object(game, object, event) {
        game.print(format!("{label}: {error}"));
    }
}

/// Whether `a` and `b` are hostile, as the exe's IsObjectHostile (0x0064B900, DAOLib dev/script_commands/reaction.md)
/// answers it: never unless both are creatures; of different groups, where either has a reaction override
/// (SetReactionOverride), hostile if either's is 1 exactly; else, and always within one group, their groups' hostility.
pub fn hostile_to(world: &World, a: u32, b: u32) -> bool {
    let (Some(a), Some(b)) = (world.get(a).zip(world.standing(a)), world.get(b).zip(world.standing(b))) else {
        return false;
    };
    hostile_to_components(world.group_hostility(), a, b)
}

/// `GroupHostility::IsCreatureHostile` (0x0064B900) for both [`hostile_to`] and direct ECS queries.
pub fn hostile_to_components(
    hostility: &GroupHostility,
    (x, sx): (&Object, &Standing),
    (y, sy): (&Object, &Standing),
) -> bool {
    if x.kind != ObjectType::Creature || y.kind != ObjectType::Creature {
        return false;
    }
    let (x, y) = (&sx.allegiance, &sy.allegiance);
    if x.group != y.group && (x.reaction_set == 1 || y.reaction_set == 1) {
        return x.reaction_value == 1 || y.reaction_value == 1;
    }
    hostility.hostile(x.group as u32, y.group as u32)
}

/// `GroupHostility::IsCreatureHostileToGroup` (0x0064B9E0). A creature is never hostile to
/// its own group; else the matrix, and then, where the creature has a reaction override (SetReactionOverride), its
/// value alone (hostile only for 1). Unlike [`hostile_to`], the override beats the matrix whichever the other side. Its
/// one caller, `CCCreature::QueuePerceivedOfGroup` (0x006B8470's tail), writes the creature's cached IsHostile with it.
pub fn hostile_to_group(world: &World, group: i32, creature: u32) -> bool {
    let Some(c) = world.standing(creature) else {
        return false;
    };
    let own = c.allegiance.group;
    if group == own {
        return false;
    }
    match c.allegiance.reaction_override() {
        Some(v) => v == 1,
        None => world.hostile(group, own),
    }
}

pub(crate) fn is_creature(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// `CCCreatureStats::CountAbilities` (0x0071A2F0): how many abilities a creature holds in the type vector
/// `GetAbilityVector` (0x007199D0) gives for `kind` (1 to 4 their own, any other the talents'), or in all four (+0x150
/// to +0x180, 0x0071A30B..0x0071A3A7) for a `kind` of 0. With a `gui` of 0 that is each vector's size; with another,
/// only the abilities `GuiAbilityRecords::Find` (0x0062C730) finds a record for ([`gui_ability_record_exists`]) whose
/// GUIType (the record's +0x1B8) is `gui` (0x0071A371..0x0071A38C). Anything not a creature holds none: 0.
///
/// Not ported: the read of the shared default element (`ECDynArray<unsigned_int>::s_default` 0x00C313C0, at 0x0071A369
/// and 0x0071A411) for an index outside the vector. The walk's bound is the vector's own size (0x0067D390, asked again
/// each turn), so the index is always inside it and the game never takes that branch.
pub(crate) fn count_abilities(world: &World, tables: &dyn Data, o: u32, kind: i32, gui: i32) -> i32 {
    use crate::game::abilities::held::AbilityType;
    if !is_creature(world, o) {
        return 0;
    }
    let Some(c) = world.abilities(o) else {
        return 0;
    };
    let counted =
        |&&a: &&i32| gui == 0 || (gui_ability_record_exists(tables, a) && abi_base::gui_type(tables, a) == Some(gui));
    let count = match AbilityType::of_number(kind) {
        None => c.iter().filter(counted).count(),
        Some(kind) => c.of_type(kind).iter().filter(counted).count(),
    };
    count as i32
}

/// Whether a creature could take an ability, as `CCCreatureStats` 0x0071BEF0 answers IsAbilityAvailable (DAOLib
/// dev/script_commands/stats.md, "What 0x0071BEF0 reads"). It reads the GUI ability record found by
/// `GuiAbilityRecords::Find` 0x0062C730 (null: FALSE), not an abi_base row: +0x168 PrereqAbility (non-zero: the
/// creature has it), +0x178 PrereqLevel (the level, property 15, at least), +0x188 PrereqAttribute (non-zero: its base,
/// 0x0071A230's +0x58 of the creature's mirror, at least +0x198 PrereqAttValue, so equipment and effects do not count;
/// the mirror's staleness is not modelled): 0x0062C730 reads the columns (hashes 0x04D6C80A, 0xE17EF364, 0xB15C2B51,
/// 0x7CFE85D1) into locals and stores them through each attribute's slot +0x54 at 0x0062CAFE-0x0062CB54, in that order.
/// And the combat-training test (0x0071BFA9-0x0071C057): when AbilityType (hash 0xE1A8F4EA) is 1 and the GUIType's
/// guitypes row (table 111) has CombatTraining, the record's +0x1F8 must be at most the rank (skill 100103 gives 4,
/// 100102 3, 100101 2, 100100 1, else 0). +0x1F8 is the PrereqAbility tree's depth \[C\] (DAOLib dev/CHARGEN.md "The
/// trees": 0x0062DB40 writes it at 0x0062DC4D..54; the depth adds 1 unless the row's GUIType (+0x1B8) is 12,
/// 0x0062DC64, recursing into the children at 0x0062DCAC; 0x0062E050 starts each AbilityType tree at depth 1, so a root
/// is 1 and the next 2). Whether it has the ability already is not asked. The exe's 0 for a creature with no
/// stats+0x1B4 (the creature's ability interface, made lazily by `CCCreatureStats::EnsureCreatureAbilities` 0x0071CCD0
/// and tested by the command's stats getter `CCCreature::GetStats` 0x0069FE20, not by 0x0071BEF0) is not kept: Paragon
/// makes no such record.
pub(crate) fn ability_available(world: &mut World, tables: &dyn Data, o: u32, ability: i32) -> bool {
    let level = life::property(world, tables, o, LEVEL_PROPERTY, TOTAL).unwrap_or(0.0);
    let attribute = abi_base::prereq_attribute(tables, ability);
    let prereq_base = (attribute != 0).then(|| {
        (
            attribute,
            life::property(world, tables, o, attribute, BASE).unwrap_or(0.0),
        )
    });
    let world = &*world;
    ability_open(
        tables,
        level,
        |id| world.abilities(o).is_some_and(|c| c.holds(id)),
        |p| prereq_base.filter(|&(attr, _)| attr == p).map_or(0.0, |(_, v)| v),
        ability,
    )
}

/// `GuiFSCommand::HasAbilityPreRequisites` 0x00715E10, the interface's "<creature> <ability>": whether the creature
/// could take the ability, the boolean the movie gets back (type 2, 0x00715F12..0x00715F1A). Both come in turn from one
/// wide stringstream's `operator>>` ([`read_unsigned`], 0x00715EBD and 0x00715ECF), which leaves a value as preset when
/// it finds no number: the creature then stays 0xFFFFFFFF (0x00715EB1..0x00715EB9), which is no object, and the ability
/// its 0 (0x00715ECB). The creature is any creature of the world, in the party or not (`CClientExoApp::GetCreatureById`
/// 0x005D58C0 at 0x00715EDF: the object of that id whose type is creature); none, no answer (0x00715EE6). Its stats
/// (+0x7C4) are asked `CCCreatureStats::IsAbilityAvailable` 0x0071BEF0 directly (0x00715F02,
/// [`ability_available`](crate::game::combat::ability_available)).
pub fn has_ability_pre_requisites(world: &mut World, tables: &dyn Data, args: &str) -> Option<bool> {
    let mut rest = args;
    let creature = read_unsigned(&mut rest)?;
    let ability = read_unsigned(&mut rest).unwrap_or(0);
    is_creature(world, creature).then(|| ability_available(world, tables, creature, ability as i32))
}

/// Whether a creature meets an ability's use conditions, as `ScriptBackend::ForScript_CanUseConditionedAbility`
/// 0x0071C310 tests them for CanUseConditionedAbility (DAOLib dev/script_commands/abilities.md):
/// [`use_conditions`](crate::game::abilities::gate::use_conditions) passed.
pub(crate) fn conditions_met(world: &mut World, tables: &dyn Data, o: u32, ability: i32, asked: i32) -> bool {
    properties::read_property_tables(world, tables);
    gate::use_conditions(world, tables, o, ability, asked).0
}

/// The next unsigned int a wide string stream reads, `basic_istream<wchar_t>::operator>>(unsigned int&)` 0x00454190 as
/// the fscommands' argument streams use it: blanks skipped, a sign and decimal digits up to the first other character
/// (a minus negating, as `_Stoulx` does), `rest` left after them. No digits or a number past an unsigned int fails, the
/// value left as it was; the caller's stream reads nothing more after a failure.
pub fn read_unsigned(rest: &mut &str) -> Option<u32> {
    let (negative, digits, after) = split_number(rest);
    let value: u32 = digits.parse().ok()?;
    *rest = after;
    Some(if negative { value.wrapping_neg() } else { value })
}

/// The next int a wide string stream reads, `basic_istream<wchar_t>::operator>>(int&)` 0x004110F0, as
/// [`read_unsigned`] reads but signed: a number past an int (`_Stolx`'s range) fails.
pub fn read_int(rest: &mut &str) -> Option<i32> {
    let (negative, digits, after) = split_number(rest);
    let magnitude: i64 = digits.parse().ok()?;
    let value = i32::try_from(if negative { -magnitude } else { magnitude }).ok()?;
    *rest = after;
    Some(value)
}

/// A number as the stream's `operator>>` splits it: blanks skipped, a sign, then the decimal digits up to the first
/// other character; whether the sign was a minus, the digits and what follows them.
fn split_number(rest: &str) -> (bool, &str, &str) {
    let s = rest.trim_start();
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    (negative, &s[..end], &s[end..])
}

/// `IsAbilityAvailable`'s tests (0x0071BEF0, [`ability_available`](crate::game::combat::ability_available)) over a
/// creature's level, what it has and its attributes' bases. No GUI record (`GuiAbilityRecords::Find` 0x0062C730 null,
/// `JZ` at 0x0071BF09, [`gui_ability_record_exists`]: no abi_base row, or its GUIType without a guitypes row) is FALSE.
/// The type is `ScriptBackend::GetAbilityType(ability, 0)` (0x00719990 at 0x0071BFB1): the row's AbilityType, 0 when it
/// reads none.
pub fn ability_open(
    d: &dyn Data,
    level: f32,
    has: impl Fn(i32) -> bool,
    base: impl Fn(i32) -> f32,
    ability: i32,
) -> bool {
    if !gui_ability_record_exists(d, ability) {
        return false;
    }
    let kind = abi_base::ability_type(d, ability).unwrap_or(0);
    // `CCCreature::GetLevel` (0x00630460) cuts the level's total to an int, which is compared with the row's int
    // (`level >= PrereqLevel`).
    if (level as i32) < abi_base::prereq_level(d, ability) {
        return false;
    }
    let needs = abi_base::prereq_ability(d, ability);
    if needs != 0 && !has(needs) {
        return false;
    }
    let attribute = abi_base::prereq_attribute(d, ability);
    if attribute != 0 && base(attribute) < abi_base::prereq_att_value(d, ability) as f32 {
        return false;
    }
    if kind == 1 {
        let gui = abi_base::gui_type(d, ability).unwrap_or(0);
        if guitypes::combat_training(d, gui).unwrap_or(false) {
            let rank = (0..4).find(|i| has(100_103 - i)).map_or(0, |i| 4 - i);
            if ability_depth(d, ability) > rank {
                return false;
            }
        }
    }
    true
}

/// `GuiAbilityRecords::FindPrereqRoot` (0x0062CD20, `__cdecl`; `GuiFSCommand::FirstPrereqOf` 0x00715F70 calls it with
/// 20 steps): the base of an ability's line. While the ability has a record ([`gui_ability_record_exists`], `Find`
/// 0x0062C730) and steps remain, it follows the record's +0x168 PrereqAbility; it answers the id where that is 0, or
/// the last id reached when the steps or the records run out (a prerequisite with no record is answered itself). The
/// steps are counted down by one a prerequisite (`SUB EBX, 1` at 0x0062CD4F) and only tested for 0 (0x0062CD38). The
/// one caller passes 20 (`PUSH 0x14` in 0x00715F70), so a count below 0, which the exe would wrap, does not come and is
/// not ported.
pub fn prereq_root(d: &dyn Data, mut ability: u32, mut steps: i32) -> u32 {
    while steps != 0 && gui_ability_record_exists(d, ability as i32) {
        let parent = abi_base::prereq_ability(d, ability as i32);
        if parent == 0 {
            break;
        }
        ability = parent as u32;
        steps -= 1;
    }
    ability
}

/// Whether `GuiAbilityRecords::Find` (0x0062C730) finds a record for an ability: its map's, else one it makes when each
/// cell it reads reads, the abi_base row's (table 1) and its GUIType's guitypes CombatTraining (`CRules::GetBool(0x6f,
/// GUIType, 0x9c01305e)`). A row of a table has a cell in each of its columns, so `Find`'s other reads of the row
/// (AbilityType first, 0x0062C84B) read whenever its GUIType does: the row and its GUIType's guitypes row decide it,
/// and a row short of a column is not ported.
pub fn gui_ability_record_exists(d: &dyn Data, ability: i32) -> bool {
    abi_base::gui_type(d, ability).is_some_and(|gui| guitypes::combat_training(d, gui).is_some())
}

/// The UseType a found record keeps (+0x78) for an ability, as `GuiAbilityRecords::Find` (0x0062C730) makes it: the
/// abi_base row's (hash 0xACEFC4C2, read at 0x0062C86A and stored at 0x0062CC1F), then 1 in its place where that is
/// outside 1 to 4 (`ADD EAX, -0x1; CMP EAX, 0x3; JBE` at 0x0062CC25..0x0062CC2B, the second store at 0x0062CC35). None
/// where `Find` finds no record ([`gui_ability_record_exists`]). What reads the record's UseType reads this one:
/// `GetAbilityAttributes` (0x00714570, the record's +0x78) and the quickbar's `AbilityTemplate.UseType`.
pub fn gui_ability_record_use_type(d: &dyn Data, ability: i32) -> Option<i32> {
    if !gui_ability_record_exists(d, ability) {
        return None;
    }
    // `CRules::GetInt` answering false for UseType makes no record (`JZ` at 0x0062C871).
    let use_type = abi_base::use_type(d, ability)?;
    Some(if RECORD_USE_TYPES.contains(&use_type) {
        use_type
    } else {
        USE_TYPE_KEPT_IN_PLACE
    })
}

/// The UseTypes a GUI ability record keeps as its row gives them (`ADD EAX, -0x1; CMP EAX, 0x3; JBE` at 0x0062CC25, in
/// `GuiAbilityRecords::Find`).
const RECORD_USE_TYPES: std::ops::RangeInclusive<i32> = 1..=4;

/// The UseType a GUI ability record keeps in place of one outside [`RECORD_USE_TYPES`] (`PUSH EBX`, EBX 1, at
/// 0x0062CC32).
const USE_TYPE_KEPT_IN_PLACE: i32 = 1;

/// The GUIType of a hidden class ability, which `AbilityChains::AddNodeRecursive` does not count in the depth (`CMP
/// EAX, 0xc` on the record's +0x1B8 at 0x0062DC64).
const GUI_TYPE_HIDDEN: i32 = 12;

/// The ability tree's depth of an ability, the record's +0x1F8 as `AbilityChains::AddNodeRecursive` (0x0062DB40) writes
/// it once `AbilityChains::Build` (0x0062E050) has called it on each type's root with depth 1 and that type's records.
/// A node takes as children (`CreateNode` 0x0062DAB0) the records left in the list whose PrereqAbility (+0x168) is its
/// record's id (+0x58), or 0 for the root, which has no record (0x0062DB65..0x0062DBE0), and erases them from the list
/// (0x0062DC16); it writes the depth into its record (slot +0x54 of +0x1F8, 0x0062DC4D..0x0062DC54), adds one unless
/// the record's GUIType (+0x1B8) is 12 (0x0062DC64), and walks its children with that (0x0062DCAC). So a record under
/// the root is 1, and a record's depth is its PrereqAbility's plus one unless that parent is a GUIType 12 row.
///
/// A record the walk never reaches keeps the 0 `Ability::Ability` (0x0075AD40) gives +0x1F8 (`XOR EBX, EBX` at
/// 0x0075AD76, stored at 0x0075AF9B): one not in a tree
/// ([`crate::interface::chains::build`](crate::gui::chains::build)), or whose line of prerequisites leaves its type's
/// tree (a PrereqAbility not in it, or of another AbilityType) or comes back on itself before reaching a PrereqAbility
/// of 0.
fn ability_depth(d: &dyn Data, ability: i32) -> i32 {
    let trees = chains::build(d);
    let Some(tree) = trees.iter().find(|t| t.contains(&ability)) else {
        return 0;
    };
    let mut depth = 1;
    let mut line = vec![ability];
    let mut at = ability;
    loop {
        let parent = abi_base::prereq_ability(d, at);
        if parent == 0 {
            return depth;
        }
        if !tree.contains(&parent) || line.contains(&parent) {
            return 0;
        }
        if abi_base::gui_type(d, parent).unwrap_or(0) != GUI_TYPE_HIDDEN {
            depth += 1;
        }
        line.push(parent);
        at = parent;
    }
}
