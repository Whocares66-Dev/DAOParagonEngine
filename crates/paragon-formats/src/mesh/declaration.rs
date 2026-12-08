use super::{Format, Usage};

impl Usage {
    /// The usage a declarator's number names; none for a number Direct3D 9 has no usage of (the end marker's).
    pub fn of(raw: i64) -> Option<Self> {
        Some(match raw {
            0 => Self::Position,
            1 => Self::BlendWeight,
            2 => Self::BlendIndices,
            3 => Self::Normal,
            4 => Self::PointSize,
            5 => Self::TexCoord,
            6 => Self::Tangent,
            7 => Self::Binormal,
            8 => Self::TessFactor,
            9 => Self::PositionT,
            10 => Self::Color,
            11 => Self::Fog,
            12 => Self::Depth,
            13 => Self::Sample,
            _ => return None,
        })
    }
}

impl Format {
    /// The format a declarator's number names; none for a number Direct3D 9 has no type of (the end marker's).
    pub fn of(raw: i64) -> Option<Self> {
        Some(match raw {
            0 => Self::Float1,
            1 => Self::Float2,
            2 => Self::Float3,
            3 => Self::Float4,
            4 => Self::D3DColor,
            5 => Self::UByte4,
            6 => Self::Short2,
            7 => Self::Short4,
            8 => Self::UByte4N,
            9 => Self::Short2N,
            10 => Self::Short4N,
            11 => Self::UShort2N,
            12 => Self::UShort4N,
            13 => Self::UDec3,
            14 => Self::Dec3N,
            15 => Self::Float16x2,
            16 => Self::Float16x4,
            _ => return None,
        })
    }

    /// The bytes an element of the format takes.
    pub fn size(self) -> usize {
        match self {
            Self::Float1
            | Self::D3DColor
            | Self::UByte4
            | Self::UByte4N
            | Self::Short2
            | Self::Short2N
            | Self::UShort2N
            | Self::UDec3
            | Self::Dec3N
            | Self::Float16x2 => 4,
            Self::Float2 | Self::Short4 | Self::Short4N | Self::UShort4N | Self::Float16x4 => 8,
            Self::Float3 => 12,
            Self::Float4 => 16,
        }
    }

    /// The components an element of the format holds.
    pub fn components(self) -> usize {
        match self {
            Self::Float1 => 1,
            Self::Float2 | Self::Short2 | Self::Short2N | Self::UShort2N | Self::Float16x2 => 2,
            Self::Float3 | Self::UDec3 | Self::Dec3N => 3,
            _ => 4,
        }
    }
}
