use super::*;
use crate::settings::SpeechLanguage;

/// A stand-in for the recognizer's languages, without en-NL or nl-BE.
fn supported() -> Vec<String> {
    ["de-DE", "en-AU", "en-GB", "en-US", "fr-CA", "fr-FR", "nl-NL"].map(String::from).to_vec()
}

#[test]
fn the_language_from_settings_or_this_macs() {
    let r = |lang, system| crate::settings::resolve_locale(lang, system, &supported());
    assert_eq!(r(SpeechLanguage::EnUs, Some("nl_NL")), "en-US");
    assert_eq!(r(SpeechLanguage::EnGb, None), "en-GB");
    assert_eq!(r(SpeechLanguage::Nl, None), "nl-NL");
    assert_eq!(r(SpeechLanguage::System, Some("nl_NL")), "nl-NL", "the exact one");
    assert_eq!(r(SpeechLanguage::System, Some("en_AU")), "en-AU", "the exact one");
    assert_eq!(r(SpeechLanguage::System, Some("")), "en-US");
    assert_eq!(r(SpeechLanguage::System, None), "en-US", "unknown: English");
}

/// "Same as this Mac" never fails where a mic worked before: it takes the
/// nearest language the recognizer has.
#[test]
fn same_as_this_mac_takes_the_nearest_supported_language() {
    let r = |system, list: &[String]| crate::settings::resolve_locale(SpeechLanguage::System, Some(system), list);
    assert_eq!(r("en_NL@rg=nlzzzz", &supported()), "en-GB", "the owner's Mac: same language, en-GB first");
    assert_eq!(r("en_NL", &["en-US".to_string(), "nl-NL".to_string()]), "en-US", "or en-US");
    assert_eq!(r("nl_BE", &supported()), "nl-NL");
    assert_eq!(r("fr_BE", &supported()), "fr-FR", "the language's own country first");
    assert_eq!(r("de_CH", &["de-AT".to_string(), "en-US".to_string()]), "de-AT", "else any of the language");
    assert_eq!(r("ja_JP", &supported()), "en-US", "none of the language: en-US");
    assert_eq!(r("en_US", &["EN_us".to_string()]), "en-US", "written either way");
    assert_eq!(r("en_NL", &[]), "en-NL", "the list unknown: as macOS says");
    // An explicit choice is taken as it is; if it can't be used, the
    // mic says so in plain words.
    assert_eq!(crate::settings::resolve_locale(SpeechLanguage::EnGb, Some("nl_NL"), &["en-US".to_string()]), "en-GB");
}

#[test]
fn a_failure_is_said_in_plain_words() {
    let e = failed(&SpeechError::UnsupportedLanguage("nl-NL".into()), "nl-NL");
    assert_eq!(e.plain, "Speech in Nederlands can\u{2019}t be recognised on this Mac. Choose another language in Settings \u{203A} AI \u{203A} More AI settings.");
    let e = failed(&SpeechError::NotOnDevice("en-GB".into()), "en-GB");
    assert_eq!(e.plain, "This Mac can\u{2019}t recognise English (UK) by itself. Turn off \u{201C}Dictation on this Mac only\u{201D} in Settings \u{203A} Privacy, or choose another language.");
    assert_eq!(failed(&SpeechError::NotAuthorized, "en-US").plain, crate::app::MIC_FAILED, "permission: as before");
    assert!(failed(&SpeechError::NotAuthorized, "en-US").details.contains("NotAuthorized"), "details keep the error");
    let e = failed(&SpeechError::UnsupportedLanguage("fr-CA".into()), "fr-CA");
    assert!(e.plain.contains("fr-CA"), "a language without a name: its tag");
    assert!(failed(&SpeechError::NoModel, "nl-NL").plain.starts_with("Whisper\u{2019}s model isn\u{2019}t on this Mac."));
}

/// No mic starts anywhere but `listen`, and no language is written in.
#[test]
fn every_mic_starts_through_listen() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "mic.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            if src.contains("Recognizer::start") || src.contains("\"en-US\"") {
                bad.push(name);
            }
        }
    }
    // Settings names the default it falls back to.
    bad.retain(|n| n != "settings.rs");
    assert!(bad.is_empty(), "a mic or a language outside mic.rs: {bad:?}");
}

fn guard(name: &str) -> impl Sized {
    crate::persistence::held_test_dir(&format!("mic-{name}"))
}

/// The composer's mic asks for the language from Settings, and says why
/// it didn't start in plain words.
#[gpui::test]
fn the_composer_mic_listens_in_the_chosen_language(cx: &mut gpui::TestAppContext) {
    let _guard = guard("composer");
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    crate::persistence::write_meta(crate::settings::SPEECH_LANGUAGE_KEY, "nl-NL");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| crate::app::Workspace::new_in(window, cx));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.start_dictation(cx));
    assert_eq!(LAST_LOCALE.with(|l| l.borrow().clone()).as_deref(), Some("nl-NL"));
    crate::persistence::write_meta(crate::settings::SPEECH_LANGUAGE_KEY, "en-GB");
    ws.update(cx, |ws, cx| ws.start_dictation(cx));
    assert_eq!(LAST_LOCALE.with(|l| l.borrow().clone()).as_deref(), Some("en-GB"));
}

/// Every mic uses the recognizer from Settings: the Mac's unless Whisper
/// was chosen. With Whisper, Apple's model isn't offered.
#[gpui::test]
fn the_mic_uses_the_recognizer_from_settings(cx: &mut gpui::TestAppContext) {
    let _guard = guard("engine");
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    crate::speech_model::FAKE_STATUS.with(|s| s.set(learning_skills_speech::ModelStatus::NotInstalled));
    crate::speech_model::DECLINED.with(|d| d.borrow_mut().clear());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| crate::app::Workspace::new_in(window, cx));
    cx.run_until_parked();
    let conn = crate::persistence::open().unwrap();
    put_whisper();
    crate::settings::Change::SpeechEngine(SpeechEngine::Whisper).write_in(&conn).unwrap();
    ws.update(cx, |ws, cx| ws.start_dictation(cx));
    cx.run_until_parked();
    assert_eq!(LAST_ENGINE.with(|l| l.get()), Some(SpeechEngine::Whisper));
    assert!(ws.read_with(cx, |ws, _| ws.speech_model.state.is_none()), "Apple's model isn't offered");
    crate::settings::Change::SpeechEngine(SpeechEngine::Mac).write_in(&conn).unwrap();
    ws.update(cx, |ws, cx| ws.start_dictation(cx));
    cx.run_until_parked();
    assert_eq!(LAST_ENGINE.with(|l| l.get()), Some(SpeechEngine::Mac));
    assert!(ws.read_with(cx, |ws, _| ws.speech_model.state.is_some()), "offered, as before");
}

/// Whisper's files, made up: empty, but as long as the real ones (they
/// take no room), beginning as those do. Nothing loads them.
pub(crate) fn put_whisper() {
    use learning_skills_speech::{WHISPER_DETECTOR, WHISPER_MODELS};
    use std::io::Write;
    let folder = crate::settings::whisper_folder();
    std::fs::create_dir_all(&folder).unwrap();
    for f in [&WHISPER_MODELS[0], &WHISPER_DETECTOR] {
        let mut file = std::fs::File::create(folder.join(f.name)).unwrap();
        file.write_all(b"lmgg").unwrap();
        file.set_len(f.bytes).unwrap();
    }
}

/// Whisper chosen, its files gone or damaged: the Mac's recognition, on
/// this Mac only whatever Privacy says, said once in the note's window
/// (the panel closed); the choice stays, and with the files there again
/// it's Whisper again.
#[gpui::test]
fn without_whispers_files_the_macs_stands_in(cx: &mut gpui::TestAppContext) {
    let _guard = guard("whisper-gone");
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    TOLD.with(|t| t.set(false));
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| crate::app::Workspace::new_in(window, cx));
    cx.run_until_parked();
    let conn = crate::persistence::open().unwrap();
    crate::settings::Change::SpeechEngine(SpeechEngine::Whisper).write_in(&conn).unwrap();
    crate::settings::Change::DictationOnDevice(false).write_in(&conn).unwrap();
    ws.update(cx, |ws, _| ws.agent_open = false);
    // What a press says in the window, and in the chat.
    let press = |cx: &mut gpui::VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.editor.update(cx, |ed, _| ed.notice = None);
            let got = ws.listen(cx).err().map(|e| e.plain);
            (ws.editor.read(cx).notice.clone(), got)
        })
    };
    assert_eq!(press(cx).0, None, "nothing listens, so nothing stands in");
    STARTS.with(|s| s.set(true));
    let (told, _) = press(cx);
    let told = told.expect("said");
    assert!(told.starts_with("Whisper\u{2019}s files aren\u{2019}t on this Mac, so the Mac\u{2019}s speech recognition"), "{told}");
    assert_eq!((LAST_ENGINE.with(|l| l.get()), LAST_ON_DEVICE.with(|l| l.get())), (Some(SpeechEngine::Mac), Some(true)));
    assert_eq!(press(cx).0, None, "once");
    assert_eq!(crate::settings::speech_engine(), SpeechEngine::Whisper, "still chosen");

    put_whisper();
    assert_eq!(press(cx).0, None);
    assert_eq!(LAST_ENGINE.with(|l| l.get()), Some(SpeechEngine::Whisper), "no restart");
    // Half of a file.
    let model = crate::settings::whisper_folder().join(learning_skills_speech::WHISPER_MODELS[0].name);
    std::fs::write(&model, b"lmgg half").unwrap();
    assert!(press(cx).0.expect("said again").starts_with("One of Whisper\u{2019}s files can\u{2019}t be used, so the Mac"));

    STARTS.with(|s| s.set(false));
    // The Mac can't do it by itself: nothing listens, and that's said, by
    // the caller in the panel, here with it closed.
    FAILS_WITH.with(|f| *f.borrow_mut() = Some(SpeechError::NotOnDevice("en-GB".into())));
    let (told, got) = press(cx);
    assert!(got.as_ref().unwrap().contains("can\u{2019}t recognise"), "{got:?}");
    assert_eq!(told, got);
    ws.update(cx, |ws, _| ws.agent_open = true);
    assert_eq!(press(cx).0, None);
    FAILS_WITH.with(|f| *f.borrow_mut() = None);
}
