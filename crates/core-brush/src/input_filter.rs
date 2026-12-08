//! Low-latency pointer stabilisation for raster brush input.
//!
//! The One-Euro filter adapts its cutoff to pointer speed: slow movement is
//! smoothed more strongly, while fast movement raises the cutoff to reduce lag.
//! Callers should reset the filter at every stroke boundary.

use std::f32::consts::TAU;

/// Tuning parameters for the One-Euro pointer filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneEuroConfig {
    /// Minimum signal cutoff in hertz. Lower values smooth slow movement more.
    pub min_cutoff_hz: f32,
    /// Speed coefficient: higher values reduce lag during fast movement.
    pub beta: f32,
    /// Cutoff used to smooth the estimated pointer velocity.
    pub derivative_cutoff_hz: f32,
}

impl OneEuroConfig {
    /// Maps the editor's 0..=10 stabilizer control to a low-latency One-Euro
    /// configuration. Level zero is effectively unfiltered; higher levels
    /// smooth slow hand motion more strongly while beta preserves fast strokes.
    pub fn from_stabilizer_level(level: u8) -> Self {
        let level = level.min(10) as f32;
        if level == 0.0 {
            return Self {
                min_cutoff_hz: 1_000.0,
                beta: 1.0,
                derivative_cutoff_hz: 1.0,
            };
        }

        let amount = level / 10.0;
        Self {
            min_cutoff_hz: 4.0 - amount * 3.55,
            beta: 0.02 + amount * 0.10,
            derivative_cutoff_hz: 1.0,
        }
    }
}

impl Default for OneEuroConfig {
    fn default() -> Self {
        Self {
            min_cutoff_hz: 1.0,
            beta: 0.02,
            derivative_cutoff_hz: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct OneEuroScalar {
    config: OneEuroConfig,
    previous_raw: Option<f32>,
    filtered_value: f32,
    filtered_derivative: f32,
}

impl OneEuroScalar {
    fn new(config: OneEuroConfig) -> Self {
        Self {
            config,
            previous_raw: None,
            filtered_value: 0.0,
            filtered_derivative: 0.0,
        }
    }

    fn reset(&mut self) {
        self.previous_raw = None;
        self.filtered_value = 0.0;
        self.filtered_derivative = 0.0;
    }

    fn filter(&mut self, value: f32, dt_seconds: f32) -> f32 {
        let Some(previous_raw) = self.previous_raw else {
            self.previous_raw = Some(value);
            self.filtered_value = value;
            self.filtered_derivative = 0.0;
            return value;
        };

        let raw_derivative = (value - previous_raw) / dt_seconds;
        let derivative_alpha = smoothing_alpha(self.config.derivative_cutoff_hz, dt_seconds);
        self.filtered_derivative =
            low_pass(self.filtered_derivative, raw_derivative, derivative_alpha);

        let cutoff = (self.config.min_cutoff_hz
            + self.config.beta * self.filtered_derivative.abs())
        .clamp(0.01, 1_000.0);
        let value_alpha = smoothing_alpha(cutoff, dt_seconds);
        self.filtered_value = low_pass(self.filtered_value, value, value_alpha);
        self.previous_raw = Some(value);
        self.filtered_value
    }
}

/// Two-dimensional One-Euro filter for canvas pointer coordinates.
///
/// The filter has no allocation or external dependency and is suitable for
/// running on the input/UI thread. Invalid positions are rejected without
/// changing filter state. Invalid frame deltas use a conservative 60 Hz step.
#[derive(Debug, Clone, Copy)]
pub struct OneEuroFilter2D {
    x: OneEuroScalar,
    y: OneEuroScalar,
}

impl Default for OneEuroFilter2D {
    fn default() -> Self {
        Self::new(OneEuroConfig::default())
    }
}

impl OneEuroFilter2D {
    /// Constructs a filter, sanitising untrusted tuning values to finite ranges.
    pub fn new(config: OneEuroConfig) -> Self {
        let defaults = OneEuroConfig::default();
        let config = OneEuroConfig {
            min_cutoff_hz: finite_clamp(
                config.min_cutoff_hz,
                defaults.min_cutoff_hz,
                0.01,
                1_000.0,
            ),
            beta: finite_clamp(config.beta, defaults.beta, 0.0, 1_000.0),
            derivative_cutoff_hz: finite_clamp(
                config.derivative_cutoff_hz,
                defaults.derivative_cutoff_hz,
                0.01,
                1_000.0,
            ),
        };
        Self {
            x: OneEuroScalar::new(config),
            y: OneEuroScalar::new(config),
        }
    }

    /// Clears position and velocity history. The next valid point passes through unchanged.
    pub fn reset(&mut self) {
        self.x.reset();
        self.y.reset();
    }

    /// Filters a physical-pixel position using elapsed seconds since the previous sample.
    ///
    /// Returns `None` for non-finite coordinates and leaves the previous state intact.
    pub fn filter(&mut self, position: [f32; 2], dt_seconds: f32) -> Option<[f32; 2]> {
        if !position[0].is_finite() || !position[1].is_finite() {
            return None;
        }
        let dt = if dt_seconds.is_finite() && dt_seconds > 0.0 {
            dt_seconds.clamp(1.0 / 1_000.0, 0.1)
        } else {
            1.0 / 60.0
        };
        Some([
            self.x.filter(position[0], dt),
            self.y.filter(position[1], dt),
        ])
    }
}

fn finite_clamp(value: f32, fallback: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

fn smoothing_alpha(cutoff_hz: f32, dt_seconds: f32) -> f32 {
    let cutoff = cutoff_hz.clamp(0.01, 1_000.0);
    let tau = 1.0 / (TAU * cutoff);
    (1.0 / (1.0 + tau / dt_seconds)).clamp(0.0, 1.0)
}

fn low_pass(previous: f32, current: f32, alpha: f32) -> f32 {
    alpha.mul_add(current - previous, previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stabilizer_levels_are_bounded_and_monotonic() {
        let off = OneEuroConfig::from_stabilizer_level(0);
        let light = OneEuroConfig::from_stabilizer_level(1);
        let maximum = OneEuroConfig::from_stabilizer_level(10);
        let overflow = OneEuroConfig::from_stabilizer_level(u8::MAX);

        assert!(off.min_cutoff_hz > light.min_cutoff_hz);
        assert!(light.min_cutoff_hz > maximum.min_cutoff_hz);
        assert_eq!(maximum, overflow);
        assert!(maximum.min_cutoff_hz.is_finite());
        assert!(maximum.beta.is_finite());
    }

    #[test]
    fn first_position_passes_through_and_reset_restarts_filter() {
        let mut filter = OneEuroFilter2D::default();
        assert_eq!(filter.filter([12.5, 40.0], 1.0 / 60.0), Some([12.5, 40.0]));
        assert!(filter.filter([14.0, 42.0], 1.0 / 60.0).unwrap()[0] < 14.0);

        filter.reset();
        assert_eq!(filter.filter([14.0, 42.0], 1.0 / 60.0), Some([14.0, 42.0]));
    }

    #[test]
    fn suppresses_low_speed_coordinate_jitter() {
        let mut filter = OneEuroFilter2D::default();
        let _ = filter.filter([100.0, 100.0], 1.0 / 60.0);
        let mut maximum_deviation = 0.0_f32;

        for index in 0..40 {
            let noise = if index % 2 == 0 { 1.0 } else { -1.0 };
            let output = filter
                .filter([100.0 + noise, 100.0 + noise], 1.0 / 60.0)
                .unwrap();
            maximum_deviation = maximum_deviation.max((output[0] - 100.0).abs());
            maximum_deviation = maximum_deviation.max((output[1] - 100.0).abs());
        }

        assert!(
            maximum_deviation < 0.5,
            "jitter remained {maximum_deviation}px"
        );
    }

    #[test]
    fn higher_beta_tracks_fast_movement_with_less_lag() {
        let mut responsive = OneEuroFilter2D::new(OneEuroConfig {
            beta: 0.1,
            ..OneEuroConfig::default()
        });
        let mut smooth_only = OneEuroFilter2D::new(OneEuroConfig {
            beta: 0.0,
            ..OneEuroConfig::default()
        });

        let _ = responsive.filter([0.0, 0.0], 1.0 / 60.0);
        let _ = smooth_only.filter([0.0, 0.0], 1.0 / 60.0);
        let mut responsive_x = 0.0;
        let mut smooth_only_x = 0.0;
        for index in 1..=5 {
            let position = [index as f32 * 20.0, 0.0];
            responsive_x = responsive.filter(position, 1.0 / 60.0).unwrap()[0];
            smooth_only_x = smooth_only.filter(position, 1.0 / 60.0).unwrap()[0];
        }

        assert!(
            responsive_x > smooth_only_x,
            "adaptive filter {responsive_x}px should track ahead of fixed filter {smooth_only_x}px"
        );
    }

    #[test]
    fn invalid_positions_do_not_poison_filter_state() {
        let mut filter = OneEuroFilter2D::default();
        let _ = filter.filter([4.0, 8.0], 1.0 / 60.0);
        assert_eq!(filter.filter([f32::NAN, 10.0], 1.0 / 60.0), None);
        let output = filter.filter([5.0, 9.0], f32::NAN).unwrap();
        assert!(output[0].is_finite() && output[1].is_finite());
    }
}
