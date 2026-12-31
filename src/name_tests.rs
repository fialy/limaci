//! The app's visible name is Limaci (owner, 2026-12-28; Robora before it,
//! learning-skills-app before that). An old name may stay only where users
//! don't see it; each kind is listed here, with why.

/// What may still say the old name.
const KEPT: &[(&str, &str)] = &[
    ("eprintln!(", "messages on stderr, for builders"),
    ("join(\"learning-skills-app\")", "the data folder, which stays (Application Support/learning-skills-app)"),
    ("Application Support/learning-skills-app", "the data folder, which stays"),
    ("\\\"learning-skills-app\\\": {{", "the MCP server's key in mcp.json: Claude Code's tool names start with it"),
    ("mcp__learning-skills-app__", "the MCP tool prefix, from that key"),
    ("OUR_SERVER: &str = \"learning-skills-app\"", "that key again, as Claude Code's init names the server (claude_health)"),
    ("--allowedTools=mcp__learning-skills-app\"", "an argument to Claude Code: all of that key's tools"),
    ("\"learning-skills-app: ", "a message on stderr, its text on its own line"),
    ("learning-skills-app.account", "the Keychain service, which stays"),
    ("learning-skills-app.hub-key", "the hub key's Keychain service (hub-tls.md §1), which stays like the account's"),
    ("learning-skills-app.openrouter", "the OpenRouter key's Keychain service, and a sandbox run's, like the account's"),
    ("learning-skills-app.sandbox", "the Keychain service of a test run"),
    ("target/debug/learning-skills-app", "the binary's file name, in a test"),
    ("target/quick/learning-skills-app", "the binary's file name, in a test"),
    ("target/release/learning-skills-app", "the binary's file name, in a test"),
    ("MacOS/learning-skills-app", "the binary's file name, in a test"),
    ("io.github.fialy.robora", "the old app's ID, which this one looks for at launch"),
    ("robora://", "the links' scheme, which stays: pack pages and pairing codes hold it"),
    ("robora-reply-svgs-", "the temporary folders of drawn replies: a copy finds its source by it"),
    ("Robora test copies", "the folder test copies keep their notes in"),
];

fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_visible_string_has_the_old_name() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut found = Vec::new();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        // Tests may name the old name to check it's gone; this file lists it.
        if name.ends_with("_tests.rs") || name == "tests.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for (i, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || !(["learning-skills-app", "Learning Skills", "Robora", "robora"].iter().any(|old| line.contains(old))) {
                continue;
            }
            if KEPT.iter().any(|(k, _)| line.contains(k)) {
                continue;
            }
            found.push(format!("{}:{}: {}", f.strip_prefix(&root).unwrap().display(), i + 1, t));
        }
    }
    assert!(found.is_empty(), "the old name, where users see it:\n{}", found.join("\n"));
}

/// What keeps its name when the app's visible name changes: his notes,
/// sign-in, permissions, pairing and links are found by these.
#[test]
fn the_new_name_changes_nothing_that_is_looked_up() {
    assert!(crate::persistence::real_app_dir().ends_with("learning-skills-app"));
    assert_eq!(crate::keychain::SERVICE, "learning-skills-app.account");
    assert_eq!(crate::keychain::OPENROUTER_SERVICE, "learning-skills-app.openrouter");
    assert_eq!(crate::hub_key::SERVICE, "learning-skills-app.hub-key");
    assert_eq!(crate::claude_health::OUR_SERVER, "learning-skills-app");
    assert_eq!(crate::APP_ID, "com.limaci.mac");
    assert_eq!(learning_skills_packs::APP_SCHEME, "robora");
    assert_eq!(learning_skills_net::SERVICE_TYPE, "_lskills._tcp.local.");
    let copies = crate::sandbox::copys_folder("x", std::path::Path::new("/nowhere/learning-skills-app")).unwrap();
    assert!(copies.ends_with("Robora test copies/x"), "{}", copies.display());
}

/// The iPhone knows a newer version's library by the store's words, both
/// built into one app: what it looks for is in what the store says.
/// (`ios/` isn't in the public repository.)
#[test]
fn the_iphone_looks_for_the_words_the_store_says() {
    let swift = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ios/LearningSkills/LearningSkillsApp.swift");
    let Ok(swift) = std::fs::read_to_string(swift) else { return };
    let looked_for = swift.split("error.contains(\"").nth(1).and_then(|s| s.split('"').next()).expect("LibraryError.isNewer");
    assert!(learning_skills_store::format::NEWER.contains(looked_for), "{looked_for}");
}

/// The Mac app's ID (owner, 2026-12-29): one name in the app and in every
/// script that writes an Info.plist, and the first one nowhere. It never
/// changes again (docs/parked/tasks/bundle-id.md).
#[test]
fn the_app_id_is_one_name_in_the_app_and_its_scripts() {
    const ID: &str = "com.limaci.mac";
    assert_eq!(crate::APP_ID, ID);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = |name: &str| std::fs::read_to_string(root.join("scripts").join(name)).unwrap();
    assert!(script("release.sh").contains(&format!("BUNDLE_ID=\"{ID}\"")), "release.sh");
    let id = format!("<key>CFBundleIdentifier</key><string>{ID}</string>");
    let url = format!("<key>CFBundleURLName</key><string>{ID}</string>");
    let bundle = script("bundle.sh");
    assert!(bundle.contains(&id) && bundle.contains(&url), "bundle.sh");
    // A test run and the build check's stub are never the real app.
    assert!(script("sandbox-run.sh").contains(&format!("<string>{ID}.sandbox</string>")), "sandbox-run.sh");
    assert!(script("test-sandbox-run.sh").contains(&format!("\"{ID}.sandbox\"")), "test-sandbox-run.sh");
    // The build check and its test aren't in the public repository, which
    // also leaves `docs/` and `CLAUDE.md` out: with all three gone there
    // is nothing to check. With any of them here, the script must be.
    if ["scripts/test-build-check.sh", "docs", "CLAUDE.md"].iter().any(|p| root.join(p).exists()) {
        assert!(script("test-build-check.sh").contains(&format!("<string>{ID}.build-check-test</string>")), "test-build-check.sh");
    }

    // In pieces, so this file doesn't hold what it looks for.
    let old = concat!("com.", "fia", "ly.");
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    files.extend(std::fs::read_dir(root.join("scripts")).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()));
    let left: Vec<_> = files.iter().filter(|f| std::fs::read_to_string(f).is_ok_and(|t| t.contains(old))).map(|f| f.display().to_string()).collect();
    assert!(left.is_empty(), "the old ID is still in:\n{}", left.join("\n"));
}
