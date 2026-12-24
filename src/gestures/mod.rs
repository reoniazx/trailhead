//! Opt-in webcam navigation. Only landmark-derived positions reach the render thread.
mod camera;
mod model;

use bevy::prelude::*;
use nokhwa::pixel_format::RgbFormat;
use std::{
    error::Error,
    path::Path,
    sync::{Arc, Mutex, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Component)]
pub struct Status;
pub const OFF: &str = "[/] Enable hand controls";
const READY: &str = "[/] On    Palm pan   Pinch orbit";
const TIMEOUT: Duration = Duration::from_millis(220);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Pan,
    Orbit,
}

type Pose = (Mode, Vec2);

fn classify(points: [(i32, i32); 21], height: u32, previous: Option<Mode>) -> Option<Pose> {
    let p = points.map(|(x, y)| Vec2::new(x as f32, y as f32));
    let width = p[5].distance(p[17]);
    if width < height as f32 * 0.06 {
        return None;
    }
    let center = (p[0] + p[5] + p[9] + p[13] + p[17]) / 5.;
    let gap = p[4].distance(p[8]) / width;
    let extended = |i: usize| p[i].distance(p[0]) > p[i - 2].distance(p[0]) + width * 0.22;
    // Hysteresis keeps a held pinch from flickering. Require an extended
    // finger to distinguish it from a resting fist.
    let pinch_limit = if previous == Some(Mode::Orbit) {
        0.48
    } else {
        0.32
    };
    let mode = if gap < pinch_limit && [12, 16, 20].into_iter().any(extended) {
        Mode::Orbit
    } else if gap > 0.58 && [8, 12, 16, 20].into_iter().all(extended) {
        Mode::Pan
    } else {
        return None;
    };
    // Use one unit for both axes so the aspect ratio doesn't skew motion.
    Some((mode, center / height as f32))
}

#[derive(Default)]
struct Filter {
    mode: Option<Mode>,
    count: u8,
    smooth: Vec2,
    anchor: Vec2,
    pending: Vec2,
}

impl Filter {
    // Spread each measured displacement across render frames. Never extrapolate.
    fn advance(&mut self, dt: f32) -> Option<Pose> {
        if self.pending == Vec2::ZERO {
            return None;
        }
        let delta = if self.pending.length() < 0.0001 {
            self.pending
        } else {
            self.pending * (1. - (-dt / 0.032).exp())
        };
        self.pending -= delta;
        Some((self.mode?, delta))
    }

    fn step(&mut self, (mode, point): Pose) -> Option<Pose> {
        if self.mode != Some(mode) || point.distance(self.smooth) > 0.21 {
            self.pending = Vec2::ZERO;
            self.mode = Some(mode);
            self.count = 1;
            self.smooth = point;
            self.anchor = point;
            return None;
        }
        self.smooth = self.smooth.lerp(point, 0.48);
        self.count = self.count.saturating_add(1);
        if self.count < 3 {
            self.anchor = self.smooth;
            return None;
        }
        // Keep a small radius of slack around the anchor. Slow deliberate
        // movements accumulate, while stationary noise stays inside it.
        let offset = self.smooth - self.anchor;
        let delta = offset - offset.clamp_length_max(0.009);
        self.anchor += delta;
        Some((mode, delta.clamp_length_max(0.065)))
    }
}

struct Sample {
    at: Instant,
    pose: Option<Pose>,
    reset: bool,
}
type Slot = Mutex<Option<Sample>>;

fn capture(slot: Weak<Slot>) -> Result<(), Box<dyn Error>> {
    let mut model = model::HandModel::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("models"))?;
    let mut camera = camera::open_camera()?;
    if slot.strong_count() == 0 {
        return Ok(());
    }
    camera.open_stream()?;
    let mut previous = None;
    while slot.strong_count() != 0 {
        let frame = camera.frame()?;
        let at = Instant::now();
        let mut rgb = frame.decode_image::<RgbFormat>()?;
        image::imageops::flip_horizontal_in_place(&mut rgb);
        let predictions = model.predict(&rgb)?;
        let pose = match predictions.as_slice() {
            [hand] => hand
                .landmarks
                .and_then(|p| classify(p, rgb.height(), previous)),
            _ => None,
        };
        let Some(slot) = slot.upgrade() else { break };
        let mut latest = slot.lock().unwrap();
        // Preserve a release even when the renderer skips intervening frames.
        let mode = pose.map(|p| p.0);
        let reset = previous != mode || latest.as_ref().is_some_and(|s| s.reset);
        *latest = Some(Sample { at, pose, reset });
        previous = mode;
    }
    camera.stop_stream()?;
    Ok(())
}

pub struct Hands {
    slot: Option<Arc<Slot>>,
    worker: Option<JoinHandle<Result<(), String>>>,
    filter: Filter,
    last: Option<Instant>,
    pub message: &'static str,
}
impl Default for Hands {
    fn default() -> Self {
        Self {
            slot: None,
            worker: None,
            filter: default(),
            last: None,
            message: OFF,
        }
    }
}
impl Hands {
    pub fn poll(&mut self, toggle: bool, available: bool, dt: f32) -> Option<Pose> {
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            let result = self.worker.take().unwrap().join();
            self.message = if self.slot.take().is_some() {
                warn!("Hand tracking stopped: {result:?}");
                "[/] Camera error   Retry"
            } else {
                OFF
            };
        }
        if toggle {
            self.filter = default();
            self.last = None;
            if self.slot.take().is_some() {
                self.message = "[/] Stopping camera";
            } else if self.worker.is_none() {
                let slot = Arc::new(Slot::default());
                let weak = Arc::downgrade(&slot);
                self.worker = Some(thread::spawn(move || {
                    capture(weak).map_err(|e| e.to_string())
                }));
                self.slot = Some(slot);
                self.message = "[/] Starting camera";
            }
        }
        let slot = self.slot.as_ref()?;
        let sample = slot.lock().unwrap().take();
        if !available || self.last.is_some_and(|t| t.elapsed() > TIMEOUT) {
            self.filter = default();
            self.message = "[/] Tracking paused";
            if !available {
                return None;
            }
        }
        let Some(sample) = sample else {
            return self.filter.advance(dt);
        };
        self.last = Some(sample.at);
        self.message = READY;
        if sample.reset || sample.at.elapsed() > TIMEOUT || sample.pose.is_none() {
            self.filter = default();
        }
        if sample.at.elapsed() > TIMEOUT {
            return None;
        }
        let motion = self.filter.step(sample.pose?)?;
        self.message = match motion.0 {
            Mode::Pan => "[/] Panning   Fist to release",
            Mode::Orbit => "[/] Orbiting   Fist to release",
        };
        self.filter.pending += motion.1;
        self.filter.advance(dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestures_use_relative_spacing_and_release_on_fist() {
        let mut p = [(100, 200); 21];
        p[5] = (60, 140);
        p[17] = (140, 140);
        for i in [8, 12, 16, 20] {
            p[i - 2] = (100, 100);
            p[i] = (100, 50);
        }
        p[4] = (20, 120);
        assert_eq!(classify(p, 480, None).unwrap().0, Mode::Pan);
        p[4] = (110, 50);
        assert_eq!(classify(p, 480, None).unwrap().0, Mode::Orbit);
        p[4] = (130, 50);
        assert!(classify(p, 480, None).is_none());
        assert_eq!(classify(p, 480, Some(Mode::Orbit)).unwrap().0, Mode::Orbit);
        for i in [8, 12, 16, 20] {
            p[i] = (100, 140);
        }
        p[4] = (110, 140);
        assert!(classify(p, 480, Some(Mode::Orbit)).is_none());
    }

    #[test]
    fn suppress_jitter_and_reanchor_on_switch_or_jump() {
        let mut filter = Filter::default();
        for i in 0..50 {
            let jitter = if i % 2 == 0 { 0.004 } else { -0.004 };
            if let Some((_, delta)) = filter.step((Mode::Pan, Vec2::splat(jitter))) {
                assert_eq!(delta, Vec2::ZERO);
            }
        }
        let (_, delta) = filter.step((Mode::Pan, Vec2::X * 0.18)).unwrap();
        assert!(delta.x > 0. && delta.length() < 0.066);
        assert!(filter.step((Mode::Pan, Vec2::ONE)).is_none());
        assert!(filter.step((Mode::Orbit, Vec2::ONE)).is_none());
        assert!(filter.step((Mode::Orbit, Vec2::ONE)).is_none());
        assert_eq!(filter.step((Mode::Orbit, Vec2::ONE)).unwrap().1, Vec2::ZERO);
    }

    #[test]
    fn rendering_consumes_only_measured_motion() {
        let mut filter = Filter {
            mode: Some(Mode::Orbit),
            pending: Vec2::X * 0.04,
            ..default()
        };
        let mut total = 0.;
        for _ in 0..60 {
            if let Some((_, delta)) = filter.advance(1. / 60.) {
                assert!(delta.x < 0.04);
                total += delta.x;
            }
        }
        assert!((total - 0.04).abs() < 0.00001);
        assert!(filter.advance(0.016).is_none());
    }

    #[test]
    fn loss_and_stale_samples_cancel_drag() {
        let slot = Arc::new(Slot::default());
        let mut hands = Hands {
            slot: Some(slot.clone()),
            ..default()
        };
        let mut feed = |x: Option<f32>, age| {
            *slot.lock().unwrap() = Some(Sample {
                at: Instant::now() - age,
                pose: x.map(|v| (Mode::Pan, Vec2::X * v)),
                reset: false,
            });
            hands.poll(false, true, 0.016)
        };
        for age in [Duration::ZERO, TIMEOUT] {
            feed(Some(0.), Duration::ZERO);
            feed(Some(0.), Duration::ZERO);
            assert!(feed(Some(0.1), Duration::ZERO).is_some());
            assert!(feed((age == TIMEOUT).then_some(0.15), age).is_none());
            assert!(feed(Some(0.15), Duration::ZERO).is_none());
        }
    }

    #[test]
    fn models_load_and_ignore_blank_frame() {
        let mut detector = model::HandModel::load(Path::new("models")).unwrap();
        assert!(
            detector
                .predict(&image::RgbImage::new(640, 480))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    #[ignore = "requires the Computer_Vision example photo"]
    fn sample_photo() {
        let mut detector = model::HandModel::load(Path::new("models")).unwrap();
        let frame = image::open("../../Coding/Computer_Vision/assages/photo/hand.jpg")
            .unwrap()
            .thumbnail(640, 480)
            .into_rgb8();
        let results = detector.predict(&frame).unwrap();
        assert_eq!(results.len(), 1);
        let points = results[0].landmarks.unwrap();
        // The sample is pointing, which must leave the map stationary.
        assert!(classify(points, frame.height(), None).is_none());
    }
}
