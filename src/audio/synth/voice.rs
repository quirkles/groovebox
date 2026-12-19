//! One synth voice: oscillators (or FM), filter with its own envelope, amp envelope, glide.

use super::analog::UnisonBank;
use super::fm::Operators;
use super::presets::{Engine, SynthPreset};
use crate::audio::dsp::drive::drive;
use crate::audio::dsp::env::{Adsr, AdsrParams};
use crate::audio::dsp::filter::VoiceFilter;
use crate::audio::dsp::osc::{Noise, Osc};
use crate::audio::params::midi_to_hz;

/// What every voice of a track reads this sample: the track's envelope and knobs, and the LFO's value.
#[derive(Clone, Copy)]
pub(super) struct VoiceMod {
    pub amp_env: AdsrParams,
    /// The preset's cutoff moved by the Cutoff knob, smoothed.
    pub cutoff_hz: f32,
    /// Filter Q from the Resonance knob, smoothed.
    pub resonance: f32,
    /// At the envelope's peak: octaves added to the cutoff, semitones added to the pitch.
    pub env_filter_oct: f32,
    pub env_pitch_semi: f32,
    /// This sample's LFO movement of the cutoff (octaves) and pitch (semitones).
    pub lfo_filter_oct: f32,
    pub lfo_pitch_semi: f32,
    /// Shape (0..=1) as the Shape knob has put it, and as the sound made it.
    pub shape: f32,
    pub shape_base: f32,
    /// At the envelope's peak: added to Shape. This sample's LFO movement of Shape.
    pub env_shape: f32,
    pub lfo_shape: f32,
}

#[derive(Clone, Copy)]
pub(super) struct SynthVoice {
    bank: UnisonBank,
    sub: Osc,
    noise: Noise,
    /// Left (or centre) and right FM operator sets.
    fm: [Operators; 2],
    fm_brightness: f32,
    /// Left and right.
    filter: [VoiceFilter; 2],
    amp: Adsr,
    filter_env: Adsr,
    freq: f32,
    target_freq: f32,
    /// How much of the sound's pitch drop is still to fall: 1 at note start, settling to 0.
    drop: f32,
    /// Where the pulse-width swing is in its cycle, 0..1.
    pwm_phase: f32,
    /// The note started from silence: on its first sample the oscillators start over (see `render`).
    from_silence: bool,
    pub pitch: u8,
    pub velocity: f32,
    pub gate: bool,
    /// When this voice last started a note; lower is older.
    pub age: u64,
}

impl SynthVoice {
    pub fn new(seed: u32) -> Self {
        SynthVoice {
            // Its own random source, so the voice's noise stays as it was.
            bank: UnisonBank::new(seed.wrapping_mul(0x9E37_79B9).wrapping_add(1)),
            sub: Osc::default(),
            noise: Noise::new(seed),
            fm: [Operators::default(); 2],
            fm_brightness: 0.0,
            filter: [VoiceFilter::default(); 2],
            amp: Adsr::default(),
            filter_env: Adsr::default(),
            freq: 440.0,
            target_freq: 440.0,
            drop: 0.0,
            pwm_phase: 0.0,
            from_silence: false,
            pitch: 69,
            velocity: 0.0,
            gate: false,
            age: 0,
        }
    }

    /// Starts a note, retriggering the envelopes. `slide` keeps the current pitch and glides from it.
    pub fn start(&mut self, pitch: u8, velocity: f32, age: u64, slide: bool) {
        let freq = midi_to_hz(pitch as f32);
        self.from_silence = self.amp.is_idle();
        self.drop = 1.0;
        // Each note starts its pulse-width swing somewhere new, so a chord shimmers instead of
        // moving in step. Not drawn from `noise`, which would change the noise of other sounds.
        self.pwm_phase = (age as f32 * 0.618_034).fract();
        if !slide || self.amp.is_idle() {
            self.freq = freq;
        }
        self.target_freq = freq;
        self.pitch = pitch;
        self.velocity = velocity;
        self.gate = true;
        self.age = age;
        self.fm_brightness = 1.0;
        self.amp.gate_on();
        self.filter_env.gate_on();
    }

    /// Changes pitch without retriggering (legato).
    pub fn legato(&mut self, pitch: u8, glide: bool) {
        self.target_freq = midi_to_hz(pitch as f32);
        if !glide {
            self.freq = self.target_freq;
        }
        self.pitch = pitch;
    }

    pub fn release(&mut self) {
        self.gate = false;
        self.amp.gate_off();
        self.filter_env.gate_off();
    }

    pub fn is_idle(&self) -> bool {
        self.amp.is_idle()
    }

    /// The next (left, right) sample.
    pub fn render(&mut self, p: &SynthPreset, m: &VoiceMod, sample_rate: f32) -> (f32, f32) {
        if self.amp.is_idle() {
            return (0.0, 0.0);
        }
        if p.glide > 0.0 && self.freq != self.target_freq {
            let coeff = 1.0 - (-1.0 / (p.glide * 0.3 * sample_rate)).exp();
            self.freq += (self.target_freq - self.freq) * coeff;
        } else {
            self.freq = self.target_freq;
        }
        if std::mem::take(&mut self.from_silence) {
            // Every oscillator starts from the top of its cycle, as on a fresh voice, so a note
            // sounds the same whatever this voice played before (osc 2 against osc 1, FM
            // modulators against their carrier). Unison copies scatter instead.
            self.bank.sync();
            self.sub.reset();
            self.fm = [Operators::default(); 2];
            if let Engine::Analog(a) = p.engine
                && a.unison > 1
            {
                self.bank.scatter(&mut self.noise);
            }
        }
        let amp = self.amp.next(&m.amp_env, sample_rate);
        // Kept below Nyquist so the oscillators never fold over or blow up.
        let mut bend = m.env_pitch_semi * amp + m.lfo_pitch_semi;
        if self.drop > 1e-4 {
            bend += p.pitch_drop.semitones * self.drop;
            // About 98% of the way down after `time`.
            self.drop *= (-4.0 / (p.pitch_drop.time.max(0.001) * sample_rate)).exp();
        }
        let freq = (self.freq * (bend / 12.0).exp2()).min(0.45 * sample_rate);
        let shape = m.shape + m.env_shape * amp + m.lfo_shape;
        // Untouched, the sound plays exactly as it was made.
        let engine = if shape == m.shape_base { p.engine } else { p.engine.with_shape(shape.clamp(0.0, 1.0)) };
        let env = self.filter_env.next(&p.filter_env, sample_rate);
        let (raw_l, raw_r) = match engine {
            Engine::Fm(fm) => {
                self.fm_brightness *= (-1.0 / (fm.decay.max(0.01) * sample_rate)).exp();
                let brightness = 0.2 + 0.8 * self.fm_brightness;
                let [left, right] = &mut self.fm;
                if fm.stereo_detune_cents > 0.0 {
                    // One copy each side, `stereo_detune_cents` apart around the note.
                    let spread = (fm.stereo_detune_cents / 2.0 / 1200.0).exp2();
                    let l = left.render(&fm, freq / spread, brightness, sample_rate);
                    (l, right.render(&fm, freq * spread, brightness, sample_rate))
                } else {
                    let out = left.render(&fm, freq, brightness, sample_rate);
                    (out, out)
                }
            }
            Engine::Analog(mut a) => {
                if a.pwm.depth > 0.0 {
                    let swing = a.pwm.depth * (std::f32::consts::TAU * self.pwm_phase).sin();
                    a.pulse_width = (a.pulse_width + swing).clamp(0.05, 0.95);
                    self.pwm_phase = (self.pwm_phase + a.pwm.rate_hz / sample_rate).fract();
                }
                if a.osc2_env_semitones != 0.0 {
                    a.osc2_semitones += a.osc2_env_semitones * env;
                }
                let (l, r) = self.bank.render(&a, freq, sample_rate);
                let sub = self.sub.next(a.sub_wave, freq * 0.5, sample_rate);
                let n = self.noise.next();
                (l + sub * a.sub_level + n * a.noise_level, r + sub * a.sub_level + n * a.noise_level)
            }
        };
        let moved = m.cutoff_hz * (m.env_filter_oct * amp + m.lfo_filter_oct).exp2();
        let cutoff = (moved + p.filter_env_hz * env).clamp(20.0, 18_000.0);
        let [fl, fr] = &mut self.filter;
        let l = fl.process(raw_l, p.filter_type, cutoff, m.resonance, sample_rate);
        let r = fr.process(raw_r, p.filter_type, cutoff, m.resonance, sample_rate);
        (
            drive(l, p.drive) * amp * self.velocity * p.gain,
            drive(r, p.drive) * amp * self.velocity * p.gain,
        )
    }
}
