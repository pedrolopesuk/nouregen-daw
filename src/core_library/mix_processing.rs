use std::f32::consts::TAU;

#[derive(Default)]
pub(super) struct MixProcessor {
    filter: [[f32; 2]; 2],
    envelope: f32,
    previous: [f32; 2],
}

pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
}

impl Biquad {
    fn normalized(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            b: b.map(|coefficient| coefficient / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }

    pub(crate) fn sample(&self, input: f32, history: &mut [f32; 2]) -> f32 {
        let output = self.b[0] * input + history[0];
        *history = [
            self.b[1] * input - self.a[0] * output + history[1],
            self.b[2] * input - self.a[1] * output,
        ];
        output
    }

    pub(super) fn peak(rate: f32, frequency: f32, q: f32, db: f32) -> Self {
        let (sin, cos) = (TAU * frequency.min(rate * 0.45) / rate).sin_cos();
        let alpha = sin / (2.0 * q);
        let gain = 10.0_f32.powf(db / 40.0);
        Self::normalized(
            [1.0 + alpha * gain, -2.0 * cos, 1.0 - alpha * gain],
            [1.0 + alpha / gain, -2.0 * cos, 1.0 - alpha / gain],
        )
    }

    pub(crate) fn band(rate: f32, frequency: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * frequency.min(rate * 0.45) / rate).sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    pub(crate) fn cut(rate: f32, frequency: f32, q: f32, kind: usize) -> Self {
        let (sin, cos) = (TAU * frequency.min(rate * 0.45) / rate).sin_cos();
        let alpha = sin / (2.0 * q);
        let b = match kind {
            4 => [(1.0 + cos) * 0.5, -(1.0 + cos), (1.0 + cos) * 0.5],
            5 => [(1.0 - cos) * 0.5, 1.0 - cos, (1.0 - cos) * 0.5],
            _ => [1.0, -2.0 * cos, 1.0],
        };
        Self::normalized(b, [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    pub(super) fn shelf(rate: f32, frequency: f32, db: f32, high: bool, q: f32) -> Self {
        let (sin, cos) = (TAU * frequency.min(rate * 0.45) / rate).sin_cos();
        let a = 10.0_f32.powf(db / 40.0);
        let sum = a + 1.0;
        let diff = a - 1.0;
        let k = a.sqrt() * sin / q.clamp(0.3, 2.0);
        if high {
            Self::normalized(
                [
                    a * (sum + diff * cos + k),
                    -2.0 * a * (diff + sum * cos),
                    a * (sum + diff * cos - k),
                ],
                [
                    sum - diff * cos + k,
                    2.0 * (diff - sum * cos),
                    sum - diff * cos - k,
                ],
            )
        } else {
            Self::normalized(
                [
                    a * (sum - diff * cos + k),
                    2.0 * a * (diff - sum * cos),
                    a * (sum - diff * cos - k),
                ],
                [
                    sum + diff * cos + k,
                    -2.0 * (diff + sum * cos),
                    sum + diff * cos - k,
                ],
            )
        }
    }

    pub(super) fn high_pass(rate: f32, frequency: f32) -> Self {
        let (sin, cos) = (TAU * frequency.min(rate * 0.45) / rate).sin_cos();
        let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
        let norm = 1.0 / (1.0 + alpha);
        let b0 = (1.0 + cos) * 0.5 * norm;
        Self {
            b: [b0, -2.0 * b0, b0],
            a: [-2.0 * cos * norm, (1.0 - alpha) * norm],
        }
    }

    pub(super) fn high_pass_coefficients(&self) -> (f32, f32, f32) {
        (self.b[0], self.a[0], self.a[1])
    }

    pub(crate) fn response(&self, omega: f32) -> [f32; 2] {
        let (sin1, cos1) = f64::from(omega).sin_cos();
        let (sin2, cos2) = (f64::from(omega) * 2.0).sin_cos();
        let [b0, b1, b2] = self.b.map(f64::from);
        let [a1, a2] = self.a.map(f64::from);
        let br = b0 + b1 * cos1 + b2 * cos2;
        let bi = -b1 * sin1 - b2 * sin2;
        let ar = 1.0 + a1 * cos1 + a2 * cos2;
        let ai = -a1 * sin1 - a2 * sin2;
        let norm = (ar * ar + ai * ai).max(f64::EPSILON);
        [
            ((br * ar + bi * ai) / norm) as f32,
            ((bi * ar - br * ai) / norm) as f32,
        ]
    }
}

impl MixProcessor {
    pub(super) fn peak_eq(
        &mut self,
        frames: &mut [[f32; 2]],
        rate: f32,
        frequency: f32,
        q: f32,
        db: f32,
    ) {
        let band = Biquad::peak(rate, frequency, q, db);
        for frame in frames {
            for (sample, history) in frame.iter_mut().zip(&mut self.filter) {
                *sample = band.sample(*sample, history);
            }
        }
    }

    pub(super) fn de_resonate(
        &mut self,
        frames: &mut [[f32; 2]],
        rate: f32,
        settings: [f32; 6],
    ) -> f32 {
        let [frequency, q, threshold, depth, attack, release] = settings;
        let band = Biquad::band(rate, frequency, q);
        let threshold = 10.0_f32.powf(threshold / 20.0);
        let floor = 10.0_f32.powf(-depth / 20.0);
        let smoothing = |ms: f32| 1.0 - (-1000.0 / (rate * ms)).exp();
        let (attack, release) = (smoothing(attack), smoothing(release));
        let mut minimum: f32 = 1.0;
        for frame in frames {
            let filtered = std::array::from_fn::<_, 2, _>(|channel| {
                band.sample(frame[channel], &mut self.filter[channel])
            });
            let level = filtered[0].abs().max(filtered[1].abs());
            self.envelope += (level - self.envelope)
                * if level > self.envelope {
                    attack
                } else {
                    release
                };
            let gain = (threshold / self.envelope.max(threshold)).clamp(floor, 1.0);
            minimum = minimum.min(gain);
            for (sample, band) in frame.iter_mut().zip(filtered) {
                *sample -= (1.0 - gain) * band;
            }
        }
        minimum
    }

    pub(super) fn soft_clip(&mut self, frames: &mut [[f32; 2]], drive: f32, ceiling: f32) -> f32 {
        // Integrate the soft knee over each sample interval to reduce aliasing from waveshaping.
        const KNEE: f32 = 0.5;
        let scale = ceiling / 0.75;
        let curve = |value: f32| {
            let level = value.abs();
            let t = (level - KNEE).clamp(0.0, 0.5);
            (level.min(KNEE) + t - t * t).copysign(value)
        };
        let integral = |value: f32| {
            let level = value.abs();
            let knee = level.min(KNEE);
            let t = (level - KNEE).clamp(0.0, 0.5);
            knee * knee * 0.5 + KNEE * t + t * t * (0.5 - t / 3.0) + (level - 1.0).max(0.0) * 0.75
        };
        let mut minimum: f32 = 1.0;
        for frame in frames {
            for (sample, previous) in frame.iter_mut().zip(&mut self.previous) {
                let current = (*sample * drive / scale).clamp(-4096.0, 4096.0);
                let delta = current - *previous;
                let average = (current + *previous) * 0.5;
                let shaped = if delta.abs() < 1e-3 {
                    curve(average)
                } else {
                    (integral(current) - integral(*previous)) / delta
                };
                let shaped = shaped.clamp(-0.75, 0.75);
                if average.abs() > KNEE {
                    minimum = minimum.min(shaped.abs() / average.abs());
                }
                *sample = shaped * scale;
                *previous = current;
            }
        }
        minimum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resonance_control_cuts_ring_without_cutting_the_sub_band() {
        let tone = |hz: f32| -> Vec<[f32; 2]> {
            (0..48_000)
                .map(|i| [(TAU * i as f32 * hz / 48_000.0).sin() * 0.6; 2])
                .collect()
        };
        let settings = [2000.0, 5.0, -30.0, 6.0, 1.0, 65.0];
        let mut ring = tone(2000.0);
        let mut sub = tone(55.0);
        let cut = MixProcessor::default().de_resonate(&mut ring, 48_000.0, settings);
        MixProcessor::default().de_resonate(&mut sub, 48_000.0, settings);
        let peak = |frames: &[[f32; 2]]| {
            frames[24_000..]
                .iter()
                .map(|frame| frame[0].abs())
                .reduce(f32::max)
                .unwrap()
        };
        assert!((cut - 10.0_f32.powf(-6.0 / 20.0)).abs() < 0.002);
        assert!(peak(&ring) < 0.32);
        assert!((peak(&sub) - 0.6).abs() < 0.01);
    }

    #[test]
    fn soft_clip_holds_the_ceiling_and_reports_reduction() {
        let mut frames = [[2.0, -2.0]; 64];
        let reduction = MixProcessor::default().soft_clip(&mut frames, 1.0, 0.8);
        assert!(reduction < 0.5);
        assert!(
            frames
                .iter()
                .flatten()
                .all(|value| value.abs() <= 0.800_001)
        );
        assert!((frames[63][0] - 0.8).abs() < 1e-6);
    }
}
