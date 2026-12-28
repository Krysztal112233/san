use relm4::gtk::{self, prelude::*};

use super::provider_token::{accent_color, error_color, style_lookup, style_token};
use crate::{app::window::SEARCH_HEIGHT, query::ProviderInputState};

pub(in crate::app) struct SearchPanel {
    pub(in crate::app) root: gtk::Box,
    pub(in crate::app) entry: gtk::Entry,
    completion: gtk::Label,
}

impl SearchPanel {
    pub(in crate::app) fn new() -> Self {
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

    pub(in crate::app) fn sync_provider(&self, query: &str, state: &ProviderInputState) {
        let attrs = gtk::pango::AttrList::new();
        let mut completion = None;

        match state {
            ProviderInputState::Default => {}
            ProviderInputState::Lookup { completion: suffix } => {
                style_lookup(&attrs, query.len());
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
