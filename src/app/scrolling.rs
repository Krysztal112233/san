use std::{cell::Cell, rc::Rc, time::Instant};

use gtk::prelude::*;
use relm4::gtk;

use super::animation::{animations_enabled, next_animation};

const SCROLL_PADDING: f64 = 8.0;
const SCROLL_DURATION_SECONDS: f64 = 0.14;

pub(super) fn scroll_to_row(
    scrolled: &gtk::ScrolledWindow,
    row: &gtk::ListBoxRow,
    animation_generation: &Rc<Cell<u64>>,
) {
    let animation_generation = animation_generation.clone();
    let animation = next_animation(&animation_generation);
    let adjustment = scrolled.vadjustment();
    let allocation = row.allocation();
    if allocation.height() <= 0 {
        return;
    }

    let row_top = allocation.y() as f64 - SCROLL_PADDING;
    let row_bottom = allocation.y() as f64 + allocation.height() as f64 + SCROLL_PADDING;
    let visible_top = adjustment.value();
    let visible_bottom = visible_top + adjustment.page_size();

    let target = if row_top < visible_top {
        row_top
    } else if row_bottom > visible_bottom {
        row_bottom - adjustment.page_size()
    } else {
        return;
    };

    let maximum = (adjustment.upper() - adjustment.page_size()).max(adjustment.lower());
    let target = target.clamp(adjustment.lower(), maximum);
    let start = adjustment.value();
    if !animations_enabled() || (target - start).abs() < f64::EPSILON {
        adjustment.set_value(target);
        return;
    }

    let started_at = Instant::now();
    scrolled.add_tick_callback(move |scrolled, _| {
        if animation_generation.get() != animation {
            return gtk::glib::ControlFlow::Break;
        }

        let progress =
            (started_at.elapsed().as_secs_f64() / SCROLL_DURATION_SECONDS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - progress).powi(3);
        scrolled
            .vadjustment()
            .set_value(start + (target - start) * eased);

        if progress >= 1.0 {
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
}
