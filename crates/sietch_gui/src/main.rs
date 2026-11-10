//! `sietch-gui`: opens the harness window.

use gpui_kit::{AppContext, WindowOptions};
use sietch_gui::{Scheme, Shell};

fn main() {
    tracing_subscriber::fmt::init();

    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        let opened = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| Shell::new(Scheme::default()))
        });
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the window");
            cx.quit();
        }
    });
}
