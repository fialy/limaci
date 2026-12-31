//! Stop the AI (`docs/design/ai-control.md` §5): ⌘. anywhere, Esc where
//! nothing else wants it, the Edit menu. All at once:
//!
//! - the running turn: `claude` killed, an Ollama turn's calls cut off;
//! - Live ended, in every window;
//! - a question open on the card: kept (nothing done);
//! - calls already sent and waiting: "Stopped by you; nothing was changed.";
//! - whatever the stopped turn still sends after that: the same answer
//!   (`mcp_bridge::stop_turn`), and its `claude` is killed if SIGTERM
//!   didn't end it (`chat::KILL_WAIT`).
//!
//! A call being applied finishes: it's one step on the main thread. It's
//! in the AI's Undo like any other.

use crate::app::Workspace;
use gpui::{App, Context, Window};

impl Workspace {
    /// Stop everything the AI is doing. False when it wasn't doing
    /// anything (Esc then goes on to whoever's next).
    pub(crate) fn stop_ai(&mut self, cx: &mut Context<Self>) -> bool {
        self.stop_all(crate::agent_panel::Line::System(crate::chat::STOPPED.into()), None, Some(crate::chat_lines::LIVE_ELSEWHERE), cx)
    }

    /// `stop_ai`, because a note was locked from AI: Live says so.
    pub(crate) fn stop_ai_for_a_lock(&mut self, cx: &mut Context<Self>) -> bool {
        let why = Some(crate::chat_lines::LIVE_LOCKED);
        self.stop_all(crate::agent_panel::Line::System(crate::chat::STOPPED.into()), why, why, cx)
    }

    /// Whether Live is on, here or in another window.
    pub(crate) fn any_live(&self, cx: &mut Context<Self>) -> bool {
        let mut live = self.live_on;
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, _| live |= ws.live_on);
        live
    }

    /// `any_live`, where only reading is possible (a frame being drawn).
    pub(crate) fn live_somewhere(&self, cx: &App) -> bool {
        self.live_on || cx.windows().into_iter().any(|w| w.downcast::<Workspace>().and_then(|w| w.read(cx).ok()).is_some_and(|ws| ws.live_on))
    }

    /// `stop_ai`, with `why` as a stopped reply's last line (Live, which
    /// ends with it, says nothing of its own).
    pub(crate) fn stop_ai_saying(&mut self, why: crate::agent_panel::Line, cx: &mut Context<Self>) -> bool {
        self.stop_all(why, None, None, cx)
    }

    /// `live`: what Live says if it was on here, `elsewhere`: in another
    /// window. The windows show one chat: it's said once.
    fn stop_all(&mut self, why: crate::agent_panel::Line, live: Option<&str>, elsewhere: Option<&str>, cx: &mut Context<Self>) -> bool {
        crate::mcp_bridge::stop_calls();
        // The voice too, also once the reply has come.
        let speaking = self.chat.read(cx).voice.speaking();
        self.quiz_ear.close();
        self.sent.land();
        let mut stopped = self.chat.update(cx, |c, cx| c.stop_saying(why, cx)) || speaking;
        if let Some((id, _, _)) = crate::ai_ask::question() {
            stopped |= crate::ai_ask::settle(id, crate::ai_ask::Answer::Keep, |_, _| unreachable!("only a yes applies"));
            cx.refresh_windows();
        }
        stopped |= self.stop_said(cx);
        let stopped_here = self.live_on;
        if stopped_here {
            self.stop_live_saying(live.map(str::to_string), cx);
            stopped = true;
        }
        let me = cx.entity_id();
        let mut others = false;
        let mut say = elsewhere.filter(|_| live.is_none() || !stopped_here).map(str::to_string);
        crate::shared::for_other_windows(cx, me, |ws, _, cx| {
            if ws.live_on {
                ws.stop_live_saying(say.take(), cx);
                others = true;
            }
        });
        cx.notify();
        stopped || others
    }

    /// The app quits: a running answer is stopped as Stop does, so the
    /// question and what was answered are saved (a turn is saved at its
    /// end). Before the session is, which names the chat to put back.
    pub(crate) fn stop_ai_for_good(&mut self, cx: &mut App) {
        crate::mcp_bridge::stop_calls();
        self.chat.update(cx, |c, cx| {
            if c.stop(cx) {
                // A quiz's tally comes after the answer's own save.
                c.save_current_chat(cx);
            }
            // No `claude` outlives the app: this turn's, an earlier one's
            // still going, a name's.
            c.kill_children_before_quit();
        });
        // Live's `claude` is killed as its session goes (`LiveSession`).
        self.live_session = None;
    }

    /// This window closed. The last one quits the app (`main::quit_mode`);
    /// with others open the answer goes on.
    pub(crate) fn stop_ai_with_last_window(&mut self, cx: &mut App) {
        let Some(me) = self.me else { return };
        let mut others = false;
        crate::shared::for_other_windows(cx, me, |_, _, _| others = true);
        if !others {
            self.stop_ai_for_good(cx);
        }
    }

    /// Esc: the AI stopped if the AI panel has the keys, it's doing
    /// something, and nothing here has Esc first (a menu, a rename, a drag,
    /// the camera, a picture shown large); otherwise it goes on. From the
    /// note only ⌘. stops it (owner, 2026-12-24).
    pub(crate) fn stop_ai_on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = self.chat.read(cx);
        let busy = c.busy() || c.voice.speaking() || c.quiz.is_some() || crate::ai_ask::question().is_some() || self.live_on || self.sh(cx).said.iter().any(|s| s.read(cx).waiting());
        let in_the_way = self.row_menu.is_some() || self.renaming.is_some_and(|r| r != crate::tabs::NEW_TAB) || self.row_drag.is_some() || self.camera.is_some() || self.viewer.is_some();
        let in_panel = window.context_stack().iter().any(|c| c.contains(crate::app::focus_keys::AI_PANEL));
        // A question being changed stays as it was; the AI goes on.
        if in_panel && !in_the_way && self.changing.is_some() {
            return self.cancel_change(cx);
        }
        if !in_panel || !busy || in_the_way || !self.stop_ai(cx) {
            cx.propagate();
        }
    }
}

#[cfg(test)]
#[path = "ai_stop_tests.rs"]
mod tests;
