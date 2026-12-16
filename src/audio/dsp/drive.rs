//! Saturation inside a synth voice.

/// Saturation inside a voice. `amount` 0 returns `x` unchanged; up to 1 is heavy.
pub fn drive(x: f32, amount: f32) -> f32 {
    if amount <= 0.0 {
        return x;
    }
    let a = amount.min(1.0);
    // Pushes the signal into a soft clipper (up to 10× harder), scaled so full level stays full,
    // and blends that in so a little drive is only a little different.
    let push = 1.0 + 9.0 * a;
    let clipped = (push * x).tanh() / push.tanh();
    x + a * (clipped - x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::test_util::brightness;

    #[test]
    fn no_drive_is_clean_and_more_drive_is_brighter_but_bounded() {
        for x in [-1.0, -0.3, 0.0, 0.2, 0.9] {
            assert_eq!(drive(x, 0.0), x);
        }
        let sine: Vec<f32> = (0..4_800).map(|i| (i as f32 * 0.05).sin()).collect();
        let driven: Vec<f32> = sine.iter().map(|x| drive(*x, 1.0)).collect();
        assert!(driven.iter().all(|y| y.abs() <= 1.5));
        assert!(brightness(&driven) > brightness(&sine));
    }
}
