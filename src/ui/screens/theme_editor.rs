//! Screen 12: Theme Editor.
//!
//! Edits the active theme's tokens in place and applies them to the running
//! application immediately. Export writes the same JSON the importer validates,
//! so a saved file always round-trips.

use egui::{Color32, FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::theme::{Class, Rgba, Theme, ThemeStore};
use crate::ui::widgets::{self, ButtonKind};

#[derive(Default)]
pub struct EditorState {
    pub rename_buffer: Option<String>,
    /// Texture cache for the real board preview.
    pieces: PieceArt,
    pub import_open: bool,
    pub import_text: String,
    pub export_open: bool,
    pub export_text: String,
    pub last_error: Option<String>,
    /// Off-thread JSON export/import work plus its visible loading label.
    export_job: Option<crate::jobs::Job<Result<String, String>>>,
    import_job: Option<crate::jobs::Job<Result<Theme, String>>>,
    pub busy: Option<&'static str>,
}

/// Accessors so the token grid stays declarative and every token named in the
/// specification is exposed exactly once.
type TokenAccessor = (&'static str, fn(&mut Theme) -> &mut Rgba);

fn core_tokens() -> Vec<TokenAccessor> {
    vec![
        ("Background", |t| &mut t.bg),
        ("Surface", |t| &mut t.surface),
        ("Glass tint", |t| &mut t.glass_tint),
        ("Glass border", |t| &mut t.glass_border),
        ("Accent", |t| &mut t.accent),
        ("Accent highlight", |t| &mut t.accent_highlight),
        ("Accent deep", |t| &mut t.accent_deep),
        ("Text", |t| &mut t.text),
        ("Text dim", |t| &mut t.text_dim),
        ("Board light", |t| &mut t.board_light),
        ("Board dark", |t| &mut t.board_dark),
        ("Highlight", |t| &mut t.highlight),
        ("Good", |t| &mut t.good),
        ("Warn", |t| &mut t.warn),
        ("Bad", |t| &mut t.bad),
    ]
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let locale = app.locale;
    let mut state = app.take_editor_state();
    pump_editor_jobs(app, &mut state, ui.ctx());

    page_header(
        ui,
        &theme,
        "Appearance",
        locale.pick(
            "Every colour, glass and geometry token in one place. Changes apply live.",
            "Every color, glass and geometry token in one place. Changes apply live.",
        ),
        |ui| {
            widgets::chip(
                ui,
                &theme,
                if theme.builtin { "preset" } else { "custom" },
                theme.text_dim.c(),
            );
        },
    );

    // Theme selector row.
    widgets::card(ui, &theme, 16.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            let names: Vec<String> = app.themes.themes.iter().map(|t| t.name.clone()).collect();
            let mut active = app.themes.active;
            let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
            if widgets::segmented(
                ui,
                &theme,
                egui::Id::unique("editor-theme"),
                &refs,
                &mut active,
            ) {
                app.themes.set_active(active);
                apply_and_save(app, ui.ctx());
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &theme, "Duplicate", ButtonKind::Secondary).clicked() {
                let mut copy = app.themes.current().clone();
                copy.name = format!("{} copy", copy.name);
                copy.builtin = false;
                app.themes.themes.push(copy);
                app.themes.active = app.themes.themes.len() - 1;
                apply_and_save(app, ui.ctx());
            }
            if widgets::button(ui, &theme, "Rename", ButtonKind::Ghost).clicked() {
                state.rename_buffer = Some(app.themes.current().name.clone());
            }
            if widgets::button(ui, &theme, "Export JSON", ButtonKind::Ghost).clicked() {
                let current = app.themes.current().clone();
                state.busy = Some("Exporting theme JSON…");
                let failed = locale.pick("serialisation failed", "serialization failed");
                state.export_job = Some(app.io_job(move || {
                    serde_json::to_string_pretty(&current).map_err(|e| format!("{failed}: {e}"))
                }));
                pump_editor_jobs(app, &mut state, ui.ctx());
            }
            if widgets::button(ui, &theme, "Import JSON", ButtonKind::Ghost).clicked() {
                state.import_open = true;
                state.last_error = None;
            }
        });
        if let Some(mut buf) = state.rename_buffer.clone() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::text_field_sized(ui, &theme, &mut buf, "Theme name", false, 220.0);
                if widgets::button(ui, &theme, "Save name", ButtonKind::Primary).clicked() {
                    if app.themes.active < 2 {
                        app.toast("Shipped presets cannot be renamed. Duplicate first", true);
                    } else {
                        let t = &mut app.themes.themes[app.themes.active];
                        t.name = buf.trim().to_string();
                        apply_and_save(app, ui.ctx());
                    }
                    state.rename_buffer = None;
                }
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    state.rename_buffer = None;
                }
            });
        }
        if let Some(err) = &state.last_error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        }
        if let Some(label) = state.busy {
            ui.add_space(6.0);
            ui.label(
                RichText::new(label)
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);

    // Preview and token grid side by side.
    let total = ui.available_width();
    let preview_w = (total * 0.36).clamp(300.0, 420.0);
    let grid_w = total - preview_w - widgets::GAP;

    let mut edited = app.themes.current().clone();
    let mut dirty = false;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(grid_w);
            widgets::card(ui, &theme, 18.0, |ui| {
                widgets::section_label(ui, &theme, locale.pick("Colour tokens", "Color tokens"));
                ui.add_space(10.0);
                egui::Grid::new("token-grid")
                    .num_columns(2)
                    .spacing(vec2(18.0, 8.0))
                    .min_col_width(150.0)
                    .show(ui, |ui| {
                        for (label, get) in core_tokens() {
                            let token = get(&mut edited);
                            let mut c = token.c();
                            ui.label(
                                RichText::new(label)
                                    .font(FontId::proportional(12.0))
                                    .color(theme.text_dim.c()),
                            );
                            ui.horizontal(|ui| {
                                if ui.color_edit_button_srgba(&mut c).changed() {
                                    let mut next = from_color32(c);
                                    if label == "Background" {
                                        next = next.clamped_background();
                                    }
                                    *token = next;
                                    dirty = true;
                                }
                                let mut hex = token.to_hex();
                                if let Some(v) = hex_field(ui, &theme, &hex) {
                                    if let Some(parsed) = Rgba::from_hex(&v) {
                                        let next = if label == "Background" {
                                            parsed.clamped_background()
                                        } else {
                                            parsed
                                        };
                                        *token = next;
                                        dirty = true;
                                    }
                                    hex = v;
                                }
                                let _ = hex;
                            });
                            ui.end_row();
                        }
                    });

                ui.add_space(10.0);
                widgets::section_label(ui, &theme, locale.pick("Move classification colours", "Move classification colors"));
                ui.add_space(8.0);
                egui::Grid::new("class-grid")
                    .num_columns(2)
                    .spacing(vec2(18.0, 6.0))
                    .min_col_width(150.0)
                    .show(ui, |ui| {
                        for class in Class::ALL {
                            let idx = Class::ALL.iter().position(|c| *c == class).unwrap();
                            let token = &mut edited.class[idx];
                            let mut c = token.c();
                            ui.label(
                                RichText::new(class.label())
                                    .font(FontId::proportional(12.0))
                                    .color(theme.text_dim.c()),
                            );
                            ui.horizontal(|ui| {
                                if ui.color_edit_button_srgba(&mut c).changed() {
                                    *token = from_color32(c);
                                    dirty = true;
                                }
                                widgets::chip(ui, &theme, class.label(), token.c());
                            });
                            ui.end_row();
                        }
                    });
            });

            ui.add_space(widgets::GAP);

            widgets::card(ui, &theme, 18.0, |ui| {
                widgets::section_label(ui, &theme, "Material and geometry");
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Glass intensity")
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
                if ui
                    .add(egui::Slider::new(&mut edited.glass_strength, 0.0..=1.0).show_value(true))
                    .changed()
                {
                    dirty = true;
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Corner roundness")
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
                if ui
                    .add(egui::Slider::new(&mut edited.radius, 0.0..=8.0).step_by(2.0).text("pt"))
                    .changed()
                {
                    dirty = true;
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "The board below is the live board widget, drawing the bundled Cburnett pieces with this theme's tokens.",
                    )
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            });
        });

        ui.add_space(widgets::GAP);

        ui.vertical(|ui| {
            ui.set_width(preview_w);
            preview(&edited, &mut state.pieces, ui);
        });
    });

    if dirty {
        let idx = app.themes.active;
        if idx < 2 {
            // Editing a shipped preset forks it, so presets stay pristine.
            let mut fork = edited.clone();
            fork.name = format!("{} custom", fork.name);
            fork.builtin = false;
            app.themes.themes.push(fork);
            app.themes.active = app.themes.themes.len() - 1;
            app.toast("Preset forked into a custom theme", false);
        } else {
            app.themes.themes[idx] = edited.clone();
        }
        apply_and_save(app, ui.ctx());
    }

    // Export / import dialogs.
    if state.export_open {
        let mut open = true;
        egui::Window::new("Export theme")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new("Copy this JSON or save it as a .json file.")
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(6.0);
                let width = ui.available_width();
                widgets::text_area(
                    ui,
                    &theme,
                    &mut state.export_text,
                    18,
                    fonts::mono(11.0),
                    width,
                );
                ui.horizontal(|ui| {
                    if widgets::button(ui, &theme, "Copy", ButtonKind::Primary).clicked() {
                        ui.ctx().copy_text(state.export_text.clone());
                        app.toast("Theme JSON copied", false);
                    }
                });
            });
        if !open {
            state.export_open = false;
        }
    }

    if state.import_open {
        let mut open = true;
        let mut import = std::mem::take(&mut state.import_text);
        egui::Window::new("Import theme")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new("Paste a theme JSON file. It is validated before it is applied.")
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(6.0);
                let width = ui.available_width();
                widgets::text_area(ui, &theme, &mut import, 14, fonts::mono(11.0), width);
                ui.horizontal(|ui| {
                    if widgets::button(ui, &theme, "Validate and import", ButtonKind::Primary)
                        .clicked()
                    {
                        let text = import.clone();
                        state.busy = Some("Validating theme JSON…");
                        state.import_job = Some(app.io_job(move || {
                            let mut t = serde_json::from_str::<Theme>(&text)
                                .map_err(|e| format!("Invalid theme JSON: {e}"))?;
                            t.validate()?;
                            t.builtin = false;
                            Ok(t)
                        }));
                    }
                });
            });
        if !open {
            state.import_open = false;
        }
        state.import_text = import;
    }

    pump_editor_jobs(app, &mut state, ui.ctx());
    app.store_editor_state(state);
}

/// Small preview card that renders real widgets with the edited tokens.
fn preview(theme: &Theme, pieces: &mut PieceArt, ui: &mut egui::Ui) {
    widgets::card(ui, theme, 16.0, |ui| {
        widgets::section_label(ui, theme, "Live preview");
        ui.add_space(10.0);
        ui.label(
            RichText::new("Theme preview")
                .font(fonts::heading(19.0))
                .color(theme.text.c()),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Accent, text and surface tokens")
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let _ = widgets::button(ui, theme, "Primary", ButtonKind::Primary);
            let _ = widgets::button(ui, theme, "Secondary", ButtonKind::Secondary);
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            widgets::chip(ui, theme, "Best", theme.class_color(Class::Best));
            widgets::chip(ui, theme, "Blunder", theme.class_color(Class::Blunder));
            widgets::chip(ui, theme, "Book", theme.class_color(Class::Book));
        });
        ui.add_space(12.0);

        let size = (ui.available_width() - 8.0).min(220.0);
        // The same widget the Live Game uses, on the start position: real
        // pieces, real coordinates, this theme's board colours.
        let game = crate::chess_core::Game::new();
        let mut board_state = crate::ui::board::BoardState::default();
        let _ = crate::ui::board::show(
            ui,
            theme,
            pieces,
            &game,
            false,
            size,
            &mut board_state,
            &crate::ui::board::BoardOverlay::default(),
            crate::ui::board::Mode::Locked,
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new("Start position · bundled Cburnett pieces · live tokens")
                .font(FontId::proportional(10.0))
                .color(theme.text_dim.c()),
        );
    });
}

fn hex_field(ui: &mut egui::Ui, theme: &Theme, current: &str) -> Option<String> {
    let mut buf = current.to_string();
    let resp = widgets::text_field_sized(ui, theme, &mut buf, "", false, 78.0);
    if resp.changed() { Some(buf) } else { None }
}

fn from_color32(c: Color32) -> Rgba {
    Rgba([c.r(), c.g(), c.b(), c.a()])
}

fn apply_and_save(app: &mut App, ctx: &egui::Context) {
    app.themes.apply(ctx);
    app.persist_theme_async();
    ctx.request_repaint();
}

/// Apply finished off-thread JSON export/import work.
fn pump_editor_jobs(app: &mut App, state: &mut EditorState, ctx: &egui::Context) {
    if let Some(job) = state.export_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.export_job = None;
        state.busy = None;
        match result {
            Ok(text) => {
                state.export_text = text;
                state.export_open = true;
            }
            Err(e) => state.last_error = Some(e),
        }
    }
    if let Some(job) = state.import_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.import_job = None;
        state.busy = None;
        match result {
            Ok(t) => {
                app.themes.themes.push(t);
                app.themes.active = app.themes.themes.len() - 1;
                apply_and_save(app, ctx);
                app.toast("Theme imported", false);
                state.import_open = false;
                state.import_text.clear();
                state.last_error = None;
            }
            Err(e) => state.last_error = Some(e),
        }
    }
}

/// Re-exported so the editor can be opened directly from other screens later.
pub fn _store_hint(_: &ThemeStore) {}

/// Placeholder so the route table can reference the editor without a cycle.
pub const _ROUTE: Route = Route::ThemeEditor;
