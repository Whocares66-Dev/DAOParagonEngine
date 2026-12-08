//! A pass's render state (a `.sta`, DAOLib #295) as Bevy's pipeline settings: [`Draw`] is the one hashable key every
//! family's material holds (from `MaterialObject.state`) and [`apply`] the one place `specialize` sets it.
//!
//! The engine draws a pass under DefaultState.sta's values with the pass's named ones over them, restoring the defaults
//! for what the next state does not name (`MaterialState` and its manager, 0x004F93B0 to 0x004FC2C0; `ApplyState`
//! 0x004FBFF0 step 7), so a pass never inherits from the one before. Core reads that (`sta::Effective`; the shim gives
//! it as [`paragon_assets::RenderState`]); this maps the engine's own codes (`sta::DeviceValue`, 0x004F98B0, and `sta::SamplerValue`,
//! 0x004F9F10) to wgpu's. The engine takes the anisotropy level from its options (0x004F9EB8). Paragon requests
//! 16x when a pass selects TEXFILT_ANISOTROPIC.
//!
//! An alpha test is not a pipeline setting in wgpu: [`Draw::alpha_test`] reaches each shader's uniform instead.
//!
//! A texture's sampler is [`Sampler`]: the family states name most by `SamplerName` (3,339 of the install's 4,510
//! entries), which the shim places at the unit the pass's pixel shader binds the texture to (`TextureSampler`), and in
//! Bevy a sampler belongs to the `Image`, so the level's loader keys its pictures by it.

mod device;
mod pipeline;
mod sampler;

pub use device::{AlphaTest, Draw, FadeMode, draw};
pub use pipeline::apply;
pub(super) use pipeline::hdr_frame_shader_def;
pub use sampler::Sampler;
