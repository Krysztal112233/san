use relm4::{
    RelmWidgetExt,
    gtk::{self, prelude::*},
};

use san_core::{ListItem, ProviderId, ProviderManifest};

use crate::query::provider_tag;

fn row(title: &str, description: Option<&str>, icon_source: gtk::gio::Icon) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.set_margin_all(12);

    let icon = gtk::Image::from_gicon(&icon_source);
    icon.set_pixel_size(32);
    content.append(&icon);

    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_hexpand(true);

    let name = gtk::Label::new(Some(title));
    name.set_halign(gtk::Align::Start);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    labels.append(&name);

    let description = match description {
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

pub(in crate::app) fn item_row(item: &ListItem) -> gtk::ListBoxRow {
    let icon_source = item
        .icon
        .clone()
        .unwrap_or_else(|| gtk::gio::ThemedIcon::new("image-missing").upcast());
    row(&item.title, item.description.as_deref(), icon_source)
}

pub(in crate::app) fn provider_row(
    provider: &ProviderId,
    manifest: Option<&ProviderManifest>,
) -> gtk::ListBoxRow {
    let title = provider_tag(provider);
    let (description, icon_source) = match manifest {
        Some(manifest) => (
            format!("{} · 搜索此 provider", manifest.name),
            manifest.icon.clone(),
        ),
        None => (
            "搜索此 provider".to_owned(),
            gtk::gio::ThemedIcon::new("system-search-symbolic").upcast(),
        ),
    };
    row(&title, Some(&description), icon_source)
}
