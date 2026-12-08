use super::{Chunk, Element, Format, Usage};
use crate::bytes;

/// The index format that makes a chunk's indices 32-bit; any other is 16-bit.
const INDEX_FORMAT_32: u32 = 1;

/// A half float widened to a float, exactly: a subnormal half is its fraction times 2^-24, an exponent of 31 an
/// infinity or a NaN.
pub fn half(bits: u16) -> f32 {
    /// A subnormal half's step, 2^-24.
    const SUBNORMAL_STEP: f32 = 1.0 / 16_777_216.0;
    /// The difference of a float's exponent bias (127) and a half's (15).
    const BIAS_DIFFERENCE: u32 = 127 - 15;
    let sign = u32::from(bits >> 15);
    let exponent = u32::from((bits >> 10) & 0x1F);
    let fraction = u32::from(bits & 0x3FF);
    let value = match exponent {
        0 => fraction as f32 * SUBNORMAL_STEP,
        31 if fraction == 0 => f32::INFINITY,
        31 => f32::NAN,
        _ => f32::from_bits(((exponent + BIAS_DIFFERENCE) << 23) | (fraction << 13)),
    };
    if sign != 0 { -value } else { value }
}

/// One component of an element of a vertex, as a float, normalised where the format is. The element lies in the
/// vertex ([`Chunk::floats`] checks it), so a read past it gives 0 only on bytes the check let through.
fn component(vertex: &[u8], at: usize, format: Format, i: usize) -> f32 {
    /// The bytes of a `D3DCOLOR` holding red, green, blue and alpha, in that order.
    const COLOUR_BYTE: [usize; 4] = [2, 1, 0, 3];
    let what = "a vertex element";
    let byte = |k: usize| bytes::u8_at(vertex, at + k, what).unwrap_or(0);
    let short = |k: usize| bytes::i16_at(vertex, at + k * 2, what).unwrap_or(0);
    let ushort = |k: usize| bytes::u16_at(vertex, at + k * 2, what).unwrap_or(0);
    match format {
        Format::Float1 | Format::Float2 | Format::Float3 | Format::Float4 => {
            bytes::f32_at(vertex, at + i * 4, what).unwrap_or(0.0)
        }
        Format::Float16x2 | Format::Float16x4 => half(ushort(i)),
        Format::UByte4 => f32::from(byte(i)),
        Format::UByte4N => f32::from(byte(i)) / 255.0,
        Format::D3DColor => f32::from(byte(COLOUR_BYTE[i & 3])) / 255.0,
        Format::Short2 | Format::Short4 => f32::from(short(i)),
        Format::Short2N | Format::Short4N => (f32::from(short(i)) / 32767.0).max(-1.0),
        Format::UShort2N | Format::UShort4N => f32::from(ushort(i)) / 65535.0,
        Format::UDec3 | Format::Dec3N => {
            let word = bytes::u32_at(vertex, at, what).unwrap_or(0);
            let bits = (word >> (10 * i)) & 0x3FF;
            if format == Format::UDec3 {
                bits as f32
            } else {
                let value = if bits >= 512 { bits as i32 - 1024 } else { bits as i32 };
                (value as f32 / 511.0).max(-1.0)
            }
        }
    }
}

impl Chunk {
    /// The element of a usage and usage index: the first the declaration has. None for none.
    pub fn find(&self, usage: Usage, usage_index: u8) -> Option<&Element> {
        self.declaration
            .iter()
            .find(|e| e.usage == usage && e.usage_index == usage_index)
    }

    /// The bytes of one index: 4 for the 32-bit format, else 2.
    pub fn index_size(&self) -> usize {
        if self.index_format == INDEX_FORMAT_32 { 4 } else { 2 }
    }

    /// An element's value for each vertex as four floats, the components its format lacks filled as Direct3D fills
    /// them, (0, 0, 0, 1): a normalised format scaled to [0, 1] or [-1, 1] (a signed one clamped at -1), a
    /// `D3DCOLOR` as red, green, blue, alpha, a half float widened. None where the element does not lie in the
    /// vertex, or the vertex has no size.
    pub fn floats(&self, element: &Element) -> Option<Vec<[f32; 4]>> {
        let size = self.vertex_size as usize;
        if size == 0 || element.offset as usize + element.format.size() > size {
            return None;
        }
        let components = element.format.components();
        Some(
            self.vertices
                .chunks_exact(size)
                .map(|vertex| {
                    let mut value = [0.0, 0.0, 0.0, 1.0];
                    for (i, slot) in value.iter_mut().enumerate().take(components) {
                        *slot = component(vertex, element.offset as usize, element.format, i);
                    }
                    value
                })
                .collect(),
        )
    }

    /// A Short2 or Short4 element for each vertex as four integers, the rest 0: the blend indices, each an index into
    /// the mesh node's bones used. None for another format, or an element that does not lie in the vertex.
    pub fn shorts(&self, element: &Element) -> Option<Vec<[i16; 4]>> {
        if !matches!(element.format, Format::Short2 | Format::Short4) {
            return None;
        }
        let size = self.vertex_size as usize;
        let components = element.format.components();
        if size == 0 || element.offset as usize + components * 2 > size {
            return None;
        }
        Some(
            self.vertices
                .chunks_exact(size)
                .map(|vertex| {
                    let mut value = [0; 4];
                    for (i, slot) in value.iter_mut().enumerate().take(components) {
                        let at = element.offset as usize + i * 2;
                        *slot = bytes::i16_at(vertex, at, "a blend index").unwrap_or(0);
                    }
                    value
                })
                .collect(),
        )
    }

    /// The chunk's indices into its own vertices: each the file's, 16- or 32-bit, with the base vertex added (as a
    /// 32-bit sum, which wraps as the C++ reader's does).
    pub fn indices(&self) -> Vec<u32> {
        let base = self.base_vertex;
        if self.index_size() == 4 {
            self.indices
                .as_chunks::<4>()
                .0
                .iter()
                .map(|i| u32::from_le_bytes(*i).wrapping_add(base))
                .collect()
        } else {
            self.indices
                .as_chunks::<2>()
                .0
                .iter()
                .map(|i| u32::from(u16::from_le_bytes(*i)).wrapping_add(base))
                .collect()
        }
    }
}
