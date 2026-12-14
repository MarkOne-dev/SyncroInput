//! SyncroInput desktop configuration and control application built with GPUI Kit.

mod actions;
mod app;
mod components;
mod config_form;
mod ipc_client;
mod types;
mod updater;
mod views;

use app::SyncroApp;
use gpui_kit::{AppContext as _, TaskExt as _, WindowOptions, px, size};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::centered(
                    None,
                    size(px(1020.0), px(700.0)),
                    cx,
                ))),
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| SyncroApp::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
