use std::{cell::Cell, rc::Rc, time::Instant};

use gtk::prelude::*;
use relm4::gtk;

const INTRO_DURATION_SECONDS: f64 = 0.16;
const INTRO_OFFSET: i32 = 12;
const EXIT_DURATION_SECONDS: f64 = 0.12;
const EXIT_OFFSET: i32 = 8;

#[derive(Clone, Copy)]
pub(super) enum DismissAction {
    Close,
    Hide,
}

pub(super) fn animations_enabled() -> bool {
    gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations())
}

pub(super) fn next_animation(animation_generation: &Rc<Cell<u64>>) -> u64 {
    let next = animation_generation.get().wrapping_add(1);
    animation_generation.set(next);
    next
}

pub(super) fn animate_content_in(
    content: &gtk::Box,
    target_margin: Rc<Cell<i32>>,
    animation_generation: Rc<Cell<u64>>,
) {
    let animation = next_animation(&animation_generation);
    if !animations_enabled() {
        content.set_opacity(1.0);
        content.set_margin_top(target_margin.get());
        return;
    }

    content.set_margin_top(target_margin.get() + INTRO_OFFSET);
    let started_at = Instant::now();
    content.add_tick_callback(move |content, _| {
        if animation_generation.get() != animation {
            return gtk::glib::ControlFlow::Break;
        }

        let progress =
            (started_at.elapsed().as_secs_f64() / INTRO_DURATION_SECONDS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - progress).powi(3);
        let remaining = 1.0 - eased;

        content.set_opacity(eased);
        content
            .set_margin_top(target_margin.get() + (remaining * INTRO_OFFSET as f64).round() as i32);

        if progress >= 1.0 {
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
}

pub(super) fn animate_content_out(
    content: &gtk::Box,
    window: &gtk::Window,
    animation_generation: Rc<Cell<u64>>,
    action: DismissAction,
) {
    let animation = next_animation(&animation_generation);
    if !animations_enabled() {
        complete_dismiss(window, action);
        return;
    }

    let initial_opacity = content.opacity();
    let initial_margin = content.margin_top();
    let started_at = Instant::now();
    let window = window.clone();
    content.add_tick_callback(move |content, _| {
        if animation_generation.get() != animation {
            return gtk::glib::ControlFlow::Break;
        }

        let progress = (started_at.elapsed().as_secs_f64() / EXIT_DURATION_SECONDS).clamp(0.0, 1.0);
        let eased = progress * progress;
        content.set_opacity(initial_opacity * (1.0 - progress));
        content.set_margin_top(initial_margin + (eased * EXIT_OFFSET as f64).round() as i32);

        if progress >= 1.0 {
            complete_dismiss(&window, action);
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
}

fn complete_dismiss(window: &gtk::Window, action: DismissAction) {
    match action {
        DismissAction::Close => window.close(),
        DismissAction::Hide => window.set_visible(false),
    }
}
