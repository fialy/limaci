use super::*;
use learning_skills_core::format::markdown::from_markdown;

fn end(text: &str) -> End {
    end_of(text, &from_markdown(text))
}

/// At every point of a reply being written: an ```svg block is open from
/// its opening fence until its closing one, whatever holds it.
#[test]
fn an_svg_block_is_open_until_its_closing_fence() {
    let svg = "<svg viewBox=\"0 0 3 1\">\n\n  <path d=\"M0 0\"/>\n</svg>";
    for (before, indent, open, close) in [("Here:\n\n", "", "```svg", "```"), ("", "", "~~~SVG", "~~~"), ("", "", "````svg", "````"), ("- one\n", "  ", "```svg", "```")] {
        let body: String = svg.lines().map(|l| format!("{indent}{l}\n")).collect();
        let whole = format!("{before}{indent}{open}\n{body}{indent}{close}");
        let first = before.len() + indent.len() + open.len();
        for i in first..whole.len() - close.len() {
            let t = whole[..i].trim_end();
            if t.len() < first || t.ends_with('>') && !t.ends_with("\">") && !t.ends_with("/>") && !t.ends_with("svg>") {
                continue;
            }
            assert!(matches!(end(t), End::InSvg(_)), "{t:?}: {:?}", end(t));
        }
        assert_eq!(end(&whole), End::AfterFence, "{whole:?}");
        assert_eq!(end(&format!("{whole}\n\nMore")), End::Text);
    }
}

#[test]
fn a_fence_half_written_is_told_apart() {
    for half in ["```", "```s", "```sv", "~~~"] {
        assert_eq!(end(&format!("Look:\n\n{half}")), End::HalfFence(7), "{half}");
    }
    assert_eq!(end("Look:\n\n```rust"), End::Text);
    assert_eq!(end("```rust\nlet a = 1;"), End::Text);
    assert_eq!(end("```rust\nlet a = 1;\n```"), End::AfterFence);
    assert_eq!(end("```svg\n```"), End::AfterFence);
    assert!(matches!(end("```rust\na\n```\n\n```"), End::HalfFence(_)));
    assert_eq!(end("Just words"), End::Text);
    assert_eq!(end(""), End::Text);
}

#[test]
fn the_shape_is_known_once_its_tag_is_whole() {
    assert_eq!(shape_of(r#"<svg xmlns="x" viewBox="0 0 300 100""#), None);
    assert_eq!(shape_of(r#"<svg xmlns="x" viewBox="0 0 300 100">"#), Some((300., 100.)));
    assert_eq!(shape_of("<?xml version='1.0'?><svg viewBox='0,0, 30 , 10' data-a='>'><g/>"), Some((30., 10.)));
    assert_eq!(shape_of(r#"<svg width="40px" height="20" viewBox="0 0 300 100">"#), Some((40., 20.)));
    assert_eq!(shape_of(r#"<svg width="100%" height="50%" viewBox="0 0 300 100">"#), Some((300., 50.)));
    for odd in [r#"<svg>"#, r#"<svg viewBox="0 0 a 1">"#, r#"<svg viewBox="0 0 -3 1">"#, r#"<svg width="3em" height="2em">"#, "<svg viewBox=0>", "none"] {
        assert_eq!(shape_of(odd), None, "{odd}");
    }
}

/// Only `currentColor`, none and transparent: a line drawing, and the
/// colour goes in its outer tag.
#[test]
fn a_drawing_in_the_texts_colour_only_is_told_apart() {
    let svg = |inside: &str| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9">{inside}</svg>"#);
    let lines = [
        r#"<path d="M0 0h9" fill="none" stroke="currentColor"/>"#,
        r#"<g fill="none" stroke="currentColor"><rect width="3" height="3"/><g><circle r="2"/></g></g><text fill="currentColor">a</text>"#,
        r#"<line x2="4" stroke="currentColor"/>"#,
        r#"<path d="M0 0h9" style="fill:none; stroke : currentColor;stroke-width:2"/>"#,
        r##"<defs><marker id="m"><path d="M0 0" fill="currentColor"/></marker></defs><line x2="4" stroke="currentColor" marker-end="url(#m)"/>"##,
        r#"<!-- c --><title>red</title><text fill="currentColor"><tspan>x</tspan></text>"#,
    ];
    for l in lines {
        let s = svg(l);
        let at = line_only(&s).unwrap_or_else(|| panic!("{l}"));
        assert!(with_ink(&s, at, "dbe0e9").starts_with("<svg color=\"#dbe0e9\" xmlns="), "{l}");
        assert!(usvg::roxmltree::Document::parse(&with_ink(&s, at, "dbe0e9")).is_ok());
    }
    let own = [
        r#"<path d="M0 0h9"/><path d="M0 0" fill="none" stroke="currentColor"/>"#,
        r#"<path d="M0 0h9" fill="none" stroke="black"/>"#,
        r##"<g color="#f00"><path d="M0 0h9" fill="none" stroke="currentColor"/></g>"##,
        r#"<path d="M0 0h9" fill="none"/>"#,
        r#"<style>path{fill:red}</style><path d="M0 0" fill="currentColor"/>"#,
        r#"<path style="fill:none;stroke:red" stroke="currentColor"/>"#,
        r#"<path style="fill:url(#a);stroke:currentColor"/>"#,
        r#"<path fill="none" stroke="currentColor" filter="url(#f)"/>"#,
        r#"<image href="a.png"/><path fill="none" stroke="currentColor"/>"#,
        r#"<use href="http://x/y#a" fill="none" stroke="currentColor"/>"#,
        r#"<foreignObject/><path fill="none" stroke="currentColor"/>"#,
        r#"<path fill="none" stroke="currentColor"><animate/></path>"#,
        r#"<path fill="none" stroke="currentColor" onclick="x()"/>"#,
        r#"<text>black</text><path fill="none" stroke="currentColor"/>"#,
        "",
    ];
    for o in own {
        assert_eq!(line_only(&svg(o)), None, "{o}");
    }
    assert_eq!(line_only("<!DOCTYPE svg [<!ENTITY a \"b\">]><svg><path fill=\"none\" stroke=\"currentColor\"/></svg>"), None);
    assert_eq!(line_only("not xml"), None);
    // Very deep: still quick, and no overflow of ours.
    let deep = svg(&format!("{}{}", r#"<g fill="none" stroke="currentColor">"#.repeat(900), "</g>".repeat(900)));
    assert!(line_only(&deep).is_some());
}

/// An answer can't make a box a kilometre tall.
#[test]
fn a_strip_has_no_shape() {
    assert_eq!(shape_of(r#"<svg viewBox="0 0 1 1e9">"#), None);
    assert_eq!(shape_of(r#"<svg viewBox="0 0 100 400">"#), Some((100., 400.)));
}
