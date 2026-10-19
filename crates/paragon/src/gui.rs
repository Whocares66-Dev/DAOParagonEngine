//! The game's own interface, played (issue #19, the Ruffle experiment): the install's Flash movies drawn over the frame,
//! with the engine's side of them. Built with the `gui` feature; `PARAGON_GUI=<movie>[,<movie>...]` plays those
//! (`mainmenu`, `quickbar`, `conversation`, ...), `hud` the quickbar, the portraits and the minimap, which then take
//! the place of the placeholder in hud.rs.
//!
//! A movie is Scaleform's `.gfx` (Flash 8, ActionScript 2) made a plain SWF (paragon-gui's `gfx`: its pictures cut from
//! the install's atlases) and played by Ruffle on Bevy's own GPU device, into a texture of Ruffle's, which a render-world
//! system copies into the image a UI node shows. The window's pointer is the movie's, in pixels, and the movie is given
//! the window's size (NoScale, centred, as the engine does: `Stage.width` is the window's).
//!
//! The engine's side: the movie's `fscommand`s and `ExternalInterface` calls read the data tree (gui_tree.rs: the party,
//! the quickbar), and the token observers it queues are served every frame as the engine serves them
//! (`Gui::pump_tokens`), so the bars, the names and the slots show live values. `img://` pictures are served from the
//! install's atlases and textures, the game's missing-texture picture for a name not found.

use crate::dialogue::Talks;
use crate::gui_tree::{Member, Slot, Tree};
use crate::hud::GuiTaken;
use crate::level::Install;
use crate::scripting::ScriptWorld;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderAdapter, RenderDevice, RenderInstance, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;
use paragon_gui::atlas::Atlases;
use paragon_gui::gfx;
use paragon_gui::player::{Device, ExternalValue, Gui, Host, Reply};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// What the render world and the main world share.
#[derive(Resource, Clone, Default)]
struct Shared(Arc<SharedInner>);

#[derive(Default)]
struct SharedInner {
    /// Bevy's GPU, taken from the render world once it exists.
    device: Mutex<Option<Device>>,
    /// Each movie's frame (Ruffle's texture) and the image it is copied to.
    frames: Mutex<Vec<Option<(paragon_gui::player::wgpu::Texture, AssetId<Image>)>>>,
}

/// What the movies asked the engine for that nothing answers, kept for the log and the remote control.
#[derive(Resource, Default)]
pub struct GuiCalls(pub Arc<Mutex<Vec<String>>>);

/// The messages the movies send the engine (`SendMessage GameModeController.PerformAbility ...`), taken by `actions`.
#[derive(Resource, Default, Clone)]
struct Messages(Arc<Mutex<Vec<String>>>);

/// The data tree, shared with the movies' hooks.
#[derive(Resource, Clone, Default)]
struct SharedTree(Arc<Mutex<Tree>>);

pub struct GuiPlugin(pub Vec<String>);

impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        let shared = Shared::default();
        shared.0.frames.lock().unwrap().resize(self.0.len(), None);
        app.init_non_send::<Movies>()
            .insert_resource(shared.clone())
            .insert_resource(MovieNames(self.0.clone()))
            .init_resource::<GuiCalls>()
            .init_resource::<Messages>()
            .init_resource::<SharedTree>()
            .add_systems(Startup, spawn_nodes)
            .add_systems(Update, (refresh_tree, drive.before(crate::hud::pick)).chain())
            .add_systems(Update, actions);
        if self.0.iter().any(|m| m == "quickbar") {
            app.insert_resource(crate::hud::RealHud);
        }
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(shared)
                .add_systems(ExtractSchedule, share_device)
                .add_systems(
                    Render,
                    copy_frames
                        .after(RenderSystems::PrepareAssets)
                        .in_set(RenderSystems::Queue),
                );
        }
    }
}

#[derive(Resource)]
struct MovieNames(Vec<String>);

/// In the render world: Bevy's GPU handles, once, for the main world's players.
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

/// In the render world: each movie's frame into the image of its UI node (the formats differ only by sRGB).
fn copy_frames(
    shared: Res<Shared>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let frames = shared.0.frames.lock().unwrap().clone();
    let mut encoder = None;
    for (source, id) in frames.into_iter().flatten() {
        let Some(target) = images.get(id) else { continue };
        let size = source.size();
        if target.texture.size() != size {
            continue;
        }
        encoder
            .get_or_insert_with(|| device.create_command_encoder(&Default::default()))
            .copy_texture_to_texture(source.as_image_copy(), target.texture.as_image_copy(), size);
    }
    if let Some(encoder) = encoder {
        queue.submit([encoder.finish()]);
    }
}

fn blank_image(size: (u32, u32)) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
    let mut image = Image::new_fill(
        Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// One movie: its player (once the GPU is there), the picture its node shows.
struct Movie {
    name: String,
    image: Handle<Image>,
    gui: Option<Gui>,
    size: (u32, u32),
    /// The movie's own stage size, which its layout code is told (`_root.OriginalStageWidth`).
    own: (u32, u32),
    elapsed: f32,
    started: bool,
}

/// The players, on the main thread (Ruffle's is not Send).
#[derive(Default)]
struct Movies(Vec<Movie>);

fn spawn_nodes(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    names: Res<MovieNames>,
    mut movies: NonSendMut<Movies>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let size = windows
        .single()
        .map_or((1024, 768), |w| (w.physical_width(), w.physical_height()));
    for (i, name) in names.0.iter().enumerate() {
        let handle = images.add(blank_image(size));
        commands.spawn((
            ImageNode::new(handle.clone()),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            // Over the frame, in the order the movies are named.
            GlobalZIndex(1000 + i as i32),
        ));
        movies.0.push(Movie {
            name: name.clone(),
            image: handle,
            gui: None,
            size,
            own: size,
            elapsed: 0.0,
            started: false,
        });
    }
}

/// The party as the script world holds it, as the interface's tree.
fn refresh_tree(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut cache: Local<(Vec<i32>, Vec<Slot>)>,
) {
    let w = &world.0;
    let mut tree = tree.0.lock().unwrap();
    tree.hero = w.hero();
    if let Some(area) = w.get(w.get(w.hero()).map_or(0, |h| h.area)) {
        tree.area = area.strings.get("name").cloned().unwrap_or_else(|| area.tag.clone());
    }
    let ids = paragon_script::members_in_order(w);
    tree.members = ids
        .iter()
        .filter_map(|&id| {
            let o = w.get(id)?;
            let mut attributes = std::collections::HashMap::new();
            // Every property the creature has, and the two bars (7 health, 8 mana or stamina).
            let mut properties: Vec<i32> = o.properties.keys().map(|(p, _)| *p).collect();
            properties.extend([7, 8]);
            properties.sort_unstable();
            properties.dedup();
            for p in properties {
                let total = paragon_script::property(w, id, p, 1);
                attributes.insert(p, (paragon_script::property(w, id, p, 3), total));
            }
            Some(Member {
                id,
                name: o.strings.get("name").cloned().unwrap_or_else(|| o.tag.clone()),
                tag: o.tag.clone(),
                attributes,
                class_has_mana: o.properties.contains_key(&(8, 3)),
            })
        })
        .collect();
    let controlled = paragon_script::controlled(w);
    tree.selected = ids.iter().position(|&i| i == controlled).unwrap_or(0);
    tree.selection = paragon_script::selection(w);
    // The controlled creature's quickbar: its abilities as hud.rs lists them, the rows' columns read once.
    let bar = crate::hud::quickbar(&install.0, &talks, &world);
    let key: Vec<i32> = bar.iter().map(|(id, _, _)| *id).collect();
    if cache.0 != key {
        let number = |id: i32, column: &str| {
            install
                .0
                .worksheet_cell(1, id, column)
                .ok()
                .and_then(|c| c.number())
                .map(|n| n as f32)
        };
        cache.1 = bar
            .iter()
            .map(|(id, name, _)| {
                let mut columns = std::collections::HashMap::new();
                for column in [
                    "UseType",
                    "AbilityType",
                    "NameStrRef",
                    "DescStrRef",
                    "TooltipStrRef",
                    "Cost",
                    "CostUpkeep",
                    "Cooldown",
                ] {
                    if let Some(n) = number(*id, column) {
                        columns.insert(column, n);
                    }
                }
                let icon = install
                    .0
                    .worksheet_cell(1, *id, "Icon")
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default();
                Slot {
                    ability: *id,
                    name: name.clone(),
                    icon,
                    columns,
                }
            })
            .collect();
        cache.0 = key;
    }
    tree.slots = cache.1.clone();
}

/// The engine's side of a movie.
struct Hook {
    install: Arc<daolib_sys::Index>,
    talks: Talks,
    tree: Arc<Mutex<Tree>>,
    calls: Arc<Mutex<Vec<String>>>,
    messages: Arc<Mutex<Vec<String>>>,
    movie: String,
}

impl Hook {
    fn log(&self, line: String) {
        debug!("gui {}: {line}", self.movie);
        self.calls.lock().unwrap().push(line);
    }
}

impl Host for Hook {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
        match name {
            // "<id> <fallback>": the talk table's string (GuiFSCommand::GetTlkString).
            "GetTlkString" => {
                let id: u32 = args.split_whitespace().next()?.parse().ok()?;
                let fallback = args.split_once(' ').map_or("", |(_, f)| f);
                Some(ExternalValue::String(self.talks.string(id).unwrap_or_else(|| fallback.to_owned())).into())
            }
            // "<table> <row> <column hash>": a cell of the table (a worksheet), its text; the numbers as the game writes them.
            "Get2DAValue" | "GetM2DAValue" => {
                let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
                let [table, row, column] = n.as_slice() else {
                    return None;
                };
                let cell = self
                    .install
                    .worksheet_cell_hashed(*table as i32, *row as i32, *column as u32)
                    .ok()?;
                Some(
                    match (cell.number(), cell.text()) {
                        (Some(v), _) if name == "GetM2DAValue" => ExternalValue::Number(v),
                        (Some(v), _) if v.fract() == 0.0 => ExternalValue::String(format!("{}", v as i64)),
                        (Some(v), _) => ExternalValue::String(v.to_string()),
                        (_, Some(t)) => ExternalValue::String(t.to_owned()),
                        _ => return None,
                    }
                    .into(),
                )
            }
            "GetNumMembers" => Some(ExternalValue::Number(self.tree.lock().unwrap().count(args.trim()) as f64).into()),
            "SetValue" | "SetValueUnicode" => {
                if let Some((path, value)) = args.split_once(' ') {
                    debug!("gui {}: {name} {path} = {value}", self.movie);
                    // A number attribute takes NaN (a layout not yet made) as 0.
                    let value = if value == "NaN" { "0" } else { value };
                    self.tree
                        .lock()
                        .unwrap()
                        .written
                        .insert(path.to_owned(), value.to_owned());
                }
                None
            }
            "SendMessage" => {
                info!("gui {}: SendMessage {args}", self.movie);
                self.messages.lock().unwrap().push(args.to_owned());
                None
            }
            // Sounds, cursors, contexts and the rest: nothing to do yet.
            "PlayGUISound" | "StopGUISound" | "SetCursor" | "CreateContext" | "PushContext" | "PopContext"
            | "ActivateContext" | "DeactivateContext" | "BlockGameMessage" | "EnableGameMessage" | "MoveToFront"
            | "AdvanceFrame" | "SetTimeScale" | "Warning" => None,
            _ => {
                self.log(format!("fscommand {name} {args}"));
                None
            }
        }
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        let path = match args.first() {
            Some(ExternalValue::String(p)) => p.as_str(),
            _ => "",
        };
        match name {
            "GetValue" | "GetString" | "GetNumber" => {
                let mut tree = self.tree.lock().unwrap();
                match tree.get(path) {
                    Some(text) if name == "GetNumber" => ExternalValue::Number(text.parse().unwrap_or(0.0)),
                    Some(text) => ExternalValue::String(text),
                    None => {
                        if tree.missing.insert(path.to_owned()) {
                            drop(tree);
                            self.log(format!("{name} {path}: nothing"));
                        }
                        if name == "GetNumber" {
                            ExternalValue::Number(0.0)
                        } else {
                            ExternalValue::Null
                        }
                    }
                }
            }
            "FilterKeyboardInput" => ExternalValue::Number(0.0),
            _ => {
                self.log(format!("external {name} {args:?}"));
                ExternalValue::Undefined
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut movies: NonSendMut<Movies>,
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    install: Res<Install>,
    talks: Res<Talks>,
    tree: Res<SharedTree>,
    calls: Res<GuiCalls>,
    messages: Res<Messages>,
    mut images: ResMut<Assets<Image>>,
    mut taken: ResMut<GuiTaken>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>,
) {
    taken.0 = false;
    let Ok(window) = windows.single() else { return };
    let size = (window.physical_width(), window.physical_height());
    if size.0 == 0 || size.1 == 0 {
        return;
    }
    let dt = time.delta_secs();
    let cursor = window
        .physical_cursor_position()
        .map(|c| (f64::from(c.x), f64::from(c.y)));
    let notches: f32 = wheel
        .read()
        .map(|e| {
            if e.unit == MouseScrollUnit::Line {
                e.y
            } else {
                e.y / 40.0
            }
        })
        .sum();
    let typed: Vec<char> = keys
        .read()
        .filter(|k| k.state.is_pressed())
        .filter_map(|k| match &k.logical_key {
            bevy::input::keyboard::Key::Character(c) => c.chars().next(),
            _ => None,
        })
        .collect();
    let device = shared.0.device.lock().unwrap().clone();
    for (i, movie) in movies.0.iter_mut().enumerate() {
        if movie.gui.is_none() && !movie.started {
            let Some(device) = device.clone() else { return };
            let index = install.0.clone();
            let file = format!("{}.gfx", movie.name.trim_end_matches(".gfx"));
            let mut movie_size = size;
            let result = (|| {
                let mut at = Atlases::new(index.clone());
                let bytes = index.read(&file).map_err(|e| e.to_string())?;
                let (swf, report) = gfx::to_swf(&bytes, &mut |n| at.image(n))?;
                info!(
                    "gui: {file}: {} tags, {}/{} pictures from the atlases, {} missing",
                    report.tags,
                    report.resolved,
                    report.external,
                    report.missing.len()
                );
                // What a movie loads: other movies (the fonts), and pictures by `img://`.
                let pictures = RefCell::new(at);
                let install = index.clone();
                let files = Box::new(move |url: &str| {
                    let rest = url.strip_prefix("img://").or_else(|| url.strip_prefix("imgps://"));
                    if let Some(name) = rest {
                        return pictures
                            .borrow_mut()
                            .picture(name.trim_end_matches('/'))
                            .map(|p| p.png());
                    }
                    let file = url.rsplit('/').next().unwrap_or("");
                    let bytes = install.read(&file.replace(".swf", ".gfx")).ok()?;
                    gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| s)
                });
                let hook = Hook {
                    install: index.clone(),
                    talks: talks.clone(),
                    tree: tree.0.clone(),
                    calls: calls.0.clone(),
                    messages: messages.0.clone(),
                    movie: movie.name.clone(),
                };
                // As the engine makes a view: the movie's own size first (its scripts record `_root.OriginalStageWidth`
                // then), the window's after, with the layouts told.
                let own = gfx::stage_size(&bytes).unwrap_or((1024, 768));
                movie_size = own;
                let mut gui = Gui::on_device(
                    device,
                    &swf,
                    &file.replace(".gfx", ".swf"),
                    own,
                    files,
                    Some(Box::new(hook)),
                    &[],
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
                    movie.gui = Some(gui);
                    movie.size = movie_size;
                    movie.own = movie_size;
                }
                Err(e) => {
                    error!("gui {}: {e}", movie.name);
                    movie.started = true;
                    continue;
                }
            }
        }
        let Some(gui) = movie.gui.as_mut() else { continue };
        movie.elapsed += dt;
        gui.tick(f64::from(dt) * 1000.0);
        if !gui.is_ready() {
            continue;
        }
        // The window changed: the movie is laid out again against the new stage, as the engine does.
        if movie.size != size {
            // The engine tells the movie its authored size, then the view is the window's.
            gui.set_variable(
                "_root.OriginalStageWidth",
                ExternalValue::Number(f64::from(movie.own.0)),
            );
            gui.set_variable(
                "_root.OriginalStageHeight",
                ExternalValue::Number(f64::from(movie.own.1)),
            );
            gui.resize(size);
            movie.size = size;
            if let Some(mut image) = images.get_mut(&movie.image) {
                *image = blank_image(size);
            }
            gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
            info!(
                "gui {}: resized to {size:?}; stage {:?} x {:?}, original {:?} x {:?}",
                movie.name,
                gui.get_variable("Stage.width"),
                gui.get_variable("Stage.height"),
                gui.get_variable("_root.OriginalStageWidth"),
                gui.get_variable("_root.OriginalStageHeight")
            );
        }
        if !movie.started {
            movie.started = true;
            // As the engine shows a screen: `_root.StartSceneFromGame()` (the movie asks for its platform, sets
            // `GUISystem.RunningInGame` and begins), then the layouts, against the stage's size.
            gui.invoke("_root", "StartSceneFromGame", &[]);
            gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        }
        // The data the movie observes, delivered as the engine delivers it.
        // (The tree is locked per lookup: the callbacks the batch runs ask the hook for more.)
        gui.pump_tokens(&mut |path| tree.0.lock().unwrap().get(path));
        if let Some((x, y)) = cursor {
            gui.mouse_move(x, y);
            for (button, id) in [
                (MouseButton::Left, 0u8),
                (MouseButton::Right, 1),
                (MouseButton::Middle, 2),
            ] {
                if mouse.just_pressed(button) {
                    taken.0 |= gui.mouse_button(x, y, id, true);
                }
                if mouse.just_released(button) {
                    gui.mouse_button(x, y, id, false);
                }
            }
            if notches != 0.0 {
                gui.mouse_wheel(f64::from(notches));
            }
        }
        for c in &typed {
            gui.text_input(*c);
        }
        for line in gui.take_traces() {
            debug!("gui {} trace: {line}", movie.name);
        }
        gui.render();
        if let Some(texture) = gui.texture() {
            shared.0.frames.lock().unwrap()[i] = Some((texture, movie.image.id()));
        }
    }
    scripted(&mut movies);
}

/// Scripted input for pictures and tests: `PARAGON_GUI_CLICK="x,y[,seconds]"` clicks the first movie.
fn scripted(movies: &mut Movies) {
    let Ok(spec) = std::env::var("PARAGON_GUI_CLICK") else {
        return;
    };
    let v: Vec<f64> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let [x, y, rest @ ..] = v.as_slice() else { return };
    let at = rest.first().copied().unwrap_or(3.0) as f32;
    let Some(movie) = movies.0.first_mut() else { return };
    let (elapsed, started) = (movie.elapsed, movie.started);
    let Some(gui) = movie.gui.as_mut() else { return };
    if !started {
        return;
    }
    // The frame the time is crossed in: 20 ms either side is the same frame at any rate worth having.
    if (elapsed - at).abs() < 0.02 {
        gui.mouse_move(*x, *y);
        gui.mouse_button(*x, *y, 0, true);
    } else if (elapsed - at - 0.1).abs() < 0.02 {
        gui.mouse_button(*x, *y, 0, false);
    }
}

/// What the movies asked the engine to do. A click on a quickbar slot is `GameModeController.PerformAbility <ability>
/// <creature> <item>`: the hero uses it, as a click on the placeholder's quickbar did.
fn actions(
    messages: Res<Messages>,
    install: Res<Install>,
    selected: Res<crate::hud::Selected>,
    mut world: ResMut<ScriptWorld>,
) {
    let taken: Vec<String> = std::mem::take(&mut *messages.0.lock().unwrap());
    for message in taken {
        if let Some(args) = message.strip_prefix("GameModeController.PerformAbility ")
            && let Some(ability) = args.split_whitespace().next().and_then(|a| a.parse::<i32>().ok())
        {
            let on_self = install
                .0
                .worksheet_cell(1, ability, "TargetType")
                .ok()
                .and_then(|c| c.number())
                == Some(1.0);
            crate::hud::use_ability(&mut world, ability, &format!("ability {ability}"), on_self, selected.0);
        } else {
            debug!("gui: unhandled message {message}");
        }
    }
}
