use crate::world::level::pictures::{PictureStats, picture_hash, report_pictures};
use bevy::prelude::*;
use std::fmt::Write;

/// When the process began its work, for the load report.
#[derive(Resource)]
pub(super) struct ProcessStart(pub(super) std::time::Instant);

/// PARAGON_PROFILE: the load phases' table once the first frame has begun, and each frame over a quarter of a second
/// in the first minute (the pipelines compiling, the assets reaching the GPU).
pub(super) fn load_report(
    mut frames: Local<u32>,
    time: Res<Time<Real>>,
    images: Res<Assets<Image>>,
    start: Res<ProcessStart>,
    mut picture_stats: ResMut<PictureStats>,
) {
    if !paragon_assets::profile::enabled() {
        return;
    }
    let at = start.0.elapsed().as_secs_f32();
    if *frames == 0 {
        info!(
            "first frame begins {at:.2} s after the index began
{}",
            paragon_assets::profile::take_report()
        );
        // What the load made, as one number: every picture's size, format and bytes, in no order; a figure's bake
        // shared with another figure's counted as often as it was asked for (world::level::pictures::PictureStats).
        let sum = images
            .iter()
            .fold(0u64, |sum, (_, image)| sum.wrapping_add(picture_hash(image)));
        picture_stats.record_reused_bakes = false;
        let (reused, sum) = std::mem::take(&mut picture_stats.reused_bakes)
            .into_iter()
            .filter_map(|id| images.get(id))
            .fold((0, sum), |(count, sum), image| {
                (count + 1, sum.wrapping_add(picture_hash(image)))
            });
        info!(
            "{} pictures ({reused} of them shared bakes asked again), hash {sum:016x}",
            images.len() + reused
        );
        report_pictures(&picture_stats, "at the first frame");
    } else if time.delta_secs() > 0.25 && at < 120.0 {
        info!("frame {} took {:.2} s (at {at:.1} s)", *frames, time.delta_secs());
        info!("{}", paragon_assets::profile::take_report());
    }
    *frames += 1;
}

/// PARAGON_PROFILE: a schedule between two of the main schedule's, to time what runs between marks.
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Mark(&'static str);

/// Timing shared by the profiling schedules within one app.
#[derive(Resource, Default)]
struct StageTimings {
    last: Option<std::time::Instant>,
    sums: Vec<(&'static str, f64)>,
    frames: u32,
    line: String,
}

/// PARAGON_PROFILE: logs a main schedule that took over a quarter of a second, by the marks about it.
fn stage_marks(app: &mut App) {
    use bevy::app::{First, Last, PostUpdate, PreUpdate, Update};
    use bevy::ecs::schedule::ScheduleLabel;
    fn mark(app: &mut App, after: impl ScheduleLabel + Clone, name: &'static str) {
        app.add_schedule(Schedule::new(Mark(name)));
        app.add_systems(Mark(name), move |mut timings: ResMut<StageTimings>| {
            let StageTimings {
                last,
                sums,
                frames,
                line,
            } = &mut *timings;
            let now = std::time::Instant::now();
            if let Some(before) = last.replace(now) {
                let took = now.duration_since(before).as_secs_f32();
                if took > 0.25 {
                    info!("{name} came {took:.2} s after the mark before");
                }
                match sums.iter_mut().find(|(n, _)| *n == name) {
                    Some(entry) => entry.1 += f64::from(took),
                    None => sums.push((name, f64::from(took))),
                }
                if name == "after Last" {
                    *frames += 1;
                    if *frames >= 120 {
                        line.clear();
                        for (name, took) in sums.iter() {
                            if !line.is_empty() {
                                line.push_str(", ");
                            }
                            write!(line, "{name} {:.2} ms", took * 1000.0 / f64::from(*frames))
                                .expect("writing to a String");
                        }
                        info!("stages, mean of {} frames: {line}", *frames);
                        sums.clear();
                        *frames = 0;
                    }
                }
            }
        });
        app.world_mut()
            .resource_mut::<bevy::app::MainScheduleOrder>()
            .insert_after(after, Mark(name));
    }
    app.init_resource::<StageTimings>();
    mark(app, First, "after First");
    mark(app, PreUpdate, "after PreUpdate");
    mark(app, Update, "after Update");
    mark(app, PostUpdate, "after PostUpdate");
    mark(app, Last, "after Last");
}

/// PARAGON_PROFILE: the main schedules' marks ([`stage_marks`]) and where the start's time goes outside the phases: the
/// app's plugins made, the renderer waited for, the start-up schedules run.
pub(super) fn add_start_marks(app: &mut App) {
    stage_marks(app);
    let at = |start: Res<ProcessStart>| start.0.elapsed().as_secs_f32();
    app.add_systems(PreStartup, move |start: Res<ProcessStart>| {
        info!("start-up schedules begin {:.2} s after the index began", at(start));
    });
    app.add_systems(PostStartup, move |start: Res<ProcessStart>| {
        info!("start-up schedules end {:.2} s after the index began", at(start));
    });
    let start = app.world().resource::<ProcessStart>();
    info!(
        "the app's plugins built {:.2} s after the index began",
        start.0.elapsed().as_secs_f32()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiling_marks_share_state_within_each_app() {
        let mut first = App::new();
        stage_marks(&mut first);
        let mut second = App::new();
        stage_marks(&mut second);
        first.update();
        let timings = first.world().resource::<StageTimings>();
        assert_eq!(timings.frames, 1);
        assert_eq!(timings.sums.len(), 4);
        assert!(second.world().resource::<StageTimings>().last.is_none());
        second.update();
        assert_eq!(second.world().resource::<StageTimings>().frames, 1);
        for _ in 1..120 {
            first.update();
        }
        let timings = first.world().resource::<StageTimings>();
        assert_eq!(timings.frames, 0);
        assert!(timings.sums.is_empty());
        assert_eq!(second.world().resource::<StageTimings>().frames, 1);
    }
}
