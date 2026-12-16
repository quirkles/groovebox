//! Renders every synth sound and drum kit to target/renders/ as stereo WAVs, to judge by ear,
//! and prints each sound's loudness against the median, its width and its peak.
//!
//! Run with: cargo run --release --example render_presets

use std::path::{Path, PathBuf};

use groovebox::audio::drums::{DrumTrack, kits};
use groovebox::audio::dsp::insert::Insert;
use groovebox::audio::synth::{Kind, SynthTrack, index_of, library};
use groovebox::project::{InsertType, LfoSync, LfoTrigger, LfoWave, TrackId, TrackParams};

const SR: u32 = 48_000;
const SECONDS: f32 = 4.0;

/// (beat, pitches, beats held), in quarter notes at 120 BPM.
type Phrase = &'static [(f32, &'static [u8], f32)];

const CHORDS: Phrase = &[
    (0.0, &[60, 64, 67], 1.8),
    (2.0, &[57, 60, 64], 1.8),
    (4.0, &[53, 57, 60, 65], 1.8),
    (6.0, &[55, 59, 62, 67], 1.8),
];
const LEAD: Phrase = &[
    (0.0, &[72], 0.9),
    (1.0, &[74], 0.4),
    (1.5, &[76], 0.4),
    (2.0, &[79], 1.4),
    (4.0, &[77], 0.4),
    (4.5, &[76], 0.4),
    (5.0, &[74], 0.9),
    (6.0, &[72], 1.8),
];
const BASS: Phrase = &[
    (0.0, &[36], 0.4),
    (0.5, &[36], 0.4),
    (1.0, &[48], 0.4),
    (1.5, &[36], 0.4),
    (2.0, &[33], 0.4),
    (2.5, &[33], 0.4),
    (3.0, &[45], 0.4),
    (3.5, &[33], 0.4),
    (4.0, &[29], 0.4),
    (4.5, &[29], 0.4),
    (5.0, &[41], 0.4),
    (5.5, &[29], 0.4),
    (6.0, &[31], 0.4),
    (6.5, &[31], 0.4),
    (7.0, &[43], 0.4),
    (7.5, &[31], 0.4),
];

/// The engine's default track volume (0.7 on the knob, squared) and master level.
const ENGINE_GAIN: f32 = 0.49 * 0.8;

fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from("target/renders");
    std::fs::create_dir_all(&dir)?;
    // Every file here is this example's output; clear old ones so renamed sounds don't linger.
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "wav") {
            std::fs::remove_file(path)?;
        }
    }
    render_demos(&dir)?;
    let levels: Vec<f32> = (0..library().len()).map(one_note_level).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    for (idx, sound) in library().iter().enumerate() {
        // Each sound on the track it's most likely to be used on.
        let (track, phrase) = match sound.kind {
            Kind::Bass => (TrackId::Bass, BASS),
            Kind::Lead => (TrackId::Lead, LEAD),
            _ => (TrackId::Chords, CHORDS),
        };
        let mut synth = SynthTrack::new(track, SR as f32);
        synth.set_preset(idx);
        let samples = play_phrase(&mut synth, phrase);
        let name = format!("{:02}-{}.wav", idx + 1, kebab(sound.name));
        write_wav(&dir.join(&name), &samples)?;
        let peak = samples.iter().fold(0.0f32, |m, (l, r)| m.max(l.abs()).max(r.abs()));
        println!(
            "{:<14} {:+5.1} dB vs median   side/mid {:.2}   peak through engine {:.2}   {}",
            sound.name,
            20.0 * (levels[idx] / median).log10(),
            side_over_mid(&samples),
            peak * ENGINE_GAIN,
            name
        );
    }
    for (idx, kit) in kits().iter().enumerate() {
        let mut drums = DrumTrack::new(SR as f32);
        drums.set_kit(idx);
        let samples = play_beat(&mut drums);
        let name = format!("drums-{}.wav", kebab(kit.name));
        write_wav(&dir.join(&name), &samples)?;
        println!("{}", dir.join(name).display());
    }
    Ok(())
}

/// What the loudness test measures: RMS of the first half second of one note (48 for bass
/// sounds, 60 otherwise) on a Chords track, left and right averaged.
fn one_note_level(idx: usize) -> f32 {
    let mut synth = SynthTrack::new(TrackId::Chords, SR as f32);
    synth.set_preset(idx);
    synth.note_on(if library()[idx].kind == Kind::Bass { 48 } else { 60 }, 0.8);
    let n = SR as usize / 2;
    let sum: f64 = (0..n)
        .map(|_| {
            let (l, r) = synth.render();
            (0.5 * (l + r) as f64).powi(2)
        })
        .sum();
    (sum / n as f64).sqrt() as f32
}

/// RMS of the side (L − R) over RMS of the mid (L + R): 0 is mono.
fn side_over_mid(s: &[(f32, f32)]) -> f32 {
    let (mut side, mut mid) = (0.0f64, 0.0f64);
    for (l, r) in s {
        side += ((l - r) as f64).powi(2);
        mid += ((l + r) as f64).powi(2);
    }
    (side / mid.max(1e-12)).sqrt() as f32
}

/// Two bars of 1/16 steps at 120 BPM, using all eight sounds: (drum, steps).
const BEAT: [(u8, &[u32]); 8] = [
    (0, &[0, 8, 16, 24, 27]),
    (1, &[8, 24]),
    (2, &[30]),
    (3, &[0, 2, 4, 6, 8, 10, 12, 16, 18, 20, 22, 24, 26, 28]),
    (4, &[14]),
    (5, &[29]),
    (6, &[28]),
    (7, &[4, 20]),
];

fn play_beat(drums: &mut DrumTrack) -> Vec<(f32, f32)> {
    let step = SR as usize / 8;
    let total = (SECONDS * SR as f32) as usize;
    (0..total)
        .map(|i| {
            if i % step == 0 {
                let n = (i / step) as u32;
                for (drum, steps) in BEAT {
                    if steps.contains(&n) {
                        drums.trigger(drum, 0.8);
                    }
                }
            }
            let x = drums.render();
            (x, x)
        })
        .collect()
}

/// A few of the sound-shaping controls in action, one file each.
fn render_demos(dir: &Path) -> anyhow::Result<()> {
    let preset = |track, name: &str| {
        let idx = index_of(track, name);
        assert_eq!(library()[idx].name, name);
        idx
    };
    let shaped = |track, name: &str, params: TrackParams| {
        let mut synth = SynthTrack::new(track, SR as f32);
        synth.set_preset(preset(track, name));
        // The phrases are written at 120 BPM, so a synced LFO follows that.
        synth.set_tempo(120.0);
        synth.set_params(&params);
        synth
    };
    let wobble = TrackParams {
        lfo_filter: 0.8,
        lfo_wave: LfoWave::Sine,
        lfo_sync: LfoSync::Eighth,
        lfo_trigger: LfoTrigger::Free,
        ..TrackParams::default()
    };
    let vibrato = TrackParams { lfo_pitch: 0.25, lfo_rate: 0.75, ..TrackParams::default() };
    let swell = TrackParams { env_filter: 0.6, attack: 0.7, ..TrackParams::default() };
    let demos = [
        ("demo-saw-lead-lfo-filter-1-8.wav", play_phrase(&mut shaped(TrackId::Lead, "Saw Lead", wobble), LEAD)),
        ("demo-square-lead-vibrato.wav", play_phrase(&mut shaped(TrackId::Lead, "Square Lead", vibrato), LEAD)),
        ("demo-warm-pad-env-filter.wav", play_phrase(&mut shaped(TrackId::Chords, "Warm Pad", swell), CHORDS)),
    ];
    for (name, samples) in demos {
        write_wav(&dir.join(name), &samples)?;
        println!("{name}");
    }
    let bass = play_phrase(&mut shaped(TrackId::Bass, "Acid Bass", TrackParams::default()), BASS);
    let mut fuzz = Insert::new(SR as f32);
    fuzz.set(InsertType::Fuzz, [0.7, 0.5, 0.5], 1.0);
    let mut fuzz_right = Insert::new(SR as f32);
    fuzz_right.set(InsertType::Fuzz, [0.7, 0.5, 0.5], 1.0);
    let fuzzed: Vec<(f32, f32)> = bass.iter().map(|&(l, r)| (fuzz.process(l), fuzz_right.process(r))).collect();
    write_wav(&dir.join("demo-acid-bass-fuzz.wav"), &fuzzed)?;
    println!("demo-acid-bass-fuzz.wav");
    Ok(())
}

fn play_phrase(synth: &mut SynthTrack, phrase: Phrase) -> Vec<(f32, f32)> {
    let samples_per_beat = SR as f32 * 0.5;
    let total = (SECONDS * SR as f32) as usize;
    let mut events: Vec<(usize, bool, u8)> = vec![];
    for &(beat, pitches, held) in phrase {
        for &p in pitches {
            events.push(((beat * samples_per_beat) as usize, true, p));
            events.push((((beat + held) * samples_per_beat) as usize, false, p));
        }
    }
    events.sort_by_key(|e| (e.0, e.1));
    let mut next = 0;
    (0..total)
        .map(|i| {
            if i % 128 == 0 {
                // As the engine does once per audio block: the transport is stopped.
                synth.sync_lfo(None);
            }
            while next < events.len() && events[next].0 == i {
                let (_, on, p) = events[next];
                if on { synth.note_on(p, 0.8) } else { synth.note_off(p) }
                next += 1;
            }
            synth.render()
        })
        .collect()
}

pub fn kebab(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

pub fn write_wav(path: &Path, samples: &[(f32, f32)]) -> anyhow::Result<()> {
    let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec)?;
    for &(l, r) in samples {
        w.write_sample((l.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
        w.write_sample((r.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    w.finalize()?;
    Ok(())
}
