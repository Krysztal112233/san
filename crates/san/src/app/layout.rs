use relm4::gtk::{self, prelude::*};

use super::widgets::{ResultsPanel, SearchPanel};

const CONTENT_WIDTH: i32 = 720;

pub(super) struct LauncherLayout {
    pub(super) content: gtk::Box,
    pub(super) search: SearchPanel,
    pub(super) results: ResultsPanel,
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
                add_css_class: "san-content",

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
