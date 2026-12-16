//! Musical time: ticks, steps, swing and quantize.
//!
//! Everything is measured in ticks: 96 per quarter note, 24 per 1/16 step.

pub const TICKS_PER_QUARTER: u32 = 96;
pub const TICKS_PER_STEP: u32 = 24;
pub const STEPS_PER_BAR: u32 = 16;
pub const TICKS_PER_BAR: u32 = 384;

/// How many audio samples one tick lasts at this tempo.
pub fn samples_per_tick(sample_rate: f32, bpm: f32) -> f64 {
    sample_rate as f64 * 60.0 / (bpm as f64 * TICKS_PER_QUARTER as f64)
}

/// Ticks in one eighth note, the span swing works within.
const SWING_SPAN: f64 = (TICKS_PER_STEP * 2) as f64;

/// Where the second sixteenth of each eighth lands: 24 (straight) to 36 (full swing).
fn swung_midpoint(swing: f32) -> f64 {
    TICKS_PER_STEP as f64 + 0.5 * TICKS_PER_STEP as f64 * swing.clamp(0.0, 1.0) as f64
}

/// Maps a straight tick position to where it lands with swing applied.
pub fn swing_tick(tick: f64, swing: f32) -> f64 {
    let base = (tick / SWING_SPAN).floor() * SWING_SPAN;
    let t = tick - base;
    let mid = swung_midpoint(swing);
    let step = TICKS_PER_STEP as f64;
    let swung = if t < step {
        t * mid / step
    } else {
        mid + (t - step) * (SWING_SPAN - mid) / step
    };
    base + swung
}

/// The exact inverse of [`swing_tick`].
pub fn unswing_tick(tick: f64, swing: f32) -> f64 {
    let base = (tick / SWING_SPAN).floor() * SWING_SPAN;
    let t = tick - base;
    let mid = swung_midpoint(swing);
    let step = TICKS_PER_STEP as f64;
    let straight = if t < mid {
        t * step / mid
    } else {
        step + (t - mid) * step / (SWING_SPAN - mid)
    };
    base + straight
}

/// Rounds a tick position to the nearest 1/16 step (ties round up).
pub fn quantize_tick(tick: f64) -> u32 {
    let steps = (tick / TICKS_PER_STEP as f64).round().max(0.0);
    steps as u32 * TICKS_PER_STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_constants() {
        assert_eq!((TICKS_PER_BAR, TICKS_PER_STEP), (384, 24));
    }

    #[test]
    fn zero_swing_is_identity() {
        for t in [0.0, 12.0, 24.0, 47.0, 96.0] {
            assert_eq!(swing_tick(t, 0.0), t);
        }
    }

    #[test]
    fn full_swing_moves_offbeat_sixteenth_to_75_percent() {
        assert_eq!(swing_tick(24.0, 1.0), 36.0);
        assert_eq!(swing_tick(48.0, 1.0), 48.0);
        assert_eq!(swing_tick(72.0, 1.0), 84.0);
        assert_eq!(swing_tick(12.0, 1.0), 18.0);
    }

    #[test]
    fn unswing_inverts_swing() {
        for s in [0.0, 0.3, 1.0] {
            for t in [0.0, 5.0, 24.0, 30.0, 47.9, 383.0] {
                assert!((unswing_tick(swing_tick(t, s), s) - t).abs() < 1e-6, "s={s} t={t}");
            }
        }
    }

    #[test]
    fn quantize_rounds_to_nearest_step() {
        assert_eq!((quantize_tick(11.9), quantize_tick(12.0), quantize_tick(35.0)), (0, 24, 24));
    }

    #[test]
    fn samples_per_tick_at_120() {
        assert_eq!(samples_per_tick(48_000.0, 120.0), 250.0);
    }
}
