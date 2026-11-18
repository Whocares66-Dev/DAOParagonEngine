//! One property of one creature: a named number with limits, held as the exe's four classes hold it.
//!
//! What it is for: every number a creature has (an attribute, health and mana, a resistance, its level, its class) is one
//! of these. A property is one of four kinds, each the one before with more: a *derived* property has only its limits; a
//! *simple* one adds a base; an *attribute* a modifier; a *depletable* (health, mana or stamina) a current, the two
//! properties whose totals regenerate it, whether it regenerates, and the least its current may fall to.
//!
//! What happens, in order, on a read: the total is the engine link's share (worked out by the set that holds the
//! property, [`super::formulas`]), plus the base, plus the modifier, held between the limits. On a write to a
//! depletable's base or modifier, its current is then put back between its minimum and its new total, so a lowered total
//! pulls the current down and a raised one leaves it where it was.
//!
//! Each field a save may write keeps the copy `ClearModified` last took of it ([`Kept`]): a property is modified, and
//! written by a save, where any differs.
//!
//! The exe's classes: `CreatureProperty` (vtable 0x00B1FA04: the limits, `IsModified` 0x0079C3F0, `ClearModified`
//! 0x0079C420, `GetCurrent` 0x00795940, `SetLimits` 0x0079C370), `CreaturePropertySimple` (0x00B21064: `GetTotal` 0x0079C6D0, `SetBase` 0x0079C6B0,
//! `GetBase` 0x00795A10, `IsModified` 0x0079C430, `ClearModified` 0x0079C450, `WriteToSave` 0x0079C9E0, `ReadFromSave`
//! 0x0079D1E0), `CreaturePropertyAttribute` (0x00B1FA74: `GetTotal` 0x0079C760, `GetModifier` 0x00795A20, `AddModifier`
//! 0x00795A30, `SetModifier` 0x00795A40, `IsModified` 0x0079C460, `ClearModified` 0x0079C480, `WriteToSave` 0x0079CA00,
//! `ReadFromSave` 0x0079D200), `CreaturePropertyDepletable` (0x00B210BC: `SetBase` 0x0079C860, `SetModifier` 0x0079C890,
//! `AddModifier` 0x0079C8B0, its current read by `Stub::GetFloat_0x5C` 0x0054F7B0, `SetCurrent` 0x0079C8D0, `AddCurrent` 0x0079C4A0, `SetMinimumCurrent` 0x0079C490, `Regenerate`
//! 0x0079CAD0, `SetRegenerationParameter` 0x0079C4D0, `IsModified` 0x0079C510, `ClearModified` 0x0079C540, `WriteToSave`
//! 0x0079CA80, `ReadFromSave` 0x0079D230) and `CreaturePropertyDerived` (0x00B1FAD4: `GetTotal` 0x0079C970), with
//! `Math::Clamp` 0x0079C2D0. The owner's dirty byte the writers set is the interface mirror's, which Paragon reads fresh
//! (`super::refresh_creature_attribute`).

/// A property's kind, properties.gda's Type: the exe's four classes (`CreatureProperty::Create` 0x00796230 compares the
/// upper-cased string with ATTRIBUTE, SIMPLE, DEPLETABLE and DERIVED; any other makes a simple one). No shipped row is
/// DERIVED.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Attribute,
    Depletable,
    Simple,
    Derived,
}

impl Kind {
    /// The number `GetCreaturePropertyType` answers a script: the class's vtable slot 0 (attribute 0x0079B310 answers 1,
    /// simple 0x004CCAE0 2, depletable 0x004CE240 3, derived 0x00A11120 4).
    pub(crate) fn script_number(self) -> i32 {
        match self {
            Kind::Attribute => 1,
            Kind::Simple => 2,
            Kind::Depletable => 3,
            Kind::Derived => 4,
        }
    }
}

/// A field a save may write, and the copy `ClearModified` last took of it (the exe keeps each beside the field: the
/// minimum +0x2C and +0x30, the maximum +0x34 and +0x38, the base +0x4C and +0x50, the modifier +0x54 and +0x58, the
/// current +0x5C and +0x60, the regeneration ids +0x64/+0x68 and +0x6C/+0x70).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kept<T> {
    pub(crate) now: T,
    cleared: T,
}

impl<T: Copy + PartialEq> Kept<T> {
    /// A field with this value, taken as its unmodified one.
    pub(crate) fn cleared(value: T) -> Self {
        Kept {
            now: value,
            cleared: value,
        }
    }

    /// A field with this value whose copy is `cleared`.
    fn with_copy(value: T, cleared: T) -> Self {
        Kept { now: value, cleared }
    }

    /// Whether the field differs from its copy (a NaN always does, as the exe's float compare answers).
    fn modified(&self) -> bool {
        self.now != self.cleared
    }

    fn clear(&mut self) {
        self.cleared = self.now;
    }
}

/// The two properties whose totals a depletable gains at each regeneration step, out of combat and in it
/// (properties.gda's NonCombatEffect and CombatEffect, `SetRegenerationParameter` 0x0079C4D0 kinds 0 and 1). An id of 0
/// or less adds nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Regeneration {
    pub out_of_combat: i32,
    pub in_combat: i32,
}

impl Regeneration {
    /// The rate property a step takes in or out of combat.
    pub(crate) fn rate(self, in_combat: bool) -> i32 {
        if in_combat { self.in_combat } else { self.out_of_combat }
    }
}

/// What a depletable holds beyond an attribute's base and modifier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Depletion {
    current: Kept<f32>,
    regeneration: Kept<Regeneration>,
    /// Whether it regenerates: health's is off while the creature is plot by script (`ForScript_SetPlot` 0x006AD1A0
    /// through `SetRegenerationParameter` kind 2, +0x74). Never saved.
    regenerates: bool,
    /// The least its current may fall to (+0x78): health's is 1 while the creature is immortal
    /// (`ForScript_Engine_SetImmortal` 0x006AD130), else 0. Never saved.
    minimum: f32,
}

/// The values a property holds, by kind: each kind is the one before with more (simple: a base; attribute: a modifier;
/// depletable: the depletion).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Values {
    Derived,
    Simple {
        base: Kept<f32>,
    },
    Attribute {
        base: Kept<f32>,
        modifier: Kept<f32>,
    },
    Depletable {
        base: Kept<f32>,
        modifier: Kept<f32>,
        depletion: Depletion,
    },
}

/// One property of a creature (or of the party-wide set).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Property {
    /// Which engine formula adds its share to the total (properties.gda's EngineLink; 0 none).
    pub(crate) link: i32,
    minimum: Kept<f32>,
    maximum: Kept<f32>,
    values: Values,
}

/// What a save's element holds of one property, as its class's `WriteToSave` writes it and `ReadFromSave` reads it back:
/// the base (0x3FAC), an attribute's or depletable's modifier (0x3FAD), a depletable's current (0x3FAE) and regeneration
/// ids (0x3FB0 out of combat, 0x3FAF in it). `index` (0x3FE1) is its place in the list it belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedProperty {
    pub index: i32,
    pub base: f32,
    pub modifier: f32,
    pub current: Option<f32>,
    pub regen: Option<i32>,
    pub combat_regen: Option<i32>,
}

impl Property {
    /// A property as `CreatureProperty::Create` (0x00796230) makes one from a definitions row and `SetLimitsFromRow`
    /// (0x0079C390) limits it: every value 0 and every copy 0 (the constructors 0x0079C660 and 0x0079CA30), the limits
    /// set and their copies left at 0, a depletable's regeneration ids its row's (`LoadDefinitions` 0x007964F0) with
    /// their copies 0, a depletable regenerating with a minimum of 0.
    pub(crate) fn created(kind: Kind, minimum: f32, maximum: f32, link: i32, regeneration: Regeneration) -> Self {
        let zero = Kept::cleared(0.0);
        let values = match kind {
            Kind::Derived => Values::Derived,
            Kind::Simple => Values::Simple { base: zero },
            Kind::Attribute => Values::Attribute {
                base: zero,
                modifier: zero,
            },
            Kind::Depletable => Values::Depletable {
                base: zero,
                modifier: zero,
                depletion: Depletion {
                    current: zero,
                    regeneration: Kept::with_copy(regeneration, Regeneration::default()),
                    regenerates: true,
                    minimum: 0.0,
                },
            },
        };
        Property {
            link,
            minimum: Kept::with_copy(minimum, 0.0),
            maximum: Kept::with_copy(maximum, 0.0),
            values,
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        match self.values {
            Values::Derived => Kind::Derived,
            Values::Simple { .. } => Kind::Simple,
            Values::Attribute { .. } => Kind::Attribute,
            Values::Depletable { .. } => Kind::Depletable,
        }
    }

    /// What it holds before anything sets it: max(minimum, 0), at most the maximum (0x00795C43 to 0x00795D27).
    pub(crate) fn default_value(&self) -> f32 {
        self.minimum.now.max(0.0).min(self.maximum.now)
    }

    pub(crate) fn maximum(&self) -> f32 {
        self.maximum.now
    }

    /// The base: a derived property's is 0 (the base class's slot 5).
    pub(crate) fn base(&self) -> f32 {
        match self.values {
            Values::Derived => 0.0,
            Values::Simple { base } | Values::Attribute { base, .. } | Values::Depletable { base, .. } => base.now,
        }
    }

    /// The modifier: a simple or derived property has none and answers 0 (the base class's slot 6).
    pub(crate) fn modifier(&self) -> f32 {
        match self.values {
            Values::Attribute { modifier, .. } | Values::Depletable { modifier, .. } => modifier.now,
            _ => 0.0,
        }
    }

    /// A depletable's current; -1 for any other kind (`CreatureProperty::GetCurrent` 0x00795940).
    pub(crate) fn current(&self) -> f32 {
        const NOT_DEPLETABLE: f32 = -1.0;
        match self.values {
            Values::Depletable { depletion, .. } => depletion.current.now,
            _ => NOT_DEPLETABLE,
        }
    }

    /// A depletable's regeneration ids; none for any other kind.
    pub(crate) fn regeneration(&self) -> Option<Regeneration> {
        match self.values {
            Values::Depletable { depletion, .. } => Some(depletion.regeneration.now),
            _ => None,
        }
    }

    /// The least a depletable's current may be (+0x78); 0 for any other kind.
    #[cfg(test)]
    pub(crate) fn minimum_current(&self) -> f32 {
        match self.values {
            Values::Depletable { depletion, .. } => depletion.minimum,
            _ => 0.0,
        }
    }

    /// The total with the engine link's `share`: share, plus the base, plus the modifier, in that order (`Evaluate`'s
    /// share, then slot 5's base at 0x0079C79B, then +0x54 at 0x0079C7A0), held by `Math::Clamp` between the maximum
    /// +0x34 and the minimum +0x2C. A derived property's is its share alone (0x0079C970).
    pub(crate) fn total(&self, share: f32) -> f32 {
        let sum = match self.values {
            Values::Derived => share,
            Values::Simple { base } => share + base.now,
            Values::Attribute { base, modifier } | Values::Depletable { base, modifier, .. } => {
                share + base.now + modifier.now
            }
        };
        clamp(sum, self.maximum.now, self.minimum.now)
    }

    /// `SetBase`: the base stored as given; a depletable's current then put back within its new total
    /// (0x0079C860). A derived property has no base (slot 4 does nothing).
    pub(crate) fn set_base(&mut self, value: f32, share: f32) {
        match &mut self.values {
            Values::Derived => return,
            Values::Simple { base } | Values::Attribute { base, .. } | Values::Depletable { base, .. } => {
                base.now = value
            }
        }
        self.hold_current(share);
    }

    /// `SetModifier`: the modifier stored as given (0x00795A40); a depletable's current then put back within its new
    /// total (0x0079C890). A simple or derived property has no modifier.
    pub(crate) fn set_modifier(&mut self, value: f32, share: f32) {
        match &mut self.values {
            Values::Attribute { modifier, .. } | Values::Depletable { modifier, .. } => modifier.now = value,
            _ => return,
        }
        self.hold_current(share);
    }

    /// `AddModifier`: the value added to the modifier (0x00795A30); a depletable's current then put back within its new
    /// total (0x0079C8B0).
    pub(crate) fn add_modifier(&mut self, value: f32, share: f32) {
        self.set_modifier(self.modifier() + value, share);
    }

    /// `SetCurrent` (0x0079C8D0): a depletable's current is the value held by `Math::Clamp` between its total and its
    /// minimum; a total below the minimum is the answer. Nothing for another kind.
    pub(crate) fn set_current(&mut self, value: f32, share: f32) {
        let total = self.total(share);
        if let Values::Depletable { depletion, .. } = &mut self.values {
            depletion.current.now = clamp(value, total, depletion.minimum);
        }
    }

    /// `AddCurrent` (0x0079C4A0): `SetCurrent(current + value)`.
    pub(crate) fn add_current(&mut self, value: f32, share: f32) {
        if let Values::Depletable { depletion, .. } = self.values {
            self.set_current(depletion.current.now + value, share);
        }
    }

    /// The current put back within the total, as a depletable's base and modifier writers end.
    fn hold_current(&mut self, share: f32) {
        if let Values::Depletable { depletion, .. } = self.values {
            self.set_current(depletion.current.now, share);
        }
    }

    /// A field stored as given, nothing clamped, as `ReadFromSave` stores what it reads; a total is worked out, not
    /// stored, and a field the kind lacks is not stored.
    pub(crate) fn store(&mut self, value: super::PropertyValue, to: f32) {
        use super::PropertyValue;
        match (&mut self.values, value) {
            (
                Values::Simple { base } | Values::Attribute { base, .. } | Values::Depletable { base, .. },
                PropertyValue::Base,
            ) => base.now = to,
            (Values::Attribute { modifier, .. } | Values::Depletable { modifier, .. }, PropertyValue::Modifier) => {
                modifier.now = to
            }
            (Values::Depletable { depletion, .. }, PropertyValue::Current) => depletion.current.now = to,
            _ => {}
        }
    }

    /// `SetMinimumCurrent` (0x0079C490): the least a depletable's current may be from now on; the current itself is not
    /// moved until the next write.
    pub(crate) fn set_minimum_current(&mut self, value: f32) {
        if let Values::Depletable { depletion, .. } = &mut self.values {
            depletion.minimum = value;
        }
    }

    /// `SetRegenerationParameter` kind 2 (0x0079C4D0): whether a depletable regenerates.
    pub(crate) fn set_regenerates(&mut self, regenerates: bool) {
        if let Values::Depletable { depletion, .. } = &mut self.values {
            depletion.regenerates = regenerates;
        }
    }

    /// Whether a depletable regenerates (+0x74 clear); false for another kind.
    #[cfg(test)]
    pub(crate) fn regenerates(&self) -> bool {
        matches!(self.values, Values::Depletable { depletion, .. } if depletion.regenerates)
    }

    /// The rate property a regeneration step adds the total of (`Regenerate` 0x0079CAD0): none for another kind, for a
    /// depletable told not to regenerate (+0x74, the `CMP` at 0x0079CADA), or for a rate id not above 0 (the `JLE`s at
    /// 0x0079CAEC and 0x0079CB10).
    pub(crate) fn regeneration_rate(&self, in_combat: bool) -> Option<i32> {
        match self.values {
            Values::Depletable { depletion, .. } if depletion.regenerates => {
                Some(depletion.regeneration.now.rate(in_combat)).filter(|&rate| rate > 0)
            }
            _ => None,
        }
    }

    /// `ResetToDefaults`'s step for one property (0x00795D5A, 0x00795D88): `SetBase(default)` then `SetCurrent(default)`;
    /// the modifier kept.
    pub(crate) fn reset_to_default(&mut self, share: f32) {
        let value = self.default_value();
        self.set_base(value, share);
        self.set_current(value, share);
    }

    /// `IsModified` (slot 16): the limits, then by kind the base, the modifier, the current and the two regeneration ids,
    /// each against the copy its `ClearModified` last took.
    pub(crate) fn is_modified(&self) -> bool {
        let limits = self.minimum.modified() || self.maximum.modified();
        limits
            || match self.values {
                Values::Derived => false,
                Values::Simple { base } => base.modified(),
                Values::Attribute { base, modifier } => base.modified() || modifier.modified(),
                Values::Depletable {
                    base,
                    modifier,
                    depletion,
                } => {
                    base.modified()
                        || modifier.modified()
                        || depletion.current.modified()
                        || depletion.regeneration.modified()
                }
            }
    }

    /// `ClearModified` (slot 19): every field's present value taken as its unmodified one.
    pub(crate) fn clear_modified(&mut self) {
        self.minimum.clear();
        self.maximum.clear();
        match &mut self.values {
            Values::Derived => {}
            Values::Simple { base } => base.clear(),
            Values::Attribute { base, modifier } => {
                base.clear();
                modifier.clear();
            }
            Values::Depletable {
                base,
                modifier,
                depletion,
            } => {
                base.clear();
                modifier.clear();
                depletion.current.clear();
                depletion.regeneration.clear();
            }
        }
    }

    /// `WriteToSave` (slot 17): what the property's class writes into its element at `index`.
    pub(crate) fn saved(&self, index: i32) -> SavedProperty {
        let regeneration = self.regeneration();
        SavedProperty {
            index,
            base: self.base(),
            modifier: self.modifier(),
            current: regeneration.map(|_| self.current()),
            regen: regeneration.map(|r| r.out_of_combat),
            combat_regen: regeneration.map(|r| r.in_combat),
        }
    }

    /// `ReadFromSave` (slot 18): the fields the class saves, stored as read with nothing clamped (a depletable's current
    /// directly, 0x0079D230); a regeneration id the element lacks is left as it was.
    pub(crate) fn read_saved(&mut self, saved: &SavedProperty) {
        match &mut self.values {
            Values::Derived => {}
            Values::Simple { base } => base.now = saved.base,
            Values::Attribute { base, modifier } => {
                base.now = saved.base;
                modifier.now = saved.modifier;
            }
            Values::Depletable {
                base,
                modifier,
                depletion,
            } => {
                base.now = saved.base;
                modifier.now = saved.modifier;
                if let Some(current) = saved.current {
                    depletion.current.now = current;
                }
                if let Some(rate) = saved.regen {
                    depletion.regeneration.now.out_of_combat = rate;
                }
                if let Some(rate) = saved.combat_regen {
                    depletion.regeneration.now.in_combat = rate;
                }
            }
        }
    }
}

/// `Math::Clamp` (0x0079C2D0): the value raised to the minimum where it is not above it, then the maximum where that is
/// not below it, else the value, or the minimum where the value is not above it. So limits the wrong way round answer
/// the maximum, and a NaN value answers the minimum (or the maximum, where that is not above the minimum).
pub(crate) fn clamp(value: f32, maximum: f32, minimum: f32) -> f32 {
    let raised = if minimum < value { value } else { minimum };
    if maximum > raised {
        if value > minimum { value } else { minimum }
    } else {
        maximum
    }
}
