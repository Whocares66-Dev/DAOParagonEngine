use super::target::{FigureTarget, PICTURE, SIZE};
use bevy::prelude::*;

/// `GUIPaperdoll::BindToMovie` 0x007BC600 asks `GuiMovie::BindRenderTargetImage` 0x0051A5D0 for a target of the
/// paperdoll's size (+0x2D4, +0x2D8, 0x007BC667): the texture given the movie's picture is made that size. Checked
/// on the descriptor, not on a device: a software adapter made on a test thread beside others crashed the test
/// binary.
#[test]
fn bind_render_target_image_0x0051a5d0_makes_the_paperdolls_target_its_size() {
    let size = FigureTarget::descriptor().size;
    assert_eq!((size.width, size.height), SIZE);
    assert_eq!(size.depth_or_array_layers, 1);
}

/// `GUIPaperdoll::BindToMovie` 0x007BC600 binds the movie's picture named `paperdoll` (the wide string at
/// 0x00AECC9C, pushed at 0x007BC659) as the render target.
#[test]
fn bind_to_movie_0x007bc600_binds_the_picture_named_paperdoll() {
    assert_eq!(PICTURE, "paperdoll");
}

/// `BindToMovie` 0x007BC600 with no movie gives `SetTextureHandle` 0x007BBF80 a null handle (0x007BC639,
/// 0x007BC640): what the paperdoll held is let go.
#[test]
fn bind_to_movie_0x007bc600_with_no_movie_clears_the_paperdolls_texture() {
    let target = FigureTarget::default();
    target.set_figure(Some(AssetId::<Image>::default()));
    target.set_figure(None);
    assert!(target.0.lock().unwrap().figure.is_none());
    assert!(target.0.lock().unwrap().texture.is_none());
}

/// `BindToMovie` 0x007BC600 with a movie hands `SetTextureHandle` 0x007BBF80 the new target (0x007BC695), which
/// replaces the one held before.
#[test]
fn bind_to_movie_0x007bc600_with_a_movie_replaces_the_held_texture() {
    let target = FigureTarget::default();
    let first = AssetId::<Image>::Uuid {
        uuid: bevy::asset::uuid::Uuid::from_u128(1),
    };
    let second = AssetId::<Image>::Uuid {
        uuid: bevy::asset::uuid::Uuid::from_u128(2),
    };
    target.set_figure(Some(first));
    target.set_figure(Some(second));
    assert_eq!(target.0.lock().unwrap().figure, Some(second));
}
