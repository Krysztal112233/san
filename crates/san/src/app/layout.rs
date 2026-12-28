use relm4::{
    RelmWidgetExt,
    gtk::{self, prelude::*},
};

use super::window::SEARCH_HEIGHT;

const CONTENT_WIDTH: i32 = 720;

pub(super) struct LauncherLayout {
    pub(super) content: gtk::Box,
    pub(super) search: SearchPanel,
    pub(super) results: ResultsPanel,
}

pub(super) struct SearchPanel {
    root: gtk::Box,
    pub(super) entry: gtk::Entry,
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

                #[name = "entry"]
                gtk::Entry {
                    set_placeholder_text: Some("搜索应用..."),
                    set_hexpand: true,
                    add_css_class: "search-entry",
                },
            }
        }

        Self { root, entry }
    }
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
