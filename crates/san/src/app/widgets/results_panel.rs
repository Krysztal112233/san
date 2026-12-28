use relm4::{
    RelmWidgetExt,
    gtk::{self, prelude::*},
};

pub(in crate::app) struct ResultsPanel {
    pub(in crate::app) root: gtk::Revealer,
    pub(in crate::app) scroll: gtk::ScrolledWindow,
    pub(in crate::app) list: gtk::ListBox,
    empty_label: gtk::Label,
    status_label: gtk::Label,
}

impl ResultsPanel {
    pub(in crate::app) fn new() -> Self {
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

    pub(in crate::app) fn sync(&self, query: &str, has_results: bool, status: &str) {
        self.root
            .set_reveal_child(!query.trim().is_empty() || !status.is_empty());
        self.empty_label.set_visible(!has_results);
        self.scroll.set_visible(has_results);
        self.status_label.set_label(status);
        self.status_label.set_visible(!status.is_empty());
    }
}
