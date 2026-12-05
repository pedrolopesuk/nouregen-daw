use serde::Serialize;
use std::f64::consts::TAU;

const SIZE: usize = 4096;
const EDGES: [f64; 11] = [
    23.0, 45.0, 90.0, 180.0, 360.0, 720.0, 1440.0, 2880.0, 5760.0, 11_520.0, 22_000.0,
];

pub(super) struct Spectrum {
    rate: u32,
    frames: usize,
    windows: usize,
    interval: usize,
    window: Vec<f64>,
    buffer: Vec<[f64; 2]>,
    power: Vec<f64>,
}

#[derive(Serialize)]
pub(super) struct Bands {
    windows: usize,
    bin_width_hz: f64,
    bands: Vec<Band>,
}

#[derive(Serialize)]
struct Band {
    low_hz: f64,
    high_hz: f64,
    rms_dbfs: Option<f64>,
    strongest_bin_hz: Option<f64>,
}

impl Spectrum {
    pub(super) fn new(rate: u32) -> Self {
        Self {
            rate,
            frames: 0,
            windows: 0,
            interval: (rate as usize / 4).max(SIZE),
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f64 / SIZE as f64).cos())
                .collect(),
            buffer: vec![[0.0; 2]; SIZE],
            power: vec![0.0; SIZE / 2],
        }
    }

    pub(super) fn push(&mut self, frames: &[[f32; 2]]) {
        for frame in frames {
            let i = self.frames % self.interval;
            self.frames += 1;
            if i >= SIZE {
                continue;
            }
            let idx = i.reverse_bits() >> (usize::BITS - SIZE.ilog2());
            self.buffer[idx] = frame.map(|sample| f64::from(sample) * self.window[i]);
            if i == SIZE - 1 {
                self.transform();
            }
        }
    }

    fn transform(&mut self) {
        fft_bit_reversed(&mut self.buffer);
        for (bin, power) in self.power.iter_mut().enumerate().skip(1) {
            let [a, b] = self.buffer[bin];
            let [c, d] = self.buffer[SIZE - bin];
            *power += a * a + b * b + c * c + d * d;
        }
        self.windows += 1;
    }

    pub(super) fn readings(self) -> Bands {
        let resolution = f64::from(self.rate) / SIZE as f64;
        let normalize =
            1.0 / (SIZE as f64 * SIZE as f64 * 0.375 * 2.0 * self.windows.max(1) as f64);
        let bands = EDGES
            .windows(2)
            .map(|edge| {
                let [low_hz, high_hz] = [edge[0], edge[1]];
                let from = (low_hz / resolution).ceil() as usize;
                let through = (high_hz / resolution).ceil() as usize;
                let power = self
                    .power
                    .get(from..through.min(self.power.len()))
                    .unwrap_or_default();
                let rms = power.iter().sum::<f64>() * normalize;
                let strongest = power.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
                Band {
                    low_hz,
                    high_hz,
                    rms_dbfs: (rms > 0.0).then(|| 10.0 * rms.log10()),
                    strongest_bin_hz: strongest
                        .filter(|(_, power)| **power > 0.0)
                        .map(|(bin, _)| (from + bin) as f64 * resolution),
                }
            })
            .collect();
        Bands {
            windows: self.windows,
            bin_width_hz: resolution,
            bands,
        }
    }
}

pub(crate) fn fft_bit_reversed(buffer: &mut [[f64; 2]]) {
    for stage in 1..=buffer.len().ilog2() {
        let stride = 1 << stage;
        let (sin, cos) = (-TAU / stride as f64).sin_cos();
        for group in buffer.chunks_exact_mut(stride) {
            let (left, right) = group.split_at_mut(stride / 2);
            let mut phase = [1.0, 0.0];
            for (a, b) in left.iter_mut().zip(right) {
                let term = [
                    b[0] * phase[0] - b[1] * phase[1],
                    b[0] * phase[1] + b[1] * phase[0],
                ];
                *b = [a[0] - term[0], a[1] - term[1]];
                *a = [a[0] + term[0], a[1] + term[1]];
                phase = [
                    phase[0] * cos - phase[1] * sin,
                    phase[0] * sin + phase[1] * cos,
                ];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_energy_remains_visible_when_mono_fold_down_nulls() {
        let rate = 48_000;
        let mut spectrum = Spectrum::new(rate);
        let samples: Vec<_> = (0..SIZE)
            .map(|i| {
                let sine = (TAU * 64.0 * i as f64 / SIZE as f64).sin() as f32 * 0.5;
                [sine, -sine]
            })
            .collect();
        spectrum.push(&samples);
        let readings = spectrum.readings();
        let mid = &readings.bands[5];
        assert_eq!(mid.strongest_bin_hz, Some(750.0));
        assert!((mid.rms_dbfs.unwrap() + 9.03).abs() < 0.1);
    }
}
