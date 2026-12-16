//! Opens the sound card and runs the engine from its callback.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use anyhow::{Context, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::engine::Engine;
use super::protocol::{AudioCommand, AudioEvent, COMMAND_CAPACITY, EVENT_CAPACITY};

/// The buffer size we ask for: 128 frames is about 2.7 ms at 48 kHz.
const WANTED_BUFFER: u32 = 128;

#[derive(Clone, Copy, Debug)]
pub struct DeviceInfo {
    pub sample_rate: u32,
    /// None when the device picks its own buffer size.
    pub buffer_frames: Option<u32>,
    /// From the callback's timestamps: how long after rendering the sound comes out.
    pub output_latency_ms: f32,
}

/// Commands on their way to the audio thread. If the ring is full they wait here:
/// a dropped NoteOff would leave a note stuck on.
pub struct CommandQueue {
    producer: rtrb::Producer<AudioCommand>,
    pending: VecDeque<AudioCommand>,
}

impl CommandQueue {
    pub fn new(producer: rtrb::Producer<AudioCommand>) -> Self {
        CommandQueue { producer, pending: VecDeque::new() }
    }

    /// Sends what's waiting, oldest first, then `cmds`. Whatever doesn't fit waits for next time.
    pub fn send_all(&mut self, cmds: &mut Vec<AudioCommand>) {
        self.pending.extend(cmds.drain(..));
        while let Some(cmd) = self.pending.pop_front() {
            if let Err(rtrb::PushError::Full(cmd)) = self.producer.push(cmd) {
                self.pending.push_front(cmd);
                break;
            }
        }
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}

pub struct AudioHandle {
    commands: CommandQueue,
    events: rtrb::Consumer<AudioEvent>,
    playhead: Arc<AtomicU64>,
    output_latency_ms: Arc<AtomicU32>,
    info: DeviceInfo,
    _stream: cpal::Stream,
}

/// Opens the default output device. It must take f32 samples.
pub fn start_audio() -> anyhow::Result<AudioHandle> {
    let host = cpal::default_host();
    let device = host.default_output_device().context("no audio output device found")?;
    let supported = device.default_output_config().context("couldn't read the output device's settings")?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        bail!("the output device wants {:?} samples; Groovebox only supports f32", supported.sample_format());
    }
    let mut config = supported.config();
    let buffer_frames = match *supported.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } if (min..=max).contains(&WANTED_BUFFER) => {
            config.buffer_size = cpal::BufferSize::Fixed(WANTED_BUFFER);
            Some(WANTED_BUFFER)
        }
        _ => None,
    };
    let sample_rate = config.sample_rate;
    let channels = config.channels as usize;

    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
    let (ev_tx, ev_rx) = rtrb::RingBuffer::new(EVENT_CAPACITY);
    let playhead = Arc::new(AtomicU64::new(0.0f64.to_bits()));
    let output_latency_ms = Arc::new(AtomicU32::new(0.0f32.to_bits()));

    let mut engine = Engine::new(sample_rate as f32, cmd_rx, ev_tx, playhead.clone());
    let latency = output_latency_ms.clone();
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let ts = info.timestamp();
                let ms = ts.playback.duration_since(ts.callback).as_secs_f32() * 1_000.0;
                latency.store(ms.to_bits(), Ordering::Relaxed);
                engine.render(data, channels);
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .context("couldn't open the audio output")?;
    stream.play().context("couldn't start the audio output")?;

    Ok(AudioHandle {
        commands: CommandQueue::new(cmd_tx),
        events: ev_rx,
        playhead,
        output_latency_ms,
        info: DeviceInfo { sample_rate, buffer_frames, output_latency_ms: 0.0 },
        _stream: stream,
    })
}

impl AudioHandle {
    pub fn send_all(&mut self, cmds: &mut Vec<AudioCommand>) {
        self.commands.send_all(cmds);
    }

    pub fn poll_events(&mut self, mut f: impl FnMut(AudioEvent)) {
        while let Ok(ev) = self.events.pop() {
            f(ev);
        }
    }

    /// The transport position in ticks, as of the last audio callback.
    pub fn playhead(&self) -> f64 {
        f64::from_bits(self.playhead.load(Ordering::Relaxed))
    }

    pub fn info(&self) -> DeviceInfo {
        DeviceInfo { output_latency_ms: f32::from_bits(self.output_latency_ms.load(Ordering::Relaxed)), ..self.info }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::TrackId;

    fn off(pitch: u8) -> AudioCommand {
        AudioCommand::NoteOff { track: TrackId::Lead, pitch }
    }

    #[test]
    fn full_ring_keeps_commands_in_order() {
        let (tx, mut rx) = rtrb::RingBuffer::new(2);
        let mut q = CommandQueue::new(tx);
        let mut cmds = vec![off(1), off(2), off(3)];
        q.send_all(&mut cmds);
        assert!(cmds.is_empty());
        assert_eq!(q.pending(), 1);

        assert_eq!(rx.pop().unwrap(), off(1));
        q.send_all(&mut vec![off(4)]);
        let rest: Vec<_> = std::iter::from_fn(|| rx.pop().ok()).collect();
        assert_eq!(rest, [off(2), off(3)]);
        assert_eq!(q.pending(), 1);

        q.send_all(&mut vec![]);
        assert_eq!(rx.pop().unwrap(), off(4));
        assert_eq!(q.pending(), 0);
    }
}
