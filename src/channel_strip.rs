use crate::{
    effects::Effect,
    project::{MAX_TRACKS, Project, envelope},
};

pub(crate) const KEY: &str = "channel-utility";
pub(crate) const UID: &str = "tandem:channel-utility";
pub(crate) const TRIM: usize = 0;
pub(crate) const WIDTH: usize = 1;
pub(crate) const DELAY: usize = 2;
pub(crate) const POLARITY: usize = 3;
pub(crate) const PARAMETERS: &[crate::core_library::Parameter] = &[
    ("Trim", 0.5, -24.0, 24.0, 0, "dB"),
    ("Width", 0.5, 0.0, 200.0, 0, "%"),
    ("Delay", 0.5, -100.0, 100.0, 0, "ms"),
    ("Polarity", 0.0, 0.0, 1.0, 1, ""),
];

pub(crate) fn is_utility(effect: &Effect) -> bool {
    effect.uid == UID && effect.path.as_os_str().is_empty()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    pub(crate) trim: f32,
    pub(crate) width: f32,
    pub(crate) delay: f32,
    pub(crate) polarity: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            trim: 0.0,
            width: 100.0,
            delay: 0.0,
            polarity: false,
        }
    }
}

impl Settings {
    pub(crate) fn read(effect: Option<&Effect>, beat: Option<f64>) -> Self {
        let Some(effect) = effect.filter(|effect| effect.enabled) else {
            return Self::default();
        };
        let device = crate::core_library::find(KEY).unwrap();
        Self {
            trim: device.value_at(effect, TRIM, beat),
            width: device.value_at(effect, WIDTH, beat),
            delay: device.value_at(effect, DELAY, beat),
            polarity: device.value_at(effect, POLARITY, beat) >= 0.5,
        }
    }
}

/// The signed offset uses a common causal delay. Include all authored
/// automation points so the shared base is constant across an offline render.
pub(crate) fn advance_reserve(project: &Project) -> f32 {
    project
        .effects
        .iter()
        .filter(|effect| is_utility(effect) && effect.enabled)
        .map(|effect| {
            let manual = -Settings::read(Some(effect), None).delay;
            effect
                .automation
                .iter()
                .filter(|lane| lane.id == DELAY as u32)
                .flat_map(|lane| &lane.points)
                .map(|point| 100.0 - 200.0 * point.value)
                .fold(manual, f32::max)
        })
        .fold(0.0, f32::max)
}

type Frame = [f32; 2];

#[derive(Default)]
struct InputStage {
    current: Option<[f32; 3]>,
}

impl InputStage {
    fn run(&mut self, frames: &mut [Frame], config: Settings, rate: f32) {
        let target = [
            10.0_f32.powf(config.trim / 20.0),
            config.width * 0.01,
            if config.polarity { -1.0 } else { 1.0 },
        ];
        let current = self.current.get_or_insert(target);
        if target == [1.0; 3] && *current == target {
            return;
        }
        let step = 1.0 - (-1.0 / (rate * 0.005)).exp();
        for frame in frames {
            for (value, target) in current.iter_mut().zip(target) {
                *value += (target - *value) * step;
                if (*value - target).abs() < 1e-5 {
                    *value = target;
                }
            }
            let [trim, width, polarity] = *current;
            let gain = trim * polarity;
            if width == 1.0 {
                *frame = frame.map(|sample| sample * gain);
            } else {
                let mid = (frame[0] + frame[1]) * 0.5;
                let side = (frame[0] - frame[1]) * (0.5 * width);
                *frame = [(mid + side) * gain, (mid - side) * gain];
            }
        }
    }
}

struct Delay {
    data: Box<[Frame]>,
    cursor: usize,
    written: usize,
    offset: Option<f32>,
}

impl Delay {
    fn new(capacity: usize) -> Self {
        Self {
            data: vec![[0.0; 2]; capacity + 2].into_boxed_slice(),
            cursor: 0,
            written: 0,
            offset: None,
        }
    }

    fn reset(&mut self) {
        self.offset = None;
        self.cursor = 0;
        self.written = 0;
    }

    fn step(&mut self, sample: Frame, target: f32, smooth: f32) -> Frame {
        let len = self.data.len();
        let target = if (target - target.round()).abs() < 0.001 {
            target.round()
        } else {
            target
        }
        .clamp(0.0, (len - 2) as f32);
        let offset = self.offset.get_or_insert(target);
        *offset += (target - *offset) * smooth;
        if (*offset - target).abs() < 1e-4 {
            *offset = target;
        }
        let whole = *offset as usize;
        let fraction = offset.fract();
        self.data[self.cursor] = sample;
        let read = |delay| {
            if delay <= self.written {
                self.data[(self.cursor + len - delay) % len]
            } else {
                [0.0; 2]
            }
        };
        let a = read(whole);
        let b = read(whole + 1);
        self.cursor = (self.cursor + 1) % len;
        self.written = (self.written + 1).min(len - 1);
        if fraction == 0.0 {
            return a;
        }
        [
            a[0] + (b[0] - a[0]) * fraction,
            a[1] + (b[1] - a[1]) * fraction,
        ]
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Plan {
    pub(crate) base: f32,
    pub(crate) master_reserve: usize,
    pub(crate) master_actual: usize,
    pub(crate) track_latency: [usize; MAX_TRACKS],
}

pub(crate) struct Timing {
    rate: f32,
    effect_slots: [Option<usize>; MAX_TRACKS],
    input: [InputStage; MAX_TRACKS],
    track: [Delay; MAX_TRACKS],
    direct: Delay,
    fader_pre: Delay,
    fader_post: Delay,
    master: Delay,
    settings: [Settings; MAX_TRACKS],
    plan: Plan,
}

impl Timing {
    pub(crate) fn new(project: &Project, rate: u32, inserts: usize) -> Self {
        let mut effect_slots = [None; MAX_TRACKS];
        for (index, effect) in project
            .effects
            .iter()
            .enumerate()
            .filter(|(_, effect)| is_utility(effect))
        {
            if let Some(slot) = effect_slots.get_mut(effect.target) {
                *slot = Some(index);
            }
        }
        let capacity = inserts
            .saturating_add(rate as usize / 2)
            .min(rate as usize * 8);
        Self {
            rate: rate as f32,
            effect_slots,
            input: std::array::from_fn(|_| InputStage::default()),
            track: std::array::from_fn(|_| Delay::new(capacity)),
            direct: Delay::new(capacity),
            master: Delay::new(capacity),
            fader_pre: Delay::new(capacity),
            fader_post: Delay::new(capacity),
            settings: [Settings::default(); MAX_TRACKS],
            plan: Plan::default(),
        }
    }

    pub(crate) fn prepare(
        &mut self,
        project: &Project,
        plan: Plan,
        beat: f64,
        monitor: Option<usize>,
    ) {
        self.plan = plan;
        self.settings = std::array::from_fn(|track| {
            let mut config = Settings::read(
                self.effect_slots[track].and_then(|index| project.effects.get(index)),
                Some(beat),
            );
            // A live source cannot be scheduled ahead of the hardware input.
            if monitor == Some(track) {
                config.delay = config.delay.max(0.0);
            }
            config
        });
    }

    pub(crate) fn process_input(&mut self, track: usize, frames: &mut [Frame]) {
        self.input[track].run(frames, self.settings[track], self.rate);
    }

    pub(crate) fn delay_track(&mut self, track: usize, frames: &mut [Frame]) {
        let target = self.plan.base + self.settings[track].delay * self.rate * 0.001
            - self.plan.track_latency[track] as f32;
        let smooth = 1.0 - (-1.0 / (self.rate * 0.009)).exp();
        for frame in frames {
            *frame = self.track[track].step(*frame, target, smooth);
        }
    }

    pub(crate) fn delay_direct(&mut self, frames: &mut [Frame], master: &mut [f32]) {
        for (frame, gain) in frames.iter_mut().zip(master) {
            *frame = self.direct.step(*frame, self.plan.base, 1.0);
            *gain = self.fader_pre.step([*gain; 2], self.plan.base, 1.0)[0];
        }
    }

    pub(crate) fn finish(&mut self, frames: &mut [Frame], master: &mut [f32]) {
        let compensation = self
            .plan
            .master_reserve
            .saturating_sub(self.plan.master_actual);
        for (frame, gain) in frames.iter_mut().zip(master) {
            *frame = self.master.step(*frame, compensation as f32, 1.0);
            *gain = self
                .fader_post
                .step([*gain; 2], self.plan.master_reserve as f32, 1.0)[0];
        }
    }

    pub(crate) fn reset(&mut self) {
        for track in &mut self.track {
            track.reset();
        }
        self.direct.reset();
        self.master.reset();
        self.fader_pre.reset();
        self.fader_post.reset();
        self.input = std::array::from_fn(|_| InputStage::default());
    }
}

pub(crate) fn oversample(effect: &Effect, beat: Option<f64>) -> bool {
    let id = crate::core_library::eq12::OVERSAMPLE as u32;
    let value = effect
        .controls
        .iter()
        .find(|control| control.id == id)
        .map_or(0.0, |control| control.value as f32);
    let lane = effect.automation.iter().find(|lane| lane.id == id);
    if let Some(beat) = beat {
        lane.and_then(|lane| envelope(&lane.points, beat))
            .unwrap_or(value)
            >= 0.5
    } else {
        value >= 0.5 || lane.is_some_and(|lane| lane.points.iter().any(|point| point.value >= 0.5))
    }
}
