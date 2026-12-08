//! The engine's export tags (`GraphicsStructures::GetExportValueId` 0x0055D770) shared by
//! physics object nodes, animation controllers, and VFX emitters/lights.

pub const ROTATION: u32 = 0;
pub const TRANSLATION: u32 = 1;
/// The bounding box's lower corner (`MinBBox`: 0x0055D80C).
pub const MIN_BBOX: u32 = 2;
/// The bounding box's upper corner (`MaxBBox`: 0x0055D823).
pub const MAX_BBOX: u32 = 3;
pub const GOB_ROTATION: u32 = 4;
pub const GOB_TRANSLATION: u32 = 5;
pub const LIFE: u32 = 6;
pub const LIFE_RANGE: u32 = 7;
pub const BIRTH_RATE: u32 = 8;
pub const BIRTH_RATE_RANGE: u32 = 9;
pub const INITIAL_SPEED: u32 = 10;
pub const INITIAL_SPEED_RANGE: u32 = 11;
pub const ACCELERATION: u32 = 12;
pub const GRAVITY: u32 = 13;
pub const ROTATION_SPEED: u32 = 14;
pub const ROTATION_SPEED_RANGE: u32 = 15;
pub const SPAWN_SPREAD_X: u32 = 16;
pub const SPAWN_SPREAD_Y: u32 = 17;
pub const MOVEMENT_SPREAD_X: u32 = 18;
pub const MOVEMENT_SPREAD_Y: u32 = 19;
pub const MOVEMENT_DELAY: u32 = 20;
pub const SCALE_RANGE: u32 = 21;
pub const TARGET_ATTRACTION: u32 = 22;
pub const TARGET_RADIUS: u32 = 23;
pub const LIGHT_COLOUR: u32 = 24;
pub const LIGHT_RADIUS: u32 = 25;
/// The GOB's scale (`GOBScale`: 0x0055D7F5).
pub const GOB_SCALE: u32 = 26;
/// The node's own scale (node +0x110; `GetExportValue` 0x0055DBE0, DAOLib SCENE.md section 9).
pub const SCALE: u32 = 27;
pub const COLOUR_MULTIPLIER: u32 = 28;
pub const SCALE_X_MULTIPLIER: u32 = 29;
pub const SCALE_Y_MULTIPLIER: u32 = 30;
pub const ROTATIONAL_ACCELERATION: u32 = 31;
pub const WORLD_AXIS_ACCELERATION: u32 = 32;
pub const REMOTE_TINT: u32 = 0x21;
pub const REMOTE_FALLOFF: u32 = 0x22;
pub const REMOTE_ALPHA: u32 = 0x23;
/// A material's colour (`MaterialColor`: 0x0055DABE).
pub const MATERIAL_COLOUR: u32 = 36;
pub const SPLAT_COLOUR_MULTIPLIER: u32 = 37;

/// `GraphicsStructures::GetExportValueId` (0x0055D770): the tag an export's value name stands for, in any case; none
/// (the exe's -1, 0x0055DAD9) for a name it does not know. Each name is tried in the exe's order, its tag the
/// `MOV EAX` of its branch.
pub fn get_export_value_id(name: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 38] = [
        ("Rotation", ROTATION),                              // 0x0055D785
        ("Translation", TRANSLATION),                        // 0x0055D799
        ("Scale", SCALE),                                    // 0x0055D7B0
        ("GOBRotation", GOB_ROTATION),                       // 0x0055D7C7
        ("GOBTranslation", GOB_TRANSLATION),                 // 0x0055D7DE
        ("GOBScale", GOB_SCALE),                             // 0x0055D7F5
        ("MinBBox", MIN_BBOX),                               // 0x0055D80C
        ("MaxBBox", MAX_BBOX),                               // 0x0055D823
        ("Life", LIFE),                                      // 0x0055D83A
        ("LifeRange", LIFE_RANGE),                           // 0x0055D851
        ("Birthrate", BIRTH_RATE),                           // 0x0055D868
        ("BirthrateRange", BIRTH_RATE_RANGE),                // 0x0055D87F
        ("InitialSpeed", INITIAL_SPEED),                     // 0x0055D896
        ("InitialSpeedRange", INITIAL_SPEED_RANGE),          // 0x0055D8AD
        ("Acceleration", ACCELERATION),                      // 0x0055D8C4
        ("GravityMultiplier", GRAVITY),                      // 0x0055D8DB
        ("InitialRotationSpeed", ROTATION_SPEED),            // 0x0055D8F2
        ("InitialRotationSpeedRange", ROTATION_SPEED_RANGE), // 0x0055D909
        ("RotationalAcceleration", ROTATIONAL_ACCELERATION), // 0x0055D920
        ("SpawnSpreadX", SPAWN_SPREAD_X),                    // 0x0055D937
        ("SpawnSpreadY", SPAWN_SPREAD_Y),                    // 0x0055D94E
        ("MovementSpreadX", MOVEMENT_SPREAD_X),              // 0x0055D965
        ("MovementSpreadY", MOVEMENT_SPREAD_Y),              // 0x0055D97C
        ("InvMovementSpreadUpdateDelay", MOVEMENT_DELAY),    // 0x0055D993
        ("ScaleRange", SCALE_RANGE),                         // 0x0055D9AA
        ("TargetAttraction", TARGET_ATTRACTION),             // 0x0055D9C1
        ("TargetRadius", TARGET_RADIUS),                     // 0x0055D9D8
        ("AgeMapColorMultiplier", COLOUR_MULTIPLIER),        // 0x0055D9EF
        ("AgeMapScaleXMultiplier", SCALE_X_MULTIPLIER),      // 0x0055DA06
        ("AgeMapScaleYMultiplier", SCALE_Y_MULTIPLIER),      // 0x0055DA1D
        ("WorldAxisAcceleration", WORLD_AXIS_ACCELERATION),  // 0x0055DA34
        ("Color", LIGHT_COLOUR),                             // 0x0055DA4B
        ("Radius", LIGHT_RADIUS),                            // 0x0055DA62
        ("RemoteMaterialTintColor", REMOTE_TINT),            // 0x0055DA79
        ("RemoteMaterialFresnelFalloff", REMOTE_FALLOFF),    // 0x0055DA90
        ("RemoteMaterialAlpha", REMOTE_ALPHA),               // 0x0055DAA7
        ("MaterialColor", MATERIAL_COLOUR),                  // 0x0055DABE
        ("SplatColorMultiplier", SPLAT_COLOUR_MULTIPLIER),   // 0x0055DAD6: 0x26 - 1
    ];
    NAMES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|&(_, id)| id)
}
