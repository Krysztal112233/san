use relm4::{
    adw::{self, prelude::*},
    gtk,
};

use super::animation::{AnimationSlot, animations_enabled};

const SCROLL_PADDING: f64 = 8.0;
const SCROLL_DURATION_MS: u32 = 140;

pub(super) fn scroll_to_row(
    scrolled: &gtk::ScrolledWindow,
    row: &gtk::ListBoxRow,
    slot: &AnimationSlot,
) {
    slot.cancel();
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

    let target_property = adw::PropertyAnimationTarget::new(&adjustment, "value");
    let animation =
        adw::TimedAnimation::new(scrolled, start, target, SCROLL_DURATION_MS, target_property);
    animation.set_easing(adw::Easing::EaseOutCubic);
    animation.set_follow_enable_animations_setting(true);
    slot.start(animation);
}
