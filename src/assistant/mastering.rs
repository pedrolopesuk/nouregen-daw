use super::workspace::Workspace;
use crate::{
    core_library::{DEVICES, Device},
    effects::{Effect, MASTER},
    engine::{MasteringLevels, MixMeasurements, measure_mix},
    project::{Parameter, Project},
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const TRUE_PEAK_LIMIT: f64 = -1.0;
const REDUCTION_LIMIT: f64 = 4.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Target {
    #[default]
    Streaming,
    Loud,
    Club,
}

impl Target {
    pub(crate) const ALL: [Self; 3] = [Self::Streaming, Self::Loud, Self::Club];

    pub(crate) fn lufs(self) -> f64 {
        match self {
            Self::Streaming => -12.0,
            Self::Loud => -8.0,
            Self::Club => -6.0,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming · −12 LUFS",
            Self::Loud => "Loud · −8 LUFS",
            Self::Club => "Club · −6 LUFS",
        }
    }
}

fn device(id: &str) -> Device {
    DEVICES
        .iter()
        .copied()
        .find(|device| device.id == id)
        .expect("stock mastering device")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Clip, Region, Source, Track};
    use std::sync::Arc;

    fn test_mix(impulse: bool) -> Workspace {
        let mut workspace = Workspace::blank_song();
        workspace.project.master = -3.0;
        let mut track = Track::new("Tone".into(), 0, None, workspace.project.scenes.len());
        track.gain = 0.0;
        let frames = (0..96_000)
            .map(|sample| {
                let phase = std::f32::consts::TAU * (sample % 48) as f32 / 48.0;
                let value = if impulse && (24_012..24_024).contains(&sample) {
                    0.98 * phase.sin()
                } else {
                    0.11 * phase.sin()
                };
                [value; 2]
            })
            .collect();
        track.regions.push(Region {
            start: 0.0,
            clip: Clip::new(
                "Tone".into(),
                4.0,
                Source::Audio {
                    frames: Arc::new(frames),
                    rate: 48_000,
                },
            ),
        });
        workspace.project.tracks.push(track);
        workspace
    }

    #[test]
    fn mastering_reaches_target_when_the_mix_has_headroom_and_respects_transients() {
        let cancel = AtomicBool::new(false);
        for impulse in [false, true] {
            let mut workspace = test_mix(impulse);
            workspace.master_target = Target::Club;
            let report = finish(&mut workspace, &cancel).unwrap();
            let final_render = render(&workspace.project, &cancel).unwrap();
            let result = levels(&final_render).unwrap();
            assert!(verified(&result));
            assert!(report.contains("0 clipped samples"));
            assert!(final_render.reduction_at(1) <= REDUCTION_LIMIT + 0.05);
            if impulse {
                assert!(result.lufs < Target::Club.lufs() - 1.0);
            } else {
                assert!((result.lufs - Target::Club.lufs()).abs() < 0.25);
            }
        }
    }
}

fn trim(gain_db: f64, name: &str) -> Effect {
    let mut effect = device("utility").make(MASTER);
    effect.name = name.into();
    effect.controls[0].value = (gain_db.clamp(-24.0, 24.0) + 24.0) / 48.0;
    effect
}

fn verified(levels: &MasteringLevels) -> bool {
    levels.true_peak <= TRUE_PEAK_LIMIT && levels.clipped_samples == 0
}

fn render(project: &Project, cancel: &AtomicBool) -> Result<MixMeasurements, String> {
    if cancel.load(Relaxed) {
        return Err("Cancelled.".into());
    }
    measure_mix(project, cancel).map_err(|error| error.to_string())
}

fn levels(readings: &MixMeasurements) -> Result<MasteringLevels, String> {
    readings
        .mastering_levels()
        .ok_or_else(|| "The draft has no measurable output.".into())
}

pub(super) fn finish(workspace: &mut Workspace, cancel: &AtomicBool) -> Result<String, String> {
    let target_lufs = workspace.master_target.lufs();
    let mut final_readings = render(&workspace.project, cancel)?;
    let pre = levels(&final_readings)?;
    let before_lufs = pre.lufs;
    let mut draft = workspace.project.clone();
    let mut reduction = 0.0;
    let mut passes = Vec::new();
    let mut final_levels = pre;
    let mut limiter_drive = None;

    if !verified(&final_levels) || (before_lufs - target_lufs).abs() > 0.25 {
        let fixed_fader_offset = if draft.lane(MASTER, Parameter::Gain).is_empty() {
            // Put constant fader gain before the limiter so its ceiling can use the output headroom.
            let offset = f64::from(draft.master);
            draft.master = 0.0;
            offset
        } else {
            0.0
        };
        // Master gain is downstream of all devices, including this limiter.
        let greatest_fader_db = draft
            .lane(MASTER, Parameter::Gain)
            .iter()
            .map(|point| f64::from(point.value))
            .reduce(f64::max)
            .unwrap_or_else(|| f64::from(draft.master));
        let ceiling = (TRUE_PEAK_LIMIT - 0.2 - greatest_fader_db).clamp(-12.0, 0.0);
        let headroom =
            ceiling + greatest_fader_db - final_levels.pre_clamp_peak.max(final_levels.true_peak);
        let mut drive = ((target_lufs - before_lufs).min(headroom + REDUCTION_LIMIT - 0.25)
            + fixed_fader_offset)
            .clamp(-24.0, 24.0);
        let drive_index = draft.effects.len();
        draft.effects.push(trim(drive, "Boot Master Drive"));
        let limiter_index = draft.effects.len();
        let mut limiter = device("peak-limiter").make(MASTER);
        limiter.name = "Boot Peak Limiter".into();
        limiter.controls[1].value = (ceiling + 12.0) / 12.0;
        limiter.controls[2].value = (95.0 - 20.0) / 480.0;
        draft.effects.push(limiter);
        final_readings = render(&draft, cancel)?;
        final_levels = levels(&final_readings)?;
        reduction = final_readings.reduction_at(limiter_index);

        let correction = if reduction > REDUCTION_LIMIT {
            REDUCTION_LIMIT - reduction - 0.2
        } else if final_levels.lufs < target_lufs - 0.25 {
            (target_lufs - final_levels.lufs).min((REDUCTION_LIMIT - reduction - 0.3).max(0.0))
        } else {
            0.0
        };
        if correction.abs() >= 0.25 {
            let corrected = (drive + correction).clamp(-24.0, 24.0);
            draft.effects[drive_index] = trim(corrected, "Boot Master Drive");
            let candidate = render(&draft, cancel)?;
            let candidate_reduction = candidate.reduction_at(limiter_index);
            if correction < 0.0 || candidate_reduction <= REDUCTION_LIMIT {
                drive = corrected;
                reduction = candidate_reduction;
                final_levels = levels(&candidate)?;
                final_readings = candidate;
            } else {
                draft.effects[drive_index] = trim(drive, "Boot Master Drive");
                // A stateful plug-in can render differently on a subsequent pass.
                final_readings = render(&draft, cancel)?;
                reduction = final_readings.reduction_at(limiter_index);
                final_levels = levels(&final_readings)?;
            }
        }
        let added_drive = drive - fixed_fader_offset;
        limiter_drive = Some((drive_index, limiter_index, drive));
        passes.push(format!(
            "Mastered with {added_drive:+.1} dB of added drive and up to {reduction:.2} dB of limiting"
        ));
    }

    if !verified(&final_levels) {
        let peak = final_levels.true_peak.max(final_levels.pre_clamp_peak);
        let adjustment = (TRUE_PEAK_LIMIT - 0.1 - peak).min(-0.1);
        draft.effects.push(trim(adjustment, "Boot Output Trim"));
        final_readings = render(&draft, cancel)?;
        final_levels = levels(&final_readings)?;
        passes.push(format!(
            "Trimmed the master output by {:.2} dB for true-peak headroom",
            -adjustment
        ));
    }
    if let Some((drive_index, limiter_index, drive)) = limiter_drive
        && final_levels.lufs < target_lufs - 0.25
    {
        let increase = (target_lufs - final_levels.lufs).min(REDUCTION_LIMIT - reduction - 0.15);
        if increase >= 0.25 {
            draft.effects[drive_index] = trim(drive + increase, "Boot Master Drive");
            let candidate = render(&draft, cancel)?;
            let candidate_levels = levels(&candidate)?;
            let candidate_reduction = candidate.reduction_at(limiter_index);
            if verified(&candidate_levels)
                && candidate_reduction <= REDUCTION_LIMIT
                && (target_lufs - candidate_levels.lufs).abs()
                    < (target_lufs - final_levels.lufs).abs()
            {
                reduction = candidate_reduction;
                final_levels = candidate_levels;
                final_readings = candidate;
                passes.push(format!(
                    "Added {increase:.2} dB of drive after true-peak verification"
                ));
            } else {
                draft.effects[drive_index] = trim(drive, "Boot Master Drive");
            }
        }
    }
    if reduction > REDUCTION_LIMIT + 0.05 {
        return Err("The Boot master exceeded its 4 dB limiter reduction budget. Rebalance the mix and build again.".into());
    }
    if !verified(&final_levels) || !draft.validate() {
        return Err(
            "The Boot master could not meet the −1 dBTP ceiling with zero clipped samples.".into(),
        );
    }

    workspace.project = draft;
    workspace.changes.extend(passes);
    let target = if (final_levels.lufs - target_lufs).abs() <= 0.25 {
        "Target reached."
    } else {
        "The render missed the target within the −1 dBTP ceiling and 4 dB limiter-reduction budget."
    };
    let quality = final_readings.master_quality_report();
    Ok(format!(
        "**Verified master**\n\n- Target: {target_lufs:.0} LUFS integrated\n- Before mastering: {before_lufs:.2} LUFS integrated\n- Final render: {:.2} LUFS integrated, {:.2} dBTP, {} clipped samples\n- Boot limiter peak gain reduction: {:.2} dB\n{quality}\n\n{target}",
        final_levels.lufs, final_levels.true_peak, final_levels.clipped_samples, reduction,
    ))
}
