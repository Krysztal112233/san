use relm4::{
    ComponentSender,
    gtk::{self, prelude::*},
};

use super::{LauncherApp, LauncherMsg, layout::LauncherLayout};

pub(super) fn connect(
    layout: &LauncherLayout,
    window: &gtk::Window,
    sender: &ComponentSender<LauncherApp>,
) {
    connect_search(layout, sender);
    connect_results(layout, sender);
    connect_keyboard(layout, sender);
    connect_outside_click(layout, window, sender);
}

fn connect_search(layout: &LauncherLayout, sender: &ComponentSender<LauncherApp>) {
    let entry = &layout.search.entry;

    entry.connect_map(|entry| {
        entry.grab_focus();
    });

    let changed_sender = sender.clone();
    entry.connect_changed(move |entry| {
        changed_sender.input(LauncherMsg::QueryChanged(entry.text().into()));
    });

    let activate_sender = sender.clone();
    entry.connect_activate(move |_| {
        activate_sender.input(LauncherMsg::ActivateSelected);
    });
}

fn connect_results(layout: &LauncherLayout, sender: &ComponentSender<LauncherApp>) {
    let sender = sender.clone();
    layout.results.list.connect_row_activated(move |_, row| {
        sender.input(LauncherMsg::Activate(row.index() as usize));
    });
}

fn connect_keyboard(layout: &LauncherLayout, sender: &ComponentSender<LauncherApp>) {
    let key_events = gtk::EventControllerKey::new();
    key_events.set_propagation_phase(gtk::PropagationPhase::Capture);
    let sender = sender.clone();
    key_events.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::Key;

        let control = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let message = match key {
            Key::Up => LauncherMsg::SelectPrevious,
            Key::Down => LauncherMsg::SelectNext,
            Key::k if control => LauncherMsg::SelectPrevious,
            Key::j if control => LauncherMsg::SelectNext,
            Key::Tab => LauncherMsg::CompleteSelected,
            Key::Escape => LauncherMsg::Dismiss,
            _ => return gtk::glib::Propagation::Proceed,
        };
        sender.input(message);
        gtk::glib::Propagation::Stop
    });
    layout.search.entry.add_controller(key_events);
}

fn connect_outside_click(
    layout: &LauncherLayout,
    window: &gtk::Window,
    sender: &ComponentSender<LauncherApp>,
) {
    let click_events = gtk::GestureClick::new();
    click_events.set_propagation_phase(gtk::PropagationPhase::Capture);

    let content = layout.content.clone();
    let click_window = window.clone();
    let sender = sender.clone();

    click_events.connect_pressed(move |_, _, x, y| {
        let clicked_content = content.compute_bounds(&click_window).is_some_and(|bounds| {
            bounds.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))
        });
        if !clicked_content {
            sender.input(LauncherMsg::Dismiss);
        }
    });
    window.add_controller(click_events);
}
