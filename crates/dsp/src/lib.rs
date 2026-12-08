// SPDX-License-Identifier: MIT OR Apache-2.0
//! Allocation-free audio DSP primitives for Faderry.

use std::f32::consts::PI;

pub const EQ31_FREQUENCIES: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0,
    500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0,
    8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn peaking(sample_rate: f32, frequency: f32, gain_db: f32, q: f32) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let omega = 2.0 * PI * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * q.max(0.01));
        Self::from_coefficients(
            1.0 + alpha * a,
            -2.0 * omega.cos(),
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * omega.cos(),
            1.0 - alpha / a,
        )
    }

    pub fn lowpass(sample_rate: f32, frequency: f32, q: f32) -> Self {
        let omega = 2.0 * PI * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * q.max(0.01));
        Self::from_coefficients(
            (1.0 - omega.cos()) / 2.0,
            1.0 - omega.cos(),
            (1.0 - omega.cos()) / 2.0,
            1.0 + alpha,
            -2.0 * omega.cos(),
            1.0 - alpha,
        )
    }

    pub fn highpass(sample_rate: f32, frequency: f32, q: f32) -> Self {
        let omega = 2.0 * PI * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * q.max(0.01));
        Self::from_coefficients(
            (1.0 + omega.cos()) / 2.0,
            -(1.0 + omega.cos()),
            (1.0 + omega.cos()) / 2.0,
            1.0 + alpha,
            -2.0 * omega.cos(),
            1.0 - alpha,
        )
    }

    pub fn from_coefficients(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let inverse_a0 = 1.0 / a0;
        Self {
            b0: b0 * inverse_a0,
            b1: b1 * inverse_a0,
            b2: b2 * inverse_a0,
            a1: a1 * inverse_a0,
            a2: a2 * inverse_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    pub fn process_sample(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

#[derive(Clone, Debug)]
pub struct GraphicEq31 {
    bands: [Biquad; 31],
    gains_db: [f32; 31],
    active_bands: [u8; 31],
    active_count: usize,
    sample_rate: f32,
}

impl GraphicEq31 {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            bands: [Biquad::identity(); 31],
            gains_db: [0.0; 31],
            active_bands: [0; 31],
            active_count: 0,
            sample_rate,
        }
    }

    pub fn set_band(&mut self, band: usize, gain_db: f32) {
        if let Some(gain) = self.gains_db.get_mut(band) {
            *gain = gain_db.clamp(-15.0, 15.0);
            self.bands[band] = if *gain == 0.0 {
                Biquad::identity()
            } else {
                Biquad::peaking(self.sample_rate, EQ31_FREQUENCIES[band], *gain, 1.4)
            };
            self.rebuild_active_bands();
        }
    }

    pub fn gains_db(&self) -> &[f32; 31] {
        &self.gains_db
    }

    pub fn process_sample(&mut self, mut input: f32) -> f32 {
        if self.active_count == self.bands.len() {
            for band in &mut self.bands {
                input = band.process_sample(input);
            }
            return input;
        }
        for active in 0..self.active_count {
            input = self.bands[usize::from(self.active_bands[active])].process_sample(input);
        }
        input
    }

    pub fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }

    fn rebuild_active_bands(&mut self) {
        self.active_count = 0;
        for (index, gain) in self.gains_db.iter().copied().enumerate() {
            if gain != 0.0 {
                self.active_bands[self.active_count] = index as u8;
                self.active_count += 1;
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LowCut {
    filter: Biquad,
}

impl LowCut {
    pub fn new(sample_rate: f32, frequency: f32, slope: u8) -> Self {
        let q = if slope >= 24 {
            0.541_196_1
        } else {
            0.707_106_77
        };
        Self {
            filter: Biquad::highpass(sample_rate, frequency.clamp(40.0, 300.0), q),
        }
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        self.filter.process_sample(input)
    }
}

#[derive(Clone, Debug)]
pub struct DelayLine {
    buffer: Vec<f32>,
    cursor: usize,
    delay: usize,
}

impl DelayLine {
    pub fn new(max_delay_samples: usize, delay_samples: usize) -> Self {
        let capacity = max_delay_samples.saturating_add(1).max(1);
        Self {
            buffer: vec![0.0; capacity],
            cursor: 0,
            delay: delay_samples.min(capacity - 1),
        }
    }

    pub fn set_delay_samples(&mut self, delay_samples: usize) {
        self.delay = delay_samples.min(self.buffer.len() - 1);
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        self.process_sample_pair(input, self.delay).0
    }

    /// Writes each input sample once and reads it at the configured delay and
    /// a second tap. This lets delay changes crossfade without cloning history.
    pub fn process_sample_pair(&mut self, input: f32, second_delay: usize) -> (f32, f32) {
        let len = self.buffer.len();
        let cursor = self.cursor;
        self.buffer[cursor] = input;
        let first = self.buffer[delayed_index(cursor, len, self.delay)];
        let second = self.buffer[delayed_index(cursor, len, second_delay.min(len - 1))];
        self.cursor += 1;
        if self.cursor == len {
            self.cursor = 0;
        }
        (first, second)
    }
}

fn delayed_index(cursor: usize, len: usize, delay: usize) -> usize {
    if delay <= cursor {
        cursor - delay
    } else {
        len - (delay - cursor)
    }
}

#[derive(Debug)]
pub struct Limiter {
    ceiling: f32,
    lookahead: Vec<f32>,
    cursor: usize,
}

impl Clone for Limiter {
    fn clone(&self) -> Self {
        Self {
            ceiling: self.ceiling,
            lookahead: self.lookahead.clone(),
            cursor: self.cursor,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.ceiling = source.ceiling;
        self.lookahead.clone_from(&source.lookahead);
        self.cursor = source.cursor;
    }
}

impl Limiter {
    pub fn new(lookahead_samples: usize, ceiling_db: f32) -> Self {
        Self {
            ceiling: 10.0_f32.powf(ceiling_db.clamp(-12.0, 0.0) / 20.0),
            lookahead: vec![0.0; lookahead_samples.max(1)],
            cursor: 0,
        }
    }

    pub fn set_ceiling_db(&mut self, ceiling_db: f32) {
        self.ceiling = 10.0_f32.powf(ceiling_db.clamp(-12.0, 0.0) / 20.0);
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        let output = self.lookahead[self.cursor];
        self.lookahead[self.cursor] = input;
        self.cursor += 1;
        if self.cursor == self.lookahead.len() {
            self.cursor = 0;
        }
        output.clamp(-self.ceiling, self.ceiling)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PeakRms {
    pub peak: f32,
    pub rms: f32,
}

impl PeakRms {
    pub fn measure(samples: &[f32]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut peak: f32 = 0.0;
        let mut energy: f32 = 0.0;
        for sample in samples {
            peak = peak.max(sample.abs());
            energy += sample * sample;
        }
        Self {
            peak,
            rms: (energy / samples.len() as f32).sqrt(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_eq_bypasses_all_filters_and_active_bands_keep_their_order() {
        let mut eq = GraphicEq31::new(48_000.0);
        for index in 0..256 {
            let sample = (index as f32 * 0.17).sin();
            assert_eq!(eq.process_sample(sample), sample);
        }

        eq.set_band(27, 4.0);
        eq.set_band(3, -2.0);
        assert_eq!(&eq.active_bands[..eq.active_count], &[3, 27]);
        eq.set_band(3, 0.0);
        assert_eq!(&eq.active_bands[..eq.active_count], &[27]);
    }

    #[test]
    fn paired_delay_reads_match_two_independent_lines_across_wraps() {
        let mut shared = DelayLine::new(5, 1);
        let mut first = DelayLine::new(5, 1);
        let mut second = DelayLine::new(5, 4);

        for sample in (0..64).map(|value| value as f32 * 0.25 - 4.0) {
            let (shared_first, shared_second) = shared.process_sample_pair(sample, 4);
            assert_eq!(shared_first, first.process_sample(sample));
            assert_eq!(shared_second, second.process_sample(sample));
        }

        shared.set_delay_samples(4);
        for sample in (64..96).map(|value| value as f32 * -0.125) {
            assert_eq!(shared.process_sample(sample), second.process_sample(sample));
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParameterRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining: usize,
}

impl ParameterRamp {
    pub fn new(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            step: 0.0,
            remaining: 0,
        }
    }

    pub fn set_target(&mut self, target: f32, samples: usize) {
        self.target = target;
        self.remaining = samples;
        self.step = if samples == 0 {
            0.0
        } else {
            (target - self.current) / samples as f32
        };
    }

    pub fn next(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current += self.step;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            }
        }
        self.current
    }

    pub fn value(&self) -> f32 {
        self.current
    }
}
