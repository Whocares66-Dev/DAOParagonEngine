use crate::gff4::{self, Type};

// The fields' labels (DAOLib dev/gff4_fields.csv).
pub(super) const UINT16_LIST: u32 = 8;
pub(super) const VECTOR3_LIST: u32 = 16;
pub(super) const MMH_NAME: u32 = 6000;
pub(super) const MATERIAL_OBJECT: u32 = 6001;
pub(super) const MATERIAL_LIBRARY: u32 = 6002;
pub(super) const LIGHT_COLOUR: u32 = 6007;
pub(super) const LIGHT_RADIUS: u32 = 6008;
pub(super) const LIGHT_IS_STATIC: u32 = 6009;
pub(super) const BIRTH_RATE: u32 = 6011;
pub(super) const BIRTH_RATE_RANGE: u32 = 6012;
pub(super) const LIFE: u32 = 6013;
pub(super) const LIFE_RANGE: u32 = 6014;
pub(super) const SCALE_RANGE: u32 = 6015;
pub(super) const INITIAL_SPEED: u32 = 6016;
pub(super) const INITIAL_SPEED_RANGE: u32 = 6017;
pub(super) const ACCELERATION: u32 = 6018;
pub(super) const INITIAL_ROTATION_SPEED: u32 = 6019;
pub(super) const INITIAL_ROTATION_SPEED_RANGE: u32 = 6020;
pub(super) const ROTATIONAL_ACCELERATION: u32 = 6021;
pub(super) const INV_MOVEMENT_SPREAD_UPDATE_DELAY: u32 = 6022;
pub(super) const SPAWN_SPREAD_X: u32 = 6023;
pub(super) const SPAWN_SPREAD_Y: u32 = 6024;
pub(super) const MOVEMENT_SPREAD_X: u32 = 6025;
pub(super) const MOVEMENT_SPREAD_Y: u32 = 6026;
pub(super) const PER_METER: u32 = 6028;
pub(super) const WIND: u32 = 6030;
pub(super) const GRAVITY_MULTIPLIER: u32 = 6031;
pub(super) const FOLLOW_PATH: u32 = 6032;
pub(super) const LINK_TOGETHER: u32 = 6033;
pub(super) const ONLY_WHEN_VISIBLE: u32 = 6034;
pub(super) const COLLISIONS: u32 = 6035;
pub(super) const INHERIT_VELOCITY: u32 = 6036;
pub(super) const ORIENTATION_BEHAVIOR: u32 = 6037;
pub(super) const PARTICLE_INHERITANCE: u32 = 6038;
pub(super) const AGE_LIFE: u32 = 6040;
pub(super) const AGE_SCALE_X: u32 = 6041;
pub(super) const AGE_SCALE_Y: u32 = 6042;
pub(super) const AGE_COLOUR: u32 = 6043;
pub(super) const WITHIN_VOLUME: u32 = 6045;
pub(super) const INVERT_NORMALS: u32 = 6046;
pub(super) const BOX_MIN: u32 = 6054;
pub(super) const BOX_MAX: u32 = 6055;
pub(super) const DATA_IS_INDEX_STREAM: u32 = 6168;
pub(super) const FLIPBOOK_FPS: u32 = 6180;
pub(super) const FLIPBOOK_ROWS: u32 = 6181;
pub(super) const FLIPBOOK_COLUMNS: u32 = 6182;
pub(super) const FLIPBOOK_RANDOM_START: u32 = 6183;
pub(super) const TARGET_NAME: u32 = 6184;
pub(super) const TARGET_ATTRACTION: u32 = 6185;
pub(super) const TARGET_RADIUS: u32 = 6186;
pub(super) const TRACKS_TARGET: u32 = 6187;
pub(super) const KILL_WHEN_HIT: u32 = 6188;
pub(super) const FLIPBOOK_TYPE: u32 = 6189;
pub(super) const EMIT_TYPE: u32 = 6234;
pub(super) const PHYSICS_EMITTER: u32 = 6239;
pub(super) const PHYSICS_OBJECT_SPAWN: u32 = 6243;
pub(super) const ATTACHMENT_TYPE: u32 = 6246;
pub(super) const ATTACHMENT_NAME: u32 = 6247;
pub(super) const INTENSITY_VARIATION: u32 = 6249;
pub(super) const INTENSITY_PERIOD: u32 = 6250;
pub(super) const INTENSITY_PERIOD_DELTA: u32 = 6251;
pub(super) const TOTAL_EXPORTS: u32 = 6275;
pub(super) const AGE_COLOUR_MULTIPLIER: u32 = 6279;
pub(super) const AGE_SCALE_X_MULTIPLIER: u32 = 6280;
pub(super) const AGE_SCALE_Y_MULTIPLIER: u32 = 6281;
pub(super) const BOUNCINESS: u32 = 6282;
pub(super) const FRICTION: u32 = 6283;
pub(super) const MESH_PARTICLE_MODEL: u32 = 6284;
pub(super) const VOLUME_TYPE: u32 = 6285;
pub(super) const VOLUME_RADIUS: u32 = 6286;
pub(super) const CYLINDER_LENGTH: u32 = 6287;
pub(super) const CYLINDER_AXIS: u32 = 6288;
pub(super) const VOLUME_BOX_MIN: u32 = 6289;
pub(super) const VOLUME_BOX_MAX: u32 = 6290;
pub(super) const NORMALS_AS_DIRECTION: u32 = 6291;
pub(super) const WORLD_AXIS_ACCELERATION: u32 = 6294;
pub(super) const AFFECT_DOMAIN: u32 = 6296;
pub(super) const VERTEX_FORMAT: u32 = 6297;
pub(super) const OBJECT_SPACE_ACCELERATION: u32 = 6298;
pub(super) const INITIAL_ROTATION: u32 = 6299;
pub(super) const INITIAL_ROTATION_RANGE: u32 = 6300;
pub(super) const MESH_UP_AXIS: u32 = 6302;
pub(super) const MESH_ROLL_AXIS: u32 = 6303;
pub(super) const UV_DISTRIBUTION_SIZE: u32 = 6308;
pub(super) const IGNORE_DISTORTION: u32 = 6309;
pub(super) const SPLAT_WIDTH: u32 = 6310;
pub(super) const SPLAT_HEIGHT: u32 = 6311;
pub(super) const SPLAT_SAMPLES_WIDTH: u32 = 6312;
pub(super) const SPLAT_SAMPLES_HEIGHT: u32 = 6313;
pub(super) const SPLAT_ORIENTATION_RANGE: u32 = 6314;
pub(super) const SPLAT_LIFE: u32 = 6315;
pub(super) const SPLAT_FLIPBOOK_TYPE: u32 = 6316;
pub(super) const SPLAT_FLIPBOOK_FPS: u32 = 6317;
pub(super) const SPLAT_FLIPBOOK_ROWS: u32 = 6318;
pub(super) const SPLAT_FLIPBOOK_COLUMNS: u32 = 6319;
pub(super) const SPLAT_FLIPBOOK_RANDOM_START: u32 = 6320;
pub(super) const CAN_SPLAT: u32 = 6321;
pub(super) const LOD: u32 = 6323;
pub(super) const SPLAT_MATERIAL: u32 = 6324;
pub(super) const USER_PARAM_NAME: u32 = 6325;
pub(super) const REMOTE_DECAL: u32 = 6327;
pub(super) const REMOTE_FRESNEL_FALLOFF: u32 = 6328;
pub(super) const REMOTE_INVERT_FRESNEL: u32 = 6329;
pub(super) const REMOTE_ALPHA: u32 = 6331;
pub(super) const REMOTE_TINT: u32 = 6332;
pub(super) const PRESIMULATE_TIME: u32 = 6333;
pub(super) const CAN_BE_OCCLUDED: u32 = 6339;
pub(super) const VARIATION_TINT: u32 = 6340;
pub(super) const SPLAT_HOLD_LAST_FRAME: u32 = 6341;
pub(super) const SPAWN_ON_SURFACE: u32 = 6342;
pub(super) const NORMAL_FOR_VELOCITY: u32 = 6343;
pub(super) const SPLAT_COLOUR_MULTIPLIER: u32 = 6344;
pub(super) const LIGHT_VERSION: u32 = 6345;
pub(super) const CHILDREN: u32 = 6999;

/// The value held in a [`Raw`] field.
#[derive(Clone, Debug, PartialEq)]
pub enum RawValue {
    /// A whole number (or a talk-table string's strref).
    Int(i64),
    /// The floats of a float, double (cast to f32), or vector/matrix field.
    Floats(Vec<f32>),
    Text(String),
}

/// A field as the file has it, kept for what the typed members do not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub label: u32,
    pub kind: Type,
    pub value: RawValue,
}

pub(super) fn f(from: &gff4::Struct<'_>, label: u32, otherwise: f32) -> f32 {
    from.f32(label).unwrap_or(otherwise)
}

pub(super) fn u8_of(from: &gff4::Struct<'_>, label: u32) -> u8 {
    from.u8(label).unwrap_or(0)
}

pub(super) fn flag(from: &gff4::Struct<'_>, label: u32) -> bool {
    u8_of(from, label) != 0
}

pub(super) fn u32_of(from: &gff4::Struct<'_>, label: u32) -> u32 {
    from.u32(label).unwrap_or(0)
}

pub(super) fn text(from: &gff4::Struct<'_>, label: u32) -> String {
    from.string(label).unwrap_or_default()
}

pub(super) fn floats_or<const N: usize>(from: &gff4::Struct<'_>, label: u32, otherwise: [f32; N]) -> [f32; N] {
    let mut out = otherwise;
    if let Some(read) = from.floats(label) {
        for (o, v) in out.iter_mut().zip(read.iter()) {
            *o = *v;
        }
    }
    out
}

fn raw_of(from: &gff4::Struct<'_>, field: &gff4::Field) -> Option<Raw> {
    let kind = Type::of(field.kind)?;
    let value = match kind {
        Type::U8 => RawValue::Int(i64::from(from.u8(field.label)?)),
        Type::S8 => RawValue::Int(i64::from(from.i8(field.label)?)),
        Type::U16 => RawValue::Int(i64::from(from.u16(field.label)?)),
        Type::S16 => RawValue::Int(i64::from(from.i16(field.label)?)),
        Type::U32 => RawValue::Int(i64::from(from.u32(field.label)?)),
        Type::S32 => RawValue::Int(i64::from(from.i32(field.label)?)),
        Type::U64 => RawValue::Int(from.u64(field.label)? as i64),
        Type::S64 => RawValue::Int(from.i64(field.label)?),
        Type::F64 => RawValue::Floats(vec![from.f64(field.label)? as f32]),
        Type::String => RawValue::Text(from.string(field.label)?),
        Type::TlkString => RawValue::Int(i64::from(from.tlk(field.label)?.strref)),
        Type::F32 | Type::Vector3 | Type::Vector4 | Type::Quaternion | Type::Color | Type::Matrix => {
            let floats = from.floats(field.label)?;
            if floats.is_empty() {
                return None;
            }
            RawValue::Floats(floats.to_vec())
        }
    };
    Some(Raw {
        label: field.label,
        kind,
        value,
    })
}

pub(super) fn fields_of(from: &gff4::Struct<'_>) -> Vec<Raw> {
    let mut out = Vec::new();
    for field in from.fields() {
        if (field.flags & (gff4::LIST | gff4::STRUCT)) != 0 || field.kind == gff4::GENERIC {
            continue;
        }
        if let Some(raw) = raw_of(from, field) {
            out.push(raw);
        }
    }
    out
}
