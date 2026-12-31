//! Which way the snail comes, and what the assistant's work shows as.

use super::*;
use crate::agent_panel::Line;

/// Tests only: this thread's app has the snail (or not).
pub(super) fn set_on(on: bool) {
    TEST_ON.set(on);
}

/// Peek first; then each of the others can come, and never the last again.
#[test]
fn it_comes_another_way_each_time() {
    assert_eq!(pick(None, 3), Arrival::Peek);
    for last in ARRIVALS {
        let mut seen: Vec<_> = (0..20).map(|chance| pick(Some(last), chance)).collect();
        assert!(!seen.contains(&last), "{last:?} twice in a row");
        seen.sort_by_key(|a| a.name());
        seen.dedup();
        assert_eq!(seen.len(), ARRIVALS.len() - 1, "after {last:?}: {seen:?}");
    }
}

#[test]
fn each_thing_the_assistant_does_has_its_state() {
    for (a, s) in [
        (Activity::Starting, Act::Thinking),
        (Activity::Thinking, Act::Thinking),
        (Activity::Loading, Act::Thinking),
        (Activity::TakingIn(true), Act::Reading),
        (Activity::Answering, Act::Writing),
        (Activity::Searching, Act::Reading),
        (Activity::Reading(None), Act::Reading),
        (Activity::Writing(None), Act::Reading),
        (Activity::Making, Act::Reading),
        (Activity::Working, Act::Reading),
    ] {
        assert_eq!(act_of(&a), s, "{a:?}");
    }
}

/// The smile is for a turn that went through; only the last one counts.
#[test]
fn a_turn_stopped_or_failed_didnt_go_well() {
    let mut log = vec![Line::User("one".into()), Line::Error("it broke".into())];
    assert!(!went_well(&log));
    log.extend([Line::User("two".into()), Line::Assistant("yes".into())]);
    assert!(went_well(&log));
    log.push(Line::System(crate::chat::STOPPED.into()));
    assert!(!went_well(&log));
}
