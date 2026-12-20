//! Screen 10: Settings.
//!
//! Sections follow the reference. Engine budgets, performance and appearance
//! are wired to the persisted configuration; sections whose subsystems land in
//! later steps state that plainly instead of showing dead controls.

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::ui::widgets::{self, ButtonKind};

/// Result of an off-thread piece-set import or reset.
pub enum SettingsOutcome {
    Imported {
        dir: std::path::PathBuf,
        sources: crate::assets::pieces::PieceSources,
    },
    Reset,
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();

    page_header(
        ui,
        &theme,
        "Settings",
        "Engine, performance, board, pieces, sounds, account and legal.",
        |_ui| {},
    );

    // Tab bar persisted per profile.
    let mut tab = app
        .db
        .get_setting(app.active_profile, "ui.settings_tab")
        .ok()
        .flatten()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let labels = [
        "General",
        "Engine",
        "Performance",
        "Appearance",
        "Account",
        "Keyboard",
        "About & legal",
        "Endgames",
        "Data",
    ];
    if widgets::segmented(
        ui,
        &theme,
        egui::Id::unique("settings-tabs"),
        &labels,
        &mut tab,
    ) {
        app.persist_setting(app.active_profile, "ui.settings_tab", tab.to_string());
    }
    ui.add_space(16.0);

    match tab {
        0 => general(app, ui),
        1 => engine(app, ui),
        2 => performance(app, ui),
        3 => appearance(app, ui),
        4 => account(app, ui),
        5 => keyboard(ui, &theme, app.locale),
        6 => about(app, ui),
        7 => endgames(app, ui),
        8 => data_tab(app, ui),
        _ => about(app, ui),
    }
}

fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (MB * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} bytes")
    }
}

/// Endgames tab: optional Syzygy tablebase manager.
fn endgames(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let mut sy = std::mem::take(&mut app.syzygy);
    if !sy.loaded {
        sy.start_load(app);
    }
    sy.poll();

    let mut reload = false;
    let mut save_reload = false;
    let mut download = false;
    let mut pause = false;
    let mut verify = false;
    let mut ask_delete = false;
    let mut confirm_delete = false;
    let mut cancel_delete = false;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Endgame tablebases");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Syzygy tables let the endgame drills judge moves with perfect defence. The optional 3 to 5 piece set is about 1 GB. It is downloaded one file at a time, can be paused and resumed, and every finished file is checked against the published SHA-256 hash.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let status = sy.status.clone().unwrap_or_default();
            let label = status.state_label();
            let colour = if status.fully_verified() {
                theme.good.c()
            } else if label == "NOT VERIFIED" {
                theme.warn.c()
            } else {
                theme.text_dim.c()
            };
            widgets::chip(ui, &theme, label, colour);
            if status.expected > 0 {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{} of {} files", status.present, status.expected),
                    theme.text_dim.c(),
                );
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{} on disk", format_bytes(status.bytes_on_disk)),
                    theme.text_dim.c(),
                );
            } else {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{} files on disk", status.present),
                    theme.text_dim.c(),
                );
            }
            if let Some(plan) = sy.plan.as_ref() {
                let total: u64 = plan.iter().map(|f| f.size).sum();
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{} to download", format_bytes(total)),
                    theme.text_dim.c(),
                );
            }
            if !sy.base_saved.is_empty() {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Source: {}", sy.base_saved),
                    theme.text_dim.c(),
                );
            }
        });
        ui.add_space(12.0);
        widgets::section_label(ui, &theme, "Source");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 260.0).max(200.0);
            widgets::text_field_sized(
                ui,
                &theme,
                &mut sy.base_url,
                "Tablebase base URL",
                false,
                width,
            );
            if widgets::button(ui, &theme, "Save and reload", ButtonKind::Secondary).clicked() {
                save_reload = true;
            }
            if widgets::button(ui, &theme, "Reload list", ButtonKind::Ghost).clicked() {
                reload = true;
            }
        });
        ui.label(
            RichText::new(
                "The official list is fetched from this base URL. A mirror must use the same folder layout and published hashes.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );

        ui.add_space(12.0);
        widgets::divider(ui, &theme);
        ui.add_space(12.0);
        widgets::section_label(ui, &theme, "Download and verify");
        ui.add_space(6.0);
        if let Some(handle) = sy.download.as_ref() {
            let progress = handle
                .progress
                .lock()
                .map(|p| p.clone())
                .unwrap_or_default();
            let fraction = if progress.bytes_total > 0 {
                progress.bytes_done as f32 / progress.bytes_total as f32
            } else {
                0.0
            };
            widgets::progress(ui, &theme, fraction, 8.0);
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{}: {} of {} ({} of {})",
                    if progress.phase.is_empty() {
                        "Downloading"
                    } else {
                        progress.phase.as_str()
                    },
                    progress.file,
                    progress.file_total,
                    format_bytes(progress.bytes_done),
                    format_bytes(progress.bytes_total),
                ))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(8.0);
            if widgets::button(ui, &theme, "Pause", ButtonKind::Secondary).clicked() {
                pause = true;
            }
        } else {
            let has_plan = sy.plan.is_some();
            let status = sy.status.clone().unwrap_or_default();
            let label = if status.present > 0 && !status.complete() {
                "Resume download"
            } else if status.complete() {
                "Download again"
            } else {
                "Download 3 to 5 piece tables"
            };
            if has_plan {
                if widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                    download = true;
                }
            } else if widgets::disabled_button(ui, &theme, label).clicked() {
                // Disabled until the official file list is available.
            }
            if status.present == 0 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "No tables are installed yet. Endgame drills will ask for them instead of guessing.",
                    )
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            }
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let can_verify = sy.plan.is_some() && sy.verify_job.is_none() && sy.download.is_none();
            if can_verify {
                if widgets::button(ui, &theme, "Verify SHA-256", ButtonKind::Secondary).clicked() {
                    verify = true;
                }
            } else if widgets::disabled_button(ui, &theme, "Verify SHA-256").clicked() {
                // Nothing to verify until the file list and files are present.
            }
            if sy.confirm_delete {
                if widgets::button(ui, &theme, "Delete anyway", ButtonKind::Danger).clicked() {
                    confirm_delete = true;
                }
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    cancel_delete = true;
                }
            } else if widgets::button(ui, &theme, "Delete tables", ButtonKind::Danger).clicked() {
                ask_delete = true;
            }
        });
        if sy.confirm_delete {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Deleting removes every downloaded table file and the verified list from the app data folder. Profiles, courses and progress are not touched.",
                )
                .font(FontId::proportional(11.0))
                .color(theme.warn.c()),
            );
        }
        if let Some(notice) = sy.notice.as_ref() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(notice.as_str())
                    .font(FontId::proportional(11.5))
                    .color(theme.good.c()),
            );
        }
        if let Some(error) = sy.error.as_ref() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(error.as_str())
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        }
    });

    if ask_delete {
        sy.confirm_delete = true;
    }
    if cancel_delete {
        sy.confirm_delete = false;
    }
    if confirm_delete {
        sy.confirm_delete = false;
        sy.start_delete(app);
    }
    if save_reload {
        sy.error = None;
        sy.notice = None;
        sy.reload_with_url(app);
    }
    if reload {
        sy.error = None;
        sy.notice = None;
        sy.start_load(app);
    }
    if download {
        sy.start_download(app);
    }
    if pause {
        sy.pause();
    }
    if verify {
        sy.start_verify(app);
    }
    app.syzygy = sy;
}

/// Data tab: local storage location, backups, profile export/import and
/// deleting the active profile's local data.
fn data_tab(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let profile = app.active_profile().cloned();
    let memory = app.db_path == std::path::Path::new(":memory:");
    let dir = if memory {
        crate::app::data_dir()
    } else {
        app.db_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(crate::app::data_dir)
    };
    let busy = app.data.job.is_some();
    let busy_label = app.data.busy;
    let message = app.data.message.clone();
    let error = app.data.error.clone();
    let backups = if memory {
        Vec::new()
    } else {
        crate::data::safety::list_backups(&app.db_path)
    };

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Local data");
        ui.add_space(8.0);
        ui.label(
            RichText::new("Data folder")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(dir.display().to_string())
                    .font(fonts::mono(11.0))
                    .color(theme.text.c()),
            )
            .selectable(true),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Games, reviews, settings and automatic backups are stored in this per-user folder, never in the install directory. Nothing is sent anywhere during play.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        if widgets::button(ui, &theme, "Open folder", ButtonKind::Secondary).clicked()
            && let Err(e) = crate::data::safety::open_folder(&dir)
        {
            app.toast(format!("Could not open the data folder: {e}"), true);
        }
        ui.add_space(12.0);
        widgets::divider(ui, &theme);
        ui.add_space(12.0);
        ui.label(
            RichText::new(format!(
                "Automatic backups: {} kept (one per day and before every schema update).",
                backups.len()
            ))
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Profile backup");
        ui.add_space(6.0);
        let ulabel = profile
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Profile".into());
        ui.label(
            RichText::new(format!(
                "Export “{ulabel}” to a single file (PGN games plus settings JSON) or import a previously exported profile as a new local profile. Account tokens are never included in an export."
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &theme, "Export profile", ButtonKind::Secondary).clicked()
                    && let Some(p) = profile.as_ref()
                {
                    let slug: String = p
                        .name
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                        .collect();
                    let slug = slug.trim_matches('-').to_string();
                    let default_name = format!(
                        "{}-chesstle.json",
                        if slug.is_empty() { "profile" } else { &slug }
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Export profile")
                        .set_file_name(default_name)
                        .add_filter("Chesstle profile", &["json"])
                        .save_file()
                    {
                        app.export_profile(path, ui.ctx());
                    }
                }
                if widgets::button(ui, &theme, "Import profile", ButtonKind::Secondary).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Import profile")
                        .add_filter("Chesstle profile", &["json"])
                        .pick_file()
                {
                    app.import_profile(path, ui.ctx());
                }
            });
        });
        if let Some(label) = busy_label {
            ui.add_space(8.0);
            ui.label(
                RichText::new(label)
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        if let Some(msg) = message {
            ui.add_space(8.0);
            ui.label(
                RichText::new(msg)
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
        }
        if let Some(err) = error {
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::new(1.0, theme.border.c()))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(err)
                            .font(FontId::proportional(11.5))
                            .color(theme.text.c()),
                    );
                });
        }
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Delete local data");
        ui.add_space(6.0);
        let Some(p) = profile.clone() else {
            ui.label(
                RichText::new("No profile is selected.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        };
        ui.label(
            RichText::new(format!(
                "Deletes the active profile “{}” and all of its games, reviews and settings on this computer. Other local profiles are not touched. Account tokens for this profile are removed from the credential store; deleting your online account is a separate action in Settings > Account.",
                p.name
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        if !app.data.delete_prompt {
            if widgets::button(ui, &theme, "Delete all local data", ButtonKind::Danger).clicked() {
                app.data.delete_prompt = true;
                app.data.delete_text.clear();
            }
        } else {
            ui.label(
                RichText::new("Type DELETE to confirm.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
            ui.add_space(6.0);
            let mut text = app.data.delete_text.clone();
            let resp = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(180.0)
                    .hint_text("DELETE"),
            );
            if resp.changed() {
                app.data.delete_text = text;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let confirmed = app.data.delete_text.trim() == "DELETE";
                ui.add_enabled_ui(confirmed, |ui| {
                    if widgets::button(ui, &theme, "Delete all local data", ButtonKind::Danger)
                        .clicked()
                    {
                        app.delete_active_profile(ui.ctx());
                    }
                });
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    app.data.delete_prompt = false;
                    app.data.delete_text.clear();
                }
            });
        }
    });
}

/// About tab: app identity, Terms of Use and Privacy summaries. The full
/// drafts live in `docs/TERMS.md` and `docs/PRIVACY.md`.
fn about(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "About Chesstle");
        ui.add_space(8.0);
        ui.label(
            RichText::new(crate::version::display())
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Local desktop chess trainer. Games, reviews and settings stay on this machine.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        widgets::chip(ui, &theme, "GNU GPL v3.0", theme.text_dim.c());
    });

    ui.add_space(widgets::GAP);

    let section_id = egui::Id::unique("about-section");
    let mut section = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_default::<usize>(section_id));
    widgets::segmented(
        ui,
        &theme,
        egui::Id::unique("about-tabs"),
        &["Terms of Use", "Privacy"],
        &mut section,
    );
    ui.ctx().data_mut(|d| d.insert_temp(section_id, section));
    ui.add_space(widgets::GAP);

    let (title, lines) = if section == 0 {
        (
            "Terms of Use",
            &[
                "Chesstle is free software under the GNU GPL v3.0. You may use, study, share and modify it under that licence.",
                "Provided as is, without warranty. The authors are not liable for data loss or other damages to the extent the licence allows.",
                "Stockfish, the bundled fonts and the chess pieces keep their own licences, listed in THIRD-PARTY.md.",
                "Chess.com and Lichess are independent services. Chesstle is not affiliated with or endorsed by either. You are responsible for using their interfaces within their terms.",
                "This summary is a draft for legal review. The full text lives in docs/TERMS.md and the controlling licence is LICENSE.",
            ][..],
        )
    } else {
        (
            "Privacy",
            &[
                "Chesstle stores your profiles, games, reviews, themes and settings in a local SQLite database on this machine. There is no telemetry, analytics, advertising or crash reporting.",
                "Games work offline. Optional account sign-in with Clerk, optional Lichess login and the Chess.com/Lichess imports are the only network features, and nothing is fetched at launch.",
                "Account tokens are kept in the system credential store (with an owner-only file fallback), never in the database, never logged, and sent only to the service that issued them. Signing out or disconnecting removes them.",
                "Automatic backups are written to the backups folder in the app data directory and the last seven are kept. Export or import a profile from Settings > Data, or delete the active profile's local data there.",
                "This summary is a draft for legal review. The full text lives in docs/PRIVACY.md.",
            ][..],
        )
    };
    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, title);
        ui.add_space(8.0);
        for line in lines {
            ui.label(
                RichText::new(*line)
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(4.0);
        }
    });
}

/// Read-only list of every shortcut, rendered from the same table the
/// cheat-sheet uses.
fn keyboard(ui: &mut egui::Ui, theme: &crate::theme::Theme, locale: crate::locale::Locale) {
    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Keyboard shortcuts");
        ui.add_space(4.0);
        ui.label(
            RichText::new("Read-only. These keys work anywhere without clicking the board first.")
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        crate::shortcuts::render_keyboard_list(ui, theme, locale);
    });
}

fn general(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let mut reduce = app.perf.reduced_motion;
    let mut anim = app.perf.animations;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Interface");
        ui.add_space(8.0);
        if widgets::toggle(ui, &theme, &mut reduce, "Respect reduced motion").changed() {
            app.perf.reduced_motion = reduce;
            app.persist_perf();
        }
        ui.label(
            RichText::new(
                "Disables non-essential motion. Board and evaluation updates still apply.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        if widgets::toggle(ui, &theme, &mut anim, "Piece and panel animations").changed() {
            app.perf.animations = anim;
            app.persist_perf();
        }
        ui.add_space(14.0);
        widgets::divider(ui, &theme);
        ui.add_space(14.0);
        widgets::section_label(ui, &theme, "Interface scale");
        ui.add_space(4.0);
        let mut scale = ui.ctx().zoom_factor();
        let readout = format!("{scale:.2}");
        let resp = widgets::slider(ui, &theme, &mut scale, 0.85..=1.5, 0.05, &readout);
        if resp.changed() {
            ui.ctx().set_zoom_factor(scale);
            app.persist_setting(app.active_profile, "ui.zoom", format!("{scale:.2}"));
        }
        ui.label(
            RichText::new(
                "Scales every panel, board and font together. Text contrast is unaffected.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Gameplay");
        ui.add_space(8.0);
        ui.label(
            RichText::new("Bot think delay")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        let mut index = crate::engine::ThinkDelay::ALL
            .iter()
            .position(|d| *d == app.bot_think_delay)
            .unwrap_or(1);
        let labels: Vec<&str> = crate::engine::ThinkDelay::ALL
            .iter()
            .map(|d| d.label())
            .collect();
        if widgets::segmented(
            ui,
            &theme,
            egui::Id::unique("bot-think-delay"),
            &labels,
            &mut index,
        ) {
            app.bot_think_delay = crate::engine::ThinkDelay::ALL[index];
            app.persist_setting(
                app.active_profile,
                "game.think_delay",
                app.bot_think_delay.key(),
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "A short human-like pause before the bot starts thinking, capped at 1.5 s. Obvious recaptures still reply almost immediately.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

fn engine(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let mut upd = std::mem::take(&mut app.engine_update);
    upd.poll(app);
    let current_info = app.engine.engine_info().cloned();
    let current_version = current_info
        .as_ref()
        .map(|info| info.name_and_version().1)
        .unwrap_or_default();
    let mut check_clicked = false;
    let mut download_clicked = false;
    let mut rollback_clicked = false;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Stockfish");
        ui.add_space(8.0);
        match &app.engine_status {
            crate::app::EngineStatus::Found { path, label } => {
                ui.label(
                    RichText::new(label)
                        .font(fonts::heading(15.0))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                widgets::mono(ui, &theme, path, 11.0, Some(theme.text_dim.c()));
                ui.add_space(8.0);
                match app.engine.engine_info() {
                    Some(info) => {
                        widgets::chip(
                            ui,
                            &theme,
                            &format!(
                                "UCI ready · {} options advertised",
                                app.engine.options().len()
                            ),
                            theme.text_dim.c(),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Engine id")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        widgets::mono(
                            ui,
                            &theme,
                            &format!("id name {}", info.name),
                            11.0,
                            Some(theme.text.c()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "{} hash · {} thread(s) · {}",
                                app.perf.hash_mb, app.perf.threads, info.name
                            ))
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                        );
                    }
                    None => {
                        widgets::chip(ui, &theme, "connecting…", theme.text_dim.c());
                    }
                }
            }
            crate::app::EngineStatus::NotFound(msg) => {
                ui.label(
                    RichText::new("No engine binary")
                        .font(fonts::heading(15.0))
                        .color(theme.bad.c()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(msg)
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
            }
        }
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Engine version and updates");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Engine updates are checked and downloaded only when you press a button. The archive must match the SHA-256 published by the official Stockfish release, and the previous version is kept for rollback.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        if let Some(info) = current_info.as_ref() {
            let (product, version) = info.name_and_version();
            widgets::chip(
                ui,
                &theme,
                &format!(
                    "Running: {}",
                    if version.is_empty() {
                        product.clone()
                    } else {
                        format!("{product} {version}")
                    }
                ),
                theme.text_dim.c(),
            );
            ui.add_space(4.0);
        }
        if let Some(installed) = upd.installed.as_ref() {
            widgets::chip(
                ui,
                &theme,
                &format!(
                    "Installed update: Stockfish {} ({})",
                    installed.version, installed.tag
                ),
                theme.good.c(),
            );
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            if upd.checking() {
                widgets::disabled_button(ui, &theme, "Checking…");
            } else if widgets::button(ui, &theme, "Check for updates", ButtonKind::Secondary)
                .clicked()
            {
                check_clicked = true;
            }
            if upd.unavailable {
                widgets::chip(ui, &theme, "NOT VERIFIED", theme.warn.c());
            }
        });
        ui.add_space(8.0);
        if let Some(release) = upd.latest.as_ref() {
            let version = release.version();
            widgets::section_label(ui, &theme, "Latest official release");
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} · {} · {}",
                    release.tag,
                    if release.name.is_empty() {
                        "Stockfish"
                    } else {
                        release.name.as_str()
                    },
                    release.html_url
                ))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(4.0);
            if current_version.is_empty() {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Latest: Stockfish {version}"),
                    theme.text_dim.c(),
                );
            } else if crate::engine::update::is_newer(&version, &current_version) {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Update available: Stockfish {version} (running {current_version})"),
                    theme.accent.c(),
                );
            } else if version == current_version {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Up to date: Stockfish {version}"),
                    theme.good.c(),
                );
            } else {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Running Stockfish {current_version}; release feed has {version}"),
                    theme.text_dim.c(),
                );
            }
            ui.add_space(8.0);
            match release.asset_for_platform() {
                Some(asset) => {
                    ui.label(
                        RichText::new(format!("{} · {}", asset.name, format_bytes(asset.size)))
                            .font(FontId::monospace(10.5))
                            .color(theme.text_dim.c()),
                    );
                    match asset.sha256() {
                        Ok(hash) => {
                            widgets::mono(
                                ui,
                                &theme,
                                &format!("sha256:{hash}"),
                                10.0,
                                Some(theme.text_dim.c()),
                            );
                        }
                        Err(e) => {
                            widgets::chip(ui, &theme, "NOT VERIFIED", theme.warn.c());
                            ui.label(
                                RichText::new(e)
                                    .font(FontId::proportional(11.0))
                                    .color(theme.warn.c()),
                            );
                        }
                    }
                }
                None => {
                    widgets::chip(ui, &theme, "NOT VERIFIED", theme.warn.c());
                    ui.label(
                        RichText::new(format!(
                            "This release has no archive for {}.",
                            crate::engine::update::platform_asset_name().unwrap_or("this platform")
                        ))
                        .font(FontId::proportional(11.0))
                        .color(theme.warn.c()),
                    );
                }
            }
            ui.add_space(10.0);
            if upd.install_job.is_some() {
                let progress = upd.progress_snapshot();
                widgets::progress(ui, &theme, progress.fraction(), 8.0);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} · {} of {}",
                        if progress.phase.is_empty() {
                            "Downloading"
                        } else {
                            progress.phase.as_str()
                        },
                        format_bytes(progress.bytes_done),
                        format_bytes(progress.bytes_total),
                    ))
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            } else if upd.rollback_job.is_some() {
                widgets::disabled_button(ui, &theme, "Restoring previous engine…");
            } else {
                let asset_ok = release
                    .asset_for_platform()
                    .and_then(|a| a.sha256().ok())
                    .is_some();
                let label = format!("Download and install Stockfish {version}");
                let response = if asset_ok && !upd.checking() {
                    widgets::button(ui, &theme, &label, ButtonKind::Primary)
                } else {
                    widgets::disabled_button(ui, &theme, &label)
                };
                if response.clicked() {
                    download_clicked = true;
                }
            }
        }
        if upd.previous_available && upd.install_job.is_none() && upd.rollback_job.is_none() {
            ui.add_space(8.0);
            if widgets::button(
                ui,
                &theme,
                "Roll back to previous engine",
                ButtonKind::Secondary,
            )
            .clicked()
            {
                rollback_clicked = true;
            }
        }
        if let Some(error) = upd.error.as_ref() {
            ui.add_space(8.0);
            ui.label(RichText::new(error).font(FontId::proportional(11.5)).color(
                if error.contains("NOT VERIFIED") {
                    theme.warn.c()
                } else {
                    theme.bad.c()
                },
            ));
        }
        if let Some(notice) = upd.notice.as_ref() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(notice)
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });

    if check_clicked {
        upd.start_check(app);
    }
    if download_clicked {
        upd.start_download(app);
    }
    if rollback_clicked {
        upd.start_rollback(app);
    }
    app.engine_update = upd;

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Analysis budgets");
        ui.add_space(10.0);
        ui.label(
            RichText::new("Hash")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        let mut hash = app.perf.hash_mb as f32;
        let readout = format!("{} MB", app.perf.hash_mb);
        if widgets::slider(ui, &theme, &mut hash, 16.0..=1024.0, 16.0, &readout).changed() {
            app.perf.hash_mb = hash as u32;
            app.persist_perf();
        }

        ui.add_space(6.0);
        ui.label(
            RichText::new("Threads")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        let mut threads = app.perf.threads as f32;
        let readout = format!("{}", app.perf.threads);
        if widgets::slider(ui, &theme, &mut threads, 1.0..=8.0, 1.0, &readout).changed() {
            app.perf.threads = threads as u32;
            app.persist_perf();
        }

        ui.add_space(6.0);
        ui.label(
            RichText::new("Depth cap (0 = none)")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        let mut depth = app.perf.depth_cap as f32;
        let readout = if app.perf.depth_cap == 0 {
            "none".to_string()
        } else {
            format!("{}", app.perf.depth_cap)
        };
        if widgets::slider(ui, &theme, &mut depth, 0.0..=40.0, 1.0, &readout).changed() {
            app.perf.depth_cap = depth as u32;
            app.persist_perf();
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Budgets apply to the shared engine in Low-end mode and to background review.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

fn performance(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let snap = app.monitor.snapshot();
    let mut low = app.perf.low_end_mode;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Low-end mode");
        ui.add_space(6.0);
        if widgets::toggle(ui, &theme, &mut low, "Enable low-end mode").changed() {
            app.perf.low_end_mode = low;
            if low {
                app.perf.hash_mb = app.perf.hash_mb.min(32);
                app.perf.threads = 1;
                app.perf.animations = false;
            }
            app.persist_perf();
            app.toast(
                if low {
                    "Low-end mode enabled"
                } else {
                    "Normal mode restored"
                },
                false,
            );
        }
        ui.label(
            RichText::new(
                "One shared engine, 16–32 MB hash, depth cap, no animations, on-demand repaint, smaller opening tree.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Live measurement");
        ui.add_space(10.0);
        if app.monitor.available() && !snap.stale() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("RAM in use")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    ui.label(
                        RichText::new(format!("{:.0} MB", snap.ram_used as f64 / 1048576.0))
                            .font(fonts::mono(20.0))
                            .color(theme.text.c()),
                    );
                });
                ui.add_space(28.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("System CPU")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    ui.label(
                        RichText::new(format!("{:.0}%", snap.cpu))
                            .font(fonts::mono(20.0))
                            .color(theme.text.c()),
                    );
                });
                ui.add_space(28.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Total")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    ui.label(
                        RichText::new(format!("{:.1} GB", snap.ram_total_gb()))
                            .font(fonts::mono(20.0))
                            .color(theme.text_dim.c()),
                    );
                });
            });
            ui.add_space(8.0);
            widgets::progress(ui, &theme, snap.ram_pct() / 100.0, 6.0);
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("{:.1}% of physical memory", snap.ram_pct()))
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "These are whole-system figures from the OS, sampled once a second, not the app's private working set.",
                )
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
        } else {
            ui.label(
                RichText::new("Metrics sampler unavailable on this system")
                    .font(FontId::proportional(12.0))
                    .color(theme.bad.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Configuration summary");
        ui.add_space(8.0);
        let rows = [
            (
                "Mode",
                if app.perf.low_end_mode {
                    "Low-end".into()
                } else {
                    "Normal".into()
                },
            ),
            ("Hash", format!("{} MB", app.perf.hash_mb)),
            ("Threads", app.perf.threads.to_string()),
            (
                "Depth cap",
                if app.perf.depth_cap == 0 {
                    "none".into()
                } else {
                    app.perf.depth_cap.to_string()
                },
            ),
            (
                "Repaint",
                if app.perf.repaint_on_demand {
                    "on demand".into()
                } else {
                    "continuous".into()
                },
            ),
        ];
        for (k, v) in rows {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(k)
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(v)
                            .font(fonts::mono(12.0))
                            .color(theme.text.c()),
                    );
                });
            });
        }
    });
}

fn appearance(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let locale = app.locale;
    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Theme");
        ui.add_space(6.0);
        ui.label(
            RichText::new("Monochrome")
                .font(fonts::heading(13.5))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Chesstle uses one quiet monochrome theme: dark grey surfaces, soft white for active controls and a muted grey board. Custom themes and presets are no longer used.")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, locale.pick("Board colours", "Board colors"));
        ui.add_space(6.0);
        // The two square colours the board uses, drawn from the same tokens.
        let (r, _) = ui.allocate_exact_size(vec2(120.0, 48.0), egui::Sense::hover());
        let half = r.width() / 2.0;
        for (i, c) in [theme.board_light.c(), theme.board_dark.c()]
            .iter()
            .enumerate()
        {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(r.left() + half * i as f32, r.top()),
                    vec2(half, r.height()),
                ),
                egui::CornerRadius::same(4),
                *c,
            );
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Muted grey · light {} · dark {}",
                theme.board_light.to_hex(),
                theme.board_dark.to_hex()
            ))
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Piece set");
        ui.add_space(6.0);
        let custom = app.pieces_custom.is_some();
        ui.label(
            RichText::new(if custom {
                "Imported set · 12 SVGs stored in this profile"
            } else {
                "Cburnett · 12 bundled SVGs, rendered at any board size"
            })
            .font(fonts::heading(13.5))
            .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "An imported set must contain wk, wq, wr, wb, wn, wp, bk, bq, br, bb, bn and bp as SVG files.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        let busy = app.settings_busy;
        ui.horizontal_wrapped(|ui| {
            let import_label = if busy == Some("Importing piece set…") {
                "Importing…"
            } else {
                "Import folder…"
            };
            if widgets::button(ui, &theme, import_label, ButtonKind::Secondary).clicked()
                && app.settings_job.is_none()
            {
                import_pieces(app, ui.ctx());
            }
            if custom
                && widgets::button(ui, &theme, "Reset to Cburnett", ButtonKind::Ghost).clicked()
                && app.settings_job.is_none()
            {
                reset_pieces(app);
            }
            if let Some(label) = busy {
                ui.label(
                    RichText::new(label)
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
        });
        ui.add_space(8.0);
        widgets::chip(
            ui,
            &theme,
            "GPL-3+ provenance in THIRD-PARTY.md",
            theme.text_dim.c(),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Sounds");
        ui.add_space(6.0);
        crate::ui::sound_controls::draw(app, ui, &theme);
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Language");
        ui.add_space(6.0);
        let labels: Vec<&str> = crate::locale::Locale::ALL
            .iter()
            .map(|l| l.label())
            .collect();
        let mut index = app.locale.index();
        if widgets::segmented(
            ui,
            &theme,
            egui::Id::unique("language"),
            &labels,
            &mut index,
        ) {
            app.locale = crate::locale::Locale::ALL[index];
            app.persist_setting(app.active_profile, "ui.language", app.locale.key());
        }
        ui.label(
            RichText::new(
                "English (UK) uses British spelling across the interface; English (US) uses American spelling. The choice is saved per profile and applied at startup and on profile switch.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

/// Ask for a folder, then read, validate and store the twelve SVGs on a
/// worker thread; the resulting piece set is applied when the job lands.
fn import_pieces(app: &mut App, ctx: &egui::Context) {
    if app.settings_job.is_some() {
        return;
    }
    let Some(dir) = rfd::FileDialog::new()
        .set_title("Choose a folder with the twelve piece SVGs")
        .pick_folder()
    else {
        return;
    };
    let profile = app.active_profile;
    app.settings_busy = Some("Importing piece set…");
    let job = app.db_job(move |db| {
        let mut sources = crate::assets::pieces::PieceSources::new();
        for key in crate::assets::pieces::KEYS {
            let path = dir.join(format!("{key}.svg"));
            let svg = std::fs::read_to_string(&path)
                .map_err(|_| format!("{key}.svg is missing from {}", dir.display()))?;
            sources.insert(key.to_string(), svg);
        }
        crate::assets::pieces::validate_sources(&sources)?;
        let json = serde_json::to_vec(&sources)
            .map_err(|e| format!("Could not encode the piece set: {e}"))?;
        db.set_bytes(profile, "pieces.custom", &json)
            .map_err(|e| format!("Could not store the piece set: {e}"))?;
        Ok(SettingsOutcome::Imported { dir, sources })
    });
    app.settings_job = Some(job);
    ctx.request_repaint();
}

/// Reset the profile's imported piece set off the interface thread.
fn reset_pieces(app: &mut App) {
    if app.settings_job.is_some() {
        return;
    }
    let profile = app.active_profile;
    app.settings_busy = Some("Resetting piece set…");
    let job = app.db_job(move |db| {
        db.set_bytes(profile, "pieces.custom", &[])
            .map_err(|e| format!("Could not reset the set: {e}"))?;
        Ok(SettingsOutcome::Reset)
    });
    app.settings_job = Some(job);
    app.ctx.request_repaint();
}

fn account(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let profile = app.active_profile().cloned();
    let games = profile
        .as_ref()
        .and_then(|p| app.db.profile_game_count(p.id).ok())
        .unwrap_or(0);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Active profile");
        ui.add_space(8.0);
        if let Some(p) = &profile {
            ui.label(
                RichText::new(&p.name)
                    .font(fonts::heading(17.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("{games} stored games · profile id {}", p.id))
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &theme, "Switch profile", ButtonKind::Secondary).clicked() {
                app.profile_menu_open = !app.profile_menu_open;
            }
            if widgets::button(ui, &theme, "Manage accounts", ButtonKind::Ghost).clicked() {
                app.navigate(Route::Accounts, ui.ctx());
            }
        });
    });

    ui.add_space(widgets::GAP);

    let Some(p) = profile.clone() else {
        return;
    };
    let busy = app.auth.job.is_some();
    let waiting_label = app.auth.waiting_label.clone();
    let signed_in = app
        .db
        .get_setting(p.id, crate::app::auth::CLERK_SUBJECT_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let clerk_signed_in = !signed_in.is_empty();
    let email = app
        .db
        .get_setting(p.id, crate::app::auth::CLERK_EMAIL_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let display = app
        .db
        .get_setting(p.id, crate::app::auth::CLERK_NAME_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let lichess_user = app
        .db
        .get_setting(p.id, crate::app::auth::LICHESS_USER_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let configured = crate::auth::clerk_configured();
    let expired_prompt = app.auth.expired_prompt;
    let error = app.auth.error.clone();

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Account");
        ui.add_space(8.0);
        if clerk_signed_in {
            if !display.trim().is_empty() {
                ui.label(
                    RichText::new(display.trim())
                        .font(fonts::heading(16.0))
                        .color(theme.text.c()),
                );
                ui.add_space(2.0);
            }
            if !email.trim().is_empty() {
                ui.label(
                    RichText::new(email.trim())
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(2.0);
            }
            ui.label(
                RichText::new("Signed in. Your games and settings stay on this computer.")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        } else if configured {
            ui.label(
                RichText::new(
                    "Sign in to link an account to this profile. It is optional; everything works offline without it and nothing is uploaded.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        } else {
            ui.label(
                RichText::new("Account sign-in is not configured in this build.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
        }

        if expired_prompt {
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "Your account session has expired. Sign in again to refresh it. You can keep playing locally in the meantime.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text.c()),
            );
        }

        if let Some(label) = waiting_label {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    app.cancel_auth();
                }
            });
        }

        if configured && !clerk_signed_in && !busy {
            ui.add_space(10.0);
            let mut create_new = app.auth.create_new_on_sign_in;
            if widgets::toggle(
                ui,
                &theme,
                &mut create_new,
                "Create a new local profile instead of keeping this profile's games",
            )
            .changed()
            {
                app.auth.create_new_on_sign_in = create_new;
            }
        }

        ui.add_space(10.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if configured && !clerk_signed_in {
                    let label = if expired_prompt {
                        "Sign in again"
                    } else {
                        "Sign in or create account"
                    };
                    if widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                        app.begin_clerk_sign_in(ui.ctx());
                    }
                }
                if clerk_signed_in {
                    if widgets::button(ui, &theme, "Sign out", ButtonKind::Secondary).clicked() {
                        app.sign_out_clerk(p.id);
                    }
                    if widgets::button(ui, &theme, "Manage or delete account", ButtonKind::Ghost)
                        .clicked()
                        && let Some(cfg) = crate::auth::ClerkConfig::from_env()
                    {
                        let url = cfg.account_portal_url();
                        if crate::auth::open_browser(&url).is_err() {
                            app.toast("Could not open your browser.", true);
                        }
                    }
                }
            });
        });
        if clerk_signed_in {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Manage or delete account opens Clerk's hosted page. Deleting local data is a separate action in Settings > Data.",
                )
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
            );
        }

        if let Some(err) = error {
            ui.add_space(8.0);
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Lichess account");
        ui.add_space(8.0);
        let connected = !lichess_user.trim().is_empty();
        if connected {
            ui.label(
                RichText::new(format!("Connected as {}", lichess_user.trim()))
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
        }
        ui.label(
            RichText::new(
                "Connect Lichess to import your games without pasting a token. The access token is kept in the system credential store, never logged, and revoked here when you disconnect.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                if !connected
                    && widgets::button(ui, &theme, "Continue with Lichess", ButtonKind::Secondary)
                        .clicked()
                {
                    app.begin_lichess_sign_in(ui.ctx());
                }
                if connected
                    && widgets::button(ui, &theme, "Disconnect", ButtonKind::Secondary).clicked()
                {
                    app.disconnect_lichess(p.id);
                }
            });
        });
    });
}
