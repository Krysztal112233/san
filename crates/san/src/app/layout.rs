use relm4::{
    RelmWidgetExt,
    gtk::{self, prelude::*},
};

use super::window::SEARCH_HEIGHT;
use crate::query::ProviderInputState;

const CONTENT_WIDTH: i32 = 720;
const LOOKUP_FOREGROUND_ALPHA: u16 = 0x9400;
const TOKEN_BACKGROUND_ALPHA: u16 = 0x3800;

pub(super) struct LauncherLayout {
    pub(super) content: gtk::Box,
    pub(super) search: SearchPanel,
    pub(super) results: ResultsPanel,
}

pub(super) struct SearchPanel {
    root: gtk::Box,
    pub(super) entry: gtk::Entry,
    completion: gtk::Label,
}

pub(super) struct ResultsPanel {
    pub(super) root: gtk::Revealer,
    pub(super) scroll: gtk::ScrolledWindow,
    pub(super) list: gtk::ListBox,
    empty_label: gtk::Label,
    status_label: gtk::Label,
}

impl LauncherLayout {
    pub(super) fn new() -> Self {
        let search = SearchPanel::new();
        let results = ResultsPanel::new();

        relm4::view! {
            content = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Start,
                set_width_request: CONTENT_WIDTH,

                append = &search.root.clone(),
                append = &results.root.clone(),
            }
        }

        Self {
            content,
            search,
            results,
        }
    }
}

impl SearchPanel {
    fn new() -> Self {
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Horizontal,
                set_spacing: 12,
                set_height_request: SEARCH_HEIGHT,
                add_css_class: "search-panel",

                gtk::Image {
                    set_icon_name: Some("system-search-symbolic"),
                    set_pixel_size: 20,
                    add_css_class: "search-icon",
                },

                #[name = "overlay"]
                gtk::Overlay {
                    set_hexpand: true,

                    #[wrap(Some)]
                    set_child: entry = &gtk::Entry {
                        set_placeholder_text: Some("搜索应用..."),
                        set_hexpand: true,
                        add_css_class: "search-entry",
                    },

                    add_overlay: completion = &gtk::Label {
                        set_halign: gtk::Align::Start,
                        set_valign: gtk::Align::Center,
                        set_can_target: false,
                        add_css_class: "provider-completion",
                        set_visible: false,
                    },
                },
            }
        }

        overlay.set_measure_overlay(&completion, false);
        Self {
            root,
            entry,
            completion,
        }
    }

    pub(super) fn sync_provider(&self, query: &str, state: &ProviderInputState) {
        let attrs = gtk::pango::AttrList::new();
        let mut completion = None;

        match state {
            ProviderInputState::Default => {}
            ProviderInputState::Lookup { completion: suffix } => {
                insert_attribute(
                    &attrs,
                    gtk::pango::AttrInt::new_foreground_alpha(LOOKUP_FOREGROUND_ALPHA).into(),
                    0,
                    query.len(),
                );
                completion = suffix.as_deref();
            }
            ProviderInputState::Invalid { token_len } => {
                style_token(&attrs, *token_len, error_color(&self.entry));
            }
            ProviderInputState::Confirmed { token_len } => {
                style_token(&attrs, *token_len, accent_color(&self.entry));
            }
        }

        self.entry.set_attributes(&attrs);

        if let Some(suffix) = completion {
            self.completion.set_label(suffix);
            self.completion.set_visible(true);
            let width = self.entry.create_pango_layout(Some(query)).pixel_size().0;
            self.completion.set_margin_start(width);
        } else {
            self.completion.set_visible(false);
        }
    }
}

fn is_dark_theme(entry: &gtk::Entry) -> bool {
    let color = entry.color();
    color.red() * 0.2126 + color.green() * 0.7152 + color.blue() * 0.0722 > 0.5
}

fn error_color(entry: &gtk::Entry) -> gtk::gdk::RGBA {
    if is_dark_theme(entry) {
        rgba("#ff7b63")
    } else {
        rgba("#c01c28")
    }
}

fn accent_color(entry: &gtk::Entry) -> gtk::gdk::RGBA {
    if is_dark_theme(entry) {
        rgba("#78aeed")
    } else {
        rgba("#1c71d8")
    }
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

fn style_token(attrs: &gtk::pango::AttrList, end: usize, color: gtk::gdk::RGBA) {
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

impl ResultsPanel {
    fn new() -> Self {
        relm4::view! {
            root = gtk::Revealer {
                set_margin_top: 12,
                set_transition_type: gtk::RevealerTransitionType::Crossfade,
                set_transition_duration: 140,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "results-panel",

                    #[name = "empty_label"]
                    gtk::Label {
                        set_label: "没有找到匹配的结果",
                        set_margin_all: 24,
                        add_css_class: "dim-label",
                    },

                    #[name = "scroll"]
                    gtk::ScrolledWindow {
                        set_hscrollbar_policy: gtk::PolicyType::Never,
                        set_vscrollbar_policy: gtk::PolicyType::External,
                        set_propagate_natural_height: true,
                        set_max_content_height: 190,
                        set_visible: false,

                        #[name = "list"]
                        gtk::ListBox {
                            set_selection_mode: gtk::SelectionMode::Single,
                            set_activate_on_single_click: true,
                            add_css_class: "results",
                        },
                    },

                    gtk::Separator::new(gtk::Orientation::Horizontal),

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 12,
                        set_margin_all: 10,

                        gtk::Label {
                            set_label: "↑↓ / Ctrl-j/k 选择 · Enter 启动 · Esc 关闭",
                            add_css_class: "dim-label",
                        },

                        #[name = "status_label"]
                        gtk::Label {
                            set_hexpand: true,
                            set_halign: gtk::Align::End,
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                            add_css_class: "error-label",
                            set_visible: false,
                        },
                    },
                },
            }
        }

        Self {
            root,
            scroll,
            list,
            empty_label,
            status_label,
        }
    }

    pub(super) fn sync(&self, query: &str, has_results: bool, status: &str) {
        self.root
            .set_reveal_child(!query.trim().is_empty() || has_results || !status.is_empty());
        self.empty_label.set_visible(!has_results);
        self.scroll.set_visible(has_results);
        self.status_label.set_label(status);
        self.status_label.set_visible(!status.is_empty());
    }
}
