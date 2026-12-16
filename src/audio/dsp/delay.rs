//! Tempo-synced ping-pong delay.

use crate::project::DelayTime;

pub struct StereoDelay {
    left: Vec<f32>,
    right: Vec<f32>,
    write: usize,
    damp_l: f32,
    damp_r: f32,
    damp_coeff: f32,
}

impl StereoDelay {
    /// Allocates two seconds of buffer per side. Call off the audio thread.
    pub fn new(sample_rate: f32) -> Self {
        let len = (2.0 * sample_rate) as usize;
        StereoDelay {
            left: vec![0.0; len],
            right: vec![0.0; len],
            write: 0,
            damp_l: 0.0,
            damp_r: 0.0,
            damp_coeff: 1.0 - (-std::f32::consts::TAU * 5_000.0 / sample_rate).exp(),
        }
    }

    /// Returns only the delayed (wet) signal.
    pub fn process(&mut self, l: f32, r: f32, delay_samples: usize, feedback: f32) -> (f32, f32) {
        let len = self.left.len();
        let delay = delay_samples.clamp(1, len - 1);
        let read = (self.write + len - delay) % len;
        let (out_l, out_r) = (self.left[read], self.right[read]);
        // Darken each repeat a little, and send it to the other side (ping-pong).
        self.damp_l += self.damp_coeff * (out_l - self.damp_l);
        self.damp_r += self.damp_coeff * (out_r - self.damp_r);
        let feedback = feedback.clamp(0.0, 0.95);
        self.left[self.write] = l + feedback * self.damp_r;
        self.right[self.write] = r + feedback * self.damp_l;
        self.write = (self.write + 1) % len;
        (out_l, out_r)
    }
}

pub fn delay_samples(time: DelayTime, bpm: f32, sample_rate: f32) -> usize {
    (time.beats() * 60.0 / bpm * sample_rate).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn impulse(n: usize, delay: usize, feedback: f32) -> (Vec<f32>, Vec<f32>) {
        let mut d = StereoDelay::new(SR);
        let (mut ls, mut rs) = (vec![], vec![]);
        for i in 0..n {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, r) = d.process(x, 0.0, delay, feedback);
            ls.push(l);
            rs.push(r);
        }
        (ls, rs)
    }

    #[test]
    fn first_echo_lands_on_time() {
        let (l, _) = impulse(3_000, 1_000, 0.5);
        assert!((l[1_000] - 1.0).abs() < 1e-6);
        assert!(l[..1_000].iter().all(|x| *x == 0.0));
    }

    #[test]
    fn second_echo_ping_pongs_with_feedback() {
        let (_, r) = impulse(3_000, 1_000, 0.5);
        let echo: f32 = r[2_000..2_200].iter().sum();
        assert!((0.45..=0.55).contains(&echo), "{echo}");
    }

    #[test]
    fn feedback_decays() {
        let (l, r) = impulse(480_000, 12_000, 0.9);
        let energy = |a: usize, b: usize| (a..b).map(|i| l[i] * l[i] + r[i] * r[i]).sum::<f32>();
        assert!(energy(456_000, 480_000) < energy(0, 24_000));
    }

    #[test]
    fn delay_follows_tempo() {
        assert_eq!(delay_samples(DelayTime::DottedEighth, 120.0, SR), 18_000);
    }
}
