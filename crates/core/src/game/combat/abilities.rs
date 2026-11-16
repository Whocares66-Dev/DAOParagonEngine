//! A creature's abilities as the exe's stats keep them (#215): four vectors, one per abi_base `AbilityType`, at stats
//! +0x150 (1, talents), +0x160 (2, spells), +0x170 (3, skills) and +0x180 (4, item abilities); 0x007199D0 gives a
//! type's vector, and a type outside 1 to 4 the talents'. `AddAbility` (0x0071EAC0) appends to its type's vector when the
//! ability is not in it (0x0076B540: find, else push_back 0x006F1340), and `RemoveAbility` (0x0071EF00) erases it with
//! `std::remove` (0x004E9640), keeping the others' order. So each type's vector is the order its abilities were given in,
//! and one list in the order given, filtered by type, is every vector at once: that list is what is kept here, with no
//! second copy per type.

/// An abi_base `AbilityType` the vectors are kept for (script.ldf's `ABILITY_TYPE_*`).
pub const TALENT: i32 = 1;
pub const SPELL: i32 = 2;
pub const SKILL: i32 = 3;
pub const ITEM: i32 = 4;

/// The vector an ability of abi_base `AbilityType` `kind` is kept in (0x007199D0: 1 to 4 their own, any other the
/// talents'). `None` (no row, or type 0) is kept in none: `AddAbility` returns before the add for it (0x0071EAC0's test of
/// 0x00719990's answer).
pub fn list_of(kind: Option<i32>) -> Option<i32> {
    match kind? {
        0 => None,
        k @ TALENT..=ITEM => Some(k),
        _ => Some(TALENT),
    }
}

/// `ScriptBackend::GetAbilityType` (0x00719990): `kind` where it is not 0 (the `JNZ` at 0x0071999A, no table read),
/// else abi_base's `AbilityType` of `ability` (`CRules::GetInt` 0x00A2CCC0 at 0x007199B3), 0 where it has none
/// (0x007199BC).
pub fn get_ability_type(data: &dyn crate::world::game::Data, ability: i32, kind: i32) -> i32 {
    if kind != 0 {
        return kind;
    }
    data.m2da_int(crate::tables::TABLE_ABILITIES, "AbilityType", ability, "")
        .unwrap_or(0)
}

/// The number `LoadTemplateAbilityList` (0x0071ECD0) reads an entry's TalentNumber, SpellNumber or SkillID with as its
/// default (`PUSH -0x1` at 0x0071ED66, to `CResGFF::ReadFieldINT` 0x00A37050) and tests its answer against (0x0071ED7A):
/// no ability.
pub const NO_TEMPLATE_ABILITY: i32 = -1;

/// `CCCreatureStats::LoadTemplateAbilityList` (0x0071ECD0): a template's list of one kind of ability (1 TalentList's
/// TalentNumbers, 2 SpellList's SpellNumbers, 3 SkillList's SkillIDs), its entries' numbers in the list's order; those
/// given to `AddAbility` (0x0071EAC0), each in turn: every one but `NO_TEMPLATE_ABILITY`, which an entry without the
/// field reads as too, so an entry without it is passed over the same.
pub fn load_template_ability_list(numbers: impl IntoIterator<Item = i32>) -> impl Iterator<Item = i32> {
    numbers.into_iter().filter(|&n| n != NO_TEMPLATE_ABILITY)
}

/// `CCCreatureStats::LoadTemplateAbilityLists` (0x0071F1F0): a template's three lists loaded by
/// [`load_template_ability_list`] in the exe's order, its spells (2), then its talents (1), then its skills (3); `list`
/// gives a kind's numbers. Each ability goes to its own type's vector whichever list names it, so the order matters to
/// a talent a SpellList names, which is given before the TalentList's.
pub fn load_template_ability_lists<L: IntoIterator<Item = i32>>(
    mut list: impl FnMut(i32) -> L,
) -> impl Iterator<Item = i32> {
    [SPELL, TALENT, SKILL]
        .map(&mut list)
        .into_iter()
        .flat_map(load_template_ability_list)
}

/// The abilities a creature has, in the order given (see the module's head).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Abilities(Vec<i32>);

impl Abilities {
    /// `AddAbility`'s add (0x0071EAC0 through 0x0076B540): appended when not held; whether it was new.
    pub fn add_ability(&mut self, ability: i32) -> bool {
        if self.0.contains(&ability) {
            return false;
        }
        self.0.push(ability);
        true
    }

    /// `RemoveAbility`'s erase (0x004E9640, `std::remove`): the rest keep their order; whether it was held.
    pub fn remove(&mut self, ability: &i32) -> bool {
        let before = self.0.len();
        self.0.retain(|a| a != ability);
        self.0.len() != before
    }

    pub fn contains(&self, ability: &i32) -> bool {
        self.0.contains(ability)
    }

    /// Every ability held, in the order given (the four vectors interleaved as they were given).
    pub fn iter(&self) -> std::slice::Iter<'_, i32> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those kept, in order (`CharGen_ClearAbilityList`'s clear of a type is such a filter).
    pub fn retain(&mut self, keep: impl FnMut(&i32) -> bool) {
        self.0.retain(keep)
    }

    /// One type's vector in its order (0x007199D0's), `type_of` being abi_base's `AbilityType` of an ability.
    pub fn of_type(&self, kind: i32, type_of: impl Fn(i32) -> Option<i32>) -> Vec<i32> {
        self.0
            .iter()
            .copied()
            .filter(|&a| list_of(type_of(a)) == Some(kind))
            .collect()
    }

    /// Talents, then spells, then skills, each in its order: how the engine walks them (types 1 to 3: the tactics'
    /// ability list 0x007AED50, `GetAbilityList`'s type 0 in 0x0071D920).
    pub fn talents_spells_skills(&self, type_of: impl Fn(i32) -> Option<i32>) -> Vec<i32> {
        [TALENT, SPELL, SKILL]
            .into_iter()
            .flat_map(|k| self.of_type(k, &type_of))
            .collect()
    }
}

impl Extend<i32> for Abilities {
    fn extend<I: IntoIterator<Item = i32>>(&mut self, abilities: I) {
        for a in abilities {
            self.add_ability(a);
        }
    }
}

impl<'a> Extend<&'a i32> for Abilities {
    fn extend<I: IntoIterator<Item = &'a i32>>(&mut self, abilities: I) {
        self.extend(abilities.into_iter().copied())
    }
}

impl FromIterator<i32> for Abilities {
    fn from_iter<I: IntoIterator<Item = i32>>(abilities: I) -> Self {
        let mut a = Abilities::default();
        a.extend(abilities);
        a
    }
}

impl<'a> IntoIterator for &'a Abilities {
    type Item = &'a i32;
    type IntoIter = std::slice::Iter<'a, i32>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// `CCCreatureStats::LoadFromStruct` (0x0071EDC0): the abilities and modes a save gives a creature's stats. The ability
/// lists are read by type, 1 to 3 (the field ids at 0x00B17490, one per type; type 4's enable byte at 0x00B174A3 is 0,
/// so the `JZ` at 0x0071EE0E passes over the items' list), so `talents`, then `spells`, then `skills`. Each element goes to `AddAbility(ability,
/// type, -1)` (0x0071EE48), which keeps it in its own abi_base type's vector, once, and keeps none that has no abi_base
/// row or whose type is 0 (`AddAbility`'s `JZ` at 0x0071EB07: a save made with content the install has no more); with no
/// tables at hand the row is not asked for, as the script's AddAbility. The creature's `CCCreature::Load`
/// (0x006ABDC0) has set +0xC58 around this, so the adds are quiet: no ABILITY_ACQUIRED and no passive (the passives are
/// [`crate::world::properties::restore_passives`]'). Then the modal list (0x4054): the stats' list of modes on (+0xF8)
/// is emptied (`VectorClear` 0x0071EE9E) and each saved mode switched on through `Engine_SetModalAbilityGUI(ability, 1,
/// 1)` (0x0071EEC5), quiet. The modes are not abilities given: a mode the lists lack is not added to the vectors.
///
/// Its two other calls are the caller's in Paragon, from the same record: `CreatureProperties::Load` (0x0071EDE2, the
/// save's `restore_property` calls) and `CreatureAbilities::LoadQuickbars` (0x0071EEE2, `load_quickbars`, once the pack
/// is back). `AddAbility`'s refresh of the party's tracking (0x0071EB7F) is the load's one `refresh_survival` after the
/// party is restored.
///
/// Left: the list is emptied only where the save has the field 0x4054 (0x0071EE75), which the save's record does not
/// tell; a creature restored was made just before and has no mode on, so the clear changes nothing either way.
/// `AddAbility`'s animation tree for a new ability (0x0071EBED) is not counted here: every guitypes row of the install
/// has an empty `BlendTree`, for which `ApplyAnimationTree` does nothing (0x006B5B3E).
pub fn load_from_struct(
    f: &mut crate::scripting::functions::Functions<'_>,
    creature: u32,
    talents: &[i32],
    spells: &[i32],
    skills: &[i32],
    modal: &[i32],
) {
    let data = f.data;
    let Some(o) = f.world.get_mut(creature) else {
        return;
    };
    for &ability in talents.iter().chain(spells).chain(skills) {
        // `GetAbilityType` (0x00719990) at 0x0071EAFB: no row, or type 0, and nothing is added.
        let typed = data.is_none_or(|d| list_of(Some(get_ability_type(d, ability, 0))).is_some());
        if typed {
            o.abilities.add_ability(ability); // CALL 0x0071EE48
        }
    }
    o.creature.modal.clear(); // CALL 0x0071EE9E
    for &ability in modal {
        f.set_modal_ability(creature, ability, true, true); // CALL 0x0071EEC5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// abi_base's AbilityType of the abilities the tests use: hundreds talents, thousands spells, 7 a type 9.
    fn type_of(a: i32) -> Option<i32> {
        match a {
            7 => Some(9),
            0 => None,
            a if a >= 1000 => Some(SPELL),
            a if a >= 500 => Some(SKILL),
            _ => Some(TALENT),
        }
    }

    /// A world with one creature; the creature's id.
    fn creature() -> (crate::world::World, u32) {
        let mut world = crate::world::World::default();
        let id = world.add(
            crate::world::ObjectType::Creature,
            "c",
            "c",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        (world, id)
    }

    fn load(world: &mut crate::world::World, id: u32, lists: [&[i32]; 3], modal: &[i32]) {
        let mut f = crate::scripting::functions::Functions::new(world);
        load_from_struct(&mut f, id, lists[0], lists[1], lists[2], modal);
    }

    fn held(world: &crate::world::World, id: u32) -> Vec<i32> {
        world.get(id).unwrap().abilities.iter().copied().collect()
    }

    /// `LoadFromStruct` (0x0071EDC0) reads the lists by type, 1 to 3 (talents, spells, skills), each element in the
    /// list's order through `AddAbility` (0x0071EE48): each type's vector holds its abilities as the save lists them.
    #[test]
    fn load_from_struct_0x0071edc0_gives_talents_spells_then_skills_in_list_order() {
        let (mut world, id) = creature();
        load(&mut world, id, [&[300, 100], &[2000, 1000], &[600]], &[]);
        assert_eq!(held(&world, id), [300, 100, 2000, 1000, 600]);
        let a = &world.get(id).unwrap().abilities;
        assert_eq!(a.of_type(TALENT, type_of), [300, 100]);
        assert_eq!(a.of_type(SPELL, type_of), [2000, 1000]);
        assert_eq!(a.of_type(SKILL, type_of), [600]);
    }

    /// `AddAbility` (0x0071EE48) finds before it appends: an ability already held, or listed twice, is held once.
    #[test]
    fn load_from_struct_0x0071edc0_holds_each_ability_once() {
        let (mut world, id) = creature();
        world.get_mut(id).unwrap().abilities.add_ability(100);
        load(&mut world, id, [&[100, 200, 200], &[], &[200]], &[]);
        assert_eq!(held(&world, id), [100, 200]);
    }

    /// abi_base as the tests' [`type_of`] has it, and row 8 with type 0.
    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (crate::tables::TABLE_ABILITIES, "AbilityType", 8) => Some(0),
                (crate::tables::TABLE_ABILITIES, "AbilityType", 9) => None,
                (crate::tables::TABLE_ABILITIES, "AbilityType", a) => type_of(a),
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

    /// `GetAbilityType` (0x00719990): a type given not 0 is the answer whatever the row holds (`JNZ` at 0x0071999A), even
    /// for an ability with no row.
    #[test]
    fn get_ability_type_0x00719990_a_type_given_is_returned_unread() {
        assert_eq!(get_ability_type(&Rows, 1000, TALENT), TALENT);
        assert_eq!(get_ability_type(&Rows, 9, SKILL), SKILL);
    }

    /// 0x007199B3: with 0 given, the ability's abi_base `AbilityType`.
    #[test]
    fn get_ability_type_0x00719990_with_none_given_reads_the_row() {
        assert_eq!(get_ability_type(&Rows, 100, 0), TALENT);
        assert_eq!(get_ability_type(&Rows, 1000, 0), SPELL);
        assert_eq!(get_ability_type(&Rows, 7, 0), 9);
    }

    /// 0x007199BC: with 0 given and no `AbilityType` for the ability (no row), 0.
    #[test]
    fn get_ability_type_0x00719990_without_a_row_is_0() {
        assert_eq!(get_ability_type(&Rows, 9, 0), 0);
    }

    /// `AddAbility` asks the ability's type first (`GetAbilityType` at 0x0071EAFB) and returns for none (`JZ` at
    /// 0x0071EB07): a saved ability with no abi_base row (9), or of type 0 (8), is not given, and those around it are.
    #[test]
    fn load_from_struct_0x0071edc0_gives_no_ability_without_a_typed_row() {
        let (mut world, id) = creature();
        {
            let mut f = crate::scripting::functions::Functions::new(&mut world);
            f.data = Some(&Rows);
            load_from_struct(&mut f, id, &[100, 9, 200], &[8, 1000], &[600], &[]);
        }
        assert_eq!(held(&world, id), [100, 200, 1000, 600]);
    }

    /// The adds are quiet (the caller `CCCreature::Load` 0x006ABDC0 has set creature +0xC58): no ABILITY_ACQUIRED, nor
    /// any other event, is queued for the abilities a save gives.
    #[test]
    fn load_from_struct_0x0071edc0_announces_no_ability() {
        let (mut world, id) = creature();
        load(&mut world, id, [&[100], &[1000], &[600]], &[]);
        assert_eq!(held(&world, id).len(), 3);
        assert!(world.pending_events().is_empty());
    }

    /// The modal list (0x4054) replaces the modes on: the stats' list is emptied (`VectorClear` 0x0071EE9E), then each
    /// saved mode switched on in order (`Engine_SetModalAbilityGUI(ability, 1, 1)` 0x0071EEC5).
    #[test]
    fn load_from_struct_0x0071edc0_replaces_the_modes_on_with_the_saved_ones() {
        let (mut world, id) = creature();
        world.get_mut(id).unwrap().creature.modal = vec![9];
        load(&mut world, id, [&[5, 6], &[], &[]], &[6, 5]);
        assert_eq!(world.get(id).unwrap().creature.modal, [6, 5]);
    }

    /// A saved mode is switched on, not given: the modal loop calls only 0x0071DA90, so a mode the ability lists lack is
    /// on afterwards and in no ability vector.
    #[test]
    fn load_from_struct_0x0071edc0_a_mode_is_not_an_ability_given() {
        let (mut world, id) = creature();
        load(&mut world, id, [&[100], &[], &[]], &[5]);
        assert_eq!(world.get(id).unwrap().creature.modal, [5]);
        assert_eq!(held(&world, id), [100]);
    }

    #[test]
    fn each_type_keeps_the_order_given() {
        let mut a = Abilities::default();
        for x in [300, 2000, 100, 600, 1000, 200, 7] {
            assert!(a.add_ability(x));
        }
        assert!(!a.add_ability(100), "held: not appended again");
        assert_eq!(
            a.of_type(TALENT, type_of),
            [300, 100, 200, 7],
            "a type past 4 is with the talents"
        );
        assert_eq!(a.of_type(SPELL, type_of), [2000, 1000]);
        assert_eq!(a.talents_spells_skills(type_of), [300, 100, 200, 7, 2000, 1000, 600]);
        // RemoveAbility's std::remove keeps the rest in order.
        assert!(a.remove(&100) && !a.remove(&100));
        assert_eq!(a.of_type(TALENT, type_of), [300, 200, 7]);
        // Given again, it goes last.
        a.add_ability(100);
        assert_eq!(a.of_type(TALENT, type_of), [300, 200, 7, 100]);
        assert_eq!(list_of(None), None);
        assert_eq!(list_of(Some(0)), None);
    }

    /// 0x004E9640's std::remove and erase: the others stay in the order they were in.
    #[test]
    fn removing_one_keeps_the_others_in_their_order() {
        let mut a: Abilities = [5, 3, 9, 1, 4].into_iter().collect();
        assert!(a.remove(&9));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [5, 3, 1, 4]);
        assert!(a.remove(&5));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [3, 1, 4]);
    }

    /// 0x004E9640 with a value not held: std::remove returns the end and the erase takes nothing.
    #[test]
    fn removing_one_not_held_changes_nothing() {
        let mut a: Abilities = [5, 3, 9].into_iter().collect();
        let before = a.clone();
        assert!(!a.remove(&8));
        assert_eq!(a, before);
    }

    /// `FindOrAppend` (0x0076B540): a value `VectorIndexOf` (0x0063C4B0) does not find is `push_back`ed (0x006F1340), after
    /// those already held, which keep their order.
    #[test]
    fn find_or_append_appends_a_value_not_held_after_the_rest() {
        let mut a: Abilities = [300, 100].into_iter().collect();
        assert!(a.add_ability(200));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [300, 100, 200]);
    }

    /// A value already held (`JNZ 0x0076B551`) is not pushed again: the vector keeps its length and order, the value its
    /// place (not moved to the end).
    #[test]
    fn find_or_append_leaves_a_held_value_in_its_place() {
        let mut a: Abilities = [300, 100, 200].into_iter().collect();
        assert!(!a.add_ability(300));
        assert_eq!(a.len(), 3);
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [300, 100, 200]);
    }

    /// Adds of distinct values, some repeated, from an empty vector (the begin-null branch 0x0076B55B), build it in the
    /// order of each value's first arrival, each held once.
    #[test]
    fn find_or_append_builds_in_first_arrival_order_each_once() {
        let mut a = Abilities::default();
        for x in [5, 3, 5, 9, 3, 1, 9] {
            a.add_ability(x);
        }
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [5, 3, 9, 1]);
    }

    /// 0x0071ED50's walk from index 0: each entry's number goes to AddAbility in the list's order, which holds a
    /// number given twice once, where it first came.
    #[test]
    fn load_template_ability_list_adds_each_entry_in_the_lists_order() {
        let mut a = Abilities::default();
        a.extend(load_template_ability_list([300, 100, 300, 200]));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [300, 100, 200]);
    }

    /// 0x0071ED7A: an entry of -1 gives no ability, and the entries after it are still walked (JZ to the increment at
    /// 0x0071ED8C).
    #[test]
    fn load_template_ability_list_skips_an_entry_of_no_ability_and_goes_on() {
        let given: Vec<i32> = load_template_ability_list([5, NO_TEMPLATE_ABILITY, 6, NO_TEMPLATE_ABILITY]).collect();
        assert_eq!(given, [5, 6]);
    }

    /// 0x0071ED66: an entry without the field reads as -1, the number tested against, so such entries alone give nothing.
    #[test]
    fn load_template_ability_list_gives_nothing_for_entries_without_the_field() {
        assert_eq!(load_template_ability_list([NO_TEMPLATE_ABILITY; 3]).count(), 0);
        assert_eq!(NO_TEMPLATE_ABILITY, -1);
    }

    /// `ReadFieldINT` (0x00A37050) with the default -1 pushed at 0x0071ED66: an entry without the number and one holding -1
    /// read the same and are passed over, while every other number, 0 among them, is kept in the list's order.
    #[test]
    fn read_field_int_0x00a37050_default_of_no_ability_skips_absent_and_minus_one_alike() {
        let entries = [Some(0), None, Some(7), Some(NO_TEMPLATE_ABILITY), Some(3)];
        let read = entries.map(|field| field.unwrap_or(NO_TEMPLATE_ABILITY));
        let given: Vec<i32> = load_template_ability_list(read).collect();
        assert_eq!(given, [0, 7, 3]);
    }

    /// 0x0071ED36: without the list (GetList failing) the loop is not entered: no abilities of that kind.
    #[test]
    fn load_template_ability_list_without_the_list_gives_none() {
        assert_eq!(load_template_ability_list(std::iter::empty()).count(), 0);
    }

    /// Entries a creature already holds from another list are not added again, the rest appended after (AddAbility's
    /// find-or-append, 0x0076B540, over what an earlier list gave).
    #[test]
    fn load_template_ability_list_after_another_list_appends_only_new_ones() {
        let mut a: Abilities = [1000, 2000].into_iter().collect();
        a.extend(load_template_ability_list([100, 2000, NO_TEMPLATE_ABILITY, 200]));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [1000, 2000, 100, 200]);
    }

    /// A template's three lists, each kind's by its number (the kind 0x0071ECD0 is passed).
    fn lists(talents: Vec<i32>, spells: Vec<i32>, skills: Vec<i32>) -> impl FnMut(i32) -> Vec<i32> {
        move |kind| match kind {
            TALENT => talents.clone(),
            SPELL => spells.clone(),
            SKILL => skills.clone(),
            _ => Vec::new(),
        }
    }

    /// 0x0071F1FB: the SpellList (2) is loaded first, before the TalentList (1, 0x0071F206).
    #[test]
    fn load_template_ability_lists_loads_the_spells_first() {
        let given: Vec<i32> = load_template_ability_lists(lists(vec![100], vec![1000], vec![])).collect();
        assert_eq!(given, [1000, 100]);
    }

    /// 0x0071F206 then 0x0071F211: the talents come after the spells and before the skills.
    #[test]
    fn load_template_ability_lists_loads_the_talents_between_spells_and_skills() {
        let given: Vec<i32> = load_template_ability_lists(lists(vec![100, 101], vec![1000], vec![600])).collect();
        assert_eq!(given, [1000, 100, 101, 600]);
    }

    /// 0x0071F211: the SkillList (3) is the last loaded.
    #[test]
    fn load_template_ability_lists_loads_the_skills_last() {
        let given: Vec<i32> = load_template_ability_lists(lists(vec![100], vec![1000], vec![600, 601])).collect();
        assert_eq!(given.last(), Some(&601));
        assert_eq!(given, [1000, 100, 600, 601]);
    }

    /// Each list goes through 0x0071ECD0: its entries of -1 are passed over and the rest kept in the list's order.
    #[test]
    fn load_template_ability_lists_skips_no_ability_in_each_list() {
        let given: Vec<i32> = load_template_ability_lists(lists(
            vec![NO_TEMPLATE_ABILITY, 100],
            vec![1001, NO_TEMPLATE_ABILITY, 1000],
            vec![600, NO_TEMPLATE_ABILITY],
        ))
        .collect();
        assert_eq!(given, [1001, 1000, 100, 600]);
    }

    /// The three calls are unconditional: a template without one list still loads the others.
    #[test]
    fn load_template_ability_lists_without_a_list_loads_the_others() {
        let given: Vec<i32> = load_template_ability_lists(lists(vec![100], vec![], vec![600])).collect();
        assert_eq!(given, [100, 600]);
        assert_eq!(load_template_ability_lists(lists(vec![], vec![], vec![])).count(), 0);
    }

    /// Each kind is asked for once: spells, talents, skills (the three PUSHes 2, 1, 3).
    #[test]
    fn load_template_ability_lists_asks_each_kind_once_in_the_exes_order() {
        let mut asked = Vec::new();
        let _ = load_template_ability_lists(|kind| {
            asked.push(kind);
            Vec::<i32>::new()
        })
        .count();
        assert_eq!(asked, [SPELL, TALENT, SKILL]);
    }

    /// A talent a SpellList names is added before the TalentList's, and one both lists name is held once, where the
    /// spells gave it (AddAbility's find-or-append, 0x0076B540).
    #[test]
    fn load_template_ability_lists_into_abilities_keeps_the_spells_lists_place() {
        let mut a = Abilities::default();
        a.extend(load_template_ability_lists(lists(vec![100, 200], vec![200], vec![])));
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [200, 100]);
    }
}
