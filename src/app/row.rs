use relm4::{
    RelmWidgetExt,
    gtk::{self, prelude::*},
};

use crate::applications::Application;

pub(super) fn application_row(application: &Application) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.set_margin_all(12);

    let icon = gtk::Image::from_gicon(&application.icon);
    icon.set_pixel_size(32);
    content.append(&icon);

    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_hexpand(true);

    let name = gtk::Label::new(Some(&application.name));
    name.set_halign(gtk::Align::Start);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    labels.append(&name);

    let description = match &application.description {
        Some(description) => gtk::Label::new(Some(description)),
        None => {
            let label = gtk::Label::new(Some("No description"));
            label.add_css_class("no-description");
            label
        }
    };
    description.set_halign(gtk::Align::Start);
    description.set_ellipsize(gtk::pango::EllipsizeMode::End);
    description.add_css_class("dim-label");
    labels.append(&description);

    content.append(&labels);

    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&content));
    row
}
