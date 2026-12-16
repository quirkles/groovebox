//! State-variable filter (Simper/Cytomic trapezoidal form), and the per-track filter.

use crate::audio::params::FilterMode;

#[derive(Clone, Copy, Default)]
pub struct Svf {
    ic1eq: f32,
    ic2eq: f32,
}

pub struct SvfOut {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Svf {
    pub fn process(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> SvfOut {
        let fc = cutoff_hz.clamp(10.0, 0.45 * sample_rate);
        let g = (std::f32::consts::PI * fc / sample_rate).tan();
        let k = 1.0 / q.max(0.05);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        SvfOut { low: v2, band: v1, high: x - k * v1 - v2 }
    }
}

/// The shapes a synth voice's filter can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterType {
    /// Low-pass, 12 dB per octave.
    Lp12,
    /// Low-pass, 24 dB per octave: darker and steeper.
    Lp24,
    /// Band-pass: only the band around the cutoff.
    Bp,
    /// High-pass, 12 dB per octave.
    Hp,
}

/// A synth voice's filter: two state-variable stages, the second used only by `Lp24`.
#[derive(Clone, Copy, Default)]
pub struct VoiceFilter {
    first: Svf,
    second: Svf,
}

impl VoiceFilter {
    pub fn process(&mut self, x: f32, ty: FilterType, cutoff_hz: f32, q: f32, sample_rate: f32) -> f32 {
        match ty {
            FilterType::Lp12 => self.first.process(x, cutoff_hz, q, sample_rate).low,
            FilterType::Lp24 => {
                // A flat first stage; the resonance rings in the second.
                let flat = self.first.process(x, cutoff_hz, std::f32::consts::FRAC_1_SQRT_2, sample_rate).low;
                self.second.process(flat, cutoff_hz, q, sample_rate).low
            }
            // Scaled so the peak stays at full level however narrow the resonance makes it.
            FilterType::Bp => self.first.process(x, cutoff_hz, q, sample_rate).band / q.max(0.05),
            FilterType::Hp => self.first.process(x, cutoff_hz, q, sample_rate).high,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct TrackFilter {
    svf: Svf,
}

impl TrackFilter {
    pub const Q: f32 = 0.9;

    pub fn process(&mut self, x: f32, mode: FilterMode, sample_rate: f32) -> f32 {
        match mode {
            FilterMode::Bypass => x,
            FilterMode::LowPass(hz) => self.svf.process(x, hz, Self::Q, sample_rate).low,
            FilterMode::HighPass(hz) => self.svf.process(x, hz, Self::Q, sample_rate).high,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn rms_ratio(freq: f32, cutoff: f32, high: bool) -> f32 {
        let mut f = Svf::default();
        let (mut sum_in, mut sum_out) = (0.0, 0.0);
        for i in 0..20_000 {
            let x = (TAU * freq * i as f32 / SR).sin();
            let out = f.process(x, cutoff, 0.707, SR);
            let y = if high { out.high } else { out.low };
            if i >= 1_000 {
                sum_in += x * x;
                sum_out += y * y;
            }
        }
        (sum_out / sum_in).sqrt()
    }

    #[test]
    fn lowpass_cuts_highs() {
        assert!(rms_ratio(10_000.0, 500.0, false) < 0.1);
    }

    #[test]
    fn lowpass_passes_lows() {
        assert!(rms_ratio(100.0, 500.0, false) > 0.89);
    }

    #[test]
    fn highpass_cuts_lows() {
        assert!(rms_ratio(100.0, 2_000.0, true) < 0.1);
    }

    #[test]
    fn stable_at_extreme_settings() {
        let mut f = Svf::default();
        let mut noise = crate::audio::dsp::osc::Noise::new(7);
        for _ in 0..10_000 {
            let out = f.process(noise.next(), 22_000.0, 10.0, 44_100.0);
            assert!(out.low.is_finite() && out.high.is_finite());
        }
    }

    #[test]
    fn bypass_passes_signal_unchanged() {
        assert_eq!(TrackFilter::default().process(0.3, FilterMode::Bypass, SR), 0.3);
    }

    #[test]
    fn track_lowpass_darkens() {
        let mut f = TrackFilter::default();
        let mut sum = 0.0;
        for i in 0..20_000 {
            let x = (TAU * 8_000.0 * i as f32 / SR).sin();
            let y = f.process(x, FilterMode::LowPass(200.0), SR);
            if i >= 1_000 {
                sum += y * y;
            }
        }
        assert!((sum / 19_000.0f32).sqrt() < 0.05);
    }

    /// RMS out over in for a sine at `freq` through a voice filter at 500 Hz, Q 0.7.
    fn gain(ty: FilterType, freq: f32) -> f32 {
        let mut f = VoiceFilter::default();
        let (mut sum_in, mut sum_out) = (0.0, 0.0);
        for i in 0..40_000 {
            let x = (TAU * freq * i as f32 / SR).sin();
            let y = f.process(x, ty, 500.0, 0.7, SR);
            if i >= 4_000 {
                sum_in += x * x;
                sum_out += y * y;
            }
        }
        (sum_out / sum_in).sqrt()
    }

    #[test]
    fn filter_types_shape_the_spectrum() {
        assert!(gain(FilterType::Lp24, 2_000.0) < 0.5 * gain(FilterType::Lp12, 2_000.0));
        assert!(gain(FilterType::Hp, 100.0) < 0.2 && gain(FilterType::Hp, 4_000.0) > 0.8);
        assert!(gain(FilterType::Bp, 500.0) > 4.0 * gain(FilterType::Bp, 4_000.0));
        assert!((gain(FilterType::Lp12, 50.0) - 1.0).abs() < 0.05);
    }
}
