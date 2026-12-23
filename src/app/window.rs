use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use relm4::gtk::{self, prelude::*};

pub(super) const SEARCH_HEIGHT: i32 = 72;
const GOLDEN_SECTION: f64 = 0.382;

pub(super) fn configure_layer_shell(window: &gtk::Window) {
    window.init_layer_shell();
    window.set_namespace(Some("san"));
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
}

pub(super) fn attach_content(window: &gtk::Window, content: &gtk::Box) -> gtk::DrawingArea {
    let size_probe = gtk::DrawingArea::new();
    size_probe.set_hexpand(true);
    size_probe.set_vexpand(true);
    size_probe.set_can_target(false);

    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&size_probe));
    window.set_child(None::<&gtk::Widget>);
    overlay.add_overlay(content);
    window.set_child(Some(&overlay));

    size_probe
}

pub(super) fn content_margin(height: i32) -> Option<i32> {
    if height <= 0 {
        return None;
    }

    let search_center = height as f64 * GOLDEN_SECTION;
    let margin_top = (search_center - SEARCH_HEIGHT as f64 / 2.0)
        .round()
        .max(16.0) as i32;
    Some(margin_top)
}

pub(super) fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("../style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
