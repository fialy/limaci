//! The composer's mic: one click turns it on, another off (the owner,
//! 2026-12-28), and the panel looks as it does without it, but for its red
//! button and the empty field's "Listening…". As it stays on by itself,
//! it's off once another microphone opens, and nothing writes over the
//! words it heard.

use crate::app::Workspace;
use gpui::*;

/// Record clicked while Live is on.
const LIVE_LISTENS: &str = "Live is on, so it\u{2019}s listening already. Turn Live off to record.";

/// Live turned on with what was recorded still in the field, which Live
/// would write over.
pub(crate) const SEND_FIRST: &str = "Send or clear what you recorded first, then turn Live on.";

impl Workspace {
    /// The mic button: on, or off.
    pub(crate) fn toggle_dictation(&mut self, cx: &mut Context<Self>) {
        if self.dictation.is_some() {
            self.stop_dictation(cx);
        } else if self.any_live(cx) {
            // Two would write in the one field.
            self.chat_line(crate::agent_panel::Line::System(LIVE_LISTENS.into()), cx);
            cx.notify();
        } else {
            self.start_dictation(cx);
        }
    }

    /// Another microphone opens (a note's recording, Live, the quiz): the
    /// composer's, in every window, is off. Its last words still come.
    pub(crate) fn composer_mics_off(&mut self, cx: &mut Context<Self>) {
        self.stop_dictation(cx);
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.stop_dictation(cx));
    }

    /// A composer's mic is on in some window, or its last words are still
    /// to come.
    pub(crate) fn composer_mic_on(&self, cx: &mut Context<Self>) -> bool {
        let on = |ws: &Self| ws.dictation.is_some() || ws.dictations.waiting();
        let mut any = on(self);
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, _| any |= on(ws));
        any
    }

    /// What was recorded is in the field, not sent yet.
    pub(crate) fn recorded_unsent(&self, cx: &App) -> bool {
        self.dictations.heard_words() && !self.agent_text(cx).trim().is_empty()
    }
}

#[cfg(test)]
#[path = "composer_mic_tests.rs"]
mod tests;
