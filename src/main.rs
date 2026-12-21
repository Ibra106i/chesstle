//! Chesstle: native desktop application entry point.

// No console window for release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod auth;
#[cfg(feature = "capture-tool")]
mod capture;
mod chess_core;
mod data;
mod engine;
mod import;
mod jobs;
mod learn;
mod legal;
mod locale;
mod perf;
mod review;
mod session;
mod shortcuts;
mod sound;
mod theme;
mod ui;
mod ui_thread;
mod version;

#[cfg(test)]
#[path = "../tests/adversarial/mod.rs"]
mod adversarial;

use tracing_subscriber::EnvFilter;

fn main() -> eframe::Result<()> {
    if std::env::args()
        .skip(1)
        .any(|arg| arg == "--version" || arg == "-V")
    {
        println!("{}", version::display());
        return Ok(());
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,chess_trainer=debug"));
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    tracing_subscriber::registry()
        .with(perf::latency::SwapLayer)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(false)
                .compact(),
        )
        .init();

    if perf::harness::maybe_run() {
        return Ok(());
    }
    #[cfg(feature = "capture-tool")]
    if let Some(code) = capture::maybe_run_headless() {
        std::process::exit(code);
    }

    // Record panics locally so the next launch can offer to send the report.
    // Nothing is uploaded from the hook itself.
    legal::crash::install_panic_hook();

    // The screenshot harness captures one viewport, so a taller window is how a
    // long column gets checked in one image. Ignored unless a shot run is on.
    let mut size = [1440.0, 920.0];
    #[cfg_attr(not(feature = "capture-tool"), allow(unused_mut))]
    let mut undecorated = false;
    #[cfg(feature = "capture-tool")]
    if let Some(capture_size) = capture::window_size() {
        size = capture_size;
        undecorated = true;
    }
    if std::env::var_os("CT_SHOT_DIR").is_some()
        && let Ok(custom) = std::env::var("CT_SHOT_SIZE")
        && let Some((w, h)) = custom.split_once('x')
        && let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>())
        && w >= 1080.0
        && h >= 700.0
    {
        size = [w, h];
    }
    // `CT_SHOT_PPP` enlarges the physical window by the same factor egui uses,
    // keeping the logical layout at its normal 1440x920 size.
    if let Some(ppp) = app::shot::pixels_per_point() {
        size = [size[0] * ppp, size[1] * ppp];
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([1080.0, 700.0])
        .with_title("Chesstle")
        // Wayland app id matches chesstle.desktop so the launcher icon is found.
        .with_app_id("chesstle");
    // Taskbar/window-switcher icon; eframe persistence is off, so app_id above
    // does not move any storage location.
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/brand-256.png"))
    {
        viewport = viewport.with_icon(icon);
    }
    if undecorated {
        viewport = viewport
            .with_decorations(false)
            .with_min_inner_size(size)
            .with_active(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        // egui already feathers its own 2D shapes; MSAA quadruples the swap
        // chain cost for no visible gain. The UI uses no depth or stencil.
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        glow_options: eframe::egui_glow::GlowConfiguration {
            // Present paced to the display instead of spinning fixed frames.
            vsync: true,
            hardware_acceleration: eframe::egui_glow::HardwareAcceleration::Preferred,
            ..Default::default()
        },
        ..Default::default()
    };

    eframe::run_native(
        "Chesstle",
        options,
        Box::new(|cc| match app::App::boot(cc) {
            Ok(app) => Ok(Box::new(app) as Box<dyn eframe::App>),
            Err(e) => {
                tracing::error!("startup failed: {e:#}");
                Err(Box::new(std::io::Error::other(format!("{e:#}"))))
            }
        }),
    )
}
