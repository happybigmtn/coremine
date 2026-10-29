use ratatui::layout::{Offset, Rect};
use std::time::Duration;
use tachyonfx::Interpolation;

/// Current semantic regions, rederived by the caller after layout or resize.
#[derive(Clone, Copy, Debug)]
pub struct AnchorPath {
    pub from: Rect,
    pub to: Rect,
    /// Quadratic control point's offset from the midpoint, in terminal cells.
    pub bend: Offset,
}

impl AnchorPath {
    /// Projects a centre-to-centre path without snapping before the final rasterization.
    ///
    /// Args: `progress` is eased travel progress, clamped to the endpoint interval.
    /// Returns: Fractional cell coordinates, or None for an absent semantic region.
    pub fn project(self, progress: f32) -> Option<(f64, f64)> {
        if self.from.is_empty() || self.to.is_empty() || !progress.is_finite() {
            return None;
        }
        let centre = |r: Rect| {
            (
                f64::from(r.x) + f64::from(r.width - 1) / 2.0,
                f64::from(r.y) + f64::from(r.height - 1) / 2.0,
            )
        };
        let (a, b) = (centre(self.from), centre(self.to));
        let t = f64::from(progress.clamp(0.0, 1.0));
        let arc = 2.0 * t * (1.0 - t);
        Some((
            a.0 + (b.0 - a.0) * t + arc * f64::from(self.bend.x),
            a.1 + (b.1 - a.1) * t + arc * f64::from(self.bend.y),
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionState {
    Active,
    Complete,
    Cancelled,
}

/// One consumed cue's progress. Drawing only borrows this value and cannot rearm it.
#[derive(Clone, Debug)]
pub struct Motion {
    duration: Duration,
    elapsed: Duration,
    easing: Interpolation,
    state: MotionState,
    progress: f32,
}

impl Motion {
    /// Creates a cue from a caller-authorized public event; zero duration completes immediately.
    pub fn new(duration: Duration, easing: Interpolation) -> Self {
        Self {
            duration,
            elapsed: Duration::ZERO,
            easing,
            progress: 0.0,
            state: if duration.is_zero() {
                MotionState::Complete
            } else {
                MotionState::Active
            },
        }
    }

    /// Accepts absolute cue age from the caller's clock; backwards samples cannot rewind.
    ///
    /// Returns: True exactly once when this call reaches the natural endpoint.
    pub fn advance_to(&mut self, elapsed: Duration) -> bool {
        if self.state != MotionState::Active {
            return false;
        }
        self.elapsed = self.elapsed.max(elapsed).min(self.duration);
        let fraction = (self.elapsed.as_secs_f64() / self.duration.as_secs_f64()) as f32;
        self.progress = self
            .progress
            .max(self.easing.alpha(fraction).clamp(0.0, 1.0));
        if self.elapsed < self.duration {
            return false;
        }
        self.state = MotionState::Complete;
        true
    }

    /// Retires transient geometry on skip, reduced motion, missing anchors or game switch.
    /// The caller's persistent public snapshot supplies the endpoint immediately.
    pub fn cancel(&mut self) {
        if self.state == MotionState::Active {
            self.state = MotionState::Cancelled;
        }
    }

    pub fn state(&self) -> MotionState {
        self.state
    }

    /// Samples eased progress using TachyonFX; terminal states always return the endpoint.
    pub fn progress(&self) -> f32 {
        if self.state != MotionState::Active {
            return 1.0;
        }
        self.progress
    }
}
