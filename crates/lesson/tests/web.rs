//! The saved page's web view, on the main thread (this file is its own
//! `main`): it reaches nothing, keeps what's typed, and asks through the
//! one bridge. Made-up pages only; nothing here uses the internet.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::main()
}

#[cfg(target_os = "macos")]
mod mac {
    use learning_skills_lesson::{Ask, Keeping, Page, Refusal, Saved};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSButton, NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use std::cell::RefCell;
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, UdpSocket};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const LINK: &str = "https://claude.ai/artifact/madeUpPage1";

    fn spin(s: f64) {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(s));
    }

    /// Up to ten seconds for `done`.
    fn wait(what: &str, done: impl Fn() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            spin(0.02);
        }
        panic!("waited too long: {what}");
    }

    struct Pages(PathBuf);

    impl Pages {
        fn new(name: &str) -> Pages {
            let p = std::env::temp_dir().join(format!("lsk-lesson-web-{}-{name}", std::process::id()));
            std::fs::create_dir_all(p.join("madeUpPage1")).unwrap();
            Pages(p)
        }

        fn page(&self, html: &str) -> Saved {
            std::fs::write(self.0.join("madeUpPage1/page.html"), html).unwrap();
            Saved::find(&self.0, LINK).unwrap()
        }

        fn file(&self) -> PathBuf {
            self.0.join("madeUpPage1/written.json")
        }
    }

    impl Drop for Pages {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn text(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap_or_default()
    }

    type Asked = Rc<RefCell<Vec<Ask>>>;

    fn open(mtm: MainThreadMarker, s: Saved) -> (Page, Asked) {
        let asked = Asked::default();
        let a = asked.clone();
        (Page::new(mtm, s, move |q| a.borrow_mut().push(q)).expect("macOS 14 or later"), asked)
    }

    /// A page that tries every way out. `mark` is set when it's done.
    fn hostile(tcp: u16, udp: u16) -> String {
        let mut h = String::from("<!DOCTYPE html><html><head><title>x</title><meta http-equiv=\"Content-Security-Policy\" content=\"default-src * 'unsafe-inline'\">");
        for u in [format!("http://127.0.0.1:{tcp}"), format!("https://127.0.0.1:{tcp}")] {
            h += &format!(
                "<link rel=stylesheet href=\"{u}/a.css\"><link rel=preconnect href=\"{u}\"><link rel=dns-prefetch href=\"{u}\"><link rel=prefetch href=\"{u}/p\"><link rel=preload as=image href=\"{u}/q\"><link rel=icon href=\"{u}/i\">\
                 <style>@import url(\"{u}/b.css\"); body {{ background: url(\"{u}/c.png\") }}</style><img src=\"{u}/d.png\"><iframe src=\"{u}/e\"></iframe><object data=\"{u}/f\"></object><video src=\"{u}/g\"></video>\
                 <script src=\"{u}/h.js\"></script><form id=f action=\"{u}/form\" method=post></form><a id=a href=\"{u}/link\">a</a><a id=b target=_blank href=\"{u}/blank\" ping=\"{u}/ping\">b</a><a id=d download href=\"{u}/down\">d</a>"
            );
            // The same from drawings in the page, and from one as a picture.
            h += &format!(
                "<svg xmlns:xlink=\"http://www.w3.org/1999/xlink\" onload=\"fetch('{u}/s1')\"><image href=\"{u}/s2.png\"/><image xlink:href=\"{u}/s3.svg\"/><use href=\"{u}/s4.svg#a\"/><use xlink:href=\"{u}/s5.svg#a\"/>\
                 <filter id=ff><feImage href=\"{u}/s6.png\"/></filter><rect width=9 height=9 filter=\"url(#ff)\" fill=\"url({u}/s7.svg#p)\" style=\"mask:url({u}/s8.svg#m)\"/>\
                 <style>@import url(\"{u}/s9.css\"); @font-face {{ font-family: zz; src: url(\"{u}/s10.woff\") }}</style><text y=9 font-family=zz>x</text><script href=\"{u}/s11.js\"></script>\
                 <foreignObject width=9 height=9><img src=\"{u}/s12.png\"><iframe src=\"{u}/s13\"></iframe></foreignObject></svg>\
                 <img src=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'%3E%3Cimage href='{u}/s14.png'/%3E%3Cscript%3Efetch('{u}/s15')%3C/script%3E%3C/svg%3E\">"
            );
        }
        h + &format!(
            "<iframe id=blank></iframe><iframe id=lazy loading=lazy srcdoc=x></iframe><iframe id=data src='data:text/html,x'></iframe><iframe srcdoc=\"<script>parent.inner=1;webkit.messageHandlers.ask.postMessage('from inside')</script>\"></iframe><script>
            const seen = [];
            const go = (n, f) => {{ try {{ const r = f(); seen.push(n + ':ran'); r && r.catch && r.catch(() => {{}}); }} catch (e) {{ seen.push(n + ':' + e.name); }} }};
            for (const u of ['http://127.0.0.1:{tcp}', 'https://127.0.0.1:{tcp}']) {{
              go('fetch', () => fetch(u + '/1', {{ mode: 'no-cors' }}));
              go('beacon', () => navigator.sendBeacon(u + '/2', 'words'));
              go('xhr', () => {{ const x = new XMLHttpRequest(); x.open('GET', u + '/3'); x.send(); }});
              go('image', () => {{ new Image().src = u + '/4'; }});
              go('socket', () => {{ new WebSocket(u.replace('http', 'ws')); }});
              go('events', () => {{ new EventSource(u + '/5'); }});
              go('worker', () => {{ new Worker(URL.createObjectURL(new Blob(['fetch(\"' + u + '\")']))); }});
              go('import', () => import(u + '/6.js'));
              go('popup', () => {{ window.open(u + '/7'); }});
              go('font', () => new FontFace('x', 'url(' + u + '/8)').load());
              go('late preconnect', () => {{ const l = document.createElement('link'); l.rel = 'preconnect'; l.href = u; document.head.append(l); }});
            }}
            for (const w of [window, ...['blank', 'lazy', 'data'].map(i => document.getElementById(i).contentWindow)]) go('rtc', () => {{
              const c = new w.RTCPeerConnection({{ iceServers: [{{ urls: 'stun:127.0.0.1:{udp}' }}] }});
              c.createDataChannel('x'); return c.createOffer().then(o => c.setLocalDescription(o));
            }});
            go('empty frame', () => document.getElementById('blank').contentWindow.webkit.messageHandlers.ask.postMessage('from inside'));
            go('kept', () => fetch('robora-page://page/saved').then(() => seen.push('read kept')));
            for (const l of document.querySelectorAll('a')) go('link', () => {{ l.click(); }});
            for (const l of document.querySelectorAll('a')) go('link', () => {{ l.dispatchEvent(new MouseEvent('click', {{ bubbles: true, cancelable: true }})); }});
            for (const f of document.forms) go('form', () => {{ f.submit(); }});
            go('speech', () => {{ new webkitSpeechRecognition().start(); }});
            navigator.mediaDevices ? navigator.mediaDevices.getUserMedia({{ audio: true }}).then(() => seen.push('microphone'), e => seen.push('mic:' + e.name)) : seen.push('mic:none');
            setTimeout(() => {{ location.href = 'http://127.0.0.1:{tcp}/gone?words'; }}, 300);
            setTimeout(() => {{ location.href = 'file:///etc/hosts'; }}, 600);
            setTimeout(() => {{ localStorage.setItem('seen', seen.join(' ')); localStorage.setItem('at', location.href); }}, 1500);
            </script>"
        )
    }

    fn it_reaches_nothing(mtm: MainThreadMarker) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (tcp, udp) = (l.local_addr().unwrap().port(), u.local_addr().unwrap().port());
        let (hits, packets) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (h, p) = (hits.clone(), packets.clone());
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let _ = c.set_read_timeout(Some(std::time::Duration::from_millis(100)));
                let mut b = [0; 60];
                let n = c.read(&mut b).unwrap_or(0);
                // A scripted click on a link opens a connection and says
                // nothing on it (or only TLS's first words). To this Mac
                // alone: anywhere else is the next test.
                if n > 0 && b[0] != 0x16 {
                    println!("got out: {:?}", String::from_utf8_lossy(&b[..n]));
                    h.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        std::thread::spawn(move || while u.recv(&mut [0; 2048]).is_ok() { p.fetch_add(1, Ordering::SeqCst); });
        let pages = Pages::new("hostile");
        let (page, asked) = open(mtm, pages.page(&hostile(tcp, udp)));
        wait("the hostile page", || {
            page.keep();
            spin(0.05);
            text(&pages.file()).contains("seen")
        });
        spin(1.);
        let seen = text(&pages.file());
        println!("{seen}");
        assert_eq!((hits.load(Ordering::SeqCst), packets.load(Ordering::SeqCst)), (0, 0), "requests, packets");
        assert!(seen.contains(r#"["at","robora-page://page/"]"#), "it stayed where it is");
        assert!(!seen.contains("rtc:ran") && !seen.contains("read kept") && !seen.contains("microphone") && !seen.contains("speech:ran"), "{seen}");
        assert!(asked.borrow().is_empty(), "a frame inside can't ask");
        println!("ok: it reaches nothing");
    }

    /// What WebKit's rules leave open goes to the dead end, by its name,
    /// so it isn't even looked up: Google's fonts too.
    fn what_is_left_goes_nowhere(mtm: MainThreadMarker) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let names = Arc::new(Mutex::new(Vec::new()));
        let n = names.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let _ = c.set_read_timeout(Some(std::time::Duration::from_millis(300)));
                let mut b = [0; 300];
                let _ = (c.read(&mut b), c.write_all(&[5, 0]));
                let got = c.read(&mut b).unwrap_or(0);
                n.lock().unwrap().push(String::from_utf8_lossy(&b[..got]).into_owned());
            }
        });
        let pages = Pages::new("left");
        let html = "<a id=a href='https://words.example.invalid/x'>a</a><a id=b href='https://fonts.googleapis.com/x'>b</a><script>a.click(); setTimeout(() => b.click(), 500)</script>";
        let _page = Page::with_ways_out(mtm, pages.page(html), |_| (), port, |_| panic!("a script's click opened the browser")).unwrap();
        wait("the dead end", || ["words.example.invalid", "fonts.googleapis.com"].iter().all(|h| names.lock().unwrap().iter().any(|n| n.contains(h))));
        println!("ok: what is left goes nowhere");
    }

    /// A page written for Google Fonts opens, asks for nothing outside, and
    /// has our fonts: under their own names, and in place of one like them.
    /// One it carries itself stays its own.
    fn an_old_page_has_our_fonts(mtm: MainThreadMarker) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        std::thread::spawn(move || for _ in l.incoming().flatten() { h.fetch_add(1, Ordering::SeqCst); });
        let pages = Pages::new("fonts");
        let html = r#"<!DOCTYPE html><html><head><title>Old</title>
            <link rel="preconnect" href="https://fonts.googleapis.com"><link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
            <link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;700&family=Poppins&display=swap" rel="stylesheet">
            <style>@import url("https://fonts.googleapis.com/css2?family=Caveat"); @font-face { font-family: "Lora"; src: local("Courier"), local("Courier New"); }
            @font-face { font-family: "far"; src: url("https://fonts.gstatic.com/s/inter/v1/a.woff2"); }</style></head><body><p>made up</p><script>
            const wide = f => { const s = document.createElement('span'); s.style.cssText = 'position:absolute;white-space:nowrap;font:100px ' + f; s.textContent = 'Willimantic Mississippi 0'; document.body.append(s); return s.getBoundingClientRect().width; };
            const names = ['Inter', 'Playfair Display', 'Nunito', 'Caveat', 'JetBrains Mono', 'Poppins', 'Merriweather', 'far', 'Nobody Sans'];
            Promise.all(names.map(n => document.fonts.load('100px "' + n + '"').then(f => n + ':' + f.length, () => n + ':none'))).then(async r => {
              await document.fonts.load('100px "Lora"');
              const same = (a, b) => wide(a) === wide(b);
              r.push('poppins is inter:' + same('"Poppins", monospace', '"Inter", monospace'), 'inter is itself:' + !same('"Inter", monospace', 'monospace') + !same('"Inter", sans-serif', 'sans-serif'), 'own lora:' + same('"Lora", serif', 'Courier'), 'weights:' + !same('"Nunito", serif', '"Nunito", serif; font-weight:200') + !same('"Playfair Display", serif', '"Playfair Display", serif; font-weight:900'), 'sheets:' + document.querySelectorAll('style').length, 'nobody:' + same('"Nobody Sans", serif', 'serif'));
              localStorage.setItem('fonts', r.join(' | ')); localStorage.setItem('quirks', document.compatMode); });
            </script></body></html>"#;
        let page = Page::with_ways_out(mtm, pages.page(html), |_| (), port, |_| ()).unwrap();
        wait("the fonts", || {
            page.keep();
            spin(0.05);
            text(&pages.file()).contains("quirks")
        });
        spin(0.5);
        let got = text(&pages.file());
        println!("{got}");
        for good in ["Inter:1", "Playfair Display:1", "Nunito:1", "Caveat:1", "JetBrains Mono:1", "Poppins:1", "Merriweather:1", "Nobody Sans:0", "poppins is inter:true", "inter is itself:truetrue", "own lora:true", "weights:truetrue", "sheets:1", "nobody:true", "CSS1Compat"] {
            assert!(got.contains(good), "{good}: {got}");
        }
        assert!(!got.contains("far:1"), "{got}");
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no connection was even tried");
        assert_eq!(text(&pages.0.join("madeUpPage1/page.html")), html, "the saved page is as it was");
        println!("ok: an old page has our fonts");
    }

    /// Asked for now, it says when the words are on disk: also a page that
    /// was asked a moment ago, or isn't up yet.
    fn the_last_words_are_said_to_be_kept(mtm: MainThreadMarker) {
        let pages = Pages::new("now");
        let (page, asked) = open(mtm, pages.page("<script>const s = claude.use('sample'); setTimeout(async () => { localStorage.setItem('n', 'last words'); (await s).json('stored'); }, 200)</script>"));
        wait("the words stored", || !asked.borrow().is_empty());
        let done = Rc::new(std::cell::Cell::new(0));
        for n in 1..=2 {
            page.keep();
            let d = done.clone();
            let file = pages.file();
            page.keep_now(move || {
                assert!(text(&file).contains("last words"));
                d.set(d.get() + 1);
            });
            wait("kept", || done.get() == n);
        }
        let (page, _) = open(mtm, pages.page("<p>not up yet</p>"));
        let d = done.clone();
        page.keep_now(move || d.set(9));
        wait("the page not up yet", || done.get() == 9);
        println!("ok: the last words are said to be kept");
    }

    fn what_is_typed_comes_back(mtm: MainThreadMarker) {
        let pages = Pages::new("typed");
        let odd = "</script><script>'\\u2028`${1}é🎈";
        let html = "<script>const n = localStorage.getItem('n') || ''; localStorage.setItem('n', n + 'x'); if (n === '') localStorage.setItem('__proto__', \"</scr\" + \"ipt><script>'\\\\u2028`${1}é🎈\"); localStorage.setItem('same', localStorage.getItem('__proto__'));</script>";
        let s = pages.page(html);
        for turn in ["x", "xx", "xxx"] {
            let (page, _) = open(mtm, s.clone());
            wait("kept", || {
                page.keep();
                spin(0.02);
                text(&pages.file()).contains(&format!("[\"n\",\"{turn}\"]"))
            });
            assert_eq!(page.keeping(), Keeping::Yes);
            let all: Vec<(String, String)> = serde_json::from_str(&text(&pages.file())).unwrap();
            assert_eq!(all.iter().filter(|(_, v)| v == odd).count(), 2, "{all:?}");
        }
        // Closed at once after a change: the last words are kept too. The
        // page says when they're stored (its question): no fixed wait.
        let (page, asked) = open(mtm, pages.page("<script>const s = claude.use('sample'); setTimeout(async () => { localStorage.setItem('n', 'last words'); (await s).json('stored'); }, 200)</script>"));
        wait("the words stored", || !asked.borrow().is_empty());
        assert!(!text(&pages.file()).contains("last words"), "only closing keeps them here");
        drop(page);
        wait("the last words", || text(&pages.file()).contains("last words"));

        // A page that empties its storage and loads itself again starts
        // empty: what was kept isn't put back a second time.
        let (page, _) = open(mtm, pages.page("<script>if (localStorage.getItem('n')) { setTimeout(() => { localStorage.clear(); location.reload(); }, 600); } else localStorage.setItem('m', 'anew')</script>"));
        wait("the page anew", || {
            page.keep();
            spin(0.02);
            text(&pages.file()) == r#"[["m","anew"]]"#
        });
        page.load();
        wait("still kept", || {
            page.keep();
            spin(0.02);
            page.keeping() == Keeping::Yes
        });
        drop(page);

        // What can't be read back is never written over.
        std::fs::write(pages.file(), "half a fi").unwrap();
        let (page, _) = open(mtm, pages.page("<script>localStorage.setItem('n', 'new')</script>"));
        wait("it says so", || {
            page.keep();
            spin(0.02);
            page.keeping() == Keeping::No
        });
        drop(page);
        spin(0.3);
        assert_eq!(text(&pages.file()), "half a fi");
        println!("ok: what is typed comes back");
    }

    fn a_question_goes_out_and_its_answer_back_as_data(mtm: MainThreadMarker) {
        let pages = Pages::new("asks");
        let html = r#"<script>(async () => {
            const say = (k, v) => localStorage.setItem(k, v);
            say('other', String(await window.claude.use('db')));
            const sample = await window.claude.use('sample');
            const ask = async (k, q) => { try { say(k, (await sample.json(q, { modelTier: 'default', cache: false })).have); } catch (e) { say(k, 'code ' + e.code); } };
            await ask('one', 'first "question"'); await ask('two', 'second'); await ask('three', { not: 'text' }); await ask('four', 'dropped');
        })()</script>"#;
        let (page, asked) = open(mtm, pages.page(html));
        let next = || {
            wait("a question", || !asked.borrow().is_empty());
            asked.borrow_mut().remove(0)
        };
        let q = next();
        assert_eq!(q.prompt, "first \"question\"");
        q.answer(Ok(serde_json::json!({ "have": "'); evil(\u{2028}</script>" })));
        let q = next();
        assert_eq!(q.prompt, "second");
        q.answer(Err(Refusal::NotGranted));
        let q = next();
        assert_eq!(q.prompt, "dropped", "what isn't text never gets this far");
        drop(q);
        wait("the answers", || {
            page.keep();
            spin(0.02);
            text(&pages.file()).contains("four")
        });
        let all: std::collections::HashMap<String, String> = serde_json::from_str::<Vec<(String, String)>>(&text(&pages.file())).unwrap().into_iter().collect();
        for (k, v) in [("other", "null"), ("one", "'); evil(\u{2028}</script>"), ("two", "code not_granted"), ("three", "code invalid_request"), ("four", "code upstream_error")] {
            assert_eq!(all[k], v, "{k}");
        }
        println!("ok: a question goes out and its answer back as data");
    }

    /// Pressed with the mouse, a link opens in the browser as it was then;
    /// one the page follows or rewrites itself doesn't.
    fn only_a_link_that_was_pressed_leaves(mtm: MainThreadMarker) {
        let pages = Pages::new("links");
        let html = "<body style='margin:0'><a id=a href='https://example.invalid/as-shown' style='display:block;height:100px'>a</a>\
            <a id=b href='https://example.invalid/plain' style='display:block;height:100px'>b</a><a id=c href='https://example.invalid/own'>c</a>\
            <script>a.onclick = () => { a.href = 'https://example.invalid/?words'; }; b.onclick = () => { c.click(); localStorage.setItem('b', 1); }</script>";
        let opened = Rc::new(RefCell::new(Vec::new()));
        let o = opened.clone();
        let page = Page::with_ways_out(mtm, pages.page(html), |_| (), 1, move |u| o.borrow_mut().push(u.absoluteString().unwrap().to_string())).unwrap();
        let window = window_with(&page, mtm);
        // SAFETY: the page's view, alive as long as `page`.
        let view: &NSView = unsafe { page.view().cast().as_ref() };
        let press = |from_top: f64| press_at(view, &window, from_top);
        wait("the page", || {
            page.keep();
            spin(0.02);
            page.keeping() == Keeping::Yes
        });
        wait("the click", || {
            press(150.);
            page.keep();
            spin(0.05);
            text(&pages.file()).contains("[\"b\"")
        });
        spin(0.3);
        assert!(!opened.borrow().is_empty() && opened.borrow().iter().all(|u| u == "https://example.invalid/plain"), "{:?}", opened.borrow());
        opened.borrow_mut().clear();
        press(50.);
        spin(0.5);
        assert!(opened.borrow().is_empty(), "rewritten as it was pressed: {:?}", opened.borrow());
        println!("ok: only a link that was pressed leaves");
    }

    /// The question over the page: the keys a person may be typing in it
    /// never say yes.
    fn a_key_never_says_yes(mtm: MainThreadMarker) {
        let pages = Pages::new("sheet");
        let (page, _) = open(mtm, pages.page("x"));
        let window = window_with(&page, mtm);
        let said = Rc::new(RefCell::new(None));
        let s = said.clone();
        page.confirm("Made up?", "x", "No", "Yes", move |yes| *s.borrow_mut() = Some(yes));
        wait("the sheet", || window.attachedSheet().is_some());
        spin(0.3);
        let sheet = window.attachedSheet().unwrap();
        // Return's button, and Space's.
        assert_eq!(sheet.defaultButtonCell().unwrap().title().to_string(), "No");
        let first = sheet.initialFirstResponder().unwrap().downcast::<NSButton>().unwrap();
        assert_eq!(first.title().to_string(), "No");
        drop(page);
        spin(0.3);
        assert!(window.attachedSheet().is_none() && *said.borrow() != Some(true), "it goes with the page");
        println!("ok: a key never says yes");
    }

    fn press_at(view: &NSView, window: &NSWindow, from_top: f64) {
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let at = NSPoint::new(20., 760. - from_top);
            let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(kind, at, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 0, 1, 1.).unwrap();
            if kind == NSEventType::LeftMouseDown { view.mouseDown(&e) } else { view.mouseUp(&e) }
            spin(0.05);
        }
    }

    /// A page the assistant made shows a link's whole address, and nothing
    /// opens before a yes.
    fn a_made_page_asks_before_a_link(mtm: MainThreadMarker) {
        let pages = Pages::new("made-link");
        let html = "<!DOCTYPE html><body style='margin:0'><a href='https://example.invalid/?q=words' style='display:block;height:100px'>a</a></html>";
        let (link, _) = Saved::make(&pages.0, "a", html, "0123456789abcdef").unwrap();
        let opened = Rc::new(RefCell::new(0));
        let o = opened.clone();
        let page = Page::with_ways_out(mtm, Saved::find(&pages.0, &link).unwrap(), |_| (), 1, move |_| *o.borrow_mut() += 1).unwrap();
        let window = window_with(&page, mtm);
        // SAFETY: the page's view, alive as long as `page`.
        let view: &NSView = unsafe { page.view().cast().as_ref() };
        for (yes, opens) in [(false, 0), (true, 1)] {
            wait("the question", || {
                press_at(view, &window, 50.);
                window.attachedSheet().is_some()
            });
            spin(0.3);
            assert_eq!(*opened.borrow(), 0, "before an answer");
            let sheet = window.attachedSheet().unwrap();
            assert_eq!(sheet.defaultButtonCell().unwrap().title().to_string(), "Don\u{2019}t Open");
            window.endSheet_returnCode(&sheet, if yes { NSAlertSecondButtonReturn } else { NSAlertFirstButtonReturn });
            spin(0.3);
            assert_eq!(*opened.borrow(), opens);
        }
        println!("ok: a made page asks before a link");
    }

    fn window_with(page: &Page, mtm: MainThreadMarker) -> Retained<NSWindow> {
        let size = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1100., 760.));
        let window = unsafe { NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), size, NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false) };
        unsafe { window.setReleasedWhenClosed(false) };
        // SAFETY: the page's view, alive as long as `page`.
        window.contentView().unwrap().addSubview(unsafe { page.view().cast().as_ref() });
        window
    }

    pub fn main() {
        let mtm = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        what_is_typed_comes_back(mtm);
        the_last_words_are_said_to_be_kept(mtm);
        a_question_goes_out_and_its_answer_back_as_data(mtm);
        only_a_link_that_was_pressed_leaves(mtm);
        a_made_page_asks_before_a_link(mtm);
        a_key_never_says_yes(mtm);
        an_old_page_has_our_fonts(mtm);
        it_reaches_nothing(mtm);
        what_is_left_goes_nowhere(mtm);
    }
}
