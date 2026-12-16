//! How knob positions turn into sound settings.

use crate::music::timing::TICKS_PER_QUARTER;
use crate::project::LfoSync;

/// Scales a preset value: knob 0 → ×0.25, 0.5 → ×1, 1 → ×4.
pub fn knob_scale(knob: f32) -> f32 {
    4.0f32.powf(2.0 * knob.clamp(0.0, 1.0) - 1.0)
}

/// Volume knob to gain, on a curve that feels even to the ear.
pub fn volume_gain(knob: f32) -> f32 {
    let k = knob.clamp(0.0, 1.0);
    k * k
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterMode {
    Bypass,
    LowPass(f32),
    HighPass(f32),
}

/// The track filter knob: centre is off, left sweeps a low-pass down, right sweeps a high-pass up.
pub fn filter_mode(knob: f32) -> FilterMode {
    let k = knob.clamp(-1.0, 1.0);
    if k.abs() < 0.02 {
        FilterMode::Bypass
    } else if k < 0.0 {
        // 20 kHz at the centre down to 100 Hz fully left.
        FilterMode::LowPass(100.0 * 200.0f32.powf(1.0 + k))
    } else {
        // 20 Hz at the centre up to 8 kHz fully right.
        FilterMode::HighPass(20.0 * 400.0f32.powf(k))
    }
}

/// The Resonance knob's left end (flat) and right end (strongly ringing but stable).
pub const FLAT_Q: f32 = 0.7;
pub const MAX_Q: f32 = 10.0;

/// A knob whose centre is a preset's own value: the left half runs `min`→`mid`, the right `mid`→`max`.
/// Returns `mid` exactly at 0.5, so an untouched knob changes nothing.
pub fn centred(knob: f32, min: f32, mid: f32, max: f32) -> f32 {
    let k = knob.clamp(0.0, 1.0);
    // Blending both ends of each half keeps 0, 0.5 and 1 exact.
    let blend = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    if k < 0.5 { blend(min, mid, 2.0 * k) } else { blend(mid, max, 2.0 * k - 1.0) }
}

/// A multiplier reaching `each_side` octaves down at 0 and up at 1; exactly 1.0 at 0.5.
pub fn octaves(knob: f32, each_side: f32) -> f32 {
    (each_side * (2.0 * knob.clamp(0.0, 1.0) - 1.0)).exp2()
}

/// The LFO's speed: a note length at the song's tempo, or its own rate from 0.1 to 20 Hz.
pub fn lfo_hz(sync: LfoSync, rate_knob: f32, bpm: f32) -> f32 {
    match sync.ticks() {
        Some(ticks) => bpm / 60.0 * TICKS_PER_QUARTER as f32 / ticks as f32,
        None => 0.1 * 200.0f32.powf(rate_knob.clamp(0.0, 1.0)),
    }
}

/// Left and right gains for the Pan knob (−1 left, 0 centre, 1 right). Centre leaves both sides
/// untouched; turning one way only turns the other side down.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    // A sine curve: the far side is about 3 dB down halfway, and silent at the end.
    let fade = |x: f32| ((1.0 - x) * std::f32::consts::FRAC_PI_2).sin();
    let p = pan.clamp(-1.0, 1.0);
    if p > 0.0 {
        (fade(p), 1.0)
    } else if p < 0.0 {
        (1.0, fade(-p))
    } else {
        (1.0, 1.0)
    }
}

pub fn midi_to_hz(pitch: f32) -> f32 {
    440.0 * 2.0f32.powf((pitch - 69.0) / 12.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knob_mappings() {
        assert_eq!((knob_scale(0.0), knob_scale(0.5), knob_scale(1.0)), (0.25, 1.0, 4.0));
        assert_eq!(volume_gain(0.5), 0.25);
    }

    #[test]
    fn filter_knob_mapping() {
        assert_eq!(filter_mode(0.0), FilterMode::Bypass);
        assert_eq!(filter_mode(0.01), FilterMode::Bypass);
        assert_eq!(filter_mode(-1.0), FilterMode::LowPass(100.0));
        assert_eq!(filter_mode(1.0), FilterMode::HighPass(8000.0));
        match filter_mode(-0.5) {
            FilterMode::LowPass(hz) => assert!((1000.0..2000.0).contains(&hz)),
            m => panic!("{m:?}"),
        }
    }

    #[test]
    fn centred_knob_mapping() {
        assert_eq!(centred(0.0, 0.7, 2.0, 10.0), 0.7);
        assert_eq!(centred(0.5, 0.7, 2.0, 10.0), 2.0);
        assert_eq!(centred(1.0, 0.7, 2.0, 10.0), 10.0);
        assert!((centred(0.25, 0.7, 2.0, 10.0) - 1.35).abs() < 1e-6);
        assert_eq!(centred(0.2, 0.0, 0.0, 1.0), 0.0, "a preset at the end leaves that half flat");
        assert_eq!(centred(0.5, 0.7, 1.0, 10.0), 1.0, "exact at the centre");
    }

    #[test]
    fn octave_knob_mapping() {
        assert_eq!(octaves(0.5, 3.0), 1.0);
        assert_eq!(octaves(1.0, 3.0), 8.0);
        assert_eq!(octaves(0.0, 3.0), 0.125);
    }

    #[test]
    fn lfo_speed() {
        assert_eq!(lfo_hz(LfoSync::Quarter, 0.0, 120.0), 2.0);
        assert_eq!(lfo_hz(LfoSync::Bar1, 0.0, 120.0), 0.5);
        assert_eq!(lfo_hz(LfoSync::EighthTriplet, 0.0, 120.0), 6.0);
        assert!((lfo_hz(LfoSync::Off, 0.0, 120.0) - 0.1).abs() < 1e-6);
        assert!((lfo_hz(LfoSync::Off, 1.0, 120.0) - 20.0).abs() < 1e-3);
    }

    #[test]
    fn a440() {
        assert_eq!(midi_to_hz(69.0), 440.0);
    }

    #[test]
    fn pan_gains_keep_the_centre_unchanged() {
        assert_eq!(pan_gains(0.0), (1.0, 1.0));
        assert_eq!(pan_gains(-1.0).1, 0.0);
        assert_eq!(pan_gains(1.0).0, 0.0);
        let (l, r) = pan_gains(0.5);
        assert!(l < 1.0 && r == 1.0);
    }
}
