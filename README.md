# Nouregen

Nouregen is a native Rust desktop DAW. It opens **Night Transit**, an original demo with programmed drums, bass, keys, ambience, and editable locators.

## Run on Windows

The current Windows build is **target/release/nouregen.exe**. To build from source, run this command from the Nouregen directory with Rust and the Microsoft C++ Build Tools installed.

```powershell
cargo run --release --locked
```

## Transport, Piano Roll, and Devices

The enlarged blue playhead has a wide hit area along the beat ruler. Click to seek or drag the head while the song plays. The gold edit cursor stays independent of the running playhead. **Space** starts from the edit cursor or stops. **Shift+Space** resumes from the stop position. **Ctrl+Space** restarts the selected range and plays to its end, including during playback. The same modifiers work on the Play button. **Help → Keyboard shortcuts** opens the searchable list of implemented bindings. [Live 12 transport and keyboard reference](https://www.ableton.com/en/live-manual/12/live-keyboard-shortcuts/)

The Piano Roll has a playable piano keyboard and a separate inspector. Use **Region** to edit the source start, end, and length or crop the clip. Use **Notes** for quantization, transposition, velocity, and note tools. The Piano Roll uses a pointer tool by default. Drag a blank area to select notes, double-click to draw a note, and press **B** for continuous drawing. Drag a note to move it, drag either edge to resize it, or Ctrl-drag to copy. Alt-drag or drag velocity markers to edit dynamics. The editor has pointer-centered zoom, independent snap and new-note length, and selection-aware copy, paste, duplication, chopping, transposition, reverse, pitch inversion, same-pitch join, and legato. **Fold** filters to pitches already in the clip. **Audition** plays the track's built-in instrument when clicking the piano keyboard, selecting notes, or transposing. **W** fits time and **H** fits the pitch range. **Ctrl+U** applies quantization and **Ctrl+Shift+U** sets its grid, amount, and whether it affects note starts or ends.

Use **File > Import Audio or MIDI** or drop a `.mid` file onto the timeline. When a file contains multiple musical tracks, Nouregen creates one clip and track for each. Use **File > Export Selected MIDI Clip** to export the visible clip boundaries. Nouregen imports note timing, pitch, and velocity in beats and uses the current project tempo for playback. [Live MIDI editing reference](https://www.ableton.com/en/live-manual/12/editing-midi/)

In **Devices**, choose the current track or **Master**. Browse installed plug-ins in **Library → Plug-ins**, or use **Add VST3** for a bundle from another folder. Drag a VST3 audio effect to the chain, or double-click it in the Library. Effects are processed in chain order before the channel fader in playback and export. Click **Open** on a device card to open the native plug-in editor. Editorless plug-ins open their exposed parameters in a Nouregen window. Use **Hide controls** to fold the inline panels. Each card offers bypass, reset, reordering, and removal. Projects store plug-in locations, class IDs, and host parameter values. Recent devices and sounds are available in the Library during the current run. [VST3 host library](https://github.com/HelgeSverre/rust-vst3-host)

### Remaining parity work

| Area | Work to reach Live's behavior |
| --- | --- |
| Transport and shortcuts | Add per-context shortcut coverage for features as they land. Add focus navigation, customizable key mappings, and keyboard accessibility checks. |
| Piano Roll | Add per-note chance and expression, scale highlighting, multi-clip editing, and groove tools. |
| Devices and plug-ins | Add VST3 instruments and MIDI scheduling, native editor windows, opaque state recall, latency compensation, sidechains, and process-isolated loading. The current host accepts stereo VST3 effects with matching input/output. |
| Library | Add import formats beyond WAV, additional locations and filters, preset indexing, and faster preview navigation for large collections. Live Packs and vendor hardware/cloud integrations are separate from local asset browsing. |

## Workspace controls

Drag the divider at the Library's right edge to set its width. Nouregen saves the selected width. A smaller window can constrain the Library temporarily. Double-click the divider to reset it.

**Master** is pinned in Arrangement and Session and uses the same channel header and fader layout as the tracks. In Arrangement, fold it with the header arrow or resize it from the top edge. Double-click its name to open its device chain. In Arrangement automation mode, choose **Volume** and edit the envelope directly on the lane using the same controls as a track. You can also right-click the Master header and choose **Show Volume automation**. Master inserts, volume, and automation apply to playback and WAV export. Its stereo meters show post-fader peaks.

The interface uses graphite surfaces to separate navigation, clip editing, and mixing. Track color identifies the track and its clips. Amber identifies solo and the stereo bus, and mint shows playback level. Arrangement headers, Session mixer, and the Devices dock share the same faders, pan controls, and buttons. Drag faders or pan dials to adjust, and double-click or Alt-click to reset. The layout draws on Logic Pro's compact track controls and channel strips, and Bitwig's persistent master output. [Logic Pro track controls](https://support.apple.com/guide/logicpro/track-header-controls-lgcpe19a7a67/10.7/mac/11.0) · [Logic Pro mixer](https://support.apple.com/en-qa/guide/logicpro/lgcpbc219210/mac) · [Bitwig track and master architecture](https://www.bitwig.com/userguide/latest/intro_to_tracks/)

## Arrangement editing

| Task | Interaction |
| --- | --- |
| Set the edit cursor | Click a clip body or empty track lane. The stationary gold line marks the edit position. The blue line follows playback. |
| Select time | Drag over a waveform, MIDI preview, or empty lane. Drag across tracks to select the same span on several lanes. Shift-click extends the selection. |
| Play or audition | Space plays from the selection or edit cursor. Shift+Space resumes the transport position. Click the locator-and-scrub strip to audition a point. Click a locator to jump, or double-click one to start playback. |
| Move, copy, or trim | Drag a clip title to move it, including across compatible tracks. Ctrl-drag copies. Drag an upper corner to trim or reveal source material. Alt temporarily inverts snapping. Escape cancels a pending edit. |
| Edit audio fades | Hover an audio clip in an expanded track and drag the small handles below its title. Fades are linear and included in playback and export. |
| Split, consolidate, or activate | Ctrl+E splits at the edit cursor or at both edges of a time selection. Ctrl+J consolidates into one new clip per selected track with material. Press 0 to toggle selected clip activation. |
| Copy and restructure | Ctrl+X/C/V cuts, copies, and pastes Arrangement material. Ctrl+D duplicates. Ctrl+I inserts silence across the song. Ctrl+Shift+D duplicates time and Ctrl+Shift+Delete removes time across all tracks. |
| Navigate and zoom | Ctrl-wheel zooms around the pointer. Shift-wheel scrolls horizontally. Middle-drag or Ctrl+Alt-drag pans. Drag the overview or beat ruler to scroll horizontally or zoom vertically. Z fits the selection, X restores its prior zoom, and W fits the song. |
| Adjust the track layout | Drag the bottom edge of a track header to resize it. Alt applies the resize to all tracks. Alt-wheel over a track changes its height. U folds or unfolds, and H fits track heights. |
| Edit the grid | Choose Adaptive, a fixed subdivision, or Off from the Grid menu. Ctrl+1/2 changes density, Ctrl+3 toggles triplets, Ctrl+4 toggles snap, and Ctrl+5 switches fixed/adaptive. |
| Set the loop or locators | Ctrl+L loops the selected time. Click the loop brace or press Ctrl+Shift+L to select its time across all tracks. With the brace selected, Left/Right nudge by the grid and Up/Down move by one loop length. Add Ctrl to resize. Drag the brace or either edge to adjust it directly. |
| Automate volume and pan | Press A to show envelopes. Choose Volume or Pan in the track header. Click in the lane to create a point, drag to edit, and right-click to remove a point. Automation plays in the Arrangement and is included in the mixdown. |
| Import at the pointer | Drop one or more WAVs on the timeline. The files are laid out consecutively from the drop beat. A drop on a MIDI track or blank row creates an audio track. |

Ctrl+Z undoes edits and Ctrl+Shift+Z redoes them. Ctrl+S saves and Ctrl+Shift+S opens Save As. New project files use `.nouregen`. The Open dialog also accepts older `.tandem` projects.

The Windows frame provides the native **File**, **Edit**, **View**, and **Help** menus. The title bar shows the project name and marks unsaved changes with an asterisk. The Arrangement and Session icons sit beside the transport. Press **Tab** to switch views.

## Session view

Use the launch triangle on a clip or scene to queue its launch. An amber outline marks a queued clip, and mint marks a playing clip. Scroll vertically over the grid to reach more scenes and horizontally to reach more tracks. The Scenes and Master columns stay visible. The bottom mixer stays aligned beneath the track columns while scenes scroll. Use **Stop all clips** in the Scenes column to stop the Session clips.

Drag a square fade handle to set its length or drag the round handle to shape the curve. The waveform follows the fade without editing source audio. Double-click a square to clear the fade or a round handle to reset the curve. Use **Ctrl+Alt+F** to apply a fade from a time selection that crosses a clip edge. Hold **F** over an automated track to access its fades.

## Control sets and rack layout

**Flat** is the default finish on a fresh workspace. It uses flat control faces, arc dials, and simple faders. **Studio Hardware** uses dark machined knobs with cream index marks and brushed fader caps rendered from high-resolution textures. Projects using the old Photoreal Studio preference automatically pick up Studio Hardware. The Session mixer shows independent left and right post-fader levels. Click a fader’s dB readout to enter a precise value. Use **View → Interface scale** to choose 100%, 110%, 125%, or 140%.


Use **View → Control set** to switch among Flat, Studio Hardware, and the legacy Graphite, Brushed Aluminum, Bakelite, Studio Console, and Alloy Console finishes. **Edit Custom A** and **Edit Custom B** let you mix knob, fader, and switch finishes and save two combinations. Nouregen saves your active set and both custom slots across sessions. Each set supplies the rotary, fader, and switch finish independently of control behavior. Designers can assemble a new set in `src/view/control_skin.rs` by combining those three parts. Drag knobs to adjust, hold Shift for fine adjustment, and double-click to reset. Mixer and device faders support the same fine-adjust and reset gestures.

The device rack uses fixed 112, 172, 248, and 316 point widths. Source, insert, add, and output cards share a 31-point header and a 160-point expanded height. **Hide controls** folds the rack to 82 points. A shallow dock uses that same folded layout and keeps the plug-in **Open** control and audio input menu accessible.

**Space**, **Shift+Space**, **Ctrl+Space**, **F9**, and **F10** work from Nouregen floating device windows and from native VST3 editors on Windows. Nouregen floating windows also include play/pause and stop buttons. The stereo output meter holds peaks per channel and keeps its clipping indicator lit until you click to reset it.

Open **File > Preferences** or press **Ctrl+,** to choose the main audio output, confirm the active sample rate, inspect detected inputs, change the interface scale and finish, or manage Library preview and collection visibility.

## Library browser

Press **Ctrl+F** to select the existing search text, or open the Library from the control bar. At desktop widths, the resizable Library shows source labels beside the result list. A narrower panel uses a source menu.

- **Core Library** contains four instruments, the Foundry one-shot drum kit, five audio effects, and three MIDI effects. **Audio Effects** and **MIDI Effects** give direct access to stock devices. Double-click or drag devices to load them. Stock controls open in the rack and in a separate window.
- **Places** indexes folders you add. Use a folder's context menu to rescan or remove its Library reference.
- **Collections** provide seven editable color groups. Empty groups stay hidden until an item is assigned. Enable **Show empty collections** in Preferences to keep every group visible. Right-click a device or file, drag it onto a collection, or use 1–7 with a result focused.
- **Filters and Quick Tags** narrow results by built-in descriptors or tags you enter. Save combinations of scope, search text, and tags as custom views. Browse back and forward with the buttons or Ctrl+[ and Ctrl+].
- **Preview** auditions instruments and WAVs through the default output. Single-click any sample to play it or restart its preview. Auto Preview also auditions assets while navigating the results with the keyboard. Click the waveform to scrub and adjust the independent preview gain.
- **Load** by double-clicking, pressing Enter, or dragging to the Arrangement or a Session slot. Shift+Enter auditions a selected result.

Live's Browser also covers its licensed Core Library and Packs, plug-in presets, synced cue and separate cue hardware, content analysis, and cloud and hardware sources. Nouregen's Library currently indexes local WAV files and uses filename-derived descriptors plus user tags. [Ableton Browser manual](https://www.ableton.com/en/live-manual/12/working-with-the-browser/) · [Live 12.4 Browser updates](https://help.ableton.com/hc/en-us/articles/26963870210076-What-s-new-in-Live-12-4)

## Bottom detail docks

The bottom dock remembers separate heights for **Clip** and **Devices**. **Ctrl+Alt+L** or the footer arrow hides the entire bottom dock and restores the previous pane layout. An explicit stack control can show both. Use the bottom-right MIDI Clip, Audio Clip, and Devices selectors. Right-click a selector to hide a pane or show both. Double-click a clip to open the MIDI piano roll or waveform editor. Double-click a track title to open its devices and channel controls. **Shift+Tab** or **F12** alternates the visible pane, and **Ctrl+Alt+3/4** toggles either dock independently. Resize each dock by dragging its top edge. Right-click **Library** in the top bar for the optional full-height Library layout. [Ableton Clip View](https://www.ableton.com/en/live-manual/12/clip-view/) · [Ableton Device View](https://www.ableton.com/en/live-manual/12/working-with-instruments-and-effects/)

## Audio track inputs

Double-click an audio track title to open **Devices → Audio Input**, or use the track header's context menu. Choose the system default or a named input device, then choose a mono channel or stereo pair. Click **R** on an audio track or press **Shift+F9** to arm the selected track. **F9** or the transport Record button records the armed track's input into Arrangement. When no track is armed, Record uses the selected audio track.

**Monitor** passes live input to the stereo output through the track and master volume controls. The independent input meter shows incoming signal while monitoring or recording. Monitored audio passes through track inserts, the channel fader, the master inserts, and the master fader. This build captures one audio input at a time. It stores the input route in the project and keeps record arm and monitoring as temporary session controls.

## Session, input, and export

- **Session** launches individual clips or scene rows. Select any track and press **S** to toggle solo or **M** to toggle mute in either workspace view. While transport is running, launches queue to the next bar. Return to Arrangement releases the overrides. Clip menus can copy material between the two views.
- **Clip editors** show audio waveforms or a MIDI piano roll. The piano roll supports note entry with configurable duration and velocity. The Arrangement edit cursor and selection are visible in its clip editors.
- **Recording** captures the armed audio track’s configured input. Press Rec and then Stop to keep the take. Capture is linear and has no input latency compensation.
- **Export Audio** opens from the File menu, Arrangement context menu, or Ctrl+Shift+R. Click the loop brace, select a clip, or drag a time range to prefill Render Start and Render Length. An empty selection defaults to the full arrangement. Render the stereo mix, one track, or a folder of stems. Choose WAV or FLAC and set the sample rate, bit depth, and integer dither. The render mode controls cache reuse and whether plug-ins process offline or at playback speed.
- **Consolidate** (Ctrl+J) combines a range of Arrangement clips on each selected track. Audio retains clip gain, fades, offsets, and silence between clips. MIDI stays editable. **Bounce in Place** (Ctrl+Shift+J) creates an adjacent audio track with an instrument, insert, or fader render. It preserves the source and offers a **Restore Bounce Source** command. **Quick Bounce** (Ctrl+Alt+J) uses the saved defaults.

## Offline rendering

Use the **Rendering**, **Render Cache**, **Plug-ins**, and **Consolidate & Bounce** tabs in **File > Preferences** to configure export and bounce behavior. Automatic mode can reuse completed native mix renders and independent stems. Full Render starts a fresh render. Real-Time advances the project at playback speed. Background rendering defaults to pausing during playback, recording, and battery operation.

Run the release benchmark below to compare the optimized renderer against the original renderer in this repository. It uses fixed 24-second audio, synth, and insert-heavy projects and reports cold and warm WAV times. The release test suite separately checks native sample equivalence. Run the benchmark with playback and other builds idle for more consistent timings.

```powershell
cargo test --release --locked offline_baseline -- --ignored --nocapture
```

## Arrangement comparison with Live 12

The comparison uses Ableton's official documentation, the top stable release listed as **12.4.16**, and the top public beta listed as **12.4.25b2**, as checked on December 2, 2026. The beta notes also flag an edge-resize fix on frozen Arrangement tracks and performance work for locator-heavy Sets. The comparison below targets editing behavior. Nouregen keeps its original graphite palette, right-hand track controls, and existing browser and clip editor layout. [Ableton stable release notes](https://www.ableton.com/en/release-notes/live-12/) · [Ableton beta release notes](https://www.ableton.com/en/release-notes/live-12-beta/)

| Area | Live 12 behavior | Nouregen implementation and remaining differences |
| --- | --- | --- |
| Navigation and layout | Separate overview, beat ruler, scrub strip, locator controls, playhead follow, and track-height tools. | Those controls now have separate hit zones. Zoom is pointer-anchored, scrolling works during edits, and Fit and Follow are available in the toolbar. Live also has a secondary time ruler, additional display preferences, and a broader focus model. |
| Point, time, and clip selection | Clip titles initiate moves. The body and blank lanes select time. Shift extends selections across tracks. | Distinct select, trim, and move hit zones, a separate edit cursor, multitrack time ranges, move/copy previews, keyboard nudge and edge-jump commands. Linked tracks, linked take-lane selection, and Live's complete keyboard accessibility model remain open. |
| Trim, split, overwrite, and consolidate | Resize either edge, snap to time and object boundaries, slice selections, and consolidate per track. | Nondestructive audio and MIDI offsets preserve source position. Overwrites retain the surviving parts of destination clips. Consolidation keeps MIDI editable and renders audio with gaps and fades. Live's warping, stretching, take lanes, freeze/bounce workflows, and consolidation options remain open. |
| Ripple operations | Time commands shift all tracks and relevant time markers. | Insert Silence, Delete Time, and Duplicate Time shift clips, locators, loop bounds, and volume/pan breakpoints. Cut Time, Copy Time, Paste Time, and meter or tempo markers remain open. |
| Audio fades | Start and end fades, adjustable curves, crossfades, and optional automatic edge fades. | Direct linear fade handles. Edits preserve the original gain curve when a clip is split inside a fade. Crossfades, adjustable curves, and automatic edge fades remain open. |
| Loop and locators | Select, move and resize a loop brace, use locators to jump, and quantize locator launches. | Draggable and resizable brace, loop selection, named locators, previous/next navigation, and bar-quantized jumps while playing. Launch and project meter currently use 4/4 and one-bar quantization. |
| Automation | Breakpoint lanes for mixer and device parameters, manual override, and automation-follow options. | Arrangement volume and pan lanes include editable breakpoints and playback/export interpolation. Standard clip moves leave automation at its song position. Device parameters, additional lanes, automation recording, and manual override/re-enable remain open. |

[Ableton Arrangement manual](https://www.ableton.com/en/live-manual/12/arrangement-view/) · [Ableton keyboard shortcuts](https://www.ableton.com/en/live-manual/12/live-keyboard-shortcuts/) · [Ableton automation manual](https://www.ableton.com/en/live-manual/12/automation-and-editing-envelopes/)

## Build and verify

Nouregen uses eframe/egui for its native UI, CPAL for audio I/O, rtrb for bounded callback queues, and Hound for WAV files.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
