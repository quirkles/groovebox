//! A delay line read at fractional positions, for flanger, chorus and the chorus send.

pub struct DelayLine {
    buf: Vec<f32>,
    /// Where the next write goes.
    pos: usize,
}

impl DelayLine {
    /// Allocates the whole buffer up front; reads never reach further back than `max_samples`.
    pub fn new(max_samples: usize) -> Self {
        DelayLine { buf: vec![0.0; max_samples.max(4)], pos: 0 }
    }

    pub fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
    }

    /// Silence, without reallocating.
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    /// The sample written `delay_samples` writes before the latest one, interpolated between samples.
    pub fn read(&self, delay_samples: f32) -> f32 {
        let len = self.buf.len();
        let d = delay_samples.clamp(0.0, (len - 2) as f32);
        let whole = d as usize;
        let frac = d - whole as f32;
        let newest = self.pos + len - 1;
        let a = self.buf[(newest - whole) % len];
        let b = self.buf[(newest - whole - 1) % len];
        a + (b - a) * frac
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_line_reads_back_what_was_written() {
        let mut d = DelayLine::new(64);
        d.write(1.0);
        let mut whole = vec![];
        let mut half = vec![];
        for _ in 0..12 {
            d.write(0.0);
            whole.push(d.read(10.0));
            half.push(d.read(10.5));
        }
        assert_eq!(whole[9], 1.0, "{whole:?}");
        assert_eq!(whole.iter().filter(|&&x| x != 0.0).count(), 1);
        assert_eq!((half[9], half[10]), (0.5, 0.5), "{half:?}");
    }

    #[test]
    fn reads_past_the_end_stay_in_the_buffer() {
        let mut d = DelayLine::new(8);
        for i in 0..20 {
            d.write(i as f32);
        }
        assert!(d.read(1_000.0).is_finite());
        assert_eq!(d.read(0.0), 19.0);
    }
}
