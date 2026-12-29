mod animation;
mod input;
mod layout;
mod scrolling;
mod widgets;
mod window;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use animation::{AnimationSlot, DismissAction, ProviderPulse, animations_enabled};
use clap::{CommandFactory, Parser};
use gtk::gio::prelude::ApplicationCommandLineExt;
use gtk::prelude::*;
use gtk4_layer_shell::{KeyboardMode, LayerShell};
use layout::LauncherLayout;
use relm4::{RelmApp, gtk, prelude::*};
use san_core::{ActionOutcome, ListItem, ProviderId, Providers};
use scrolling::scroll_to_row;
use tracing::error;
use widgets::{item_row, provider_row};
use window::{configure_layer_shell, content_margin, load_css};

use crate::{
    cli::{APPLICATION_ID, Cli, Command},
    config::{PluginsConfig, SearchConfig},
    error::{AppError, action_user_message},
    query::{
        ProviderChoices, ProviderInputState, QueryInput, provider_tag, resolve_default_provider,
    },
};

type ActivationSender = Rc<RefCell<Option<ComponentSender<LauncherApp>>>>;

pub fn run(cli: Cli, plugins: PluginsConfig, search: SearchConfig) {
    let activation_sender = ActivationSender::default();
    let app = RelmApp::new(APPLICATION_ID)
        .visible_on_activate(false)
        .with_args(std::env::args().collect::<Vec<_>>());
    relm4::main_application().set_flags(gtk::gio::ApplicationFlags::HANDLES_COMMAND_LINE);

    relm4::main_application().connect_activate({
        let activation_sender = activation_sender.clone();
        move |_| {
            if let Some(sender) = activation_sender.borrow().as_ref() {
                sender.input(LauncherMsg::Show);
            }
        }
    });

    relm4::main_application().connect_command_line({
        let activation_sender = activation_sender.clone();
        move |_, command_line| {
            let cli = match Cli::try_parse_from(command_line.arguments()).and_then(Cli::validate) {
                Ok(cli) => cli,
                Err(error) => {
                    command_line.printerr_literal(&error.to_string());
                    return gtk::glib::ExitCode::FAILURE;
                }
            };
            let activation_sender = activation_sender.borrow();
            let Some(sender) = activation_sender.as_ref() else {
                return gtk::glib::ExitCode::FAILURE;
            };

            if cli.daemon {
                if !command_line.is_remote() {
                    sender.input(LauncherMsg::Prewarm);
                }
            } else {
                match cli.command {
                    Some(Command::Open) => sender.input(LauncherMsg::Show),
                    Some(Command::Close) => sender.input(LauncherMsg::Dismiss),
                    Some(Command::Toggle) => sender.input(LauncherMsg::Toggle),
                    None => {
                        let help = Cli::command().render_help().to_string();
                        command_line.print_literal(&help);
                    }
                }
            }
            gtk::glib::ExitCode::SUCCESS
        }
    });

    app.run::<LauncherApp>(LauncherInit {
        daemon: cli.daemon,
        activation_sender,
        plugins,
        search,
    });
}

struct LauncherInit {
    daemon: bool,
    activation_sender: ActivationSender,
    plugins: PluginsConfig,
    search: SearchConfig,
}

struct LauncherApp {
    providers: Providers,
    default_provider: Option<ProviderId>,
    provider_choices: ProviderChoices,
    query: String,
    results: Vec<ResultRow>,
    results_dirty: Cell<bool>,
    provider_confirmed: Cell<bool>,
    selected: usize,
    status: String,
    closing: bool,
    daemon: bool,
    has_shown: bool,
    layout: LauncherLayout,
    target_margin: Rc<Cell<i32>>,
    content_animation: Rc<AnimationSlot>,
    provider_animation: ProviderPulse,
    scroll_animation: Rc<AnimationSlot>,
    window: gtk::Window,
}

#[derive(Clone, Debug)]
enum ResultRow {
    Item(ListItem),
    Provider(ProviderId),
}

#[derive(Debug)]
enum LauncherMsg {
    Prewarm,
    Show,
    Toggle,
    QueryChanged(String),
    SelectNext,
    SelectPrevious,
    ActivateSelected,
    CompleteSelected,
    Activate(usize),
    Dismiss,
    WindowHidden,
}

impl LauncherApp {
    fn show(&mut self) {
        self.closing = false;
        self.provider_confirmed.set(false);
        self.provider_animation.reset();
        self.scroll_animation.cancel();

        self.window.set_keyboard_mode(KeyboardMode::Exclusive);
        self.window.set_visible(true);

        if self.has_shown {
            self.providers.refresh();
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

    fn prewarm_window(&mut self) {
        self.window.set_keyboard_mode(KeyboardMode::None);
        self.layout.content.set_opacity(0.0);
        self.window.set_visible(true);

        let content = self.layout.content.clone();
        let window = self.window.clone();
        let animation = self.content_animation.clone();
        gtk::glib::idle_add_local_once(move || {
            animation.prewarm(&content, &window);
        });
    }

    fn toggle(&mut self) {
        if self.has_shown && self.window.is_visible() && !self.closing {
            self.close();
        } else {
            self.show();
        }
    }

    fn close(&mut self) {
        if self.window.is_visible() || self.closing {
            self.dismiss();
        }
    }

    fn schedule_intro(&self) {
        let content = self.layout.content.clone();
        let target_margin = self.target_margin.clone();
        let animation = self.content_animation.clone();
        gtk::glib::idle_add_local_once(move || {
            animation.animate_in(&content, target_margin);
        });
    }

    fn reset_hidden(&mut self) {
        if !self.daemon {
            return;
        }

        let results = &self.layout.results.list;
        while let Some(row) = results.row_at_index(0) {
            results.remove(&row);
        }

        self.query.clear();
        self.results.clear();
        self.results_dirty.set(true);
        self.selected = 0;
        self.status.clear();
        self.closing = false;
        self.provider_confirmed.set(false);
        self.provider_animation.reset();
        self.content_animation.cancel();
        self.scroll_animation.cancel();
        trim_heap();
    }

    fn refresh_results(&mut self) {
        let results = match QueryInput::parse(&self.query) {
            QueryInput::Home => Vec::new(),
            QueryInput::ProviderLookup(filter) => self
                .provider_choices
                .search(filter)
                .into_iter()
                .map(ResultRow::Provider)
                .collect(),
            QueryInput::Scoped { provider, query } => {
                let provider = ProviderId::new(provider);
                self.search_provider(Some(&provider), query)
            }
            QueryInput::Default(query) => {
                self.search_provider(self.default_provider.as_ref(), query)
            }
        };
        self.results = results;
        self.results_dirty.set(true);
        self.selected = 0;
    }

    fn search_provider(&self, provider: Option<&ProviderId>, query: &str) -> Vec<ResultRow> {
        provider.map_or_else(Vec::new, |provider| {
            self.providers
                .search_provider(provider, query)
                .into_iter()
                .map(ResultRow::Item)
                .collect()
        })
    }

    fn select_provider(&mut self, provider: &ProviderId) {
        let query = format!("{} ", provider_tag(provider));
        self.query = query.clone();
        self.layout.search.entry.set_text(&query);
        self.layout.search.entry.set_position(-1);
        self.status.clear();
        self.refresh_results();
    }

    fn select_next(&mut self) {
        if self.selected + 1 < self.results.len() {
            self.selected += 1;
        }
    }

    fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    fn complete_selected(&mut self) {
        let Some(ResultRow::Provider(provider)) = self.results.get(self.selected).cloned() else {
            return;
        };
        self.select_provider(&provider);
    }

    fn activate(&mut self, result_index: usize) {
        let Some(row) = self.results.get(result_index).cloned() else {
            return;
        };

        match row {
            ResultRow::Provider(provider) => self.select_provider(&provider),
            ResultRow::Item(item) => match self.providers.activate(&item.key, &item.action) {
                Ok(ActionOutcome::Dismiss) => self.dismiss(),
                Err(error) => {
                    self.status = action_user_message(&error);
                    error!(error = %AppError::from(error), "action failed");
                }
            },
        }
    }

    fn dismiss(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.provider_animation.reset();
        self.scroll_animation.cancel();

        let action = if self.daemon {
            DismissAction::Hide
        } else {
            DismissAction::Close
        };
        self.content_animation
            .animate_out(&self.layout.content, &self.window, action);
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
            daemon,
            activation_sender,
            plugins,
            search,
        } = init;
        activation_sender.replace(Some(sender.clone()));

        let mut providers = san_core::builtin_providers();
        providers.extend(san_plugins::discover(&plugins.search_path));
        let providers = Providers::from_providers(providers);
        let default_provider = resolve_default_provider(&search, &providers);
        let provider_choices = ProviderChoices::new(&providers);

        configure_layer_shell(&root);
        load_css();

        let target_margin = Rc::new(Cell::new(0));
        let layout = LauncherLayout::new();
        let provider_animation = ProviderPulse::new(&layout.content);
        let model = Self {
            providers,
            default_provider,
            provider_choices,
            query: String::new(),
            results: Vec::new(),
            results_dirty: Cell::new(true),
            provider_confirmed: Cell::new(false),
            selected: 0,
            status: String::new(),
            closing: false,
            daemon,
            has_shown: false,
            layout,
            target_margin: target_margin.clone(),
            content_animation: Rc::new(AnimationSlot::default()),
            provider_animation,
            scroll_animation: Rc::new(AnimationSlot::default()),
            window: root.clone(),
        };

        let widgets = view_output!();
        model.layout.content.set_opacity(0.0);
        if !animations_enabled() {
            model.layout.results.root.set_transition_duration(0);
        }
        input::connect(&model.layout, &root, &sender);

        let hidden_sender = sender.clone();
        root.connect_visible_notify(move |window| {
            if !window.is_visible() {
                hidden_sender.input(LauncherMsg::WindowHidden);
            }
        });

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
            LauncherMsg::Prewarm => self.prewarm_window(),
            LauncherMsg::Show => self.show(),
            LauncherMsg::Toggle => self.toggle(),
            LauncherMsg::WindowHidden => self.reset_hidden(),
            _ if self.closing => {}
            LauncherMsg::QueryChanged(query) => {
                if self.query != query {
                    self.query = query;
                    self.status.clear();
                    self.refresh_results();
                }
            }
            LauncherMsg::SelectNext => self.select_next(),
            LauncherMsg::SelectPrevious => self.select_previous(),
            LauncherMsg::ActivateSelected => self.activate(self.selected),
            LauncherMsg::CompleteSelected => self.complete_selected(),
            LauncherMsg::Activate(index) => self.activate(index),
            LauncherMsg::Dismiss => self.close(),
        }
    }

    fn post_view() {
        let layout = &model.layout;
        let selected = match model.results.get(model.selected) {
            Some(ResultRow::Provider(provider)) => Some(provider),
            _ => None,
        };
        let provider_state = model.provider_choices.input_state(&model.query, selected);
        layout.search.sync_provider(&model.query, &provider_state);
        let confirmed = matches!(provider_state, ProviderInputState::Confirmed { .. });
        let was_confirmed = model.provider_confirmed.replace(confirmed);
        if confirmed && !was_confirmed {
            model.provider_animation.animate();
        }
        layout
            .results
            .sync(&model.query, !model.results.is_empty(), &model.status);

        let results = &layout.results.list;
        let results_scroll = &layout.results.scroll;
        if model.results_dirty.replace(false) {
            while let Some(row) = results.row_at_index(0) {
                results.remove(&row);
            }

            for row in &model.results {
                let row = match row {
                    ResultRow::Item(item) => item_row(item),
                    ResultRow::Provider(provider) => provider_row(provider),
                };
                results.append(&row);
            }
            model.scroll_animation.cancel();
            results_scroll.vadjustment().set_value(0.0);
        }

        if let Some(row) = results.row_at_index(model.selected as i32) {
            results.select_row(Some(&row));
            scroll_to_row(results_scroll, &row, &model.scroll_animation);
        }
    }
}

#[cfg(target_env = "gnu")]
fn trim_heap() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }

    // SAFETY: malloc_trim is provided by glibc; pad 0 releases free heap pages without touching live data.
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(target_env = "gnu"))]
fn trim_heap() {}

#[cfg(test)]
mod tests {
    #[test]
    fn builtin_providers_include_applications_and_active() {
        let providers = san_core::builtin_providers();
        assert!(
            providers
                .iter()
                .any(|provider| provider.id().as_str() == "applications")
        );
        assert!(
            providers
                .iter()
                .any(|provider| provider.id().as_str() == "active")
        );
    }
}
