//! Screen 8: Custom Bot Builder.
//!
//! A bot is saved as a real row in this profile's `bots` table: the strength,
//! the three rating columns, the style, the book and the leak all reach the
//! engine through `StrengthPlan`. The avatar is a cropped 256×256 PNG held in
//! `blob_settings`, and every exported file carries the same settings so a bot
//! behaves identically after an import.
//!
//! Uploads are cropped here, before anything is stored: the preview is the
//! exact image that will be saved.

use std::io::Cursor;

use egui::{Align, Layout, RichText, vec2};
use image::RgbaImage;

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::RatingCurve;
use crate::data::bots::{BotDraft, BotFile, MAX_AVATAR_BYTES};
use crate::data::ladder::Bot;
use crate::engine::{BookChoice, OpeningStyle, SignatureTrait, StrengthBand};
use crate::jobs::Job;
use crate::ui::widgets::{self, ButtonKind};

const AVATAR_OUT: u32 = 256;

/// Crop window over the uploaded picture, as a zoom and a pan.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop {
    zoom: f32,
    x: f32,
    y: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            x: 0.0,
            y: 0.0,
        }
    }
}

/// Everything the screen owns between frames.
pub struct BuilderState {
    pub draft: BotDraft,
    /// Decoded upload, kept at 1024 px on its longest side.
    source: Option<RgbaImage>,
    crop: Crop,
    /// The exact PNG that will be written with the bot.
    pub avatar_png: Option<Vec<u8>>,
    texture: Option<egui::TextureHandle>,
    pub notice: Option<(String, bool)>,
    confirm_delete: bool,
    pub busy: Option<&'static str>,
    job: Option<BuilderJob>,
    /// Latest crop/preview bake running on a worker; stale results are
    /// discarded by generation so dragging a slider never blocks a frame.
    bake_job: Option<Job<(u64, BakedAvatar)>>,
    bake_generation: u64,
    bake_pending: bool,
}

/// Crop, resize and PNG-encode result of the avatar pipeline.
struct BakedAvatar {
    pixels: Vec<u8>,
    png: Option<Vec<u8>>,
}

type LoadedBot = (Bot, Option<RgbaImage>, Option<BakedAvatar>);
type ImportedBot = (BotDraft, Option<(RgbaImage, BakedAvatar)>);
type UploadedAvatar = (RgbaImage, BakedAvatar);

/// One in-flight bot-builder operation.
enum BuilderJob {
    Save {
        test_play: bool,
        job: Job<Result<(i64, Option<Bot>), String>>,
    },
    Load(Job<Result<Option<LoadedBot>, String>>),
    Import(Job<Result<ImportedBot, String>>),
    Upload(Job<Result<UploadedAvatar, String>>),
    Export(Job<Result<String, String>>),
    Delete(Job<Result<bool, String>>),
}

/// A finished builder operation, applied on the UI thread once it lands.
enum BuilderDone {
    Saved {
        id: i64,
        bot: Option<Bot>,
        test_play: bool,
    },
    Loaded(Option<(Bot, Option<RgbaImage>, Option<BakedAvatar>)>),
    Imported(BotDraft, Option<(RgbaImage, BakedAvatar)>),
    Uploaded(RgbaImage, BakedAvatar),
    Exported(String),
    Deleted(bool),
}

impl BuilderState {
    fn new() -> Self {
        Self {
            draft: BotDraft::new(),
            source: None,
            crop: Crop::default(),
            avatar_png: None,
            texture: None,
            notice: None,
            confirm_delete: false,
            busy: None,
            job: None,
            bake_job: None,
            bake_generation: 0,
            bake_pending: false,
        }
    }

    fn busy_label(&self) -> Option<&'static str> {
        self.busy
            .or(if self.bake_job.is_some() || self.bake_pending {
                Some("Updating avatar…")
            } else {
                None
            })
    }

    /// Put a freshly baked avatar on the GPU and keep its PNG ready to save.
    fn apply_baked(&mut self, ctx: &egui::Context, baked: BakedAvatar) {
        let colour = egui::ColorImage::from_rgba_unmultiplied(
            [AVATAR_OUT as usize, AVATAR_OUT as usize],
            &baked.pixels,
        );
        match &mut self.texture {
            Some(handle) => handle.set(colour, egui::TextureOptions::LINEAR),
            None => {
                self.texture = Some({
                    crate::perf::count_texture_upload();
                    ctx.load_texture("bot-avatar", colour, egui::TextureOptions::LINEAR)
                });
            }
        }
        self.avatar_png = baked.png;
    }

    /// Test-only synchronous bake. The screen uses [`bake_avatar`] through a
    /// worker so no image work ever runs on the interface thread.
    #[cfg(test)]
    fn rebake(&mut self, ctx: &egui::Context) {
        if let Some(source) = self.source.clone() {
            let baked = bake_avatar(&source, self.crop);
            self.apply_baked(ctx, baked);
        }
    }

    /// Poll the current job once; a finished result is returned to the caller.
    fn poll_job(&mut self) -> Option<Result<BuilderDone, String>> {
        let job = self.job.take()?;
        let ready = match job {
            BuilderJob::Save { test_play, mut job } => match job.poll() {
                Some(result) => {
                    Some(result.map(|(id, bot)| BuilderDone::Saved { id, bot, test_play }))
                }
                None => {
                    self.job = Some(BuilderJob::Save { test_play, job });
                    None
                }
            },
            BuilderJob::Load(mut job) => match job.poll() {
                Some(result) => Some(result.map(BuilderDone::Loaded)),
                None => {
                    self.job = Some(BuilderJob::Load(job));
                    None
                }
            },
            BuilderJob::Import(mut job) => match job.poll() {
                Some(result) => {
                    Some(result.map(|(draft, avatar)| BuilderDone::Imported(draft, avatar)))
                }
                None => {
                    self.job = Some(BuilderJob::Import(job));
                    None
                }
            },
            BuilderJob::Upload(mut job) => match job.poll() {
                Some(result) => {
                    Some(result.map(|(image, baked)| BuilderDone::Uploaded(image, baked)))
                }
                None => {
                    self.job = Some(BuilderJob::Upload(job));
                    None
                }
            },
            BuilderJob::Export(mut job) => match job.poll() {
                Some(result) => Some(result.map(BuilderDone::Exported)),
                None => {
                    self.job = Some(BuilderJob::Export(job));
                    None
                }
            },
            BuilderJob::Delete(mut job) => match job.poll() {
                Some(result) => Some(result.map(BuilderDone::Deleted)),
                None => {
                    self.job = Some(BuilderJob::Delete(job));
                    None
                }
            },
        };
        if ready.is_some() {
            self.busy = None;
        }
        ready
    }

    fn clear_avatar(&mut self) {
        self.source = None;
        self.texture = None;
        self.avatar_png = None;
        self.bake_generation = self.bake_generation.wrapping_add(1);
        self.bake_job = None;
        self.bake_pending = false;
    }
}

/// Crop, resize and PNG-encode one avatar. Runs on a worker thread; kept as a
/// free function so both the off-thread path and the test helper share it.
fn bake_avatar(source: &RgbaImage, crop: Crop) -> BakedAvatar {
    crate::ui_thread_guard!("avatar crop, resize, PNG encode");
    let (width, height) = source.dimensions();
    let short = width.min(height) as f32;
    let side = (short / crop.zoom.clamp(1.0, 4.0)).clamp(16.0, short);
    let centre_x = width as f32 / 2.0 + crop.x * (width as f32 - side) / 2.0;
    let centre_y = height as f32 / 2.0 + crop.y * (height as f32 - side) / 2.0;
    let left = (centre_x - side / 2.0).clamp(0.0, width as f32 - side);
    let top = (centre_y - side / 2.0).clamp(0.0, height as f32 - side);
    let square = image::imageops::crop_imm(
        source,
        left.round() as u32,
        top.round() as u32,
        side.round().max(1.0) as u32,
        side.round().max(1.0) as u32,
    )
    .to_image();
    let resized = image::imageops::resize(
        &square,
        AVATAR_OUT,
        AVATAR_OUT,
        image::imageops::FilterType::Lanczos3,
    );
    let pixels = resized.as_raw().clone();
    let mut png = Vec::new();
    let png = if resized
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .is_ok()
        && png.len() <= MAX_AVATAR_BYTES
    {
        Some(png)
    } else {
        None
    };
    BakedAvatar { pixels, png }
}

/// Decode, shrink and bake an uploaded avatar before it reaches the state.
fn prepare_source(image: RgbaImage) -> (RgbaImage, BakedAvatar) {
    let mut rgba = image;
    limit(&mut rgba, 1024);
    let baked = bake_avatar(&rgba, Crop::default());
    (rgba, baked)
}

/// Shrink a decoded upload so a phone photo cannot hold tens of megabytes.
fn limit(image: &mut RgbaImage, longest: u32) {
    crate::ui_thread_guard!("avatar resize");
    let (width, height) = image.dimensions();
    let largest = width.max(height);
    if largest <= longest {
        return;
    }
    let scale = longest as f32 / largest as f32;
    let w = ((width as f32 * scale).round() as u32).max(1);
    let h = ((height as f32 * scale).round() as u32).max(1);
    *image = image::imageops::resize(image, w, h, image::imageops::FilterType::Lanczos3);
}

enum Action {
    Save,
    Duplicate,
    Delete(i64),
    Export,
    Import,
    TestPlay,
    Upload,
    ClearAvatar,
    Load(i64),
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    if app.builder.is_none() {
        app.builder = Some(BuilderState::new());
    }
    pump_builder(app, ui.ctx());
    let curve = app
        .db
        .rating_curve()
        .unwrap_or_else(|_| RatingCurve::provisional());
    let custom = app
        .db
        .custom_bots(app.active_profile)
        .unwrap_or_else(|_| Vec::new());
    let range = app.engine.engine_info().and_then(|i| i.elo_range());
    let floor = match range {
        Some((min, _)) => min.clamp(0, u32::MAX as i64) as u32,
        None => crate::data::ladder::top_reference(),
    };

    page_header(
        ui,
        &theme,
        "Custom Bot Builder",
        "Design an opponent. Every saved value reaches the engine, and the avatar is cropped before it is stored.",
        |ui| {
            if let Some(label) = app.builder.as_ref().and_then(|s| s.busy_label()) {
                widgets::chip(ui, &theme, label, theme.text_dim.c());
            }
            if widgets::button(ui, &theme, "New bot", ButtonKind::Ghost).clicked() {
                app.builder = Some(BuilderState::new());
            }
            if widgets::button(ui, &theme, "Ladder", ButtonKind::Secondary).clicked() {
                app.navigate(Route::BotLadder, ui.ctx());
            }
        },
    );

    let mut action: Option<Action> = None;
    let mut recrop = false;
    let total = ui.available_width();
    let left_w = (total * 0.60).clamp(360.0, total - 300.0);
    let right_w = (total - left_w - 18.0).max(280.0);

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(left_w);
            if let Some(state) = app.builder.as_mut() {
                details(state, ui, &theme, &curve, &mut action, &mut recrop);
                ui.add_space(14.0);
                personality(state, ui, &theme, &mut action, app.locale);
            }
        });
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(right_w);
            if let Some(state) = app.builder.as_mut() {
                preview(state, ui, &theme, &curve, range, floor);
                ui.add_space(14.0);
                library(&custom, ui, &theme, &mut action);
            }
        });
    });

    let Some(action) = action else {
        if recrop {
            start_rebake(app, ui.ctx());
        }
        return;
    };
    match action {
        Action::Save => start_save(app, false, false, ui.ctx()),
        Action::TestPlay => start_save(app, false, true, ui.ctx()),
        Action::Duplicate => {
            if let Some(state) = app.builder.as_mut() {
                let mut draft = state.draft.duplicate();
                draft.id = None;
                state.draft = draft;
                state.confirm_delete = false;
                state.notice = Some((
                    "Copy ready. Give it a name, then save it as a new bot.".into(),
                    false,
                ));
            }
        }
        Action::Delete(id) => start_delete(app, id, ui.ctx()),
        Action::Export => start_export(app, ui.ctx()),
        Action::Import => start_import(app, ui.ctx()),
        Action::Upload => start_upload(app, ui.ctx()),
        Action::ClearAvatar => {
            if let Some(state) = app.builder.as_mut() {
                state.clear_avatar();
                state.notice = Some(("Avatar removed. Save to apply it.".into(), false));
            }
        }
        Action::Load(id) => start_load(app, id, ui.ctx()),
    }
    if recrop {
        start_rebake(app, ui.ctx());
    }
}

/// Apply finished builder jobs: saving, loading, image decode and file I/O
/// all run on the worker pool and land here.
fn pump_builder(app: &mut App, ctx: &egui::Context) {
    pump_bake(app, ctx);
    let done = app.builder.as_mut().and_then(BuilderState::poll_job);
    let Some(result) = done else {
        return;
    };
    match result {
        Ok(BuilderDone::Saved { id, bot, test_play }) => {
            if let Some(state) = app.builder.as_mut() {
                state.draft.id = Some(id);
                state.notice = Some((
                    if test_play {
                        "Bot saved. Starting a test game.".into()
                    } else {
                        "Bot saved.".into()
                    },
                    false,
                ));
            }
            if test_play {
                if let Some(bot) = bot {
                    app.play_bot(bot, ctx);
                }
            } else {
                app.toast("Bot saved.", false);
            }
        }
        Ok(BuilderDone::Loaded(loaded)) => {
            if let Some((bot, source, baked)) = loaded {
                let mut state = BuilderState::new();
                state.draft = BotDraft::from_bot(&bot);
                if let Some(source) = source {
                    state.source = Some(source);
                    state.crop = Crop::default();
                    if let Some(baked) = baked {
                        state.apply_baked(ctx, baked);
                    }
                }
                app.builder = Some(state);
            } else {
                notice(app, "That bot is not in this profile.".into());
            }
        }
        Ok(BuilderDone::Imported(draft, avatar)) => {
            let mut state = BuilderState::new();
            state.draft = draft;
            if let Some((image, baked)) = avatar {
                state.source = Some(image);
                state.crop = Crop::default();
                state.apply_baked(ctx, baked);
            }
            state.notice = Some((
                "Imported. Review it, then save to add it to the ladder.".into(),
                false,
            ));
            app.builder = Some(state);
        }
        Ok(BuilderDone::Uploaded(image, baked)) => {
            if let Some(state) = app.builder.as_mut() {
                state.source = Some(image);
                state.crop = Crop::default();
                state.apply_baked(ctx, baked);
            }
        }
        Ok(BuilderDone::Exported(path)) => {
            if let Some(state) = app.builder.as_mut() {
                state.notice = Some((format!("Exported to {path}"), false));
            }
        }
        Ok(BuilderDone::Deleted(deleted)) => {
            if deleted {
                app.builder = Some(BuilderState::new());
                app.toast("Bot deleted.", false);
            } else {
                app.toast("That bot is not in this profile.", true);
            }
        }
        Err(e) => notice(app, e),
    }
}

fn start_save(app: &mut App, as_new: bool, test_play: bool, ctx: &egui::Context) {
    let Some(state) = app.builder.as_ref() else {
        return;
    };
    if state.job.is_some() {
        return;
    }
    let mut draft = state.draft.clone();
    if as_new {
        draft.id = None;
    }
    if let Err(e) = draft.validate() {
        notice(app, e);
        return;
    }
    let avatar = state.avatar_png.clone();
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let id = db
            .save_bot(profile, &draft)
            .map_err(|e| format!("Could not save the bot: {e}"))?;
        db.set_bot_avatar(profile, id, avatar.as_deref())
            .map_err(|e| format!("Could not save the avatar: {e}"))?;
        let bot = db.bot(id, profile).ok().flatten();
        Ok((id, bot))
    });
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Save { test_play, job });
        state.busy = Some(if test_play {
            "Saving bot…"
        } else {
            "Saving…"
        });
    }
    ctx.request_repaint();
}

/// Request a fresh crop/preview bake. At most one bake runs at a time; newer
/// crop changes coalesce into the next bake instead of queueing work.
fn start_rebake(app: &mut App, ctx: &egui::Context) {
    let Some(state) = app.builder.as_mut() else {
        return;
    };
    if state.source.is_none() {
        return;
    }
    state.bake_generation = state.bake_generation.wrapping_add(1);
    if state.bake_job.is_some() {
        state.bake_pending = true;
        ctx.request_repaint();
        return;
    }
    spawn_bake(app, ctx);
}

fn spawn_bake(app: &mut App, ctx: &egui::Context) {
    let (source, crop, generation) = {
        let Some(state) = app.builder.as_mut() else {
            return;
        };
        let Some(source) = state.source.clone() else {
            return;
        };
        let crop = state.crop;
        let generation = state.bake_generation;
        state.bake_pending = false;
        (source, crop, generation)
    };
    let job = app.io_job(move || {
        let baked = bake_avatar(&source, crop);
        (generation, baked)
    });
    if let Some(state) = app.builder.as_mut() {
        state.bake_job = Some(job);
    }
    ctx.request_repaint();
}

/// Apply a finished bake when its generation is still current, then start the
/// pending crop if the sliders moved while it ran.
fn pump_bake(app: &mut App, ctx: &egui::Context) {
    let done = app.builder.as_mut().and_then(|state| {
        let job = state.bake_job.as_mut()?;
        let result = job.poll()?;
        state.bake_job = None;
        Some(result)
    });
    let Some((generation, baked)) = done else {
        return;
    };
    let mut respawn = false;
    if let Some(state) = app.builder.as_mut() {
        if generation == state.bake_generation {
            state.apply_baked(ctx, baked);
        }
        if state.bake_pending || generation != state.bake_generation {
            respawn = state.source.is_some();
        }
    }
    if respawn {
        spawn_bake(app, ctx);
    }
    ctx.request_repaint();
}

fn start_load(app: &mut App, id: i64, ctx: &egui::Context) {
    if app.builder.as_ref().is_some_and(|s| s.job.is_some()) {
        return;
    }
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let bot = db.bot(id, profile).map_err(|e| e.to_string())?;
        let avatar = db.bot_avatar(profile, id).ok().flatten();
        Ok(bot.map(|b| {
            let source = avatar.and_then(|png| {
                image::load_from_memory(&png).ok().map(|image| {
                    let mut rgba = image.to_rgba8();
                    limit(&mut rgba, 1024);
                    rgba
                })
            });
            let baked = source.as_ref().map(|src| bake_avatar(src, Crop::default()));
            (b, source, baked)
        }))
    });
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Load(job));
        state.busy = Some("Loading bot…");
    }
    ctx.request_repaint();
}

fn start_upload(app: &mut App, ctx: &egui::Context) {
    if app.builder.as_ref().is_some_and(|s| s.job.is_some()) {
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
    else {
        return;
    };
    let job = app.io_job(move || {
        image::open(&path)
            .map(|image| prepare_source(image.to_rgba8()))
            .map_err(|e| format!("Could not read that image: {e}"))
    });
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Upload(job));
        state.busy = Some("Reading image…");
    }
    ctx.request_repaint();
}

fn start_export(app: &mut App, ctx: &egui::Context) {
    let Some(state) = app.builder.as_ref() else {
        return;
    };
    if state.job.is_some() {
        return;
    }
    // Export what is on screen, saved or not, so a test bot can be shared
    // before it is committed to the ladder.
    let draft = state.draft.clone();
    let avatar_png = state.avatar_png.clone();
    let default_name = format!("{}.bot.json", slug(&state.draft.name));
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Chess Trainer bot", &["json"])
        .set_file_name(default_name)
        .save_file()
    else {
        return;
    };
    let job = app.io_job(move || {
        let file = BotFile::from_draft(&draft, avatar_png.as_deref());
        let json = serde_json::to_string_pretty(&file)
            .map_err(|e| format!("Could not build the file: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("Could not write the file: {e}"))?;
        Ok(path.display().to_string())
    });
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Export(job));
        state.busy = Some("Exporting…");
    }
    ctx.request_repaint();
}

fn start_import(app: &mut App, ctx: &egui::Context) {
    if app.builder.as_ref().is_some_and(|s| s.job.is_some()) {
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Chess Trainer bot", &["json"])
        .pick_file()
    else {
        return;
    };
    let job = app.io_job(move || {
        let json = std::fs::read_to_string(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let (draft, avatar) = crate::data::Db::read_bot_file(&json)?;
        let decoded = avatar.and_then(|png| {
            image::load_from_memory(&png)
                .ok()
                .map(|image| prepare_source(image.to_rgba8()))
        });
        Ok((draft, decoded))
    });
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Import(job));
        state.busy = Some("Importing…");
    }
    ctx.request_repaint();
}

fn start_delete(app: &mut App, id: i64, ctx: &egui::Context) {
    if app.builder.as_ref().is_some_and(|s| s.job.is_some()) {
        return;
    }
    let profile = app.active_profile;
    let job = app.db_job(move |db| db.delete_bot(profile, id).map_err(|e| e.to_string()));
    if let Some(state) = app.builder.as_mut() {
        state.job = Some(BuilderJob::Delete(job));
        state.busy = Some("Deleting…");
    }
    ctx.request_repaint();
}

fn notice(app: &mut App, message: String) {
    if let Some(state) = app.builder.as_mut() {
        state.notice = Some((message.clone(), true));
    }
    app.toast(message, true);
}

fn slug(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "bot".into()
    } else {
        trimmed
    }
}

// ---- sections --------------------------------------------------------------

fn details(
    state: &mut BuilderState,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    curve: &RatingCurve,
    action: &mut Option<Action>,
    recrop: &mut bool,
) {
    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Identity");
        ui.add_space(10.0);

        // Avatar and crop tools.
        ui.horizontal_top(|ui| {
            let size = 96.0;
            match state.texture.as_ref() {
                Some(texture) => {
                    ui.add(
                        egui::Image::new(egui::ImageSource::Texture(
                            (texture.id(), vec2(size, size)).into(),
                        ))
                        .corner_radius(8),
                    );
                }
                None => {
                    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
                    let cr = egui::CornerRadius::same(8);
                    ui.painter()
                        .rect_filled(rect, cr, theme.bg.c().gamma_multiply(1.6));
                    ui.painter().rect_stroke(
                        rect,
                        cr,
                        egui::Stroke::new(1.0, theme.glass_border.c()),
                        egui::StrokeKind::Inside,
                    );
                    let mark: String = state
                        .draft
                        .name
                        .split_whitespace()
                        .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
                        .take(2)
                        .collect();
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        mark.to_uppercase(),
                        fonts::heading(28.0),
                        theme.accent.c(),
                    );
                }
            }
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, theme, "Upload avatar", ButtonKind::Secondary).clicked()
                    {
                        *action = Some(Action::Upload);
                    }
                    if state.texture.is_some()
                        && widgets::button(ui, theme, "Remove", ButtonKind::Ghost).clicked()
                    {
                        *action = Some(Action::ClearAvatar);
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "PNG, JPEG or WebP. Cropped to a 256 px square before it is stored.",
                    )
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
                );
            });
        });

        if state.source.is_some() {
            ui.add_space(10.0);
            widgets::divider(ui, theme);
            ui.add_space(8.0);
            widgets::section_label(ui, theme, "Crop");
            ui.add_space(6.0);
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Zoom")
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
                let readout = format!("{:.2}×", state.crop.zoom);
                changed |=
                    widgets::slider(ui, theme, &mut state.crop.zoom, 1.0..=4.0, 0.02, &readout)
                        .changed();
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Pan X")
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
                let readout = format!("{:+.2}", state.crop.x);
                changed |=
                    widgets::slider(ui, theme, &mut state.crop.x, -1.0..=1.0, 0.01, &readout)
                        .changed();
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Pan Y")
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
                let readout = format!("{:+.2}", state.crop.y);
                changed |=
                    widgets::slider(ui, theme, &mut state.crop.y, -1.0..=1.0, 0.01, &readout)
                        .changed();
            });
            if changed {
                *recrop = true;
            }
        }

        ui.add_space(12.0);
        field_label(ui, theme, "Name");
        text_field(ui, theme, &mut state.draft.name, "Bot name", 40);
        ui.add_space(8.0);
        field_label(ui, theme, "Tagline");
        text_field(
            ui,
            theme,
            &mut state.draft.tagline,
            "One line of character",
            120,
        );

        ui.add_space(14.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        widgets::section_label(ui, theme, "Strength");
        ui.add_space(8.0);

        let mut elo = state.draft.reference_elo as f32;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Stockfish Elo")
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
            let readout = format!("{}", elo.round() as u32);
            if widgets::slider(ui, theme, &mut elo, 400.0..=3200.0, 10.0, &readout).changed() {
                state.draft.reference_elo = elo.round() as u32;
            }
        });
        let elo = state.draft.reference_elo;
        if let Some((_, chesscom, fide)) = curve.triple(elo) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                rating(ui, theme, "Stockfish", &elo.to_string());
                rating(ui, theme, "Chess.com", &chesscom.to_string());
                rating(ui, theme, "FIDE", &fide.to_string());
            });
            if !curve.is_calibrated_at(elo) {
                ui.add_space(6.0);
                widgets::chip(ui, theme, "provisional equivalents", theme.text_dim.c());
            }
        }
    });
}

fn personality(
    state: &mut BuilderState,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    action: &mut Option<Action>,
    locale: crate::locale::Locale,
) {
    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Opening style");
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for style in OpeningStyle::ALL {
                let kind = if state.draft.personality.opening_style == style {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                if widgets::button(ui, theme, style.label(), kind).clicked() {
                    state.draft.personality.opening_style = style;
                }
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(state.draft.personality.opening_style.blurb_in(locale))
                .font(fonts::prose(11.5))
                .color(theme.text_dim.c()),
        );

        ui.add_space(12.0);
        widgets::section_label(ui, theme, "Opening book");
        ui.add_space(6.0);
        let mut index = BookChoice::ALL
            .iter()
            .position(|b| *b == state.draft.personality.book)
            .unwrap_or(0);
        let labels: Vec<&str> = BookChoice::ALL.iter().map(|b| b.label()).collect();
        if widgets::segmented(
            ui,
            theme,
            ui.scope_id().with("bot-book"),
            &labels,
            &mut index,
        ) {
            state.draft.personality.book = BookChoice::ALL[index];
        }
        ui.add_space(6.0);
        // A style book is empty for Balanced, which rehearses no lines at all.
        // Saying so here is the difference between a choice and a decoration.
        let empty_style_book = state.draft.personality.book == BookChoice::Style
            && crate::engine::book_lines_for(state.draft.personality.opening_style).is_empty();
        ui.label(
            RichText::new(if empty_style_book {
                "Balanced has no rehearsed lines, so the engine would choose from move one. Pick an opening style above or the wide repertoire."
            } else {
                state.draft.personality.book.blurb()
            })
            .font(fonts::prose(11.5))
            .color(theme.text_dim.c()),
        );

        ui.add_space(14.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        widgets::section_label(ui, theme, locale.pick("Behaviour", "Behavior"));
        ui.add_space(8.0);

        trait_slider(
            ui,
            theme,
            "Aggression",
            &mut state.draft.personality.aggression,
            "How hard it pushes at the king.",
        );
        trait_slider(
            ui,
            theme,
            "Trade preference",
            &mut state.draft.personality.trade_preference,
            "Left avoids captures; right seeks them.",
        );
        trait_slider(
            ui,
            theme,
            "Endgame skill",
            &mut state.draft.personality.endgame_skill,
            "Low leaks endings; high defends them.",
        );
        trait_slider(
            ui,
            theme,
            "Blunder rate",
            &mut state.draft.personality.blunder_rate,
            "Share of moves thrown away deliberately.",
        );
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Thinking speed")
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
            let readout = format!("{:.2}×", state.draft.personality.thinking_speed);
            widgets::slider(
                ui,
                theme,
                &mut state.draft.personality.thinking_speed,
                0.25..=2.0,
                0.05,
                &readout,
            );
        });

        ui.add_space(12.0);
        widgets::section_label(ui, theme, "Signature trait");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for signature in SignatureTrait::ALL {
                let kind = if state.draft.personality.signature == signature {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                if widgets::button(ui, theme, signature.label(), kind).clicked() {
                    state.draft.personality.signature = signature;
                }
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(state.draft.personality.signature.blurb())
                .font(fonts::prose(11.5))
                .color(theme.text_dim.c()),
        );

        ui.add_space(16.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, theme, "Save bot", ButtonKind::Primary).clicked() {
                *action = Some(Action::Save);
            }
            if widgets::button(ui, theme, "Test play", ButtonKind::Secondary).clicked() {
                *action = Some(Action::TestPlay);
            }
            if widgets::button(ui, theme, "Duplicate", ButtonKind::Secondary).clicked() {
                *action = Some(Action::Duplicate);
            }
            if widgets::button(ui, theme, "Export JSON", ButtonKind::Secondary).clicked() {
                *action = Some(Action::Export);
            }
            if widgets::button(ui, theme, "Import JSON", ButtonKind::Ghost).clicked() {
                *action = Some(Action::Import);
            }
            if let Some(id) = state.draft.id {
                let label = if state.confirm_delete {
                    "Confirm delete"
                } else {
                    "Delete"
                };
                if widgets::button(ui, theme, label, ButtonKind::Danger).clicked() {
                    if state.confirm_delete {
                        *action = Some(Action::Delete(id));
                    } else {
                        state.confirm_delete = true;
                    }
                }
            }
        });
        if let Some((message, error)) = &state.notice {
            ui.add_space(8.0);
            ui.label(
                RichText::new(message)
                    .font(fonts::mono(11.0))
                    .color(if *error {
                        theme.bad.c()
                    } else {
                        theme.text.c()
                    }),
            );
        }
    });
}

fn preview(
    state: &BuilderState,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    curve: &RatingCurve,
    range: Option<(i64, i64)>,
    floor: u32,
) {
    let elo = state.draft.reference_elo;
    let band = StrengthBand::for_reference(elo, range, floor);
    let band_label = match band {
        StrengthBand::Beginner => "Weakening layer",
        StrengthBand::Calibrated => "Engine limiter",
        StrengthBand::Max => "Full strength",
    };
    let triple = curve.triple(elo);

    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Live preview");
        ui.add_space(12.0);
        ui.horizontal_top(|ui| {
            let size = 76.0;
            match state.texture.as_ref() {
                Some(texture) => {
                    ui.add(
                        egui::Image::new(egui::ImageSource::Texture(
                            (texture.id(), vec2(size, size)).into(),
                        ))
                        .corner_radius(8),
                    );
                }
                None => {
                    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
                    let cr = egui::CornerRadius::same(8);
                    ui.painter()
                        .rect_filled(rect, cr, theme.accent.with_alpha(28));
                    let mark: String = state
                        .draft
                        .name
                        .split_whitespace()
                        .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
                        .take(2)
                        .collect();
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        mark.to_uppercase(),
                        fonts::heading(22.0),
                        theme.accent.c(),
                    );
                }
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                let name = if state.draft.name.trim().is_empty() {
                    "Unnamed bot"
                } else {
                    state.draft.name.trim()
                };
                ui.label(
                    RichText::new(name)
                        .font(fonts::heading(20.0))
                        .color(theme.text.c()),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(if state.draft.tagline.trim().is_empty() {
                        "No tagline yet."
                    } else {
                        state.draft.tagline.trim()
                    })
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
                );
            });
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                theme,
                state.draft.personality.opening_style.label(),
                theme.text_dim.c(),
            );
            widgets::chip(
                ui,
                theme,
                state.draft.personality.book.label(),
                theme.text_dim.c(),
            );
            widgets::chip(
                ui,
                theme,
                state.draft.personality.signature.label(),
                theme.text_dim.c(),
            );
        });

        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        if let Some((_, chesscom, fide)) = triple {
            ui.horizontal(|ui| {
                rating(ui, theme, "Stockfish", &elo.to_string());
                rating(ui, theme, "Chess.com", &chesscom.to_string());
                rating(ui, theme, "FIDE", &fide.to_string());
            });
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{band_label} · {} rating map",
                if curve.is_calibrated_at(elo) {
                    "calibrated"
                } else {
                    "provisional"
                }
            ))
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );

        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        measure(ui, theme, "Aggression", state.draft.personality.aggression);
        measure(
            ui,
            theme,
            "Trades",
            state.draft.personality.trade_preference,
        );
        measure(ui, theme, "Endgame", state.draft.personality.endgame_skill);
        measure(
            ui,
            theme,
            "Blunder rate",
            state.draft.personality.blunder_rate,
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "Thinks at {:.2}× the band's normal time.",
                state.draft.personality.thinking_speed
            ))
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );
    });
}

fn library(
    bots: &[Bot],
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    action: &mut Option<Action>,
) {
    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Your bots");
        ui.add_space(8.0);
        if bots.is_empty() {
            ui.label(
                RichText::new("No custom bots yet. Save one and it joins your ladder.")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for bot in bots {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&bot.name)
                            .font(fonts::heading(13.0))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            bot.reference_elo,
                            bot.personality.opening_style.label()
                        ))
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, theme, "Edit", ButtonKind::Ghost).clicked() {
                        *action = Some(Action::Load(bot.id));
                    }
                });
            });
            ui.add_space(4.0);
        }
    });
}

fn rating(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
        );
        ui.label(
            RichText::new(value)
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
    });
    ui.add_space(14.0);
}

fn measure(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: f32) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::mono(10.5))
                .color(theme.text_dim.c()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.0}%", value * 100.0))
                    .font(fonts::mono(10.5))
                    .color(theme.text.c()),
            );
        });
    });
    ui.add_space(2.0);
    widgets::progress(ui, theme, value, 4.0);
    ui.add_space(6.0);
}

fn trait_slider(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    value: &mut f32,
    hint: &str,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::mono(10.5))
                .color(theme.text_dim.c()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.0}%", *value * 100.0))
                    .font(fonts::mono(10.5))
                    .color(theme.text.c()),
            );
        });
    });
    widgets::slider(ui, theme, value, 0.0..=1.0, 0.01, "");
    ui.label(
        RichText::new(hint)
            .font(fonts::prose(10.5))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
}

fn field_label(ui: &mut egui::Ui, theme: &crate::theme::Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
    );
    ui.add_space(3.0);
}

fn text_field(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    value: &mut String,
    hint: &str,
    max: usize,
) {
    widgets::text_field_sized_limited(ui, theme, value, hint, ui.available_width(), max);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_is_safe_for_a_file_name() {
        assert_eq!(slug("Sable Knight"), "sable-knight");
        assert_eq!(slug("  "), "bot");
        assert_eq!(slug("Bot / One?"), "bot-one");
    }

    #[test]
    fn the_crop_never_leaves_the_image() {
        // A 400×200 source cannot be panned outside its own pixels.
        let source = RgbaImage::from_pixel(400, 200, image::Rgba([20, 20, 20, 255]));
        let mut state = BuilderState::new();
        state.source = Some(source);
        state.crop = Crop {
            zoom: 4.0,
            x: -1.0,
            y: 1.0,
        };
        // Rebaking needs a context for the texture; the PNG is built first, so
        // a headless context is enough here.
        state.rebake(&egui::Context::default());
        let png = state.avatar_png.clone().expect("a cropped PNG");
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (AVATAR_OUT, AVATAR_OUT));
    }

    #[test]
    fn oversize_uploads_are_shrunk_before_cropping() {
        let mut image = RgbaImage::from_pixel(3000, 1500, image::Rgba([0, 0, 0, 255]));
        limit(&mut image, 1024);
        assert_eq!(image.dimensions(), (1024, 512));
    }
}
