//! da_dof, the game's depth of field, for the vanilla path (#32, #358): the frame effect (frame.rs runs its program,
//! its shaders shaders/dao_dof.wesl) that conversations and cutscenes put in the manager 0x00C1EAC4. So it runs after
//! the area's effects, its layer 5 only among that list's.
//!
//! The scene's distance is the main pass's depth buffer here; the game writes it into a second target (oC1) that its
//! shaders encode, and the effect decodes (dao_dof.wesl says how). Unlike vanilla's unweighted point-sampled blur
//! (which bled brightly lit in-focus character silhouettes into dark blurred backgrounds and shimmered on MSAA edges),
//! Paragon packs a signed near/far CoC into the half-resolution alpha channel, rejects in-focus taps during background
//! downsampling/blurring/upsampling, and averages far CoC across all MSAA depth samples during composition.
//!
//! Under the game's multisampling (AntialiasingLevel above 0, g_multisampleRequest 0x00C1EB48) the game's distance is
//! not the scene's: Renderer::SelectDepthPath (0x00459230) disables da_depth, so nothing writes the second target in
//! the main pass, and the Depth texture (the preallocated backbuffer 1, GetPreallocatedResource 0x00455AC0) is instead
//! the copy of the colour target that EclipseUmbraCommander::command (0x0045C8E0) takes at the end of Umbra's
//! colour-writing depth pre-pass (case 0xA1, CopyBackBufferToSurface slot 51), cleared to the far colour (0.34464,
//! 0.99609, 0.996084) at its start (case 0xA0). Whether Umbra draws that pre-pass in a frame is Umbra's own and was
//! seen to differ between runs of one save (sharp when it draws, the whole picture far and blurred when it draws
//! nothing), so it is not ported: Paragon's distance is the pre-pass-drawn case, the same as AntialiasingLevel 0
//! (#419).
//!
//! `scene_focalplane`, what the distance is clamped to, is the scene camera's far plane, copied each frame (0x0045EEE0
//! from 0x00455D50; lib-agent-2's reading, 2026-10-20): core's `FrameEffects::focal_plane` (frame.rs's
//! `cache_frame_parameters`), before a camera has given it the float the exe's data holds at 0x00BF2200
//! (`paragon_core::rendering::frame_effects::FOCAL_PLANE_AT_START`). The dialogue's own da_dof's values are read by
//! paragon-data's `dialogue_dof`.
