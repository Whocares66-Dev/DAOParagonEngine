//! Character portrait and full-figure screenshot requests.

use super::Paperdoll;
use super::camera::{Target, body_target};
use crate::app::screenshot::{ImageFormat, Request};
use crate::gui::panels::saves::create_character_folder;
use std::path::Path;

/// What `UpdateCharGenScreenshot` (0x007C0190) names its render target by before the count (the wide string at
/// 0x00B21F10, `PUSH` at 0x007C0213).
const CHAR_GEN_SCREENSHOT_NAME: &str = "CharGenScreenshot";

/// The screenshot's render target in pixels, across and down: `PUSH 0x100` at 0x007C0275 and `PUSH 0x200` at
/// 0x007C0270, the width and the height `CreateRenderTarget` (0x00847330) is given.
pub const CHAR_GEN_SCREENSHOT_SIZE: (u32, u32) = (0x100, 0x200);

/// The colour the screenshot paperdoll's renderer (+0x80) clears its target to: the four floats given
/// `Renderer::SetClearColor` (0x004597B0 at 0x007C0391), all the one `FLDZ` (0x007C034C to 0x007C036F), in place of the
/// opaque black its `Setup` had just set: black, and transparent.
pub const CHAR_GEN_SCREENSHOT_CLEAR_COLOR: [f32; 4] = [0.0; 4];

/// The screenshot paperdoll's scene's flag at +0x8C, set at 0x007C0379: the scene keeps its target's alpha, as the
/// portrait's does ([`crate::gui::portrait::PORTRAIT_SCENE_KEEPS_ALPHA`]).
pub const CHAR_GEN_SCREENSHOT_KEEPS_ALPHA: bool = true;

/// The paperdoll's screenshot paperdoll (+0x30C): a second `GUIPaperdoll` that `UpdateCharGenScreenshot` (0x007C0190)
/// makes, in mode 0, with a scene, a renderer and a render target of its own, holding a paper creature made from the
/// first paperdoll's. `UpdateCharacterPortrait` (0x007B2AF0, [`update_character_portrait`]) writes the hero's
/// `<folder>.jpg` from its renderer.
#[derive(Clone, Debug)]
pub struct CharGenScreenshot {
    /// The second paperdoll as its constructor leaves it (0x007BFE10 at 0x007C030B): its figure at the origin (+0x130)
    /// turned [`super::CONSTRUCTED_YAW`] (+0x120), which `RefreshPaperCreature` hands its paper creature's model (0x007B874E,
    /// 0x007B8762). Its `Setup` (0x007BB890) is mode 0's, which leaves both as they are.
    pub doll: Box<Paperdoll>,
    /// The render target's name: [`CHAR_GEN_SCREENSHOT_NAME`] and the count.
    pub target: String,
    /// The scene's draw flag (+0x11): the scene is drawn into its target at the next frame's end and no more.
    pub draw_once: bool,
}

impl CharGenScreenshot {
    /// `Graphics::ISceneInstance::IsActive` (0x00537F40) of the screenshot's scene, which `EndFrame` (0x00528BB0) asks
    /// of each off-screen scene before it draws it (0x00528C9F): the scene's byte +0x10 or its byte +0x11. The first is
    /// cleared as the screenshot is made (0x007C0362), so the scene is drawn only while its draw flag is up.
    pub fn is_active(&self) -> bool {
        self.draw_once
    }

    /// `Graphics::ISceneInstance::ClearDrawFlag` (0x00537F60), at the end of `RenderScene` (0x00527E10 at 0x00527E6D):
    /// the scene has been drawn, and is not drawn again until the flag is put up.
    pub fn clear_draw_flag(&mut self) {
        self.draw_once = false;
    }

    /// Where `UpdateCamera(0)` (0x007B38A0, from `SetCreature` 0x007BC110 at 0x007BC5B1) puts the screenshot's scene
    /// camera: the whole-body preset in character creation's game mode (its view [`super::FOV`], its subject 1.9 m
    /// high), in mode 0, so with no shift to the side: the figure in the middle of the picture. In mode 0 the camera
    /// is at its target at once (no blend), with [`crate::gui::portrait::NEAR`] and [`crate::gui::portrait::FAR`].
    ///
    /// Left: mode 0's widening of the distance by the model's box against the target's shape (the appearance's string
    /// against 0x00B219B8, then the renderer's surface's width over its height). The box is measured only outside
    /// creation's game mode, so here its measure is zero and the distance it gives is never the greater.
    pub fn camera(&self) -> Target {
        body_target(self.doll.position, 0.0)
    }
}

impl Paperdoll {
    /// `GUI::GUIPaperdoll::UpdateCharGenScreenshot` (0x007C0190): the picture of the paper creature's whole figure made
    /// again. Returns the second paperdoll for rendering. `paper_creature` is the paperdoll's (+0x5C): with none nothing is done (`JZ` at
    /// 0x007C01CB).
    ///
    /// The first time (+0x30C null, 0x007C01D3) the screenshot paperdoll is made and kept:
    /// - its target is named [`CHAR_GEN_SCREENSHOT_NAME`] and the count of those named before
    ///   (`s_screenshotIndex` 0x00C38BE4, `index`: read at 0x007C021E and raised at 0x007C022F, written in decimal at
    ///   0x007C0255), [`CHAR_GEN_SCREENSHOT_SIZE`] in pixels, and held by the first paperdoll (+0x310, 0x007C02A5);
    /// - the second paperdoll is constructed with sizes -1 and -1 (0x007C0305 to 0x007C030B), which draws the C
    ///   runtime's `rand` once for its twitch's wait ([`Paperdoll::new`]), is given the target (`SetTextureHandle`
    ///   0x007BBF80 at 0x007C033C) and set up (`Setup` 0x007BB890 at 0x007C0347: mode 0, a scene, a camera, the rig and
    ///   the probe of its own);
    /// - its scene is no longer drawn each frame (+0x10 cleared, 0x007C0362: [`CharGenScreenshot::is_active`]) and
    ///   keeps its alpha ([`CHAR_GEN_SCREENSHOT_KEEPS_ALPHA`]), and its renderer clears to
    ///   [`CHAR_GEN_SCREENSHOT_CLEAR_COLOR`].
    ///
    /// Every time, the screenshot paperdoll is given the paper creature (`SetCreature(creature, 0, 0, 0)` 0x007BC110 at
    /// 0x007C03FC: a creature of its own made from it, its figure built in the screenshot's scene and framed,
    /// [`CharGenScreenshot::camera`]), and its scene's draw flag is put up (+0x11, 0x007C0453): the figure is drawn
    /// into the target once, at the frame's end.
    ///
    /// The app's (ui/paperdoll.rs): the target, the camera, and the figure, a copy of the paper creature's as it is
    /// drawn. The exe lends the paper creature's appearance its model's head morph (the model's slot +0xE4 into
    /// +0x7B0's +0x1E4, 0x007C03DA to 0x007C03E3) for the making and takes it back (0x007C042E): its way to the head
    /// for a figure built from the creature, which a copy of the drawn figure has already.
    ///
    /// Left:
    /// - a target the device did not give (+0x310 still null, `JNZ` at 0x007C02CD not taken: the function leaves with
    ///   no paperdoll made) and a paperdoll `operator new` could not make (0x007C0303): the game does not reach them;
    /// - the second paperdoll's byte +0xD9 cleared (0x007C032B), which closes its `HandleMessage_UpdatePortraitMessage`
    ///   (0x007BC6C0): no message is sent to the second paperdoll here, so nothing reads it;
    /// - the flags `CreateRenderTarget` is given after the size (1, 3, 0, 1, 0: 0x007C0268 to 0x007C026E), the
    ///   device's: the app's target is a texture of its camera.
    pub fn update_char_gen_screenshot(
        &mut self,
        paper_creature: bool,
        index: &mut u32,
        rand: impl FnMut() -> u32,
    ) -> Option<&mut CharGenScreenshot> {
        if !paper_creature {
            return None;
        }
        let screenshot = self.screenshot.get_or_insert_with(|| {
            let count = *index;
            *index = count.wrapping_add(1);
            CharGenScreenshot {
                doll: Box::new(Self::new(rand)),
                target: format!("{CHAR_GEN_SCREENSHOT_NAME}{count}"),
                draw_once: false,
            }
        });
        screenshot.draw_once = true;
        Some(screenshot)
    }
}

/// What follows the hero's folder in the name of the portrait `PortraitRenderer::SavePortraitImage` (0x007F3AB0) writes
/// when it is given no name (the string at 0x00B21CA4, appended at 0x007F3B7F); its `.png` goes with the request's
/// format 3 (`PUSH 0x3` at 0x007F3C5E).
const PORTRAIT_FILE_SUFFIX: &str = "_portrait";

/// The hero's pictures `GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0) has its renderers write, each queued on its
/// renderer and written at once from that renderer's own surface ([`crate::app::screenshot::Save::Surface`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterPortrait {
    /// The paper creature's portrait, by its portrait renderer: `<players><folder>\<folder>_portrait.png`.
    pub portrait: Option<Request>,
    /// The paper creature's whole figure, by the renderer of the paperdoll's own screenshot paperdoll:
    /// `<players><folder>\<folder>.jpg`, the picture `SaveGame::Read` copies from a save
    /// ([`crate::gui::panels::saves::save_game_read`]).
    pub screenshot: Option<Request>,
}

/// `GUI::GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0): the hero's two pictures written into the hero's folder.
/// - The hero's folder is named and made first, paper creature or none (`SaveGame::CreateCharacterFolder` 0x00645FC0 at
///   0x007B2B3E, [`create_character_folder`] with `folder`, `players`, `new_folder_name` and `create_directory`; its
///   answer is not looked at).
/// - With no paper creature (the paperdoll's +0x5C, `JZ` at 0x007B2B4F: `paper_creature`) nothing more is done.
/// - Where the paper creature has a portrait renderer (creature +0x78C, 0x007B2B5C) with its renderer and its creature
///   (`SavePortraitImage`'s tests of +0x1C and +0xD40, 0x007F3B98 and 0x007F3BA2: `portrait_renderer`), its portrait is
///   queued as `<players><folder>\<folder>_portrait.png` ([`PORTRAIT_FILE_SUFFIX`]; the format `%ls%ls\%ls` at
///   0x007F3C31, the image format 3, PNG) and the renderer's queue written (`UpdateGraphicsObject` 0x007F3120 at
///   0x007B2B88, `SaveQueuedScreenshots` 0x0045A500 on its +0x1C).
/// - Where the paperdoll has its screenshot paperdoll (+0x30C, 0x007B2C94: `screenshot_paperdoll`, the one
///   `UpdateCharGenScreenshot` 0x007C0190 makes with a render target of its own), the figure is queued on that
///   paperdoll's scene's renderer (+0x84, then +0x84) as `<players><folder>\<folder>.jpg` (`%ls%ls\%ls.jpg` 0x00B06A64
///   at 0x007B2C67, the image format 4, JPG, `PUSH 0x4` at 0x007B2CB7) and written at once (0x007B2D22).
///
/// The call between them, in the paperdoll's mode 1 (+0x140, 0x007B2C7F), is `g_graphics`' slot +0x60 (0x007B2C92;
/// `IGraphicsInternal`'s vtable 0x00AF6D2C holds the folded getter of +0x5C there, 0x00874E40), whose answer is
/// dropped: nothing is done by it.
///
/// Left: the tests of the client, its party and its save-game object (0x007B2BA1, 0x007B2BBD, 0x007B2BC3, and the same
/// three in `SavePortraitImage`, 0x007F3B07 to 0x007F3B30, and the save's at 0x007B2B36 and 0x007B2BD0). The
/// paperdoll's callers run inside a game, where the client is made with its `SaveGame` (+0x14C) and the party is the
/// player's from the start, so the game cannot reach a miss; the name `hero` (0x00B21950) is what a miss of the save
/// alone would leave the files called.
pub fn update_character_portrait(
    folder: &mut Option<String>,
    players: &Path,
    new_folder_name: impl FnOnce() -> String,
    create_directory: impl FnOnce(&Path) -> bool,
    paper_creature: bool,
    portrait_renderer: bool,
    screenshot_paperdoll: bool,
) -> CharacterPortrait {
    create_character_folder(folder, players, new_folder_name, create_directory);
    let (true, Some(folder)) = (paper_creature, folder.as_deref()) else {
        return CharacterPortrait::default();
    };
    let request = |suffix: &str, format: ImageFormat| Request {
        path: players
            .join(folder)
            .join(format!("{folder}{suffix}.{}", format.extension())),
        format,
    };
    CharacterPortrait {
        portrait: portrait_renderer.then(|| request(PORTRAIT_FILE_SUFFIX, ImageFormat::Png)),
        screenshot: screenshot_paperdoll.then(|| request("", ImageFormat::Jpg)),
    }
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
