//! The FM engine: four sine operators wired by one of the 8 classic 4-operator algorithms.
//!
//! Operator 1 is always a carrier at the note's pitch. Operators 2 to 4 follow `Fm::ratios` and
//! `Fm::levels`. The algorithms, as arrows from modulator to the operator it pushes:
//!
//! 1. 4→3→2→1          5. 2→1, 4→3 (two pairs)
//! 2. 3→2, 4→2, 2→1     6. 4→1, 4→2, 4→3
//! 3. 3→2→1, 4→1        7. 4→3; 1, 2 and 3 heard
//! 4. 4→3→1, 2→1        8. all four heard

use std::f32::consts::TAU;

use super::presets::Fm;

/// How far full feedback pushes operator 1's phase, in radians: bright and buzzy but not noise.
const FEEDBACK_MAX: f32 = 1.6;

/// One set of four operators' phases, and operator 1's last two outputs for feedback.
#[derive(Clone, Copy, Default)]
pub(super) struct Operators {
    phase: [f32; 4],
    last: [f32; 2],
}

impl Operators {
    /// The next sample at `freq`. `brightness` is the 0.2..=1 envelope on every modulator's depth.
    pub fn render(&mut self, f: &Fm, freq: f32, brightness: f32, sample_rate: f32) -> f32 {
        let [p1, p2, p3, p4] = self.phase;
        let [l2, l3, l4] = f.levels;
        let (d2, d3, d4) = (f.amount * l2 * brightness, f.amount * l3 * brightness, f.amount * l4 * brightness);
        let fb = f.feedback * FEEDBACK_MAX * 0.5 * (self.last[0] + self.last[1]);
        let op = |phase: f32, push: f32| (TAU * phase + push).sin();
        // Each arm: operator 1's output, then the sum of the other carriers and their levels squared.
        let (o1, others, power) = match f.algorithm.clamp(1, 8) {
            1 => {
                let o3 = op(p3, d4 * op(p4, 0.0));
                (op(p1, d2 * op(p2, d3 * o3) + fb), 0.0, 0.0)
            }
            2 => {
                let o2 = op(p2, d3 * op(p3, 0.0) + d4 * op(p4, 0.0));
                (op(p1, d2 * o2 + fb), 0.0, 0.0)
            }
            3 => {
                let o2 = op(p2, d3 * op(p3, 0.0));
                (op(p1, d2 * o2 + d4 * op(p4, 0.0) + fb), 0.0, 0.0)
            }
            4 => {
                let o3 = op(p3, d4 * op(p4, 0.0));
                (op(p1, d2 * op(p2, 0.0) + d3 * o3 + fb), 0.0, 0.0)
            }
            5 => {
                let o3 = op(p3, d4 * op(p4, 0.0));
                (op(p1, d2 * op(p2, 0.0) + fb), l3 * o3, l3 * l3)
            }
            6 => {
                let o4 = op(p4, 0.0);
                let (o2, o3) = (op(p2, d4 * o4), op(p3, d4 * o4));
                (op(p1, d4 * o4 + fb), l2 * o2 + l3 * o3, l2 * l2 + l3 * l3)
            }
            7 => {
                let o3 = op(p3, d4 * op(p4, 0.0));
                (op(p1, fb), l2 * op(p2, 0.0) + l3 * o3, l2 * l2 + l3 * l3)
            }
            _ => {
                let heard = l2 * op(p2, 0.0) + l3 * op(p3, 0.0) + l4 * op(p4, 0.0);
                (op(p1, fb), heard, l2 * l2 + l3 * l3 + l4 * l4)
            }
        };
        self.last = [o1, self.last[0]];
        self.phase[0] = (p1 + freq / sample_rate).fract();
        for (k, r) in f.ratios.iter().enumerate() {
            self.phase[k + 1] = (self.phase[k + 1] + r * freq / sample_rate).fract();
        }
        // Unrelated carriers add up by their power, so this keeps the algorithms about as loud as each other.
        if power == 0.0 { o1 } else { (o1 + others) / (1.0 + power).sqrt() }
    }
}
