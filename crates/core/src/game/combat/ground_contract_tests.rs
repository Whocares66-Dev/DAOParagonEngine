//! The ground page's requirements (combat's second page: the melee rings and the area-of-effect object, as the exe has
//! them, GOG 1.05), each the description of the one test that checks it, a file a mechanism under
//! `ground_contract_tests/`. A test changes the ground as its callers do (a melee approach's or a swing's claim, the
//! target's refresh in its update, a command's end, a model's build, a script's ring reads; an effect's apply, a
//! creature's move, jump or placement, the object's update, removal and load) and reads the place, the list or the
//! event a command, a script or a save is given. The approach ending -5 with no place and the shared end's release are
//! also asked through a whole attack (`rings/approach.rs`, `rings/release.rs`).
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. A test that states Paragon's own side of an item of the open list begins "Open item N:".
//!
//! # Components
//!
//! The subject of every sentence is one of these, the module that holds the rule:
//!
//! - the melee ring: `MeleeRing` and `MeleeRings` (0x007CBF30, 0x007CCC00), the places, the claim, the stand point;
//! - the creature: `CCCreature`'s ring functions (the build 0x006AC2A0, the centres 0x006A3060, the refresh 0x006AC510,
//!   the strike point 0x006A4EA0, the release 0x006A3610) and its region list (`UpdateTriggerSet` 0x006AE100);
//! - the area effect: `CCAreaOfEffectObject` (0x007E5F10), its placement, scan, update, end, save and load;
//! - the effects manager: the type-5 effect's apply and removal (0x007A0230, 0x007A0520);
//! - the script command: the script commands that read the ground (GetMeleeRingPosition 0x0066CAC0,
//!   GetCreaturesInMeleeRing 0x006712F0, IsInAOE, GetCreaturesInAOE 0x00672CC0);
//! - the object: `CCObject`'s strike point for an object that is no creature or placeable (0x0069A090);
//! - the melee approach: `CSSubActionHandler::ApproachMelee` (0x007AA560), its walk's band, arrival and standing rule
//!   (`MoveUpdate` 0x007A9130) and `InMeleeReach` (0x006A3D00).
//!
//! Lodged here until their own areas' rollouts take them: the melee approach's requirements (`rings/approach.rs`, the
//! commands' sub-actions), and in `aoe/regions.rs` the creature's own removal from its area (its barks, its path, its
//! root motion; `CCCreature::RemoveFromArea` 0x006B6E60) and the triggers' side of the region list (`CCTrigger`).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! The melee rings:
//!
//! 1. A meleering table missing before a present one: `CreateMeleeRings` (0x006AC2A0) skips a table the install
//!    lacks (0x006AC409) but fills ring N by `MeleeRings::At(N)` (0x006AC489), leaving a never-built ring at the
//!    skipped index (0x007CCC30: no places, radius 0), which `NearestUsableRing` (0x007CC1A0) takes as usable;
//!    Paragon packs the rings in the order their tables are found (`melee_ring.rs` `ring_datas`). The game's own
//!    tables have no such gap. Settled by the add-ins' meleering tables checked for a gap.
//! 2. A creature whose model was never built: in the exe its ring vector is empty, a claim on it fails and
//!    GetMeleeRingPosition answers (0, 0, 0) (0x0066CAC0), as Paragon's play does; the tests build the rings at the
//!    first ask (`build_if_never_built`, a test build's alone), and every ring fixture relies on that build standing for
//!    the model's (every creature in play is built at its load, `OnModelLoaded` 0x006C04C0).
//! 3. How many attackers a ring of 40 places holds from one side: the run-and-margin rule applied in turn from each
//!    attacker's bearing; a requirement wants the count worked out for named bearings, or measured in the running game.
//! 4. The claim's 41st candidate: `MeleeRing::Claim` counts to 41 (0x007CC453 `JBE`), the 41st try being the 40th's
//!    place, which has just failed; Paragon stops at 40 (`Ring::find_place`). No answer differs.
//! 5. The swing's ring claim fits its stand point with the radius its caller passes (0.0 from the swing), where the exe
//!    fits it with the attacker's own personal space on every claim (`MeleeRingSpot` 0x006A8EE0, slot 39 at
//!    0x006A8F47, down to `PointFits` 0x007CB0E0); the ground page's part 7, first gap.
//!
//! The area-of-effect object:
//!
//! 6. After a load an area effect's script hears ENTER for every creature standing in it: `restore_aoe` (the app's
//!    save/savegame.rs) puts the object back without the placement's scan and the per-frame poll (`creatures_moved`)
//!    queues ENTER for each; in the exe the scan lists them silently while the area's loaded-from-save word is set,
//!    cleared by a game load after the party is placed (0x006C82BC) and by a transition before (0x006C8DFC). To be
//!    played in the running game before it is changed.
//! 7. The owner's link after a load: the exe restores it inside the effect's apply (0x007A0230's second branch) and
//!    `RestoreState` 0x007E6410 lists the object on its owner; Paragon finds it from the object's own update
//!    (`attach_loaded`). `load.rs` asks Paragon's timing (at the next update); which of the exe's two steps comes first
//!    is open.
//! 8. Closed: an owned area effect whose shape does not hold its owner is entered again by the creature's diff, the
//!    reattach's gather made first and each attached one appended (`carry_attached`, 0x006B3070).
//! 9. A walk's region diff: Paragon's per-frame poll (`creatures_moved`) queues a walk's ENTER or EXIT at the next
//!    update; in the exe a walk's step is a position set, which queues it inside that step (`UpdateTriggerSet`
//!    0x006AE100). `regions.rs` states it at the update's granularity, where both agree; the exact step is open until
//!    the poll is gone.
//! 10. The destroy event is taken in the object's own update (`take_due`), so an object whose update is held is not
//!     ended; in the exe it is `AIMaster`'s event (0x00696A60). `end.rs` asks "at the next update" with no hold.
//! 11. The swept test's point is the creature's position plus the centre left (0x007E5B29 to 0x007E5B56), so a sphere
//!     moved far from the origin misses what it passed; whether the game shows that in play is for the running game.
//! 12. A creature placed in another area places its attached area effects there first (0x006B6BC0): asked through
//!     `carry_attached`, the host's call; the creature's add to an area calling it inside is the app's.
//! 13. `update_area_of_effect`'s doc says it leaves out the re-placing at the owner after a load, while
//!     `place_at_owner` beside it does it: a stale doc line of production code, left alone.

mod aoe;
mod rings;
