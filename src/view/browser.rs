use super::*;
use crate::browser::{Asset, AssetKey, NUM_COLLECTIONS, Scope};
use egui::{Id, Key, Modifiers, ScrollArea};
use icons::{Icon, button as icon_button};

const COLLECTION_INK: [Color32; NUM_COLLECTIONS] = [
    Color32::from_rgb(234, 133, 123),
    Color32::from_rgb(230, 176, 103),
    Color32::from_rgb(185, 199, 117),
    MINT,
    BLUE,
    Color32::from_rgb(171, 151, 239),
    Color32::from_rgb(225, 133, 188),
    Color32::from_rgb(204, 140, 105),
    Color32::from_rgb(93, 190, 184),
    Color32::from_rgb(151, 159, 181),
];
const COLLECTION_KEYS: [Key; NUM_COLLECTIONS] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
    Key::Num0,
];
const SEARCH_ID: &str = "tandem-browser-search";
const RESULTS_ID: &str = "tandem-browser-results";

const RESULT_ROW: f32 = 27.0;
const PREVIEW_HEIGHT: f32 = 33.0;
const PREVIEW_GAIN_WIDTH: f32 = 60.0;
const RULE_HEIGHT: f32 = 6.0;

impl Workstation {
    pub(super) fn library(&mut self, ui: &mut Ui, list_right: f32) {
        self.browser_toolbar(ui);
        let mut results = self.library.results(&self.project, self.revision);
        if self.library.show_filters {
            self.browser_filters(ui);
            results = self.library.results(&self.project, self.revision);
        }
        let height = ui.available_height();
        let tag_height = match (self.library.show_tags, &self.library.selected) {
            (false, _) => 0.0,
            (true, Some(key)) if key.persistent() => 46.0,
            (true, _) => 23.0,
        };
        let warning_height = if self.library.warning.is_some() {
            17.0
        } else {
            0.0
        };
        let footer = PREVIEW_HEIGHT + RULE_HEIGHT + 2.0 * ui.spacing().item_spacing.y;
        let content = (height - footer - tag_height - warning_height).max(12.0);
        let narrow = ui.available_width() < 290.0;
        let mut divider = None;
        if narrow {
            let top = ui.next_widget_position().y;
            let title = self.browser_scope_name();
            ui.menu_button(&title, |ui| self.browser_sources(ui, 164.0, 330.0));
            let height = (content - (ui.next_widget_position().y - top)).max(1.0);
            let (mut bounds, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            bounds.min.x = ui.clip_rect().left();
            bounds.max.x = list_right;
            let mut results_pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("compact-results")
                    .max_rect(bounds),
            );
            results_pane.set_clip_rect(bounds.intersect(ui.clip_rect()));
            self.browser_results(&mut results_pane, &results, height);
        } else {
            let (columns, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), content), Sense::hover());
            let split = ui.painter().round_to_pixel_center(
                columns.left() + (columns.width() * 0.36).clamp(112.0, 159.0),
            );
            divider = Some((split, columns.top()));
            let pixel = 1.0 / ui.painter().pixels_per_point();
            let left = Rect::from_min_max(
                pos2(ui.clip_rect().left(), columns.top()),
                pos2(split - pixel * 0.5, columns.bottom()),
            );
            let right = Rect::from_min_max(
                pos2(split + pixel * 0.5, columns.top()),
                pos2(list_right, columns.bottom()),
            );
            for (name, bounds) in [("sources", left), ("results", right)] {
                let mut pane = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(name)
                        .max_rect(bounds)
                        .layout(Layout::top_down(Align::Min)),
                );
                pane.set_clip_rect(bounds.intersect(ui.clip_rect()));
                pane.set_width(bounds.width());
                let palette = control_skin::palette(ui.ctx());
                if palette.alloy {
                    control_skin::well(ui.painter(), bounds, CONTENT_RADIUS);
                }
                if name == "sources" {
                    self.browser_sources(&mut pane, bounds.width(), content);
                } else {
                    let y = self.browser_results(&mut pane, &results, content);
                    let p = ui.painter();
                    let pixel = 1.0 / p.pixels_per_point();
                    p.hline(
                        split..=bounds.left() + pixel,
                        y,
                        Stroke::new(pixel, control_skin::palette(ui.ctx()).control_border()),
                    );
                }
                if palette.alloy {
                    round_content(ui.painter(), bounds, CONTENT_RADIUS, palette.panel);
                }
            }
        }
        self.browser_shortcuts(ui, &results);
        let footer = library_rule(ui);
        if let Some((x, top)) = divider {
            let p = ui.painter();
            p.vline(
                x,
                top..=footer,
                Stroke::new(
                    1.0 / p.pixels_per_point(),
                    control_skin::palette(ui.ctx()).control_border(),
                ),
            );
        }
        self.browser_footer(ui, &results);
        if self.library.label_name.is_some() {
            let mut title = self.library.label_name.take().unwrap();
            let mut keep = true;
            egui::Window::new("Save browser search")
                .id(Id::new("save-browser-search"))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut title)
                            .desired_width(210.0)
                            .char_limit(48)
                            .hint_text("Label name"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !title.trim().is_empty(),
                                centered_button(egui::Button::new("Save")),
                            )
                            .clicked()
                        {
                            self.library.save_label(title.clone());
                            keep = false;
                        }
                        if text_button(ui, "Cancel").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.library.label_name = Some(title);
            }
        }
    }

    fn browser_toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.spacing_mut().interact_size.y = 25.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Library").size(16.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Tag, self.library.show_tags, true, "Quick Tags").clicked()
                {
                    self.library.show_tags = !self.library.show_tags;
                }
                if icon_button(
                    ui,
                    Icon::Filter,
                    self.library.show_filters,
                    true,
                    "Filter Library results",
                )
                .clicked()
                {
                    self.library.show_filters = !self.library.show_filters;
                }
            });
        });
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            for (icon, forwards, hint) in [
                (Icon::Left, false, "Browse back"),
                (Icon::Right, true, "Browse forward"),
            ] {
                if icon_button(ui, icon, false, self.library.can_history(forwards), hint).clicked()
                {
                    self.library.history(forwards);
                }
            }
            let before = self.library.query.clone();
            let trailing = icons::BUTTON_SIZE.x + ui.spacing().item_spacing.x;
            let field_size = vec2(
                (ui.available_width() - trailing).max(20.0),
                icons::BUTTON_SIZE.y,
            );
            let (field, _) = ui.allocate_exact_size(field_size, Sense::hover());
            let mut search = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("search-field")
                    .max_rect(field)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            search.set_clip_rect(field.intersect(ui.clip_rect()));
            let palette = control_skin::palette(ui.ctx());
            ui.painter().rect_filled(field, 3, palette.recess());
            let margin = Margin::symmetric(6, 3);
            let mut out = egui::TextEdit::singleline(&mut self.library.query.text)
                .id(Id::new(SEARCH_ID))
                .hint_text("Search Library")
                .char_limit(180)
                .frame(false)
                .margin(margin)
                .min_size(field_size)
                .desired_width((field.width() - margin.sum().x).max(1.0))
                .show(&mut search);
            let response = out.response;
            if std::mem::take(&mut self.library.search_focus) {
                use egui::text::{CCursor, CCursorRange};
                response.request_focus();
                out.state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(self.library.query.text.chars().count()),
                )));
                out.state.store(ui.ctx(), response.id);
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    field,
                    3,
                    Stroke::new(1.0_f32, palette.focus_border()),
                    StrokeKind::Inside,
                );
            }
            if response.gained_focus() {
                self.library.search_before = Some(before.clone());
            }
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let down = response.has_focus()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            if response.lost_focus()
                && let Some(previous) = self.library.search_before.take()
            {
                self.library.checkpoint(previous);
            }
            if enter || down {
                ui.memory_mut(|m| m.request_focus(Id::new(RESULTS_ID)));
                let results = self.library.results(&self.project, self.revision);
                if self
                    .library
                    .selected
                    .as_ref()
                    .is_none_or(|key| !results.iter().any(|asset| &asset.key == key))
                    && let Some(asset) = results.first()
                {
                    self.select_asset(asset.key.clone(), self.library.auto_preview);
                }
            }
            if icon_button(
                ui,
                Icon::Close,
                false,
                !self.library.query.text.is_empty(),
                "Clear search",
            )
            .clicked()
            {
                self.library.query.text.clear();
                self.library.checkpoint(before);
            }
        });
    }

    fn browser_filters(&mut self, ui: &mut Ui) {
        let tags = self.library.tags().to_vec();
        frame(SHELL, 6, 4).corner_radius(4).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button(format!("Tags ({})", self.library.query.tags.len()), |ui| {
                    ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                        for tag in &tags {
                            let mut active = self.library.query.tags.contains(tag);
                            if ui.checkbox(&mut active, tag).changed() {
                                let before = self.library.query.clone();
                                if active {
                                    self.library.query.tags.push(tag.clone());
                                } else {
                                    self.library.query.tags.retain(|selected| selected != tag);
                                }
                                self.library.checkpoint(before);
                            }
                        }
                    });
                });
                if !self.library.query.tags.is_empty() && compact(ui, "Clear", false).clicked() {
                    let before = self.library.query.clone();
                    self.library.query.tags.clear();
                    self.library.checkpoint(before);
                }
                if compact(ui, "+ Save", false)
                    .info_tip("Save this view as a Library label")
                    .clicked()
                {
                    self.library.label_name = Some(self.library.query.text.clone());
                }
            });
            if !self.library.query.tags.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(self.library.query.tags.join("  ·  "))
                            .size(10.5)
                            .color(BLUE),
                    )
                    .truncate(),
                );
            }
        });
    }

    fn browser_scope_name(&self) -> String {
        match &self.library.query.scope {
            Scope::All => "All sounds".into(),
            Scope::Instruments => "Instruments".into(),
            Scope::Core => "Core Library".into(),
            Scope::AudioEffects => "Audio Effects".into(),
            Scope::MidiEffects => "MIDI Effects".into(),
            Scope::Plugins => "Plug-ins".into(),
            Scope::Recent => "Recently used".into(),
            Scope::Samples => "Samples".into(),
            Scope::Project => "Project Audio".into(),
            Scope::Collection(index) => self
                .library
                .config
                .collections
                .get(*index)
                .cloned()
                .unwrap_or_default(),
            Scope::Folder(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }

    fn browser_sources(&mut self, ui: &mut Ui, width: f32, content: f32) {
        ui.vertical(|ui| {
            ui.set_width(width);
            ScrollArea::vertical()
                .id_salt("library-sources")
                .max_height(content)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(1.0));
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
                    ui.spacing_mut().item_spacing.y = 2.0;
                    source_caption(ui, "LIBRARY");
                    for (name, scope, icon) in [
                        ("All sounds", Scope::All, Icon::Grid),
                        ("Core Library", Scope::Core, Icon::Core),
                        ("Instruments", Scope::Instruments, Icon::Keys),
                        ("Audio Effects", Scope::AudioEffects, Icon::Wave),
                        ("MIDI Effects", Scope::MidiEffects, Icon::Notes),
                        ("Plug-ins", Scope::Plugins, Icon::Plug),
                        ("Recently used", Scope::Recent, Icon::Clock),
                        ("Samples", Scope::Samples, Icon::Wave),
                        ("Project Audio", Scope::Project, Icon::Folder),
                    ] {
                        let response =
                            source_row(ui, name, icon, None, scope == self.library.query.scope);
                        if scope == Scope::Plugins {
                            response.context_menu(|ui| {
                                if text_button(ui, "Rescan installed VST3 plug-ins").clicked() {
                                    self.library.rescan_plugins();
                                    ui.close();
                                }
                            });
                        }
                        if response.clicked() {
                            self.library.navigate(scope);
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    }
                    let assigned = self.library.visible_collection_mask();
                    let dragging_asset =
                        egui::DragAndDrop::has_payload_of_type::<AssetKey>(ui.ctx());
                    let visible: Vec<_> = COLLECTION_INK
                        .iter()
                        .enumerate()
                        .filter(|&(index, _)| {
                            self.library.show_empty_collections
                                || dragging_asset
                                || assigned & (1 << index) != 0
                                || self.library.query.scope == Scope::Collection(index)
                        })
                        .collect();
                    if !visible.is_empty() {
                        ui.add_space(6.0);
                        source_caption(ui, "COLLECTIONS");
                    }
                    for (index, &color) in visible {
                        let name = self.library.config.collections[index].clone();
                        let scope = Scope::Collection(index);
                        let response = source_row(
                            ui,
                            &name,
                            Icon::Dot,
                            Some(color),
                            scope == self.library.query.scope,
                        );
                        if response.clicked() {
                            self.library.navigate(scope);
                            ui.close_kind(egui::UiKind::Menu);
                        }
                        if let Some(key) = response.dnd_release_payload::<AssetKey>() {
                            let already = self.library.collection_mask(&key) & (1 << index) != 0;
                            if !already {
                                self.library.toggle_collection(&key, index);
                            }
                        }
                        response.context_menu(|ui| {
                            let mut name = self.library.config.collections[index].clone();
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut name)
                                        .char_limit(28)
                                        .desired_width(145.0),
                                )
                                .changed()
                            {
                                self.library.config.collections[index] = name;
                                self.library.persist();
                            }
                        });
                    }
                    ui.add_space(6.0);
                    source_caption(ui, "PLACES");
                    for folder in self.library.config.folders.clone() {
                        let scope = Scope::Folder(folder.clone());
                        let name = folder.file_name().unwrap_or_default().to_string_lossy();
                        let response = source_row(
                            ui,
                            &name,
                            Icon::Folder,
                            None,
                            scope == self.library.query.scope,
                        )
                        .info_tip(folder.display().to_string());
                        if response.clicked() {
                            self.library.navigate(scope);
                            ui.close_kind(egui::UiKind::Menu);
                        }
                        response.context_menu(|ui| {
                            if text_button(ui, "Rescan folders").clicked() {
                                self.library.reindex();
                                ui.close();
                            }
                            if text_button(ui, "Remove from Places").clicked() {
                                self.library.remove_folder(&folder);
                                ui.close();
                            }
                        });
                    }
                    if source_row(ui, "Add folder…", Icon::Add, None, false).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.library.add_folder(path);
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if !self.library.config.searches.is_empty() {
                        ui.add_space(6.0);
                        source_caption(ui, "SAVED VIEWS");
                        for (i, item) in
                            self.library.config.searches.clone().into_iter().enumerate()
                        {
                            let response = source_row(ui, &item.name, Icon::Bookmark, None, false);
                            if response.clicked() {
                                self.library.load_label(i);
                                ui.close_kind(egui::UiKind::Menu);
                            }
                            response.context_menu(|ui| {
                                if text_button(ui, "Remove saved view").clicked() {
                                    self.library.config.searches.remove(i);
                                    self.library.persist();
                                    ui.close();
                                }
                            });
                        }
                    }
                });
        });
    }

    fn browser_results(&mut self, ui: &mut Ui, items: &[Asset], content: f32) -> f32 {
        ui.set_min_height(content);
        let top = ui.next_widget_position().y;
        let content_width = ui.available_width();
        ui.set_width(content_width);
        ui.horizontal(|ui| {
            ui.add_space(9.0);
            ui.add(
                egui::Label::new(
                    RichText::new(if self.library.indexing() {
                        "INDEXING…"
                    } else {
                        "NAME"
                    })
                    .size(11.5)
                    .color(control_skin::palette(ui.ctx()).ink(MUTED))
                    .strong(),
                )
                .truncate(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(9.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} items", items.len()))
                            .size(11.5)
                            .color(control_skin::palette(ui.ctx()).ink(MUTED)),
                    )
                    .truncate(),
                );
            });
        });
        let header_rule = library_rule(ui);
        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.5;
        let viewport_height = (content - (ui.next_widget_position().y - top)).max(1.0);
        let mut scroll = ScrollArea::vertical()
            .id_salt("library-results")
            .max_height(viewport_height)
            .auto_shrink([false, false]);
        if let Some(y) = self.library.result_scroll.take() {
            scroll = scroll.vertical_scroll_offset(y);
        }
        if items.is_empty() {
            scroll.show(ui, |ui| {
                let label = if self.library.indexing() {
                    "Scanning WAV files…"
                } else if self.library.query.scope == Scope::Samples
                    && self.library.config.folders.is_empty()
                {
                    "Add a folder in Places"
                } else {
                    "No matches"
                };
                ui.label(
                    RichText::new(label)
                        .color(control_skin::palette(ui.ctx()).ink(MUTED))
                        .size(11.0),
                );
            });
            return header_rule;
        }
        let result = scroll.show_rows(ui, RESULT_ROW, items.len(), |ui, rows| {
            for asset in &items[rows] {
                self.browser_asset_row(ui, asset);
            }
        });
        self.library.result_offset = result.state.offset.y;
        self.library.result_height = result.inner_rect.height();
        header_rule
    }

    fn browser_asset_row(&mut self, ui: &mut Ui, asset: &Asset) {
        let (r, response) = ui.allocate_exact_size(
            vec2(ui.available_width().max(1.0), RESULT_ROW),
            Sense::click_and_drag(),
        );
        let p = ui.painter();
        let selected = self.library.selected.as_ref() == Some(&asset.key);
        if selected || response.hovered() {
            let palette = control_skin::palette(ui.ctx());
            p.rect_filled(
                r,
                0,
                if selected {
                    palette.selected()
                } else {
                    palette.shell
                },
            );
        }
        let icon = match asset.key {
            AssetKey::Instrument(_) => Icon::Keys,
            AssetKey::Plugin(_) | AssetKey::PluginClass(..) => Icon::Plug,
            AssetKey::Builtin(index) => {
                if crate::core_library::DEVICES
                    .get(index)
                    .is_some_and(|device| device.midi)
                {
                    Icon::Notes
                } else {
                    Icon::Settings
                }
            }
            _ => Icon::Wave,
        };
        let ink = if asset.is_audio() { MINT } else { BLUE };
        icons::paint(p, r.left_center() + vec2(18.0, 0.0), icon, ink);
        let assigned = self.library.collection_mask(&asset.key);
        let label_x = r.right() - (assigned.count_ones() as f32 * 6.0 + 12.0);
        let label_rect =
            Rect::from_min_max(r.left_top() + vec2(32.0, 0.0), pos2(label_x, r.bottom()));
        library_name(p, label_rect, &asset.name, 12.5, TEXT);
        let mut x = r.right() - 12.0;
        for (i, color) in COLLECTION_INK.iter().enumerate() {
            if assigned & (1 << i) != 0 {
                p.circle_filled(pos2(x, r.center().y), 2.1, *color);
                x -= 6.0;
            }
        }
        if response.clicked() {
            ui.memory_mut(|m| m.request_focus(Id::new(RESULTS_ID)));
            let audition = asset.is_audio() || self.library.auto_preview;
            if !selected || !self.library.has_cue() {
                self.select_asset(asset.key.clone(), audition);
            } else if audition {
                self.library.play_preview(None);
            }
        }
        if response.double_clicked() {
            self.insert_asset(asset.key.clone(), None, None);
        }
        response.dnd_set_drag_payload(asset.key.clone());
        let response = if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            response
        } else {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        response.context_menu(|ui| {
            ui.label(
                RichText::new(format!("{} · {}", asset.name, asset.location))
                    .color(control_skin::palette(ui.ctx()).ink(MUTED)),
            );
            if text_button(ui, "Load into project").clicked() {
                self.insert_asset(asset.key.clone(), None, None);
                ui.close();
            }
            if !asset.key.is_plugin()
                && !matches!(asset.key, AssetKey::Builtin(_))
                && text_button(ui, "Audition").clicked()
            {
                self.select_asset(asset.key.clone(), true);
                ui.close();
            }
            if self.library.collection_key(&asset.key).is_some() {
                ui.menu_button("Collections", |ui| {
                    for (index, name) in self
                        .library
                        .config
                        .collections
                        .clone()
                        .into_iter()
                        .enumerate()
                    {
                        let mut value = assigned & (1 << index) != 0;
                        let digit = (index + 1) % NUM_COLLECTIONS;
                        if ui
                            .checkbox(&mut value, format!("{name}  [{digit}]"))
                            .changed()
                        {
                            self.library.toggle_collection(&asset.key, index);
                        }
                    }
                });
            }
            if asset.key.persistent() {
                if text_button(ui, "Edit tags").clicked() {
                    self.library.show_tags = true;
                    if !selected {
                        self.select_asset(asset.key.clone(), false);
                    }
                    ui.close();
                }
            }
        });
    }

    fn browser_shortcuts(&mut self, ui: &mut Ui, results: &[Asset]) {
        let focus = Id::new(RESULTS_ID);
        let rect = Rect::from_min_size(ui.min_rect().min, Vec2::ZERO);
        ui.interact(rect, focus, Sense::focusable_noninteractive());
        let key = |mods, key| {
            ui.input_mut(|i| i.modifiers.matches_exact(mods) && i.consume_key(mods, key))
        };
        let scope = ui.memory(|m| m.focused());
        if scope != Some(focus) && scope != Some(Id::new(SEARCH_ID)) {
            return;
        }
        if key(Modifiers::COMMAND, Key::OpenBracket) {
            self.library.history(false);
        }
        if key(Modifiers::COMMAND, Key::CloseBracket) {
            self.library.history(true);
        }
        if scope != Some(focus) {
            return;
        }
        let current = self
            .library
            .selected
            .as_ref()
            .and_then(|key| results.iter().position(|asset| &asset.key == key));
        let movement = if key(Modifiers::NONE, Key::ArrowDown) {
            Some(1_isize)
        } else if key(Modifiers::NONE, Key::ArrowUp) {
            Some(-1)
        } else {
            None
        };
        if let Some(delta) = movement
            && !results.is_empty()
        {
            let index = current
                .map_or(0, |i| i.saturating_add_signed(delta))
                .min(results.len() - 1);
            let pitch = RESULT_ROW + ui.spacing().item_spacing.y;
            let y = index as f32 * pitch;
            let offset = self.library.result_offset;
            if y < offset {
                self.library.result_scroll = Some(y);
            } else if y + pitch > offset + self.library.result_height {
                self.library.result_scroll =
                    Some((y + pitch - self.library.result_height).max(0.0));
            }
            self.select_asset(results[index].key.clone(), self.library.auto_preview);
        }
        if let Some(key_id) = self.library.selected.clone() {
            if key(Modifiers::SHIFT, Key::Enter) || key(Modifiers::NONE, Key::ArrowRight) {
                self.select_asset(key_id.clone(), true);
            } else if key(Modifiers::NONE, Key::Enter) {
                self.insert_asset(key_id.clone(), None, None);
            }
            if !results.iter().any(|asset| asset.key == key_id) {
                return;
            }
            let mut pressed_collections = Vec::new();
            ui.input_mut(|input| {
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                        && modifiers.matches_exact(Modifiers::NONE)
                        && let Some(index) =
                            COLLECTION_KEYS.iter().position(|shortcut| shortcut == key)
                    {
                        if !repeat {
                            pressed_collections.push(index);
                        }
                        false
                    } else {
                        true
                    }
                });
            });
            for index in pressed_collections {
                self.library.toggle_collection(&key_id, index);
            }
        }
    }

    fn browser_footer(&mut self, ui: &mut Ui, results: &[Asset]) {
        if self.library.show_tags {
            if let Some(key) = self.library.selected.clone() {
                let current = self
                    .library
                    .config
                    .labels
                    .get(&key)
                    .map_or_else(Vec::new, |labels| labels.tags.clone());
                let builtin = results
                    .iter()
                    .find(|asset| asset.key == key)
                    .map_or(String::new(), |asset| asset.tags.join("  ·  "));
                if key.persistent() {
                    ui.horizontal(|ui| {
                        let out = ui.add(
                            egui::TextEdit::singleline(&mut self.library.tag_input)
                                .hint_text("Add tag")
                                .desired_width((ui.available_width() - 102.0).max(65.0))
                                .char_limit(36),
                        );
                        if compact(ui, "Add", false).clicked()
                            || out.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            let tag = std::mem::take(&mut self.library.tag_input);
                            self.library.edit_tag(&key, &tag, false);
                        }
                        if !current.is_empty() {
                            ui.menu_button("Remove", |ui| {
                                for tag in &current {
                                    if text_button(ui, tag).clicked() {
                                        self.library.edit_tag(&key, tag, true);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(builtin)
                            .color(control_skin::palette(ui.ctx()).ink(MUTED))
                            .size(10.0),
                    )
                    .truncate(),
                );
            } else {
                caption(ui, "QUICK TAGS");
            }
            ui.separator();
        }
        if let Some(warning) = &self.library.warning {
            ui.add(
                egui::Label::new(RichText::new(warning).color(Color32::LIGHT_RED).size(10.0))
                    .truncate(),
            )
            .info_tip(warning);
        }
        ui.add_space((ui.available_height() - PREVIEW_HEIGHT).max(0.0));
        let preview_fill = control_skin::palette(ui.ctx()).recess();
        frame(preview_fill, 5, 4).corner_radius(CONTENT_RADIUS).show(ui, |ui| {
            ui.horizontal(|ui| {
                let palette = control_skin::palette(ui.ctx());
                let widgets = &mut ui.style_mut().visuals.widgets;
                for (visual, fill) in [
                    (&mut widgets.inactive, palette.shell),
                    (&mut widgets.hovered, palette.shell.gamma_multiply(1.18)),
                    (&mut widgets.active, palette.selected()),
                    (&mut widgets.open, palette.selected()),
                ] {
                    visual.bg_fill = fill;
                    visual.weak_bg_fill = fill;
                    visual.bg_stroke = Stroke::new(1.0_f32, palette.control_border());
                    visual.corner_radius = egui::CornerRadius::same(3);
                    visual.expansion = 0.0;
                }
                if ui.add_sized(vec2(43.0, icons::BUTTON_SIZE.y), centered_button(egui::Button::new("Auto").selected(self.library.auto_preview)))
                    .info_tip("Audition when navigating with the keyboard. Clicking a sample always plays it.")
                    .clicked()
                {
                    self.library.auto_preview = !self.library.auto_preview;
                    if self.library.persist_workspace {
                        crate::browser::save_workspace_value("auto-preview", &self.library.auto_preview.to_string());
                    }
                    if self.library.auto_preview
                        && let Some(key) = self.library.selected.clone()
                    {
                        self.select_asset(key, true);
                    } else {
                        self.library.stop_preview();
                    }
                }
                let playing = self.library.preview().is_some_and(|(_, at)| at.is_some());
                if icon_button(ui, if playing { Icon::Stop } else { Icon::Play }, playing,
                    self.library.selected.is_some(), if playing { "Stop preview" } else { "Play preview" }).clicked() {
                    if playing {
                        self.library.stop_preview();
                    } else if let Some(key) = self.library.selected.clone() {
                        self.select_asset(key, true);
                    }
                }
                self.preview_display(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let gain = ui.add_sized(
                        vec2(PREVIEW_GAIN_WIDTH, icons::BUTTON_SIZE.y),
                        egui::DragValue::new(&mut self.library.preview_gain)
                            .range(-60.0..=0.0)
                            .speed(0.12)
                            .fixed_decimals(0)
                            .suffix(" dB"),
                    )
                    .control_info("Preview Level", "Adjusts the Library audition level.")
                    .value_tip(format!("{:.0} dB", self.library.preview_gain));
                    if self.library.persist_workspace && (gain.drag_stopped() || gain.changed() && !gain.dragged()) {
                        crate::browser::save_workspace_value("preview-gain", &self.library.preview_gain.to_string());
                    }
                });
            });
        });
    }

    fn preview_display(&mut self, ui: &mut Ui) {
        let width =
            (ui.available_width() - PREVIEW_GAIN_WIDTH - ui.spacing().item_spacing.x).max(1.0);
        let (r, response) =
            ui.allocate_exact_size(vec2(width, icons::BUTTON_SIZE.y), Sense::click());
        let p = ui.painter().with_clip_rect(r);
        if let Some((clip, pos)) = self.library.preview() {
            let area = r.shrink2(vec2(3.0, 2.0));
            if !area.is_positive() {
                return;
            }
            if matches!(clip.source, Source::Audio { .. }) {
                audio_waveform(&p.with_clip_rect(area), area, clip, 120.0, MINT, 1.7);
            } else {
                block(
                    &p.with_clip_rect(area),
                    area,
                    clip,
                    BLUE,
                    false,
                    120.0,
                    1.0,
                    ARRANGEMENT_TITLE_HEIGHT,
                );
            }
            if let Some(at) = pos {
                let x = area.left() + area.width() * (at / clip.beats).clamp(0.0, 1.0) as f32;
                p.vline(x, area.y_range(), Stroke::new(1.0_f32, TEXT));
            }
            if response.clicked()
                && let Some(at) = response.interact_pointer_pos()
            {
                let phase = ((at.x - area.left()) / area.width()).clamp(0.0, 1.0);
                self.library
                    .play_preview(Some(clip.beats * f64::from(phase)));
            }
        } else {
            let (short, detail) = match self.library.selected {
                Some(AssetKey::Plugin(_) | AssetKey::PluginClass(..) | AssetKey::Builtin(_)) => {
                    ("Device", "Double-click or drag to load into Devices")
                }
                Some(_) => ("Loading", "Loading preview"),
                None => ("Preview", "Select a sound to audition"),
            };
            let font = FontId::proportional(10.5);
            let inner_width = (r.width() - 8.0).max(0.0);
            if let Some(label) = [detail, short]
                .into_iter()
                .map(|label| {
                    p.layout_no_wrap(
                        label.to_owned(),
                        font.clone(),
                        control_skin::palette(ui.ctx()).ink(MUTED),
                    )
                })
                .find(|label| label.size().x <= inner_width)
            {
                let at = r.center() - label.size() * 0.5;
                p.galley(at, label, control_skin::palette(ui.ctx()).ink(MUTED));
            }
            response.info_tip(detail);
        }
    }
}

fn library_rule(ui: &mut Ui) -> f32 {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), RULE_HEIGHT), Sense::hover());
    let p = ui.painter();
    let y = p.round_to_pixel_center(r.center().y);
    p.hline(
        ui.clip_rect().x_range(),
        y,
        Stroke::new(
            1.0 / p.pixels_per_point(),
            control_skin::palette(ui.ctx()).control_border(),
        ),
    );
    y
}

fn source_caption(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add_space(9.0);
        caption(ui, label);
    });
}

fn source_row(
    ui: &mut Ui,
    name: &str,
    icon: Icon,
    ink: Option<Color32>,
    selected: bool,
) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if response.hovered() || selected {
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(
            r,
            0,
            if selected {
                palette.selected()
            } else {
                palette.shell
            },
        );
    }
    icons::paint(
        p,
        r.left_center() + vec2(18.0, 0.0),
        icon,
        ink.unwrap_or(MUTED),
    );
    let label = Rect::from_min_max(
        r.left_top() + vec2(31.0, 0.0),
        r.right_bottom() - vec2(9.0, 0.0),
    );
    library_name(p, label, name, 12.0, if selected { TEXT } else { MUTED });
    response
}

fn library_name(p: &Painter, rect: Rect, label: &str, size: f32, color: Color32) {
    let color = control_skin::palette(p.ctx()).ink(color);
    let rect = rect.intersect(p.clip_rect());
    if !rect.is_positive() {
        return;
    }
    let mut job = egui::text::LayoutJob::simple(
        label.into(),
        FontId::proportional(size),
        color,
        rect.width(),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    let scale = p.pixels_per_point();
    let y = ((rect.center().y - galley.size().y * 0.5) * scale).round() / scale;
    p.with_clip_rect(rect)
        .galley(pos2(rect.left(), y), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use egui::{Event, PointerButton, RawInput};

    #[test]
    fn collection_shortcuts_toggle_focused_results_and_ignore_search_and_repeat() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let assets = app.library.results(&app.project, 0);
        let sample = assets
            .iter()
            .find(|asset| matches!(asset.key, AssetKey::Region(..)))
            .unwrap();
        app.library.selected = Some(sample.key.clone());
        let key_event = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let pass = |app: &mut Workstation, focus, events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    ctx.memory_mut(|memory| memory.request_focus(Id::new(focus)));
                    egui::CentralPanel::default()
                        .show(ctx, |ui| app.browser_shortcuts(ui, &assets));
                },
            );
        };
        pass(&mut app, SEARCH_ID, vec![key_event(Key::Num8, true)]);
        assert_eq!(app.library.collection_mask(&sample.key), 0);
        pass(
            &mut app,
            RESULTS_ID,
            vec![key_event(Key::Num8, false), key_event(Key::Num0, true)],
        );
        assert_eq!(app.library.collection_mask(&sample.key), 1 << 9);
        pass(&mut app, RESULTS_ID, vec![key_event(Key::Num0, true)]);
        assert_eq!(app.library.collection_mask(&sample.key), 1 << 9);
        pass(
            &mut app,
            RESULTS_ID,
            vec![key_event(Key::Num0, false), key_event(Key::Num0, true)],
        );
        assert_eq!(app.library.collection_mask(&sample.key), 0);
    }

    #[test]
    fn preview_gain_hover_fits_the_narrow_library_and_uses_its_control_border() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.library_width = Some(222.0);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 720.0));
        let run = |app: &mut Workstation, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            )
        };
        let idle = run(&mut app, vec![]);
        let gain = idle
            .shapes
            .iter()
            .find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else {
                    return None;
                };
                text.galley
                    .text()
                    .contains("14 dB")
                    .then(|| text.pos + text.galley.size() * 0.5)
            })
            .expect("preview gain label");
        let _ = run(&mut app, vec![Event::PointerMoved(gain)]);
        let hover = run(&mut app, vec![Event::PointerMoved(gain)]);
        assert!(hover.shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Rect(frame) if frame.rect.contains(gain)
                && (60.0..=68.0).contains(&frame.rect.width())
                && frame.stroke.color == control_skin::palette(&ctx).control_border()
                && clipped.clip_rect.contains_rect(frame.rect))
        }));
    }

    #[test]
    #[ignore = "requires an audio output device"]
    fn clicking_a_sample_auditions_it_with_auto_preview_off() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::empty(), None, String::new());
        app.library.preview_gain = -50.0;
        assert!(!app.library.auto_preview);
        let asset = Asset {
            key: AssetKey::CoreSample(7),
            name: "Foundry Sub Drop".into(),
            location: "Core Library".into(),
            tags: Vec::new(),
        };
        let mut pass = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 180.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.browser_asset_row(ui, &asset);
                        });
                },
            );
        };
        let point = pos2(48.0, 13.0);
        pass(vec![Event::PointerMoved(point)]);
        for pressed in [true, false] {
            pass(vec![Event::PointerButton {
                pos: point,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert_eq!(app.library.selected.as_ref(), Some(&asset.key));
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
        while !app
            .library
            .preview()
            .is_some_and(|(_, beat)| beat.is_some_and(|beat| beat > 0.0))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "Sample preview did not start"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
