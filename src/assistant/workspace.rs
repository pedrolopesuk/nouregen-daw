use super::synth::{self, Patch};
use crate::app::{Selection, View, Workstation};
use crate::core_library::{self, DEVICES};
use crate::effects::MASTER;
use crate::project::{
    Breakpoint, Clip, Instrument, Locator, MAX_BEAT, MAX_SCENES, MIN_BEATS, MusicalKey, Note,
    Parameter, Project, Region, Source, Track,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

const MAX_OPERATIONS: usize = 96;
const MAX_BOOT_OPERATIONS: usize = 384;
const REGION_PAGE: usize = 48;
const ARRANGEMENT_PAGE: usize = 96;
const NOTE_PAGE: usize = 128;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Location {
    Arrangement,
    Session,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipRef {
    track: usize,
    location: Location,
    index: usize,
}

impl From<Selection> for ClipRef {
    fn from(value: Selection) -> Self {
        let (track, location, index) = match value {
            Selection::Region(track, region) => (track, Location::Arrangement, region),
            Selection::Slot(track, scene) => (track, Location::Session, scene),
        };
        Self {
            track,
            location,
            index,
        }
    }
}

impl ClipRef {
    fn get(self, project: &Project) -> Option<(Option<f64>, &Clip)> {
        let channel = project.tracks.get(self.track)?;
        match self.location {
            Location::Arrangement => {
                let region = channel.regions.get(self.index)?;
                Some((Some(region.start), &region.clip))
            }
            Location::Session => Some((None, channel.slots.get(self.index)?.as_ref()?)),
        }
    }

    fn get_mut(self, project: &mut Project) -> Option<&mut Clip> {
        let channel = project.tracks.get_mut(self.track)?;
        match self.location {
            Location::Arrangement => Some(&mut channel.regions.get_mut(self.index)?.clip),
            Location::Session => channel.slots.get_mut(self.index)?.as_mut(),
        }
    }

    fn json(self) -> Value {
        json!({
            "track": self.track,
            "location": match self.location {
                Location::Arrangement => "arrangement", Location::Session => "session"
            },
            "index": self.index,
        })
    }
}

pub(super) struct Workspace {
    pub(super) project: Project,
    pub(super) master_target: super::MasterTarget,
    pub(super) context: Value,
    pub(super) changes: Vec<String>,
    operation_limit: usize,
}

impl Workspace {
    pub(super) fn blank_song() -> Self {
        let mut project = Project::empty();
        project.name = "Boot Draft".into();
        Self {
            project,
            master_target: super::MasterTarget::default(),
            context: json!({"view": "arrangement", "edit_beat": 0, "channel": null}),
            changes: Vec::new(),
            operation_limit: MAX_BOOT_OPERATIONS,
        }
    }

    pub(super) fn capture(app: &Workstation) -> Self {
        let selection = app.selection.or_else(|| {
            (app.view == View::Arrangement)
                .then_some(app.arrange.detail)
                .flatten()
        });
        let clip = selection.and_then(|selection| {
            let reference = ClipRef::from(selection);
            reference.get(&app.project).map(|(start, clip)| {
                let mut info = describe_clip(reference, start, clip);
                let picked = if app.midi.active == Some(selection) {
                    app.midi.picked.as_slice()
                } else {
                    &[]
                };
                let [notes, next] = note_page(clip, 0, picked);
                info["notes"] = notes;
                info["next_note_offset"] = next;
                info
            })
        });
        let arrangement_span = (app.view == View::Arrangement)
            .then(|| app.arrange_selected_span())
            .flatten()
            .map(|span| {
                let (start, end) = span.bounds();
                json!({
                    "start": start,
                    "end": end,
                    "tracks": [*span.tracks().start(), *span.tracks().end()],
                })
            });
        let channel = if app.device_master {
            Some(MASTER)
        } else {
            (app.track < app.project.tracks.len()).then_some(app.track)
        };
        let meters = app.engine.as_ref().zip(channel).map(|(engine, track)| {
            let peaks = if track == MASTER {
                engine.meter.master_stereo()
            } else {
                engine.meter.track_stereo(track)
            };
            json!({ "peak_linear": peaks, "rms_linear": engine.meter.stereo_rms(track) })
        });
        Self {
            project: app.project.clone(),
            master_target: super::MasterTarget::default(),
            context: json!({
                "view": if app.view == View::Arrangement { "arrangement" } else { "session" },
                "channel": channel,
                "post_fader_levels": meters,
                "edit_beat": app.arrange.cursor.beat,
                "playhead_beat": app.beat(),
                "playing": app.playing(),
                "arrangement_selection": arrangement_span,
                "clip": clip,
                "grid_mode": app.arrange.grid.label(),
                "grid_step_beats": app.arrange.grid.step(app.zoom),
                "midi_grid_step_beats": app.midi.step,
            }),
            changes: Vec::new(),
            operation_limit: MAX_OPERATIONS,
        }
    }

    pub(super) fn overview(&self) -> Value {
        let project = &self.project;
        let tracks: Vec<_> = project
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                json!({
                    "index": index, "name": track.name, "instrument": track.instrument,
                    "gain_db": track.gain, "pan": track.pan, "mute": track.mute,
                    "solo": track.solo, "arrangement_clips": track.regions.len(),
                    "session_clips": track.slots.iter().flatten().count(),
                })
            })
            .collect();
        json!({
            "name": project.name,
            "tempo": project.tempo,
            "key": project.key,
            "key_label": project.key.map(MusicalKey::label),
            "end_beat": project.end(),
            "loop": {"enabled": project.loop_on, "start": project.loop_start, "end": project.loop_end},
            "meter": "4/4",
            "tracks": tracks,
            "master": {"index": MASTER, "gain_db": project.master},
            "scenes": project.scenes,
            "locators": project.locators,
        })
    }

    pub(super) fn inspect(&self, args: &str) -> Result<Value, String> {
        let request: Inspect = parse(args)?;
        let project = &self.project;
        match request {
            Inspect::Overview => Ok(self.overview()),
            Inspect::Selection => Ok(self.context.clone()),
            Inspect::Spatial => Ok(json!({
                "render_layout": { "name": "stereo", "channels": ["left", "right"] },
                "analysis": { "mono_fold_down": "(L+R)/2", "low_band": "120 Hz one-pole low-pass", "phase_window_seconds": 1 },
                "dolby_atmos": {
                    "native_authoring": false, "beds": false, "objects": false,
                    "renderer_connected": false, "binaural_render": false, "adm_bwf_export": false
                }
            })),
            Inspect::Structure { offset } => {
                let sections = crate::engine::analysis_sections(project);
                let offset = offset.unwrap_or(0);
                let page: Vec<_> = sections.iter().skip(offset).take(16).map(|section| {
                    let tracks: Vec<_> = project.tracks.iter().enumerate().filter_map(|(track, channel)| {
                        let clips: Vec<_> = channel.regions.iter().filter(|region| {
                            region.clip.enabled && region.start < section.end_beat
                                && region.start + region.clip.beats > section.start_beat
                        }).collect();
                        if clips.is_empty() {
                            return None;
                        }
                        let mut names: Vec<_> = clips.iter().map(|region| region.clip.name.as_str()).collect();
                        names.sort_unstable();
                        names.dedup();
                        names.truncate(8);
                        let first = clips.iter().map(|clip| clip.start).fold(section.end_beat, f64::min);
                        let last = clips.iter().map(|clip| clip.start + clip.clip.beats).fold(section.start_beat, f64::max);
                        Some(json!({
                            "track": track, "name": channel.name, "muted": channel.mute,
                            "clip_count": clips.len(), "clip_names_sample": names,
                            "first_active_beat": first.max(section.start_beat),
                            "last_active_beat": last.min(section.end_beat),
                        }))
                    }).collect();
                    json!({
                        "name": section.name, "start_beat": section.start_beat, "end_beat": section.end_beat,
                        "bars": (section.end_beat - section.start_beat) / 4.0, "tracks": tracks,
                    })
                }).collect();
                let next = offset.saturating_add(page.len());
                Ok(
                    json!({ "sections": page, "next_offset": (next < sections.len()).then_some(next),
                    "boundary_source": if project.locators.iter().any(|locator| locator.beat >= 0.0 && locator.beat < project.end()) {
                        "locators and arrangement extent"
                    } else { "unlabelled 16-bar analysis windows" },
                    "meter": "4/4", "tempo_bpm": project.tempo, "key": project.key }),
                )
            }
            Inspect::Arrangement { offset } => {
                let offset = offset.unwrap_or(0);
                let mut regions: Vec<_> = project
                    .tracks
                    .iter()
                    .enumerate()
                    .flat_map(|(track, channel)| {
                        channel
                            .regions
                            .iter()
                            .enumerate()
                            .map(move |(index, region)| (track, index, region))
                    })
                    .collect();
                regions.sort_by(|a, b| a.2.start.total_cmp(&b.2.start).then(a.0.cmp(&b.0)));
                let clips: Vec<_> = regions
                    .iter()
                    .skip(offset)
                    .take(ARRANGEMENT_PAGE)
                    .map(|&(track, index, region)| {
                        describe_clip(
                            ClipRef {
                                track,
                                location: Location::Arrangement,
                                index,
                            },
                            Some(region.start),
                            &region.clip,
                        )
                    })
                    .collect();
                let next = offset.saturating_add(clips.len());
                Ok(json!({
                    "clips": clips,
                    "next_offset": (next < regions.len()).then_some(next),
                    "clip_count": regions.len(),
                    "end_beat": project.end(),
                    "locators": project.locators,
                }))
            }
            Inspect::Track { track, offset } => {
                let channel = project
                    .tracks
                    .get(track)
                    .ok_or("Track index does not exist")?;
                let offset = offset.unwrap_or(0);
                let regions: Vec<_> = channel
                    .regions
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(REGION_PAGE)
                    .map(|(index, region)| {
                        describe_clip(
                            ClipRef {
                                track,
                                location: Location::Arrangement,
                                index,
                            },
                            Some(region.start),
                            &region.clip,
                        )
                    })
                    .collect();
                let slots: Vec<_> = channel
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(index, clip)| {
                        clip.as_ref().map(|clip| {
                            describe_clip(
                                ClipRef {
                                    track,
                                    location: Location::Session,
                                    index,
                                },
                                None,
                                clip,
                            )
                        })
                    })
                    .collect();
                let next = offset.saturating_add(regions.len());
                Ok(json!({
                    "track": track, "name": channel.name, "instrument": channel.instrument,
                    "regions": regions, "next_region_offset": (next < channel.regions.len()).then_some(next),
                    "session_slots": slots,
                    "gain_automation": project.lane(track, Parameter::Gain).iter().skip(offset).take(REGION_PAGE).collect::<Vec<_>>(),
                    "pan_automation": project.lane(track, Parameter::Pan).iter().skip(offset).take(REGION_PAGE).collect::<Vec<_>>(),
                    "devices": device_chain(project, track),
                }))
            }
            Inspect::Clip { clip, offset } => {
                let (start, region) = clip.get(project).ok_or("Clip reference does not exist")?;
                let mut info = describe_clip(clip, start, region);
                let [notes, next] = note_page(region, offset.unwrap_or(0), &[]);
                info["notes"] = notes;
                info["next_note_offset"] = next;
                Ok(info)
            }
            Inspect::Audio { clip } => {
                let (_, clip) = clip.get(project).ok_or("Clip reference does not exist")?;
                let Source::Audio { rate, .. } = &clip.source else {
                    return Err("Choose an audio clip".into());
                };
                let frames = clip
                    .audio_frames(project.tempo)
                    .filter(|slice| !slice.is_empty())
                    .ok_or("Audio region is empty")?;
                let mut peak = [0.0_f32; 2];
                let mut power = [0.0_f64; 2];
                let envelope: Vec<_> = frames
                    .chunks(frames.len().div_ceil(64))
                    .map(|window| {
                        let mut window_peak = 0.0_f32;
                        for [left, right] in window {
                            peak[0] = peak[0].max(left.abs());
                            peak[1] = peak[1].max(right.abs());
                            power[0] += f64::from(*left).powi(2);
                            power[1] += f64::from(*right).powi(2);
                            window_peak = window_peak.max(left.abs()).max(right.abs());
                        }
                        window_peak
                    })
                    .collect();
                Ok(json!({
                    "name": clip.name, "sample_rate": rate,
                    "seconds": frames.len() as f64 / f64::from(*rate),
                    "source_peak_linear": peak,
                    "source_rms_linear": power.map(|sum| (sum / frames.len() as f64).sqrt()),
                    "source_peak_envelope": envelope,
                    "fade_in_seconds": clip.fade_left(), "fade_out_seconds": clip.fade_right(),
                }))
            }
            Inspect::Devices { track } => {
                let track = track
                    .or_else(|| {
                        self.context["channel"]
                            .as_u64()
                            .and_then(|channel| usize::try_from(channel).ok())
                            .filter(|&channel| channel < project.tracks.len())
                    })
                    .unwrap_or(MASTER);
                if track != MASTER && track >= project.tracks.len() {
                    return Err("Track index does not exist".into());
                }
                Ok(
                    json!({ "track": track, "devices": device_chain(project, track),
                    "gain_automation": if track == MASTER { project.lane(track, Parameter::Gain) } else { &[] } }),
                )
            }
            Inspect::DeviceCatalog { device } => Ok(json!({
                "devices": device_catalog(device.as_deref())?,
            })),
            Inspect::Library => Ok(json!({
                    "instruments": ["drums", "bass", "chords", "keys", "acoustic_drums", "analog_drums", "analog_pulse", "fm_pluck", "dub_organ"],
                "drum_maps": ([("acoustic_drums", Instrument::AcousticDrums), ("analog_drums", Instrument::AnalogDrums)]
                    .into_iter().map(|(instrument, kit)| {
                        let notes: Vec<_> = crate::drum_samples::mapping(kit).iter().map(|&(pitch, sample)|
                            json!({"pitch": pitch, "sound": crate::drum_samples::BANK[sample].name})).collect();
                        json!({"instrument": instrument, "notes": notes})
                    }).collect::<Vec<_>>()),
                "samples": core_library::sample_catalog().enumerate().map(|(id, (name, category, pack, seconds))|
                    json!({"id": id, "name": name, "category": category, "pack": pack, "seconds": seconds})).collect::<Vec<_>>(),
                "devices": device_catalog(None)?,
            })),
        }
    }

    pub(super) fn measure_mix(&self, args: &str, cancel: &AtomicBool) -> Result<Value, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            track: Option<usize>,
        }
        let request = parse::<Request>(args)?;
        let mut isolated;
        let target = if let Some(index) = request.track {
            isolated = self.project.clone();
            let channel = isolated
                .tracks
                .get_mut(index)
                .ok_or("Track index does not exist")?;
            channel.mute = false;
            for (track, channel) in isolated.tracks.iter_mut().enumerate() {
                channel.solo = track == index;
            }
            isolated.master = 0.0;
            isolated.lane_mut(MASTER, Parameter::Gain).clear();
            isolated.effects.retain(|effect| effect.target == index);
            &isolated
        } else {
            &self.project
        };
        let readings =
            crate::engine::measure_mix(target, cancel).map_err(|error| error.to_string())?;
        let mut result = serde_json::to_value(readings).map_err(|error| error.to_string())?;
        result["isolated_track"] = json!(request.track);
        Ok(result)
    }

    pub(super) fn edit(&mut self, args: &str) -> Result<Value, String> {
        let batch: Batch = parse(args)?;
        if batch.operations.is_empty()
            || self.changes.len() + batch.operations.len() > self.operation_limit
        {
            return Err(format!(
                "Use between 1 and {} total operations per message",
                self.operation_limit
            ));
        }
        let mut draft = self.project.clone();
        let mut changes = Vec::new();
        let mut results = Vec::new();
        for (index, operation) in batch.operations.into_iter().enumerate() {
            let (change, result) = operation.apply(&mut draft).map_err(|error| {
                format!(
                    "Operation {} failed. No changes from this call were kept. {error}",
                    index + 1
                )
            })?;
            changes.push(change);
            results.push(result);
        }
        if !draft.validate() {
            return Err("The edits would produce invalid project data. No changes from this call were kept.".into());
        }
        self.project = draft;
        self.changes.extend(changes.iter().cloned());
        Ok(json!({"changes": changes, "results": results}))
    }
}

fn parse<T: serde::de::DeserializeOwned>(args: &str) -> Result<T, String> {
    serde_json::from_str(args).map_err(|error| format!("Invalid arguments. {error}"))
}

fn note_page(clip: &Clip, offset: usize, picked: &[usize]) -> [Value; 2] {
    let Source::Midi(notes) = &clip.source else {
        return [Value::Null, Value::Null];
    };
    let from = clip.offset;
    let end = from + clip.beats;
    let visible = notes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.beat < end && n.beat + n.length > from);
    let page: Vec<_> = visible
        .skip(offset)
        .take(NOTE_PAGE + 1)
        .map(|(i, note)| {
            let start = note.beat.max(from);
            json!({
                "beat": start - from, "length": (note.beat + note.length).min(end) - start,
                "pitch": note.pitch, "velocity": note.velocity, "selected": picked.contains(&i),
            })
        })
        .collect();
    [
        json!(&page[..page.len().min(NOTE_PAGE)]),
        json!((page.len() > NOTE_PAGE).then_some(offset.saturating_add(NOTE_PAGE))),
    ]
}

fn describe_clip(reference: ClipRef, start: Option<f64>, clip: &Clip) -> Value {
    let source = match &clip.source {
        Source::Midi(notes) => json!({"kind": "midi", "source_note_count": notes.len()}),
        Source::Audio { rate, frames } => {
            json!({"kind": "audio", "sample_rate": rate, "source_seconds": frames.len() as f64 / f64::from(*rate)})
        }
    };
    json!({
        "ref": reference.json(), "name": clip.name, "start": start, "beats": clip.beats,
        "enabled": clip.enabled, "source": source,
    })
}

fn device_catalog(key: Option<&str>) -> Result<Vec<Value>, String> {
    let key = key
        .map(|id| {
            core_library::find(id)
                .map(|device| device.id)
                .ok_or("Unknown built-in device key")
        })
        .transpose()?;
    let devices = DEVICES.iter().enumerate()
        .filter(|(_, device)| key.is_none_or(|key| key == device.id))
        .map(|(id, device)| {
            let matrix = crate::matrix::kind(device.id).is_some();
            let controls: Vec<_> = device.make(MASTER).controls.into_iter()
                .filter(|control| !matrix || control.id < crate::matrix::CHANNELS && control.id != crate::matrix::CAPTURED)
                .map(|control| {
                let (min, max, unit, logarithmic) = device.range(control.id).unwrap();
                json!({
                    "id": control.id, "name": control.name, "default": control.value,
                    "default_display": device.format(control.id, control.value),
                    "min_display": device.format(control.id, 0.0), "max_display": device.format(control.id, 1.0),
                    "physical_min": min, "physical_max": max, "unit": unit, "logarithmic": logarithmic,
                    "choices": device.options(control.id),
                })
            }).collect();
            json!({"id": id, "key": device.id, "name": device.name, "family": device.family,
                "purpose": device.purpose(), "midi": device.midi, "parameters": controls,
                "matrix": matrix.then_some(json!({"beta": true, "master_only": true, "placement": "post-track-fader, pre-master inserts",
                    "channel_controls": {"base": crate::matrix::CHANNELS, "stride": 4, "offsets": {"include":0,"weight_percent":1,"protection_percent":2,"limit_db":3}}}))})
        }).collect::<Vec<_>>();
    if devices.is_empty() {
        return Err("Unknown built-in device key".into());
    }
    Ok(devices)
}

#[cfg(test)]
#[test]
fn native_catalog_drives_named_device_edits_and_discrete_controls() {
    let mut workspace = Workspace::blank_song();
    let catalog = workspace.inspect(r#"{"kind":"device_catalog"}"#).unwrap();
    assert_eq!(catalog["devices"].as_array().unwrap().len(), DEVICES.len());
    let eq = workspace
        .inspect(r#"{"kind":"device_catalog","device":"eq-eight"}"#)
        .unwrap();
    let parameters = eq["devices"][0]["parameters"].as_array().unwrap();
    assert_eq!(parameters.len(), crate::core_library::eq12::OVERSAMPLE + 1);
    assert_eq!(parameters[0]["choices"][4], "Low cut 12");
    assert_eq!(parameters[1]["unit"], "Hz");
    let edits = json!({"operations":[
        {"op":"add_device","track":MASTER,"device":"eq-eight","controls":[
            {"id":0,"choice":"Low cut 12"},{"id":1,"physical_value":125.0}
        ]},
        {"op":"add_device","track":MASTER,"device":"spectral-soother","controls":[
            {"id":1,"physical_value":4.0},{"id":7,"choice":"Output"}
        ]},
        {"op":"add_device","track":MASTER,"device":"resonance-reducer"}
    ]});
    workspace.edit(&edits.to_string()).unwrap();
    let chain = device_chain(&workspace.project, MASTER);
    assert_eq!(chain[0]["parameters"][0]["display"], "Low cut 12");
    assert_eq!(chain[0]["parameters"][1]["display"], "125.0 Hz");
    assert_eq!(chain[1]["parameters"][1]["display"], "4.0 dB");
    assert_eq!(chain[2]["key"], "resonance-reducer");
}

fn device_chain(project: &Project, track: usize) -> Vec<Value> {
    project
        .effects
        .iter()
        .enumerate()
        .filter(|(_, effect)| effect.target == track)
        .map(|(index, effect)| {
            let stock = core_library::identify(effect);
            json!({
                "index": index, "name": effect.name, "enabled": effect.enabled,
                "key": stock.map(|device| device.id), "purpose": stock.map(|device| device.purpose()),
                "automation": effect.automation,
                "parameters": effect.controls.iter().map(|control| json!({
                    "id": control.id, "name": control.name, "value": control.value,
                    "display": stock.map(|device| device.format(control.id, control.value)),
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Inspect {
    Overview,
    Selection,
    Library,
    DeviceCatalog {
        device: Option<String>,
    },
    Spatial,
    Structure {
        offset: Option<usize>,
    },
    Arrangement {
        offset: Option<usize>,
    },
    Track {
        track: usize,
        offset: Option<usize>,
    },
    Clip {
        clip: ClipRef,
        offset: Option<usize>,
    },
    Audio {
        clip: ClipRef,
    },
    Devices {
        track: Option<usize>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Voice {
    Drums,
    Bass,
    Chords,
    Keys,
    Audio,
    AcousticDrums,
    AnalogDrums,
    AnalogPulse,
    FmPluck,
    DubOrgan,
}

impl Voice {
    fn instrument(self) -> Option<Instrument> {
        match self {
            Self::Drums => Some(Instrument::Drums),
            Self::Bass => Some(Instrument::Bass),
            Self::Chords => Some(Instrument::Chords),
            Self::Keys => Some(Instrument::Keys),
            Self::Audio => None,
            Self::AcousticDrums => Some(Instrument::AcousticDrums),
            Self::AnalogDrums => Some(Instrument::AnalogDrums),
            Self::AnalogPulse => Some(Instrument::AnalogPulse),
            Self::FmPluck => Some(Instrument::FmPluck),
            Self::DubOrgan => Some(Instrument::DubOrgan),
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    track: usize,
    start: Option<f64>,
    scene: Option<usize>,
    overwrite: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlValue {
    id: u32,
    value: Option<f64>,
    physical_value: Option<f64>,
    choice: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DeviceRef {
    Id(usize),
    Key(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoopRange {
    start: f64,
    end: f64,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    AddTrack {
        name: String,
        instrument: Voice,
        gain_db: Option<f32>,
        pan: Option<f32>,
    },
    MidiClip {
        destination: Placement,
        name: String,
        beats: f64,
        phrase_beats: Option<f64>,
        notes: Vec<Note>,
    },
    SequenceClip {
        destination: Placement,
        name: String,
        beats: f64,
        pattern: super::sequencer::Pattern,
    },
    SampleClip {
        destination: Placement,
        sample: usize,
        name: Option<String>,
    },
    SynthesizeAudio {
        destination: Placement,
        name: String,
        patch: Patch,
        beats: f64,
        notes: Option<Vec<Note>>,
        source_clip: Option<ClipRef>,
        source_pitch: Option<u8>,
        root_pitch: Option<u8>,
    },
    ReplaceMidiNotes {
        clip: ClipRef,
        notes: Vec<Note>,
    },
    CopyClip {
        clip: ClipRef,
        destination: Placement,
    },
    MoveClip {
        clip: ClipRef,
        destination: Placement,
    },
    RemoveClip {
        clip: ClipRef,
    },
    ClipProperties {
        clip: ClipRef,
        name: Option<String>,
        enabled: Option<bool>,
    },
    TrimClip {
        clip: ClipRef,
        from: f64,
        to: f64,
    },
    AudioFades {
        clip: ClipRef,
        fade_in_seconds: Option<f64>,
        fade_out_seconds: Option<f64>,
    },
    AudioGain {
        clip: ClipRef,
        gain_db: f32,
    },
    TransformMidi {
        clip: ClipRef,
        from: Option<f64>,
        to: Option<f64>,
        semitones: Option<i8>,
        grid_beats: Option<f64>,
        strength: Option<f64>,
        velocity_scale: Option<f32>,
    },
    Mix {
        track: usize,
        name: Option<String>,
        gain_db: Option<f32>,
        pan: Option<f32>,
        mute: Option<bool>,
        solo: Option<bool>,
    },
    AddDevice {
        track: usize,
        device: DeviceRef,
        controls: Option<Vec<ControlValue>>,
        first: Option<bool>,
    },
    DeviceParameters {
        index: usize,
        controls: Option<Vec<ControlValue>>,
        enabled: Option<bool>,
    },
    DeviceAutomation {
        index: usize,
        id: u32,
        points: Vec<Breakpoint>,
    },
    Automation {
        track: usize,
        parameter: AutomationParameter,
        points: Vec<Breakpoint>,
    },
    Locator {
        name: String,
        beat: f64,
    },
    Scene {
        name: String,
    },
    ProjectSettings {
        tempo: Option<f64>,
        key: Option<MusicalKey>,
        clear_key: Option<bool>,
        loop_range: Option<LoopRange>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum AutomationParameter {
    Gain,
    Pan,
}

impl Operation {
    fn apply(self, project: &mut Project) -> Result<(String, Value), String> {
        let change = match self {
            Self::AddTrack {
                name,
                instrument,
                gain_db,
                pan,
            } => {
                let index = project.tracks.len();
                if index >= MASTER {
                    return Err("Track limit reached".into());
                }
                let name = label(&name)?;
                let mut track = Track::new(
                    name.clone(),
                    index,
                    instrument.instrument(),
                    project.scenes.len(),
                );
                if let Some(gain) = gain_db {
                    track.gain = gain;
                }
                if let Some(pan) = pan {
                    track.pan = pan;
                }
                project.tracks.push(track);
                return Ok((format!("Added track {name}"), json!({"track": index})));
            }
            Self::MidiClip {
                destination,
                name,
                beats,
                phrase_beats,
                mut notes,
            } => {
                let instrument = project.tracks.get(destination.track)
                    .ok_or("Destination track does not exist. Use the track index returned by add_track.")?
                    .instrument.ok_or("MIDI clips need a MIDI instrument track. Use add_track with a pitched instrument or drum kit.")?;
                let phrase = phrase_beats.unwrap_or(beats);
                validate_notes(&mut notes, phrase)?;
                validate_drum_pitches(instrument, &notes)?;
                if phrase_beats.is_some() {
                    if !(phrase..=MAX_BEAT).contains(&beats) {
                        return Err(
                            "The clip length in beats must be at least the phrase length.".into(),
                        );
                    }
                    let repeats = (beats / phrase).ceil() as usize;
                    if repeats > 128 || notes.len().saturating_mul(repeats) > 4096 {
                        return Err(
                            "Use at most 128 phrase repeats and 4096 generated notes in a clip."
                                .into(),
                        );
                    }
                    notes = (0..repeats)
                        .flat_map(|repeat| {
                            let offset = repeat as f64 * phrase;
                            notes.iter().filter_map(move |note| {
                                let beat = offset + note.beat;
                                let length = note.length.min(beats - beat);
                                (length >= MIN_BEATS).then(|| Note {
                                    beat,
                                    length,
                                    ..note.clone()
                                })
                            })
                        })
                        .collect();
                }
                let name = label(&name)?;
                let reference = place(
                    project,
                    destination,
                    Clip::new(name.clone(), beats, Source::Midi(notes)),
                )?;
                return Ok((format!("Created MIDI clip {name}"), reference.json()));
            }
            Self::SequenceClip {
                destination,
                name,
                beats,
                pattern,
            } => {
                return Self::MidiClip {
                    destination,
                    name,
                    beats,
                    phrase_beats: None,
                    notes: pattern.notes(beats)?,
                }
                .apply(project);
            }
            Self::SampleClip {
                destination,
                sample,
                name,
            } => {
                let mut clip =
                    core_library::sample(sample, project.tempo).ok_or("Unknown core sample ID")?;
                if let Some(name) = name {
                    clip.name = label(&name)?;
                }
                let name = clip.name.clone();
                let reference = place(project, destination, clip)?;
                return Ok((format!("Placed sample {name}"), reference.json()));
            }
            Self::SynthesizeAudio {
                destination,
                name,
                patch,
                beats,
                notes,
                source_clip,
                source_pitch,
                root_pitch,
            } => {
                let mut notes = notes.unwrap_or_default();
                validate_notes(&mut notes, beats)?;
                let source = match (patch, source_clip, source_pitch) {
                    (Patch::Resynth, Some(reference), Some(pitch @ 0..=127)) => Some((
                        reference
                            .get(project)
                            .ok_or("Source clip does not exist")?
                            .1,
                        pitch,
                    )),
                    (Patch::Resynth, _, _) => {
                        return Err(
                            "Supply an audio source_clip and source_pitch (0–127) for resynthesis"
                                .into(),
                        );
                    }
                    (_, None, None) => None,
                    _ => {
                        return Err(
                            "Only resynthesis accepts a source clip and source pitch".into()
                        );
                    }
                };
                let name = label(&name)?;
                if root_pitch.is_some_and(|pitch| pitch > 127 || !patch.is_transition()) {
                    return Err(
                        "root_pitch is a MIDI note number (0–127) for transition patches only."
                            .into(),
                    );
                }
                let clip = synth::render(
                    name.clone(),
                    patch,
                    beats,
                    &notes,
                    source,
                    root_pitch,
                    project.tempo,
                )?;
                let reference = place(project, destination, clip)?;
                return Ok((format!("Synthesized {name}"), reference.json()));
            }
            Self::ReplaceMidiNotes { clip, mut notes } => {
                if let Some(instrument) = project
                    .tracks
                    .get(clip.track)
                    .and_then(|track| track.instrument)
                {
                    validate_drum_pitches(instrument, &notes)?;
                }
                let region = clip
                    .get_mut(project)
                    .ok_or("Clip reference does not exist")?;
                if !matches!(region.source, Source::Midi(_)) {
                    return Err("Choose a MIDI clip".into());
                }
                validate_notes(&mut notes, region.beats)?;
                region.offset = 0.0;
                region.source = Source::Midi(notes);
                format!("Edited MIDI notes in {}", region.name)
            }
            Self::CopyClip { clip, destination } | Self::MoveClip { clip, destination } => {
                let move_clip = matches!(&self, Self::MoveClip { .. });
                let source = if move_clip {
                    take_clip(project, clip)?
                } else {
                    clip.get(project)
                        .ok_or("Clip reference does not exist")?
                        .1
                        .clone()
                };
                let name = source.name.clone();
                let reference = place(project, destination, source)?;
                return Ok((
                    format!("{} clip {name}", if move_clip { "Moved" } else { "Copied" }),
                    reference.json(),
                ));
            }
            Self::RemoveClip { clip } => format!("Removed clip {}", take_clip(project, clip)?.name),
            Self::ClipProperties {
                clip,
                name,
                enabled,
            } => {
                let region = clip
                    .get_mut(project)
                    .ok_or("Clip reference does not exist")?;
                if let Some(name) = name {
                    region.name = label(&name)?;
                }
                if let Some(enabled) = enabled {
                    region.enabled = enabled;
                }
                format!("Updated clip {}", region.name)
            }
            Self::TrimClip { clip, from, to } => {
                let tempo = project.tempo;
                let (start, current) = clip.get(project).ok_or("Clip reference does not exist")?;
                subrange(current.beats, from, to)?;
                let start = start.unwrap_or(0.0);
                let mut trimmed = crate::arranger::resize(
                    &Region {
                        start,
                        clip: current.clone(),
                    },
                    start + from,
                    start + to,
                    tempo,
                );
                if matches!(trimmed.clip.source, Source::Audio { .. }) {
                    let fade = (trimmed.clip.beats * 60.0 / tempo * 0.25).min(0.004);
                    if from > 0.0 && trimmed.clip.fade_left() <= 0.0 {
                        trimmed.clip.fade_in = fade;
                        trimmed.clip.fade_in_elapsed = 0.0;
                        trimmed.clip.fade_shape[0] = 0.0;
                    }
                    if to < current.beats && trimmed.clip.fade_right() <= 0.0 {
                        trimmed.clip.fade_out = fade;
                        trimmed.clip.fade_out_elapsed = 0.0;
                        trimmed.clip.fade_shape[1] = 0.0;
                    }
                }
                let channel = &mut project.tracks[clip.track];
                let name = trimmed.clip.name.clone();
                match clip.location {
                    Location::Arrangement => channel.regions[clip.index] = trimmed,
                    Location::Session => channel.slots[clip.index] = Some(trimmed.clip),
                }
                format!("Trimmed clip {name}")
            }
            Self::AudioFades {
                clip,
                fade_in_seconds,
                fade_out_seconds,
            } => {
                use crate::arranger::{Edge, FadeControl, FadeEdit};
                let tempo = project.tempo;
                let clip = clip
                    .get_mut(project)
                    .ok_or("Clip reference does not exist")?;
                if !matches!(clip.source, Source::Audio { .. }) {
                    return Err("Choose an audio clip".into());
                }
                let seconds = clip.beats * clip.unit(tempo);
                for (edge, length) in [
                    (Edge::Left, fade_in_seconds),
                    (Edge::Right, fade_out_seconds),
                ] {
                    if let Some(value) = length {
                        if !(0.0..=seconds).contains(&value) {
                            return Err("Fade must fit the audio clip".into());
                        }
                        FadeEdit {
                            edge,
                            control: FadeControl::Length,
                            value,
                        }
                        .apply(clip);
                    }
                }
                format!("Updated fades on {}", clip.name)
            }
            Self::AudioGain { clip, gain_db } => {
                if !(-60.0..=20.0).contains(&gain_db) {
                    return Err("Clip gain must be between −60 and +20 dB".into());
                }
                let target = match clip.location {
                    Location::Arrangement => project
                        .tracks
                        .get_mut(clip.track)
                        .and_then(|track| track.regions.get_mut(clip.index))
                        .map(|region| &mut region.clip),
                    Location::Session => project
                        .tracks
                        .get_mut(clip.track)
                        .and_then(|track| track.slots.get_mut(clip.index))
                        .and_then(Option::as_mut),
                }
                .ok_or("Clip reference does not exist")?;
                if !matches!(target.source, Source::Audio { .. }) {
                    return Err("Choose an audio clip".into());
                }
                target.audio.gain = 10.0_f32.powf(gain_db / 20.0);
                format!("Set {} clip gain to {gain_db:+.1} dB", target.name)
            }
            Self::TransformMidi {
                clip,
                from,
                to,
                semitones,
                grid_beats,
                strength,
                velocity_scale,
            } => {
                let clip = clip
                    .get_mut(project)
                    .ok_or("Clip reference does not exist")?;
                let start = from.unwrap_or(0.0);
                let end = to.unwrap_or(clip.beats);
                subrange(clip.beats, start, end)?;
                let strength = strength.unwrap_or(1.0);
                let velocity_scale = velocity_scale.unwrap_or(1.0);
                if grid_beats.is_some_and(|step| !(1.0 / 128.0..=32.0).contains(&step))
                    || !(0.0..=1.0).contains(&strength)
                    || !(0.0..=4.0).contains(&velocity_scale)
                {
                    return Err("Invalid MIDI transform values".into());
                }
                let Source::Midi(notes) = &mut clip.source else {
                    return Err("Choose a MIDI clip".into());
                };
                for note in notes.iter_mut() {
                    let beat = note.beat - clip.offset;
                    if !(start..end).contains(&beat) {
                        continue;
                    }
                    let pitch = i16::from(note.pitch) + i16::from(semitones.unwrap_or(0));
                    if !(0..=127).contains(&pitch) {
                        return Err("Transposition exceeds the MIDI pitch range".into());
                    }
                    note.pitch = pitch as u8;
                    note.velocity = (note.velocity * velocity_scale).clamp(0.0, 1.0);
                    if let Some(step) = grid_beats {
                        let target = (beat / step).round() * step;
                        note.beat = clip.offset
                            + (beat + (target - beat) * strength)
                                .clamp(start, (end - note.length).max(start));
                    }
                }
                notes.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.pitch.cmp(&b.pitch)));
                format!("Transformed MIDI in {}", clip.name)
            }
            Self::Mix {
                track,
                name,
                gain_db,
                pan,
                mute,
                solo,
            } => {
                if track == MASTER {
                    if name.is_some() || pan.is_some() || mute.is_some() || solo.is_some() {
                        return Err("Master supports gain only".into());
                    }
                    if let Some(gain) = gain_db {
                        project.master = gain;
                    }
                    "Updated Master gain".into()
                } else {
                    let channel = project
                        .tracks
                        .get_mut(track)
                        .ok_or("Track index does not exist")?;
                    if let Some(name) = name {
                        channel.name = label(&name)?;
                    }
                    if let Some(gain) = gain_db {
                        channel.gain = gain;
                    }
                    if let Some(pan) = pan {
                        channel.pan = pan;
                    }
                    if let Some(mute) = mute {
                        channel.mute = mute;
                    }
                    if let Some(solo) = solo {
                        channel.solo = solo;
                    }
                    format!("Updated channel {}", channel.name)
                }
            }
            Self::AddDevice {
                track,
                device,
                controls,
                first,
            } => {
                if project
                    .effects
                    .iter()
                    .filter(|effect| !crate::channel_strip::is_utility(effect))
                    .count()
                    >= 64
                    || (track != MASTER && track >= project.tracks.len())
                {
                    return Err("Choose a track with room for another device".into());
                }
                let device = match device {
                    DeviceRef::Id(index) => DEVICES.get(index).copied(),
                    DeviceRef::Key(key) => core_library::find(&key),
                }
                .ok_or("Unknown built-in device ID or key")?;
                if device.midi
                    && project
                        .tracks
                        .get(track)
                        .is_none_or(|lane| lane.instrument.is_none())
                {
                    return Err("Choose a MIDI track for this device".into());
                }
                if crate::matrix::kind(device.id).is_some() && track != MASTER {
                    return Err("Add the Matrix coordinator to Master and configure each track's participation".into());
                }
                let mut effect = device.make(track);
                set_controls(&mut effect, controls)?;
                let index = if first == Some(true) {
                    project
                        .effects
                        .iter()
                        .position(|effect| effect.target == track)
                        .unwrap_or(project.effects.len())
                } else {
                    project.effects.len()
                };
                project.effects.insert(index, effect);
                return Ok((format!("Added {}", device.name), json!({"index": index})));
            }
            Self::DeviceParameters {
                index,
                controls,
                enabled,
            } => {
                let effect = project
                    .effects
                    .get_mut(index)
                    .ok_or("Device index does not exist")?;
                set_controls(effect, controls)?;
                if let Some(enabled) = enabled {
                    effect.enabled = enabled;
                }
                format!("Updated device {}", effect.name)
            }
            Self::Automation {
                track,
                parameter,
                points,
            } => {
                let parameter = match parameter {
                    AutomationParameter::Gain => Parameter::Gain,
                    AutomationParameter::Pan => Parameter::Pan,
                };
                if (track >= project.tracks.len() && track != MASTER)
                    || track == MASTER && parameter == Parameter::Pan
                {
                    return Err("Invalid automation channel or parameter".into());
                }
                let (min, max) = parameter.bounds();
                let lane = project.lane_mut(track, parameter);
                for point in points {
                    if !(0.0..=MAX_BEAT).contains(&point.beat)
                        || !(min..=max).contains(&point.value)
                    {
                        return Err("Automation point is outside its supported range".into());
                    }
                    match lane.binary_search_by(|old| old.beat.total_cmp(&point.beat)) {
                        Ok(i) => lane[i] = point,
                        Err(i) => lane.insert(i, point),
                    }
                }
                format!("Edited {parameter:?} automation")
            }
            Self::DeviceAutomation {
                index,
                id,
                mut points,
            } => {
                let effect = project
                    .effects
                    .get_mut(index)
                    .ok_or("Device index does not exist")?;
                if !core_library::identify(effect).is_some_and(|device| !device.midi)
                    || !effect.controls.iter().any(|control| control.id == id)
                {
                    return Err("Choose a stock audio device control".into());
                }
                for point in &mut points {
                    if point.beat == 0.0 {
                        point.beat = 0.0;
                    }
                }
                points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                effect.automation.retain(|lane| lane.id != id);
                if !points.is_empty() {
                    effect
                        .automation
                        .push(crate::effects::ControlAutomation { id, points });
                }
                format!("Updated {} control {id} automation", effect.name)
            }
            Self::Locator { name, beat } => {
                let name = label(&name)?;
                if !(0.0..=MAX_BEAT).contains(&beat) {
                    return Err("Locator beat is out of range".into());
                }
                if let Some(locator) = project
                    .locators
                    .iter_mut()
                    .find(|loc| (loc.beat - beat).abs() < MIN_BEATS)
                {
                    locator.name.clone_from(&name);
                } else {
                    project.locators.push(Locator {
                        beat,
                        name: name.clone(),
                    });
                    project.locators.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                }
                format!("Set locator {name}")
            }
            Self::Scene { name } => {
                if project.scenes.len() >= MAX_SCENES {
                    return Err("Scene limit reached".into());
                }
                let name = label(&name)?;
                let index = project.scenes.len();
                project.scenes.push(name.clone());
                for track in &mut project.tracks {
                    track.slots.push(None);
                }
                return Ok((format!("Added scene {name}"), json!({"scene": index})));
            }
            Self::ProjectSettings {
                tempo,
                key,
                clear_key,
                loop_range,
            } => {
                if let Some(tempo) = tempo {
                    if !(40.0..=240.0).contains(&tempo) {
                        return Err("Tempo must be between 40 and 240 BPM".into());
                    }
                    project.set_tempo(tempo);
                }
                if clear_key == Some(true) {
                    project.key = None;
                }
                if let Some(key) = key {
                    project.key = Some(key);
                }
                if let Some(range) = loop_range {
                    project.loop_on = range.enabled;
                    project.loop_start = range.start;
                    project.loop_end = range.end;
                }
                "Updated project settings".into()
            }
        };
        Ok((change, Value::Null))
    }
}

fn set_controls(
    effect: &mut crate::effects::Effect,
    values: Option<Vec<ControlValue>>,
) -> Result<(), String> {
    let stock = core_library::identify(effect);
    for entry in values.into_iter().flatten() {
        let value =
            match (entry.value, entry.physical_value, entry.choice) {
                (Some(value), None, None) if (0.0..=1.0).contains(&value) => value,
                (None, Some(value), None) => stock
                    .and_then(|stock| stock.normalized(entry.id, value))
                    .ok_or("Physical value is outside this stock control's range")?,
                (None, None, Some(choice)) => {
                    let choices = stock.map_or(&[][..], |device| device.options(entry.id));
                    let index = choices.iter().position(|label| label.eq_ignore_ascii_case(&choice))
                        .ok_or("Unknown stock control choice")?;
                    index as f64 / (choices.len() - 1).max(1) as f64
                }
                _ => return Err(
                    "Supply one normalized value (0–1), a physical_value in stock units, or a catalog choice"
                        .into(),
                ),
            };
        let control = effect
            .controls
            .iter_mut()
            .find(|control| control.id == entry.id)
            .ok_or("Unknown control ID")?;
        control.value = if control.steps > 0 {
            let steps = f64::from(control.steps);
            (value * steps).round() / steps
        } else {
            value
        };
    }
    Ok(())
}

fn label(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err("Use a single-line name between 1 and 120 characters".into());
    }
    Ok(name.into())
}

fn subrange(beats: f64, from: f64, to: f64) -> Result<(), String> {
    if (0.0..=beats).contains(&from) && (from + MIN_BEATS..=beats).contains(&to) {
        Ok(())
    } else {
        Err("The requested range must fit inside the clip and have a positive duration".into())
    }
}

fn validate_notes(notes: &mut [Note], beats: f64) -> Result<(), String> {
    if !(MIN_BEATS..=MAX_BEAT).contains(&beats) || notes.len() > 4096 {
        return Err("MIDI clip length or note count is out of range".into());
    }
    for (index, note) in notes.iter_mut().enumerate() {
        let error = if !(0.0..beats).contains(&note.beat) {
            Some("beat must be zero-based and local to the clip")
        } else if !note.length.is_finite()
            || note.length < MIN_BEATS
            || note.beat + note.length > beats + 1e-7
        {
            Some("length must be positive and beat + length must fit the clip")
        } else if note.pitch > 127 {
            Some("pitch must be a MIDI number from 0 to 127")
        } else if !(0.0..=1.0).contains(&note.velocity) {
            Some("velocity must be normalized to 0–1")
        } else {
            None
        };
        if let Some(error) = error {
            return Err(format!(
                "MIDI note {} (beat {}, length {}, pitch {}, velocity {}) in a {beats}-beat clip: {error}.",
                index + 1,
                note.beat,
                note.length,
                note.pitch,
                note.velocity,
            ));
        }
        note.length = note.length.min(beats - note.beat);
    }
    notes.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.pitch.cmp(&b.pitch)));
    Ok(())
}

fn validate_drum_pitches(instrument: Instrument, notes: &[Note]) -> Result<(), String> {
    let map = crate::drum_samples::mapping(instrument);
    if !map.is_empty()
        && let Some(note) = notes
            .iter()
            .find(|note| !map.iter().any(|&(pitch, _)| pitch == note.pitch))
    {
        let pitches = map
            .iter()
            .map(|&(pitch, _)| pitch.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Pitch {} is unmapped in this drum kit. Supported pitches: {pitches}.",
            note.pitch
        ));
    }
    Ok(())
}

fn take_clip(project: &mut Project, reference: ClipRef) -> Result<Clip, String> {
    let track = project
        .tracks
        .get_mut(reference.track)
        .ok_or("Track index does not exist")?;
    match reference.location {
        Location::Arrangement if reference.index < track.regions.len() => {
            Ok(track.regions.remove(reference.index).clip)
        }
        Location::Session => track
            .slots
            .get_mut(reference.index)
            .and_then(Option::take)
            .ok_or_else(|| "Session slot is empty or unavailable".into()),
        _ => Err("Arrangement clip does not exist".into()),
    }
}

fn place(project: &mut Project, destination: Placement, clip: Clip) -> Result<ClipRef, String> {
    let track = project
        .tracks
        .get_mut(destination.track)
        .ok_or("Track index does not exist")?;
    if track.instrument.is_some() != matches!(clip.source, Source::Midi(_)) {
        return Err("Choose a destination with the same audio or MIDI type as the clip".into());
    }
    let overwrite = destination.overwrite == Some(true);
    let (location, index) = match (destination.start, destination.scene) {
        (Some(start), None) => {
            let end = start + clip.beats;
            if !(0.0..=MAX_BEAT - clip.beats).contains(&start) {
                return Err("Clip position or duration is outside the Arrangement".into());
            }
            if !overwrite
                && track
                    .regions
                    .iter()
                    .any(|region| crate::arranger::overlap(region, start, end))
            {
                return Err("Destination overlaps an existing clip. Use another position or an explicitly requested overwrite.".into());
            }
            let index = crate::arranger::overwrite(track, Region { start, clip }, project.tempo);
            (Location::Arrangement, index)
        }
        (None, Some(scene)) => {
            let slot = track
                .slots
                .get_mut(scene)
                .ok_or("Scene index does not exist")?;
            if slot.is_some() && !overwrite {
                return Err("Destination Session slot already has a clip".into());
            }
            *slot = Some(clip);
            (Location::Session, scene)
        }
        _ => {
            return Err(
                "Specify exactly one of start (Arrangement beats) or scene (Session scene index)"
                    .into(),
            );
        }
    };
    Ok(ClipRef {
        track: destination.track,
        location,
        index,
    })
}

pub(super) fn tools() -> Value {
    let integer = json!({"type": "integer", "minimum": 0});
    let number = json!({"type": "number"});
    let string = json!({"type": "string"});
    let boolean = json!({"type": "boolean"});
    let reference = object(
        &["track", "location", "index"],
        json!({
            "track": integer, "location": {"enum": ["arrangement", "session"]}, "index": integer
        }),
    );
    let destination = object(
        &["track"],
        json!({
            "track": integer, "start": number, "scene": integer, "overwrite": boolean
        }),
    );
    let notes = array(object(
        &["beat", "length", "pitch", "velocity"],
        json!({
            "beat": number, "length": number, "pitch": integer, "velocity": number
        }),
    ));
    let controls = array(object(
        &["id"],
        json!({"id": integer, "value": number, "physical_value": number, "choice": string}),
    ));
    let step = object(
        &["pitch"],
        json!({"pitch": integer, "velocity": number,
        "gate": number, "ratchets": integer, "chance": number}),
    );
    let pattern = object(
        &["step_beats"],
        json!({"step_beats": number, "swing": number,
        "seed": integer, "steps": array(json!({"anyOf": [step, {"type": "null"}]})),
        "pitches": array(integer.clone()), "cycle_steps": integer, "density": number,
        "ratchet_chance": number}),
    );
    let points = array(object(
        &["beat", "value"],
        json!({"beat": number, "value": number}),
    ));
    let key = object(
        &["root", "scale"],
        json!({
            "root": integer, "scale": {
                "enum": ["major", "minor", "dorian", "phrygian", "mixolydian", "harmonic_minor", "major_pentatonic", "minor_pentatonic", "chromatic"]
            }
        }),
    );
    let loop_range = object(
        &["start", "end", "enabled"],
        json!({
            "start": number, "end": number, "enabled": boolean
        }),
    );
    let operation = |name: &str, required: &[&str], mut fields: Value| {
        fields["op"] = json!({"type": "string", "enum": [name]});
        let mut required = required.to_vec();
        required.push("op");
        object(&required, fields)
    };
    let operations = [
        operation(
            "add_track",
            &["name", "instrument"],
            json!({"name": string, "instrument": {"enum": ["drums", "bass", "chords", "keys", "audio", "acoustic_drums", "analog_drums", "analog_pulse", "fm_pluck", "dub_organ"]}, "gain_db": number, "pan": number}),
        ),
        operation(
            "midi_clip",
            &["destination", "name", "beats", "notes"],
            json!({"destination": destination, "name": string, "beats": number, "phrase_beats": number, "notes": notes}),
        ),
        operation(
            "sequence_clip",
            &["destination", "name", "beats", "pattern"],
            json!({"destination": destination, "name": string, "beats": number,
                "pattern": pattern}),
        ),
        operation(
            "sample_clip",
            &["destination", "sample"],
            json!({"destination": destination, "sample": integer, "name": string}),
        ),
        operation(
            "synthesize_audio",
            &["destination", "name", "patch", "beats"],
            json!({"destination": destination, "name": string, "beats": number, "notes": notes,
                "patch": {"enum": ["riser", "uplifter", "downlifter", "impact", "bass", "lead", "pad", "resynth"]},
                "root_pitch": {"type": "integer", "minimum": 0, "maximum": 127},
                "source_clip": reference, "source_pitch": {"type": "integer", "minimum": 0, "maximum": 127}}),
        ),
        operation(
            "replace_midi_notes",
            &["clip", "notes"],
            json!({"clip": reference, "notes": notes}),
        ),
        operation(
            "copy_clip",
            &["clip", "destination"],
            json!({"clip": reference, "destination": destination}),
        ),
        operation(
            "move_clip",
            &["clip", "destination"],
            json!({"clip": reference, "destination": destination}),
        ),
        operation("remove_clip", &["clip"], json!({"clip": reference})),
        operation(
            "clip_properties",
            &["clip"],
            json!({"clip": reference, "name": string, "enabled": boolean}),
        ),
        operation(
            "trim_clip",
            &["clip", "from", "to"],
            json!({"clip": reference, "from": number, "to": number}),
        ),
        operation(
            "audio_fades",
            &["clip"],
            json!({"clip": reference, "fade_in_seconds": number, "fade_out_seconds": number}),
        ),
        operation(
            "audio_gain",
            &["clip", "gain_db"],
            json!({"clip": reference, "gain_db": number}),
        ),
        operation(
            "transform_midi",
            &["clip"],
            json!({"clip": reference, "from": number, "to": number, "semitones": {"type": "integer"}, "grid_beats": number, "strength": number, "velocity_scale": number}),
        ),
        operation(
            "mix",
            &["track"],
            json!({"track": integer, "name": string, "gain_db": number, "pan": number, "mute": boolean, "solo": boolean}),
        ),
        operation(
            "add_device",
            &["track", "device"],
            json!({"track": integer, "device": {"anyOf": [integer, string]}, "controls": controls, "first": boolean}),
        ),
        operation(
            "device_parameters",
            &["index"],
            json!({"index": integer, "controls": controls, "enabled": boolean}),
        ),
        operation(
            "device_automation",
            &["index", "id", "points"],
            json!({"index": integer, "id": integer, "points": points}),
        ),
        operation(
            "automation",
            &["track", "parameter", "points"],
            json!({"track": integer, "parameter": {"enum": ["gain", "pan"]}, "points": points}),
        ),
        operation(
            "locator",
            &["name", "beat"],
            json!({"name": string, "beat": number}),
        ),
        operation("scene", &["name"], json!({"name": string})),
        operation(
            "project_settings",
            &[],
            json!({"tempo": number, "key": key, "clear_key": boolean, "loop_range": loop_range}),
        ),
    ];
    json!([
        { "type": "function", "name": "inspect_project", "strict": false,
          "description": "Read the working project. Use arrangement for chronological clips, structure for locator-bounded sections, spatial for render capabilities, track for a channel, clip for notes, and offset to page. Devices uses the selected channel or Master when track is omitted. Device catalog accepts an optional stable device key and returns purpose, control IDs, units, ranges and choices. Indexes are zero based.",
          "parameters": object(&["kind"], json!({"kind": {"enum": ["overview", "selection", "arrangement", "structure", "spatial", "track", "clip", "audio", "devices", "device_catalog", "library"]}, "track": integer, "clip": reference, "offset": integer, "device": string})) },
        { "type": "function", "name": "edit_project", "strict": false,
          "description": "Perform ordered DAW operations atomically in the turn's working copy. Read the output before giving the user a completion report. Each successful call sees earlier changes.",
          "parameters": object(&["operations"], json!({"operations": array(json!({"anyOf": operations}))})) },
        { "type": "function", "name": "measure_mix", "strict": false,
          "description": "Render the working arrangement and measure LUFS, peak, clipping, dynamics and stereo. Optional track isolates one track post-fader and pre-master for low-band and low-mid diagnosis. Read-only. Stereo channel pairs are [left, right].",
          "parameters": object(&[], json!({"track": integer})) },
    ])
}

fn object(required: &[&str], fields: Value) -> Value {
    json!({"type": "object", "properties": fields, "required": required, "additionalProperties": false})
}

fn array(items: Value) -> Value {
    json!({"type": "array", "items": items})
}
