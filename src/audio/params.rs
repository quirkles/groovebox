//! How knob positions turn into sound settings.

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
    fn a440() {
        assert_eq!(midi_to_hz(69.0), 440.0);
    }
}
