//! Release UI: crash-report/feedback overlays, the update banner and the
//! Settings tabs for About & legal, Privacy and Credits.

use egui::{Align2, Color32, CornerRadius, FontId, RichText, Stroke, vec2};

use crate::app::App;
use crate::assets::fonts;
use crate::theme::Theme;
use crate::ui::widgets::{self, ButtonKind};

use super::{
    DocId, contact_email, credits, feedback_diagnostic, feedback_url, feedback_url_configured,
    issues_url, issues_url_configured, markdown, source_url, source_url_configured,
    update_feed_configured,
};

fn tab_jump_id() -> egui::Id {
    egui::Id::unique("settings-tab-jump")
}

fn about_section_id() -> egui::Id {
    egui::Id::unique("about-legal-section")
}

/// Ask the Settings screen to switch to a tab on the next frame, even while a
/// background settings write is still in flight.
pub fn jump_to_settings_tab(app: &mut App, ctx: &egui::Context, tab: usize) {
    ctx.data_mut(|d| d.insert_temp(tab_jump_id(), tab));
    app.persist_setting(app.active_profile, "ui.settings_tab", tab.to_string());
}

fn jump_to_about_doc(app: &mut App, ctx: &egui::Context, section: usize) {
    ctx.data_mut(|d| d.insert_temp(about_section_id(), section));
    jump_to_settings_tab(app, ctx, 6);
}

// ---------------------------------------------------------------------------
// Overlays
// ---------------------------------------------------------------------------

/// Draw the release overlays on top of the current screen. Called once per
/// frame from the shell and from the welcome screen.
pub fn draw_overlays(app: &mut App, ctx: &egui::Context) {
    if app.release.pending_crash.is_some() {
        crash_modal(app, ctx);
        return;
    }
    if app.release.feedback_open {
        feedback_dialog(app, ctx);
        return;
    }
    update_banner(app, ctx);
}

fn modal_frame(theme: &Theme) -> egui::Frame {
    egui::Frame::NONE
        .fill(theme.surface.c())
        .stroke(Stroke::new(1.0, theme.border.c()))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(20))
}

fn bullet(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("•")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(text)
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
    });
    ui.add_space(2.0);
}

fn note_box(ui: &mut egui::Ui, theme: &Theme, text: &str, colour: Color32) {
    egui::Frame::NONE
        .fill(theme.surface_2.c())
        .stroke(Stroke::new(1.0, colour.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::proportional(11.5))
                    .color(colour),
            );
        });
}

fn crash_modal(app: &mut App, ctx: &egui::Context) {
    let theme = app.theme().clone();
    let Some(pending) = app.release.pending_crash.clone() else {
        return;
    };
    let review_open = app.release.crash_review_open;
    let issues_ready = issues_url_configured();
    let mut open_review = false;
    let mut open_issue = false;
    let mut copy_report = false;
    let mut keep = false;
    let mut delete = false;

    egui::Modal::new(egui::Id::unique("legal-crash-modal")).show(ctx, |ui| {
        modal_frame(&theme).show(ui, |ui| {
            ui.set_width(560.0);
            widgets::section_label(ui, &theme, "Crash report");
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    if review_open {
                        "Review the crash report"
                    } else {
                        "Chesstle closed unexpectedly last time"
                    },
                )
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
            );
            ui.add_space(6.0);
            if !review_open {
                ui.label(
                    RichText::new(
                        "A crash report was saved on this computer. Nothing has been sent and nothing is sent automatically. You can report it by opening a prefilled GitHub issue in your browser, or keep or delete the local file.",
                    )
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(14.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, &theme, "Report this crash", ButtonKind::Primary)
                        .clicked()
                    {
                        open_review = true;
                    }
                    if widgets::button(ui, &theme, "Keep for later", ButtonKind::Secondary)
                        .clicked()
                    {
                        keep = true;
                    }
                    if widgets::button(ui, &theme, "Delete report", ButtonKind::Ghost).clicked() {
                        delete = true;
                    }
                });
            } else {
                ui.label(
                    RichText::new(
                        "This is the full text of the local crash report. Review it before reporting. Reporting copies the text to your clipboard and opens a prefilled GitHub issue in your browser; Chesstle itself sends nothing. You still choose whether to submit the issue.",
                    )
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(10.0);
                widgets::section_label(ui, &theme, "Report contents");
                egui::Frame::NONE
                    .fill(theme.surface_2.c())
                    .stroke(Stroke::new(1.0, theme.border.c()))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("crash-report-scroll")
                            .max_height(280.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&pending.report)
                                        .font(fonts::mono(10.0))
                                        .color(theme.text_dim.c()),
                                );
                            });
                    });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "The report contains the app version, operating system, panic message and backtrace. Your home directory is replaced with ~ and the working-directory and account names are scrubbed. It never includes games, moves, profile names, emails or account tokens.",
                    )
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
                if !issues_ready {
                    ui.add_space(8.0);
                    note_box(
                        ui,
                        &theme,
                        "The GitHub issues page is not configured in this build, so opening an issue is unavailable. You can copy the report to your clipboard and paste it into a new issue manually, or keep or delete the local file.",
                        theme.warn.c(),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if issues_ready {
                        if widgets::button(ui, &theme, "Open GitHub issue", ButtonKind::Primary)
                            .clicked()
                        {
                            open_issue = true;
                        }
                    } else {
                        widgets::disabled_button(ui, &theme, "Open GitHub issue");
                    }
                    if widgets::button(ui, &theme, "Copy report", ButtonKind::Secondary).clicked() {
                        copy_report = true;
                    }
                    if widgets::button(ui, &theme, "Keep for later", ButtonKind::Ghost).clicked() {
                        keep = true;
                    }
                    if widgets::button(ui, &theme, "Delete report", ButtonKind::Ghost).clicked() {
                        delete = true;
                    }
                });
            }
        });
    });

    if open_review {
        app.release.crash_review_open = true;
    }
    if open_issue {
        app.open_crash_issue(ctx);
    }
    if copy_report {
        ctx.copy_text(pending.report.clone());
        app.toast("Crash report copied to the clipboard.", false);
    }
    if keep {
        app.keep_crash_report();
    }
    if delete {
        app.delete_crash_report();
    }
}

fn feedback_dialog(app: &mut App, ctx: &egui::Context) {
    let theme = app.theme().clone();
    let diagnostic = feedback_diagnostic();
    let configured = feedback_url_configured();
    let url = feedback_url();
    let contact = contact_email();
    let contact_ok = contact != super::CONTACT_EMAIL_PLACEHOLDER;
    let mut copy = false;
    let mut open = false;
    let mut cancel = false;

    egui::Modal::new(egui::Id::unique("legal-feedback-modal")).show(ctx, |ui| {
        modal_frame(&theme).show(ui, |ui| {
            ui.set_width(520.0);
            widgets::section_label(ui, &theme, "Send feedback");
            ui.add_space(4.0);
            ui.label(
                RichText::new("Tell us what worked and what did not")
                    .font(fonts::heading(16.0))
                    .color(theme.text.c()),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Feedback opens a form or community page in your system browser. Nothing is sent automatically from Chesstle. The short diagnostic below helps triage bugs; paste it only if you want to, and remove anything you would rather not share.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            widgets::section_label(ui, &theme, "Diagnostic text (copyable)");
            egui::Frame::NONE
                .fill(theme.surface_2.c())
                .stroke(Stroke::new(1.0, theme.border.c()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&diagnostic)
                            .font(fonts::mono(10.5))
                            .color(theme.text.c()),
                    );
                });
            ui.add_space(8.0);
            if widgets::button(ui, &theme, "Copy diagnostic", ButtonKind::Secondary).clicked() {
                copy = true;
            }
            ui.add_space(8.0);
            if configured {
                ui.label(
                    RichText::new(format!("Opens: {url}"))
                        .font(fonts::mono(10.0))
                        .color(theme.text_dim.c()),
                );
            } else {
                note_box(
                    ui,
                    &theme,
                    "No feedback destination is configured in this build yet (set CHESSTLE_FEEDBACK_URL to a form or community invite).",
                    theme.warn.c(),
                );
            }
            if contact_ok {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Or email: {contact}"))
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                if configured {
                    if widgets::button(ui, &theme, "Open feedback page", ButtonKind::Primary)
                        .clicked()
                    {
                        open = true;
                    }
                } else {
                    widgets::disabled_button(ui, &theme, "Open feedback page");
                }
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    cancel = true;
                }
            });
        });
    });

    if copy {
        ctx.copy_text(diagnostic);
        app.toast("Diagnostic copied to the clipboard.", false);
    }
    if open {
        app.open_feedback_page();
        app.release.feedback_open = false;
    }
    if cancel {
        app.release.feedback_open = false;
    }
}

fn update_banner(app: &mut App, ctx: &egui::Context) {
    if !app.release.show_update_banner() {
        return;
    }
    let Some(release) = app.release.latest_update.clone() else {
        return;
    };
    let theme = app.theme().clone();
    let mut download = false;
    let mut dismiss = false;

    egui::Area::new(egui::Id::unique("legal-update-banner"))
        .anchor(Align2::RIGHT_TOP, vec2(-20.0, 64.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.accent.c().gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Chesstle {} is available",
                                release.version()
                            ))
                            .font(fonts::heading(12.5))
                            .color(theme.text.c()),
                        );
                        if !release.html_url.is_empty()
                            && widgets::button(ui, &theme, "Download", ButtonKind::Primary)
                                .clicked()
                        {
                            download = true;
                        }
                        if widgets::text_button(
                            ui,
                            &theme,
                            "Dismiss",
                            FontId::proportional(11.5),
                            theme.text_dim.c(),
                            false,
                        )
                        .clicked()
                        {
                            dismiss = true;
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Opens the release page in your browser. Nothing is installed automatically.",
                        )
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                    );
                });
        });

    if download {
        app.open_external_url(&release.html_url, "Download page");
    }
    if dismiss {
        app.dismiss_update(&release.tag);
    }
}

// ---------------------------------------------------------------------------
// Settings tabs
// ---------------------------------------------------------------------------

/// Settings > About & legal: version, source, feedback, Terms and Privacy.
pub fn about_tab(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let mut open_source = false;
    let mut send_feedback = false;
    let mut open_credits = false;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "About Chesstle");
        ui.add_space(6.0);
        ui.label(
            RichText::new(crate::version::display())
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Local desktop chess trainer. Games, reviews and settings stay on this machine. There is no telemetry or analytics; crash reports stay local until you choose to open a prefilled GitHub issue. Update checks can be turned off in Privacy.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(ui, &theme, "Beta", theme.warn.c());
            widgets::chip(ui, &theme, "GNU GPL v3.0", theme.text_dim.c());
            if source_url_configured() {
                widgets::chip(ui, &theme, "Source configured", theme.text_dim.c());
            } else {
                widgets::chip(ui, &theme, "Source URL placeholder", theme.warn.c());
            }
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &theme, "Source code", ButtonKind::Secondary).clicked() {
                open_source = true;
            }
            if widgets::button(ui, &theme, "Send feedback", ButtonKind::Secondary).clicked() {
                send_feedback = true;
            }
            if widgets::button(ui, &theme, "Credits & licences", ButtonKind::Secondary).clicked() {
                open_credits = true;
            }
        });
    });

    ui.add_space(widgets::GAP);

    let mut section = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(about_section_id()).unwrap_or(0))
        .min(1);
    if widgets::segmented(
        ui,
        &theme,
        egui::Id::unique("about-tabs"),
        &["Terms of Use", "Privacy Notice"],
        &mut section,
    ) {
        ui.ctx()
            .data_mut(|d| d.insert_temp(about_section_id(), section));
    }
    ui.add_space(widgets::GAP);

    let doc = if section == 0 {
        DocId::Terms
    } else {
        DocId::Privacy
    };
    let text = doc.text();
    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, doc.title());
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("about-legal-scroll")
            .max_height(480.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                markdown::render(ui, &theme, &text);
            });
    });

    ui.add_space(widgets::GAP);
    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Contact and source");
        ui.add_space(6.0);
        let contact = contact_email();
        ui.label(
            RichText::new(format!("Contact email: {contact}"))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("Source code: {}", source_url()))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Privacy and Terms are clearly marked drafts pending legal review; placeholders are filled from build or runtime settings.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });

    if open_source {
        let url = source_url();
        app.open_external_url(&url, "Source code link");
    }
    if send_feedback {
        app.open_feedback_dialog();
    }
    if open_credits {
        jump_to_settings_tab(app, ui.ctx(), 10);
    }
}

/// Settings > Privacy: local-only data handling, crash reports, update
/// checks and links to the legal documents.
pub fn privacy_tab(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "No telemetry");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Chesstle does not collect or send usage pings, analytics or crash reports to a Chesstle server, and there is no analytics or advertising SDK. Games, reviews, profiles, settings and history stay on this computer.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        widgets::chip(ui, &theme, "No usage collection", theme.good.c());
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Crash reports");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "If Chesstle panics, a plain-text report is written locally (app version, operating system, panic message and backtrace; your home directory is replaced with ~ and the working-directory and account names are scrubbed; no games, moves, names, emails or tokens). Nothing is uploaded automatically. On the next launch the app offers to report the crash and shows the full text first; only when you click Open GitHub issue does it copy the report to your clipboard and open a prefilled GitHub issue in your browser. You can also keep or delete the local report.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        if issues_url_configured() {
            widgets::chip(ui, &theme, "GitHub issues page configured", theme.good.c());
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Issue page: {}", issues_url()))
                    .font(fonts::mono(10.0))
                    .color(theme.text_dim.c()),
            );
        } else {
            widgets::chip(
                ui,
                &theme,
                "No GitHub issues page configured in this build",
                theme.warn.c(),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Set CHESSTLE_ISSUES_URL at build or run time to a GitHub new-issue URL so crash reports can be prefilled.",
                )
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);

    let mut auto_update = app.release.prefs.update_check_on_launch;
    let update_running = app.release.update_job.is_some();
    let update_status = app.release.update_status.clone();
    let update_error = app.release.update_error.clone();
    let latest = app.release.latest_update.clone();
    let feed_ready = update_feed_configured();
    let mut update_changed = false;
    let mut check_clicked = false;
    let mut download_url: Option<String> = None;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "App updates");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Chesstle can ask GitHub Releases for the latest release tag when it starts. Only the tag and release-page link are read; nothing is downloaded or installed automatically. A newer version shows a small banner with a browser link you can dismiss.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        if widgets::toggle(
            ui,
            &theme,
            &mut auto_update,
            "Check for updates when Chesstle starts",
        )
        .clicked()
        {
            update_changed = true;
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if update_running {
                widgets::disabled_button(ui, &theme, "Checking…");
            } else if widgets::button(ui, &theme, "Check for updates", ButtonKind::Secondary)
                .clicked()
            {
                check_clicked = true;
            }
            if feed_ready {
                widgets::chip(ui, &theme, "Release feed configured", theme.good.c());
            } else {
                widgets::chip(ui, &theme, "Release feed placeholder", theme.warn.c());
            }
        });
        if let Some(status) = &update_status {
            ui.add_space(6.0);
            ui.label(
                RichText::new(status)
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
        }
        if let Some(err) = &update_error {
            ui.add_space(6.0);
            note_box(ui, &theme, err, theme.bad.c());
        }
        if let Some(release) = &latest {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Latest release: {}", release.tag))
                        .font(FontId::proportional(11.5))
                        .color(theme.text.c()),
                );
                if !release.html_url.is_empty()
                    && widgets::button(ui, &theme, "Download", ButtonKind::Primary).clicked()
                {
                    download_url = Some(release.html_url.clone());
                }
            });
        }
    });

    ui.add_space(widgets::GAP);

    let mut open_terms = false;
    let mut open_privacy = false;
    let mut open_credits = false;
    let mut open_feedback = false;
    let mut open_source = false;
    let contact = contact_email();
    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Legal and contact");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "The Privacy Notice and Terms of Use are drafts pending legal review. They are bundled with the app and also live in docs/PRIVACY.md and docs/TERMS.md. This is not legal advice.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &theme, "Privacy Notice", ButtonKind::Secondary).clicked() {
                open_privacy = true;
            }
            if widgets::button(ui, &theme, "Terms of Use", ButtonKind::Secondary).clicked() {
                open_terms = true;
            }
            if widgets::button(ui, &theme, "Credits & licences", ButtonKind::Secondary).clicked() {
                open_credits = true;
            }
            if widgets::button(ui, &theme, "Send feedback", ButtonKind::Secondary).clicked() {
                open_feedback = true;
            }
            if widgets::button(ui, &theme, "Source code", ButtonKind::Secondary).clicked() {
                open_source = true;
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("Contact: {contact}"))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
    });

    if update_changed {
        app.release.prefs.update_check_on_launch = auto_update;
        app.save_release_prefs();
    }
    if check_clicked {
        app.start_update_check(true);
    }
    if let Some(url) = download_url {
        app.open_external_url(&url, "Download page");
    }
    if open_terms {
        jump_to_about_doc(app, ui.ctx(), 0);
    }
    if open_privacy {
        jump_to_about_doc(app, ui.ctx(), 1);
    }
    if open_credits {
        jump_to_settings_tab(app, ui.ctx(), 10);
    }
    if open_feedback {
        app.open_feedback_dialog();
    }
    if open_source {
        let url = source_url();
        app.open_external_url(&url, "Source code link");
    }
}

/// Settings > Credits: generated manifest, GPLv3/Stockfish explanation,
/// bundled licence texts and the filtered component list.
pub fn credits_tab(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let manifest = match credits::manifest() {
        Ok(manifest) => manifest,
        Err(err) => {
            widgets::card(ui, &theme, 20.0, |ui| {
                widgets::section_label(ui, &theme, "Credits");
                ui.add_space(6.0);
                note_box(ui, &theme, &err, theme.bad.c());
            });
            return;
        }
    };

    let mut open_source = false;
    let mut open_stockfish = false;
    let mut send_feedback = false;

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Credits and licences");
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "Chesstle {} is free software under GNU GPL v3.0, built from {} third-party components.",
                crate::version::STAMP,
                manifest.total()
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Stockfish is GPLv3 free software. It is bundled as a separate executable and talked to over the UCI protocol; its corresponding source is available at https://github.com/official-stockfish/Stockfish (the bundled licence and AUTHORS are included below).",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text.c()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (category, count) in manifest.category_counts() {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{category}: {count}"),
                    theme.text_dim.c(),
                );
            }
            let restricted = manifest.restricted().len();
            widgets::chip(
                ui,
                &theme,
                &format!("NC / SA / restricted: {restricted}"),
                if restricted > 0 {
                    theme.warn.c()
                } else {
                    theme.text_dim.c()
                },
            );
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &theme, "Chesstle source code", ButtonKind::Primary).clicked() {
                open_source = true;
            }
            if widgets::button(ui, &theme, "Stockfish source code", ButtonKind::Secondary).clicked()
            {
                open_stockfish = true;
            }
            if widgets::button(ui, &theme, "Send feedback", ButtonKind::Secondary).clicked() {
                send_feedback = true;
            }
        });
        if !source_url_configured() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "The Chesstle source URL is a placeholder in this build (set CHESSTLE_SOURCE_URL).",
                )
                .font(FontId::proportional(11.0))
                .color(theme.warn.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "GPLv3 in plain language");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "You may run Chesstle for any purpose, study how it works, change it, and share copies or modified versions. If you distribute Chesstle or a modified version, you must provide the corresponding source under GPLv3, keep the licence notices, and bundle the full GPLv3 text.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Stockfish runs as a separate process (UCI), so its GPLv3 applies to Stockfish itself; its source is offered at the link above and its licence and AUTHORS are bundled. Chesstle and Stockfish come with no warranty, to the extent the licence allows.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Some bundled piece sets, board themes and the tactics curriculum carry non-commercial (NC) and/or share-alike (SA) terms. They are flagged in the list below and listed together under Non-commercial and share-alike entries; if you redistribute the app you must keep their notices and honour those terms.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "This plain-language summary is not legal advice; the full licence texts below and the repository LICENSE control.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Non-commercial and share-alike entries");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Entries with extra conditions (non-commercial, share-alike or other restricted terms). Keep the author, licence and link with any copy.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        let restricted = manifest.restricted();
        let mut open_link: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("credits-restricted-scroll")
            .max_height(170.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for component in restricted {
                    let flags = component.flags();
                    let label = if flags.is_empty() {
                        format!("{} — {}", component.name, component.license)
                    } else {
                        format!("{} — {} [{}]", component.name, component.license, flags)
                    };
                    let resp = widgets::text_button(
                        ui,
                        &theme,
                        &label,
                        FontId::proportional(11.0),
                        if component.has_restriction() {
                            theme.warn.c()
                        } else {
                            theme.text_dim.c()
                        },
                        false,
                    )
                    .on_hover_text(format!(
                        "{} · {} · {}",
                        component.author, component.license, component.link
                    ));
                    if resp.clicked() && !component.link.trim().is_empty() {
                        open_link = Some(component.link.clone());
                    }
                }
            });
        if let Some(url) = open_link {
            app.open_external_url(&url, "Component link");
        }
    });

    // Filters.
    let search_id = egui::Id::unique("credits-search");
    let category_id = egui::Id::unique("credits-category");
    let restricted_id = egui::Id::unique("credits-restricted-only");
    let mut search = ui
        .ctx()
        .data(|d| d.get_temp::<String>(search_id).unwrap_or_default());
    let categories: Vec<&str> = manifest.categories();
    let mut category = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(category_id).unwrap_or(0));
    if category > categories.len() {
        category = 0;
    }
    let mut restricted_only = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(restricted_id).unwrap_or(false));

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "All components");
        ui.add_space(6.0);
        widgets::text_field(
            ui,
            &theme,
            &mut search,
            "Search name, author, licence or id…",
            false,
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::text_button(
                ui,
                &theme,
                "All",
                FontId::proportional(11.5),
                if category == 0 {
                    theme.accent.c()
                } else {
                    theme.text_dim.c()
                },
                category == 0,
            )
            .clicked()
            {
                category = 0;
            }
            for (index, name) in categories.iter().enumerate() {
                let selected = category == index + 1;
                let count = manifest
                    .counts
                    .get(*name)
                    .copied()
                    .unwrap_or_else(|| manifest.filter(Some(name), false, "").len());
                let label = format!("{name} ({count})");
                if widgets::text_button(
                    ui,
                    &theme,
                    &label,
                    FontId::proportional(11.5),
                    if selected {
                        theme.accent.c()
                    } else {
                        theme.text_dim.c()
                    },
                    selected,
                )
                .clicked()
                {
                    category = index + 1;
                }
            }
        });
        ui.add_space(6.0);
        widgets::toggle(
            ui,
            &theme,
            &mut restricted_only,
            "Show only non-commercial / share-alike / restricted entries",
        );
        ui.add_space(4.0);
        let category_filter = if category == 0 {
            None
        } else {
            categories.get(category - 1).copied()
        };
        let filtered = manifest.filter(category_filter, restricted_only, &search);
        ui.label(
            RichText::new(format!(
                "Showing {} of {} components",
                filtered.len(),
                manifest.total()
            ))
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);

        let row_h = 58.0;
        let mut open_link: Option<(String, String)> = None;
        egui::ScrollArea::vertical()
            .id_salt("credits-list-scroll")
            .max_height(460.0)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, filtered.len(), |ui, range| {
                for index in range {
                    let component = filtered[index];
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width(), row_h),
                        egui::Sense::click(),
                    );
                    let inner = rect.shrink2(vec2(10.0, 5.0));
                    let corner = CornerRadius::same(theme.radius.min(8.0) as u8);
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, corner, theme.surface_2.c());
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    } else {
                        ui.painter()
                            .rect_filled(rect, corner, theme.surface_2.with_alpha(90));
                    }
                    let clip = ui.painter().with_clip_rect(inner);
                    let flags = component.flags();
                    let line2 = if flags.is_empty() {
                        format!("{} · {}", component.author, component.license)
                    } else {
                        format!("{} · {} [{}]", component.author, component.license, flags)
                    };
                    let link_label = if component.license_source() != component.link
                        && !component.license_link.trim().is_empty()
                    {
                        format!("{}  ·  licence: {}", component.link, component.license_link)
                    } else {
                        component.link.clone()
                    };
                    clip.text(
                        egui::pos2(inner.left(), inner.top() + 8.0),
                        Align2::LEFT_TOP,
                        &component.name,
                        fonts::heading(12.5),
                        theme.text.c(),
                    );
                    clip.text(
                        egui::pos2(inner.left(), inner.top() + 26.0),
                        Align2::LEFT_TOP,
                        &line2,
                        FontId::proportional(11.0),
                        if component.has_restriction() {
                            theme.warn.c()
                        } else {
                            theme.text_dim.c()
                        },
                    );
                    clip.text(
                        egui::pos2(inner.left(), inner.top() + 41.0),
                        Align2::LEFT_TOP,
                        &link_label,
                        FontId::proportional(10.5),
                        theme.accent.c().gamma_multiply(0.8),
                    );
                    let resp = resp.on_hover_ui(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}\n{}\n{}\n{}",
                                component.name, component.author, component.license, component.link
                            ))
                            .font(FontId::proportional(11.0))
                            .color(theme.text.c()),
                        );
                        if !component.note.trim().is_empty() {
                            ui.label(
                                RichText::new(&component.note)
                                    .font(FontId::proportional(10.5))
                                    .color(theme.text_dim.c()),
                            );
                        }
                    });
                    if resp.clicked() && !component.link.trim().is_empty() {
                        open_link = Some((component.link.clone(), component.name.clone()));
                    }
                }
            });
        if let Some((url, name)) = open_link {
            app.open_external_url(&url, &format!("{name} link"));
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Click a row to open its project or licence link in the system browser. The complete generated list also lives in docs/CREDITS.md.",
            )
            .font(FontId::proportional(10.5))
            .color(theme.text_dim.c()),
        );
    });

    ui.ctx().data_mut(|d| {
        d.insert_temp(search_id, search);
        d.insert_temp(category_id, category);
        d.insert_temp(restricted_id, restricted_only);
    });

    ui.add_space(widgets::GAP);

    widgets::card(ui, &theme, 20.0, |ui| {
        widgets::section_label(ui, &theme, "Bundled licence texts");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "The full licence texts are bundled with the app. Open each section to read it.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        for doc in DocId::LICENSES {
            egui::CollapsingHeader::new(
                RichText::new(format!("{} — {}", doc.title(), doc.path()))
                    .font(fonts::heading(11.5))
                    .color(theme.text.c()),
            )
            .id_salt(("credits-license", doc.file()))
            .default_open(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("credits-license-scroll", doc.file()))
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if doc.is_plain_licence() && doc != DocId::LichessNotice {
                            markdown::render_plain(ui, &theme, doc.raw());
                        } else {
                            markdown::render(ui, &theme, doc.raw());
                        }
                    });
            });
        }
    });

    if open_source {
        let url = source_url();
        app.open_external_url(&url, "Chesstle source code");
    }
    if open_stockfish {
        app.open_external_url(
            "https://github.com/official-stockfish/Stockfish",
            "Stockfish source code",
        );
    }
    if send_feedback {
        app.open_feedback_dialog();
    }
}
