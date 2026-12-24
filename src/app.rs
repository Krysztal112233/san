mod animation;
mod input;
mod layout;
mod row;
mod scrolling;
mod window;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use animation::{
    DismissAction, animate_content_in, animate_content_out, animations_enabled, next_animation,
};
use gtk::prelude::*;
use gtk4_layer_shell::{KeyboardMode, LayerShell};
use layout::LauncherLayout;
use relm4::{RelmApp, gtk, prelude::*};
use row::application_row;
use scrolling::scroll_to_row;
use tracing::{error, warn};
use window::{configure_layer_shell, content_margin, load_css};

use crate::applications::Applications;

type ActivationSender = Rc<RefCell<Option<ComponentSender<LauncherApp>>>>;

pub fn run(applications: Applications, daemon: bool) {
    let activation_sender = ActivationSender::default();
    let app = RelmApp::new("io.github.krysztal112233.san")
        .visible_on_activate(false)
        .with_args(vec!["san".to_string()]);

    relm4::main_application().connect_activate({
        let activation_sender = activation_sender.clone();
        move |_| {
            if let Some(sender) = activation_sender.borrow().as_ref() {
                sender.input(LauncherMsg::Show);
            }
        }
    });

    app.run::<LauncherApp>(LauncherInit {
        applications,
        daemon,
        activation_sender,
    });
}

struct LauncherInit {
    applications: Applications,
    daemon: bool,
    activation_sender: ActivationSender,
}

struct LauncherApp {
    applications: Applications,
    query: String,
    results: Vec<usize>,
    results_dirty: Cell<bool>,
    selected: usize,
    status: String,
    closing: bool,
    daemon: bool,
    prewarming: bool,
    has_shown: bool,
    layout: LauncherLayout,
    target_margin: Rc<Cell<i32>>,
    animation_generation: Rc<Cell<u64>>,
    scroll_animation_generation: Rc<Cell<u64>>,
    window: gtk::Window,
}

#[derive(Debug)]
enum LauncherMsg {
    Show,
    QueryChanged(String),
    SelectNext,
    SelectPrevious,
    ActivateSelected,
    Activate(usize),
    Dismiss,
}

impl LauncherApp {
    fn show(&mut self) {
        self.closing = false;
        next_animation(&self.scroll_animation_generation);

        if self.prewarming {
            self.prewarming = false;
            self.window.set_keyboard_mode(KeyboardMode::None);
            self.layout.content.set_opacity(0.0);
            self.window.set_visible(true);

            let content = self.layout.content.clone();
            let window = self.window.clone();
            let animation_generation = self.animation_generation.clone();
            gtk::glib::idle_add_local_once(move || {
                Self::prewarm(&content, &window, animation_generation);
            });
            return;
        }

        self.window.set_keyboard_mode(KeyboardMode::Exclusive);
        self.window.set_visible(true);

        if self.has_shown {
            self.applications = Applications::load();
            for warning in self.applications.warnings() {
                warn!(error = %warning, "application loading warning");
            }
        } else {
            self.has_shown = true;
        }

        self.query.clear();
        self.status.clear();
        self.layout.search.entry.set_text("");
        self.refresh_results();

        self.layout.content.set_opacity(0.0);
        self.schedule_intro();
    }

    fn schedule_intro(&self) {
        let content = self.layout.content.clone();
        let target_margin = self.target_margin.clone();
        let animation_generation = self.animation_generation.clone();
        gtk::glib::idle_add_local_once(move || {
            animate_content_in(&content, target_margin, animation_generation);
        });
    }

    fn prewarm(content: &gtk::Box, window: &gtk::Window, animation_generation: Rc<Cell<u64>>) {
        let animation = next_animation(&animation_generation);
        let first_frame_pending = Cell::new(true);
        let window = window.clone();
        content.add_tick_callback(move |_, _| {
            if animation_generation.get() != animation {
                return gtk::glib::ControlFlow::Break;
            }
            if first_frame_pending.replace(false) {
                return gtk::glib::ControlFlow::Continue;
            }

            window.set_visible(false);
            gtk::glib::ControlFlow::Break
        });
    }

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

        let action = if self.daemon {
            DismissAction::Hide
        } else {
            DismissAction::Close
        };
        animate_content_out(
            &self.layout.content,
            &self.window,
            self.animation_generation.clone(),
            action,
        );
    }
}

#[relm4::component]
impl SimpleComponent for LauncherApp {
    type Init = LauncherInit;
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
        init: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let LauncherInit {
            applications,
            daemon,
            activation_sender,
        } = init;
        activation_sender.replace(Some(sender.clone()));

        configure_layer_shell(&root);
        load_css();

        let target_margin = Rc::new(Cell::new(0));
        let model = Self {
            applications,
            query: String::new(),
            results: Vec::new(),
            results_dirty: Cell::new(true),
            selected: 0,
            status: String::new(),
            closing: false,
            daemon,
            prewarming: daemon,
            has_shown: false,
            layout: LauncherLayout::new(),
            target_margin: target_margin.clone(),
            animation_generation: Rc::new(Cell::new(0)),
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
        size_probe.connect_resize(move |_, _width, height| {
            let Some(margin) = content_margin(height) else {
                return;
            };
            target_margin.set(margin);
            content.set_margin_top(margin);
        });

        ComponentParts { model, widgets }
    }

    fn update(&mut self, message: Self::Input, _sender: ComponentSender<Self>) {
        match message {
            LauncherMsg::Show => self.show(),
            _ if self.closing => {}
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
