use super::{EXPORT_RATE, MASTER_METERS, TRACK_STEREO, render_offline};
use crate::project::{AnyError, Project};
use ebur128::{EbuR128, Mode};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Default)]
struct StereoPower {
    left: f64,
    right: f64,
    cross: f64,
}

impl StereoPower {
    fn push(&mut self, [left, right]: [f64; 2]) {
        self.left += left * left;
        self.right += right * right;
        self.cross += left * right;
    }

    fn readings(&self) -> StereoReadings {
        let total = self.left + self.right;
        let both = self.left.min(self.right) > 0.0;
        let mid = (total + 2.0 * self.cross).clamp(0.0, 2.0 * total);
        StereoReadings {
            correlation: both
                .then(|| (self.cross / (self.left * self.right).sqrt()).clamp(-1.0, 1.0)),
            balance_right_minus_left_db: both.then(|| 10.0 * (self.right / self.left).log10()),
            side_energy_fraction: (total > 0.0).then(|| 1.0 - mid / (2.0 * total)),
            mono_fold_down_change_db: (mid > 0.0).then(|| 10.0 * (mid / (2.0 * total)).log10()),
            mono_null: total > 0.0 && mid == 0.0,
        }
    }
}

#[derive(Serialize)]
struct StereoReadings {
    correlation: Option<f64>,
    balance_right_minus_left_db: Option<f64>,
    side_energy_fraction: Option<f64>,
    mono_fold_down_change_db: Option<f64>,
    mono_null: bool,
}

#[derive(Serialize)]
pub(crate) struct AnalysisSection {
    pub(crate) name: String,
    pub(crate) start_beat: f64,
    pub(crate) end_beat: f64,
}

pub(crate) fn analysis_sections(project: &Project) -> Vec<AnalysisSection> {
    let end = project.end();
    if end <= 0.0 {
        return Vec::new();
    }
    let mut boundaries: Vec<_> = project
        .locators
        .iter()
        .filter(|locator| locator.beat >= 0.0 && locator.beat < end)
        .map(|locator| (locator.beat, locator.name.clone()))
        .collect();
    boundaries.sort_by(|a, b| a.0.total_cmp(&b.0));
    boundaries.dedup_by(|a, b| a.0 == b.0);
    if boundaries.is_empty() {
        boundaries.extend(
            (0..)
                .map(|index| (index, index as f64 * 64.0))
                .take_while(|&(_, beat)| beat < end)
                .map(|(index, beat)| {
                    (
                        beat,
                        format!(
                            "Bars {}–{}",
                            index * 16 + 1,
                            ((beat + 64.0).min(end) / 4.0).ceil() as usize
                        ),
                    )
                }),
        );
    }
    if boundaries.first().is_none_or(|section| section.0 > 0.0) {
        boundaries.insert(0, (0.0, "Opening".into()));
    }
    boundaries
        .iter()
        .enumerate()
        .map(|(index, (start, name))| AnalysisSection {
            name: name.clone(),
            start_beat: *start,
            end_beat: boundaries.get(index + 1).map_or(end, |next| next.0),
        })
        .collect()
}

#[derive(Default)]
struct StereoAnalysis {
    full: StereoPower,
    low: StereoPower,
}

#[derive(Serialize)]
struct SectionReadings {
    section: AnalysisSection,
    full_band: StereoReadings,
    low_band: StereoReadings,
}

#[derive(Default)]
struct Levels {
    peak: [f32; 2],
    power: [f64; 2],
}

impl Levels {
    fn add(&mut self, peaks: &[f32], power: &[f64]) {
        for channel in 0..2 {
            self.peak[channel] = self.peak[channel].max(peaks[channel]);
            self.power[channel] += power[channel];
        }
    }

    fn peak_dbfs(&self) -> [Option<f64>; 2] {
        self.peak.map(|value| dbfs(f64::from(value)))
    }

    fn rms_dbfs(&self, frames: usize) -> [Option<f64>; 2] {
        self.power.map(|power| dbfs((power / frames as f64).sqrt()))
    }
}

#[derive(Serialize)]
struct TrackLevels {
    track: usize,
    name: String,
    muted: bool,
    solo: bool,
    post_fader_peak_dbfs: [Option<f64>; 2],
    post_fader_rms_dbfs: [Option<f64>; 2],
    stereo: StereoReadings,
    post_fader_samples_above_full_scale: u64,
}

#[derive(Serialize)]
struct LoudestWindow {
    short_term_lufs: f64,
    start_beat: f64,
    end_beat: f64,
}

#[derive(Serialize)]
struct DynamicsReduction {
    device: usize,
    track: usize,
    name: String,
    maximum_gain_reduction_db: f64,
    peak_reduction_block_start_beat: Option<f64>,
    input_peak_dbfs: Option<f64>,
    output_peak_dbfs: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct MixMeasurements {
    sample_rate_hz: u32,
    duration_seconds: f64,
    integrated_lufs: Option<f64>,
    loudness_range_lu: Option<f64>,
    true_peak_dbtp: [Option<f64>; 2],
    peak_before_output_clamp_dbfs: [Option<f64>; 2],
    rms_before_output_clamp_dbfs: [Option<f64>; 2],
    crest_factor_db: [Option<f64>; 2],
    clipped_output_samples: [u64; 2],
    stereo_correlation: Option<f64>,
    stereo_full_band: StereoReadings,
    stereo_low_band: StereoReadings,
    stereo_low_pass_hz: f64,
    low_band_rms_dbfs: [Option<f64>; 2],
    approximate_low_mid_rms_dbfs: [Option<f64>; 2],
    stereo_by_section: Vec<SectionReadings>,
    worst_active_stereo_second: Option<PhaseWindow>,
    loudest_three_seconds: Option<LoudestWindow>,
    tracks: Vec<TrackLevels>,
    stock_dynamics: Vec<DynamicsReduction>,
    sampled_stereo_spectrum: super::spectrum::Bands,
}

impl MixMeasurements {
    pub(crate) fn master_quality_report(&self) -> String {
        let decimal = |value: Option<f64>, unit: &str| {
            value.map_or_else(|| "—".into(), |value| format!("{value:.2}{unit}"))
        };
        let full = &self.stereo_full_band;
        let low = &self.stereo_low_band;
        let worst = self
            .worst_active_stereo_second
            .as_ref()
            .and_then(|window| {
                Some(format!(
                    "{:+.2} at {:.0} s",
                    window.stereo.correlation?, window.start_seconds
                ))
            })
            .unwrap_or_else(|| "—".into());
        let fold = |band: &StereoReadings| {
            if band.mono_null {
                "null".into()
            } else {
                decimal(band.mono_fold_down_change_db, " dB")
            }
        };
        format!(
            "- Loudness range: {} · loudest 3 s: {}\n- Crest factor L/R: {} / {} · balance R−L: {}\n- Stereo correlation full/low: {} / {} · worst active second: {worst}\n- Mono fold-down full/low: {} / {} · low band: ≈{} Hz",
            decimal(self.loudness_range_lu, " LU"),
            decimal(
                self.loudest_three_seconds
                    .as_ref()
                    .map(|window| window.short_term_lufs),
                " LUFS"
            ),
            decimal(self.crest_factor_db[0], " dB"),
            decimal(self.crest_factor_db[1], " dB"),
            decimal(full.balance_right_minus_left_db, " dB"),
            decimal(full.correlation, ""),
            decimal(low.correlation, ""),
            fold(full),
            fold(low),
            self.stereo_low_pass_hz,
        )
    }

    pub(crate) fn mastering_levels(&self) -> Option<MasteringLevels> {
        Some(MasteringLevels {
            lufs: self.integrated_lufs?,
            true_peak: self.true_peak_dbtp.into_iter().flatten().reduce(f64::max)?,
            pre_clamp_peak: self
                .peak_before_output_clamp_dbfs
                .into_iter()
                .flatten()
                .reduce(f64::max)?,
            clipped_samples: self.clipped_output_samples.into_iter().sum(),
        })
    }

    pub(crate) fn reduction_at(&self, device: usize) -> f64 {
        self.stock_dynamics
            .iter()
            .find(|item| item.device == device)
            .map_or(0.0, |item| item.maximum_gain_reduction_db)
    }
}

pub(crate) struct MasteringLevels {
    pub(crate) lufs: f64,
    pub(crate) true_peak: f64,
    pub(crate) pre_clamp_peak: f64,
    pub(crate) clipped_samples: u64,
}

#[derive(Serialize)]
struct PhaseWindow {
    start_seconds: f64,
    end_seconds: f64,
    rms_dbfs: f64,
    stereo: StereoReadings,
}

fn dbfs(amplitude: f64) -> Option<f64> {
    (amplitude.is_finite() && amplitude > 0.0).then(|| 20.0 * amplitude.log10())
}

pub(crate) fn measure_mix(
    project: &Project,
    cancel: &AtomicBool,
) -> Result<MixMeasurements, AnyError> {
    let mut meter = EbuR128::new(2, EXPORT_RATE, Mode::I | Mode::LRA | Mode::TRUE_PEAK)?;
    let mut spectrum = super::spectrum::Spectrum::new(EXPORT_RATE);
    let mut master = Levels::default();
    let mut tracks: Vec<_> = project.tracks.iter().map(|_| Levels::default()).collect();
    let mut track_cross = vec![0.0; tracks.len()];
    let mut track_overloads = vec![0_u64; tracks.len()];
    let mut clipped_output_samples = [0_u64; 2];
    let mut sample_count = 0;
    let mut stereo = StereoAnalysis::default();
    let sections = analysis_sections(project);
    let mut section_power: Vec<_> = sections.iter().map(|_| StereoAnalysis::default()).collect();
    let mut section_index = 0;
    let mut second = StereoPower::default();
    let mut worst: Option<PhaseWindow> = None;
    const LOW_PASS_HZ: f64 = 120.0;
    let low_step = 1.0 - (-std::f64::consts::TAU * LOW_PASS_HZ / f64::from(EXPORT_RATE)).exp();
    let upper_step = 1.0 - (-std::f64::consts::TAU * 250.0 / f64::from(EXPORT_RATE)).exp();
    let mut low_state = [0.0; 2];
    let mut upper_state = [0.0; 2];
    let mut low_mid_power = StereoPower::default();
    let mut loudest_three_seconds: Option<LoudestWindow> = None;
    let rate = EXPORT_RATE as usize;
    let mut next_window = rate * 3;
    let mut stock_dynamics: Vec<_> = project
        .effects
        .iter()
        .enumerate()
        .filter(|(_, effect)| {
            effect.enabled
                && crate::core_library::identify(effect)
                    .is_some_and(crate::core_library::Device::reports_reduction)
        })
        .map(|(device, effect)| DynamicsReduction {
            device,
            track: effect.target,
            name: effect.name.clone(),
            maximum_gain_reduction_db: 0.0,
            peak_reduction_block_start_beat: None,
            input_peak_dbfs: None,
            output_peak_dbfs: None,
        })
        .collect();
    render_offline(project.clone(), |frames, levels, meters| {
        if cancel.load(Relaxed) {
            return Err("Cancelled.".into());
        }
        if levels.invalid_master_samples > 0 {
            return Err("The master produced a non-finite signal during rendering.".into());
        }
        master.add(
            &levels.peaks[MASTER_METERS..],
            &levels.power[MASTER_METERS..],
        );
        for (index, track) in tracks.iter_mut().enumerate() {
            let channel = TRACK_STEREO + index * 2;
            track.add(&levels.peaks[channel..], &levels.power[channel..]);
            track_cross[index] += levels.track_cross_power[index];
            track_overloads[index] += u64::from(levels.track_overloads[index]);
        }
        for (total, count) in clipped_output_samples.iter_mut().zip(levels.clipped) {
            *total += u64::from(count);
        }
        for dynamics in &mut stock_dynamics {
            if let Some(meter) = &meters[dynamics.device] {
                let [input, minimum_gain, output] = meter.levels();
                let retain_peak = |current: &mut Option<f64>, peak| {
                    if let Some(db) = dbfs(f64::from(peak)) {
                        *current = Some(current.map_or(db, |old| old.max(db)));
                    }
                };
                retain_peak(&mut dynamics.input_peak_dbfs, input);
                retain_peak(&mut dynamics.output_peak_dbfs, output);
                if let Some(reduction) = dbfs(f64::from(minimum_gain)).map(|db| -db)
                    && reduction > dynamics.maximum_gain_reduction_db
                {
                    dynamics.maximum_gain_reduction_db = reduction;
                    dynamics.peak_reduction_block_start_beat =
                        Some(sample_count as f64 / f64::from(EXPORT_RATE) * project.tempo / 60.0);
                }
            }
        }
        for (index, frame) in frames.iter().enumerate() {
            let frame = frame.map(f64::from);
            let sample = sample_count + index + 1;
            let beat = (sample - 1) as f64 * project.tempo / (60.0 * rate as f64);
            while section_index + 1 < sections.len() && beat >= sections[section_index].end_beat {
                section_index += 1;
            }
            for channel in 0..2 {
                low_state[channel] += low_step * (frame[channel] - low_state[channel]);
                upper_state[channel] += upper_step * (frame[channel] - upper_state[channel]);
            }
            low_mid_power.push(std::array::from_fn(|channel| {
                upper_state[channel] - low_state[channel]
            }));
            stereo.full.push(frame);
            stereo.low.push(low_state);
            section_power[section_index].full.push(frame);
            section_power[section_index].low.push(low_state);
            second.push(frame);
            if sample % rate == 0 {
                let reading = second.readings();
                let rms = dbfs(((second.left + second.right) / (2 * rate) as f64).sqrt());
                if let (Some(correlation), Some(rms_dbfs)) = (reading.correlation, rms)
                    && rms_dbfs >= -50.0
                    && worst
                        .as_ref()
                        .is_none_or(|window| correlation < window.stereo.correlation.unwrap_or(1.0))
                {
                    let end_seconds = (sample / rate) as f64;
                    worst = Some(PhaseWindow {
                        start_seconds: end_seconds - 1.0,
                        end_seconds,
                        rms_dbfs,
                        stereo: reading,
                    });
                }
                second = StereoPower::default();
            }
        }
        meter.add_frames_f32(frames.as_flattened())?;
        spectrum.push(frames);
        sample_count += frames.len();
        if sample_count >= next_window {
            next_window += rate;
            let lufs = meter.loudness_shortterm()?;
            if lufs.is_finite()
                && loudest_three_seconds
                    .as_ref()
                    .is_none_or(|window| lufs > window.short_term_lufs)
            {
                let end_beat = sample_count as f64 / f64::from(EXPORT_RATE) * project.tempo / 60.0;
                loudest_three_seconds = Some(LoudestWindow {
                    short_term_lufs: lufs,
                    start_beat: end_beat - 3.0 * project.tempo / 60.0,
                    end_beat,
                });
            }
        }
        Ok(())
    })?;
    let integrated = meter.loudness_global()?;
    let full_band = stereo.full.readings();
    let peak = master.peak_dbfs();
    let rms = master.rms_dbfs(sample_count);
    Ok(MixMeasurements {
        sample_rate_hz: EXPORT_RATE,
        duration_seconds: sample_count as f64 / f64::from(EXPORT_RATE),
        integrated_lufs: integrated.is_finite().then_some(integrated),
        loudness_range_lu: if integrated.is_finite() && sample_count >= rate * 3 {
            Some(meter.loudness_range()?)
        } else {
            None
        },
        true_peak_dbtp: [dbfs(meter.true_peak(0)?), dbfs(meter.true_peak(1)?)],
        peak_before_output_clamp_dbfs: peak,
        rms_before_output_clamp_dbfs: rms,
        crest_factor_db: std::array::from_fn(|channel| Some(peak[channel]? - rms[channel]?)),
        clipped_output_samples,
        stereo_correlation: full_band.correlation,
        stereo_full_band: full_band,
        stereo_low_band: stereo.low.readings(),
        stereo_low_pass_hz: LOW_PASS_HZ,
        low_band_rms_dbfs: [stereo.low.left, stereo.low.right]
            .map(|power| dbfs((power / sample_count as f64).sqrt())),
        approximate_low_mid_rms_dbfs: [low_mid_power.left, low_mid_power.right]
            .map(|power| dbfs((power / sample_count as f64).sqrt())),
        stereo_by_section: sections
            .into_iter()
            .zip(section_power)
            .map(|(section, power)| SectionReadings {
                section,
                full_band: power.full.readings(),
                low_band: power.low.readings(),
            })
            .collect(),
        worst_active_stereo_second: worst,
        loudest_three_seconds,
        stock_dynamics,
        sampled_stereo_spectrum: spectrum.readings(),
        tracks: tracks
            .into_iter()
            .zip(&project.tracks)
            .enumerate()
            .map(|(track, (levels, channel))| TrackLevels {
                track,
                name: channel.name.clone(),
                muted: channel.mute,
                solo: channel.solo,
                post_fader_peak_dbfs: levels.peak_dbfs(),
                post_fader_rms_dbfs: levels.rms_dbfs(sample_count),
                post_fader_samples_above_full_scale: track_overloads[track],
                stereo: StereoPower {
                    left: levels.power[0],
                    right: levels.power[1],
                    cross: track_cross[track],
                }
                .readings(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_readings_distinguish_centered_hard_panned_and_cancelled_audio() {
        for (frame, correlation, side_fraction, mono_null) in [
            ([0.5, 0.5], Some(1.0), 0.0, false),
            ([0.5, 0.0], None, 0.5, false),
            ([0.5, -0.5], Some(-1.0), 1.0, true),
        ] {
            let mut stereo = StereoPower::default();
            stereo.push(frame);
            let readings = stereo.readings();
            assert_eq!(readings.correlation, correlation);
            assert_eq!(readings.side_energy_fraction, Some(side_fraction));
            assert_eq!(readings.mono_null, mono_null);
        }
    }
}
