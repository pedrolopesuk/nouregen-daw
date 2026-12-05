// Delay lengths and feedback matrix adapted from Xirius at 1d840dd under MIT.
// Copyright (c) 2026 The Xirius Authors. See licenses/Xirius-MIT.txt.

const DELAYS_MS: [f32; 8] = [29.7, 37.1, 41.1, 47.3, 53.3, 59.9, 67.7, 73.3];

fn room_scale(size: f32) -> f32 {
    0.4 + 0.012 * size
}

pub(crate) fn first_reflection_seconds(size: f32) -> f32 {
    DELAYS_MS[0] * room_scale(size) * 0.001
}

pub(crate) struct Room {
    rate: f32,
    lines: [Vec<f32>; 8],
    damped: [f32; 8],
    cursor: usize,
    size: Option<f32>,
}

impl Room {
    pub fn new(rate: u32) -> Self {
        let capacity = (rate as f32 * 0.12).ceil() as usize + 2;
        Self {
            rate: rate as f32,
            lines: std::array::from_fn(|_| vec![0.0; capacity]),
            damped: [0.0; 8],
            cursor: 0,
            size: None,
        }
    }

    pub fn run(&mut self, frames: &mut [[f32; 2]], size: f32, decay: f32, damping: f32, mix: f32) {
        let length = self.lines[0].len();
        let damping =
            1.0 - (-std::f32::consts::TAU * damping.min(self.rate * 0.45) / self.rate).exp();
        let size = room_scale(size);
        let smooth = 1.0 - (-40.0 / self.rate).exp();
        let scale = self.size.get_or_insert(size);
        let feedback = DELAYS_MS.map(|ms| 10.0_f32.powf(-0.003 * ms * size / decay));
        for frame in frames {
            *scale += (size - *scale) * smooth;
            let wet: [f32; 8] = std::array::from_fn(|index| {
                let delay = DELAYS_MS[index] * *scale * self.rate * 0.001;
                let offset = delay as usize;
                let head = (self.cursor + length - offset) % length;
                let prior = (head + length - 1) % length;
                let line = &self.lines[index];
                line[head] + (line[prior] - line[head]) * delay.fract()
            });
            for (value, sample) in self.damped.iter_mut().zip(wet) {
                *value += (sample - *value) * damping;
            }
            let mut coupled = self.damped;
            for stride in [1, 2, 4] {
                for start in (0..8).step_by(stride * 2) {
                    for left in start..start + stride {
                        let right = left + stride;
                        let (a, b) = (coupled[left], coupled[right]);
                        coupled[left] = a + b;
                        coupled[right] = a - b;
                    }
                }
            }
            for index in 0..8 {
                let sign = if index & 2 == 0 { 1.0 } else { -1.0 };
                let dry = frame[index & 1] * sign * 0.27;
                let next = dry + coupled[index] * feedback[index] * 0.3535534;
                self.lines[index][self.cursor] = if next.abs() < 1e-20 { 0.0 } else { next };
            }
            let stereo = [
                (wet[0] + wet[2] - wet[4] - wet[6]) * 0.5,
                (wet[1] - wet[3] + wet[5] - wet[7]) * 0.5,
            ];
            for (sample, reverberated) in frame.iter_mut().zip(stereo) {
                *sample += (reverberated - *sample) * mix;
            }
            self.cursor = (self.cursor + 1) % length;
        }
    }
}
