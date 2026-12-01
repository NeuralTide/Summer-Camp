//! Summer Camp's native application. No web server or Node runtime is needed.
use gpui::AppContext;
mod app;
mod build;
mod course;
mod exercise;
mod exercises;
mod home;
mod interactive;
mod lecture;
mod library;
mod outline;
mod player;
mod profile;
mod results;
mod screens;
mod settings;
mod sourced;
mod sources;
mod transfer;
mod style;
mod voice;
mod widget_svg;
use gpui::{App, Application, Bounds, WindowBounds, WindowOptions, px, size};
use std::sync::Arc;
/// Minimal stderr logger for GPUI's and our `log` output. `RUST_LOG` sets the
/// level (error, warn, info, debug, trace); the default is `warn`.
struct StderrLog;
impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::max_level()
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}
fn init_log() {
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|l| l.parse().ok())
        .unwrap_or(log::LevelFilter::Warn);
    if log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(level);
    }
}
fn main() {
    init_log();
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("async runtime"),
    );
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if let Err(e) = runtime.block_on(camp_engine::mcp::stdio()) {
            eprintln!("MCP: {e}");
            std::process::exit(1);
        }
        return;
    }
    Application::new()
        .with_assets(camp_ui::Assets)
        .run(move |cx: &mut App| {
            camp_ui::init(cx);
            let bounds = Bounds::centered(None, size(px(1440.0), px(960.0)), cx);
            let runtime = runtime.clone();
            cx.open_window(
                WindowOptions {
                    app_id: Some("summer-camp".into()),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Summer Camp".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |_, cx| cx.new(|cx| app::CampApp::new(runtime, cx)),
            )
            .expect("open window");
            cx.activate(true);
        });
}
