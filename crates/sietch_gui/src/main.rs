//! `sietch-gui`: opens the harness window.

use std::sync::Arc;

use gpui_kit::{AppContext, WindowOptions};
use sietch_common::SystemClock;
use sietch_gui::{
    Scheme, ScreenRegistry, Services, Shell,
    client::MockClient,
    screens::{approvals, chat, health},
    theme,
};

fn main() {
    tracing_subscriber::fmt::init();

    let mut registry = ScreenRegistry::new();
    // Chat is the app's main screen: first, so it is the one the window opens on.
    for entry in [chat::entry(), approvals::entry(), health::entry()] {
        if let Err(error) = registry.register(entry) {
            tracing::error!(%error, "could not register the screens");
            return;
        }
    }
    let clock = Arc::new(SystemClock);
    let services = Services {
        client: Arc::new(MockClient::demo(clock.clone())),
        clock,
    };

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        theme::fonts::install(cx);
        theme::apply(Scheme::default(), cx);
        let opened = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| Shell::new(registry, services, Scheme::default()))
        });
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the window");
            cx.quit();
        }
    });
}
