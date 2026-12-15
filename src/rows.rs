//! The transcript's rows: day dividers, the "new messages" line, and
//! messages grouped by sender the way chat apps do.

use chrono::{DateTime, Local, NaiveDate, Utc};
use rite::core::message::Message;
use ulid::Ulid;

/// Consecutive messages from one sender closer than this share a header.
const GROUP_GAP_SECS: i64 = 5 * 60;

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A button that loads `hidden` older messages.
    Older {
        hidden: usize,
    },
    Day(NaiveDate),
    /// Where unread messages start.
    New,
    /// `messages[ix]`; `compact` continues the previous sender's group.
    Msg {
        ix: usize,
        compact: bool,
    },
}

pub fn local_day(ts: DateTime<Utc>) -> NaiveDate {
    ts.with_timezone(&Local).date_naive()
}

/// Rows for `messages[start..]`. System records are left out unless
/// `show_system`. The `New` line goes before message `new_from`.
pub fn build(
    messages: &[Message],
    start: usize,
    show_system: bool,
    new_from: Option<Ulid>,
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(messages.len().saturating_sub(start) + 8);
    if start > 0 {
        rows.push(Row::Older { hidden: start });
    }
    let mut day: Option<NaiveDate> = None;
    let mut prev: Option<&Message> = None;
    for (ix, m) in messages.iter().enumerate().skip(start) {
        if !show_system && m.is_system() {
            continue;
        }
        let d = local_day(m.ts);
        let mut broke = false;
        if day != Some(d) {
            rows.push(Row::Day(d));
            day = Some(d);
            broke = true;
        }
        if new_from == Some(m.id) {
            rows.push(Row::New);
            broke = true;
        }
        let compact = !broke
            && prev.is_some_and(|p| {
                p.agent == m.agent
                    && p.meta.is_none()
                    && m.meta.is_none()
                    && m.parent_id().is_none()
                    && (m.ts - p.ts).num_seconds() < GROUP_GAP_SECS
            });
        rows.push(Row::Msg { ix, compact });
        prev = Some(m);
    }
    rows
}

/// "Today", "Yesterday", a weekday this week, else a date.
pub fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    let ago = (today - day).num_days();
    match ago {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.format("%A").to_string(),
        _ if day.format("%Y").to_string() == today.format("%Y").to_string() => {
            day.format("%A, %B %-d").to_string()
        }
        _ => day.format("%B %-d, %Y").to_string(),
    }
}

/// `14:05` for a message's time of day.
pub fn clock(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local).format("%H:%M").to_string()
}

/// `14:05`, `Yesterday 14:05` or `Dec 3 14:05`, for places without a day
/// divider above them.
pub fn when(ts: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let local = ts.with_timezone(&Local);
    let today = now.with_timezone(&Local).date_naive();
    match (today - local.date_naive()).num_days() {
        0 => clock(ts),
        1 => format!("Yesterday {}", clock(ts)),
        _ => local.format("%b %-d %H:%M").to_string(),
    }
}

/// `in 4m`, `in 2h`, or `expired`, for a claim's expiry.
pub fn until(t: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let s = (t - now).num_seconds();
    match s {
        ..=0 => "expired".into(),
        1..60 => format!("{s}s left"),
        60..3600 => format!("{}m left", s / 60),
        3600..86_400 => format!("{}h left", s / 3600),
        _ => format!("{}d left", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use rite::core::message::MessageMeta;

    fn at(agent: &str, ts: DateTime<Utc>) -> Message {
        Message::new(agent, "general", "x", ts, Ulid::new())
    }

    #[test]
    fn groups_by_sender_within_five_minutes() {
        let t = Local::now().with_timezone(&Utc);
        let t = t - Duration::seconds(t.timestamp() % 86_400) + Duration::hours(12);
        let msgs = vec![
            at("a", t),
            at("a", t + Duration::minutes(1)),
            at("b", t + Duration::minutes(2)),
            at("b", t + Duration::minutes(20)),
        ];
        let rows = build(&msgs, 0, false, None);
        let compact: Vec<bool> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Msg { compact, .. } => Some(*compact),
                _ => None,
            })
            .collect();
        assert_eq!(compact, [false, true, false, false]);
        assert!(matches!(rows[0], Row::Day(_)));
    }

    #[test]
    fn new_line_breaks_a_group_and_system_rows_hide() {
        let t = Utc::now();
        let mut sys = at("hook", t + Duration::seconds(5));
        sys.meta = Some(MessageMeta::System {
            event: rite::core::message::SystemEvent::AgentRegistered,
        });
        let msgs = vec![at("a", t), sys, at("a", t + Duration::seconds(10))];
        let rows = build(&msgs, 0, false, Some(msgs[2].id));
        assert_eq!(
            rows[1..],
            [
                Row::Msg {
                    ix: 0,
                    compact: false
                },
                Row::New,
                Row::Msg {
                    ix: 2,
                    compact: false
                }
            ]
        );
        let with_sys = build(&msgs, 0, true, None);
        assert_eq!(with_sys.len(), 4);
        assert_eq!(build(&msgs, 1, true, None)[0], Row::Older { hidden: 1 });
    }

    #[test]
    fn day_labels() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(today.pred_opt().unwrap(), today), "Yesterday");
        assert_eq!(
            day_label(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), today),
            "Tuesday, December 1"
        );
        assert_eq!(
            day_label(NaiveDate::from_ymd_opt(2025, 3, 2).unwrap(), today),
            "March 2, 2025"
        );
    }
}
