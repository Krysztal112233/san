use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use relm4::{
    adw::{self, prelude::*},
    gtk,
};

const INTRO_DURATION_MS: u32 = 160;
const INTRO_OFFSET: i32 = 12;
const EXIT_DURATION_MS: u32 = 120;
const EXIT_OFFSET: i32 = 8;
const PREWARM_DURATION_MS: u32 = 50;

#[derive(Default)]
pub(super) struct AnimationSlot {
    animation: RefCell<Option<adw::TimedAnimation>>,
}

impl AnimationSlot {
    pub(super) fn start(&self, animation: adw::TimedAnimation) {
        self.cancel();
        self.animation.borrow_mut().replace(animation.clone());
        animation.play();
    }

    pub(super) fn cancel(&self) {
        if let Some(animation) = self.animation.borrow_mut().take() {
            animation.pause();
        }
    }

    pub(super) fn animate_in(&self, content: &gtk::Box, target_margin: Rc<Cell<i32>>) {
        self.cancel();
        if !animations_enabled() {
            content.set_opacity(1.0);
            content.set_margin_top(target_margin.get());
            return;
        }

        let target = adw::CallbackAnimationTarget::new({
            let content = content.clone();
            move |progress| {
                content.set_opacity(progress);
                content.set_margin_top(
                    target_margin.get() + ((1.0 - progress) * INTRO_OFFSET as f64).round() as i32,
                );
            }
        });
        let animation = adw::TimedAnimation::new(content, 0.0, 1.0, INTRO_DURATION_MS, target);
        configure_animation(&animation, adw::Easing::EaseOutCubic);
        self.start(animation);
    }

    pub(super) fn prewarm(&self, content: &gtk::Box, window: &gtk::Window) {
        let target = adw::PropertyAnimationTarget::new(content, "opacity");
        let animation = adw::TimedAnimation::new(content, 0.0, 0.0, PREWARM_DURATION_MS, target);
        animation.set_follow_enable_animations_setting(false);
        let window = window.clone();
        animation.connect_done(move |_| {
            window.set_visible(false);
        });
        self.start(animation);
    }

    pub(super) fn animate_out(
        &self,
        content: &gtk::Box,
        window: &gtk::Window,
        action: DismissAction,
    ) {
        self.cancel();
        if !animations_enabled() {
            complete_dismiss(window, action);
            return;
        }

        let initial_opacity = content.opacity();
        let initial_margin = content.margin_top();
        let target = adw::CallbackAnimationTarget::new({
            let content = content.clone();
            move |progress| {
                content.set_opacity(initial_opacity * (1.0 - progress));
                content.set_margin_top(
                    initial_margin + (progress * EXIT_OFFSET as f64).round() as i32,
                );
            }
        });
        let animation = adw::TimedAnimation::new(content, 0.0, 1.0, EXIT_DURATION_MS, target);
        configure_animation(&animation, adw::Easing::EaseInQuad);
        let window = window.clone();
        animation.connect_done(move |_| complete_dismiss(&window, action));
        self.start(animation);
    }
}

#[derive(Clone, Copy)]
pub(super) enum DismissAction {
    Close,
    Hide,
}

pub(super) fn animations_enabled() -> bool {
    gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations())
}

pub(super) fn configure_animation(animation: &adw::TimedAnimation, easing: adw::Easing) {
    animation.set_easing(easing);
    animation.set_follow_enable_animations_setting(true);
}

fn complete_dismiss(window: &gtk::Window, action: DismissAction) {
    match action {
        DismissAction::Close => window.close(),
        DismissAction::Hide => window.set_visible(false),
    }
}
