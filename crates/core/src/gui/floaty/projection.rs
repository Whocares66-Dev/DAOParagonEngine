use crate::gui::tree::Tree;
use crate::math::Vec3;

/// Where the line from `from` to `to` first crosses one of the view's side planes, nearest `from`
/// (`CCObject::GetOffscreenIndicatorPosition` 0x006960C0: each plane's `Math::Plane::IntersectSegment` 0x004D4300 with
/// its clamp on, the hit kept where its `DistanceSquared` from `from` is below the least so far); none where it crosses
/// none. A plane is a normal and a distance: n.p + d = 0.
///
/// `IntersectSegment`: the segment's direction against the normal; a dot of exactly 0 crosses nowhere (the compare at
/// the function's head); else the crossing is at -(n.from + d) / dot along the segment, and with the clamp on one
/// outside the segment's ends is none.
pub fn edge_crossing(from: Vec3, to: Vec3, planes: &[(Vec3, f32)]) -> Option<Vec3> {
    let along = to - from;
    let mut nearest: Option<(f32, Vec3)> = None;
    for &(n, d) in planes {
        let towards = n.dot(along);
        if towards == 0.0 {
            continue;
        }
        let t = -(n.dot(from) + d) / towards;
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let hit = from + along * t;
        let distance = from.distance_squared(hit);
        if nearest.is_none_or(|(least, _)| distance < least) {
            nearest = Some((distance, hit));
        }
    }
    nearest.map(|(_, hit)| hit)
}

/// `GUI.UpdateFloatyLayerStageSize <width> <height>`, the movie's own message (FloatyLayer.as `StartScene`, its
/// layout's update): the stage the layer's places are scaled to (`HandleMessage_UpdateFloatyLayerStageSizeMessage`
/// 0x00606840).
pub fn stage_size(tree: &mut Tree, message: &str) {
    let mut p = message.split_whitespace();
    if p.next() != Some("GUI.UpdateFloatyLayerStageSize") {
        return;
    }
    let (Some(w), Some(h)) = (
        p.next().and_then(|v| v.parse::<f32>().ok()),
        p.next().and_then(|v| v.parse::<f32>().ok()),
    ) else {
        return;
    };
    tree.floaty_stage = Some((w, h));
}

/// `GUI::GUIFloatyLayer::WorldToStage` (0x0063C0A0) past the camera's projection (slot 0x4C at 0x0063C0FB, which gives
/// `pixel` and `in_front`): once the movie has told a stage whose width and height are both above 0 (0x0063C0FD,
/// 0x0063C103), the pixel is divided by the screen's size (`GUIManager::GetScreenRect` 0x00522BB0: the back buffer;
/// 0x0063C11C, 0x0063C127) and multiplied by the stage's (0x0063C120, 0x0063C12E), in front or not; otherwise it stays
/// the picture's pixel. The in-front flag goes back as the projection gave it.
pub fn world_to_stage(
    pixel: (f32, f32),
    in_front: bool,
    stage: Option<(f32, f32)>,
    screen: (f32, f32),
) -> (f32, f32, bool) {
    let (mut x, mut y) = pixel;
    if let Some((w, h)) = stage
        && w > 0.0
        && h > 0.0
    {
        x = x / screen.0 * w;
        y = y / screen.1 * h;
    }
    (x, y, in_front)
}
