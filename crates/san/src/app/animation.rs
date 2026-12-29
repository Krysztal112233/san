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
const PROVIDER_PULSE_DURATION_MS: u32 = 300;
const PROVIDER_PULSE_DIP: f64 = 0.04;
const PROVIDER_PULSE_SHRINK_END: f64 = 0.25;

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

pub(super) struct ProviderPulse {
    content: gtk::Box,
    animation: AnimationSlot,
    style: gtk::CssProvider,
}

impl ProviderPulse {
    pub(super) fn new(content: &gtk::Box) -> Self {
        let style = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &style,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Self {
            content: content.clone(),
            animation: AnimationSlot::default(),
            style,
        }
    }

    pub(super) fn animate(&self) {
        self.animation.cancel();
        if !animations_enabled() {
            self.style.load_from_data("");
            return;
        }

        let target = adw::CallbackAnimationTarget::new({
            let style = self.style.clone();
            move |progress| {
                style.load_from_data(&provider_pulse_css(provider_pulse_scale(progress)));
            }
        });
        let animation =
            adw::TimedAnimation::new(&self.content, 0.0, 1.0, PROVIDER_PULSE_DURATION_MS, target);
        configure_animation(&animation, adw::Easing::Linear);
        let style = self.style.clone();
        animation.connect_done(move |_| {
            style.load_from_data("");
        });
        self.animation.start(animation);
    }

    pub(super) fn reset(&self) {
        self.animation.cancel();
        self.style.load_from_data("");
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

fn provider_pulse_scale(progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    if progress >= 1.0 {
        return 1.0;
    }

    if progress < PROVIDER_PULSE_SHRINK_END {
        let t = progress / PROVIDER_PULSE_SHRINK_END;
        let eased = 1.0 - (1.0 - t).powi(3);
        1.0 - PROVIDER_PULSE_DIP * eased
    } else {
        let t = (progress - PROVIDER_PULSE_SHRINK_END) / (1.0 - PROVIDER_PULSE_SHRINK_END);
        let decay = (-5.5 * t).exp();
        1.0 - PROVIDER_PULSE_DIP * decay * (std::f64::consts::TAU * 2.0 * t).cos()
    }
}

fn provider_pulse_css(scale: f64) -> String {
    format!(".san-content {{ transform: scale({scale:.6}); transform-origin: center; }}")
}

fn complete_dismiss(window: &gtk::Window, action: DismissAction) {
    match action {
        DismissAction::Close => window.close(),
        DismissAction::Hide => window.set_visible(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_pulse_dips_and_settles() {
        assert_eq!(provider_pulse_scale(0.0), 1.0);
        assert_eq!(provider_pulse_scale(1.0), 1.0);

        let samples: Vec<f64> = (0..=100)
            .map(|step| provider_pulse_scale(step as f64 / 100.0))
            .collect();
        let minimum = samples.iter().copied().fold(1.0_f64, f64::min);
        let maximum = samples.iter().copied().fold(0.0_f64, f64::max);
        assert!((minimum - 0.96).abs() < 1e-6);
        assert!(maximum > 1.0 && maximum < 1.02);
    }
}
