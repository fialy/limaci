//! Settings › Account, once there's a server: signing in, moving the notes
//! to the account and back, the account's devices, and deleting it
//! (the owner's drawings, 2026-12-28; `docs/parked/design/`). Without a
//! server (`packs_ui::Backend`), Settings shows what it did before.
//!
//! What it shows follows `account_sync`; only which question is open, and
//! what's typed, is the window's.

use crate::account_client::{self, AccountState};
use crate::account_sync::{self, AccountSync, Ended, Place, Way};
use crate::app::Workspace;
use crate::design::button::{Kind, button};
use crate::design::text_field::{TextField, TextFieldEvent};
use crate::design::{color, shape};
use crate::packs_ui::{account, backend};
use crate::settings_overlay::{SettingsHost, SettingsState, error, input, note, pressable, regroup, row, under};
use gpui::*;

/// The question open over the page, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ask {
    #[default]
    Nothing,
    Move,
    Back,
    Delete,
}

pub struct AccountPage {
    ask: Ask,
    /// "Not Now" was said to the move: not asked again by itself.
    not_now: bool,
    email: Entity<TextField>,
    code: Entity<TextField>,
    /// The last call from this page failed.
    pub(crate) error: Option<String>,
    /// A code is being sent (for a move, or the deletion), or checked.
    busy: bool,
    _events: Vec<Subscription>,
}

impl AccountPage {
    pub fn new(cx: &mut App) -> AccountPage {
        AccountPage {
            ask: Ask::Nothing,
            not_now: false,
            email: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder("you@example.org")),
            code: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder("8 digits")),
            error: None,
            busy: false,
            _events: vec![],
        }
    }
}

#[cfg(test)]
impl AccountPage {
    pub(crate) fn email_has_keys(&self, window: &Window, cx: &App) -> bool {
        crate::design::text_field::has_keys(&self.email, window, cx)
    }
}

/// The fields' Return and Esc. Once, with the window.
pub fn watch(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let (email, code) = (ws.account_page.email.clone(), ws.account_page.code.clone());
    ws.account_page._events = vec![
        cx.subscribe_in(&email, window, |ws, _, ev: &TextFieldEvent, window, cx| match ev {
            TextFieldEvent::Submit { .. } => ws.account_continue(window, cx),
            TextFieldEvent::Cancel => crate::settings_overlay::close_settings(ws, window, cx),
            TextFieldEvent::Changed => ws.account_typed(cx),
        }),
        cx.subscribe_in(&code, window, |ws, _, ev: &TextFieldEvent, _, cx| match ev {
            TextFieldEvent::Submit { .. } if ws.account_page.ask == Ask::Back => ws.account_go_back(cx),
            TextFieldEvent::Submit { .. } if ws.account_page.ask == Ask::Move => ws.account_move_again(cx),
            TextFieldEvent::Submit { .. } => ws.account_delete(cx),
            TextFieldEvent::Cancel => ws.account_ask(Ask::Nothing, cx),
            TextFieldEvent::Changed => ws.account_typed(cx),
        }),
    ];
}

/// What Settings shows for the Account section.
pub struct Page {
    pub rows: Vec<AnyElement>,
    /// The section's other groups follow it (usage, the AI).
    pub more: bool,
}

/// Which page it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shows {
    /// 1: not signed in, the notes on Wi-Fi.
    SignIn,
    /// 2: signed in, the notes on Wi-Fi: move them?
    AskMove,
    /// Signed in, and the notes stay on Wi-Fi.
    OnWifi,
    /// 3 and 4, there or back.
    Moving(Way),
    /// A move there that went on by itself, and how it ended.
    Ended(Ended),
    /// 5: the notes are in the account.
    InAccount,
    /// 6
    AskBack,
    /// 8
    SignedOut,
    /// 11
    Delete,
}

fn shows(place: Place, signed_in: bool, moving: Option<Way>, ended: Option<Ended>, ask: Ask, not_now: bool) -> Shows {
    if let Some(way) = moving {
        return Shows::Moving(way);
    }
    match (place, signed_in) {
        (Place::Moving, _) => Shows::Moving(Way::There),
        (Place::Returning, _) => Shows::Moving(Way::Back),
        (Place::Wifi, false) => Shows::SignIn,
        (Place::Account, false) => Shows::SignedOut,
        (Place::Account, true) if matches!(ended, Some(Ended::Done | Ended::TooLate)) => Shows::Ended(ended.unwrap_or(Ended::Done)),
        (Place::Wifi, true) if ended == Some(Ended::NeedsCode) => Shows::Ended(Ended::NeedsCode),
        (_, true) if ask == Ask::Delete => Shows::Delete,
        (Place::Wifi, true) if ask == Ask::Move || !not_now => Shows::AskMove,
        (Place::Wifi, true) => Shows::OnWifi,
        (Place::Account, true) if ask == Ask::Back => Shows::AskBack,
        (Place::Account, true) => Shows::InAccount,
    }
}

impl Workspace {
    /// What the Account section shows now; `None` without a server. (While
    /// the server hasn't heard that the notes are back, the page that says
    /// so comes before the question whether to move them.)
    pub(crate) fn account_shows(&self, cx: &App) -> Option<Shows> {
        backend(cx)?.server?;
        let a = &self.sh(cx).account_sync;
        let signed_in = matches!(account(cx), AccountState::SignedIn { .. });
        Some(shows(a.place, signed_in, a.job.as_ref().map(|j| j.way), a.ended, self.account_page.ask, self.account_page.not_now || a.untold))
    }

    /// Settings › Account is open in this window.
    pub(crate) fn account_on_screen(&self) -> bool {
        self.settings.open && crate::settings_overlay::SECTIONS[self.settings.section] == crate::settings_overlay::Section::Account
    }

    fn account_ask(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let p = &mut self.account_page;
        (p.ask, p.error) = (ask, None);
        account_sync::said_no_more(cx);
        cx.notify();
    }

    fn account_typed(&mut self, cx: &mut Context<Self>) {
        self.account_page.error = None;
        cx.notify();
    }

    /// Continue: the code is sent, and the sign-in sheet asks for it.
    fn account_continue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.account_page.email.read(cx).text().to_string();
        match account_client::check_email(&typed) {
            Ok(email) => {
                self.open_sign_in(window, cx);
                self.sign_in_with(email, cx);
            }
            Err(e) => self.account_page.error = Some(e),
        }
        cx.notify();
    }

    fn account_open_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.account_with_code(Ask::Delete, window, cx);
    }

    /// A question that takes a code from the account's email: sent as it
    /// opens.
    fn account_with_code(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.account_ask(ask, cx);
        self.account_page.code.update(cx, |f, cx| f.set_text("", cx));
        let focus = self.account_page.code.focus_handle(cx);
        window.focus(&focus, cx);
        self.account_send_code(ask, cx);
    }

    /// The move to the account, asked for on this page.
    fn account_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Known already that it takes a code (another window was told).
        if self.sh(cx).account_sync.needs_code {
            return self.account_with_code(Ask::Move, window, cx);
        }
        // The question stays, under the move's page: the server may ask for
        // a code (`account_needs_code`; `account_back_over` closes it).
        self.account_ask(Ask::Move, cx);
        account_sync::go(Way::There, cx);
    }

    /// Try Again, on the way there: the question comes back if the server
    /// asks for a code.
    pub(crate) fn account_try_again(&mut self, cx: &mut Context<Self>) {
        self.account_page.ask = Ask::Move;
        account_sync::go(Way::There, cx);
    }

    /// "Move Notes…"
    fn account_open_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sh(cx).account_sync.needs_code { self.account_with_code(Ask::Move, window, cx) } else { self.account_ask(Ask::Move, cx) }
    }

    /// The server takes these notes again only with a code: asked for here
    /// if this window's page wanted the move, and mailed if `send`. Whether
    /// it was.
    pub(crate) fn account_needs_code(&mut self, send: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let wanted = self.account_page.ask == Ask::Move;
        if wanted && send {
            self.account_with_code(Ask::Move, window, cx);
        }
        wanted && send
    }

    /// Move Notes, with the code typed.
    fn account_move_again(&mut self, cx: &mut Context<Self>) {
        if self.account_page.busy || self.account_page.ask != Ask::Move || !self.sh(cx).account_sync.needs_code {
            return;
        }
        match account_client::check_code(self.account_page.code.read(cx).text()) {
            Ok(code) => {
                self.account_page.error = None;
                account_sync::go_there_with(code, cx);
            }
            Err(e) => self.account_page.error = Some(e),
        }
        cx.notify();
    }

    /// Go Back to Wi-Fi, with the code typed.
    fn account_go_back(&mut self, cx: &mut Context<Self>) {
        if self.account_page.busy || self.account_page.ask != Ask::Back {
            return;
        }
        match account_client::check_code(self.account_page.code.read(cx).text()) {
            // The question stays, under the move's page: a code that isn't
            // right comes back to it (`account_back_over` closes it).
            Ok(code) => {
                self.account_page.error = None;
                account_sync::go_back_with(code, cx);
            }
            Err(e) => self.account_page.error = Some(e),
        }
        cx.notify();
    }

    /// The move asked for, there or back, has begun, or was given up.
    pub(crate) fn account_back_over(&mut self, cx: &mut Context<Self>) {
        if matches!(self.account_page.ask, Ask::Back | Ask::Move) {
            (self.account_page.ask, self.account_page.error) = (Ask::Nothing, None);
            cx.notify();
        }
    }

    fn account_send_code(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let Some(b) = backend(cx) else { return };
        let Some(token) = b.server.as_deref().and_then(|s| account_client::token(b.tokens.as_ref(), s)) else { return };
        self.account_page.busy = true;
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move {
                match ask {
                    Ask::Back => b.api.back_code(&token),
                    Ask::Move => b.api.again_code(&token),
                    _ => b.api.delete_start(&token),
                }
            }).await;
            let _ = this.update(cx, |ws, cx| {
                ws.account_page.busy = false;
                // Another account since, whose notes never went back.
                if ask == Ask::Move && matches!(&r, Err(learning_skills_sync::TransportError::Permanent(m)) if m == learning_skills_net::account::NOT_BACK_HERE) {
                    account_sync::needs_no_code(cx);
                    return cx.notify();
                }
                ws.account_page.error = r.err().map(|e| account_client::message(&e));
                cx.notify();
            });
        })
        .detach();
    }

    /// Delete Account, with the code typed.
    fn account_delete(&mut self, cx: &mut Context<Self>) {
        if self.account_page.busy || self.account_page.ask != Ask::Delete {
            return;
        }
        let code = match account_client::check_code(self.account_page.code.read(cx).text()) {
            Ok(code) => code,
            Err(e) => {
                self.account_page.error = Some(e);
                return cx.notify();
            }
        };
        let Some(b) = backend(cx) else { return };
        (self.account_page.busy, self.account_page.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = account_sync::alone(cx, move || account_sync::delete_blocking(&b, &code)).await;
            // The app's, even if this window closed meanwhile.
            if r.is_ok() {
                cx.update(account_sync::deleted);
            }
            let _ = this.update(cx, |ws, cx| {
                ws.account_page.busy = false;
                match r {
                    Ok(()) => ws.account_ask(Ask::Nothing, cx),
                    Err(e) => ws.account_page.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Use Wi-Fi Sync…": only on the person's word that the account is
    /// gone.
    fn account_ask_wifi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(PromptLevel::Warning, "Did you delete your account?", Some(ONLY_IF_DELETED), &[PromptButton::new("Cancel"), PromptButton::new(USE_WIFI)], cx);
        cx.spawn(async move |_, cx| {
            if answer.await.ok() == Some(1) {
                cx.update(account_sync::account_gone);
            }
        })
        .detach();
    }
}

const USE_WIFI: &str = "Use Wi-Fi Sync";
const ONLY_IF_DELETED: &str = "If the account still exists, sign in and choose Go back to Wi-Fi sync instead. Otherwise, changes that are only on the server won\u{2019}t reach this Mac.";

// ----- drawing ------------------------------------------------------------

fn title(text: &str) -> Div {
    div().text_size(px(shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(text.to_string())
}

fn say(text: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_text())).text_color(color::muted_foreground()).child(text.into())
}

/// A heading and its lines, each with a dot.
fn points(heading: &'static str, lines: &[&'static str]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(shape::ui_text()))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
        .children(lines.iter().map(|l| div().flex().gap(px(8.)).child("\u{2022}").child(div().flex_1().min_w_0().child(*l))))
}

/// The page's buttons, at its right.
fn at_right(buttons: Vec<AnyElement>) -> AnyElement {
    div().flex().justify_end().gap(px(10.)).children(buttons).into_any_element()
}

type Press = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// What a button needs to be reached by Tab: Settings' stops, and the
/// window that says who has the keys.
#[derive(Clone, Copy)]
struct At<'a> {
    s: &'a SettingsState,
    window: &'a Window,
}

fn press(at: At, id: &'static str, label: &'static str, kind: Kind, enabled: bool, f: Press, cx: &mut Context<Workspace>) -> AnyElement {
    let d = button(id, label, kind, enabled);
    // One that can't be pressed yet is no stop.
    if enabled { pressable(d, at.s, id, at.window, cx, f).into_any_element() } else { d.into_any_element() }
}

/// One of the page's parts, found by `id` in tests.
fn part(id: &'static str, d: Div) -> AnyElement {
    d.id(id).debug_selector(move || id.into()).into_any_element()
}

fn bar(done: usize, total: usize) -> Div {
    let part = if total == 0 { 0. } else { (done as f32 / total as f32).clamp(0., 1.) };
    div().h(px(6.)).rounded(px(3.)).bg(color::border()).overflow_hidden().child(div().h_full().rounded(px(3.)).w(relative(part)).bg(color::settings::mark()))
}

/// The iPhones paired over Wi-Fi, in page 2's first line.
pub(crate) fn before_the_move(phones: &[String]) -> String {
    let who = match phones {
        [] => return "After the move, your devices sync through Limaci\u{2019}s server.".into(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        more => format!("{} devices", more.len()),
    };
    format!("This Mac syncs with {who} over Wi-Fi. After the move, your devices sync through Limaci\u{2019}s server instead.")
}

/// 14:32, local time.
pub(crate) fn at_time(t: i64) -> String {
    let s = (t + crate::sidebar::utc_offset(t)).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

pub(crate) fn last_used(seen: i64, now: i64) -> String {
    match crate::sidebar::local_day(now) - crate::sidebar::local_day(seen) {
        ..=0 => "Last used today".into(),
        1 => "Last used yesterday".into(),
        n => format!("Last used {n} days ago"),
    }
}

fn synced_line(a: &AccountSync, now: i64) -> String {
    match a.synced_at {
        Some(t) if crate::sidebar::local_day(t) == crate::sidebar::local_day(now) => format!("Synced through your account at {}", at_time(t)),
        Some(_) => "Synced through your account before today".into(),
        None => "Syncs through your account".into(),
    }
}

pub(crate) fn render(ws: &Workspace, window: &Window, cx: &mut Context<Workspace>) -> Option<Page> {
    let shows = ws.account_shows(cx)?;
    let at = At { s: &ws.settings, window };
    let p = &ws.account_page;
    let failed = p.error.clone().or_else(|| ws.sh(cx).account_sync.said.clone()).map(|e| error("account-error", &e));
    let whole = |rows| Some(Page { rows, more: false });
    match shows {
        Shows::SignIn => {
            let rows = regroup(
                vec![
                    Some(part("account-status", row("Not signed in", Some(if ws.sh(cx).account_sync.untold { UNTOLD_SIGNED_OUT } else { "Your notes are stored on this Mac and sync with your own devices over your Wi-Fi." }), div()))),
                    Some(part("account-plan", row("Plan", None, note("Local: free")))),
                ],
                &[("", 2)],
            );
            let next = press(at, "account-continue", "Continue", Kind::Settings, true, |ws, window, cx| ws.account_continue(window, cx), cx);
            let sign_in = div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(title("Sign in to sync from anywhere"))
                .child(say("Your notes then sync through Limaci\u{2019}s server, even when this Mac is off. Without an account, everything keeps working over Wi-Fi."))
                .child(crate::packs_ui::sign_up_soon("account-soon"))
                .child(div().flex().flex_col().gap(px(6.)).text_size(px(shape::ui_text())).child("Email").child(input(&p.email, 320., window, cx).id("account-email").debug_selector(|| "account-email".into())))
                .children(failed)
                .child(div().flex().items_center().gap(px(14.)).child(next).child(note("You get a code by email. No password.")))
                .child(crate::packs_ui::terms_line("account-terms"));
            Some(Page { rows: rows.into_iter().chain([part("account-sign-in", sign_in)]).chain(missing(ws, cx)).collect(), more: true })
        }
        Shows::AskMove => {
            let phones: Vec<String> = ws.paired_phones().into_iter().map(|p| crate::settings_overlay::shown_name(&p.name)).collect();
            // With the code, or before it's known that it takes one.
            let again = p.ask == Ask::Move && ws.sh(cx).account_sync.needs_code;
            let ready = !again || (!p.busy && account_client::check_code(p.code.read(cx).text()).is_ok());
            let mut rows = vec![
                part("account-ask-move", title("Move your notes to your account?")),
                say(before_the_move(&phones)).into_any_element(),
                points(
                    "What happens",
                    &[
                        "Your notes, pictures and recordings are copied to the server. They stay on this Mac too.",
                        "Syncing pauses until the copy is checked. You can keep writing.",
                        "Then sign in on your iPhone with the same email.",
                    ],
                )
                .into_any_element(),
                say("Without internet, each device keeps its changes and syncs later. You can go back to Wi-Fi sync at any time.").into_any_element(),
            ];
            if again {
                rows.push(part("account-again", say(AGAIN)));
                rows.push(code_field(&email_of(cx), &p.code, "account-again-code", window, cx));
            }
            rows.extend(failed);
            rows.push(at_right(vec![
                press(
                    at, "account-not-now",
                    if again { "Cancel" } else { "Not Now" },
                    Kind::Secondary,
                    true,
                    |ws, _, cx| {
                        ws.account_page.not_now = true;
                        ws.account_ask(Ask::Nothing, cx)
                    },
                    cx,
                ),
                press(at, "account-move", "Move Notes", Kind::Settings, ready, if again { |ws, _, cx| ws.account_move_again(cx) } else { |ws, window, cx| ws.account_move(window, cx) }, cx),
            ]));
            whole(rows)
        }
        Shows::Moving(way) => whole(moving(ws, at, way, cx)),
        Shows::Ended(how) => whole(ended(at, how, cx)),
        Shows::OnWifi | Shows::InAccount => {
            let mut rows = signed_in(ws, at, shows == Shows::OnWifi, cx);
            rows.extend(failed);
            rows.extend(missing(ws, cx));
            Some(Page { rows, more: true })
        }
        Shows::AskBack => {
            let ready = !p.busy && account_client::check_code(p.code.read(cx).text()).is_ok();
            let mut rows = vec![
                part("account-ask-back", title("Go back to Wi-Fi sync?")),
                points(
                    "What happens",
                    &[
                        "Limaci copies everything from the server to this Mac and checks it.",
                        "Your devices then sync with this Mac, on the same Wi-Fi only.",
                        "Pair your iPhone with this Mac again. Changes waiting on it are kept.",
                    ],
                )
                .into_any_element(),
                say("The server\u{2019}s copy is deleted after 30 days. Your account can then only be moved again from this Mac.").into_any_element(),
                code_field(&email_of(cx), &p.code, "account-back-code", window, cx),
            ];
            rows.extend(failed);
            rows.push(at_right(vec![
                press(at, "account-back-cancel", "Cancel", Kind::Secondary, true, |ws, _, cx| ws.account_ask(Ask::Nothing, cx), cx),
                press(at, "account-back", "Go Back to Wi-Fi", Kind::Settings, ready, |ws, _, cx| ws.account_go_back(cx), cx),
            ]));
            whole(rows)
        }
        Shows::SignedOut => {
            let use_wifi = press(at, "account-use-wifi", "Use Wi-Fi Sync\u{2026}", Kind::Secondary, true, |ws, window, cx| ws.account_ask_wifi(window, cx), cx);
            let asked = regroup(vec![Some(row("Did you delete your account?", Some("Then this Mac can sync with your iPhone over Wi-Fi again."), use_wifi).into_any_element())], &[("", 1)]);
            let mut rows = vec![
                part("account-signed-out", title("This Mac is signed out")),
                say("All your notes are still here. Changes you make stay on this Mac until it syncs again.").into_any_element(),
                div().flex().child(press(at, "account-sign-in-again", "Sign In", Kind::Settings, true, |ws, window, cx| ws.open_sign_in(window, cx), cx)).into_any_element(),
            ];
            rows.extend(asked);
            rows.push(note(ONLY_IF_DELETED).into_any_element());
            rows.extend(ws.sh(cx).account_sync.error.as_deref().map(|e| error("account-sync-error", e)));
            whole(rows)
        }
        Shows::Delete => {
            let ready = !p.busy && account_client::check_code(p.code.read(cx).text()).is_ok();
            let mut rows = vec![
                part("account-ask-delete", title("This deletes your account for good.")),
                points("Deleted", &["The copy of your notes on our server", "Your sign-in, on every device", "Notes you shared publicly"]).into_any_element(),
                points("Kept", &["All notes on your own devices", "Copies other people already downloaded"]).into_any_element(),
                say("Your devices stop syncing with each other. Our backups are cleared within 30 days.").into_any_element(),
                code_field(&email_of(cx), &p.code, "account-delete-code", window, cx),
            ];
            rows.extend(failed);
            rows.push(at_right(vec![
                press(at, "account-delete-cancel", "Cancel", Kind::Secondary, true, |ws, _, cx| ws.account_ask(Ask::Nothing, cx), cx),
                press(at, "account-delete-now", "Delete Account", Kind::Destructive, ready, |ws, _, cx| ws.account_delete(cx), cx),
            ]));
            whole(rows)
        }
    }
}

fn email_of(cx: &App) -> String {
    match account(cx) {
        AccountState::SignedIn { email } => email,
        _ => String::new(),
    }
}

fn code_field(email: &str, code: &Entity<TextField>, name: &'static str, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(shape::ui_text()))
        .child(format!("Code we sent to {email}"))
        .child(input(code, 200., window, cx).id(name).debug_selector(move || name.into()))
        .into_any_element()
}

/// 3 and 4: a move under way, or stopped.
fn moving(ws: &Workspace, at: At, way: Way, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let job = ws.sh(cx).account_sync.job.clone();
    let (done, total) = job.as_ref().map_or((0, 0), |j| (j.done, j.total));
    // Being given up: nothing more to press until it's known.
    let free = !job.as_ref().is_some_and(|j| j.cancelling);
    let stopped = job.and_then(|j| j.stopped);
    let there = way == Way::There;
    // Cancel was pressed, perhaps before the app closed: all that's left is
    // that the server hears it.
    let sync = &ws.sh(cx).account_sync;
    let cancelled = if there { sync.cancelled } else { sync.back_cancelled };
    let mut rows = vec![part("account-moving", title(if cancelled && !there { "Staying with your account" } else if cancelled { "Cancelling the move" } else if there { "Moving your notes" } else { "Going back to Wi-Fi sync" }))];
    let mut buttons = vec![];
    if !cancelled {
        buttons.push(press(at, "account-cancel-move", if there { "Cancel Move" } else { "Cancel" }, Kind::Secondary, free, |_, _, cx| account_sync::cancel(cx), cx));
    }
    let strong = |t: String| div().text_size(px(shape::ui_text())).font_weight(FontWeight::SEMIBOLD).child(t).into_any_element();
    match stopped {
        None if cancelled => {
            rows.push(strong("Waiting for the server\u{2026}".into()));
            rows.push(say(if !there { format!("{} {}", account_sync::CLOSED, account_sync::KEEP_WRITING) } else { "All your notes are still on this Mac. You can keep writing, and it\u{2019}s fine to close Limaci: it asks again when you open it.".into() }).into_any_element());
        }
        None => {
            rows.push(strong(if there { "Copying to your account\u{2026}".into() } else { "Copying from your account\u{2026}".into() }));
            rows.push(part("account-bar", bar(done, total)));
            // On the way back, that's so once the account waits for it.
            let go_on = if there || total > 0 { "You can keep writing, and it\u{2019}s fine to close Limaci: the move goes on when you open it again." } else { "You can keep writing." };
            rows.push(say(if there && total > 0 { format!("{done} of {total} notes. {go_on}") } else { go_on.into() }).into_any_element());
            rows.push(say("Your iPhone waits until this is done. Nothing you write there is lost. You can cancel until the copy has been checked.").into_any_element());
        }
        Some(why) => {
            rows.push(strong(if cancelled && !there { "Your account is closed for changes".into() } else if cancelled { "The move isn\u{2019}t cancelled yet".into() } else if there && total > 0 { format!("The move stopped at {done} of {total} notes") } else { "The move stopped".into() }));
            rows.push(part("account-stopped", say(why)));
            let in_account = matches!(account(cx), AccountState::SignedIn { .. });
            // Signed out, and nobody to ask: the account may be gone.
            if !in_account && ws.sh(cx).account_sync.place != Place::Wifi {
                buttons.push(press(at, "account-use-wifi", "Use Wi-Fi Sync\u{2026}", Kind::Secondary, free, |ws, window, cx| ws.account_ask_wifi(window, cx), cx));
            }
            buttons.push(if in_account {
                let again: Press = if there { |ws, _, cx| ws.account_try_again(cx) } else { |_, _, cx| account_sync::go(Way::Back, cx) };
                press(at, "account-try-again", "Try Again", Kind::Settings, free, again, cx)
            } else {
                press(at, "account-sign-in-again", "Sign In", Kind::Settings, true, |ws, window, cx| ws.open_sign_in(window, cx), cx)
            });
        }
    }
    rows.push(at_right(buttons));
    rows
}

/// As page 4: a move there that went on by itself ended, and what's next.
fn ended(at: At, how: Ended, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let (what, lines, buttons) = match how {
        Ended::Done => (
            "The move is finished",
            ["Your notes are in your account now. They\u{2019}re still on this Mac too.", "Next, sign in on your iPhone with the same email."],
            vec![press(at, "account-ended-done", "Done", Kind::Settings, true, |_, _, cx| account_sync::ended_read(cx), cx)],
        ),
        Ended::TooLate => (
            "The move had already finished",
            [
                "It couldn\u{2019}t be cancelled any more. Your notes are in your account now. They\u{2019}re still on this Mac too.",
                "To sync over Wi-Fi again, choose Done, and then Go Back\u{2026}",
            ],
            vec![press(at, "account-ended-done", "Done", Kind::Settings, true, |_, _, cx| account_sync::ended_read(cx), cx)],
        ),
        Ended::NeedsCode => (
            "The move needs a new code",
            [
                "It stopped before your notes were in your account. Nothing was switched, and all your notes are still on this Mac.",
                "Choose Send a New Code to start the move again, or Not Now to stay with Wi-Fi sync.",
            ],
            vec![
                press(
                    at, "account-ended-not-now",
                    "Not Now",
                    Kind::Secondary,
                    true,
                    |ws, _, cx| {
                        ws.account_page.not_now = true;
                        ws.account_ask(Ask::Nothing, cx);
                        account_sync::ended_read(cx)
                    },
                    cx,
                ),
                press(
                    at, "account-ended-code",
                    "Send a New Code",
                    Kind::Settings,
                    true,
                    |ws, window, cx| {
                        account_sync::ended_read(cx);
                        ws.account_with_code(Ask::Move, window, cx)
                    },
                    cx,
                ),
            ],
        ),
    };
    let what = div().text_size(px(shape::ui_text())).font_weight(FontWeight::SEMIBOLD).child(what);
    let mut rows = vec![part("account-ended", title("Moving your notes")), what.into_any_element()];
    rows.extend(lines.map(|l| say(l).into_any_element()));
    rows.push(at_right(buttons));
    rows
}

/// 5: the account, its devices, and the ways out. `on_wifi`: signed in, and
/// the notes not moved.
fn signed_in(ws: &Workspace, at: At, on_wifi: bool, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let AccountState::SignedIn { email } = account(cx) else { return vec![] };
    let now = crate::persistence::now();
    let (line, failed, storage, devices) = {
        let a = &ws.sh(cx).account_sync;
        let mut devices = a.devices.clone();
        devices.sort_by_key(|d| (!d.this, -d.last_seen));
        (if on_wifi && a.open_again { OPEN_AGAIN.into() } else if on_wifi && a.untold { UNTOLD.into() } else if on_wifi { "Your notes sync over your Wi-Fi.".into() } else { synced_line(a, now) }, a.error.clone(), a.storage, devices)
    };
    let out = press(at, "account-sign-out", "Sign Out", Kind::Secondary, true, |_, _, cx| crate::packs_ui::sign_out(cx), cx);
    let mut rows = vec![Some(part("account-email-row", row(&email, Some(&line), out).children(failed.as_deref().map(|e| error("account-sync-error", e)))))];
    if let Some((used, limit)) = storage {
        let of = format!("{} of {}", crate::account::fmt_bytes(used), crate::account::fmt_bytes(limit));
        rows.push(Some(part("account-storage", under(row("Storage", None, note(of)), [part("account-storage-bar", bar(used as usize, limit as usize))]))));
    }
    let mut groups = vec![("", rows.len())];
    if !devices.is_empty() {
        groups.push(("Devices", devices.len()));
        rows.extend(devices.into_iter().enumerate().map(|(i, d)| {
            let about = if d.this { "This Mac".into() } else { last_used(d.last_seen, now) };
            let id = d.device_id;
            let out = (!d.this).then(|| {
                let d = button(("account-device-out", i), "Sign Out", Kind::Secondary, true).debug_selector(move || format!("account-device-out-{i}"));
                // Its own stop: the list can change while it has the keys.
                pressable(d, at.s, &format!("account-device-out-{id}"), at.window, cx, move |_, _, cx| account_sync::sign_out_device(id.clone(), cx))
            });
            Some(row(&crate::settings_overlay::shown_name(&d.name), Some(&about), div().children(out)).into_any_element())
        }));
    }
    rows.push(Some(if on_wifi {
        let go = press(at, "account-open-move", "Move Notes\u{2026}", Kind::Secondary, true, |ws, window, cx| ws.account_open_move(window, cx), cx);
        row("Move your notes to your account", Some("Your devices then sync through Limaci\u{2019}s server."), go).into_any_element()
    } else {
        let go = press(at, "account-open-back", "Go Back\u{2026}", Kind::Secondary, true, |ws, window, cx| ws.account_with_code(Ask::Back, window, cx), cx);
        row("Go back to Wi-Fi sync", Some("Your notes stop syncing through the server."), go).into_any_element()
    }));
    let delete = button("account-open-delete", "Delete\u{2026}", Kind::Secondary, true).text_color(color::destructive());
    let delete = pressable(delete, at.s, "account-open-delete", at.window, cx, |ws, window, cx| ws.account_open_delete(window, cx));
    rows.push(Some(row("Delete account", None, delete).into_any_element()));
    groups.push(("", 2));
    regroup(rows, &groups)
}

/// They went back to this Mac before (`AccountSync::needs_code`).
const AGAIN: &str = "These notes went back to Wi-Fi sync before, so moving them to your account again needs a code.";

/// Back on Wi-Fi, and the server hasn't heard (`AccountSync::untold`).
const UNTOLD: &str = "Your notes are back on this Mac, but the server hasn\u{2019}t heard yet, so your other devices wait. Limaci keeps trying.";
const UNTOLD_SIGNED_OUT: &str = "Your notes are back on this Mac, but the server hasn\u{2019}t heard yet, so your other devices wait. Sign in to that account again.";

/// Back on Wi-Fi, and the account isn't shut: the server was put back from
/// a backup of before (`AccountSync::open_again`).
const OPEN_AGAIN: &str = "Your account is open again, so your other devices may sync with it instead of this Mac. Choose Move Notes\u{2026} to put everything together. You can go back to Wi-Fi sync after that.";

/// The most files listed one by one.
const FILES: usize = 20;

/// Files the notes name that never reached this Mac.
fn missing(ws: &Workspace, cx: &App) -> Vec<AnyElement> {
    let files = &ws.sh(cx).account_sync.files_missing;
    if files.is_empty() {
        return vec![];
    }
    let more = files.len().saturating_sub(FILES);
    let list = files
        .iter()
        .take(FILES)
        .map(|(file, title)| note(match title {
            Some(t) => format!("{t}: {file}"),
            None => file.clone(),
        }))
        .chain((more > 0).then(|| note(format!("and {more} more"))));
    let about = "Notes name them, and they haven\u{2019}t reached this Mac. A device that has one brings it when it syncs.";
    regroup(vec![Some(part("account-files", crate::settings_overlay::block("Files that aren\u{2019}t here", Some(about)).children(list)))], &[("", 1)])
}

#[cfg(test)]
#[path = "account_page_tests.rs"]
pub(crate) mod tests;
