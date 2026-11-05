mod app;
mod config;
mod diagnostics;
mod document;
mod media;
mod print;
mod scan;
mod theme;
mod ui;

use gpui::{
    App, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, actions,
    prelude::*, px, size,
};

use crate::app::Suri;

actions!(
    suri,
    [
        OpenFiles,
        PasteClipboard,
        PrintDocument,
        RefreshPrinter,
        ShowDiagnostics,
        ShowScan,
        ShowThemes,
        NextPage,
        PreviousPage,
        CloseOverlay,
        QuitSuri
    ]
);

fn main() {
    env_logger::init();
    if let Err(error) = theme::ensure_dirs() {
        log::warn!("could not prepare Suri directories: {error}");
    }

    Application::new().run(|cx: &mut App| {
        cx.bind_keys([
            KeyBinding::new("secondary-o", OpenFiles, None),
            KeyBinding::new("secondary-v", PasteClipboard, None),
            KeyBinding::new("secondary-p", PrintDocument, None),
            KeyBinding::new("secondary-r", RefreshPrinter, None),
            KeyBinding::new("secondary-d", ShowDiagnostics, None),
            KeyBinding::new("secondary-shift-s", ShowScan, None),
            KeyBinding::new("secondary-t", ShowThemes, None),
            KeyBinding::new("right", NextPage, None),
            KeyBinding::new("left", PreviousPage, None),
            KeyBinding::new("escape", CloseOverlay, None),
            KeyBinding::new("secondary-q", QuitSuri, None),
        ]);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Suri · 刷り".into()),
                    ..Default::default()
                }),
                app_id: Some("suri".into()),
                window_min_size: Some(size(px(1040.0), px(700.0))),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Suri::new(cx));
                let focus = view.read(cx).focus_handle.clone();
                window.focus(&focus);
                view
            },
        )
        .expect("failed to open Suri window");

        cx.activate(true);
    });
}
