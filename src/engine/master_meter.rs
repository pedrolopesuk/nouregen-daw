use super::BLOCK;
use ebur128::{EbuR128, Mode};
use rtrb::{Producer, RingBuffer};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};

#[derive(Clone, Copy, Default)]
pub(crate) struct Readings {
    pub momentary: Option<f64>,
    pub maximum_momentary: Option<f64>,
    pub short_term: Option<f64>,
    pub integrated: Option<f64>,
    pub range: Option<f64>,
    pub true_peak: Option<f64>,
    pub true_peak_channels: [Option<f64>; 2],
    pub seconds: f64,
    pub correlation: Option<f64>,
    pub mono_change: Option<f64>,
    pub balance: Option<f64>,
    pub clipped: u64,
    pub overs: u64,
    pub unders: u64,
    pub incomplete: bool,
}

pub(crate) struct MasterMeter {
    readings: Mutex<Readings>,
    generation: AtomicU32,
    target: AtomicU32,
}

impl Default for MasterMeter {
    fn default() -> Self {
        Self {
            readings: Mutex::default(),
            generation: AtomicU32::new(0),
            target: AtomicU32::new((-12.0_f32).to_bits()),
        }
    }
}

impl MasterMeter {
    pub fn readings(&self) -> Readings {
        self.readings.lock().map(|value| *value).unwrap_or_default()
    }

    pub fn reset(&self) {
        self.generation.fetch_add(1, Relaxed);
    }

    pub fn set_target(&self, target: f32) {
        let bits = target.to_bits();
        if self.target.swap(bits, Relaxed) != bits {
            self.reset();
        }
    }
}

struct Packet {
    frames: [[f32; 2]; BLOCK],
    count: usize,
    clipped: u64,
    generation: u32,
}

pub(super) struct MasterFeed {
    tx: Producer<Packet>,
    state: Arc<MasterMeter>,
    dropped: Arc<AtomicBool>,
}

impl MasterFeed {
    pub(super) fn push(&mut self, frames: &[[f32; 2]], clipped: u64) {
        let mut packet = Packet {
            frames: [[0.0; 2]; BLOCK],
            count: frames.len(),
            clipped,
            generation: self.state.generation.load(Relaxed),
        };
        packet.frames[..frames.len()].copy_from_slice(frames);
        if self.tx.push(packet).is_err() {
            self.dropped.store(true, Relaxed);
        }
    }
}

fn meter(rate: u32) -> Result<EbuR128, ebur128::Error> {
    EbuR128::new(
        2,
        rate,
        Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::HISTOGRAM,
    )
}

pub(super) fn start(rate: u32, state: Arc<MasterMeter>) -> Option<MasterFeed> {
    let mut meter_state = meter(rate).ok()?;
    let (tx, mut rx) = RingBuffer::<Packet>::new(256);
    let dropped = Arc::new(AtomicBool::new(false));
    let (readings, lost) = (Arc::clone(&state), Arc::clone(&dropped));
    std::thread::Builder::new()
        .name("tandem-master-meter".into())
        .spawn(move || {
            let mut generation = readings.generation.load(Relaxed);
            let mut analysis = Analysis::default();
            loop {
                let requested = readings.generation.load(Relaxed);
                if generation != requested {
                    let Ok(fresh) = meter(rate) else { break };
                    meter_state = fresh;
                    generation = requested;
                    analysis = Analysis::default();
                    lost.store(false, Relaxed);
                    if let Ok(mut current) = readings.readings.lock() {
                        *current = Readings::default();
                    }
                }
                let Ok(packet) = rx.pop() else {
                    if rx.is_abandoned() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(12));
                    continue;
                };
                if packet.generation != generation {
                    continue;
                }
                if meter_state
                    .add_frames_f32(packet.frames[..packet.count].as_flattened())
                    .is_err()
                {
                    break;
                }
                let target = f64::from(f32::from_bits(readings.target.load(Relaxed)));
                if analysis.update(&packet, &meter_state, f64::from(rate), target) {
                    analysis.result.incomplete |= lost.swap(false, Relaxed);
                    if let Ok(mut current) = readings.readings.lock() {
                        *current = analysis.result;
                    }
                }
            }
        })
        .ok()?;
    Some(MasterFeed { tx, state, dropped })
}

#[derive(Default)]
struct Analysis {
    result: Readings,
    frames: u64,
    next_update: u64,
    last_departure: i8,
    left: f64,
    right: f64,
    cross: f64,
}

impl Analysis {
    fn update(&mut self, packet: &Packet, meter: &EbuR128, rate: f64, target: f64) -> bool {
        self.frames += packet.count as u64;
        self.result.clipped += packet.clipped;
        for frame in &packet.frames[..packet.count] {
            let [left, right] = frame.map(f64::from);
            self.left += left * left;
            self.right += right * right;
            self.cross += left * right;
        }
        if self.frames < self.next_update {
            return false;
        }
        self.next_update = self.frames + (rate / 10.0) as u64;
        let seconds = self.frames as f64 / rate;
        let finite = |value: Result<f64, ebur128::Error>| value.ok().filter(|v| v.is_finite());
        self.result.seconds = seconds;
        if seconds >= 0.4 {
            self.result.momentary = finite(meter.loudness_momentary());
            if let Some(value) = self.result.momentary {
                self.result.maximum_momentary = Some(
                    self.result
                        .maximum_momentary
                        .map_or(value, |old| old.max(value)),
                );
            }
            self.result.integrated = finite(meter.loudness_global());
        }
        if seconds >= 3.0 {
            self.result.short_term = finite(meter.loudness_shortterm());
            self.result.range = self
                .result
                .integrated
                .and_then(|_| finite(meter.loudness_range()));
            let departure = self.result.short_term.map_or(0, |value| {
                if value > target + 2.0 {
                    1
                } else if value < target - 2.0 {
                    -1
                } else {
                    0
                }
            });
            if departure != self.last_departure {
                self.result.overs += u64::from(departure == 1);
                self.result.unders += u64::from(departure == -1);
                self.last_departure = departure;
            }
        }
        self.result.true_peak_channels = [0, 1].map(|channel| {
            finite(meter.true_peak(channel))
                .filter(|&peak| peak > 0.0)
                .map(|peak| 20.0 * peak.log10())
        });
        self.result.true_peak = self
            .result
            .true_peak_channels
            .into_iter()
            .flatten()
            .reduce(f64::max);
        let power = self.left + self.right;
        if self.left > 0.0 && self.right > 0.0 {
            self.result.correlation =
                Some((self.cross / (self.left * self.right).sqrt()).clamp(-1.0, 1.0));
            self.result.balance = Some(10.0 * (self.right / self.left).log10());
        }
        if power > 0.0 {
            self.result.mono_change =
                Some(10.0 * ((power + 2.0 * self.cross).max(0.0) / (2.0 * power)).log10());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_live_loudness_peak_and_mono_for_a_stereo_tone() {
        let rate = 48_000;
        let mut meter = meter(rate).unwrap();
        let mut analysis = Analysis::default();
        let mut packet = Packet {
            frames: [[0.0; 2]; BLOCK],
            count: BLOCK,
            generation: 0,
            clipped: 0,
        };
        for block in 0..1500 {
            for (index, frame) in packet.frames.iter_mut().enumerate() {
                let phase = std::f32::consts::TAU * ((block * BLOCK + index) % 48) as f32 / 48.0;
                *frame = [phase.sin() * 0.25; 2];
            }
            meter.add_frames_f32(packet.frames.as_flattened()).unwrap();
            analysis.update(&packet, &meter, f64::from(rate), -12.0);
        }
        let result = analysis.result;
        assert!((result.true_peak.unwrap() + 12.04).abs() < 0.2);
        assert!((result.integrated.unwrap() - result.short_term.unwrap()).abs() < 0.15);
        assert_eq!(result.correlation, Some(1.0));
        assert_eq!(result.mono_change, Some(0.0));
        assert_eq!(result.clipped, 0);
    }
}
