use crate::tags;

pub type Vector4 = [f32; 4];
pub type Matrix = [f32; 16];

const ZERO: Vector4 = [0.0; 4];
pub(super) const DEFAULT_MIN: &str = "-10000";
pub(super) const DEFAULT_MAX: &str = "10000";
const IDENTITY: Matrix = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

/// What a parameter holds, as the engine makes it from `Type` and `Size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A `Type` the engine makes nothing of; the reader leaves such a parameter out of a pass.
    Unknown,
    Texture,
    Float,
    Vector4,
    /// A `Vector4f` or `Vector4fArray` with a `Size` over 1.
    Vector4Array,
    Matrix,
}

/// A parameter of a pass or a parameter set, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    /// An `InternalParameter`, which the engine fills (a matrix, a shadow map).
    pub internal: bool,
    /// A copy of one a `ParameterSetRef` took from its set.
    pub from_set: bool,
    /// `"Texture"`, `"Float"`, `"Vector4f"`, `"Vector4fArray"`, `"Matrix4x4f"`, ...
    pub param_type: String,
    /// `"mml_vFalloffParams"`
    pub name: String,
    /// A texture's `SamplerName`; empty where none.
    pub sampler: String,
    /// `"0.65 10.0 1.5 1.5"`, `"Default_Missing"`
    pub default_value: Option<String>,
    /// An internal parameter's usage: `"ModelViewProjectionTrans"`.
    pub usage: String,
    /// A texture's sampler stage, where given.
    pub stage: String,
    /// An array's size, where given.
    pub size: String,
    /// A `Float`'s lowest value, `"-10000"` when not written.
    pub min: String,
    /// A `Float`'s highest value, `"10000"` when not written.
    pub max: String,
}

impl Default for Parameter {
    fn default() -> Self {
        Self {
            internal: false,
            from_set: false,
            param_type: String::new(),
            name: String::new(),
            sampler: String::new(),
            default_value: None,
            usage: String::new(),
            stage: String::new(),
            size: String::new(),
            min: DEFAULT_MIN.to_owned(),
            max: DEFAULT_MAX.to_owned(),
        }
    }
}

impl Parameter {
    /// Returns what `Type` and `Size` make of it: `Vector4f` is an array when its `Size` is over 1.
    /// Meant for a plain parameter; an internal parameter's `Color4f` and `InternalDataReference` are [`Kind::Unknown`].
    pub fn kind_of(&self) -> Kind {
        if self.param_type.eq_ignore_ascii_case("Texture") {
            return Kind::Texture;
        }
        if self.param_type.eq_ignore_ascii_case("Float") {
            return Kind::Float;
        }
        if self.param_type.eq_ignore_ascii_case("Vector4f") || self.param_type.eq_ignore_ascii_case("Vector4fArray") {
            return if self.count() > 1 {
                Kind::Vector4Array
            } else {
                Kind::Vector4
            };
        }
        if self.param_type.eq_ignore_ascii_case("Matrix4x4f") {
            Kind::Matrix
        } else {
            Kind::Unknown
        }
    }

    /// Returns the sampler stage if one is written and is not `0xFFFF` (unassigned); the engine then finds a texture's
    /// stage by its `SamplerName` in the pixel shader.
    pub fn stage_number(&self) -> Option<i32> {
        if self.stage.is_empty() {
            return None;
        }
        let word = (leading_integer(&self.stage) & 0xFFFF) as i32;
        (word != 0xFFFF).then_some(word)
    }

    /// Returns `Size`, `1` where not written.
    pub fn count(&self) -> i32 {
        if self.size.is_empty() {
            1
        } else {
            leading_integer(&self.size) as i32
        }
    }

    /// Returns whether the engine takes the parameter as usable: it has a name, and a `Float` lies in `[Min, Max]`.
    /// A pass with one that is not is invalid.
    pub fn valid(&self) -> bool {
        if self.name.is_empty() {
            return false;
        }
        if self.kind_of() != Kind::Float {
            return true;
        }
        let value = self.float_value();
        leading_float(&self.min) <= value && value <= leading_float(&self.max)
    }

    /// Returns a `Float`'s `Default` as a number, `0.0` where it has none.
    pub fn float_value(&self) -> f32 {
        leading_float(self.default_value.as_deref().unwrap_or(""))
    }

    /// Returns the groups of four numbers of a `Default`, one more all zero for white space after the last number, and
    /// a group cut short with zeros after it.
    pub fn vector4_groups(&self) -> Vec<Vector4> {
        self.default_vector4s().collect()
    }

    fn default_vector4s(&self) -> impl Iterator<Item = Vector4> {
        let text = self.default_value.as_deref().unwrap_or("");
        let mut at = 0;
        std::iter::from_fn(move || {
            if at == text.len() {
                return None;
            }
            let mut group = ZERO;
            for component in &mut group {
                if !read_float(text, &mut at, component) || at == text.len() {
                    at = text.len();
                    break;
                }
            }
            Some(group)
        })
    }

    /// Returns a `Matrix4x4f`'s `Default`, 16 numbers in file order; `None` where it has none.
    pub fn matrix_default(&self) -> Option<Matrix> {
        let text = self.default_value.as_deref()?;
        if text.is_empty() {
            return None;
        }
        let mut matrix = [0.0; 16];
        let mut at = 0;
        for element in &mut matrix {
            if !read_float(text, &mut at, element) {
                break;
            }
        }
        Some(matrix)
    }

    /// Returns the value a `Vector4f` has with no override: the `Default`'s one group, else zeros.
    pub fn vector4_value(&self) -> Vector4 {
        let mut groups = self.default_vector4s();
        let first = groups.next().unwrap_or(ZERO);
        if groups.next().is_none() { first } else { ZERO }
    }

    /// Returns the value a `Vector4fArray` has with no override: `count()` groups of the `Default`, or `count()` zeros
    /// where it has fewer.
    pub fn vector4_array_value(&self) -> Vec<Vector4> {
        let wanted = self.count().max(0) as usize;
        let mut groups: Vec<_> = self.default_vector4s().take(wanted).collect();
        if groups.len() < wanted {
            groups.clear();
            groups.resize(wanted, ZERO);
        }
        groups
    }

    /// Returns the value a `Matrix4x4f` has with no override: its `Default`, else the identity.
    pub fn matrix_value(&self) -> Matrix {
        self.matrix_default().unwrap_or(IDENTITY)
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r')
}

/// Reads a number from `at` as a wide stream's `>> float` does, white space skipped first, and moves `at` past it;
/// `false` (and `at` left unchanged) where no number starts there.
fn read_float(text: &str, at: &mut usize, out: &mut f32) -> bool {
    let b = text.as_bytes();
    let mut p = *at;
    while p < b.len() && is_space(b[p]) {
        p += 1;
    }
    let mut negative = false;
    if p < b.len() && (b[p] == b'+' || b[p] == b'-') {
        negative = b[p] == b'-';
        p += 1;
    }
    if p >= b.len() || (b[p] != b'.' && !b[p].is_ascii_digit()) {
        return false;
    }
    let Some((value, len)) = tags::from_chars(&text[p..]) else {
        return false;
    };
    *out = if negative { -value } else { value };
    *at = p + len;
    true
}

fn leading_float(text: &str) -> f32 {
    let mut at = 0;
    let mut value = 0.0;
    if read_float(text, &mut at, &mut value) {
        value
    } else {
        0.0
    }
}

/// The leading whole number of a string as `from_chars` / `wcstol` reads it, `0` where it has none.
pub(super) fn leading_integer(text: &str) -> i64 {
    let b = text.as_bytes();
    let mut p = 0;
    while p < b.len() && is_space(b[p]) {
        p += 1;
    }
    let mut negative = false;
    if p < b.len() && (b[p] == b'+' || b[p] == b'-') {
        negative = b[p] == b'-';
        p += 1;
    }
    let start = p;
    while p < b.len() && b[p].is_ascii_digit() {
        p += 1;
    }
    if p == start {
        return 0;
    }
    let value: i64 = text[start..p].parse().unwrap_or(0);
    if negative { -value } else { value }
}
