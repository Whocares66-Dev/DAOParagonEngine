//! What an effect's file says, as the renderer's builder reads it: an effect's layer, its detail floor and its
//! availability, its float and vector parameters with their file values, the effects it requires, its targets and the
//! steps of its end-of-frame stage. The rest of the area takes an effect as this [`Program`]; reading the install's
//! `<name>.ffx.xml` and compiling it is the host's ([`EffectFiles`]).
//!
//! The attribute rules here are the builder's (`FBEffectBuilderXML2` and each resource's `SetAttribute`): a target's
//! size and flags (`FBRenderTargetResource::ParseAttribute` 0x00461640, `ParseSize` 0x0045DA20), a float's default
//! clamped by a range written before it (`FBFloat32Resource::SetAttribute` 0x0045DDE0), an engine value's word
//! (`FBEclipseResource::SetAttribute` 0x0045DF70), and the float a material's usage provides (`ProvideFloatParameter`
//! 0x004F88C0). They are the renderer's grammar, not the game's rules: the game's side starts at [`Program`].

mod parameters;
mod program;
mod target;

pub use parameters::{
    FloatParameter, RANGE_LEAST, Runtime, USAGE_APPLICATION_TIME, USAGE_FLIPBOOK_COORD, USAGE_FOCAL_PLANE,
    USAGE_FRAME_EFFECT_FLOAT, USAGE_FRAME_TIME, engine_value, fb_eclipse_resource_set_attribute, float_default,
    provide_float_parameter, runtime_of, scan_f32,
};
pub use program::{Draw, EffectFiles, FloatResource, Program, Source, Step, Surface, TargetSize, Texture, loaded};
pub use target::{
    DEPTH_FORMAT, DEPTH_FORMAT_D24X8, DEPTH_FORMAT_DEFAULT, FORMAT_DEFAULT, RenderTarget, TARGET_AUTOCLEAR,
    TARGET_BACKBUFFER_DEPTH, TARGET_BACKBUFFER_HEIGHT, TARGET_BACKBUFFER_WIDTH, TARGET_DEPTH, TARGET_FORMAT,
    TARGET_SHARED, clear_color_channels, parse_size, set_clear_color,
};
