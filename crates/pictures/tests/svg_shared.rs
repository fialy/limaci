//! `svg::check_shared`: what a drawing in a pack may hold (an allow-list:
//! the drawing elements and their attributes, nothing else). Pictures and
//! sync keep `check`, which takes all of these.

use learning_skills_pictures::svg::{check, check_shared};

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;

fn svg(inner: &str) -> Vec<u8> {
    format!(r#"<svg {NS} viewBox="0 0 100 100">{inner}</svg>"#).into_bytes()
}

/// Refused by the shared check, still taken as a picture.
#[track_caller]
fn refused(why: &str, bytes: &[u8]) {
    assert!(check(bytes).is_ok(), "{why}: `check` should still take it (pictures and sync)");
    assert!(check_shared(bytes).is_err(), "{why}: taken in a pack:\n{}", String::from_utf8_lossy(bytes));
}

#[test]
fn scripts_handlers_and_foreign_content_are_refused() {
    refused("script", &svg("<script>alert(1)</script>"));
    refused("script in CDATA", &svg("<script><![CDATA[alert(1)]]></script>"));
    refused("onload on the root", br#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>"#);
    refused("onclick on a shape", &svg(r#"<rect width="10" height="10" onclick="alert(1)"/>"#));
    refused("foreignObject", &svg(r#"<foreignObject width="10" height="10"><div xmlns="http://www.w3.org/1999/xhtml">hi</div></foreignObject>"#));
    refused("an XHTML script outside foreignObject", &svg(r#"<h:script xmlns:h="http://www.w3.org/1999/xhtml">alert(1)</h:script>"#));
    refused("iframe", &svg(r#"<h:iframe xmlns:h="http://www.w3.org/1999/xhtml" src="https://example.org"/>"#));
    refused("a link", &svg(r##"<a href="https://example.org"><rect width="10" height="10"/></a>"##));
    refused("an image", &svg(r#"<image href="https://example.org/x.png" width="10" height="10"/>"#));
    refused("a stylesheet instruction", format!(r#"<?xml-stylesheet href="https://example.org/x.css"?><svg {NS}/>"#).as_bytes());
}

#[test]
fn animation_that_could_set_a_link_or_handler_is_refused() {
    refused("animate href", &svg(r##"<a><animate attributeName="href" to="javascript:alert(1)"/><rect width="9" height="9"/></a>"##));
    refused("set href on use", &svg(r##"<use href="#r"><set attributeName="href" to="https://example.org/x.svg#a"/></use><rect id="r" width="9" height="9"/>"##));
    refused("set onclick", &svg(r#"<rect width="9" height="9"><set attributeName="onclick" to="alert(1)"/></rect>"#));
    refused("animateTransform", &svg(r#"<rect width="9" height="9"><animateTransform attributeName="transform" type="rotate" to="90"/></rect>"#));
}

#[test]
fn use_and_links_only_point_inside_the_file() {
    refused("use another file", &svg(r##"<use href="other.svg#a"/>"##));
    refused("use the web", &svg(r##"<use xlink:href="https://example.org/x.svg#a"/>"##));
    refused("use a data URI", &svg(r#"<use href="data:image/svg+xml;base64,PHN2Zy8+"/>"#));
    refused("an entity-encoded javascript: link", &svg(r##"<linearGradient id="g" xlink:href="&#x6A;avascript:alert(1)"/>"##));
    refused("a numeric-entity javascript: link", &svg(r##"<use href="&#106;&#97;vascript:alert(1)"/>"##));
    refused("xml:base", &svg(r##"<g xml:base="https://example.org/"><use href="#a"/></g>"##));
}

#[test]
fn names_are_matched_exactly_case_and_namespace_too() {
    refused("Script", &svg("<Script>alert(1)</Script>"));
    refused("SCRIPT", &svg("<SCRIPT>alert(1)</SCRIPT>"));
    refused("onLoad", br#"<svg xmlns="http://www.w3.org/2000/svg" onLoad="alert(1)"/>"#);
    refused("ONCLICK", &svg(r#"<rect width="9" height="9" ONCLICK="alert(1)"/>"#));
    refused("svg:script, prefixed", &svg(r#"<s:script xmlns:s="http://www.w3.org/2000/svg">alert(1)</s:script>"#));
    refused("foreignobject, lower case", &svg(r#"<foreignobject width="9" height="9"/>"#));
    refused("an element from an unknown namespace", &svg(r#"<x:thing xmlns:x="urn:x"/>"#));
    refused("an attribute from an unknown namespace", &svg(r#"<rect xmlns:x="urn:x" x:onload="alert(1)" width="9" height="9"/>"#));
}

#[test]
fn styles_load_nothing_from_outside() {
    refused("url() in a style element", &svg(r#"<style>rect { fill: url(https://example.org/x.svg#p) }</style>"#));
    refused("@import", &svg(r#"<style>@import url(https://example.org/x.css);</style>"#));
    refused("@font-face", &svg(r#"<style>@font-face { font-family: x; src: url(https://example.org/x.woff) }</style>"#));
    refused("a CSS escape in url", &svg(r#"<style>rect { fill: u\72l(https://example.org/x) }</style>"#));
    // Harmless as it reads, but no escape is taken: what it turns into
    // is never checked.
    refused("an escape in a plain colour", &svg(r#"<rect width="9" height="9" style="fill: r\65 d"/>"#));
    refused("an escaped property", &svg(r#"<style>rect { b\61ckground: red }</style>"#));
    refused("a comment inside url", &svg(r#"<style>rect { mask: url/**/(https://example.org/m) }</style>"#));
    refused("image-set", &svg(r#"<style>rect { mask: image-set("https://example.org/m.png" 1x) }</style>"#));
    refused("an unknown property", &svg(r#"<style>rect { behavior: url(#x) }</style>"#));
    refused("url() in a style attribute", &svg(r#"<rect width="9" height="9" style="fill:url(https://example.org/x#p)"/>"#));
    refused("an escape in a style attribute", &svg(r#"<rect width="9" height="9" style="fill:u\rl(//example.org/x)"/>"#));
    refused("url() in a fill attribute", &svg(r#"<rect width="9" height="9" fill="url(https://example.org/x.svg#p)"/>"#));
    refused("a comment's marks between quotes", &svg(r#"<style>a{font-family:"/*";fill:url(https://example.org/x);stroke:"*/"}</style>"#));
    refused("the same after other quotes", &svg(r#"<style>a{font-family:'"' "/*";fill:url(https://example.org/x);stroke:"*/"}</style>"#));
    refused("the same in a style attribute", &svg(r#"<rect width="9" height="9" style="font-family:'/*';fill:url(https://example.org/x);stroke:'*/'"/>"#));
    refused("a comment's marks in an address", &svg(r#"<style>a{mask:url(/*);fill:url(https://example.org/x);stroke:url(*/#a)}</style>"#));
    refused("quotes a line's end closes", &svg("<style>a{font-family:\"x\n;stroke:\"/*\";fill:url(https://example.org/x);stroke:\"*/}</style>"));
    refused("a lone quote in an address", &svg(r##"<style>a{mask:url(#a");stroke:")/*";fill:url(https://example.org/x);stroke:"*/}</style>"##));
    refused("the same in a style attribute", &svg(r##"<rect width="9" height="9" style='mask:url(#a");stroke:")/*";fill:url(https://example.org/x);stroke:"*/'/>"##));
    refused("quotes left open for the next part", &svg(r#"<style>a{font-family:"}<!-- -->b{font-family:a/*";fill:url(https://example.org/x);stroke:"*/}</style>"#));
    refused("an unclosed comment", &svg(r#"<style>rect { fill: red } /* </style>"#));
    refused("an entity-encoded url in a style", &svg(r#"<style>rect { fill: &#117;rl(https://example.org/x) }</style>"#));
}

/// What would read as markup once the drawing is put inside a web page
/// (an HTML parser, not XML, reading it).
#[test]
fn nothing_breaks_out_when_put_inside_a_web_page() {
    refused("a handler on an editor's element", &svg(r#"<sodipodi:namedview xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" onclick="alert(1)"/>"#));
    refused("a handler in upper case on an editor's element", &svg(r#"<inkscape:page xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" OnMouseOver="alert(1)"/>"#));
    refused("an outside style on an editor's element", &svg(r#"<sodipodi:namedview xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" style="fill:url(https://example.org/x)"/>"#));
    refused("markup in a title, as CDATA", &svg("<title><![CDATA[><img src=x onerror=alert(1)>]]></title>"));
    refused("markup in a title, escaped", &svg("<title>&lt;img src=x onerror=alert(1)&gt;</title>"));
    refused("a comment HTML ends early", &svg("<!--><img src=x onerror=alert(1)>-->"));
}

/// An editor's namespace made the default: to XML these are Inkscape's
/// own elements, but a web page's HTML parser ignores `xmlns`, and they
/// become a live `<script>`, `<style>`, `<a>` and `<foreignObject>`.
/// Only a prefixed editor element is taken, and no default namespace but
/// SVG's.
#[test]
fn an_editors_namespace_as_the_default_hides_nothing() {
    const INK: &str = "http://www.inkscape.org/namespaces/inkscape";
    for (why, inner) in [
        ("a script", "<script>alert(1)</script>"),
        ("a style", "<style>@import url(//example.org/x.css)</style>"),
        ("a link", r#"<a href="https://example.org"><rect width="9" height="9"/></a>"#),
        ("foreignObject", r#"<foreignObject width="9" height="9"/>"#),
        ("nothing at all", "<namedview/>"),
    ] {
        refused(&format!("{why} under a default editor namespace"), &svg(&format!(r#"<g><x xmlns="{INK}">{inner}</x></g>"#)));
    }
    for (why, own) in [
        ("a script", format!(r#"<script xmlns="{INK}">alert(1)</script>"#)),
        ("a style", format!(r#"<style xmlns="{INK}">@import url(//example.org/x.css)</style>"#)),
        ("foreignObject", format!(r#"<foreignObject xmlns="{INK}" width="9" height="9"/>"#)),
    ] {
        refused(&format!("{why} with its own default editor namespace"), &svg(&own));
    }
    refused("RDF as the default", &svg(r#"<metadata><RDF xmlns="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><script>alert(1)</script></RDF></metadata>"#));
    // Written with their prefixes, as editors write them: taken.
    check_shared(&svg(r#"<metadata xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cc="http://creativecommons.org/ns#" xmlns:dc="http://purl.org/dc/elements/1.1/"><rdf:RDF><cc:Work rdf:about=""><dc:title>Shapes</dc:title></cc:Work></rdf:RDF></metadata>"#)).unwrap();
}

#[test]
fn local_references_and_plain_styles_are_taken() {
    let ok = svg(r##"<defs><linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="rgb(0, 0, 255)"/></linearGradient>
        <clipPath id="c"><circle cx="50" cy="50" r="40"/></clipPath><symbol id="s" viewBox="0 0 10 10"><path d="M0 0L10 10"/></symbol></defs>
        <style>.a { fill: url(#g); stroke: #000; stroke-width: 2 } /* a comment */ #b, .c > rect { opacity: .5 }</style>
        <g class="a" clip-path="url(#c)" transform="translate(5 5) rotate(10)"><rect id="b" width="80" height="80" style="fill: url('#g'); stroke-dasharray: 2 3"/></g>
        <use href="#s" x="10" y="10" width="20" height="20"/><use xlink:href="#s" x="40" y="40" width="20" height="20"/>
        <text x="10" y="90" font-family="Helvetica, sans-serif" font-size="8">Hi <tspan font-weight="bold">there</tspan></text><title>Shapes</title><desc>Two shapes</desc>"##);
    check_shared(&ok).unwrap();
    // A comment, even one with a function's look, is no style.
    check_shared(&svg(r#"<rect width="9" height="9" style="fill: red /* was rgb(1, 2) (old); */; stroke: none"/>"#)).unwrap();
}

/// As Inkscape saves a drawing ("Inkscape SVG"): its own namespaces,
/// metadata, a page view and long style attributes.
#[test]
fn a_drawing_saved_by_inkscape_is_taken() {
    let inkscape = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) -->
<svg width="210mm" height="297mm" viewBox="0 0 210 297" version="1.1" id="svg5"
   inkscape:version="1.3 (0e150ed6c4, 2023-07-21)" sodipodi:docname="shapes.svg"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns:xlink="http://www.w3.org/1999/xlink"
   xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg"
   xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cc="http://creativecommons.org/ns#" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <sodipodi:namedview id="namedview7" pagecolor="#ffffff" bordercolor="#000000" borderopacity="0.25" inkscape:showpageshadow="2"
     inkscape:pageopacity="0.0" inkscape:document-units="mm" inkscape:zoom="0.7" inkscape:current-layer="layer1">
    <inkscape:page x="0" y="0" width="210" height="297" id="page1" />
  </sodipodi:namedview>
  <defs id="defs2">
    <linearGradient inkscape:collect="always" id="linearGradient1"><stop style="stop-color:#ff0000;stop-opacity:1;" offset="0" id="stop1" /><stop style="stop-color:#ff0000;stop-opacity:0;" offset="1" id="stop2" /></linearGradient>
    <linearGradient inkscape:collect="always" xlink:href="#linearGradient1" id="linearGradient3" x1="20" y1="40" x2="120" y2="40" gradientUnits="userSpaceOnUse" />
  </defs>
  <metadata id="metadata1"><rdf:RDF><cc:Work rdf:about=""><dc:format>image/svg+xml</dc:format><dc:title>Shapes</dc:title></cc:Work></rdf:RDF></metadata>
  <g inkscape:label="Layer 1" inkscape:groupmode="layer" id="layer1">
    <rect style="fill:url(#linearGradient3);fill-opacity:1;stroke:#000000;stroke-width:0.264583;stroke-linecap:round;stroke-linejoin:round;stroke-dasharray:none;paint-order:stroke fill markers" id="rect1" width="100" height="50" x="20" y="15" ry="5" />
    <path style="fill:none;stroke:#0000ff;stroke-width:1.5;-inkscape-stroke:none" d="m 30,120 c 20,-30 60,30 80,0" id="path1" sodipodi:nodetypes="cc" />
    <text xml:space="preserve" style="font-style:normal;font-weight:bold;font-size:10.5833px;line-height:1.25;font-family:sans-serif;-inkscape-font-specification:'sans-serif Bold';letter-spacing:0px;word-spacing:0px;fill:#000000;stroke-width:0.264583" x="30" y="160" id="text1"><tspan sodipodi:role="line" id="tspan1" x="30" y="160">Shapes</tspan></text>
  </g>
</svg>"##;
    check_shared(inkscape.as_bytes()).unwrap();
}

/// As Illustrator exports one ("SVG 1.1", styling as internal CSS).
#[test]
fn a_drawing_exported_by_illustrator_is_taken() {
    let illustrator = r##"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator: Adobe Illustrator 27.0.0, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->
<svg version="1.1" id="Layer_1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" x="0px" y="0px"
	 viewBox="0 0 200 100" style="enable-background:new 0 0 200 100;" xml:space="preserve">
<style type="text/css">
	.st0{fill:#E30613;}
	.st1{fill:none;stroke:#1D1D1B;stroke-width:2;stroke-miterlimit:10;}
	.st2{font-family:'Helvetica';}
	.st3{font-size:12px;}
</style>
<g id="shapes" data-name="shapes">
	<rect x="10" y="10" class="st0" width="60" height="40"/>
	<circle class="st1" cx="120" cy="30" r="20"/>
	<polygon class="st0" points="160,50 180,10 195,50 "/>
</g>
<text transform="matrix(1 0 0 1 10 80)" class="st2 st3">Shapes</text>
</svg>"##;
    check_shared(illustrator.as_bytes()).unwrap();
}

#[test]
fn a_gzipped_drawing_is_checked_inside() {
    use std::io::Write as _;
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&svg("<script>alert(1)</script>")).unwrap();
    refused("a script, gzipped", &z.finish().unwrap());
}

const INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";

/// `start`, then a plain drawing.
fn after(start: &str) -> Vec<u8> {
    format!(r#"{start}<svg {NS} viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#).into_bytes()
}

/// What stands before the drawing isn't in the tree the check walks, and a
/// web page's HTML parser ends a DOCTYPE or an XML line at its first `>`:
/// what follows is markup there.
#[test]
fn nothing_hides_before_the_drawing() {
    refused("markup in an entity nothing uses", &after(r#"<!DOCTYPE svg [<!ENTITY x "><script>alert(1)</script>">]>"#));
    refused("markup in an Illustrator-like entity", &after(r#"<!DOCTYPE svg [<!ENTITY ns_x "http://a.b/><script>alert(1)</script>">]>"#));
    refused("markup in single quotes", &after(r#"<!DOCTYPE svg [<!ENTITY ns_x 'http://a.b/><script>alert(1)</script>'>]>"#));
    refused("markup in a comment there", &after("<!DOCTYPE svg [<!-- ><script>alert(1)</script> -->]>"));
    refused("markup in an instruction there", &after("<!DOCTYPE svg [<?x ><script>alert(1)</script> ?>]>"));
    refused("markup in the public name", &after(r#"<!DOCTYPE svg PUBLIC "><script>alert(1)</script>" "x">"#));
    refused("markup in the address, single quotes", &after("<!DOCTYPE svg SYSTEM '><script>alert(1)</script>'>"));
    refused("a bracket in the address", &after(r#"<!DOCTYPE svg SYSTEM "[" [<!ENTITY x "><script>alert(1)</script>">]>"#));
    refused("markup in the XML line", &after(r#"<?xml version="1.0" encoding=">x"?>"#));
    refused("an attribute given to every drawing", &after(r#"<!DOCTYPE svg [<!ATTLIST svg onload CDATA "alert(1)">]>"#));
    refused("a file from outside", &after(r#"<!DOCTYPE svg [<!ENTITY % x SYSTEM "https://example.org/x.dtd">]>"#));
    // After a comment too.
    refused("markup in an entity, after a comment", &after("<!-- Made by hand -->\n<!DOCTYPE svg [<!ENTITY x \"><script>alert(1)</script>\">]>"));
}

/// An entity's name is what HTML reads: `&lpar;` is `(` there, whatever
/// the file says it is, and one HTML doesn't know stays as it's written.
#[test]
fn an_entity_reads_the_same_everywhere() {
    let with = |entities: &str, inner: &str| format!(r#"<!DOCTYPE svg [{entities}]><svg {NS} viewBox="0 0 10 10">{inner}</svg>"#).into_bytes();
    refused("HTML's own names given other meanings", &with(r#"<!ENTITY lpar "a"><!ENTITY rpar "b"><!ENTITY colon "c"><!ENTITY sol "d">"#, r#"<rect width="5" height="5" fill="url&lpar;https&colon;&sol;&sol;example.org&rpar;"/>"#));
    refused("an entity in a style", &with(r#"<!ENTITY ns_x "http://a/">"#, r#"<style>a{fill:&ns_x;*} b{fill:url(https://example.org/x)} /**/ }</style>"#));
    refused("an entity as part of an address", &with(r#"<!ENTITY ns_x "http://a/">"#, r#"<g xmlns:a="&ns_x;b"/>"#));
}

/// An HTML parser goes by the prefix: `xlink:href` is a link there, in
/// any case, whatever namespace the file gives `xlink`.
#[test]
fn a_prefix_is_what_it_says() {
    let bound = |prefix: &str, attribute: &str| {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:{prefix}="{INKSCAPE}" viewBox="0 0 10 10"><use {attribute}="https://example.org/x.svg#a"/></svg>"##).into_bytes()
    };
    refused("xlink as Inkscape's", &bound("xlink", "xlink:href"));
    refused("XLINK as Inkscape's", &bound("XLINK", "XLINK:HREF"));
    refused("bound further in", &svg(&format!(r##"<g xmlns:xLink="{INKSCAPE}"><use xLink:href="https://example.org/x.svg#a"/></g>"##)));
}

/// On an editor's own element, a name counts in any case, and a link or a
/// styling address points inside the file or nowhere.
#[test]
fn an_editors_element_links_nowhere() {
    let page = |attribute: &str| svg(&format!(r#"<inkscape:page xmlns:inkscape="{INKSCAPE}" {attribute}/>"#));
    refused("a style in upper case", &page(r#"STYLE="fill:url(https://example.org/x)""#));
    refused("a fill from outside", &page(r#"fill="url(https://example.org/x)""#));
    refused("a mask from outside, in upper case", &page(r#"MASK="url(https://example.org/x)""#));
    refused("href", &page(r#"href="https://example.org/""#));
    refused("xlink:href", &page(r#"xlink:href="https://example.org/""#));
    refused("src", &page(r#"src="https://example.org/x.png""#));
    // As Inkscape writes them.
    check_shared(&page(r##"x="0" width="210" id="page1" color="#3f3fff" opacity="0.15" xlink:href="#path1""##)).unwrap();
}

/// A title or a description holds words. In a web page what's in them is
/// HTML, and a `<style>` there reads `/&#42;` as it's written: no comment.
#[test]
fn a_title_and_a_description_hold_only_words() {
    let style = "<style>a{fill:red /&#42;} b{fill:url(https://example.org/x)} /&#42;&#42;/ }</style>";
    refused("a style in a description", &svg(&format!("<desc>{style}</desc>")));
    refused("a style in a title", &svg(&format!("<title>{style}</title>")));
    refused("a style deeper in a title", &svg(&format!("<title><g>{style}</g></title>")));
    check_shared(&svg("<title id=\"t\">Two &amp; three<!-- words --></title><desc>A drawing.</desc><g><title>Layer 1</title></g>")).unwrap();
}

/// As older Illustrators export: a DOCTYPE, with and without the names
/// they give the namespaces.
#[test]
fn illustrators_doctypes_are_taken() {
    let doctype = "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\"";
    let head = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<!-- Generator: Adobe Illustrator 15.0.0, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->\r\n";
    check_shared(&after(&format!("{head}{doctype}>\r\n"))).unwrap();
    let named = format!(
        "\u{feff}{head}{doctype} [\r\n\t<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\r\n\t<!ENTITY ns_xlink \"http://www.w3.org/1999/xlink\">\r\n\t<!ENTITY ns_extend \"http://ns.adobe.com/Extensibility/1.0/\">\r\n]>\r\n\
         <svg  version=\"1.1\" id=\"Layer_1\" xmlns=\"&ns_svg;\" xmlns:xlink=\"&ns_xlink;\" width=\"200\" height=\"100\" viewBox=\"0 0 200 100\"\r\n\t overflow=\"visible\" enable-background=\"new 0 0 200 100\" xml:space=\"preserve\">\
         <rect x=\"10\" y=\"10\" fill=\"#E30613\" width=\"60\" height=\"40\"/></svg>"
    );
    check_shared(named.as_bytes()).unwrap();
}
