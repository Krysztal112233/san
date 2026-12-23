mod animation;
mod input;
mod layout;
mod row;
mod scrolling;
mod window;

use std::{cell::Cell, rc::Rc};

use animation::{animate_content_in, animate_content_out, animations_enabled, next_animation};
use gtk::prelude::*;
use layout::LauncherLayout;
use relm4::{RelmApp, gtk, prelude::*};
use row::application_row;
use scrolling::scroll_to_row;
use tracing::error;
use window::{configure_layer_shell, content_margin, load_css};

use crate::applications::Applications;

pub fn run(applications: Applications) {
    RelmApp::new("io.github.krysztal112233.san").run::<LauncherApp>(applications);
}

struct LauncherApp {
    applications: Applications,
    query: String,
    results: Vec<usize>,
    results_dirty: Cell<bool>,
    selected: usize,
    status: String,
    closing: bool,
    layout: LauncherLayout,
    animation_generation: Rc<Cell<u64>>,
    scroll_animation_generation: Rc<Cell<u64>>,
    window: gtk::Window,
}

#[derive(Debug)]
enum LauncherMsg {
    QueryChanged(String),
    SelectNext,
    SelectPrevious,
    ActivateSelected,
    Activate(usize),
    Dismiss,
}

impl LauncherApp {
    fn refresh_results(&mut self) {
        self.results = if self.query.trim().is_empty() {
            Vec::new()
        } else {
            self.applications.search(&self.query)
        };
        self.results_dirty.set(true);
        self.selected = 0;
    }

    fn select_next(&mut self) {
        if self.selected + 1 < self.results.len() {
            self.selected += 1;
        }
    }

    fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    fn activate(&mut self, result_index: usize) {
        let application = self
            .results
            .get(result_index)
            .and_then(|index| self.applications.get(*index))
            .cloned();

        if let Some(application) = application {
            match application.launch() {
                Ok(()) => self.dismiss(),
                Err(error) => {
                    error!(error = %error, "application launch failed");
                    self.status = format!("无法启动 {}：{}", application.name, error.glib_error());
                }
            }
        }
    }

    fn dismiss(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        next_animation(&self.scroll_animation_generation);
        animate_content_out(
            &self.layout.content,
            &self.window,
            self.animation_generation.clone(),
        );
    }
}

#[relm4::component]
impl SimpleComponent for LauncherApp {
    type Init = Applications;
    type Input = LauncherMsg;
    type Output = ();

    view! {
        gtk::Window {
            set_title: Some("san"),
            set_default_size: (0, 0),
            add_css_class: "san-launcher",
        }
    }

    fn init(
        applications: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        configure_layer_shell(&root);
        load_css();

        let animation_generation = Rc::new(Cell::new(0));
        let model = Self {
            applications,
            query: String::new(),
            results: Vec::new(),
            results_dirty: Cell::new(true),
            selected: 0,
            status: String::new(),
            closing: false,
            layout: LauncherLayout::new(),
            animation_generation: animation_generation.clone(),
            scroll_animation_generation: Rc::new(Cell::new(0)),
            window: root.clone(),
        };

        let widgets = view_output!();
        model.layout.content.set_opacity(0.0);
        if !animations_enabled() {
            model.layout.results.root.set_transition_duration(0);
        }
        input::connect(&model.layout, &root, &sender);

        // Layer-shell configures the surface after map; track the actual allocation.
        let content = model.layout.content.clone();
        let size_probe = window::attach_content(&root, &content);
        let target_margin = Rc::new(Cell::new(0));
        let reveal_started = Rc::new(Cell::new(false));
        size_probe.connect_resize(move |_, _width, height| {
            let Some(margin) = content_margin(height) else {
                return;
            };
            target_margin.set(margin);
            if reveal_started.replace(true) {
                content.set_margin_top(margin);
            } else {
                animate_content_in(
                    &content,
                    target_margin.clone(),
                    animation_generation.clone(),
                );
            }
        });

        ComponentParts { model, widgets }
    }

    fn update(&mut self, message: Self::Input, _sender: ComponentSender<Self>) {
        if self.closing {
            return;
        }

        match message {
            LauncherMsg::QueryChanged(query) => {
                self.query = query;
                self.status.clear();
                self.refresh_results();
            }
            LauncherMsg::SelectNext => self.select_next(),
            LauncherMsg::SelectPrevious => self.select_previous(),
            LauncherMsg::ActivateSelected => self.activate(self.selected),
            LauncherMsg::Activate(index) => self.activate(index),
            LauncherMsg::Dismiss => self.dismiss(),
        }
    }

    fn post_view() {
        let layout = &model.layout;
        layout
            .results
            .sync(&model.query, !model.results.is_empty(), &model.status);

        let results = &layout.results.list;
        let results_scroll = &layout.results.scroll;
        if model.results_dirty.replace(false) {
            while let Some(row) = results.row_at_index(0) {
                results.remove(&row);
            }

            for application_index in &model.results {
                if let Some(application) = model.applications.get(*application_index) {
                    results.append(&application_row(application));
                }
            }
            next_animation(&model.scroll_animation_generation);
            results_scroll.vadjustment().set_value(0.0);
        }

        if let Some(row) = results.row_at_index(model.selected as i32) {
            results.select_row(Some(&row));
            scroll_to_row(results_scroll, &row, &model.scroll_animation_generation);
        }
    }
}
