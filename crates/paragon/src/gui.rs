//! The game's own interface, played (issue #19, the Ruffle experiment): one of the install's Flash movies drawn over the
//! frame, with the engine's side of it hooked. Built with the `gui` feature; `PARAGON_GUI=<movie>` (`mainmenu`,
//! `quickbar`, `conversation`, ...) plays that movie.
//!
//! The movie is Scaleform's `.gfx` (Flash 8, ActionScript 2) made a plain SWF (paragon-gui's `gfx`: its pictures cut
//! from the install's atlases) and played by Ruffle on Bevy's own GPU device, into a texture of Ruffle's, which a
//! render-world system copies into the image a UI node shows. The mouse is the window's cursor in the movie's pixels.
//!
//! The hooks: the movie's `fscommand`s reach `Hook::fscommand` (`GetTlkString` is answered from the talk tables, so the
//! labels read; the rest are logged and counted), and the engine calls into the movie with `SetVariable`, `GetVariable`
//! and `Invoke` (`PARAGON_GUI_SET="path=value"`, `PARAGON_GUI_INVOKE="object.method"`, run after the movie has loaded).

use crate::dialogue::Talks;
use crate::level::Install;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderAdapter, RenderDevice, RenderInstance, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;
use paragon_gui::atlas::Atlases;
use paragon_gui::gfx;
use paragon_gui::player::{Device, ExternalValue, Gui, Host, InitValue};
use std::sync::{Arc, Mutex};

/// What the render world and the main world share.
#[derive(Resource, Clone, Default)]
struct Shared(Arc<SharedInner>);

#[derive(Default)]
struct SharedInner {
    /// Bevy's GPU, taken from the render world once it exists.
    device: Mutex<Option<Device>>,
    /// The movie's frame (Ruffle's texture), and the image it is copied to.
    frame: Mutex<Option<(paragon_gui::player::wgpu::Texture, AssetId<Image>)>>,
}

/// What the movie asked the engine for, kept for the log and the remote control.
#[derive(Resource, Default)]
pub struct GuiCalls(pub Arc<Mutex<Vec<String>>>);

pub struct GuiPlugin(pub String);

impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        let shared = Shared::default();
        app.init_non_send::<Slot>()
            .insert_resource(shared.clone())
            .insert_resource(MovieName(self.0.clone()))
            .init_resource::<GuiCalls>()
            .add_systems(Startup, spawn_node)
            .add_systems(Update, drive);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(shared)
                .add_systems(ExtractSchedule, share_device)
                .add_systems(
                    Render,
                    copy_frame
                        .after(RenderSystems::PrepareAssets)
                        .in_set(RenderSystems::Queue),
                );
        }
    }
}

#[derive(Resource)]
struct MovieName(String);

/// In the render world: Bevy's GPU handles, once, for the main world's player.
fn share_device(
    shared: Res<Shared>,
    device: Option<Res<RenderDevice>>,
    queue: Option<Res<RenderQueue>>,
    adapter: Option<Res<RenderAdapter>>,
    instance: Option<Res<RenderInstance>>,
) {
    let mut slot = shared.0.device.lock().unwrap();
    if slot.is_some() {
        return;
    }
    if let (Some(device), Some(queue), Some(adapter), Some(instance)) = (device, queue, adapter, instance) {
        *slot = Some(Device {
            instance: (**instance).clone(),
            adapter: (**adapter).clone(),
            device: device.wgpu_device().clone(),
            queue: (**queue).clone(),
        });
    }
}

/// In the render world: the movie's frame into the image of the UI node (the formats differ only by sRGB).
fn copy_frame(
    shared: Res<Shared>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let frame = shared.0.frame.lock().unwrap().clone();
    let Some((source, id)) = frame else { return };
    let Some(target) = images.get(id) else { return };
    let size = source.size();
    if target.texture.size() != size {
        return;
    }
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_texture(source.as_image_copy(), target.texture.as_image_copy(), size);
    queue.submit([encoder.finish()]);
}

#[derive(Component)]
struct GuiNode;

#[derive(Resource)]
struct GuiImage(Handle<Image>);

fn spawn_node(mut commands: Commands, mut images: ResMut<Assets<Image>>, windows: Query<&Window, With<PrimaryWindow>>) {
    let size = windows
        .single()
        .map_or((1024, 768), |w| (w.physical_width(), w.physical_height()));
    let mut image = Image::new_fill(
        bevy::render::render_resource::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        &[0, 0, 0, 0],
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = bevy::render::render_resource::TextureUsages::TEXTURE_BINDING
        | bevy::render::render_resource::TextureUsages::COPY_DST;
    let handle = images.add(image);
    commands.insert_resource(GuiImage(handle.clone()));
    commands.spawn((
        GuiNode,
        ImageNode::new(handle),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        // Over the frame, under nothing.
        GlobalZIndex(1000),
    ));
}

/// The engine's side of the movie.
struct Hook {
    talks: Talks,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Host for Hook {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<ExternalValue> {
        match name {
            // "<id> <fallback>": the talk table's string (GuiFSCommand::GetTlkString).
            "GetTlkString" => {
                let id: u32 = args.split_whitespace().next()?.parse().ok()?;
                let fallback = args.split_once(' ').map_or("", |(_, f)| f);
                Some(ExternalValue::String(
                    self.talks.string(id).unwrap_or_else(|| fallback.to_owned()),
                ))
            }
            _ => {
                self.calls.lock().unwrap().push(format!("fscommand {name} {args}"));
                info!("gui: fscommand {name} {args}");
                None
            }
        }
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        self.calls.lock().unwrap().push(format!("external {name} {args:?}"));
        info!("gui: ExternalInterface.call {name} {args:?}");
        ExternalValue::Undefined
    }
}

/// The player, on the main thread (Ruffle's is not Send).
#[derive(Default)]
struct Slot(Option<Player>);

struct Player {
    gui: Gui,
    elapsed: f32,
    hooks_done: bool,
    size: (u32, u32),
}

fn drive(
    mut slot: NonSendMut<Slot>,
    mut failed: Local<bool>,
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    name: Res<MovieName>,
    image: Option<Res<GuiImage>>,
    install: Res<Install>,
    talks: Res<Talks>,
    calls: Res<GuiCalls>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    if *failed {
        return;
    }
    let (Some(image), Ok(window)) = (image, windows.single()) else {
        return;
    };
    let size = (window.physical_width(), window.physical_height());
    let state = &mut slot.0;
    if state.is_none() {
        let Some(device) = shared.0.device.lock().unwrap().clone() else {
            return;
        };
        let index = &install.0;
        let file = format!("{}.gfx", name.0.trim_end_matches(".gfx"));
        let result = (|| {
            let mut atlases = Atlases::new(index);
            let bytes = index.read(&file).map_err(|e| e.to_string())?;
            let (swf, report) = gfx::to_swf(&bytes, &mut |n| atlases.image(n))?;
            info!(
                "gui: {file}: {} tags, {}/{} pictures from the atlases, {} missing",
                report.tags,
                report.resolved,
                report.external,
                report.missing.len()
            );
            let install = install.0.clone();
            let files = Box::new(move |wanted: &str| {
                let bytes = install.read(&wanted.replace(".swf", ".gfx")).ok()?;
                gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| s)
            });
            let hook = Hook {
                talks: talks.clone(),
                calls: calls.0.clone(),
            };
            let init: [(String, InitValue); 0] = [];
            let mut gui = Gui::on_device(
                device,
                &swf,
                &file.replace(".gfx", ".swf"),
                size,
                files,
                Some(Box::new(hook)),
                &init,
            )?;
            // The game's two fonts, as its GFxFontMap names them.
            if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
                gui.register_font(&["$BodyFont", "Dragon Text"], &text);
                gui.register_font(&["$TitleFont", "Nogard"], &title);
            }
            Ok::<_, String>(gui)
        })();
        match result {
            Ok(gui) => {
                *state = Some(Player {
                    gui,
                    elapsed: 0.0,
                    hooks_done: false,
                    size,
                });
            }
            Err(e) => {
                error!("gui: {e}");
                *failed = true;
                return;
            }
        }
    }
    let player = state.as_mut().unwrap();
    let dt = time.delta_secs();
    player.elapsed += dt;
    player.gui.tick(f64::from(dt) * 1000.0);
    if !player.gui.is_ready() {
        return;
    }
    // The pointer, in the movie's pixels.
    if let Some(cursor) = window.physical_cursor_position() {
        player.gui.mouse_move(f64::from(cursor.x), f64::from(cursor.y));
        if mouse.just_pressed(MouseButton::Left) {
            player.gui.mouse_button(f64::from(cursor.x), f64::from(cursor.y), true);
        }
        if mouse.just_released(MouseButton::Left) {
            player.gui.mouse_button(f64::from(cursor.x), f64::from(cursor.y), false);
        }
    }
    // A scripted click, for pictures and tests: PARAGON_GUI_CLICK="x,y[,seconds]".
    if let Ok(spec) = std::env::var("PARAGON_GUI_CLICK") {
        let v: Vec<f64> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if let [x, y, rest @ ..] = v.as_slice() {
            let at = rest.first().copied().unwrap_or(3.0) as f32;
            if player.elapsed >= at && player.elapsed - dt < at {
                player.gui.mouse_move(*x, *y);
                player.gui.mouse_button(*x, *y, true);
            }
            if player.elapsed >= at + 0.1 && player.elapsed - dt < at + 0.1 {
                player.gui.mouse_button(*x, *y, false);
            }
        }
    }
    if !player.hooks_done {
        player.hooks_done = true;
        // As the engine opens a screen: `_root.StartSceneFromGame()` (the movie asks the engine for its platform, sets
        // `GUISystem.RunningInGame` and begins), then what else it sets and invokes.
        let answer = player.gui.invoke("_root", "StartSceneFromGame", &[]);
        info!("gui: Invoke _root.StartSceneFromGame answered {answer:?}");
        hooks(&mut player.gui);
    }
    for line in player.gui.take_traces() {
        info!("gui trace: {line}");
    }
    player.gui.render();
    if let Some(texture) = player.gui.texture() {
        *shared.0.frame.lock().unwrap() = Some((texture, image.0.id()));
    }
    let _ = player.size;
}

/// The engine calling into the movie, as `GFxMovieView::SetVariable`, `GetVariable` and `Invoke` do.
fn hooks(gui: &mut Gui) {
    if let Ok(spec) = std::env::var("PARAGON_GUI_SET")
        && let Some((path, value)) = spec.split_once('=')
    {
        let value = value
            .parse::<f64>()
            .map_or_else(|_| ExternalValue::String(value.to_owned()), ExternalValue::Number);
        gui.set_variable(path, value);
        info!(
            "gui: SetVariable {path} = {spec:?}; GetVariable reads {:?}",
            gui.get_variable(path)
        );
    }
    if let Ok(spec) = std::env::var("PARAGON_GUI_INVOKE")
        && let Some((object, method)) = spec.rsplit_once('.')
    {
        let answer = gui.invoke(object, method, &[]);
        info!("gui: Invoke {spec} answered {answer:?}");
    }
}
