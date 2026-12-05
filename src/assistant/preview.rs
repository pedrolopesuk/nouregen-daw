use crate::{
    engine::{Command, Engine, OutputSettings, render_excerpt},
    project::{Clip, Project, Region, Source, Track},
};
use ebur128::{EbuR128, Mode};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
    mpsc::{self, Receiver, TryRecvError},
};

const RATE: u32 = 48_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Before,
    After,
}

pub(crate) struct Reading {
    pub(crate) clip: Clip,
    pub(crate) lufs: Option<f64>,
    pub(crate) dbtp: Option<f64>,
    pub(crate) correlation: Option<f64>,
    pub(crate) full_scale_samples: usize,
}

impl Reading {
    fn render(project: Project, range: (f64, f64), cancel: &AtomicBool) -> Result<Self, String> {
        let audio =
            render_excerpt(project, range.0, range.1, cancel).map_err(|error| error.to_string())?;
        let mut meter =
            EbuR128::new(2, RATE, Mode::I | Mode::TRUE_PEAK).map_err(|error| error.to_string())?;
        meter
            .add_frames_f32(audio.as_flattened())
            .map_err(|error| error.to_string())?;
        let mut left = 0.0;
        let mut right = 0.0;
        let mut cross = 0.0;
        let mut full_scale_samples = 0;
        for &frame in &audio {
            let [l, r] = frame.map(f64::from);
            left += l * l;
            right += r * r;
            cross += l * r;
            full_scale_samples += usize::from(l.abs() >= 1.0) + usize::from(r.abs() >= 1.0);
        }
        let beats = audio.len() as f64 / f64::from(RATE) * 2.0;
        Ok(Self {
            clip: Clip::new(
                "Mix preview".into(),
                beats,
                Source::Audio {
                    frames: Arc::new(audio),
                    rate: RATE,
                },
            ),
            lufs: meter.loudness_global().ok().filter(|db| db.is_finite()),
            dbtp: (0..2)
                .filter_map(|channel| meter.true_peak(channel).ok())
                .reduce(f64::max)
                .filter(|&peak| peak > 0.0)
                .map(|peak| 20.0 * peak.log10()),
            correlation: (left > 0.0 && right > 0.0)
                .then(|| (cross / (left * right).sqrt()).clamp(-1.0, 1.0)),
            full_scale_samples,
        })
    }
}

pub(crate) struct Comparison {
    pub(crate) before: Option<Reading>,
    pub(crate) after: Reading,
    pub(crate) range: (f64, f64),
}

pub(crate) struct Preview {
    job: Option<Receiver<Result<Comparison, String>>>,
    cancel: Arc<AtomicBool>,
    pub(crate) comparison: Option<Comparison>,
    pub(crate) error: Option<String>,
    pub(crate) match_level: bool,
    pub(crate) playing: Option<Side>,
    player: Option<Engine>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            job: None,
            cancel: Arc::default(),
            comparison: None,
            error: None,
            match_level: true,
            playing: None,
            player: None,
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.store(true, Relaxed);
    }
}

impl Preview {
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn start(
        &mut self,
        ctx: &eframe::egui::Context,
        before: Option<Project>,
        after: Project,
        range: (f64, f64),
    ) {
        if self.busy() {
            return;
        }
        self.stop();
        self.error = None;
        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::clone(&self.cancel);
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("nouregen-mix-preview".into())
            .spawn(move || {
                let result = (|| {
                    let before = before
                        .map(|project| Reading::render(project, range, &cancel))
                        .transpose()?;
                    let after = Reading::render(after, range, &cancel)?;
                    Ok(Comparison {
                        before,
                        after,
                        range,
                    })
                })();
                let _ = sender.send(result);
                ctx.request_repaint();
            });
        match worker {
            Ok(_) => self.job = Some(receiver),
            Err(error) => self.error = Some(format!("Could not start preview · {error}")),
        }
    }

    pub(crate) fn poll(&mut self) {
        let result = self.job.as_ref().and_then(|job| match job.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Preview interrupted".into())),
        });
        if let Some(result) = result {
            self.job = None;
            match result {
                Ok(comparison) => self.comparison = Some(comparison),
                Err(error) => self.error = Some(error),
            }
        }
        if let (Some(player), Some(side)) = (&self.player, self.playing)
            && self
                .reading(side)
                .is_some_and(|reading| player.meter.beat() >= reading.clip.beats - 0.002)
        {
            self.stop();
        }
    }

    fn reading(&self, side: Side) -> Option<&Reading> {
        let comparison = self.comparison.as_ref()?;
        match side {
            Side::Before => comparison.before.as_ref(),
            Side::After => Some(&comparison.after),
        }
    }

    pub(crate) fn stop(&mut self) {
        self.player = None;
        self.playing = None;
    }

    pub(crate) fn play(&mut self, side: Side, output: &OutputSettings) {
        let Some(reading) = self.reading(side) else {
            return;
        };
        let mut project = Project::empty();
        let mut track = Track::new("Mix preview".into(), 0, None, 1);
        track.gain = 0.0;
        let end = reading.clip.beats;
        track.regions.push(Region {
            start: 0.0,
            clip: reading.clip.clone(),
        });
        project.tracks.push(track);
        let headroom = |reading: &Reading| (-1.0 - reading.dbtp.unwrap_or(-120.0)).min(0.0);
        let audible_level = |reading: &Reading| reading.lufs.map(|lufs| lufs + headroom(reading));
        let matched = if self.match_level {
            self.reading(Side::Before)
                .and_then(audible_level)
                .zip(self.reading(Side::After).and_then(audible_level))
                .zip(reading.lufs)
                .map_or(0.0, |((before, after), active)| before.min(after) - active)
        } else {
            0.0
        };
        project.master = (matched.min(headroom(reading)) as f32).max(-60.0);
        let start = self
            .player
            .as_ref()
            .zip(self.playing.and_then(|side| self.reading(side)))
            .map_or(0.0, |(player, current)| {
                player.meter.beat() * end / current.clip.beats
            })
            .min(end - crate::project::MIN_BEATS)
            .max(0.0);
        self.stop();
        self.error = None;
        match Engine::with_output(&project, output) {
            Ok(mut player) => {
                player.send(Command::PlayTo(start, end));
                self.player = Some(player);
                self.playing = Some(side);
            }
            Err(error) => self.error = Some(format!("Preview output · {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn before_and_after_auditions_render_aligned_with_measured_level_change() {
        let mut project = Project::empty();
        project.master = 0.0;
        let mut track = Track::new("Tone".into(), 0, None, 1);
        track.gain = 0.0;
        let audio = (0..RATE * 2)
            .map(|sample| {
                let phase = std::f32::consts::TAU * (sample % 48) as f32 / 48.0;
                [phase.sin() * 0.3; 2]
            })
            .collect();
        track.regions.push(Region {
            start: 0.0,
            clip: Clip::new(
                "Signal".into(),
                4.0,
                Source::Audio {
                    frames: Arc::new(audio),
                    rate: RATE,
                },
            ),
        });
        project.tracks.push(track);
        let cancel = AtomicBool::new(false);
        let before = Reading::render(project.clone(), (0.5, 3.0), &cancel).unwrap();
        project.master = -6.0;
        let after = Reading::render(project, (0.5, 3.0), &cancel).unwrap();
        assert_eq!(before.clip.beats, after.clip.beats);
        assert!((before.lufs.unwrap() - after.lufs.unwrap() - 6.0).abs() < 0.05);
        assert!((before.dbtp.unwrap() - after.dbtp.unwrap() - 6.0).abs() < 0.05);
        assert_eq!(after.full_scale_samples, 0);
    }
}
