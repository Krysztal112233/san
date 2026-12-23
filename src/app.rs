mod animation;
mod scrolling;
mod window;

use std::{cell::Cell, rc::Rc};

use animation::{animate_content_in, animate_content_out, animations_enabled, next_animation};
use gtk::prelude::*;
use relm4::{RelmApp, gtk, prelude::*};
use scrolling::scroll_to_row;
use tracing::error;
use window::{SEARCH_HEIGHT, configure_layer_shell, content_margin, load_css};

use crate::applications::{Application, Applications};

const CONTENT_WIDTH: i32 = 720;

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
    content: Option<gtk::Box>,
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

        if let Some(content) = &self.content {
            animate_content_out(content, &self.window, self.animation_generation.clone());
        } else {
            self.window.close();
        }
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

            #[name(content)]
            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Start,
                set_width_request: CONTENT_WIDTH,

                gtk::Box {
                    set_orientation: gtk::Orientation::Horizontal,
                    set_spacing: 12,
                    set_height_request: SEARCH_HEIGHT,
                    add_css_class: "search-panel",

                    gtk::Image {
                        set_icon_name: Some("system-search-symbolic"),
                        set_pixel_size: 20,
                        add_css_class: "search-icon",
                    },

                    #[name(search_entry)]
                    gtk::Entry {
                        set_placeholder_text: Some("搜索应用..."),
                        set_hexpand: true,
                        add_css_class: "search-entry",

                        connect_changed[sender] => move |entry| {
                            sender.input(LauncherMsg::QueryChanged(entry.text().into()));
                        },
                        connect_activate[sender] => move |_| {
                            sender.input(LauncherMsg::ActivateSelected);
                        },
                    },
                },

                #[name(results_revealer)]
                gtk::Revealer {
                    set_margin_top: 12,
                    set_transition_type: gtk::RevealerTransitionType::Crossfade,
                    set_transition_duration: 140,
                    #[watch]
                    set_reveal_child: !model.query.trim().is_empty(),

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        add_css_class: "results-panel",

                        gtk::Label {
                            set_label: "没有找到匹配的应用",
                            set_margin_all: 24,
                            add_css_class: "dim-label",
                            #[watch]
                            set_visible: model.results.is_empty(),
                        },

                        #[name(results_scroll)]
                        gtk::ScrolledWindow {
                            set_hscrollbar_policy: gtk::PolicyType::Never,
                            set_vscrollbar_policy: gtk::PolicyType::External,
                            set_propagate_natural_height: true,
                            set_max_content_height: 190,
                            #[watch]
                            set_visible: !model.results.is_empty(),

                            #[name(results)]
                            gtk::ListBox {
                                set_selection_mode: gtk::SelectionMode::Single,
                                set_activate_on_single_click: true,
                                add_css_class: "results",

                                connect_row_activated[sender] => move |_, row| {
                                    sender.input(LauncherMsg::Activate(row.index() as usize));
                                },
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

                            gtk::Label {
                                set_hexpand: true,
                                set_halign: gtk::Align::End,
                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                                add_css_class: "error-label",
                                #[watch]
                                set_label: &model.status,
                                #[watch]
                                set_visible: !model.status.is_empty(),
                            },
                        },
                    },
                },
            },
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
        let mut model = Self {
            applications,
            query: String::new(),
            results: Vec::new(),
            results_dirty: Cell::new(true),
            selected: 0,
            status: String::new(),
            closing: false,
            content: None,
            animation_generation: animation_generation.clone(),
            scroll_animation_generation: Rc::new(Cell::new(0)),
            window: root.clone(),
        };

        let widgets = view_output!();
        model.content = Some(widgets.content.clone());
        widgets.content.set_opacity(0.0);
        if !animations_enabled() {
            widgets.results_revealer.set_transition_duration(0);
        }

        let key_events = gtk::EventControllerKey::new();
        key_events.connect_key_pressed(gtk::glib::clone!(
            #[strong]
            sender,
            move |_, key, _, state| {
                let control = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
                let message = match key {
                    gtk::gdk::Key::Up => LauncherMsg::SelectPrevious,
                    gtk::gdk::Key::Down => LauncherMsg::SelectNext,
                    gtk::gdk::Key::k if control => LauncherMsg::SelectPrevious,
                    gtk::gdk::Key::j if control => LauncherMsg::SelectNext,
                    gtk::gdk::Key::Escape => LauncherMsg::Dismiss,
                    _ => return gtk::glib::Propagation::Proceed,
                };
                sender.input(message);
                gtk::glib::Propagation::Stop
            }
        ));
        widgets.search_entry.add_controller(key_events);
        widgets.search_entry.connect_map(|entry| {
            entry.grab_focus();
        });

        // Layer-shell configures the surface after map; track the actual allocation.
        let content = widgets.content.clone();
        let size_probe = gtk::DrawingArea::new();
        size_probe.set_hexpand(true);
        size_probe.set_vexpand(true);
        size_probe.set_can_target(false);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&size_probe));
        root.set_child(None::<&gtk::Widget>);
        overlay.add_overlay(&content);
        root.set_child(Some(&overlay));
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

        let click_events = gtk::GestureClick::new();
        click_events.set_propagation_phase(gtk::PropagationPhase::Capture);
        let content = widgets.content.clone();
        let window = root.clone();
        click_events.connect_pressed(gtk::glib::clone!(
            #[strong]
            sender,
            move |_, _, x, y| {
                let clicked_content = content.compute_bounds(&window).is_some_and(|bounds| {
                    bounds.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))
                });
                if !clicked_content {
                    sender.input(LauncherMsg::Dismiss);
                }
            }
        ));
        root.add_controller(click_events);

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

fn application_row(application: &Application) -> gtk::ListBoxRow {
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
