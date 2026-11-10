//! `sietch-gui`: opens the harness window.

use std::sync::Arc;

use gpui_kit::{AppContext, WindowOptions};
use sietch_common::SystemClock;
use sietch_gui::{
    Scheme, ScreenRegistry, Services, Shell, Theme, client::MockClient, screens::health,
};

fn main() {
    tracing_subscriber::fmt::init();

    let mut registry = ScreenRegistry::new();
    if let Err(error) = registry.register(health::entry()) {
        tracing::error!(%error, "could not register the screens");
        return;
    }
    let services = Services {
        client: Arc::new(MockClient::demo(Arc::new(SystemClock))),
    };

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        sietch_gui::theme::scale::install_fonts(cx);
        cx.set_global(Theme::of(Scheme::default()));
        let opened = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| Shell::new(registry, services))
        });
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the window");
            cx.quit();
        }
    });
}
