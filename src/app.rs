use crate::plugin_transport::TransportKey;
use crate::{
    arranger::{self, Arranger, Consolidation, Point},
    browser::{self, AssetKey, Browser},
    engine::{self, Command, Engine, OutputSettings},
    input::{InputDevice, InputRoute, InputTake, MonitorFeed},
    project::{self, Clip, Instrument, MAX_BEAT, MAX_SCENES, MAX_TRACKS, Project, Region, Source},
};
use eframe::egui::{self, Color32, Context, Key, Modifiers};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selection {
    Region(usize, usize),
    Slot(usize, usize),
}
impl Selection {
    pub fn track(self) -> usize {
        match self {
            Self::Region(t, _) | Self::Slot(t, _) => t,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Arrangement,
    Session,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetailPane {
    Clip,
    Devices,
}

struct Recording {
    input: InputTake,
    track: usize,
    start: f64,
    tempo: f64,
    monitoring: bool,
}

pub(crate) const UI_SCALES: [u16; 4] = [100, 110, 125, 140];

fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .take(80)
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let safe = safe.trim().trim_end_matches('.');
    if safe.is_empty() {
        "Untitled".into()
    } else {
        safe.into()
    }
}

pub struct Workstation {
    pub project: Project,
    pub(crate) assistant: crate::assistant::Chat,
    #[cfg(windows)]
    native_transport: Option<crate::plugin_transport::NativeTransport>,
    pub(crate) plugin_windows: std::collections::BTreeMap<usize, vst3_host::PluginWindow>,
    plugin_window_revision: u64,
    plugin_gestures: std::collections::BTreeSet<(usize, u32)>,
    pub(crate) floating_effect: Option<usize>,
    pub engine: Option<Engine>,
    pub view: View,
    #[cfg(windows)]
    native_menu: Option<crate::native_menu::NativeMenu>,
    window_title: String,
    pub(crate) custom_controls_window: Option<usize>,
    pub(crate) session_scroll: f32,
    pub track: usize,
    pub selection: Option<Selection>,
    pub browser: bool,
    pub(crate) library: Browser,
    pub editor: bool,
    pub(crate) devices: bool,
    pub(crate) device_master: bool,
    pub(crate) shortcut_open: bool,
    pub(crate) shortcut_query: String,
    pub(crate) effect_search: String,
    pub(crate) show_device_parameters: bool,
    pub(crate) preferences: Option<crate::view::Preferences>,
    pub(crate) audio_output: OutputSettings,
    pub(crate) monitor_trim: f32,
    pub(crate) monitor_dim_db: f32,
    pub(crate) monitor_dim: bool,
    pub(crate) monitor_mono: bool,
    pub(crate) reference_b: bool,
    pub(crate) reference_visible: bool,
    pub(crate) reference_focused: bool,
    pub(crate) reference_selected: Option<usize>,
    pub(crate) reference_clipboard: Option<project::ReferenceAudio>,
    pub(crate) launch_quantization: f64,
    pub(crate) default_input: Option<String>,
    pub(crate) ui_scale: u16,
    pub(crate) control_set: crate::view::ControlSet,
    pub(crate) workspace_theme: crate::view::WorkspaceTheme,
    pub(crate) custom_controls: [crate::view::ControlParts; 2],
    pub(crate) meter_hold: crate::view::MeterHold,
    pub(crate) effect_mutation: Option<(u8, usize, usize)>,
    pub(crate) detail_focus: DetailPane,
    hidden_detail: Option<(bool, bool)>,
    pub(crate) full_height_library: bool,
    pub(crate) library_width: Option<f32>,
    pub(crate) clip_inspector_width: Option<f32>,
    pub(crate) grid_contrast: f32,
    pub origin: f64,
    pub zoom: f32,
    pub pitch_shift: i16,
    pub note_origin: f64,
    pub(crate) midi: crate::midi_editor::MidiEditor,
    pub note_length: f64,
    pub note_velocity: u8,
    pub status: String,
    pub dirty: bool,
    pub arrange: Arranger,
    pub loop_settings: bool,
    pub remove_pending: Option<usize>,
    pub path: Option<PathBuf>,
    history: VecDeque<Project>,
    redo: Vec<Project>,
    changing: Option<Project>,
    commands: VecDeque<Command>,
    sync: bool,
    audio_fade_draft: Option<(usize, usize, arranger::FadeEdit)>,
    job: Option<Receiver<String>>,
    pub(crate) render_job: Option<(std::sync::Arc<engine::RenderProgress>, std::time::Instant)>,
    pub(crate) render_preferences: engine::RenderPreferences,
    pub(crate) export_options: engine::ExportOptions,
    pub(crate) bounce_dialog: Option<engine::BounceOptions>,
    bounce_job: Option<(
        u64,
        engine::BounceOptions,
        Receiver<Result<Vec<engine::Bounced>, String>>,
    )>,
    render_background: Option<(u64, Arc<engine::RenderProgress>, Receiver<bool>)>,
    render_background_done: Option<u64>,
    render_idle_since: std::time::Instant,
    pub(crate) audio_export: Option<engine::AudioExport>,
    consolidation: Option<(u64, Receiver<Consolidation>)>,
    pub(crate) revision: u64,
    recording: Option<Recording>,
    pub(crate) armed_input: Option<usize>,
    pub(crate) input_devices: Option<(u16, Vec<InputDevice>)>,
    input_monitor: Option<(usize, InputTake)>,
}

impl Workstation {
    pub fn new() -> Self {
        let project = crate::demo::rominimal();
        let preferred = OutputSettings {
            device: browser::workspace_value("audio-output").filter(|value| !value.is_empty()),
            rate: browser::workspace_value("audio-rate").and_then(|value| value.parse().ok()),
            buffer: browser::workspace_value("audio-buffer").and_then(|value| value.parse().ok()),
        };
        let (engine, status) = match Engine::with_output(&project, &preferred) {
            Ok(engine) => (Some(engine), String::new()),
            Err(error) if preferred != OutputSettings::default() => (
                Engine::new(&project).ok(),
                format!("{error}. Using system default if available."),
            ),
            Err(error) => (None, format!("Audio unavailable · {error}")),
        };
        let mut app = Self::with_project(project, engine, status);
        app.render_preferences = engine::RenderPreferences::load();
        app.library = Browser::new(true);
        app.library_width = browser::saved_width();
        app.clip_inspector_width = browser::workspace_value("clip-inspector-width")
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|width| (206.0..=560.0).contains(width));
        app.grid_contrast = browser::workspace_value("arrangement-grid-contrast")
            .and_then(|value| value.parse().ok())
            .filter(|value| (0.0..=2.0).contains(value))
            .unwrap_or(1.0);
        app.audio_output = preferred;
        app.monitor_dim_db = browser::workspace_value("monitor-dim-db")
            .and_then(|value| value.parse().ok())
            .filter(|value| (-60.0..=-1.0).contains(value))
            .unwrap_or(-17.0);
        app.monitor_trim = browser::workspace_value("monitor-trim-db")
            .and_then(|value| value.parse().ok())
            .filter(|value| (-60.0..=0.0).contains(value))
            .unwrap_or(0.0);
        app.launch_quantization = browser::workspace_value("launch-quantization")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0].contains(value))
            .unwrap_or(4.0);
        app.command(Command::LaunchQuantization(app.launch_quantization));
        app.default_input =
            browser::workspace_value("default-audio-input").filter(|value| !value.is_empty());
        app.full_height_library =
            browser::workspace_value("full-height-library").as_deref() == Some("true");
        app.show_device_parameters =
            browser::workspace_value("inline-devices").as_deref() != Some("false");
        (app.control_set, app.custom_controls) = crate::view::ControlSet::load();
        app.workspace_theme = crate::view::WorkspaceTheme::load();
        app.ui_scale = browser::workspace_file("workspace-scale")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|scale| scale.trim().parse().ok())
            .filter(|scale| UI_SCALES.contains(scale))
            .unwrap_or(100);
        app
    }

    pub(crate) fn attach_window(&mut self, _context: &eframe::CreationContext<'_>) {
        _context
            .egui_ctx
            .set_zoom_factor(f32::from(self.ui_scale) / 100.0);
        #[cfg(windows)]
        {
            self.native_menu = crate::native_menu::NativeMenu::attach(_context);
        }
    }

    pub(crate) fn has_native_menu(&self) -> bool {
        #[cfg(windows)]
        {
            self.native_menu.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn set_ui_scale(&mut self, ctx: &Context, scale: u16) {
        self.ui_scale = scale;
        ctx.set_zoom_factor(f32::from(scale) / 100.0);
        browser::save_workspace_value("workspace-scale", &scale.to_string());
    }

    fn refresh_window_title(&mut self, ctx: &Context) {
        let title = format!(
            "{}{} — Nouregen",
            self.project.name,
            if self.dirty { " *" } else { "" }
        );
        if self.window_title != title {
            self.window_title.clone_from(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    #[cfg(windows)]
    fn handle_native_menu(&mut self, ctx: &Context) {
        use crate::native_menu::*;
        let Some(menu) = &self.native_menu else {
            return;
        };
        for command in menu.take() {
            match command {
                NEW => self.new_project(false),
                OPEN => self.open(),
                SAVE => self.save(false),
                SAVE_AS => self.save(true),
                IMPORT => self.import(),
                EXPORT_MIDI => self.export_selected_midi(),
                PREFERENCES => self.open_preferences(),
                EXPORT => self.export(),
                DEMO => self.new_project(true),
                UNDO => self.undo(false),
                REDO => self.undo(true),
                CUT if self.view == View::Arrangement => self.arrange_system_copy(ctx, true),
                COPY if self.view == View::Arrangement => self.arrange_system_copy(ctx, false),
                PASTE if self.view == View::Arrangement => self.arrange_paste(),
                DUPLICATE if self.view == View::Arrangement => self.arrange_duplicate(),
                DUPLICATE => self.duplicate_clip(),
                DELETE if self.view == View::Arrangement => self.arrange_delete(),
                DELETE => self.delete_clip(),
                LOOP_SELECTION if self.view == View::Arrangement => self.arrange_loop(),
                SELECT_LOOP if self.view == View::Arrangement => self.select_loop_material(),
                CONSOLIDATE if self.view == View::Arrangement => self.arrange_consolidate(),
                BOUNCE => self.open_bounce(false),
                QUICK_BOUNCE => self.open_bounce(true),
                BOUNCE_NEW_TRACK if self.view == View::Arrangement => {
                    self.start_bounce(engine::BounceOptions {
                        disable_source: false,
                        ..self.render_preferences.bounce
                    })
                }
                RESTORE_BOUNCE if self.view == View::Arrangement => self.restore_bounce(),
                INSERT_SILENCE if self.view == View::Arrangement => {
                    self.arrange.silence = Some(self.arrange_selected_span().map_or(4.0, |span| {
                        let (a, b) = span.bounds();
                        b - a
                    }));
                }
                DUPLICATE_TIME if self.view == View::Arrangement => {
                    self.arrange_ripple(arranger::Ripple::Duplicate, None)
                }
                DELETE_TIME if self.view == View::Arrangement => {
                    self.arrange_ripple(arranger::Ripple::Delete, None)
                }
                LIBRARY => self.browser = !self.browser,
                DETAIL_WORKSPACE => self.toggle_detail_workspace(),
                FULL_HEIGHT_LIBRARY => {
                    self.full_height_library = !self.full_height_library;
                    self.browser = true;
                }
                FULLSCREEN => {
                    let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                }
                EDIT_CUSTOM_A => self.custom_controls_window = Some(0),
                EDIT_CUSTOM_B => self.custom_controls_window = Some(1),
                SHORTCUTS => self.shortcut_open = true,
                command if command >= UI_SCALE => {
                    if let Some(&scale) = UI_SCALES.get(usize::from(command - UI_SCALE)) {
                        self.set_ui_scale(ctx, scale);
                    }
                }
                id if id >= CONTROL_SET && id < EDIT_CUSTOM_A => {
                    if let Some(&set) =
                        crate::view::ControlSet::ALL.get(usize::from(id - CONTROL_SET))
                    {
                        self.control_set = set;
                        set.save(self.custom_controls);
                    }
                }
                _ => {}
            }
        }
        if let Some(menu) = &mut self.native_menu {
            let skin = crate::view::ControlSet::ALL
                .iter()
                .position(|&set| set == self.control_set)
                .unwrap_or(0);
            menu.update_checks(self.browser, self.full_height_library, skin, self.ui_scale);
        }
    }

    pub(crate) fn cycle_view(&mut self) {
        self.view = if self.view == View::Session {
            View::Arrangement
        } else {
            View::Session
        };
    }

    pub(crate) fn with_project(project: Project, engine: Option<Engine>, status: String) -> Self {
        let reference_visible = !project.reference.clips.is_empty();
        let selection = project
            .tracks
            .first()
            .and_then(|t| t.regions.first())
            .map(|_| Selection::Region(0, 0));
        let mut export_options = engine::ExportOptions::default();
        if let Some(rate) = engine.as_ref().map(|device| device.rate)
            && engine::EXPORT_RATES.contains(&rate)
        {
            export_options.rate = rate;
        }
        Self {
            project,
            assistant: Default::default(),
            engine,
            view: View::Arrangement,
            #[cfg(windows)]
            native_menu: None,
            window_title: String::new(),
            custom_controls_window: None,
            session_scroll: 0.0,
            track: 0,
            selection,
            browser: true,
            library: Browser::new(false),
            editor: true,
            devices: false,
            device_master: false,
            #[cfg(windows)]
            native_transport: None,
            plugin_windows: Default::default(),
            plugin_window_revision: 0,
            plugin_gestures: Default::default(),
            floating_effect: None,
            shortcut_open: false,
            shortcut_query: String::new(),
            effect_search: String::new(),
            show_device_parameters: true,
            preferences: None,
            audio_output: OutputSettings::default(),
            monitor_trim: 0.0,
            monitor_dim_db: -17.0,
            monitor_dim: false,
            monitor_mono: false,
            reference_b: false,
            reference_visible,
            reference_focused: false,
            reference_selected: None,
            reference_clipboard: None,
            launch_quantization: 4.0,
            default_input: None,
            ui_scale: 100,
            control_set: Default::default(),
            workspace_theme: Default::default(),
            custom_controls: Default::default(),
            meter_hold: Default::default(),
            effect_mutation: None,
            detail_focus: DetailPane::Clip,
            hidden_detail: None,
            full_height_library: false,
            library_width: None,
            clip_inspector_width: None,
            grid_contrast: 1.0,
            origin: 0.0,
            zoom: 14.0,
            pitch_shift: 0,
            status,
            dirty: false,
            arrange: Arranger::default(),
            loop_settings: false,
            remove_pending: None,
            note_origin: 0.0,
            midi: Default::default(),
            note_length: 0.25,
            note_velocity: 99,
            path: None,
            history: VecDeque::new(),
            redo: Vec::new(),
            changing: None,
            commands: VecDeque::new(),
            sync: false,
            audio_fade_draft: None,
            job: None,
            render_job: None,
            render_preferences: engine::RenderPreferences::default(),
            export_options,
            bounce_dialog: None,
            bounce_job: None,
            render_background: None,
            render_background_done: None,
            render_idle_since: std::time::Instant::now(),
            audio_export: None,
            consolidation: None,
            revision: 0,
            recording: None,
            armed_input: None,
            input_devices: None,
            input_monitor: None,
        }
    }

    pub(crate) fn show_detail(&mut self, pane: DetailPane, alongside: bool) {
        self.hidden_detail = None;
        self.editor = pane == DetailPane::Clip || alongside && self.editor;
        self.devices = pane == DetailPane::Devices || alongside && self.devices;
        self.detail_focus = pane;
    }

    pub(crate) fn toggle_detail(&mut self, pane: DetailPane) {
        self.hidden_detail = None;
        let visibility = if pane == DetailPane::Clip {
            &mut self.editor
        } else {
            &mut self.devices
        };
        *visibility = !*visibility;
        self.detail_focus = if *visibility {
            pane
        } else if pane == DetailPane::Clip {
            DetailPane::Devices
        } else {
            DetailPane::Clip
        };
    }

    pub(crate) fn toggle_detail_workspace(&mut self) {
        if self.editor || self.devices {
            self.hidden_detail = Some((self.editor, self.devices));
            (self.editor, self.devices) = (false, false);
            self.midi.focused = false;
        } else {
            (self.editor, self.devices) = self.hidden_detail.take().unwrap_or((
                self.detail_focus == DetailPane::Clip,
                self.detail_focus == DetailPane::Devices,
            ));
        }
    }

    pub(crate) fn cycle_detail(&mut self) {
        let next = if self.detail_focus == DetailPane::Clip {
            DetailPane::Devices
        } else {
            DetailPane::Clip
        };
        self.midi.focused = false;
        self.show_detail(next, false);
    }

    pub fn clip(&self, selection: Selection) -> Option<&Clip> {
        match selection {
            Selection::Region(t, r) => self.project.tracks.get(t)?.regions.get(r).map(|r| &r.clip),
            Selection::Slot(t, s) => self.project.tracks.get(t)?.slots.get(s)?.as_ref(),
        }
    }

    pub fn clip_mut(&mut self, selection: Selection) -> Option<&mut Clip> {
        match selection {
            Selection::Region(t, r) => self
                .project
                .tracks
                .get_mut(t)?
                .regions
                .get_mut(r)
                .map(|r| &mut r.clip),
            Selection::Slot(t, s) => self.project.tracks.get_mut(t)?.slots.get_mut(s)?.as_mut(),
        }
    }

    pub fn select(&mut self, selection: Selection) {
        self.arrange.loop_focused = false;
        self.device_master = false;
        if self.selection != Some(selection) {
            self.pitch_shift = 0;
            self.note_origin = 0.0;
        }
        self.track = selection.track();
        self.selection = Some(selection);
        self.arrange.range = None;
        self.arrange.detail = None;
        if let Selection::Region(track, index) = selection
            && let Some(r) = self
                .project
                .tracks
                .get(track)
                .and_then(|t| t.regions.get(index))
        {
            self.arrange.cursor = Point {
                track,
                beat: r.start,
            };
        }
    }

    pub fn beat(&self) -> f64 {
        self.engine.as_ref().map_or(0.0, |e| e.meter.beat())
    }
    pub fn playing(&self) -> bool {
        self.engine.as_ref().is_some_and(|e| e.meter.playing())
    }

    pub fn command(&mut self, command: Command) {
        if matches!(
            command,
            Command::Play | Command::PlayTo(..) | Command::Launch(..) | Command::Scene(..)
        ) && !self.render_preferences.background_during_playback
            && let Some((_, job, _)) = &self.render_background
        {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if matches!(command, Command::Play | Command::PlayTo(..))
            && let Some(proposal) = &mut self.assistant.proposal
        {
            proposal.preview.stop();
        }
        if self.is_recording() {
            if matches!(command, Command::Stop) {
                self.finish_recording();
            }
            if matches!(
                command,
                Command::Seek(..) | Command::Locate(..) | Command::Launch(..) | Command::Scene(..)
            ) {
                return;
            }
        }
        if self.engine.is_some()
            && (self.commands.len() < 64 || matches!(command, Command::ReleasePlayhead(_)))
        {
            self.commands.push_back(command);
        }
    }

    fn push_history(&mut self, project: Project) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back(project);
        self.redo.clear();
    }

    pub fn edit(&mut self) {
        self.finish_gesture();
        self.push_history(self.project.clone());
        self.changed();
    }

    pub fn gesture(&mut self) {
        if self.changing.is_none() {
            self.changing = Some(self.project.clone());
        }
        self.changed();
    }

    pub(crate) fn finish_gesture(&mut self) {
        if let Some(before) = self.changing.take() {
            self.push_history(before);
        }
    }

    fn changed(&mut self) {
        self.render_idle_since = std::time::Instant::now();
        if let Some((_, job, _)) = &self.render_background {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.revision = self.revision.wrapping_add(1);
        self.sync = true;
        self.dirty = true;
        if let Some(proposal) = self.assistant.proposal.take() {
            self.assistant.messages[proposal.message].review =
                Some(crate::assistant::ReviewState::Stale);
            self.assistant.note = "Project changed. Request a fresh proposal.".into();
        }
    }

    fn fix_selection(&mut self) {
        self.track = self.track.min(self.project.tracks.len().saturating_sub(1));
        self.selection = self.selection.filter(|&s| self.clip(s).is_some());
        self.arrange.detail = None;
    }

    pub fn undo(&mut self, redo: bool) {
        self.reference_selected = None;
        self.floating_effect = None;
        self.finish_recording();
        self.stop_input_monitor();
        self.finish_gesture();
        let next = if redo {
            self.redo.pop()
        } else {
            self.history.pop_back()
        };
        if let Some(next) = next {
            let previous = std::mem::replace(&mut self.project, next);
            if redo {
                self.history.push_back(previous);
            } else {
                self.redo.push(previous);
            }
            self.fix_selection();
            self.midi.picked.clear();
            self.midi.preview = None;
            self.midi.edit = None;
            self.arrange.range = None;
            self.arrange.loop_focused = false;
            self.arrange.cursor.track = self.track;
            self.changed();
        }
    }

    fn replace(&mut self, project: Project, path: Option<PathBuf>) {
        if let Some((_, job, _)) = &self.render_background {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.render_background_done = None;
        self.render_idle_since = std::time::Instant::now();
        self.assistant.reset();
        self.reference_b = false;
        self.reference_visible = !project.reference.clips.is_empty();
        self.reference_selected = None;
        self.reference_focused = false;
        self.audio_export = None;
        self.bounce_dialog = None;
        if self.bounce_job.is_some()
            && let Some((job, _)) = &self.render_job
        {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(engine) = &self.engine {
            engine.meter.master_meter.reset();
        }
        self.plugin_windows.clear();
        self.floating_effect = None;
        self.revision = self.revision.wrapping_add(1);
        self.consolidation = None;
        self.device_master = false;
        self.plugin_gestures.clear();
        self.stop_input_monitor();
        self.armed_input = None;
        self.project = project;
        self.library.stop_preview();
        self.library.selected = None;
        self.path = path;
        self.selection = None;
        self.track = 0;
        self.origin = 0.0;
        self.session_scroll = 0.0;
        self.arrange = Arranger::default();
        self.pitch_shift = 0;
        self.note_origin = 0.0;
        self.history.clear();
        self.redo.clear();
        self.changing = None;
        self.dirty = false;
        self.sync = true;
        self.commands.clear();
        self.command(Command::Reset);
    }

    fn poll_assistant(&mut self) {
        if let Some(proposal) = &mut self.assistant.proposal {
            proposal.preview.poll();
        }
        let Some((revision, result)) = self.assistant.poll() else {
            return;
        };
        self.stage_assistant_completion(revision, result);
    }

    fn stage_assistant_completion(
        &mut self,
        revision: u64,
        result: Result<crate::assistant::Completion, String>,
    ) {
        let completion = match result {
            Ok(completion) => completion,
            Err(error) => {
                self.assistant.push_reply(error, Vec::new(), true);
                return;
            }
        };
        if completion.changes.is_empty() {
            self.assistant.question = completion
                .choices
                .map(|choices| (self.assistant.mode, choices));
            self.assistant
                .push_reply(completion.reply, Vec::new(), false);
            return;
        }
        if self.revision != revision || self.is_recording() {
            self.assistant.push_reply(
                "The project changed while I was working. Nothing from this turn was applied. Send the request again to use the current project.".into(),
                Vec::new(),
                true,
            );
            return;
        }
        let message = self.assistant.messages.len();
        self.assistant
            .push_reply(completion.reply, completion.changes, false);
        self.assistant.messages[message].review = Some(crate::assistant::ReviewState::Proposed);
        self.assistant.proposal = Some(crate::assistant::Proposal {
            project: completion.project,
            revision,
            message,
            preview: Default::default(),
        });
        self.assistant.restore_confirmation = None;
        self.assistant.note = "Review the proposed edits".into();
    }

    pub(crate) fn review_assistant_edits(&mut self, accept: bool) {
        let Some(proposal) = self.assistant.proposal.take() else {
            return;
        };
        use crate::assistant::{Mode, ReviewState};
        let boot = self.assistant.messages[proposal.message].mode == Mode::Boot;
        let state = if !accept {
            self.assistant.note = "Proposal discarded".into();
            ReviewState::Discarded
        } else if self.apply_assistant_project_as(proposal.revision, proposal.project, boot) {
            self.status = format!(
                "Assistant applied {} edits",
                self.assistant.messages[proposal.message].edits.len()
            );
            self.assistant.messages[proposal.message].checkpoint =
                Some(std::sync::Arc::new(self.project.clone()));
            self.assistant.note = if boot {
                "New unsaved project · Ctrl+Z restores the prior arrangement".into()
            } else {
                "Edits applied · Ctrl+Z to undo".into()
            };
            ReviewState::Applied
        } else {
            self.assistant.note = "Project changed. Request a fresh proposal.".into();
            ReviewState::Stale
        };
        self.assistant.messages[proposal.message].review = Some(state);
    }

    pub(crate) fn restore_assistant_checkpoint(&mut self, index: usize) {
        if self.assistant.busy() || self.assistant.proposal.is_some() || self.is_recording() {
            return;
        }
        let Some(project) = self
            .assistant
            .messages
            .get(index)
            .and_then(|message| message.checkpoint.clone())
        else {
            return;
        };
        if self.apply_assistant_project(self.revision, (*project).clone()) {
            self.assistant.restore_confirmation = None;
            let boundary = if self.assistant.messages[index].user {
                "before"
            } else {
                "after"
            };
            self.assistant.push_reply(
                format!("Project restored to the checkpoint {boundary} message {}. Later edits are outside the active project. Use the current project as the source of truth.", index + 1),
                Vec::new(),
                false,
            );
            self.status = "Chat checkpoint restored · Ctrl+Z to undo".into();
        }
    }

    fn apply_assistant_project(&mut self, revision: u64, project: Project) -> bool {
        self.apply_assistant_project_as(revision, project, false)
    }

    fn apply_assistant_project_as(
        &mut self,
        revision: u64,
        mut project: Project,
        boot: bool,
    ) -> bool {
        if self.revision != revision || self.is_recording() {
            return false;
        }
        let selected = self.selection.and_then(|selection| {
            self.clip(selection)
                .map(|clip| (selection, clip.name.clone()))
        });
        let empty = self.project.tracks.is_empty();
        self.plugin_windows.clear();
        self.plugin_gestures.clear();
        self.floating_effect = None;
        self.stop_input_monitor();
        self.consolidation = None;
        if !boot {
            project.name.clone_from(&self.project.name);
        }
        self.edit();
        self.project = project;
        if boot {
            if let Some(engine) = &self.engine {
                engine.meter.master_meter.reset();
            }
            self.path = None;
            self.selection = None;
            self.arrange = Arranger::default();
            self.origin = 0.0;
            self.view = View::Arrangement;
            self.device_master = false;
            self.armed_input = None;
            self.commands.clear();
            self.command(Command::Reset);
        }
        self.fix_selection();
        if let Some((selection, name)) = selected
            && self.clip(selection).is_none_or(|clip| clip.name != name)
        {
            self.selection = None;
        }
        self.midi.picked.clear();
        self.midi.preview = None;
        self.midi.edit = None;
        self.arrange.preview = None;
        self.arrange.range = None;
        self.arrange.cursor.track = self.track;
        if (empty || boot) && !self.project.tracks.is_empty() {
            self.track = 0;
            self.arrange.reveal_track = Some(0);
            if self.project.end() > 0.0 {
                self.arrange_fit(None);
            }
        }
        true
    }

    pub fn new_project(&mut self, demo: bool) {
        self.finish_recording();
        if !self.confirm_discard() {
            return;
        }
        self.replace(
            if demo {
                crate::demo::rominimal()
            } else {
                Project::empty()
            },
            None,
        );
        if demo {
            self.select(Selection::Region(0, 0));
        }
        self.status.clear();
    }

    fn confirm_discard(&self) -> bool {
        !self.dirty
            || rfd::MessageDialog::new()
                .set_title("Discard unsaved changes?")
                .set_description("Your current project has unsaved changes.")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
    }

    pub fn open(&mut self) {
        self.finish_recording();
        if !self.confirm_discard() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Nouregen project", &["nouregen", "tandem"])
            .pick_file()
        else {
            return;
        };
        match project::open(&path) {
            Ok(project) => {
                self.replace(project, Some(path));
                self.status = "Project opened".into();
            }
            Err(error) => self.status = format!("Open failed · {error}"),
        }
    }

    pub fn save(&mut self, save_as: bool) {
        self.finish_recording();
        let path = if !save_as && self.path.is_some() {
            self.path.clone()
        } else {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("Nouregen project", &["nouregen"])
                .set_file_name(format!("{}.nouregen", file_name(&self.project.name)));
            if let Some(directory) = self.path.as_deref().and_then(std::path::Path::parent) {
                dialog = dialog.set_directory(directory);
            }
            dialog.save_file()
        };
        let Some(path) = path else {
            return;
        };
        let old = self.project.name.clone();
        self.project.name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match project::save(&self.project, &path) {
            Ok(()) => {
                self.path = Some(path);
                self.dirty = false;
                self.status = "Project saved".into();
            }
            Err(error) => {
                self.project.name = old;
                self.status = format!("Save failed · {error}");
            }
        }
    }

    pub fn export(&mut self) {
        if self.render_job.is_some() || self.audio_export.is_some() {
            return;
        }
        if self.project.end() == 0.0 {
            self.status = "Add a clip to the arrangement before exporting".into();
            return;
        }
        let (start, end) = if self.view == View::Arrangement {
            self.arrange_selected_span()
                .map_or((0.0, self.project.end()), |span| span.bounds())
        } else {
            (0.0, self.project.end())
        };
        self.audio_export = Some(engine::AudioExport {
            start,
            length: end - start,
            track: None,
            include_master: false,
        });
    }

    pub(crate) fn export_audio_file(&mut self, settings: engine::AudioExport) {
        if self.render_job.is_some() || !settings.valid(&self.project) {
            return;
        }
        let project_name = file_name(&self.project.name);
        let name = settings.track.map_or(project_name.clone(), |track| {
            format!(
                "{project_name} - {}",
                file_name(&self.project.tracks[track].name)
            )
        });
        let (label, extension) = if self.export_options.flac {
            ("FLAC audio", "flac")
        } else {
            ("WAV audio", "wav")
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter(label, &[extension])
            .set_file_name(format!("{name}.{extension}"));
        if let Some(directory) = self.path.as_deref().and_then(std::path::Path::parent) {
            dialog = dialog.set_directory(directory);
        }
        let options = engine::ExportOptions {
            preferences: self.render_preferences,
            processing_rate: self.engine.as_ref().map(|device| device.rate),
            ..self.export_options
        };
        let path = if options.stems {
            dialog.pick_folder()
        } else {
            dialog.save_file()
        };
        let Some(path) = path else {
            return;
        };
        let mut project = self.project.clone();
        if let Some(engine) = &self.engine {
            engine.capture_render_state(&mut project);
        }
        let (tx, rx) = mpsc::channel();
        let progress = std::sync::Arc::new(engine::RenderProgress::default());
        let job = std::sync::Arc::clone(&progress);
        std::thread::spawn(move || {
            let result = if options.stems {
                let output = tempfile::Builder::new()
                    .prefix("Nouregen stems ")
                    .tempdir_in(&path);
                output
                    .map_err(|error| -> project::AnyError { error.into() })
                    .and_then(|output| {
                        job.total_outputs
                            .store(project.tracks.len(), std::sync::atomic::Ordering::Relaxed);
                        for (index, track) in project.tracks.iter().enumerate() {
                            let name = format!(
                                "{:02} - {}.{extension}",
                                index + 1,
                                file_name(&track.name)
                            );
                            job.frames.store(0, std::sync::atomic::Ordering::Relaxed);
                            job.cached
                                .store(false, std::sync::atomic::Ordering::Relaxed);
                            engine::export_configured(
                                project.clone(),
                                &output.path().join(name),
                                engine::AudioExport {
                                    track: Some(index),
                                    ..settings
                                },
                                options,
                                &job,
                            )?;
                            job.completed_outputs
                                .store(index + 1, std::sync::atomic::Ordering::Relaxed);
                        }
                        if job.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            return Err("Rendering cancelled".into());
                        }
                        Ok(output.keep())
                    })
            } else {
                engine::export_configured(project, &path, settings, options, &job).map(|_| path)
            };
            let message = match result {
                Ok(path) => format!("Exported {}", path.display()),
                Err(_) if job.cancel.load(std::sync::atomic::Ordering::Relaxed) => {
                    "Export cancelled".into()
                }
                Err(error) => format!("Export failed · {error}"),
            };
            let _ = tx.send(message);
        });
        self.audio_export = None;
        self.status = "Rendering audio…".into();
        self.job = Some(rx);
        self.render_job = Some((progress, std::time::Instant::now()));
    }

    fn bounce_span(&self) -> Option<arranger::Span> {
        self.arrange_selected_span().or_else(|| {
            if self.device_master || self.reference_focused {
                return None;
            }
            let regions = &self.project.tracks.get(self.track)?.regions;
            let start = regions.iter().map(|r| r.start).min_by(f64::total_cmp)?;
            let end = regions
                .iter()
                .map(|r| r.start + r.clip.beats)
                .max_by(f64::total_cmp)?;
            Some(arranger::Span {
                anchor: arranger::Point {
                    track: self.track,
                    beat: start,
                },
                tip: arranger::Point {
                    track: self.track,
                    beat: end,
                },
            })
        })
    }

    pub(crate) fn open_bounce(&mut self, quick: bool) {
        if self.render_job.is_some() || self.is_recording() || self.view != View::Arrangement {
            return;
        }
        if self.bounce_span().is_none() {
            self.status = "Select a clip, time range, or track with Arrangement material".into();
            return;
        }
        let options = self.render_preferences.bounce;
        if quick || !self.render_preferences.bounce_dialog {
            self.start_bounce(options);
        } else {
            self.bounce_dialog = Some(options);
        }
    }

    pub(crate) fn start_bounce(&mut self, options: engine::BounceOptions) {
        let Some(span) = self.bounce_span() else {
            self.status = "Select a clip, time range, or track with Arrangement material".into();
            return;
        };
        if self.render_job.is_some() || self.is_recording() {
            return;
        }
        let project = self.project.clone();
        let preferences = self.render_preferences;
        let progress = Arc::new(engine::RenderProgress::default());
        let worker = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = engine::bounce(project, span, options, preferences, &worker)
                .map_err(|error| error.to_string());
            let _ = tx.send(result);
        });
        self.render_job = Some((progress, std::time::Instant::now()));
        self.bounce_job = Some((self.revision, options, rx));
        self.status = "Bouncing audio…".into();
    }

    fn poll_bounce(&mut self) {
        let Some((revision, options, rx)) = &self.bounce_job else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Bounce worker stopped".into()),
        };
        let current = *revision == self.revision;
        let options = *options;
        let cancelled = self
            .render_job
            .as_ref()
            .is_some_and(|(p, _)| p.cancel.load(std::sync::atomic::Ordering::Relaxed));
        self.bounce_job = None;
        self.render_job = None;
        if cancelled {
            self.status = "Bounce cancelled".into();
            return;
        }
        if !current {
            self.status = "Arrangement changed during bounce".into();
            return;
        }
        match result {
            Ok(result) => self.insert_bounces(result, options),
            Err(error) => self.status = error,
        }
    }

    fn background_render(&mut self, ctx: &Context) {
        use std::sync::atomic::Ordering::Relaxed;
        let p = self.render_preferences;
        let eligible = self.library.persist_workspace
            && p.background
            && p.cache
            && self.render_job.is_none()
            && self.consolidation.is_none()
            && (p.background_during_playback || !self.playing())
            && (p.background_during_recording || !self.is_recording())
            && !ctx.input(|input| input.pointer.any_down())
            && (p.background_on_battery || !engine::render_on_battery());
        if let Some((revision, job, done)) = &self.render_background {
            if !eligible || *revision != self.revision {
                job.cancel.store(true, Relaxed);
            }
            match done.try_recv() {
                Ok(true) if !job.cancel.load(Relaxed) => {
                    self.render_background_done = Some(*revision)
                }
                Ok(_) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.render_idle_since = std::time::Instant::now()
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.render_background = None;
        }
        if !eligible || self.render_background_done == Some(self.revision) {
            return;
        }
        let quiet = Duration::from_secs(4);
        if let Some(wait) = quiet.checked_sub(self.render_idle_since.elapsed()) {
            ctx.request_repaint_after(wait);
            return;
        }
        let project = self.project.clone();
        let progress = Arc::new(engine::RenderProgress::default());
        let worker = Arc::clone(&progress);
        let repaint = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = engine::warm_render_cache(project, p, &worker);
            let _ = tx.send(result.is_ok());
            repaint.request_repaint();
        });
        self.render_background = Some((self.revision, progress, rx));
    }

    fn insert_bounces(&mut self, result: Vec<engine::Bounced>, options: engine::BounceOptions) {
        let chains = self
            .project
            .effects
            .iter()
            .filter(|effect| !crate::channel_strip::is_utility(effect))
            .count();
        let downstream = result
            .iter()
            .flat_map(|item| &item.downstream)
            .filter(|effect| !crate::channel_strip::is_utility(effect))
            .count();
        if chains + downstream > 64 {
            self.status = "Bounce exceeds the project device limit".into();
            return;
        }
        self.edit();
        self.stop_input_monitor();
        self.floating_effect = None;
        self.plugin_windows.clear();
        self.plugin_gestures.clear();
        self.arrange
            .heights
            .resize(self.project.tracks.len(), arranger::ROW_HEIGHT);
        self.arrange
            .parameters
            .resize(self.project.tracks.len(), Default::default());
        let mut selection = None;
        for (offset, mut bounced) in result.into_iter().enumerate() {
            let source = bounced.source + offset;
            let index = source + 1;
            let original = &mut self.project.tracks[source];
            let region = &bounced.track.regions[0];
            let complete = original.slots.iter().all(Option::is_none)
                && original.regions.iter().all(|clip| {
                    clip.start >= region.start - 1e-9
                        && clip.start + clip.clip.beats <= bounced.selection_end + 1e-9
                });
            let (source_muted_before, source_solo_before) = if options.disable_source && complete {
                let before = (Some(original.mute), Some(original.solo));
                bounced.track.mute = original.mute;
                bounced.track.solo = original.solo;
                original.mute = true;
                original.solo = false;
                before
            } else {
                bounced.track.mute = true;
                (None, None)
            };
            self.project.tracks.insert(index, bounced.track);
            self.project
                .automation
                .resize_with(self.project.automation.len().max(index), Default::default);
            self.project.automation.insert(index, bounced.automation);
            if self.project.automation.len() > MAX_TRACKS + 1 {
                self.project.automation.remove(MAX_TRACKS);
            }
            if index < self.project.inputs.len() {
                self.project.inputs.insert(index, Default::default());
            }
            self.arrange.heights.insert(index, arranger::ROW_HEIGHT);
            self.arrange.parameters.insert(index, Default::default());
            self.armed_input = self
                .armed_input
                .map(|track| track + usize::from(track >= index));
            for effect in &mut self.project.effects {
                crate::matrix::track_inserted(effect, index);
                crate::matrix::copy_participation(effect, source, index);
                if (index..MAX_TRACKS).contains(&effect.target) {
                    effect.target += 1;
                }
            }
            for effect in &mut bounced.downstream {
                effect.target = index;
            }
            self.project.effects.extend(bounced.downstream);
            for origin in &mut self.project.bounces {
                origin.source += usize::from(origin.source >= index);
                origin.rendered += usize::from(origin.rendered >= index);
            }
            self.project.bounces.push(project::BounceOrigin {
                rendered: index,
                source,
                source_muted_before,
                source_solo_before,
            });
            selection.get_or_insert(Selection::Region(index, 0));
        }
        self.arrange.range = None;
        if self.render_preferences.bounce_select
            && let Some(selection) = selection
        {
            self.select(selection);
        }
        self.command(Command::Arrangement);
        self.status = "Bounce complete · Original material retained".into();
    }

    pub(crate) fn restore_bounce(&mut self) {
        let Some(origin) = self
            .project
            .bounces
            .iter()
            .find(|origin| origin.rendered == self.track)
            .cloned()
        else {
            self.status = "Select a bounced track to restore its source".into();
            return;
        };
        self.remove_track(origin.rendered);
        let source = origin.source - usize::from(origin.source > origin.rendered);
        if let Some(mute) = origin.source_muted_before {
            self.project.tracks[source].mute = mute;
        }
        if let Some(solo) = origin.source_solo_before {
            self.project.tracks[source].solo = solo;
        }
        self.track = source;
        self.device_master = false;
        self.status = "Bounce source restored".into();
    }

    pub fn arrange_consolidate(&mut self) {
        if self.consolidation.is_some() {
            return;
        }
        let Some(span) = self.arrange_selected_span() else {
            return;
        };
        let project = self.project.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(arranger::consolidate(&project, span));
        });
        self.consolidation = Some((self.revision, receiver));
        self.status = "Consolidating selection…".into();
    }

    fn poll_consolidation(&mut self) {
        let Some((revision, receiver)) = &self.consolidation else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Consolidation failed"),
        };
        let current = *revision == self.revision;
        self.consolidation = None;
        if !current {
            self.status = "Arrangement changed during consolidation".into();
            return;
        }
        match result {
            Ok(regions) => {
                self.edit();
                let mut first = None;
                for (track, region) in regions {
                    let index = arranger::overwrite(
                        &mut self.project.tracks[track],
                        region,
                        self.project.tempo,
                    );
                    first.get_or_insert(Selection::Region(track, index));
                }
                if let Some(selection) = first {
                    self.select(selection);
                }
                self.status = "Selection consolidated".into();
            }
            Err(error) => self.status = error.into(),
        }
    }

    fn find_embedded(&self, key: &AssetKey) -> Option<Clip> {
        let selection = match *key {
            AssetKey::CoreSample(index) => {
                return crate::core_library::sample(index, self.project.tempo);
            }
            AssetKey::Region(track, index) => Selection::Region(track, index),
            AssetKey::Slot(track, scene) => Selection::Slot(track, scene),
            _ => return None,
        };
        self.clip(selection).cloned()
    }

    pub(crate) fn select_asset(&mut self, key: AssetKey, play: bool) {
        let embedded = self.find_embedded(&key).map(|mut clip| {
            clip.beats =
                (clip.beats * 120.0 / self.project.tempo).clamp(project::MIN_BEATS, MAX_BEAT);
            clip
        });
        self.library.selected = Some(key.clone());
        self.library.cue(&key, embedded, play);
    }

    pub(crate) fn add_effect(&mut self, path: PathBuf, target: usize) {
        self.add_plugin_class(path, None, target);
    }

    pub(crate) fn add_plugin_class(&mut self, path: PathBuf, class: Option<String>, target: usize) {
        if self
            .project
            .effects
            .iter()
            .filter(|effect| !crate::channel_strip::is_utility(effect))
            .count()
            >= 64
            || (target >= self.project.tracks.len() && target != crate::effects::MASTER)
        {
            self.status = "Select a track or the master for this plug-in".into();
            return;
        }
        match crate::effects::inspect(
            &path,
            class.as_deref(),
            target,
            self.engine.as_ref().map_or(48_000, |e| e.rate),
        ) {
            Ok(effect) => {
                let name = effect.name.clone();
                self.edit();
                let key = match class {
                    Some(uid) => AssetKey::PluginClass(path, uid),
                    None => AssetKey::Plugin(path),
                };
                self.library.remember_asset(key);
                self.project.effects.push(effect);
                self.device_master = target == crate::effects::MASTER;
                if !self.device_master {
                    self.track = target;
                }
                self.show_detail(DetailPane::Devices, false);
                self.status = format!("Added {name}");
            }
            Err(error) => self.status = format!("VST3: {error}"),
        }
    }

    pub(crate) fn add_builtin(&mut self, index: usize, target: usize) {
        let Some(&device) = crate::core_library::DEVICES.get(index) else {
            return;
        };
        let target = if crate::matrix::kind(device.id).is_some() {
            crate::effects::MASTER
        } else {
            target
        };
        if self
            .project
            .effects
            .iter()
            .filter(|effect| !crate::channel_strip::is_utility(effect))
            .count()
            >= 64
            || (target >= self.project.tracks.len() && target != crate::effects::MASTER)
        {
            self.status = "Select a track with room for another device".into();
            return;
        }
        if device.midi
            && self
                .project
                .tracks
                .get(target)
                .is_none_or(|track| track.instrument.is_none())
        {
            self.status = "Choose a MIDI track for this device".into();
            return;
        }
        self.edit();
        self.project.effects.push(device.make(target));
        self.library.remember_asset(AssetKey::Builtin(index));
        self.device_master = target == crate::effects::MASTER;
        if !self.device_master {
            self.track = target;
        }
        self.show_detail(DetailPane::Devices, false);
        self.status = format!("Added {}", device.name);
    }

    pub(crate) fn toggle_plugin_window(&mut self, index: usize) {
        if self.plugin_windows.remove(&index).is_some() {
            return;
        }
        let Some(engine) = &self.engine else {
            self.floating_effect = Some(index);
            return;
        };
        if self.plugin_window_revision != engine.plugin_revision {
            self.plugin_windows.clear();
            self.plugin_gestures.clear();
            self.plugin_window_revision = engine.plugin_revision;
        }
        let Some(plugin) = engine.plugins.get(index).and_then(Option::as_ref) else {
            self.floating_effect = Some(index);
            return;
        };
        // Editor attachment and detachment run on the owning UI thread.
        if !plugin.lock().is_ok_and(|plugin| plugin.has_editor()) {
            self.floating_effect = Some(index);
            return;
        }
        let mut window = vst3_host::PluginWindow::new(plugin.clone());
        match window.open() {
            Ok(()) => {
                self.plugin_windows.insert(index, window);
                #[cfg(windows)]
                if self.native_transport.is_none() {
                    self.native_transport = crate::plugin_transport::NativeTransport::new();
                    if self.native_transport.is_none() {
                        self.status =
                            "Windows could not route transport keys from the plug-in editor".into();
                    }
                }
            }
            Err(error) => {
                self.status = format!("Plug-in window: {error}");
                self.floating_effect = Some(index);
            }
        }
    }

    fn service_plugin_windows(&mut self) {
        let Some(engine) = &self.engine else {
            self.plugin_windows.clear();
            self.plugin_gestures.clear();
            return;
        };
        if engine.plugin_revision != self.plugin_window_revision {
            self.plugin_windows.clear();
            self.plugin_gestures.clear();
            self.plugin_window_revision = engine.plugin_revision;
        }
        let mut edits = Vec::new();
        self.plugin_windows.retain(|&index, window| {
            if let Err(error) = window.service_platform_events() {
                self.status = format!("Plug-in window: {error}");
            }
            if let Some(Some(plugin)) = engine.plugins.get(index)
                && let Ok(mut plugin) = plugin.try_lock()
            {
                let _ = plugin.service_host_requests();
                edits.extend(
                    plugin
                        .take_parameter_edits()
                        .into_iter()
                        .map(|edit| (index, edit)),
                );
            }
            window.is_open()
        });
        use vst3_host::plugin::ParameterEditKind;
        for (index, edit) in edits {
            match edit.kind {
                ParameterEditKind::BeginGesture => {
                    self.plugin_gestures.insert((index, edit.id));
                }
                ParameterEditKind::EndGesture => {
                    self.plugin_gestures.remove(&(index, edit.id));
                }
                ParameterEditKind::ValueChange => {
                    let Some(value) = edit.value.filter(|value| value.is_finite()) else {
                        continue;
                    };
                    let value = value.clamp(0.0, 1.0);
                    if let Some(parameter) = self.project.effects.get(index).and_then(|effect| {
                        effect
                            .controls
                            .iter()
                            .position(|control| control.id == edit.id && control.value != value)
                    }) {
                        self.gesture();
                        self.project.effects[index].controls[parameter].value = value;
                    }
                }
            }
        }
        self.plugin_gestures
            .retain(|(index, _)| self.plugin_windows.contains_key(index));
    }

    pub(crate) fn browse_effect(&mut self, target: usize, bundle: bool) {
        let dialog = rfd::FileDialog::new();
        let selected = if bundle {
            dialog.pick_folder()
        } else {
            dialog.add_filter("VST3 plug-in", &["vst3"]).pick_file()
        };
        if let Some(path) = selected {
            self.add_effect(path, target);
        }
    }

    pub(crate) fn insert_asset(
        &mut self,
        key: AssetKey,
        at: Option<Point>,
        session: Option<(usize, usize)>,
    ) {
        let revision = self.revision;
        self.load_asset(key.clone(), at, session);
        if self.revision != revision {
            self.library.remember_asset(key);
        }
    }

    fn load_asset(&mut self, key: AssetKey, at: Option<Point>, session: Option<(usize, usize)>) {
        let target = at
            .map(|p| p.track)
            .or(session.map(|(t, _)| t))
            .unwrap_or(self.track);
        if key.is_plugin() || matches!(key, AssetKey::Builtin(_)) {
            let effect_target = if at.is_none() && session.is_none() && self.device_master {
                crate::effects::MASTER
            } else {
                target
            };
            match key {
                AssetKey::Plugin(path) => self.add_effect(path, effect_target),
                AssetKey::PluginClass(path, uid) => {
                    self.add_plugin_class(path, Some(uid), effect_target)
                }
                AssetKey::Builtin(index) => self.add_builtin(index, effect_target),
                _ => unreachable!(),
            }
            return;
        }
        if let AssetKey::Instrument(i) = key {
            let Some(instrument) = browser::instrument(i) else {
                return;
            };
            if (at.is_some() || session.is_some())
                && self
                    .project
                    .tracks
                    .get(target)
                    .is_some_and(|t| t.instrument.is_some())
            {
                if self.project.tracks[target].instrument != Some(instrument) {
                    self.edit();
                    self.project.tracks[target].instrument = Some(instrument);
                }
                self.track = target;
            } else {
                self.add_track(Some(instrument));
            }
            return;
        }
        if (self.view == View::Arrangement || at.is_some())
            && let AssetKey::File(path) = key
        {
            self.import_arrangement_drop(
                vec![path],
                at.or(Some(Point {
                    track: target,
                    beat: self.arrange.cursor.beat,
                })),
            );
            return;
        }
        let clip = if let AssetKey::File(path) = &key {
            self.load_wav(path)
        } else {
            self.find_embedded(&key)
        };
        let Some(clip) = clip else {
            return;
        };
        let wants_session = self.view == View::Session && at.is_none();
        let existing = self
            .project
            .tracks
            .get(target)
            .filter(|track| {
                track.instrument.is_none()
                    && (!wants_session
                        || session.is_some()
                        || track.slots.iter().any(Option::is_none))
            })
            .map(|_| target);
        if existing.is_none() && self.project.tracks.len() == MAX_TRACKS {
            self.status = "No room for an audio track".into();
            return;
        }
        let start = at.map_or(self.arrange.cursor.beat, |p| p.beat);
        if !wants_session && start + clip.beats > MAX_BEAT {
            self.status = "Clip does not fit at this timeline position".into();
            return;
        }
        self.edit();
        let track = existing.unwrap_or_else(|| {
            let t = self.project.tracks.len();
            self.project.tracks.push(project::Track::new(
                format!("Audio {}", t + 1),
                t,
                None,
                self.project.scenes.len(),
            ));
            t
        });
        if wants_session {
            let slot = session
                .map(|(_, slot)| slot)
                .filter(|&slot| slot < self.project.scenes.len())
                .or_else(|| {
                    self.project.tracks[track]
                        .slots
                        .iter()
                        .position(Option::is_none)
                })
                .unwrap_or(0);
            self.project.tracks[track].slots[slot] = Some(clip);
            self.select(Selection::Slot(track, slot));
        } else {
            self.insert_region(track, start, clip);
            self.arrange.reveal_track = Some(track);
        }
        self.status = "Added from Library".into();
    }

    fn choose_wav() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("WAV audio", &["wav"])
            .pick_file()
    }

    pub fn import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Audio and MIDI", &["wav", "mid", "midi"])
            .pick_file()
        {
            self.import_path(path);
        }
    }

    fn import_midi(&mut self, path: &std::path::Path, at: Option<Point>) {
        let clips = match crate::midi_file::read(path) {
            Ok(clips) => clips,
            Err(err) => {
                self.status = format!("MIDI import failed · {err}");
                return;
            }
        };
        let point = at.unwrap_or(self.arrange.cursor);
        let selected_track = if at.is_some() {
            point.track
        } else {
            self.track
        };
        let one_track = clips.len() == 1
            && (at.is_some() || !self.device_master)
            && self
                .project
                .tracks
                .get(selected_track)
                .is_some_and(|track| {
                    track.instrument.is_some()
                        && (self.view == View::Arrangement
                            || track.slots.iter().any(Option::is_none))
                });
        if self.project.tracks.len() + clips.len() - usize::from(one_track) > MAX_TRACKS {
            self.status = "MIDI import needs more free tracks".into();
            return;
        }
        if self.view == View::Arrangement
            && clips
                .iter()
                .any(|(clip, _)| point.beat + clip.beats > MAX_BEAT)
        {
            self.status = "MIDI file does not fit at this position".into();
            return;
        }
        let count = clips.len();
        self.edit();
        for (clip, instrument) in clips {
            let track = if one_track {
                selected_track
            } else {
                let index = self.project.tracks.len();
                self.project.tracks.push(project::Track::new(
                    clip.name.clone(),
                    index,
                    Some(instrument),
                    self.project.scenes.len(),
                ));
                index
            };
            if self.view == View::Session {
                if let Some(slot) = self.project.tracks[track]
                    .slots
                    .iter()
                    .position(Option::is_none)
                {
                    self.project.tracks[track].slots[slot] = Some(clip);
                    self.select(Selection::Slot(track, slot));
                }
            } else {
                self.insert_region(track, point.beat, clip);
            }
        }
        self.status = format!(
            "Imported {count} MIDI clip{}",
            if count == 1 { "" } else { "s" }
        );
    }

    pub(crate) fn export_selected_midi(&mut self) {
        if let Some(selection) = self.selection {
            self.export_midi(selection);
        } else {
            self.status = "Select a MIDI clip to export".into();
        }
    }

    pub(crate) fn export_midi(&mut self, selection: Selection) {
        let Some(clip) = self
            .clip(selection)
            .filter(|clip| matches!(clip.source, Source::Midi(_)))
        else {
            self.status = "Select a MIDI clip to export".into();
            return;
        };
        let name: String = clip
            .name
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("MIDI file", &["mid"])
            .set_file_name(format!("{name}.mid"))
            .save_file()
        else {
            return;
        };
        let drums = self.project.tracks[selection.track()].instrument == Some(Instrument::Drums);
        self.status = match crate::midi_file::write(&path, clip, self.project.tempo, drums) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(err) => format!("MIDI export failed · {err}"),
        };
    }

    fn load_wav(&mut self, path: &std::path::Path) -> Option<Clip> {
        match project::wav(path, self.project.tempo) {
            Ok(clip) => Some(clip),
            Err(error) => {
                self.status = format!("Import failed · {error}");
                None
            }
        }
    }

    pub fn import_path(&mut self, path: PathBuf) {
        if crate::midi_file::is_midi(&path) {
            self.import_midi(&path, None);
            return;
        }
        let Some(clip) = self.load_wav(&path) else {
            return;
        };
        let existing = self
            .project
            .tracks
            .get(self.track)
            .filter(|track| {
                track.instrument.is_none()
                    && (self.view == View::Arrangement || track.slots.iter().any(Option::is_none))
            })
            .map(|_| self.track);
        if existing.is_none() && self.project.tracks.len() >= MAX_TRACKS {
            self.status = "Track limit reached or no free audio slot".into();
            return;
        }
        self.edit();
        let track = existing.unwrap_or_else(|| {
            let index = self.project.tracks.len();
            self.project.tracks.push(project::Track::new(
                format!("Audio {}", index + 1),
                index,
                None,
                self.project.scenes.len(),
            ));
            index
        });
        if self.view == View::Session {
            let slot = self.project.tracks[track]
                .slots
                .iter()
                .position(Option::is_none)
                .unwrap();
            self.place_audio(Selection::Slot(track, slot), 0.0, clip);
        } else {
            let start = self.arrange.cursor.beat;
            self.place_audio(Selection::Region(track, 0), start, clip);
        }
    }

    pub fn import_arrangement_drop(&mut self, files: Vec<PathBuf>, at: Option<Point>) {
        let (midi, files): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|path| crate::midi_file::is_midi(path));
        for path in midi {
            self.import_midi(&path, at);
        }
        if files.is_empty() {
            return;
        }
        let point = at.unwrap_or(self.arrange.cursor);
        let existing = self
            .project
            .tracks
            .get(point.track)
            .filter(|t| t.instrument.is_none())
            .map(|_| point.track);
        if existing.is_none() && self.project.tracks.len() == MAX_TRACKS {
            self.status = "No room for an audio track".into();
            return;
        }
        let mut clips = Vec::new();
        let mut end = point.beat;
        let mut skipped = 0;
        for file in files {
            if let Some(clip) = self.load_wav(&file) {
                if end + clip.beats > MAX_BEAT {
                    skipped += 1;
                    continue;
                }
                end += clip.beats;
                clips.push(clip);
            } else {
                skipped += 1;
            }
        }
        if clips.is_empty() {
            if skipped > 0 && self.status.is_empty() {
                self.status = "No WAV files fit at the drop position".into();
            }
            return;
        }
        self.edit();
        let track = existing.unwrap_or_else(|| {
            let track = self.project.tracks.len();
            self.project.tracks.push(project::Track::new(
                format!("Audio {}", track + 1),
                track,
                None,
                self.project.scenes.len(),
            ));
            track
        });
        let mut beat = point.beat;
        let count = clips.len();
        for clip in clips {
            let end = beat + clip.beats;
            self.insert_region(track, beat, clip);
            beat = end;
        }
        self.status = if skipped == 0 {
            format!("Imported {count} WAV file(s)")
        } else {
            format!("Imported {count} WAV file(s) · {skipped} skipped")
        };
    }

    fn place_audio(&mut self, target: Selection, start: f64, clip: Clip) {
        match target {
            Selection::Region(track, _) => {
                self.insert_region(track, start.min(MAX_BEAT - clip.beats).max(0.0), clip);
                self.status = "WAV imported to Arrangement".into();
            }
            Selection::Slot(track, slot) => {
                self.project.tracks[track].slots[slot] = Some(clip);
                self.select(target);
                self.status = "WAV imported to Session".into();
            }
        }
    }

    pub fn insert_region(&mut self, track: usize, start: f64, clip: Clip) {
        let index = arranger::overwrite(
            &mut self.project.tracks[track],
            Region { start, clip },
            self.project.tempo,
        );
        self.select(Selection::Region(track, index));
    }

    pub fn add_track(&mut self, instrument: Option<Instrument>) {
        let index = self.project.tracks.len();
        if index == MAX_TRACKS {
            self.status = "Track limit reached".into();
            return;
        }
        self.edit();
        let name = match instrument {
            Some(i) => format!("{i:?} {}", index + 1),
            None => format!("Audio {}", index + 1),
        };
        self.project.tracks.push(project::Track::new(
            name,
            index,
            instrument,
            self.project.scenes.len(),
        ));
        self.track = index;
        self.selection = None;
    }

    pub fn remove_track(&mut self, index: usize) {
        self.finish_recording();
        self.edit();
        self.project.bounces.retain_mut(|origin| {
            if origin.source == index || origin.rendered == index {
                return false;
            }
            origin.source -= usize::from(origin.source > index);
            origin.rendered -= usize::from(origin.rendered > index);
            true
        });
        self.project.effects.retain(|effect| effect.target != index);
        for effect in &mut self.project.effects {
            crate::matrix::track_removed(effect, index);
            if effect.target > index && effect.target < crate::effects::MASTER {
                effect.target -= 1;
            }
        }
        self.floating_effect = None;
        self.plugin_windows.clear();
        self.plugin_gestures.clear();
        self.stop_input_monitor();
        self.armed_input = self.armed_input.and_then(|track| {
            if track == index {
                None
            } else {
                Some(track - usize::from(track > index))
            }
        });
        if index < self.project.inputs.len() {
            self.project.inputs.remove(index);
        }
        self.project.tracks.remove(index);
        if index < self.project.automation.len() {
            let has_master_lane = self.project.automation.len() > MAX_TRACKS;
            self.project.automation.remove(index);
            if has_master_lane {
                self.project
                    .automation
                    .insert(MAX_TRACKS - 1, Default::default());
            }
        }
        if index < self.arrange.parameters.len() {
            self.arrange.parameters.remove(index);
        }
        if index < self.arrange.heights.len() {
            self.arrange.heights.remove(index);
        }
        self.arrange.range = None;
        self.arrange.cursor.track = self
            .arrange
            .cursor
            .track
            .min(self.project.tracks.len().saturating_sub(1));
        self.selection = None;
        self.fix_selection();
        self.command(Command::Arrangement);
    }

    pub fn add_scene(&mut self) {
        if self.project.scenes.len() >= MAX_SCENES {
            self.status = "Scene limit reached".into();
            return;
        }
        self.edit();
        self.project
            .scenes
            .push(format!("Scene {}", self.project.scenes.len() + 1));
        for track in &mut self.project.tracks {
            track.slots.push(None);
        }
    }

    pub fn create_clip(&mut self, selection: Selection, start: f64) {
        let track = selection.track();
        if self.project.tracks[track].instrument.is_none() {
            if let Some(path) = Self::choose_wav()
                && let Some(clip) = self.load_wav(&path)
            {
                self.edit();
                self.place_audio(selection, start, clip);
                self.show_detail(DetailPane::Clip, false);
            }
            return;
        }
        self.edit();
        let clip = Clip::new("MIDI Clip".into(), 4.0, Source::Midi(Vec::new()));
        match selection {
            Selection::Region(..) => self.insert_region(track, start.min(MAX_BEAT - 4.0), clip),
            Selection::Slot(t, s) => {
                self.project.tracks[t].slots[s] = Some(clip);
                self.select(selection);
            }
        }
        self.show_detail(DetailPane::Clip, false);
    }

    pub fn delete_clip(&mut self) {
        let Some(selection) = self.selection else {
            return;
        };
        if self.clip(selection).is_none() {
            return;
        }
        self.edit();
        match selection {
            Selection::Region(t, r) => {
                self.project.tracks[t].regions.remove(r);
            }
            Selection::Slot(t, s) => {
                self.project.tracks[t].slots[s] = None;
            }
        }
        self.selection = None;
    }

    pub fn duplicate_clip(&mut self) {
        let Some(selection) = self.selection else {
            return;
        };
        let Some(clip) = self.clip(selection).cloned() else {
            return;
        };
        match selection {
            Selection::Region(t, r) => {
                let start = self.project.tracks[t].regions[r].start + clip.beats;
                if start + clip.beats > MAX_BEAT {
                    return;
                }
                if self.project.tracks[t]
                    .regions
                    .iter()
                    .any(|region| region.start == start)
                {
                    self.status = "A clip already starts at the duplicate position".into();
                    return;
                }
                self.edit();
                self.insert_region(t, start, clip);
            }
            Selection::Slot(t, s) => {
                let slots = &self.project.tracks[t].slots;
                let next = (s + 1..slots.len())
                    .chain(0..s)
                    .find(|&n| slots[n].is_none());
                if let Some(next) = next {
                    self.edit();
                    self.project.tracks[t].slots[next] = Some(clip);
                    self.select(Selection::Slot(t, next));
                } else {
                    self.status = "Add a scene to duplicate this clip".into();
                }
            }
        }
    }

    pub fn transfer(&mut self, selection: Selection) {
        let Some(clip) = self.clip(selection).cloned() else {
            return;
        };
        let t = selection.track();
        match selection {
            Selection::Region(..) => {
                let Some(slot) = self.project.tracks[t]
                    .slots
                    .iter()
                    .position(Option::is_none)
                else {
                    self.status = "Add a scene to make room for this clip".into();
                    return;
                };
                self.edit();
                self.project.tracks[t].slots[slot] = Some(clip);
                self.status = format!("Copied to {}", self.project.scenes[slot]);
            }
            Selection::Slot(..) => {
                let start = (self.beat().floor() / 4.0).floor() * 4.0;
                if start + clip.beats > MAX_BEAT {
                    return;
                }
                if self.project.tracks[t]
                    .regions
                    .iter()
                    .any(|r| r.start == start)
                {
                    self.status = "A clip already starts at the arrangement playhead bar".into();
                    return;
                }
                self.edit();
                self.insert_region(t, start, clip);
                self.view = View::Arrangement;
                self.command(Command::Arrangement);
            }
        }
    }

    pub fn reconnect(&mut self) {
        self.finish_recording();
        self.stop_input_monitor();
        self.engine = None;
        match Engine::with_output(&self.project, &self.audio_output) {
            Ok(engine) => {
                self.status.clear();
                self.engine = Some(engine);
                self.commands.clear();
                self.command(Command::LaunchQuantization(self.launch_quantization));
            }
            Err(error) => self.status = format!("Audio unavailable · {error}"),
        }
    }

    pub(crate) fn change_output(&mut self, requested: OutputSettings) {
        if self.is_recording() {
            return;
        }
        match Engine::with_output(&self.project, &requested) {
            Ok(engine) => {
                let position = self.beat();
                let playing = self.playing();
                let monitoring = self.monitoring_track();
                self.stop_input_monitor();
                self.plugin_windows.clear();
                self.engine = Some(engine);
                self.commands.clear();
                self.command(Command::LaunchQuantization(self.launch_quantization));
                self.command(Command::Seek(position));
                if playing {
                    self.command(Command::Play);
                }
                browser::save_workspace_value(
                    "audio-output",
                    requested.device.as_deref().unwrap_or(""),
                );
                browser::save_workspace_value(
                    "audio-rate",
                    &requested.rate.map(|v| v.to_string()).unwrap_or_default(),
                );
                browser::save_workspace_value(
                    "audio-buffer",
                    &requested.buffer.map(|v| v.to_string()).unwrap_or_default(),
                );
                self.audio_output = requested;
                self.status = "Audio output changed".into();
                if let Some(track) = monitoring {
                    self.toggle_input_monitor(track);
                }
            }
            Err(err) => self.status = format!("Could not change audio output · {err}"),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub(crate) fn change_default_input(&mut self, default: Option<String>) {
        if self.is_recording() || default == self.default_input {
            return;
        }
        let restart = self
            .monitoring_track()
            .filter(|&track| self.project.input_route(track).device.is_none());
        self.default_input = default;
        browser::save_workspace_value(
            "default-audio-input",
            self.default_input.as_deref().unwrap_or(""),
        );
        if let Some(track) = restart {
            self.stop_input_monitor();
            self.toggle_input_monitor(track);
        }
    }

    pub(crate) fn is_input_track(&self, track: usize) -> bool {
        self.project
            .tracks
            .get(track)
            .is_some_and(|t| t.instrument.is_none())
    }

    pub(crate) fn arm_input(&mut self, track: usize) {
        if self.is_input_track(track) && !self.is_recording() {
            self.armed_input = if self.armed_input == Some(track) {
                None
            } else {
                Some(track)
            };
        }
    }

    pub(crate) fn set_input(&mut self, track: usize, route: InputRoute) {
        if self.is_recording()
            || !self.is_input_track(track)
            || self.project.input_route(track) == route
        {
            return;
        }
        if self.monitoring_track() == Some(track) {
            self.stop_input_monitor();
        }
        self.edit();
        self.project.set_input_route(track, route);
    }

    pub(crate) fn monitoring_track(&self) -> Option<usize> {
        self.input_monitor
            .as_ref()
            .map(|(track, _)| *track)
            .or_else(|| {
                self.recording
                    .as_ref()
                    .filter(|take| take.monitoring)
                    .map(|take| take.track)
            })
    }

    pub(crate) fn input_peak(&self, track: usize) -> f32 {
        self.recording
            .as_ref()
            .filter(|take| take.track == track)
            .map(|take| take.input.peak())
            .or_else(|| {
                self.input_monitor
                    .as_ref()
                    .filter(|(t, _)| *t == track)
                    .map(|(_, input)| input.peak())
            })
            .unwrap_or(0.0)
    }

    fn stop_input_monitor(&mut self) {
        if self.input_monitor.take().is_some()
            && let Some(engine) = &mut self.engine
        {
            engine.monitor(None);
        }
    }

    fn open_input(
        &mut self,
        track: usize,
        record: bool,
        monitor: bool,
    ) -> Result<InputTake, project::AnyError> {
        let mut route = self.project.input_route(track);
        if route.device.is_none() {
            route.device.clone_from(&self.default_input);
        }
        if monitor {
            let engine = self
                .engine
                .as_mut()
                .ok_or("Connect an output to monitor audio")?;
            let (tx, rx) = rtrb::RingBuffer::new(4096);
            let input = InputTake::start(&route, record, Some(tx))?;
            if !engine.monitor(Some(MonitorFeed::new(track, input.rate, rx))) {
                return Err("Output is busy".into());
            }
            Ok(input)
        } else {
            InputTake::start(&route, record, None)
        }
    }

    pub(crate) fn toggle_input_monitor(&mut self, track: usize) {
        if !self.is_input_track(track) || self.is_recording() {
            return;
        }
        let stop = self.monitoring_track() == Some(track);
        self.stop_input_monitor();
        if stop {
            return;
        }
        match self.open_input(track, false, true) {
            Ok(input) => {
                self.input_monitor = Some((track, input));
                self.status = "Input monitoring on".into();
            }
            Err(error) => self.status = format!("Input monitor · {error}"),
        }
    }

    pub fn toggle_recording(&mut self) {
        if let Some(proposal) = &mut self.assistant.proposal {
            proposal.preview.stop();
        }
        if self.is_recording() {
            self.finish_recording();
            return;
        }
        if self
            .engine
            .as_ref()
            .is_none_or(|engine| engine.meter.failed())
        {
            self.status = "Connect an audio output before recording".into();
            return;
        }
        let track = self
            .armed_input
            .filter(|&track| self.is_input_track(track))
            .unwrap_or(self.track);
        if !self.is_input_track(track) {
            self.status = "Select or arm an audio track to record".into();
            return;
        }
        let monitoring = self.monitoring_track() == Some(track);
        self.stop_input_monitor();
        match self.open_input(track, true, monitoring) {
            Ok(input) => {
                self.view = View::Arrangement;
                self.command(Command::Arrangement);
                let start = if self.playing() {
                    self.beat()
                } else {
                    self.arrange.cursor.beat
                };
                if !self.playing() {
                    self.command(Command::Seek(start));
                }
                self.command(Command::Record(true));
                self.track = track;
                self.recording = Some(Recording {
                    input,
                    track,
                    start,
                    tempo: self.project.tempo,
                    monitoring,
                });
                self.status = format!("Recording {}…", self.project.tracks[track].name);
            }
            Err(error) => self.status = format!("Input unavailable · {error}"),
        }
    }

    fn finish_recording(&mut self) {
        let Some(take) = self.recording.take() else {
            return;
        };
        self.command(Command::Record(false));
        if take.monitoring
            && let Some(engine) = &mut self.engine
        {
            engine.monitor(None);
        }
        let rate = take.input.rate;
        let interrupted = take.input.interrupted();
        let mut frames = take.input.stop();
        if take.monitoring
            && !interrupted
            && let Ok(input) = self.open_input(take.track, false, true)
        {
            self.input_monitor = Some((take.track, input));
        }

        let frames_per_beat = f64::from(rate) * 60.0 / take.tempo;
        frames.truncate(
            (((MAX_BEAT - take.start) * frames_per_beat).floor() as usize).min(16_000_000),
        );
        let beats = frames.len() as f64 / frames_per_beat;
        if beats < 0.00001 {
            self.status = "No audio captured".into();
            return;
        }
        for frame in &mut frames {
            for sample in frame {
                *sample = if sample.is_finite() {
                    sample.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
        }
        self.edit();
        let name = format!("{} Take", self.project.tracks[take.track].name);
        let clip = Clip::new(
            name,
            beats,
            Source::Audio {
                frames: Arc::new(frames),
                rate,
            },
        );
        self.insert_region(take.track, take.start, clip);
        self.status = if interrupted {
            "Input interrupted · partial take kept".into()
        } else {
            "Take added to Arrangement".into()
        };
    }

    fn poll_recording(&mut self) {
        if self
            .input_monitor
            .as_ref()
            .is_some_and(|(_, take)| take.interrupted())
        {
            self.stop_input_monitor();
            self.status = "Audio input disconnected".into();
        }
        if let Some(take) = &mut self.recording {
            take.input.drain();
            let limit =
                ((MAX_BEAT - take.start) * f64::from(take.input.rate) * 60.0 / take.tempo) as usize;
            if take.input.interrupted() || take.input.frames.len() >= limit.min(16_000_000) {
                take.input.frames.truncate(limit.min(16_000_000));
                self.finish_recording();
            }
        }
    }

    pub(crate) fn load_reference(&mut self, path: &std::path::Path, start: f64) -> Option<f64> {
        match project::wav(path, self.project.tempo) {
            Ok(clip) => self.insert_reference_clip(clip, start),
            Err(error) => {
                self.status = format!("Reference import failed · {error}");
                None
            }
        }
    }

    pub(crate) fn insert_reference_clip(&mut self, clip: Clip, start: f64) -> Option<f64> {
        let offset_seconds = clip.offset;
        let duration = clip.beats * clip.source_unit(self.project.tempo);
        let Source::Audio { frames, rate } = clip.source else {
            return None;
        };
        let offset = (offset_seconds * f64::from(rate)).round() as usize;
        let through = ((offset_seconds + duration) * f64::from(rate)).round() as usize;
        let length = through.min(frames.len()).saturating_sub(offset);
        if length == 0 || frames.iter().flatten().any(|sample| !sample.is_finite()) {
            self.status = "The reference must contain playable WAV audio".into();
            return None;
        }
        self.place_reference(project::ReferenceAudio {
            name: clip.name,
            start,
            frames,
            rate,
            offset,
            length,
        })
    }

    pub(crate) fn place_reference(&mut self, mut clip: project::ReferenceAudio) -> Option<f64> {
        if self.project.reference.clips.len() >= 256 {
            self.status = "Reference clip limit reached".into();
            return None;
        }
        clip.start = clip.start.clamp(0.0, MAX_BEAT - project::MIN_BEATS);
        let end = clip.end(self.project.tempo);
        self.edit();
        self.reference_selected = Some(self.project.reference.clips.len());
        self.project.reference.clips.push(clip);
        self.reference_visible = true;
        self.reference_focused = true;
        Some(end)
    }

    pub(crate) fn reference_edit(&mut self, ctx: &Context, key: Key) {
        let selected = self
            .reference_selected
            .filter(|&i| i < self.project.reference.clips.len());
        let beat = self.arrange.cursor.beat;
        if key == Key::V {
            if let Some(mut clip) = self.reference_clipboard.clone() {
                clip.start = beat;
                self.place_reference(clip);
            }
            return;
        }
        let Some(index) = selected else {
            return;
        };
        let clip = self.project.reference.clips[index].clone();
        match key {
            Key::C | Key::X => {
                self.reference_clipboard = Some(clip);
                ctx.copy_text("Nouregen reference clip".into());
                if key == Key::X {
                    self.reference_edit(ctx, Key::Delete);
                }
            }
            Key::Delete | Key::Backspace => {
                self.edit();
                self.project.reference.clips.remove(index);
                self.reference_selected = None;
                if self.project.reference.clips.is_empty() {
                    self.reference_b = false;
                }
            }
            Key::D => {
                let mut next = clip;
                next.start = next.end(self.project.tempo);
                self.place_reference(next);
            }
            Key::E if self.project.reference.clips.len() < 256 => {
                let split = clip.frame_at_beat(beat, self.project.tempo);
                if split > 0 && split < clip.length {
                    let start = clip.start
                        + split as f64 / f64::from(clip.rate) * self.project.tempo / 60.0;
                    self.edit();
                    self.project.reference.clips[index].length = split;
                    self.project.reference.clips.insert(
                        index + 1,
                        project::ReferenceAudio {
                            start,
                            offset: clip.offset + split,
                            length: clip.length - split,
                            ..clip
                        },
                    );
                    self.reference_selected = Some(index + 1);
                }
            }
            _ => {}
        }
    }

    fn flush_audio(&mut self) {
        let draft = match self.arrange.preview {
            Some(arranger::Preview::Fade(track, index, edit)) if self.playing() => {
                Some((track, index, edit))
            }
            _ => None,
        };
        let Some(engine) = &mut self.engine else {
            return;
        };
        let attenuation = self.monitor_trim
            + if self.monitor_dim {
                self.monitor_dim_db
            } else {
                0.0
            };
        engine.meter.set_monitor_output(engine::MonitorOutput {
            gain: 10.0_f32.powf(attenuation / 20.0),
            mono: self.monitor_mono,
            reference: self.reference_b && !self.project.reference.clips.is_empty(),
        });
        engine.collect();
        if self.sync || self.audio_fade_draft != draft {
            let ok = if let Some((track, index, edit)) = draft {
                let mut project = self.project.clone();
                if let Some(clip) = project
                    .tracks
                    .get_mut(track)
                    .and_then(|track| track.regions.get_mut(index))
                    .map(|region| &mut region.clip)
                {
                    edit.apply(clip);
                }
                engine.update(&project)
            } else {
                engine.update(&self.project)
            };
            if !ok {
                return;
            }
            self.audio_fade_draft = draft;
            self.sync = false;
        }
        while let Some(command) = self.commands.front().copied() {
            if !engine.send(command) {
                break;
            }
            self.commands.pop_front();
        }
    }

    pub(crate) fn run_transport_key(&mut self, key: TransportKey) {
        match key {
            TransportKey::Toggle if self.playing() || self.is_recording() => {
                self.command(Command::Stop)
            }
            TransportKey::Toggle => self.transport_play(Modifiers::NONE),
            TransportKey::Resume => self.transport_play(Modifiers::SHIFT),
            TransportKey::Retrigger => self.transport_play(Modifiers::CTRL),
            TransportKey::SetCursor if self.view == View::Arrangement => self.arrange_select(
                Point {
                    track: self.track,
                    beat: self.beat(),
                },
                false,
            ),
            TransportKey::SetCursor => {}
            TransportKey::Arm => self.arm_input(self.track),
            TransportKey::Record => self.toggle_recording(),
            TransportKey::ReturnToArrangement => self.command(Command::Arrangement),
        }
    }

    pub(crate) fn transport_shortcuts(&mut self, ctx: &Context) {
        let typing = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        if typing {
            return;
        }
        let mut keys = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } = event
                else {
                    return true;
                };
                let exact = |pattern| modifiers.matches_exact(pattern);
                let command = match key {
                    Key::Space if exact(Modifiers::NONE) => TransportKey::Toggle,
                    Key::Space if exact(Modifiers::SHIFT) => TransportKey::Resume,
                    Key::Space
                        if exact(Modifiers::CTRL)
                            || cfg!(target_os = "macos") && exact(Modifiers::ALT) =>
                    {
                        TransportKey::Retrigger
                    }
                    Key::Space if exact(Modifiers::COMMAND | Modifiers::SHIFT) => {
                        TransportKey::SetCursor
                    }
                    Key::F9 if exact(Modifiers::NONE) => TransportKey::Record,
                    Key::F9 if exact(Modifiers::SHIFT) => TransportKey::Arm,
                    Key::F10 if exact(Modifiers::NONE) => TransportKey::ReturnToArrangement,
                    _ => return true,
                };
                if !repeat {
                    keys.push(command);
                }
                false
            });
        });
        for key in keys {
            self.run_transport_key(key);
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.audio_export.is_some()
            || self.arrange.silence.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let file_shortcut = |modifiers, key| {
            ctx.input_mut(|input| {
                input.modifiers.matches_exact(modifiers) && input.consume_key(modifiers, key)
            })
        };
        if file_shortcut(Modifiers::COMMAND | Modifiers::SHIFT, Key::R) {
            self.export();
            return;
        }
        if file_shortcut(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(true);
            return;
        }
        if file_shortcut(Modifiers::COMMAND, Key::S) {
            self.save(false);
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Comma)) {
            if self.preferences.is_some() {
                self.preferences = None;
            } else {
                self.open_preferences();
            }
            return;
        }
        if self.preferences.is_some() {
            if file_shortcut(Modifiers::NONE, Key::Escape) {
                self.preferences = None;
            }
            return;
        }
        if ctx.input_mut(|i| {
            i.modifiers.matches_exact(Modifiers::COMMAND)
                && i.consume_key(Modifiers::COMMAND, Key::F)
        }) {
            self.browser = true;
            self.library.search_focus = true;
            return;
        }
        self.transport_shortcuts(ctx);
        if ctx.input_mut(|input| {
            let mut toggle = false;
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key: Key::L,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                    && modifiers.matches_exact(Modifiers::COMMAND | Modifiers::ALT)
                {
                    toggle |= !repeat;
                    return false;
                }
                true
            });
            toggle
        }) {
            self.toggle_detail_workspace();
            return;
        }
        let text_editing = ctx
            .memory(|m| m.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        if self.view == View::Arrangement
            && self.reference_visible
            && self.reference_focused
            && !text_editing
        {
            let action = ctx.input_mut(|input| {
                let mut action = None;
                input.events.retain(|event| {
                    let hit = match event {
                        egui::Event::Copy => Some(Key::C),
                        egui::Event::Cut => Some(Key::X),
                        egui::Event::Paste(text) if text == "Nouregen reference clip" => {
                            Some(Key::V)
                        }
                        egui::Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } if (modifiers.matches_exact(Modifiers::COMMAND)
                            && [Key::C, Key::X, Key::V, Key::D, Key::E].contains(key))
                            || (modifiers.matches_exact(Modifiers::NONE)
                                && [Key::Delete, Key::Backspace].contains(key)) =>
                        {
                            Some(*key)
                        }
                        _ => None,
                    };
                    if hit.is_some() {
                        action = hit;
                    }
                    hit.is_none()
                });
                action
            });
            if let Some(action) = action {
                self.reference_edit(ctx, action);
                return;
            }
        }
        if self.custom_controls_window.is_none()
            && ctx.input_mut(|input| {
                let mut toggle = false;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                        && ((*key == Key::F12 && modifiers.matches_exact(Modifiers::NONE))
                            || (!text_editing
                                && *key == Key::Tab
                                && modifiers.matches_exact(Modifiers::SHIFT)))
                    {
                        toggle |= !repeat;
                        return false;
                    }
                    true
                });
                toggle
            })
        {
            self.cycle_detail();
            return;
        }
        if !text_editing
            && self.custom_controls_window.is_none()
            && ctx.input_mut(|input| {
                let fresh = input.events.iter().any(|event| {
                    matches!(event,
                    egui::Event::Key { key: Key::Tab, pressed: true, repeat: false, modifiers, .. }
                    if modifiers.matches_exact(Modifiers::NONE))
                });
                input.consume_key(Modifiers::NONE, Key::Tab) && fresh
            })
        {
            self.cycle_view();
        }
        if ctx.wants_keyboard_input() && !self.arrange.drag.is_some_and(|drag| drag.active) {
            return;
        }
        let key = |modifier, key| {
            ctx.input_mut(|input| {
                input.modifiers.matches_exact(modifier) && input.consume_key(modifier, key)
            })
        };
        if key(Modifiers::NONE, Key::F11) {
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        if key(Modifiers::NONE, Key::O) {
            self.edit();
            self.project.click = !self.project.click;
        }
        if !self.device_master && self.track < self.project.tracks.len() {
            let toggle = ctx.input_mut(|input| {
                let mut key = None;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key: pressed @ (Key::M | Key::S),
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                        && modifiers.matches_exact(Modifiers::NONE)
                    {
                        if !repeat {
                            key = Some(*pressed);
                        }
                        return false;
                    }
                    true
                });
                key
            });
            if let Some(key) = toggle {
                self.edit();
                let track = &mut self.project.tracks[self.track];
                if key == Key::S {
                    track.solo = !track.solo;
                } else {
                    track.mute = !track.mute;
                }
            }
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::B) {
            self.browser = !self.browser;
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::A) {
            self.assistant.visible = !self.assistant.visible;
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::G) {
            self.browser = true;
            self.library.show_filters = !self.library.show_filters;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::T) {
            self.add_track(Some(Instrument::Keys));
        }
        if key(Modifiers::COMMAND, Key::T) {
            self.add_track(None);
        }
        for (track, shortcut) in [
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
        ]
        .into_iter()
        .enumerate()
        {
            if key(Modifiers::NONE, shortcut) && track < self.project.tracks.len() {
                self.edit();
                self.project.tracks[track].mute = !self.project.tracks[track].mute;
            }
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::Num3) {
            self.toggle_detail(DetailPane::Clip);
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::Num4) {
            self.toggle_detail(DetailPane::Devices);
        }
        if !self.midi.focused && !crate::view::eq_chart_focused(ctx) {
            if self.view == View::Arrangement {
                self.arrange_keys(ctx);
            } else if key(Modifiers::NONE, Key::Delete) {
                self.delete_clip();
            }
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
            self.undo(true);
        }
        if key(Modifiers::COMMAND, Key::Z) {
            self.undo(false);
        }
        if self.view == View::Session && !self.midi.focused && key(Modifiers::COMMAND, Key::D) {
            self.duplicate_clip();
        }
        if key(Modifiers::COMMAND, Key::N) {
            self.new_project(false);
        }
        if key(Modifiers::COMMAND, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if key(Modifiers::COMMAND, Key::O) {
            self.open();
        }
        if self.midi.focused && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
            self.export_selected_midi();
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::I)
            || self.view == View::Session && key(Modifiers::COMMAND, Key::I)
        {
            self.import();
        }
    }
}

impl eframe::App for Workstation {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.job.as_ref().is_some_and(|job| match job.try_recv() {
            Ok(status) => {
                self.status = status;
                true
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.status = "Export failed".into();
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
        }) {
            self.job = None;
            self.render_job = None;
        }
        self.library.tick();
        self.service_plugin_windows();
        #[cfg(windows)]
        if let Some(transport) = &self.native_transport {
            for key in transport.drain() {
                self.run_transport_key(key);
            }
            if self.plugin_windows.is_empty() {
                self.native_transport = None;
            }
        }
        if let Some(engine) = &mut self.engine {
            if let Some(error) = engine.effect_error.take() {
                self.status = format!("VST3: {error}");
            } else if engine.meter.effect_fault() {
                self.status = "A VST3 effect failed to process; signal passed through".into();
            }
        }
        self.poll_consolidation();
        self.poll_bounce();
        self.background_render(ctx);
        self.poll_recording();
        if ctx.input(|input| input.viewport().close_requested()) {
            self.finish_recording();
            self.stop_input_monitor();
        }
        if ctx.input(|input| input.viewport().close_requested()) && !self.confirm_discard() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if !self.editor
            || ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| self.midi.bounds.is_none_or(|bounds| !bounds.contains(p)))
            })
        {
            self.midi.focused = false;
        }
        #[cfg(windows)]
        self.handle_native_menu(ctx);
        self.shortcuts(ctx);
        if self.view == View::Session {
            let files = ctx.input(|input| input.raw.dropped_files.clone());
            for file in files {
                if let Some(path) = file.path {
                    self.import_path(path);
                }
            }
        }
        self.meter_hold
            .update(self.master_stereo(), ctx.input(|input| input.time));
        if !ctx.input(|input| input.pointer.any_down()) {
            self.poll_assistant();
        }
        self.draw(ctx);
        self.refresh_window_title(ctx);
        if let Some((action, index, other)) = self.effect_mutation.take() {
            if action != 0 {
                self.plugin_windows.clear();
                self.floating_effect = None;
            }
            self.edit();
            match action {
                0 => self.project.effects[index].enabled = !self.project.effects[index].enabled,
                1 => {
                    let effect = &self.project.effects[index];
                    let target = effect.target;
                    let midi = crate::core_library::identify(effect).is_some_and(|d| d.midi);
                    let matrix = crate::core_library::identify(effect)
                        .is_some_and(|d| crate::matrix::kind(d.id).is_some());
                    let first = index.min(other);
                    let mut chain = self.project.effects[first..=index.max(other)]
                        .iter()
                        .enumerate()
                        .filter_map(|(offset, effect)| {
                            (effect.target == target
                                && !crate::channel_strip::is_utility(effect)
                                && crate::core_library::identify(effect).is_some_and(|d| d.midi)
                                    == midi
                                && crate::core_library::identify(effect)
                                    .is_some_and(|d| crate::matrix::kind(d.id).is_some())
                                    == matrix)
                                .then_some(first + offset)
                        })
                        .collect::<Vec<_>>();
                    if index > other {
                        chain.reverse();
                    }
                    for pair in chain.windows(2) {
                        self.project.effects.swap(pair[0], pair[1]);
                    }
                }
                _ => {
                    self.project.effects.remove(index);
                }
            }
        }
        if let Some(index) = self.remove_pending.take() {
            self.remove_track(index);
        }
        if !ctx.input(|input| input.pointer.any_down())
            && !ctx.wants_keyboard_input()
            && self.plugin_gestures.is_empty()
        {
            self.finish_gesture();
        }
        self.flush_audio();
        if self.playing()
            || self.meter_hold.active()
            || !self.plugin_windows.is_empty()
            || self.is_recording()
            || self.input_monitor.is_some()
            || self.job.is_some()
            || self.consolidation.is_some()
            || self.library.busy()
            || !self.commands.is_empty()
            || self.sync && self.engine.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.engine.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

pub fn theme(ctx: &Context) {
    #[cfg(windows)]
    if let Some(windows) = std::env::var_os("WINDIR")
        && let Ok(data) = std::fs::read(PathBuf::from(windows).join("Fonts").join("segoeui.ttf"))
    {
        let mut font = egui::FontDefinitions::default();
        let name = "Nouregen Sans".to_owned();
        font.font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(data)));
        font.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(font);
    }
    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(36, 39, 42);
    visuals.window_fill = Color32::from_rgb(46, 49, 52);
    visuals.extreme_bg_color = Color32::from_rgb(27, 29, 32);
    visuals.selection.bg_fill = Color32::from_rgb(54, 76, 87);
    visuals.override_text_color = Some(Color32::from_rgb(232, 235, 236));
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(68, 72, 75));
        widget.corner_radius = egui::CornerRadius::same(4);
    }
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(47, 51, 55);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(61, 66, 70);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(52, 73, 86);
    style.visuals = visuals;
    for (kind, size) in [
        (egui::TextStyle::Small, 11.0),
        (egui::TextStyle::Body, 13.0),
        (egui::TextStyle::Button, 13.0),
        (egui::TextStyle::Heading, 18.0),
    ] {
        style
            .text_styles
            .insert(kind, egui::FontId::proportional(size));
    }

    style.spacing.item_spacing = egui::vec2(7.0, 5.0);
    style.spacing.button_padding = egui::vec2(7.0, 4.0);
    ctx.set_style(style);
}

#[cfg(test)]
mod detail_key_tests {
    use super::*;

    #[test]
    fn bounce_source_survives_saving_and_restores_the_editable_track() {
        let mut project = Project::demo();
        let source_track = 0;
        let original = project.tracks[source_track].name.clone();
        project.tracks[source_track].regions.truncate(1);
        project.tracks[source_track].slots.fill(None);
        project.tracks[source_track].solo = true;
        let span = arranger::Span {
            anchor: arranger::Point {
                track: source_track,
                beat: 0.0,
            },
            tip: arranger::Point {
                track: source_track,
                beat: project.tracks[source_track].regions[0].clip.beats,
            },
        };
        let options = engine::BounceOptions {
            tail: engine::BounceTail::None,
            ..Default::default()
        };
        let rendered = engine::bounce(
            project.clone(),
            span,
            options,
            engine::RenderPreferences::default(),
            &engine::RenderProgress::default(),
        )
        .unwrap();
        let mut app = Workstation::with_project(project, None, String::new());
        app.insert_bounces(rendered, options);
        assert!(app.project.tracks[0].mute);
        assert!(!app.project.tracks[1].mute);
        assert!(!app.project.tracks[0].solo);
        assert!(app.project.tracks[1].solo);
        assert_eq!(app.project.bounces.len(), 1);
        assert!(app.project.validate());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Bounce.nouregen");
        project::save(&app.project, &path).unwrap();
        let mut reopened =
            Workstation::with_project(project::open(&path).unwrap(), None, String::new());
        reopened.track = 1;
        reopened.restore_bounce();
        assert_eq!(reopened.project.tracks[0].name, original);
        assert!(!reopened.project.tracks[0].mute);
        assert!(reopened.project.tracks[0].solo);
        assert!(reopened.project.tracks[0].instrument.is_some());
        assert!(reopened.project.bounces.is_empty());
        reopened.undo(false);
        assert_eq!(reopened.project.bounces.len(), 1);
    }

    #[test]
    fn reference_clip_edits_keep_source_frames_through_save_and_undo() {
        let ctx = Context::default();
        let mut project = Project::demo();
        project.tempo = 120.0;
        let mut app = Workstation::with_project(project, None, String::new());
        app.place_reference(project::ReferenceAudio {
            name: "Reference".into(),
            start: 0.0,
            frames: Arc::new(vec![[0.75, -0.25]; 16]),
            rate: 4,
            offset: 3,
            length: 10,
        });
        app.arrange.cursor.beat = 1.0;
        app.reference_edit(&ctx, Key::E);
        let clips = &app.project.reference.clips;
        assert_eq!((clips[0].offset, clips[0].length), (3, 2));
        assert_eq!(
            (clips[1].start, clips[1].offset, clips[1].length),
            (1.0, 5, 8)
        );
        app.reference_edit(&ctx, Key::D);
        app.reference_edit(&ctx, Key::Delete);
        assert_eq!(app.project.reference.clips.len(), 2);
        app.undo(false);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Reference edits.nouregen");
        project::save(&app.project, &path).unwrap();
        let reopened = project::open(&path).unwrap();
        let clips = &reopened.reference.clips;
        assert_eq!(clips.len(), 3);
        assert_eq!(
            (clips[2].start, clips[2].offset, clips[2].length),
            (5.0, 5, 8)
        );
        assert!(Arc::ptr_eq(&clips[0].frames, &clips[2].frames));
    }

    #[test]
    fn opening_a_boot_draft_leaves_the_previous_arrangement_recoverable() {
        let previous = Project::demo();
        let mut app = Workstation::with_project(previous.clone(), None, String::new());
        app.path = Some(PathBuf::from("Existing.tandem"));
        app.assistant.switch_mode(crate::assistant::Mode::Boot);
        let mut draft = previous.clone();
        draft.name = "Boot Draft".into();
        draft.set_tempo(124.0);
        app.stage_assistant_completion(
            app.revision,
            Ok(crate::assistant::Completion {
                reply: "Draft ready.".into(),
                project: draft,
                changes: vec!["Built arrangement".into()],
                choices: None,
            }),
        );
        assert_eq!(
            app.path.as_deref(),
            Some(std::path::Path::new("Existing.tandem"))
        );
        assert_eq!(app.project.tempo, previous.tempo);
        app.review_assistant_edits(true);
        assert!(app.path.is_none());
        assert_eq!(app.project.name, "Boot Draft");
        assert_eq!(app.project.tempo, 124.0);
        app.undo(false);
        assert_eq!(app.project.name, previous.name);
        assert_eq!(app.project.tempo, previous.tempo);
    }

    #[test]
    fn assistant_proposals_require_acceptance_and_checkpoints_restore_as_one_undo() {
        use crate::assistant::{Completion, ReviewState};

        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let original = app.project.tempo;
        let revision = app.revision;
        let mut target = app.project.clone();
        target.set_tempo(128.0);
        let completion = || Completion {
            reply: "Proposed tempo".into(),
            project: target.clone(),
            changes: vec!["Set tempo".into()],
            choices: None,
        };
        app.assistant
            .push_reply("Baseline".into(), Vec::new(), false);
        app.assistant.messages[0].checkpoint = Some(std::sync::Arc::new(app.project.clone()));
        app.stage_assistant_completion(revision, Ok(completion()));
        assert_eq!(app.project.tempo, original);
        app.review_assistant_edits(false);
        assert!(matches!(
            app.assistant.messages[1].review,
            Some(ReviewState::Discarded)
        ));
        assert_eq!(app.project.tempo, original);
        app.stage_assistant_completion(revision, Ok(completion()));
        app.review_assistant_edits(true);
        assert!(matches!(
            app.assistant.messages[2].review,
            Some(ReviewState::Applied)
        ));
        assert!(app.assistant.messages[2].checkpoint.is_some());
        assert_eq!(app.project.tempo, 128.0);
        app.restore_assistant_checkpoint(0);
        assert_eq!(app.project.tempo, original);
        app.undo(false);
        assert_eq!(app.project.tempo, 128.0);
        app.stage_assistant_completion(app.revision, Ok(completion()));
        app.edit();
        assert!(app.assistant.proposal.is_none());
        assert!(matches!(
            app.assistant.messages.last().unwrap().review,
            Some(ReviewState::Stale)
        ));
    }

    #[test]
    fn assistant_edits_undo_together_and_stale_turns_cannot_replace_a_project() {
        let project = Project::demo();
        let mut app = Workstation::with_project(project.clone(), None, String::new());
        let revision = app.revision;
        let mut proposed = project.clone();
        proposed.set_tempo(126.0);
        proposed.tracks[0].name = "Edited kick".into();
        assert!(app.apply_assistant_project(revision, proposed.clone()));
        assert_eq!(app.project.tempo, 126.0);
        assert_eq!(app.project.tracks[0].name, "Edited kick");
        app.undo(false);
        assert_eq!(app.project.tempo, project.tempo);
        assert_eq!(app.project.tracks[0].name, project.tracks[0].name);
        assert!(!app.apply_assistant_project(revision, proposed));
        assert_eq!(app.project.tempo, project.tempo);
    }

    #[test]
    #[ignore = "requires an audio output device"]
    fn playhead_drag_queues_play_only_after_committing_the_release() {
        let project = Project::demo();
        let engine = Engine::new(&project).expect("audio output");
        let mut app = Workstation::with_project(project, Some(engine), String::new());
        app.begin_playhead_drag(4.0);
        app.arrange.seek_preview = Some(6.5);
        assert_eq!(app.commands.len(), 1);
        assert!(matches!(app.commands[0], Command::HoldPlayhead));
        app.end_playhead_drag(true, true);
        assert_eq!(app.commands.len(), 3);
        assert!(matches!(
            app.commands[1],
            Command::ReleasePlayhead(Some(6.5))
        ));
        assert!(matches!(app.commands[2], Command::Play));
        app.commands.clear();
        app.begin_playhead_drag(4.0);
        app.end_playhead_drag(false, true);
        assert_eq!(app.commands.len(), 2);
        assert!(matches!(app.commands[1], Command::ReleasePlayhead(None)));
    }

    #[test]
    #[ignore = "requires an audio output device"]
    fn ctrl_space_in_a_clip_seeks_to_the_cue_and_keeps_playing() {
        let project = Project::demo();
        let engine = Engine::new(&project).expect("audio output");
        let mut app = Workstation::with_project(project, Some(engine), String::new());
        app.select(Selection::Region(0, 0));
        app.arrange.cursor.beat = 2.0;
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.input_mut(|input| {
                input.events.push(egui::Event::Key {
                    key: Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL | Modifiers::COMMAND,
                })
            });
            app.transport_shortcuts(ctx);
        });
        assert_eq!(app.commands.len(), 2);
        assert!(matches!(app.commands[0], Command::Seek(2.0)));
        assert!(matches!(app.commands[1], Command::Play));
    }

    #[test]
    fn export_shortcut_prefills_the_arrangement_selection() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.view = View::Arrangement;
        app.arrange.range = Some(crate::arranger::Span {
            anchor: crate::arranger::Point {
                track: 1,
                beat: 10.5,
            },
            tip: crate::arranger::Point {
                track: 0,
                beat: 3.0,
            },
        });
        let modifiers = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
        let _ = ctx.run(
            egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key: Key::R,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        let export = app.audio_export.unwrap();
        assert_eq!(
            (export.start, export.length, export.track),
            (3.0, 7.5, None)
        );
    }

    #[test]
    fn focused_loop_keys_update_only_the_loop_and_export_its_exact_range() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.project.loop_start = 8.0;
        app.project.loop_end = 12.0;
        app.project.loop_on = false;
        app.arrange.grid = arranger::Grid::Fixed(0.25);
        let original_clip_start = app.project.tracks[0].regions[0].start;
        let command = Modifiers::CTRL | Modifiers::COMMAND;
        let press = |app: &mut Workstation, key, modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    modifiers,
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
        };
        press(&mut app, Key::L, command | Modifiers::SHIFT);
        let span = app.arrange_selected_span().unwrap();
        assert_eq!(span.bounds(), (8.0, 12.0));
        assert_eq!(span.tracks(), 0..=app.project.tracks.len() - 1);
        press(&mut app, Key::ArrowRight, Modifiers::NONE);
        press(&mut app, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(
            (app.project.loop_start, app.project.loop_end),
            (12.25, 16.25)
        );
        press(&mut app, Key::ArrowUp, command);
        press(&mut app, Key::ArrowRight, command);
        assert_eq!(
            (app.project.loop_start, app.project.loop_end),
            (12.25, 14.5)
        );
        assert!(!app.project.loop_on);
        assert_eq!(app.project.tracks[0].regions[0].start, original_clip_start);
        press(&mut app, Key::R, command | Modifiers::SHIFT);
        let range = app.audio_export.unwrap();
        assert_eq!((range.start, range.length), (12.25, 2.25));

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("loop.wav");
        engine::export_configured(
            app.project.clone(),
            &path,
            range,
            engine::ExportOptions {
                mode: engine::RenderMode::Full,
                ..Default::default()
            },
            &engine::RenderProgress::default(),
        )
        .unwrap();
        let wav = hound::WavReader::open(&path).unwrap();
        let frames_per_beat = f64::from(wav.spec().sample_rate) * 60.0 / app.project.tempo;
        assert_eq!(
            wav.duration(),
            ((14.5 * frames_per_beat).round() - (12.25 * frames_per_beat).round()) as u32
        );
    }

    #[test]
    fn bottom_panel_shortcut_restores_stacked_panes_and_ignores_repeats() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.show_detail(DetailPane::Devices, true);
        assert!(app.editor && app.devices);
        let send = |app: &mut Workstation, repeat| {
            let _ = ctx.run(Default::default(), |ctx| {
                ctx.input_mut(|input| {
                    input.events.push(egui::Event::Key {
                        key: Key::L,
                        physical_key: None,
                        pressed: true,
                        repeat,
                        modifiers: Modifiers::COMMAND | Modifiers::ALT,
                    })
                });
                app.shortcuts(ctx);
            });
        };
        send(&mut app, false);
        assert!(!app.editor && !app.devices);
        send(&mut app, true);
        assert!(!app.editor && !app.devices);
        send(&mut app, false);
        assert!(app.editor && app.devices);
        assert!(app.detail_focus == DetailPane::Devices);
    }

    #[test]
    fn channel_shortcuts_toggle_once_and_target_the_selected_track() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.track = 2;
        for (key, repeat) in [(Key::S, false), (Key::S, true), (Key::M, false)] {
            let _ = ctx.run(Default::default(), |ctx| {
                ctx.input_mut(|input| {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat,
                        modifiers: Modifiers::NONE,
                    })
                });
                app.shortcuts(ctx);
            });
        }
        assert!(app.project.tracks[2].solo && app.project.tracks[2].mute);
        assert!(!app.project.tracks[0].solo && !app.project.tracks[0].mute);
    }

    #[test]
    fn shift_tab_switches_the_visible_dock_even_with_editor_focus() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.editor = true;
        app.devices = true;
        app.detail_focus = DetailPane::Clip;
        let key = egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        };
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("focused MIDI control")));
            ctx.input_mut(|input| input.events.push(key.clone()));
            app.shortcuts(ctx);
        });
        assert!(app.devices && !app.editor);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.input_mut(|input| input.events.push(key.clone()));
            app.shortcuts(ctx);
        });
        assert!(app.editor && !app.devices);
    }
}
