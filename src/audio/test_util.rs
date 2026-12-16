//! Measurements the audio tests share.

pub fn rms(s: &[f32]) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt() as f32
}

pub fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// How much high-frequency content there is: rms of the sample-to-sample change over rms.
pub fn brightness(s: &[f32]) -> f32 {
    let diff: Vec<f32> = s.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&diff) / rms(s).max(1e-12)
}

pub fn zero_crossings(s: &[f32]) -> usize {
    s.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count()
}

/// Three numbers that change if any part of a render changes: energy, level and shape over time.
pub fn fingerprint(s: &[f32]) -> [f64; 3] {
    let n = s.len().max(1) as f64;
    let sum_sq = s.iter().map(|x| (*x as f64).powi(2)).sum();
    let sum_abs = s.iter().map(|x| (*x as f64).abs()).sum();
    let weighted = s.iter().enumerate().map(|(i, x)| *x as f64 * i as f64).sum::<f64>() / n;
    [sum_sq, sum_abs, weighted]
}
