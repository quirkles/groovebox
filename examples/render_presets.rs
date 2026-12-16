//! Renders every synth preset to target/renders/ so they can be judged by ear.
//!
//! Run with: cargo run --release --example render_presets

use std::path::{Path, PathBuf};

use groovebox::audio::synth::{SynthTrack, presets_for};
use groovebox::project::TrackId;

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

fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from("target/renders");
    std::fs::create_dir_all(&dir)?;
    for (track, phrase) in [(TrackId::Chords, CHORDS), (TrackId::Lead, LEAD), (TrackId::Bass, BASS)] {
        for (idx, preset) in presets_for(track).iter().enumerate() {
            let mut synth = SynthTrack::new(track, SR as f32);
            synth.set_preset(idx);
            let samples = play_phrase(&mut synth, phrase);
            let name = format!("{}-{}.wav", track.name().to_lowercase(), kebab(preset.name));
            write_wav(&dir.join(&name), &samples)?;
            println!("{}", dir.join(name).display());
        }
    }
    Ok(())
}

fn play_phrase(synth: &mut SynthTrack, phrase: Phrase) -> Vec<f32> {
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

pub fn write_wav(path: &Path, samples: &[f32]) -> anyhow::Result<()> {
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec)?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    w.finalize()?;
    Ok(())
}
