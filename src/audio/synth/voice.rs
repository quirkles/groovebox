//! One synth voice: oscillators (or FM), filter with its own envelope, amp envelope, glide.

use std::f32::consts::TAU;

use super::presets::SynthPreset;
use crate::audio::dsp::env::{Adsr, AdsrParams};
use crate::audio::dsp::filter::Svf;
use crate::audio::dsp::osc::{Noise, Osc, Wave};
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
}

#[derive(Clone, Copy)]
pub(super) struct SynthVoice {
    osc1: Osc,
    osc2: Osc,
    sub: Osc,
    noise: Noise,
    carrier_phase: f32,
    modulator_phase: f32,
    fm_brightness: f32,
    filter: Svf,
    amp: Adsr,
    filter_env: Adsr,
    freq: f32,
    target_freq: f32,
    pub pitch: u8,
    pub velocity: f32,
    pub gate: bool,
    /// When this voice last started a note; lower is older.
    pub age: u64,
}

impl SynthVoice {
    pub fn new(seed: u32) -> Self {
        SynthVoice {
            osc1: Osc::default(),
            osc2: Osc::default(),
            sub: Osc::default(),
            noise: Noise::new(seed),
            carrier_phase: 0.0,
            modulator_phase: 0.0,
            fm_brightness: 0.0,
            filter: Svf::default(),
            amp: Adsr::default(),
            filter_env: Adsr::default(),
            freq: 440.0,
            target_freq: 440.0,
            pitch: 69,
            velocity: 0.0,
            gate: false,
            age: 0,
        }
    }

    /// Starts a note, retriggering the envelopes. `slide` keeps the current pitch and glides from it.
    pub fn start(&mut self, pitch: u8, velocity: f32, age: u64, slide: bool) {
        let freq = midi_to_hz(pitch as f32);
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
        let amp = self.amp.next(&m.amp_env, sample_rate);
        // Kept below Nyquist so the oscillators never fold over or blow up.
        let bend = m.env_pitch_semi * amp + m.lfo_pitch_semi;
        let freq = (self.freq * (bend / 12.0).exp2()).min(0.45 * sample_rate);
        let raw = match p.fm {
            Some(fm) => {
                self.fm_brightness *= (-1.0 / (fm.index_decay.max(0.01) * sample_rate)).exp();
                let index = fm.index * (0.2 + 0.8 * self.fm_brightness);
                let modulator = (TAU * self.modulator_phase).sin();
                let out = (TAU * self.carrier_phase + index * modulator).sin();
                self.carrier_phase = (self.carrier_phase + freq / sample_rate).fract();
                self.modulator_phase = (self.modulator_phase + fm.ratio * freq / sample_rate).fract();
                out
            }
            None => {
                let ratio = 2.0f32.powf((p.osc2_semitones + p.osc2_detune_cents / 100.0) / 12.0);
                let a = self.osc1.next(p.osc1, freq, sample_rate);
                let b = self.osc2.next(p.osc2, (freq * ratio).min(0.45 * sample_rate), sample_rate);
                let sub = self.sub.next(Wave::Sine, freq * 0.5, sample_rate);
                let n = self.noise.next();
                a * (1.0 - p.osc_mix) + b * p.osc_mix + sub * p.sub_level + n * p.noise_level
            }
        };
        let env = self.filter_env.next(&p.filter_env, sample_rate);
        let moved = m.cutoff_hz * (m.env_filter_oct * amp + m.lfo_filter_oct).exp2();
        let cutoff = (moved + p.filter_env_hz * env).clamp(20.0, 18_000.0);
        let filtered = self.filter.process(raw, cutoff, m.resonance, sample_rate).low;
        let out = filtered * amp * self.velocity * p.gain;
        (out, out)
    }
}
