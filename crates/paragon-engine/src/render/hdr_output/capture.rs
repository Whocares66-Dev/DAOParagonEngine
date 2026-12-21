//! Bevy's primary-window screenshot pass requires its private SurfaceData. Read the actual
//! drawable after the camera submissions, before present, including the HUD and display ramp.
use super::{HdrOutputState, hdr10::Hdr10, surface::Presentation};
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue};
use bevy::render::view::ExtractedWindow;
use bevy::render::view::screenshot::{Captured, Capturing, Screenshot, ScreenshotCaptured};
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use bevy::window::{PrimaryWindow, WindowRef};
use std::sync::{Arc, Mutex};

#[derive(Resource, Default)]
pub(super) struct Pending(pub(super) Vec<Entity>);

enum CaptureOutcome {
    Captured(Box<ScreenshotCaptured>),
    Failed(Entity),
}

#[derive(Resource, Clone, Default)]
struct Completed(Arc<Mutex<Vec<CaptureOutcome>>>);

fn push_failed(done: &Mutex<Vec<CaptureOutcome>>, entities: impl IntoIterator<Item = Entity>) {
    let mut queue = done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    queue.extend(entities.into_iter().map(CaptureOutcome::Failed));
}

pub(super) fn register(app: &mut App) {
    let completed = Completed::default();
    app.insert_resource(completed.clone())
        .add_systems(Last, intercept.after(crate::frame::LastPhase::Screenshot))
        .add_systems(Update, deliver);
    #[cfg(feature = "remote")]
    app.add_systems(
        bevy::remote::RemoteLast,
        intercept.after(bevy::remote::RemoteSystems::ProcessRequests),
    );
    app.sub_app_mut(RenderApp)
        .insert_resource(completed)
        .init_resource::<Pending>()
        .add_systems(ExtractSchedule, extract)
        .add_systems(RenderGraph, capture.in_set(RenderGraphSystems::Finish));
}

// Mark requests after display selection, including shots queued during startup
// or in the same frame as the graphics option changed.
fn intercept(
    shots: Query<(Entity, &Screenshot), Without<Capturing>>,
    primary: Query<Entity, With<PrimaryWindow>>,
    output: Res<Presentation>,
    mut commands: Commands,
) {
    if !output.managed() {
        return;
    }
    let Ok(id) = primary.single() else { return };
    for (entity, shot) in &shots {
        if let RenderTarget::Window(window) = shot.0
            && window.normalize(Some(id)) == WindowRef::Primary.normalize(Some(id))
        {
            commands.entity(entity).insert((Capturing, DrawableCapture));
        }
    }
}

#[derive(Component)]
struct DrawableCapture;

fn extract(mut pending: ResMut<Pending>, shots: Extract<Query<Entity, Added<DrawableCapture>>>) {
    pending.0.extend(shots.iter());
}

fn deliver(completed: Res<Completed>, mut commands: Commands) {
    let outcomes: Vec<_> = completed
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .drain(..)
        .collect();
    for outcome in outcomes {
        match outcome {
            CaptureOutcome::Captured(shot) => {
                if let Ok(mut entity) = commands.get_entity(shot.entity) {
                    entity.insert(Captured);
                    commands.trigger(*shot);
                }
            }
            CaptureOutcome::Failed(entity) => {
                commands.entity(entity).try_despawn();
            }
        }
    }
}

fn capture(
    mut pending: ResMut<Pending>,
    presentation: Res<Presentation>,
    output: Res<HdrOutputState>,
    windows: Query<&ExtractedWindow, With<PrimaryWindow>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    completed: Res<Completed>,
    hdr10: Res<Hdr10>,
) {
    if pending.0.is_empty() {
        return;
    }
    if !presentation.managed() {
        push_failed(&completed.0, pending.0.drain(..));
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Some(frame) = &window.swap_chain_texture else {
        return;
    };
    let texture = hdr10.drawn(&frame.texture);
    let size = texture.size();
    let format = output.surface_format();
    debug_assert_eq!(texture.format(), format);
    let Some(block_size) = format.block_copy_size(None) else {
        warn!("HDR screenshot failed: unsupported surface format {format:?}");
        push_failed(&completed.0, pending.0.drain(..));
        return;
    };
    let width = size.width as usize * block_size as usize;
    let stride = RenderDevice::align_copy_bytes_per_row(width);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("HDR drawable capture"),
        size: stride as u64 * u64::from(size.height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(stride as u32),
                ..default()
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let done = completed.0.clone();
    let entities = std::mem::take(&mut pending.0);
    let mapped = buffer.clone();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        if let Err(error) = result {
            warn!("HDR screenshot failed: {error}");
            push_failed(&done, entities);
            return;
        }
        let data: Vec<u8> = {
            let Ok(bytes) = mapped.slice(..).get_mapped_range() else {
                warn!("HDR screenshot failed: mapped buffer range unavailable");
                mapped.unmap();
                push_failed(&done, entities);
                return;
            };
            bytes
                .chunks_exact(stride)
                .flat_map(|row| &row[..width])
                .copied()
                .collect()
        };
        mapped.unmap();
        let image = Image::new(
            size,
            wgpu::TextureDimension::D2,
            data,
            format,
            RenderAssetUsages::MAIN_WORLD,
        );
        let mut shots = done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for entity in entities {
            shots.push(CaptureOutcome::Captured(Box::new(ScreenshotCaptured {
                entity,
                image: image.clone(),
            })));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn_primary_shot(mut commands: Commands) {
        commands.spawn(Screenshot::primary_window());
    }

    #[test]
    fn intercepts_primary_window_screenshots_spawned_in_last_screenshot_phase() {
        let mut app = App::new();
        app.insert_resource(Presentation::managed_for_test());
        app.world_mut().spawn(PrimaryWindow);
        app.add_systems(
            Last,
            (
                spawn_primary_shot.in_set(crate::frame::LastPhase::Screenshot),
                intercept.after(crate::frame::LastPhase::Screenshot),
            ),
        );
        app.world_mut().run_schedule(Last);

        let mut shots = app
            .world_mut()
            .query::<(&Screenshot, Option<&Capturing>, Option<&DrawableCapture>)>();
        let entries: Vec<_> = shots.iter(app.world()).collect();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0].1.is_some(),
            "screenshot spawned in LastPhase::Screenshot must be marked Capturing"
        );
        assert!(
            entries[0].2.is_some(),
            "screenshot spawned in LastPhase::Screenshot must be marked DrawableCapture"
        );
    }

    #[cfg(feature = "remote")]
    #[test]
    fn intercepts_primary_window_screenshots_spawned_in_remote_last() {
        let mut app = App::new();
        app.insert_resource(Presentation::managed_for_test());
        app.world_mut().spawn(PrimaryWindow);
        app.add_systems(
            bevy::remote::RemoteLast,
            (
                spawn_primary_shot.in_set(bevy::remote::RemoteSystems::ProcessRequests),
                intercept.after(bevy::remote::RemoteSystems::ProcessRequests),
            ),
        );
        app.world_mut().run_schedule(bevy::remote::RemoteLast);

        let mut shots = app
            .world_mut()
            .query::<(&Screenshot, Option<&Capturing>, Option<&DrawableCapture>)>();
        let entries: Vec<_> = shots.iter(app.world()).collect();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0].1.is_some(),
            "remote screenshot must be marked Capturing before ExtractSchedule"
        );
        assert!(
            entries[0].2.is_some(),
            "remote screenshot must be marked DrawableCapture before ExtractSchedule"
        );
    }

    #[test]
    fn failed_capture_despawns_capturing_entity_instead_of_leaking_it() {
        #[derive(Resource, Default)]
        struct Delivered(usize);

        let mut app = App::new();
        let completed = Completed::default();
        app.insert_resource(completed.clone())
            .init_resource::<Delivered>()
            .add_systems(Update, deliver);

        let failed_entity = app
            .world_mut()
            .spawn((Screenshot::primary_window(), Capturing, DrawableCapture))
            .observe(|_shot: On<ScreenshotCaptured>, mut count: ResMut<Delivered>| {
                count.0 += 1;
            })
            .id();
        let ok_entity = app
            .world_mut()
            .spawn((Screenshot::primary_window(), Capturing, DrawableCapture))
            .observe(|_shot: On<ScreenshotCaptured>, mut count: ResMut<Delivered>| {
                count.0 += 1;
            })
            .id();
        let gone_entity = app
            .world_mut()
            .spawn((Screenshot::primary_window(), Capturing, DrawableCapture))
            .id();
        app.world_mut().despawn(gone_entity);

        push_failed(&completed.0, [failed_entity]);
        completed
            .0
            .lock()
            .unwrap()
            .push(CaptureOutcome::Captured(Box::new(ScreenshotCaptured {
                entity: ok_entity,
                image: Image::default(),
            })));
        completed
            .0
            .lock()
            .unwrap()
            .push(CaptureOutcome::Captured(Box::new(ScreenshotCaptured {
                entity: gone_entity,
                image: Image::default(),
            })));

        app.update();

        assert!(
            app.world().get_entity(failed_entity).is_err(),
            "failed screenshot entity must be despawned instead of staying stuck with Capturing"
        );
        assert!(app.world().get::<Captured>(ok_entity).is_some());
        assert_eq!(app.world().resource::<Delivered>().0, 1);
    }
}
