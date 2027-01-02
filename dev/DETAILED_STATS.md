# Detailed Stats Specification & Style Guide

Canonical language, layout, and formatting rules for Paragon's **Detailed stats** system (`crates/paragon-core/src/gui/detailed_stats/`). Every time an `Effects` block, ability spec, stat breakdown, or tooltip formatter is added or edited, check it against this document and run the style-compliance tests.

## 1. Section Headers & Scope Ordering

- Every ability `Effects` section (both authored specs and generic/modded probed abilities via `SpecBuilder::emit_probed` + `RecipientMask::resolve`) uses one of these canonical headers, ordered strictly from closest to the caster to furthest from the caster:
  1. `Effects (Self)`
  2. `Effects (Ally)` / `Effects (Allies)` / `Effects (Fallen Allies)`
  3. `Effects (Party)`
  4. `Effects (Target)`
  5. `Effects (Enemies)` / `Effects (Other Enemies)`
  6. `Effects (Area)` — friendly-fire AoEs that affect allies and enemies alike (e.g. Blizzard, Inferno, Tempest, Vessel of the Spirit's Disorient pulse, Walking Bomb explosion).
- Bare `Effects` is reserved for passive/item/injury/set tooltips where the bearer is the only scope and no active target or party scope exists.
- Status-bar icon tooltips reuse the exact same ability spec and filter sections by recipient (`StatusCaster` hides enemy-only sections and on-cast Threat; `StatusAlly` hides `Effects (Self)`, enemy sections, and on-cast Threat; `StatusHostile` keeps only target/enemy/area sections).
- Never duplicate information already shown in the ability's header block (Range, Activation, Cast time, Cooldown, Upkeep, or "While active" on sustained abilities).

## 2. Capitalization & Naming

- Use **sentence case** for all row labels, status names, and note lines: `Fire damage`, `Physical damage`, `Armor penetration`, `Movement speed`, `Health regen`, `Combat health regen`, `Mana regen`, `Combat mana regen`, `Stamina regen`, `Combat stamina regen`, `Stun / knockdown / slip dodge`, `Physical resistance check`, `Mental resistance check`, `Critical hit`, `Instant kill`.
- Always use `regen` (never `Regeneration` and never title-cased `Regen` mid-label).
- Resolve class-dependent resource labels dynamically for the recipient creature: `Mana` / `Mana regen` / `Combat mana regen` for Mages; `Stamina` / `Stamina regen` / `Combat stamina regen` for Warriors and Rogues.
- Proper nouns keep their canonical capitalization: DAO ability names (`Spell Might`, `Vulnerability Hex`, `Low Blow`, `Twin Strikes`, `Stone Roar`), combo names (`Storm of the Century`, `Entropic Death`, `Nightmare`, `Shockwave`), item/location names (`Aneirin's Token`, `Mouse Holes`, `Lights of Arlathan`), and core resource nouns (`Health`, `Mana`, `Stamina`) when standing as stat terms inside prose or values (`20% Health or less`, `Drains all Mana`).
- Formula tooltips capitalize stat/attribute names and function labels: `Strength`, `Dexterity`, `Willpower`, `Magic`, `Cunning`, `Constitution`, `Spellpower`, `Level`, `Max Health`, `Current Health`, `Max Mana`, `Max Stamina`, `Current Stamina`, `Min:`, `Max:`, `Floor`, `Clamp`.

## 3. Canonical Vocabulary & Forbidden Abbreviations

- **Report actual mechanics only**: always show strictly what the loaded scripts and data actually do, never editorialize about bugs, "vanilla" behavior, or what the description "intended" to do (e.g. Soldier's Bane restores stamina on hit, so report `Stamina  +10`, never `Stamina drain  10 (Bugged in vanilla: ...)`). If an ability produces no effect, omit the `Effects` section altogether rather than printing `"No effect"`.
- **Never abbreviate attributes or resources**: always write `Health`, `Mana`, `Stamina`, `Strength`, `Dexterity`, `Willpower`, `Magic`, `Cunning`, `Constitution`, `Spellpower`, `Level`. Forbidden: `HP`, `MP`, `SP`, `Str`, `Dex`, `Wil`, `Mag`, `Cun`, `Con`, `Lvl`.
- **Never abbreviate critical hits**: always write `Critical hit` / `critical hit` (`(Critical hit)`, `(2x maximized critical hit)`, `Guaranteed critical hit`, `2x critical hit`). Forbidden: `Crit`, `crit`.
- **Canonical crowd-control / status names**: `Stun`, `Paralyze`, `Freeze`, `Petrify`, `Knockdown`, `Knockback`, `Disorient`, `Sleep`, `Fear`, `Confusion`, `Immobilize`, `Mind control`, `Slip`, `Enthrall`. Forbidden: `Daze` (use `Disorient`).
- **Resistance bypass**: always use `(Automatic)`. Forbidden: `Unresistible`, `Cannot miss`.
- **Resisted fallback**: always use `(If resisted)` for effects that occur when a target resists the primary effect. Forbidden: `(On resist)`.
- **Structured status states**: prefer `Label  State` rows (`Threat  Cleared`, `Damage  Immune`, `Spells  Immune`, `Critical hit  Blocked`, `Backstab  Blocked`, `Injuries  -1`, `Injuries  -All`) over prose sentences (`Clears threat`).
- **Dispel phrasing**: use `Dispels magical effects` (or `Dispels hostile magical effects` when enemies-only). Never say "Dispels AoEs".
- **No recipe clutter**: crafting skills (`Herbalism`, `Poison-Making`, `Trap-Making`, `Runecrafting`) report their tier/rank only, never "Recipes unlocked".

## 4. Spatial & Area Metrics

- Always express ability areas as structured `Label  Xm` rows following the same flush-vs-indented scope rule as `Duration`:
  - `Radius  10m` (flush when the radius applies to the entire section)
  - `  Radius  10m` / `  Radius  5m` (indented directly beneath each effect when sibling effects in the same section have different radii, or inside a combo/sub-effect block — never mix a flush radius on one sibling with an indented radius on another, e.g. Cleansing Aura indents `  Radius  10m` under `Health` and `  Radius  5m` under `Injuries`)
  - `Cone length  Xm` and `Cone angle  Y°`
  - `Fork radius  Xm` (chain jumps)
  - `  Splash radius  Xm` (secondary splash impacts inside a larger area)
- Forbidden for ability AoE radii: `(Within Xm)` prose parentheticals.

## 5. Durations & Periodic Ticks

- Use `Duration  Xs` (flush for section-wide duration) or `  Duration  Xs` (indented beneath a single effect whose duration differs from sibling rows). Never prefix with `Glyph duration` or `Effect duration`.
- Status effects with a duration put the duration directly in the value column (`Stun  4s`, `Paralyze  10s`, `Disorient  6s`).
- Periodic numeric effects (DoTs, HoTs, aura pulses, periodic threat) format the exact per-tick value and real tick interval: `58.88 / 4.05s`, `+51 / 5s`, `12.8 / 2s`, `+5 / 4s`. Never divide a multi-second tick into a fake `/s` rate unless the script actually ticks every 1s.
- Periodic non-numeric status effects (e.g. Earthquake knockdown, Repulsion Field knockback, Pull Trap) use `Every Xs` in the value column (`Knockdown  Every 4.05s`).

## 6. Conditions, Resistance Checks, & Enemy Ranks

- Every condition, qualifier, or resistance check goes on its own indented parenthesized sub-line (`  (...)` beneath a flush row, `    (...)` beneath an indented sub-row) so values stay aligned and labels never truncate with ellipses.
- Resistance checks: `(Physical resistance check)` and `(Mental resistance check)`.
- Weapon / stance / trigger conditions: `(Two-handed)`, `(Dual weapons)`, `(With shield)`, `(While moving)`, `(On critical hit)`, `(On hit)`, `(Out of combat)`, `(Maximized damage)`, `(Ignores armor)`, `(Stacks per hit)`, `(Non-stacking)`.
- **Enemy ranks**:
  - Normal or weaker enemies only: `(Normal rank)` (forbidden: `(Normal rank only)`, `(Normal rank or weaker)`, `(Normal or lower)`).
  - Non-boss enemies (Normal, Lieutenant, Elite): `(Non-boss)` (forbidden: `(Bosses immune)`).
  - Elite rank: `(Elite)`.
  - Split automatic-vs-normal / resisted-vs-higher behavior: two lines `(Automatic vs. normal)` and `(Physical resistance check vs. lieutenant+)` (or `Mental`).
  - Automatic AND restricted to one rank: two lines `(Automatic)` and `(Normal rank)` (or `(Non-boss)`).

## 7. Weapon Hits & Multi-Hit Abilities

- Each distinct weapon strike gets its own `Physical damage` row so multi-hit talents show exact per-hand values (`Physical damage (main hand)`, `Physical damage (offhand)`, `Physical damage (shield)`).
- Hand qualifiers (`(main hand)`, `(offhand)`, `(shield)`) stay inline on `Physical damage` to identify the strike; hit modifiers (`(Critical hit)`, `(3x critical hit)`, `(Backstab)`, `(Maximized damage)`, `(+10 Attack)`, `(+2 Armor penetration)`) go on indented sub-lines beneath each strike they apply to.
- Attacker strike-roll bonuses (`Attack`, `Armor penetration`) MUST use `SpecBuilder::hit_prop` beneath the corresponding `weapon_hit` row — never top-level `b.prop(ATTACK, ...)` / `b.prop(ARMOR_PENETRATION, ...)` rows inside `Effects (Target)`, where they would read as stat buffs applied to the target.

## 8. Combos, Passive Synergies, & Secondary Phases

- Separate main effects from combo blocks, passive synergy blocks, or post-expiration phases with a blank line (`b.blank_line()`).
- Combo headers use `<Combo Name> (vs. <Status / Ability>)` or `<Combo Name> (w/ <Partner Ability>)` with indented sub-rows beneath (`Nightmare (vs. Sleeping)`, `Entropic Death (vs. Death Hex)`, `Shockwave (vs. Force Field)`, `Advanced Reanimation (w/ Spell Might)`).
- Passive synergies that modify another active ability group under that active ability's name (`b.skill_group(ability_id)`) with indented sub-rows beneath.

## 9. Formula Tooltips

- Formula tooltips appear only on interactive `Parchment` screens (never on floating `Dark` / `DarkWide` tooltips).
- Use full stat names (`(100 + Spellpower) x 0.4`, never `SP` or `HP`).
- Put clamp bounds on their own lines (`Min: 10`, `Max: 20`).
- Put a blank line (`\n\n`) between the mathematical formula and periodic tick or distance falloff notes (`(100 + Spellpower) x 0.3\n\nTicks every 5s`).
- Never use raw `<` or `>` characters that fail to render in Flash HTML without escaping; prefer prose like `20% Health or less`.

## 10. Color Semantics

- **Green** (`good`): beneficial changes to that section's recipient (`+Attack`, `-Fatigue`, `-Injuries`, `-Ranged aim speed`, `+Health`, `Immune`, `Threat  Cleared`, `-Damage taken`).
- **Red** (`bad`): detrimental changes to that section's recipient (`-Defense`, `+Fatigue`, `+Threat`, `+Ranged aim speed`, `+Damage taken`, `Blocked`). Note that `+Threat` is always colored red and always routed to `Effects (Self)` via `SpecBuilder::self_threat*` (shared by specs, `abi_base::threat_impact`, and generic script probes), and `Damage taken` always uses `SpecBuilder::damage_taken`.
- **Neutral** (`plain`): direct damage amounts, durations, radii, frequencies, status durations (`Stun  4s`), `Instant kill` thresholds/chances, and set tiers/ranks (`Weapon talent tier`, `Trap tier`, `Stealth rank`, `Max rank`).

## 11. Stat Breakdowns (`breakdown.rs`)

- Primary character-sheet tooltips render `<Stat> (<total>)` (colored green if boosted above base, red if penalized below base, default if unmodified), followed by a divider, the breakdown, and the original description below.
- Tier sort order is strictly: `Base` (0) -> `Attribute` (1, engine links) -> `Equipment` (2, equipped items with enchantments folded into indented `  Bonus` sub-lines) -> `Source` (3, passives, abilities, active effects, sets, injuries) -> `Other` (4, unexplained residual). Within each tier, rows sort descending by combined amount, breaking ties alphabetically.
- Dual-wielding character-sheet damage splits into `Damage (main hand) (<total>)` and `Damage (offhand) (<total>)`.
- Every `rules_core.ncs` effect handler that mutates `MODIFIER` directly via `UpdateCreatureProperty` (`1015` ModifyAttribute, `1016` Upkeep Mana/Stamina & Fatigue, `1020` Daze/Disorient, `1022` ModifyCritChance, `1026` Regeneration, `1027` Stun, `1033`/`1037` Sleep, `1068` Mabari Dominance) must be attributed to its source ability or status name so game mechanics never fall into `Other`.

## 12. Explicitly Allowed Deviations

The following patterns are intentional and permitted when the underlying mechanic requires them:

- **Stealth proximity activation values** (`Combat activation  No enemies within 30m`, `No Boss+ within 30m`, `No Elite Boss within 30m`): describes an enemy-proximity precondition for entering stealth in combat, not an ability's AoE radius.
- **Corpse-presence triggers** (`(Corpse within 5m)` on Awakening's One with Nature / Replenishment): describes a corpse-proximity trigger for a self-buff rather than an AoE targeting radius.
- **Self-resist trigger on Spell Shield** (`(On resisted spell)`): distinguishes resisting an incoming enemy spell from `(If resisted)` (when an enemy resists the caster's own spell).
- **Combo trigger status casing** (`(vs. Sleeping)`, `(vs. Frozen / Petrified)`): title-cased status conditions inside combo headers match DAO's combo terminology.
- **Per-rank numeric multipliers** (`(Boss: 10%)`, `(Elite Boss: 0)`, `vs. elite / boss  50% / 25%`): allowed when an ability applies distinct numeric scaling factors per enemy rank rather than a binary immunity.
- **Multi-jump labels** (`Electricity damage (initial)`, `Electricity damage (jump 1)` .. `(jump 3)`): allowed on Chain Lightning to distinguish diminishing per-jump values cleanly.
- **Weapon-hit hand qualifiers** (`Physical damage (main hand)`, `Physical damage (offhand)`, `Physical damage (shield)`): inline parens identify the weapon hand while crit/maximized qualifiers move to indented sub-lines.

## 13. Mod Compatibility & Dain's Fixes Isolation

- **Prefer automatic discovery over mod-specific checks**: Detailed Stats reads live merged GDAs (`abi_base`, `properties`, `passive_abilities`, `item_sets`, `itemprps`, `engineevents`) and probes the loaded `.ncs` scripts directly (including `EVENT_TYPE_ABILITY_CAST_IMPACT`, `EVENT_TYPE_ITEM_ONHIT` weapon coatings/poisons, `HasAbility` synergy flips, and multi-point target level/rank scaling). Specs should prefer `probed_mod` / `probed_mod_or_unprobed` / `probed_damage` / `emit_extra_probed_mods` / `emit_target_scaling` so modded scripts and balance packs work out of the box without hardcoding mod names.
- **Isolated Dain's Fixes hooks (`dains_fixes.rs`)**: Any compatibility check specific to **Dain's Fixes** (`m2da_dfopts.gda`, M2DA table `453_215_378`) MUST stay isolated inside `crates/paragon-core/src/gui/detailed_stats/dains_fixes.rs` and MUST only be added for tweaks implemented in non-cast engine event hooks (`EVENT_TYPE_COMMAND_PENDING`, `EVENT_TYPE_EQUIP`, `EVENT_TYPE_ATTACK_IMPACT`, `EVENT_TYPE_DAMAGED`) that a single-cast sandbox probe cannot observe directly. Every helper must return `false` / `0` cleanly when `m2da_dfopts` is absent:
  - `OPT_EVASION_NO_INTERRUPT` (`5`): hides Evasion's animation-interrupting dodge roll.
  - `OPT_TRUE_DISPLAY_DAMAGE` (`7`): suppresses the vanilla `"Weapon speed"` residual adjustment in character-sheet damage breakdowns when true damage or DPS display is enabled.
  - `OPT_DUAL_WEAPON_EXPERT_FIX` (`29`): replaces vanilla Dual-Weapon Expert's flat `7` / `5s` bleed with `7 + Level` over `Max(5, 2 + Level / 5)` (or fixed `5s` when mode `2`).
  - `OPT_CRUSHING_PRISON_BOSSES` (`64`): omits `(Non-boss)` on Crushing Prison's paralysis.
  - `OPT_DUAL_STRIKING_ANIM_SPEED` (`66`): shows Dual Striking's exact `Attack speed` penalty (`-33.3%`, or `-20%` with Dual-Weapon Mastery).

## 14. Automated Verification

- `crates/paragon-core/src/gui/detailed_stats/tests.rs` includes a style-compliance audit test (`detailed_stats_specs_comply_with_style_guide`) that evaluates every spec across all 7 waves and fails on section-order violations, forbidden abbreviations (`HP`, `MP`, `Crit`), `(Within Xm)` spatial prose, `Daze` instead of `Disorient`, `(On resist)`, title-cased `Regen`, or non-canonical rank labels (`Normal rank only`, `Normal rank or weaker`, `Normal or lower`, `Bosses immune`).
