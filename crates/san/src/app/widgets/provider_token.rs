use relm4::gtk::{self, prelude::WidgetExt};

const LOOKUP_FOREGROUND_ALPHA: u16 = 0x9400;
const TOKEN_BACKGROUND_ALPHA: u16 = 0x3800;

pub(super) fn style_lookup(attrs: &gtk::pango::AttrList, end: usize) {
    insert_attribute(
        attrs,
        gtk::pango::AttrInt::new_foreground_alpha(LOOKUP_FOREGROUND_ALPHA).into(),
        0,
        end,
    );
}

pub(super) fn style_token(attrs: &gtk::pango::AttrList, end: usize, color: gtk::gdk::RGBA) {
    let foreground = gtk::pango::AttrColor::new_foreground(
        color_channel(color.red()),
        color_channel(color.green()),
        color_channel(color.blue()),
    )
    .into();
    let background = gtk::pango::AttrColor::new_background(
        color_channel(color.red()),
        color_channel(color.green()),
        color_channel(color.blue()),
    )
    .into();
    let background_alpha = gtk::pango::AttrInt::new_background_alpha(TOKEN_BACKGROUND_ALPHA).into();

    insert_attribute(attrs, foreground, 0, end);
    insert_attribute(attrs, background, 0, end);
    insert_attribute(attrs, background_alpha, 0, end);
}

pub(super) fn error_color(entry: &gtk::Entry) -> gtk::gdk::RGBA {
    if is_dark_theme(entry) {
        rgba("#ff7b63")
    } else {
        rgba("#c01c28")
    }
}

pub(super) fn accent_color(entry: &gtk::Entry) -> gtk::gdk::RGBA {
    if is_dark_theme(entry) {
        rgba("#78aeed")
    } else {
        rgba("#1c71d8")
    }
}

fn is_dark_theme(entry: &gtk::Entry) -> bool {
    let color = entry.color();
    color.red() * 0.2126 + color.green() * 0.7152 + color.blue() * 0.0722 > 0.5
}

fn rgba(value: &str) -> gtk::gdk::RGBA {
    gtk::gdk::RGBA::parse(value).expect("color literal must be valid")
}

fn color_channel(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16
}

fn insert_attribute(
    attrs: &gtk::pango::AttrList,
    mut attribute: gtk::pango::Attribute,
    start: usize,
    end: usize,
) {
    if start >= end {
        return;
    }
    attribute.set_start_index(start as u32);
    attribute.set_end_index(end as u32);
    attrs.insert(attribute);
}
