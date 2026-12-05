use super::*;
use crate::project::{Note, Region, Track};
use std::time::Instant;

pub(super) fn fixture(tracks: usize, synth: bool, processing: bool) -> Project {
    let mut project = Project::empty();
    let audio = Arc::new(
        (0..96_000)
            .map(|i| {
                let phase = i as f32 * 0.031;
                [phase.sin() * 0.14, (phase * 0.97).sin() * 0.13]
            })
            .collect(),
    );
    for index in 0..tracks {
        let instrument = synth.then_some(Instrument::AnalogPulse);
        let mut track = Track::new(format!("Bench {}", index + 1), index, instrument, 1);
        track.gain = -24.0;
        let source = if synth {
            Source::Midi(
                (0..32)
                    .map(|i| Note {
                        beat: f64::from(i) / 8.0,
                        length: 0.20,
                        pitch: 36 + ((i as usize + index) % 35) as u8,
                        velocity: 0.8,
                    })
                    .collect(),
            )
        } else {
            Source::Audio {
                frames: Arc::clone(&audio),
                rate: 48_000,
            }
        };
        let clip = Clip::new("Benchmark".into(), 4.0, source);
        track.regions = (0..12)
            .map(|i| Region {
                start: f64::from(i * 4),
                clip: clip.clone(),
            })
            .collect();
        project.tracks.push(track);
        if processing {
            project
                .effects
                .push(crate::core_library::find("eq").unwrap().make(index));
            project
                .effects
                .push(crate::core_library::find("compressor").unwrap().make(index));
        }
    }
    project
}

#[test]
#[ignore = "wall-clock rendering benchmark"]
fn offline_baseline() {
    let directory = tempfile::tempdir().unwrap();
    for (label, project) in [
        ("audio-8", fixture(8, false, false)),
        ("synth-24", fixture(24, true, false)),
        ("inserts-16", fixture(16, true, true)),
    ] {
        let mut plain = Vec::new();
        let mut optimized = Vec::new();
        let mut file = Vec::new();
        for _ in 0..3 {
            let count =
                (project.end() * 60.0 / project.tempo * f64::from(EXPORT_RATE)).ceil() as usize;
            let start = Instant::now();
            render_reference(project.clone(), count, |frames, _, _| {
                std::hint::black_box(frames);
                Ok(())
            })
            .unwrap();
            plain.push(start.elapsed().as_secs_f64());
            let start = Instant::now();
            render_offline(project.clone(), |frames, _, _| {
                std::hint::black_box(frames);
                Ok(())
            })
            .unwrap();
            optimized.push(start.elapsed().as_secs_f64());
            let start = Instant::now();
            export_configured(
                project.clone(),
                &directory.path().join("bench.wav"),
                AudioExport {
                    start: 0.0,
                    length: project.end(),
                    track: None,
                    include_master: false,
                },
                ExportOptions {
                    mode: RenderMode::Full,
                    ..Default::default()
                },
                &RenderProgress::default(),
            )
            .unwrap();
            file.push(start.elapsed().as_secs_f64());
        }
        plain.sort_by(f64::total_cmp);
        optimized.sort_by(f64::total_cmp);
        file.sort_by(f64::total_cmp);
        println!(
            "{label}: 24 s; reference {:.3} s; optimized {:.3} s ({:.2}x); cold WAV {:.3} s",
            plain[1],
            optimized[1],
            plain[1] / optimized[1],
            file[1]
        );
    }
    let project = fixture(24, true, false);
    let range = AudioExport {
        start: 0.0,
        length: project.end(),
        track: None,
        include_master: false,
    };
    let options = ExportOptions {
        preferences: RenderPreferences {
            persistent: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut times = Vec::new();
    for should_hit in [false, true, true] {
        let progress = RenderProgress::default();
        let start = Instant::now();
        export_configured(
            project.clone(),
            &directory.path().join("cache.wav"),
            range,
            options,
            &progress,
        )
        .unwrap();
        times.push(start.elapsed().as_secs_f64());
        assert_eq!(progress.cached.load(Relaxed), should_hit);
    }
    println!(
        "synth-24: cache fill {:.3} s, cache hit {:.3} s ({:.2}x), second hit {:.3} s",
        times[0],
        times[1],
        times[0] / times[1],
        times[2]
    );
}

#[test]
fn parallel_render_is_bit_exact_with_reference_for_matrix_timing_and_automation() {
    let mut matrix = fixture(4, false, true);
    for key in ["matrix-eq", "matrix-compressor"] {
        matrix.effects.push(
            crate::core_library::find(key)
                .unwrap()
                .make(effects::MASTER),
        );
    }
    let utility = crate::core_library::find(crate::channel_strip::KEY).unwrap();
    let mut effect = utility.make(0);
    effect.controls[crate::channel_strip::DELAY].value = utility
        .normalized(crate::channel_strip::DELAY as u32, -4.0)
        .unwrap();
    matrix.effects.push(effect);
    matrix.lane_mut(2, crate::project::Parameter::Pan).extend([
        crate::project::Breakpoint {
            beat: 0.0,
            value: -0.3,
        },
        crate::project::Breakpoint {
            beat: 0.42,
            value: 0.5,
        },
    ]);
    for project in [fixture(4, true, false), matrix] {
        let samples = EXPORT_RATE as usize + 123;
        let mut reference = Vec::new();
        render_reference(project.clone(), samples, |frames, _, _| {
            reference.extend_from_slice(frames);
            Ok(())
        })
        .unwrap();
        for preferences in [
            RenderPreferences {
                workers: 4,
                batch: 7777,
                ..Default::default()
            },
            RenderPreferences {
                parallel: false,
                silence: false,
                batch: 128,
                ..Default::default()
            },
        ] {
            let mut actual = Vec::new();
            offline::run(
                project.clone(),
                samples,
                EXPORT_RATE,
                preferences,
                RenderMode::Full,
                None,
                |frames, _, _| {
                    actual.extend_from_slice(frames);
                    Ok(())
                },
            )
            .unwrap();
            let difference = actual
                .iter()
                .zip(&reference)
                .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
            assert_eq!(actual.len(), reference.len());
            assert_eq!(difference, None, "first mismatch {difference:?}");
        }
    }
}

#[test]
fn exported_pasaj_matches_fresh_live_arrangement_playback() {
    let project = crate::demo::rominimal();
    let snapshot = Snapshot::new(project.clone());
    let mut graph = Graph::new(&project, EXPORT_RATE);
    let mut transport = Transport::default();
    transport.command(Command::Play, &project);
    let count = 12_288;
    let mut live = vec![[0.0; 2]; count];
    for frames in live.chunks_mut(BLOCK) {
        assert!(render_block(
            &mut transport,
            &snapshot,
            &mut graph,
            f64::from(EXPORT_RATE),
            &mut MeterSamples::default(),
            true,
            frames,
            None,
            None,
        ));
    }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Pasaj.wav");
    for mode in [
        RenderMode::Automatic,
        RenderMode::Full,
        RenderMode::RealTime,
    ] {
        export_configured(
            project.clone(),
            &path,
            AudioExport {
                start: 0.0,
                length: count as f64 * project.tempo / (60.0 * f64::from(EXPORT_RATE)),
                track: None,
                include_master: false,
            },
            ExportOptions {
                mode,
                bits: 32,
                preferences: RenderPreferences {
                    persistent: false,
                    ..Default::default()
                },
                ..Default::default()
            },
            &RenderProgress::default(),
        )
        .unwrap();
        let rendered = hound::WavReader::open(&path).unwrap().into_samples::<f32>();
        assert!(live.iter().flatten().any(|x| x.abs() > 0.01));
        assert_eq!(rendered.len(), live.len() * 2);
        for (index, (expected, actual)) in live.iter().flatten().zip(rendered).enumerate() {
            assert_eq!(
                expected.to_bits(),
                actual.unwrap().to_bits(),
                "{mode:?}, sample {index}"
            );
        }
    }
}

#[test]
fn export_resamples_the_finished_mix_with_exact_range_and_stereo_order() {
    let rate = 96_000;
    let mut project = Project::empty();
    project.tempo = 120.0;
    project.master = 0.0;
    let mut track = Track::new("Stereo tone".into(), 0, None, 0);
    track.gain = 0.0;
    let tone = |i: usize, hz: f64, rate: u32| {
        (std::f64::consts::TAU * i as f64 * hz / f64::from(rate)).sin() * 0.5
    };
    track.regions.push(Region {
        start: 0.0,
        clip: Clip::new(
            "Stereo tone".into(),
            2.0,
            Source::Audio {
                rate,
                frames: Arc::new(
                    (0..rate as usize)
                        .map(|i| {
                            [
                                tone(i, 14_000.0, rate) as f32,
                                tone(i, 31_000.0, rate) as f32,
                            ]
                        })
                        .collect(),
                ),
            },
        ),
    });
    project.tracks.push(track);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Stereo tone.wav");
    export_configured(
        project,
        &path,
        AudioExport {
            start: 0.25,
            length: 0.5,
            track: None,
            include_master: false,
        },
        ExportOptions {
            mode: RenderMode::Full,
            processing_rate: Some(rate),
            bits: 32,
            ..Default::default()
        },
        &RenderProgress::default(),
    )
    .unwrap();
    let wav = hound::WavReader::open(&path).unwrap();
    assert_eq!(wav.spec().sample_rate, EXPORT_RATE);
    let samples: Vec<_> = wav.into_samples::<f32>().map(Result::unwrap).collect();
    assert_eq!(samples.len(), 24_000);
    for (frame, stereo) in samples.chunks_exact(2).enumerate() {
        assert!((f64::from(stereo[0]) - tone(frame + 6_000, 14_000.0, EXPORT_RATE)).abs() < 0.002);
        assert!(stereo[1].abs() < 0.002);
    }
}

#[test]
fn cached_render_is_lossless_and_cancel_never_replaces_the_output() {
    let directory = tempfile::tempdir().unwrap();
    let project = fixture(2, true, false);
    let range = AudioExport {
        start: 0.143,
        length: 0.417,
        track: None,
        include_master: false,
    };
    let options = ExportOptions {
        preferences: RenderPreferences {
            persistent: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let first = directory.path().join("first.wav");
    let second = directory.path().join("second.wav");
    let cancel = RenderProgress::default();
    export_configured(
        project.clone(),
        &first,
        range,
        options,
        &RenderProgress::default(),
    )
    .unwrap();
    let warm = RenderProgress::default();
    export_configured(project.clone(), &second, range, options, &warm).unwrap();
    assert!(warm.cached.load(Relaxed));
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap()
    );

    cancel.cancel.store(true, Relaxed);
    let result = export_configured(project, &second, range, options, &cancel);
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap()
    );
}

#[test]
fn flac_decodes_to_identical_integer_audio_as_wav() {
    use symphonia::{
        core::{
            audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions,
            io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
        },
        default::{get_codecs, get_probe},
    };
    let directory = tempfile::tempdir().unwrap();
    let project = fixture(1, false, false);
    let range = AudioExport {
        start: 0.1,
        length: 0.602,
        track: None,
        include_master: false,
    };
    let wav = directory.path().join("tone.wav");
    let flac = directory.path().join("tone.flac");
    for bits in [16_u16, 24] {
        let options = ExportOptions {
            mode: RenderMode::Full,
            rate: 96_000,
            bits,
            dither: true,
            ..Default::default()
        };
        export_configured(
            project.clone(),
            &wav,
            range,
            options,
            &RenderProgress::default(),
        )
        .unwrap();
        export_configured(
            project.clone(),
            &flac,
            range,
            ExportOptions {
                flac: true,
                ..options
            },
            &RenderProgress::default(),
        )
        .unwrap();
        let mut wav = hound::WavReader::open(&wav).unwrap();
        let expected: Vec<_> = wav
            .samples::<i32>()
            .map(|sample| sample.unwrap() << (32 - bits))
            .collect();
        let stream = MediaSourceStream::new(
            Box::new(std::fs::File::open(&flac).unwrap()),
            Default::default(),
        );
        let mut probed = get_probe()
            .format(
                &Hint::new(),
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .unwrap();
        let track = probed.format.default_track().unwrap();
        assert_eq!(track.codec_params.sample_rate, Some(96_000));
        let id = track.id;
        let mut decoder = get_codecs()
            .make(&track.codec_params, &DecoderOptions { verify: true })
            .unwrap();
        let mut actual = Vec::new();
        while let Ok(packet) = probed.format.next_packet() {
            if packet.track_id() != id {
                continue;
            }
            let decoded = decoder.decode(&packet).unwrap();
            let mut samples = SampleBuffer::<i32>::new(decoded.capacity() as u64, *decoded.spec());
            samples.copy_interleaved_ref(decoded);
            actual.extend_from_slice(samples.samples());
        }
        assert_eq!(actual, expected);
        assert_eq!(decoder.finalize().verify_ok, Some(true));
    }
}

#[test]
fn bounce_preserves_prefader_level_and_commits_only_requested_processing() {
    let mut project = Project::empty();
    let mut track = Track::new("Source".into(), 0, None, 1);
    track.gain = -12.0;
    track.regions.push(Region {
        start: 0.0,
        clip: Clip::new(
            "Clip".into(),
            2.0,
            Source::Audio {
                frames: Arc::new(vec![[1.25, -0.5]; 48_000]),
                rate: EXPORT_RATE,
            },
        ),
    });
    project.tracks.push(track);
    project
        .effects
        .push(crate::core_library::find("eq").unwrap().make(0));
    let span = crate::arranger::Span {
        anchor: crate::arranger::Point {
            track: 0,
            beat: 0.25,
        },
        tip: crate::arranger::Point {
            track: 0,
            beat: 1.0,
        },
    };
    for (scope, gain, downstream, peak) in [
        (BounceScope::Instrument, -12.0, 1, 1.25),
        (BounceScope::PreFader, -12.0, 0, 1.25),
        (BounceScope::PostFader, 0.0, 0, 1.25 * db(-12.0)),
    ] {
        let options = BounceOptions {
            scope,
            tail: BounceTail::None,
            ..Default::default()
        };
        let preferences = RenderPreferences {
            persistent: false,
            ..Default::default()
        };
        let bounced = bounce(
            project.clone(),
            span,
            options,
            preferences,
            &RenderProgress::default(),
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(bounced.track.gain, gain);
        assert_eq!(bounced.downstream.len(), downstream);
        let region = &bounced.track.regions[0];
        assert_eq!(region.start, 0.25);
        assert_eq!(region.clip.beats, 0.75);
        let Source::Audio { frames, .. } = &region.clip.source else {
            panic!("expected audio");
        };
        assert_eq!(frames.len(), 18_000);
        assert!((frames[0][0] - peak).abs() < 1e-6);
        let progress = RenderProgress::default();
        let cached = bounce(project.clone(), span, options, preferences, &progress).unwrap();
        let Source::Audio { frames: cached, .. } = &cached[0].track.regions[0].clip.source else {
            panic!("expected cached audio");
        };
        assert!(progress.cached.load(Relaxed));
        assert_eq!(progress.frames.load(Relaxed), progress.total.load(Relaxed));
        assert_eq!(frames, cached);
    }
}
