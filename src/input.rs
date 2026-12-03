use crate::project::AnyError;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputChannels {
    Mono(u16),
    #[default]
    DefaultPair,
    Stereo(u16),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRoute {
    pub device: Option<String>,
    pub channels: InputChannels,
}

#[derive(Clone)]
pub struct InputDevice {
    pub name: String,
    pub channels: u16,
}

pub fn devices() -> (u16, Vec<InputDevice>) {
    let host = cpal::default_host();
    let default = host
        .default_input_device()
        .and_then(|dev| dev.default_input_config().ok())
        .map_or(0, |cfg| cfg.channels());
    let mut devices = host
        .input_devices()
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|device| {
            let name = device.name().ok()?;
            let channels = device.default_input_config().ok()?.channels();
            Some(InputDevice { name, channels })
        })
        .collect::<Vec<_>>();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices.dedup_by(|a, b| a.name == b.name);
    (default, devices)
}

fn channel_indices(route: InputChannels, total: usize) -> Result<[usize; 2], AnyError> {
    if total == 0 {
        return Err("Input has no channels".into());
    }
    let channels = match route {
        InputChannels::DefaultPair => [0, usize::from(total > 1)],
        InputChannels::Mono(index) => [usize::from(index); 2],
        InputChannels::Stereo(index) => [usize::from(index), usize::from(index) + 1],
    };
    if channels[1] >= total {
        Err("The chosen channel is unavailable on this input".into())
    } else {
        Ok(channels)
    }
}

pub struct MonitorFeed {
    pub track: usize,
    rate: f64,
    rx: Consumer<[f32; 2]>,
    pair: Option<([f32; 2], [f32; 2])>,
    phase: f64,
}

impl MonitorFeed {
    pub fn new(track: usize, rate: u32, rx: Consumer<[f32; 2]>) -> Self {
        Self {
            track,
            rate: f64::from(rate),
            rx,
            pair: None,
            phase: 0.0,
        }
    }

    pub fn next(&mut self, output_rate: f64) -> [f32; 2] {
        if self.pair.is_none() {
            if self.rx.slots() < 32 {
                return [0.0; 2];
            }
            self.pair = self.rx.pop().ok().zip(self.rx.pop().ok());
            self.phase = 0.0;
        }
        let Some((mut a, mut b)) = self.pair else {
            return [0.0; 2];
        };
        let p = self.phase as f32;
        let out = [a[0] + (b[0] - a[0]) * p, a[1] + (b[1] - a[1]) * p];
        self.phase += self.rate / output_rate;
        while self.phase >= 1.0 {
            self.phase -= 1.0;
            a = b;
            let Ok(next) = self.rx.pop() else {
                self.pair = None;
                return out;
            };
            b = next;
        }
        self.pair = Some((a, b));
        out
    }
}

pub struct InputTake {
    stream: Option<cpal::Stream>,
    rx: Consumer<[f32; 2]>,
    fault: Arc<AtomicBool>,
    peak: Arc<AtomicU32>,
    pub rate: u32,
    pub frames: Vec<[f32; 2]>,
}

impl InputTake {
    pub fn start(
        route: &InputRoute,
        capture: bool,
        mut monitor: Option<Producer<[f32; 2]>>,
    ) -> Result<Self, AnyError> {
        let host = cpal::default_host();
        let device = if let Some(name) = &route.device {
            host.input_devices()?
                .find(|device| device.name().is_ok_and(|id| id == *name))
                .ok_or("The selected audio input is unavailable")?
        } else {
            host.default_input_device()
                .ok_or("No default audio input")?
        };
        let supported = device.default_input_config()?;
        let config = supported.config();
        let channels = usize::from(config.channels);
        let rate = config.sample_rate.0;
        let [left_index, right_index] = channel_indices(route.channels, channels)?;
        let (mut tx, rx) = RingBuffer::new(rate as usize * 2);
        let fault = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU32::new(0));
        let live_peak = Arc::clone(&peak);
        let overflow = Arc::clone(&fault);
        let on_fault = Arc::clone(&fault);
        let on_error = move |_| on_fault.store(true, Relaxed);
        let mut callback = move |sample_count: usize, get: &dyn Fn(usize) -> f32| {
            let mut maximum = 0.0_f32;
            for offset in (0..sample_count).step_by(channels) {
                if offset + right_index >= sample_count {
                    break;
                }
                let sample = [get(offset + left_index), get(offset + right_index)].map(|x| {
                    if x.is_finite() {
                        x.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    }
                });
                maximum = maximum.max(sample[0].abs()).max(sample[1].abs());
                if let Some(monitor) = &mut monitor {
                    let _ = monitor.push(sample);
                }
                if capture && tx.push(sample).is_err() {
                    overflow.store(true, Relaxed);
                    break;
                }
            }
            let previous = f32::from_bits(live_peak.load(Relaxed));
            live_peak.store(maximum.max(previous * 0.82).to_bits(), Relaxed);
        };
        macro_rules! input_stream {
            ($type:ty) => {
                device.build_input_stream(
                    &config,
                    move |data: &[$type], _| {
                        callback(data.len(), &|i| cpal::Sample::from_sample(data[i]));
                    },
                    on_error,
                    None,
                )?
            };
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => input_stream!(f32),
            cpal::SampleFormat::F64 => input_stream!(f64),
            cpal::SampleFormat::I16 => input_stream!(i16),
            cpal::SampleFormat::U16 => input_stream!(u16),
            cpal::SampleFormat::I32 => input_stream!(i32),
            cpal::SampleFormat::U32 => input_stream!(u32),
            _ => return Err("Unsupported input sample format".into()),
        };
        stream.play()?;
        Ok(Self {
            stream: Some(stream),
            rx,
            fault,
            peak,
            rate,
            frames: Vec::new(),
        })
    }

    pub fn drain(&mut self) {
        self.frames
            .extend(self.rx.read_chunk(self.rx.slots()).into_iter().flatten());
    }

    pub fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Relaxed))
    }

    pub fn interrupted(&self) -> bool {
        self.fault.load(Relaxed)
    }

    pub fn stop(mut self) -> Vec<[f32; 2]> {
        drop(self.stream.take());
        self.drain();
        self.frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitoring_resamples_a_synthetic_input_without_swapping_channels() {
        let (mut tx, rx) = RingBuffer::new(256);
        for i in 0..64 {
            let v = i as f32 / 64.0;
            tx.push([v, -v]).unwrap();
        }
        let mut feed = MonitorFeed::new(0, 24000, rx);
        assert_eq!(feed.next(48000.0), [0.0, 0.0]);
        assert_eq!(feed.next(48000.0), [0.5 / 64.0, -0.5 / 64.0]);
        assert_eq!(feed.next(48000.0), [1.0 / 64.0, -1.0 / 64.0]);
    }

    #[test]
    fn selected_mono_channel_duplicates_and_stereo_pairs_are_checked() {
        assert_eq!(channel_indices(InputChannels::Mono(2), 4).unwrap(), [2, 2]);
        assert_eq!(
            channel_indices(InputChannels::Stereo(2), 4).unwrap(),
            [2, 3]
        );
        assert!(channel_indices(InputChannels::Stereo(3), 4).is_err());
        assert_eq!(
            channel_indices(InputChannels::DefaultPair, 1).unwrap(),
            [0, 0]
        );
    }

    #[test]
    fn capture_drains_new_frames_once() {
        let (mut tx, rx) = RingBuffer::new(2);
        let mut take = InputTake {
            stream: None,
            rx,
            fault: Arc::new(AtomicBool::new(false)),
            peak: Arc::new(AtomicU32::new(0)),
            rate: 48_000,
            frames: Vec::new(),
        };
        tx.push([0.2, -0.2]).unwrap();
        take.drain();
        take.drain();
        tx.push([0.3, -0.3]).unwrap();
        assert_eq!(take.stop(), [[0.2, -0.2], [0.3, -0.3]]);
    }
}
