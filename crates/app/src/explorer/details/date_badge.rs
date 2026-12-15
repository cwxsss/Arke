//! A compact age label ahead of a file timestamp. Keep the text aligned across rows.

use std::time::{Duration, SystemTime};

use arke_core::{DateSection as Section, DayBuckets};
use gpui::{Div, Pixels, Rgba, SharedString, div, prelude::*};
use rust_i18n::t;

use super::{date_cell, theme};
use crate::prefs::{Col, date_lead};

#[derive(Clone)]
pub(super) struct ColumnDate {
    text: SharedString,
    original: SharedString,
    label: SharedString,
    color: Rgba,
}

impl ColumnDate {
    pub(super) fn new(
        original: SharedString,
        full: bool,
        time: SystemTime,
        now: SystemTime,
        days: DayBuckets,
    ) -> Self {
        let section = days.section(Some(time));
        let (label, color) = match now.duration_since(time) {
            Err(_) => (t!("date_badge.future"), theme::DATE_FUTURE),
            Ok(age) if age < Duration::from_secs(3600) => (t!("date_badge.hour"), theme::DATE_HOUR),
            Ok(_) => match section {
                Section::Today => (t!("group.today"), theme::DATE_TODAY),
                Section::Yesterday => (t!("group.yesterday"), theme::DATE_YESTERDAY),
                Section::ThisWeek => (t!("filter.date_week"), theme::DATE_WEEK),
                Section::LastWeek => (t!("date_badge.last_week"), theme::DATE_LAST_WEEK),
                Section::ThisMonth => (t!("filter.date_month"), theme::DATE_MONTH),
                Section::LastMonth => (t!("date_badge.last_month"), theme::DATE_LAST_MONTH),
                Section::ThisYear => (t!("filter.date_year"), theme::DATE_YEAR),
                Section::Year(_) => (t!("date_badge.older"), theme::DATE_OLDER),
                Section::Future | Section::Unknown => (t!("date_badge.future"), theme::DATE_FUTURE),
            },
        };
        // Short dates already say "Today" or "Yesterday". Keep the regional clock,
        // including AM/PM, and restore the original text if the badge has to hide.
        let prefix = match section {
            Section::Today if !full => Some(t!("time.today", time = "")),
            Section::Yesterday if !full => Some(t!("time.yesterday", time = "")),
            _ => None,
        };
        let text = prefix
            .and_then(|p| original.strip_prefix(p.as_ref()))
            .filter(|clock| !clock.is_empty())
            .map_or_else(
                || original.clone(),
                |clock| SharedString::from(clock.to_owned()),
            );
        Self {
            original,
            text,
            label: label.into_owned().into(),
            color,
        }
    }

    pub(super) fn width(&self, measure: &dyn Fn(&str, Pixels) -> Pixels) -> Pixels {
        date_lead() + measure(&self.text, theme::fs_12())
    }

    pub(super) fn render(self, col: Col, width: Pixels) -> Div {
        let lead = date_lead();
        if width < lead + theme::scaled_px(36.) {
            return date_cell(self.original, width);
        }
        let badge = div()
            .debug_selector(move || format!("date-badge-{}", col.key()))
            .flex_none()
            .rounded(theme::r_4())
            .px(theme::s_4())
            .line_height(theme::scaled_px(18.))
            .text_size(theme::fs_11())
            .text_color(theme::DATE_INK)
            .bg(self.color)
            .whitespace_nowrap()
            .child(self.label);
        div()
            .w(width)
            .flex_none()
            .flex()
            .items_center()
            .overflow_hidden()
            .gap(theme::s_6())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(lead - theme::s_6())
                    .child(badge),
            )
            .child(date_cell(self.text, width - lead))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (SystemTime, DayBuckets) {
        let days = DayBuckets {
            day: arke_core::time::days_from_civil(2026, 12, 15),
            offset: 8 * 3600,
        };
        let noon = days.day * 86_400 + 12 * 3600 - days.offset;
        (
            SystemTime::UNIX_EPOCH + Duration::from_secs(noon.try_into().unwrap()),
            days,
        )
    }

    #[test]
    fn date_badge_matches_calendar_and_elapsed_time() {
        let (now, days) = sample();
        let at = |time| ColumnDate::new("12:00".into(), true, time, now, days);
        let ago = |n: u64| at(now - Duration::from_secs(n * 86_400));
        assert_eq!(at(now + Duration::from_secs(1)).color, theme::DATE_FUTURE);
        assert_eq!(at(now - Duration::from_secs(3599)).color, theme::DATE_HOUR);
        assert_eq!(at(now - Duration::from_secs(3600)).color, theme::DATE_TODAY);
        assert_eq!(ago(1).color, theme::DATE_YESTERDAY);
        assert_eq!(ago(2).color, theme::DATE_LAST_WEEK);
        assert_eq!(ago(3).color, theme::DATE_LAST_WEEK);
        assert_eq!(ago(14).color, theme::DATE_MONTH);
        assert_eq!(ago(23).color, theme::DATE_LAST_MONTH);
        assert_eq!(ago(100).color, theme::DATE_YEAR);
        assert_eq!(ago(400).color, theme::DATE_OLDER);
    }

    #[test]
    fn date_badge_hour_spans_local_midnight_and_short_clock_is_not_repeated() {
        let (noon, days) = sample();
        let now = noon - Duration::from_secs(11 * 3600 + 45 * 60);
        let time = now - Duration::from_secs(30 * 60);
        let short = t!("time.yesterday", time = "23:45").into_owned();
        let date = ColumnDate::new(short.clone().into(), false, time, now, days);
        assert_eq!(date.color, theme::DATE_HOUR);
        assert_eq!(date.text.as_ref(), "23:45");
        assert_eq!(date.original.as_ref(), short);
        let full = "2026-12-14 23:45";
        let date = ColumnDate::new(full.into(), true, time, now, days);
        assert_eq!(date.text.as_ref(), full);
    }
}
