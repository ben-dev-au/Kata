// SPDX-License-Identifier: AGPL-3.0-or-later
//! SVG pictures: what is drawn stays, and nothing that runs or loads does.

use std::fmt::Write as _;

use kata_core::svg::clean;

const NS: &str = "xmlns=\"http://www.w3.org/2000/svg\"";

/// `inside`, cleaned as the contents of a picture.
fn inside(inside: &str) -> String {
    let whole = cleaned(&format!("<svg {NS}>{inside}</svg>"));
    let open = format!("<svg {NS}>");
    whole.strip_prefix(&open).and_then(|w| w.strip_suffix("</svg>")).unwrap_or(&whole).to_string()
}

fn cleaned(svg: &str) -> String {
    let once = clean(svg.as_bytes()).unwrap_or_else(|| panic!("refused: {svg}"));
    assert_eq!(clean(&once).as_ref(), Some(&once), "cleaning again changes nothing");
    String::from_utf8(once).unwrap()
}

#[test]
fn a_plain_drawing_is_kept_whole() {
    let svg = format!(
        "<svg {NS} width=\"20\" height=\"10\" viewBox=\"0 0 20 10\"><title>A &amp; B</title>\
         <defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#fff\"/></linearGradient></defs>\
         <g transform=\"translate(1, 2) rotate(45)\"><path d=\"M0 0L5 5z\" fill=\"url(#g)\"/>\
         <text x=\"1\" y=\"2\" font-family=\"Arial, 'Open Sans'\">x &lt; <tspan dy=\"1\">y</tspan></text></g></svg>"
    );
    assert_eq!(cleaned(&svg), svg);
}

#[test]
fn nothing_that_runs_is_kept() {
    for gone in [
        "<script>alert(1)</script>",
        "<SCRIPT>alert(1)</SCRIPT>",
        "<script xlink:href=\"x.js\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"/>",
        "<foreignObject><body xmlns=\"http://www.w3.org/1999/xhtml\"><script>alert(1)</script>words</body></foreignObject>",
        "<h:script xmlns:h=\"http://www.w3.org/1999/xhtml\">alert(1)</h:script>",
        "<iframe src=\"x\"/>",
        "<handler>alert(1)</handler>",
        "<animate attributeName=\"href\" values=\"javascript:alert(1)\"/>",
        "<set attributeName=\"onload\" to=\"alert(1)\"/>",
        "<metadata>words</metadata>",
        "<!-- alert(1) --><?xml-stylesheet href=\"x.css\"?>",
    ] {
        assert_eq!(inside(gone), "", "{gone}");
    }
    assert_eq!(inside("<rect onload=\"alert(1)\" ONCLICK=\"x\" x=\"1\"/>"), "<rect x=\"1\"/>");
    assert_eq!(inside("<g><script>alert(1)</script><rect x=\"1\"/></g>"), "<g><rect x=\"1\"/></g>");
}

#[test]
fn nothing_from_elsewhere_is_loaded() {
    let link = "xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
    for from in [
        "https://e.com/a.svg#x",
        "//e.com/a",
        "a.svg#x",
        "javascript:alert(1)",
        " java\nscript:x",
        "data:text/html,x",
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/png;base64,\"x",
        "file:///etc/passwd",
        "#",
        "#a b",
    ] {
        let from = from.replace('"', "&quot;");
        assert_eq!(inside(&format!("<use href=\"{from}\"/>")), "<use/>", "{from}");
        assert_eq!(inside(&format!("<use {link} xlink:href=\"{from}\"/>")), "<use/>", "{from}");
        assert_eq!(inside(&format!("<image x=\"1\" href=\"{from}\"/>")), "", "{from}");
    }
    assert_eq!(inside("<feImage href=\"https://e.com/a.png\"/>"), "");
    for value in [
        "url(https://e.com/a.svg#x)",
        "URL(//e.com)",
        "url('a.svg#x')",
        "u\\72l(//e.com)",
        "url(#a) url(//e.com)",
        "image-set('//e.com' 1x)",
        "src('//e.com')",
        "image('//e.com')",
        "url/**/(//e.com)",
        "expression(alert(1))",
        "url(#a",
        "attr(x)",
        "red;x:url(//e.com)",
    ] {
        assert_eq!(inside(&format!("<rect fill=\"{value}\"/>")), "<rect/>", "{value}");
        let style = inside(&format!("<rect style=\"mask:{value};x:1\"/>"));
        assert!(!style.contains("e.com") && !style.contains("alert") && !style.contains('\\'), "{style}");
        let sheet = inside(&format!("<style>.a{{mask:{value};x:1}}</style>"));
        assert!(!sheet.contains("e.com") && !sheet.contains("alert") && !sheet.contains('\\'), "{sheet}");
    }
    // A link's address goes, and what it holds stays.
    assert_eq!(inside("<a href=\"https://e.com\"><rect x=\"1\"/></a>"), "<rect x=\"1\"/>");
}

#[test]
fn its_own_parts_and_photos_are_kept() {
    let link = "xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
    assert_eq!(
        inside(&format!("<g id=\"a\"/><use {link} xlink:href=\"#a\" href=\"#a\"/>")),
        "<g id=\"a\"/><use href=\"#a\"/>"
    );
    assert_eq!(
        inside("<image width=\"2\" href=\"data:image/png;base64,iVBO\n Rw==\"/>"),
        "<image width=\"2\" href=\"data:image/png;base64,iVBORw==\"/>"
    );
}

#[test]
fn a_style_sheet_keeps_its_plain_rules() {
    let sheet = "@import url(//e.com); @font-face{font-family:x;src:url(//e.com)}\n\
                 @media print{.a{fill:red}} /* a } note */ .a, g > .b { fill : #FFF ; behavior:url(#x); stroke:url( '#g' ) }\
                 .c{background:url(//e.com)} a[href]{fill:red} *{stroke-linejoin:round!important}";
    assert_eq!(
        inside(&format!("<style type=\"text/css\"><![CDATA[{sheet}]]></style><g id=\"g\" class=\"a b\"/>")),
        "<style>.a, g &gt; .b{fill:#FFF}*{stroke-linejoin:round!important}</style><g id=\"g\" class=\"a b\"/>"
    );
    // Only a rule whose elements can be told may name a part.
    assert_eq!(inside("<style>.a, #b{fill:url(\"#g\")}</style>"), "<style>.a, #b{fill:url(#g)}</style>");
    assert_eq!(
        inside("<rect style=\"FILL:red;onload:x;; stroke: blue\"/>"),
        "<rect style=\"fill:red;stroke:blue\"/>"
    );
}

#[test]
fn colours_a_picture_names_itself_are_kept() {
    let kept = "<g style=\"--ink:#123;fill:color(display-p3 1 0 0)\"><rect fill=\"var(--ink, red)\"/></g>";
    assert_eq!(inside(kept), kept);
    // One standing for a part would draw it uncounted.
    assert_eq!(inside("<g style=\"--a:url(#p);--b:url(//e.com)\"/>"), "<g/>");
}

#[test]
fn a_prefix_a_missing_namespace_and_odd_encodings_are_read() {
    let prefixed = "<?xml version=\"1.0\"?><!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\">\n\
                    <s:svg xmlns:s=\"http://www.w3.org/2000/svg\"><s:rect x=\"1\"/><rect x=\"2\"/></s:svg>";
    assert_eq!(cleaned(prefixed), format!("<svg {NS}><rect x=\"1\"/></svg>"));
    assert_eq!(cleaned("\u{feff}  <!-- made up --> <svg><rect/></svg>"), format!("<svg {NS}><rect/></svg>"));
    // `text` in another namespace is not a picture's.
    assert_eq!(
        cleaned(&format!("<svg {NS}><g xmlns=\"urn:x\"><rect/></g></svg>")),
        format!("<svg {NS}></svg>")
    );
}

#[test]
fn what_is_no_picture_is_refused() {
    let entity = format!("<!DOCTYPE svg [<!ENTITY a \"<script/>\">]><svg {NS}><text>&a;</text></svg>");
    assert_eq!(clean(entity.as_bytes()), None, "what one of its own stands for would be lost");
    for no in [
        "",
        "words",
        "<html><svg/></html>",
        "<svg",
        "<svg><g></svg>",
        "<svg xmlns=\"urn:x\"/>",
        "<x:svg/>",
        "&lt;svg/>",
    ] {
        assert_eq!(clean(no.as_bytes()), None, "{no}");
    }
    assert_eq!(clean(b"<svg>\xff</svg>"), None);
    // One XML can't hold, left out after the check, would join what it parts.
    assert_eq!(clean(b"<svg><rect fill=\"/\0* x\"/></svg>"), None);
    assert_eq!(inside("<rect x=\"1\" fill=\"/&#0;* x\" style=\"mask:/&#8;* x\"/>"), "<rect x=\"1\"/>");
    assert_eq!(inside("<rect x=1 onload=x/>"), "<rect/>");
    assert_eq!(
        inside("<g transform=\"translate (1) calc(1 + (2))\"/>"),
        "<g transform=\"translate (1) calc(1 + (2))\"/>"
    );
    let deep = format!("<svg>{}{}</svg>", "<g>".repeat(100_000), "</g>".repeat(100_000));
    assert_eq!(clean(deep.as_bytes()), None, "nested past what a page can draw");
}

/// `levels` parts, each drawing the one before ten times by `draws`.
fn bomb(levels: usize, draws: impl Fn(usize) -> String) -> String {
    let mut svg = String::from("<svg><g id=\"p0\"><rect/></g>");
    for i in 1..levels {
        let _ = write!(svg, "<g id=\"p{i}\">{}</g>", draws(i - 1).repeat(10));
    }
    svg + "</svg>"
}

#[test]
fn a_small_file_that_draws_without_end_is_refused() {
    let uses = |at: usize| format!("<use href=\"#p{at}\"/>");
    assert!(clean(bomb(4, uses).as_bytes()).is_some(), "a few of each is a pattern");
    assert_eq!(clean(bomb(12, uses).as_bytes()), None);
    assert_eq!(clean(bomb(12, |at| format!("<rect mask=\"url(#p{at})\"/>")).as_bytes()), None);
    assert_eq!(clean(bomb(12, |at| format!("<rect style=\"fill:url(#p{at})\"/>")).as_bytes()), None);
    let mut sheet = String::from("<svg><style>");
    for i in 0..12 {
        let _ = write!(sheet, ".c{i}{{mask:url(#p{i})}}");
    }
    let classes = bomb(12, |at| format!("<rect class=\"x c{at}\"/>"));
    assert_eq!(clean(classes.replacen("<svg>", &(sheet + "</style>"), 1).as_bytes()), None);
    assert_eq!(clean(b"<svg><g id=\"a\"><use href=\"#a\"/></g></svg>"), None, "drawn inside itself");
    // A rule for elements that can't be told from its selector names no part.
    for selector in [".a:first-child", "g .a", ".a.b", "*", ".a, :root"] {
        let svg = format!("<style>{selector}{{x:1;mask:url(#p)}}</style>");
        assert!(!inside(&svg).contains("url"), "{selector}");
    }
}

#[test]
fn a_large_or_hostile_file_is_read_in_step_with_its_size() {
    let started = std::time::Instant::now();
    let rects = format!("<svg>{}</svg>", "<rect x=\"1\" fill=\"url(#a)\"/>".repeat(100_000));
    assert!(clean(rects.as_bytes()).is_some());
    let attributes = (0..100_000).fold(String::new(), |mut all, i| {
        let _ = write!(all, " a{i}=\"\"");
        all
    });
    assert!(clean(format!("<svg{attributes}/>").as_bytes()).is_some());
    let bindings = (0..20_000).fold(String::new(), |mut all, i| {
        let _ = write!(all, " xmlns:a{i}=\"u\"");
        all
    });
    let _ = clean(format!("<svg{bindings}>{}</svg>", "<zz:g/>".repeat(20_000)).as_bytes());
    let sheet = |rule: &str| {
        format!("<svg><style>{}</style>{}</svg>", rule.repeat(20_000), "<g class=\"a b c\"/>".repeat(20_000))
    };
    let _ = clean(sheet(".a{fill:url(#a)}").as_bytes());
    let _ = clean(sheet("@media{").as_bytes());
    let _ = clean(sheet("/*").as_bytes());
    let _ = clean(sheet("a(").as_bytes());
    let _ = clean(format!("<svg><g fill=\"{}\"/></svg>", "rgb(".repeat(200_000)).as_bytes());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// A picture of `inside`, refused or not.
fn refused(inside: &str) -> bool {
    clean(format!("<svg {NS}>{inside}</svg>").as_bytes()).is_none()
}

#[test]
fn a_marker_counts_at_each_point_it_is_drawn_at() {
    let points = "h1v1h-1v-1".repeat(25);
    let mut nested = String::from("<marker id=\"m0\"><rect/></marker>");
    for i in 1..4 {
        let _ = write!(
            nested,
            "<marker id=\"m{i}\"><path marker-mid=\"url(#m{})\" d=\"M0 0{points}\"/></marker>",
            i - 1
        );
    }
    assert!(refused(&format!("{nested}<path marker-mid=\"url(#m3)\" d=\"M0 0{points}\"/>")));
    let one = "<marker id=\"m\"><rect/></marker>";
    assert!(!refused(&format!("{one}<path marker-mid=\"url(#m)\" d=\"M0 0{points}\"/>")));
    let marker = format!("<marker id=\"m\">{}</marker>", "<rect/>".repeat(1_000));
    let long = "1 1 ".repeat(1_000);
    for line in [
        format!("<polyline marker=\"url(#m)\" points=\"{long}\"/>"),
        format!("<polyline style=\"marker-mid:url(#m)\" points=\"{long}\"/>"),
        format!("<style>.m{{marker-mid:url(#m)}}</style><polyline class=\"m\" points=\"{long}\"/>"),
        format!("<g marker-mid=\"url(#m)\"><path d=\"M{long}\"/></g>"),
        format!("<path id=\"p\" d=\"M{long}\"/><use href=\"#p\" marker-mid=\"url(#m)\"/>"),
    ] {
        assert!(refused(&format!("{marker}{line}")), "{}", &line[..60]);
    }
    // Only the points between have one each: a line starts and ends once.
    for end in ["marker-start", "marker-end"] {
        assert!(!refused(&format!("{marker}<polyline {end}=\"url(#m)\" points=\"{long}\"/>")), "{end}");
        assert!(refused(&format!("{marker}<g {end}=\"url(#m)\">{}</g>", "<line/>".repeat(1_000))), "{end}");
    }
}

#[test]
fn paint_counts_for_each_shape_that_takes_it() {
    let pattern = format!("<pattern id=\"p\">{}</pattern>", "<rect/>".repeat(2_000));
    let shapes = "<rect/>".repeat(2_000);
    for painted in [
        format!("<g fill=\"url(#p)\">{shapes}</g>"),
        format!("<g style=\"stroke:url(#p)\"><g>{shapes}</g></g>"),
        format!("<style>g{{fill:url(#p)}}</style><g>{shapes}</g>"),
        format!("<g id=\"s\">{shapes}</g><use href=\"#s\" fill=\"url(#p)\"/>"),
        format!(
            "<g fill=\"url(#p)\"><g id=\"s\">{}</g></g>{}",
            "<rect/>".repeat(50),
            "<use href=\"#s\"/>".repeat(50)
        ),
        format!("<g fill=\"url(#p)\"><text x=\"{}\">x</text></g>", "1 ".repeat(2_000)),
    ] {
        assert!(refused(&format!("{pattern}{painted}")), "{}", &painted[..60]);
    }
    // A scatter plot: each point a copy, cut to the same frame.
    let point = "<g clip-path=\"url(#c)\"><use href=\"#o\" stroke=\"#000\"/></g>".repeat(40_000);
    assert!(!refused(&format!("<path id=\"o\"/><clipPath id=\"c\"><rect/></clipPath>{point}")));
    let gradient = "<linearGradient id=\"p\"><stop/><stop/></linearGradient>";
    assert!(!refused(&format!("{gradient}<g fill=\"url(#p)\">{shapes}</g>")));
    assert!(clean(format!("<svg fill=\"url(#p)\">{gradient}<rect/></svg>").as_bytes()).is_some());
}

#[test]
fn a_filter_counts_by_the_work_it_asks_for() {
    let filtered = |primitive: &str, times: usize| {
        refused(&format!(
            "<filter id=\"f\">{primitive}</filter>{}",
            "<rect filter=\"url(#f)\"/>".repeat(times)
        ))
    };
    assert!(filtered("<feTurbulence numOctaves=\"2147483647\"/>", 1));
    assert!(filtered("<feTurbulence numOctaves=\"1e9\"/>", 1));
    assert!(filtered("<feConvolveMatrix order=\"50\"/>", 100));
    assert!(filtered("<feConvolveMatrix order=\"50 1000\"/>", 1));
    assert!(filtered("<feMorphology radius=\"150\"/>", 100));
    assert!(filtered("<feGaussianBlur stdDeviation=\"100\"/>", 4_000));
    let shadow = "<feGaussianBlur stdDeviation=\"3\"/><feOffset dx=\"2\"/><feMerge><feMergeNode/><feMergeNode/></feMerge>";
    assert!(!filtered(shadow, 300));
    assert!(!filtered(
        "<feTurbulence numOctaves=\"5\"/><feConvolveMatrix order=\"3\"/><feMorphology radius=\"2\"/>",
        1
    ));
    // Taken from a parent, one would be drawn uncounted.
    for property in ["filter", "mask", "clip-path"] {
        assert_eq!(inside(&format!("<rect {property}=\"Inherit\"/>")), "<rect/>");
        assert_eq!(inside(&format!("<rect style=\"{property}:inherit\"/>")), "<rect/>");
    }
}

#[test]
fn a_picture_drawn_too_deep_is_refused() {
    let mut deep = String::from("<g id=\"p0\"/>");
    for i in 1..40 {
        let _ = write!(
            deep,
            "<g id=\"p{i}\">{}<use href=\"#p{}\"/>{}</g>",
            "<g>".repeat(240),
            i - 1,
            "</g>".repeat(240)
        );
    }
    assert!(refused(&format!("{deep}<use href=\"#p39\"/>")));
}

#[test]
fn a_value_that_ends_inside_its_quotes_or_brackets_is_dropped() {
    for value in ["\"x", "'x", "\"a\nb\"", "\"a'", "calc(1", "calc(1))", "[a", "(]"] {
        let sheet = format!("<style>.a{{x:1;font-family:{value}}}.zz{{font-family:{value};y:1}}</style>");
        assert_eq!(inside(&sheet), "<style>.a{x:1}.zz{y:1}</style>", "{value}");
    }
    let kept = "<style>.a{font-family:\"it's ]x\", 'a \"b\"'}</style>";
    assert_eq!(inside(kept), kept.replace('"', "&quot;"));
}

#[test]
fn a_line_separator_in_text_is_a_space() {
    assert_eq!(inside("<text>a\u{2028}b&#x2029;c</text>"), "<text>a b c</text>");
}

#[test]
fn a_doctype_ends_as_xml_says_and_comes_once() {
    let entity = |end: &str| format!("<!DOCTYPE svg [<!ENTITY a \"]\">{end}<svg {NS}/>");
    for end in ["]>", "] >", "]\n>"] {
        assert!(clean(entity(end).as_bytes()).is_some(), "{end:?}");
    }
    assert!(clean(format!("<!DOCTYPE svg><svg {NS}><text>[</text></svg>").as_bytes()).is_some());
    assert!(!kata_core::svg::is_one(b"<!DOCTYPE svg><!DOCTYPE svg><svg/>"));
}

#[test]
fn a_doctype_does_not_end_inside_a_value_a_comment_or_an_instruction() {
    for inside in [
        "<!ENTITY a \"]>\">",
        "<!ENTITY a ']>'>",
        "<!-- it's ]> -->",
        "<?note it's ]>?>",
        "<!ENTITY a \"]>\"><!-- \" ]> --><!ENTITY b \"'\">",
    ] {
        let given = format!("<!DOCTYPE svg [{inside}]><svg {NS}><text>x</text></svg>");
        assert!(clean(given.as_bytes()).is_some(), "{inside}");
    }
    let named = format!("<!DOCTYPE svg [<!ENTITY a \"]&#62;\">]><svg {NS}/>");
    assert!(clean(named.as_bytes()).is_some());
    let address = format!("<!DOCTYPE svg SYSTEM \"a[>b\"><svg {NS}/>");
    assert!(clean(address.as_bytes()).is_some());
    for open in ["<!ENTITY a \"]><svg/>", "<!-- ]><svg/>", "<?note ]><svg/>"] {
        assert!(!kata_core::svg::is_one(format!("<!DOCTYPE svg [{open}").as_bytes()), "{open}");
    }
}

#[test]
fn a_name_given_in_a_comment_or_an_instruction_is_not_given() {
    for gone in ["<!-- <!ENTITY c \"red\"> -->", "<?note <!ENTITY c \"red\">?>", "<!ENTITY é \"é\">"] {
        let given =
            format!("<!DOCTYPE svg [{gone}<!ENTITY c \"blue\">]><svg {NS}><rect fill=\"&c;\"/></svg>");
        assert_eq!(cleaned(&given), format!("<svg {NS}><rect fill=\"blue\"/></svg>"), "{gone}");
    }
}

/// The pictures the page's stand-in for the core is checked with too.
#[test]
fn the_shared_cases_are_kept_or_refused_as_they_say() {
    let cases: Vec<(String, bool)> =
        serde_json::from_str(include_str!("../../../app/src/core/svg-cases.json")).unwrap();
    for (given, kept) in cases {
        assert_eq!(kata_core::store::media::is_kept(given.as_bytes()), kept, "{given}");
    }
}

#[test]
fn a_hostile_start_or_style_sheet_costs_little() {
    let started = std::time::Instant::now();
    assert!(!kata_core::svg::is_one("<!doctype>".repeat(200_000).as_bytes()));
    let _ = kata_core::svg::is_one(format!("<!doctype [{}", "] ".repeat(200_000)).as_bytes());
    let unspaced = format!("{}{}{}", "<!ENTITY".repeat(1_000), "a".repeat(2_000_000), ">".repeat(1_000));
    assert!(clean(format!("<!DOCTYPE svg [{unspaced}]><svg/>").as_bytes()).is_some());
    let _ = clean(format!("<!DOCTYPE svg [{}]><svg/>", "<!ENTITY".repeat(200_000)).as_bytes());
    let each = |of: &str, by: &str| (0..20_000).map(|i| format!("{of}{i}{by}")).collect::<Vec<_>>().concat();
    let sheet = format!(
        "<svg><style>{}.z{{{}}}</style><g class=\"a1\"/></svg>",
        each(".a", ","),
        each("fill:url(#p", ");")
    );
    assert!(clean(sheet.as_bytes()).is_some());
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

#[test]
fn what_is_laid_on_after_counts_for_more() {
    let copies =
        |shape: &str| format!("<g id=\"s\">{}</g>{}", shape.repeat(120), "<use href=\"#s\"/>".repeat(120));
    assert!(!refused(&copies("<rect/>")));
    assert!(!refused(&copies("<rect opacity=\"1\" style=\"mix-blend-mode:normal\"/>")));
    assert!(refused(&copies("<rect opacity=\".5\"/>")));
    assert!(refused(&copies("<rect style=\"mix-blend-mode:multiply\"/>")));
    for selector in [".a", "g .a", "*"] {
        let sheet = format!("<style>{selector}{{opacity:.5}}</style>");
        assert!(refused(&(sheet.clone() + &copies("<rect class=\"a\"/>"))), "{selector}");
        assert!(inside(&(sheet + "<rect/>")).contains("opacity:.5"), "{selector}");
    }
    let mask = "<mask id=\"m\"><rect/></mask>";
    assert!(refused(&format!("{mask}{}", "<rect mask=\"url(#m)\"/>".repeat(4_000))));
    assert!(!refused(&format!("{mask}{}", "<rect mask=\"url(#m)\"/>".repeat(100))));
}

#[test]
fn what_a_picture_writes_out_itself_is_never_too_much() {
    let each = |one: &dyn Fn(usize) -> String, times: usize| (0..times).map(one).collect::<Vec<_>>().concat();
    // As design tools write a shadow: a filter of its own for each shape.
    let shadow = |i: usize| {
        format!(
            "<filter id=\"f{i}\"><feFlood result=\"b\"/><feColorMatrix in=\"SourceAlpha\"/><feOffset/>\
             <feGaussianBlur/><feColorMatrix/><feBlend in2=\"b\" result=\"s\"/><feBlend in=\"SourceGraphic\" in2=\"s\"/>\
             </filter><g filter=\"url(#f{i})\"><rect/></g>"
        )
    };
    let stops = "<stop/>".repeat(10);
    let line = "L1 1".repeat(400_000);
    let words = "word ".repeat(400_000);
    for kept in [
        each(&shadow, 1_000),
        "<circle opacity=\".5\"/>".repeat(50_000),
        format!(
            "<linearGradient id=\"g\">{stops}</linearGradient>{}",
            "<rect fill=\"url(#g)\"/>".repeat(20_000)
        ),
        format!("<path d=\"M0 0{line}\"/>"),
        format!("<text>{words}</text>"),
    ] {
        assert!(!refused(&kept), "{}", &kept[..80]);
    }
}

#[test]
fn a_long_text_or_line_counts_each_time_it_is_drawn() {
    let twenty =
        |of: &str, id: &str| format!("<g id=\"{id}\">{}</g>", format!("<use href=\"#{of}\"/>").repeat(20));
    let copies = twenty("a", "b") + &twenty("b", "c") + &twenty("c", "d");
    let long = "L1 1".repeat(1_000);
    for one in [
        format!("<text id=\"a\">{}</text>", "x".repeat(1_000)),
        format!("<text id=\"a\"><tspan>{}</tspan></text>", "&#x78;".repeat(1_000)),
        format!("<path id=\"a\" d=\"M0 0{long}\"/>"),
        format!("<polyline id=\"a\" points=\"{}\"/>", "1 1 ".repeat(1_000)),
    ] {
        assert!(!refused(&one));
        assert!(refused(&format!("{one}{copies}")), "{}", &one[..40]);
    }
    assert!(!refused(&format!("<text id=\"a\">word</text>{copies}")));
}

#[test]
fn a_drawing_that_names_its_namespaces_is_kept() {
    // As older drawing programs write them.
    let of = |entities: &str, rest: &str| {
        format!(
            "<?xml version=\"1.0\"?><!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\" [{entities}]>{rest}"
        )
    };
    let entities = "<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n\t<!ENTITY ns_xlink 'http://www.w3.org/1999/xlink'>";
    let older = of(
        entities,
        "<svg xmlns=\"&ns_svg;\" xmlns:xlink=\"&ns_xlink;\"><g id=\"a\"/><use xlink:href=\"#a\"/></svg>",
    );
    assert_eq!(cleaned(&older), format!("<svg {NS}><g id=\"a\"/><use href=\"#a\"/></svg>"));
    // One that holds more than plain words would lose them.
    for entity in ["<script/>", "&#60;script/>", "&b;", "%b;"] {
        let svg = of(&format!("<!ENTITY a \"{entity}\">"), &format!("<svg {NS}><text>&a;</text></svg>"));
        assert!(clean(svg.as_bytes()).is_none(), "{entity}");
    }
    let long = of(
        &format!("<!ENTITY a \"{}\">", "x".repeat(10_000)),
        &format!("<svg {NS}><text>{}</text></svg>", "&a;".repeat(10_000)),
    );
    assert!(clean(long.as_bytes()).is_none());
}

#[test]
fn a_filter_that_takes_its_own_steps_twice_over_is_refused() {
    let chain = |step: &dyn Fn(usize) -> String, steps: usize| {
        let all: String = (1..=steps).map(step).collect();
        format!("<filter id=\"f\"><feFlood result=\"r0\"/>{all}</filter><rect filter=\"url(#f)\"/>")
    };
    let blend = |i: usize| format!("<feBlend in=\"r{0}\" in2=\"r{0}\" result=\"r{i}\"/>", i - 1);
    let unnamed = |_: usize| "<feComposite operator=\"over\"/>".to_string();
    let merge = |_: usize| "<feMerge><feMergeNode/><feMergeNode/></feMerge>".to_string();
    let doubling: [&dyn Fn(usize) -> String; 3] = [&blend, &unnamed, &merge];
    for step in doubling {
        assert!(refused(&chain(step, 22)), "{}", step(1));
        assert!(!refused(&chain(step, 4)), "{}", step(1));
    }
    // Under a name a page gives something else, none, or one with a space,
    // and with things between that are no step.
    for named in ["FillPaint", "BackgroundImage", ""] {
        let step = |_: usize| format!("<feBlend in=\"{named}\" in2=\"{named}\" result=\"{named}\"/>");
        assert!(refused(&chain(&step, 22)), "{named}");
    }
    for stray in ["<g in=\"SourceAlpha\"/>", "<feMergeNode in=\"SourceAlpha\"/>"] {
        assert!(refused(&chain(&|_| format!("<feBlend/>{stray}"), 22)), "{stray}");
    }
    for stray in
        ["<g in=\"SourceAlpha\" result=\"r3\"/>", "<feFlood result=\" r3\"/>", "<feFlood result=\"r3\"/>"]
    {
        let step = |i: usize| blend(i) + if i == 3 { stray } else { "" };
        assert!(refused(&chain(&step, 26)), "{stray}");
    }
    // A page reads any white space in a name as a space.
    for space in ["\t", "\n", "&#13;", "&#9;", "\u{2028}", "&#x2029;"] {
        let step = |i: usize| {
            format!("<feFlood/><feBlend in=\"r {0}\" in2=\"r {0}\" result=\"r{space}{i}\"/>", i - 1)
        };
        assert!(refused(&chain(&step, 22)), "{space:?}");
    }
    // Each step after the last, and as many shadows as a design may have.
    assert!(!refused(&chain(&|_| "<feOffset/>".to_string(), 200)));
    let shadow = |i: usize| {
        format!(
            "<feColorMatrix in=\"SourceAlpha\" result=\"a\"/><feOffset/><feGaussianBlur stdDeviation=\"2\"/>\
             <feColorMatrix/><feBlend in2=\"r{}\" result=\"r{i}\"/>",
            i - 1
        )
    };
    assert!(!refused(&chain(&shadow, 40)));
}

#[test]
fn a_page_of_reused_letters_or_dots_is_kept() {
    let curves = "C1.25 2.5 3.75-1 .5.25".repeat(14);
    let letter = format!("<symbol id=\"l\"><path d=\"M0 0{curves}Z\"/></symbol>");
    let uses = |n: usize| "<use href=\"#l\" x=\"1\" y=\"2\"/>".repeat(n);
    assert!(!refused(&format!("{letter}{}", uses(10_000))), "letters");
    assert!(
        !refused(&format!("<path id=\"l\" d=\"M0 0{}Z\"/>{}", "C1 2 3 4 5 6".repeat(8), uses(15_000))),
        "dots"
    );
    let coast = "L12.25 34.5".repeat(60_000);
    let clip = "<clipPath id=\"c\"><use href=\"#l\"/></clipPath><g clip-path=\"url(#c)\"><rect/></g>";
    assert!(
        !refused(&format!("<path id=\"l\" d=\"M0 0{coast}\"/>{clip}<use href=\"#l\"/>")),
        "an outline that clips"
    );
    // One long line takes far longer than as many short ones.
    let long = "C1 2 3 4 5 6".repeat(5_000);
    assert!(refused(&format!("<path id=\"l\" d=\"M0 0{long}\"/>{}", uses(20))), "a long line");
}

#[test]
fn an_outline_counts_by_how_wide_it_is() {
    let labels = |radius: &str, n: usize| {
        let halo =
            format!("<filter id=\"h\"><feMorphology operator=\"dilate\" radius=\"{radius}\"/></filter>");
        refused(&format!("{halo}{}", "<text filter=\"url(#h)\">Label</text>".repeat(n)))
    };
    assert!(!labels("2", 500));
    assert!(labels("200", 500));
    assert!(labels("1 200", 500));
    let card = |i: usize| {
        let grown = "<feMorphology radius=\"20\"/><feGaussianBlur/>";
        format!("<filter id=\"h{i}\">{grown}</filter><rect filter=\"url(#h{i})\"/>")
    };
    let cards = (0..200).map(card).collect::<Vec<_>>().concat();
    assert!(!refused(&cards));
}

#[test]
fn styles_a_drawing_gives_names_are_put_in_place() {
    let doctype = "<!DOCTYPE svg [<!ENTITY st0 \"fill:none;stroke:#FF0000;\"><!ENTITY m \"matrix(1 0 0 1 5 5)\">\
                   <!ENTITY bad \"x&#34; onload='go()'\"><!ENTITY tag '<script/>'>]>";
    let of = |inside: &str| format!("{doctype}<svg {NS}>{inside}</svg>");
    let many = "<title>".to_string() + &"&amp;".repeat(2_000) + "</title>";
    let kept = cleaned(&of(&format!("{many}<rect style=\"&st0;\" transform=\"&m;\"/>")));
    assert!(kept.contains("fill:none;stroke:#FF0000") && kept.contains("matrix(1 0 0 1 5 5)"), "{kept}");
    // A name it never gave makes it no picture to any page.
    assert!(clean(of("<text>caf&eacute;</text>").as_bytes()).is_none());
    for lost in ["<rect fill=\"&bad;\"/>", "<rect style=\"&st9;fill:red\"/>", "<text>&tag;</text>"] {
        assert!(clean(of(lost).as_bytes()).is_none(), "{lost}");
    }
    let font = "<!DOCTYPE svg [<!ENTITY st1 \"font-family:'Made-Up';\"><!ENTITY q 'a\" onload=\"go()'>]>";
    let kept =
        cleaned(&format!("{font}<svg {NS}><text style=\"fill:red;&st1;\" class=\"&q;\">x</text></svg>"));
    assert!(kept.contains("fill:red") && kept.contains("Made-Up") && !kept.contains("onload"), "{kept}");
    let letter = "<!DOCTYPE svg [<!ENTITY nbsp \"&#160;\"><!ENTITY eacute \"&#xE9;\">]>";
    let kept =
        cleaned(&format!("{letter}<svg {NS}><text font-family=\"Made&nbsp;Up\">caf&eacute;</text></svg>"));
    assert!(kept.contains("Made\u{a0}Up") && kept.contains("café"), "{kept}");
    // Marks that name nothing cost no more than any other.
    let marks = format!("{font}<svg {NS}><!--{}--></svg>", "& ".repeat(1_000_000));
    let began = std::time::Instant::now();
    assert!(clean(marks.as_bytes()).is_some());
    let runs = format!("{font}<svg {NS}><!--{}--></svg>", "&".repeat(2_000_000));
    assert!(clean(runs.as_bytes()).is_some());
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
    // One that grows without end is no drawing.
    let grows = format!("<!DOCTYPE svg [<!ENTITY a \"{}\">]>", "x".repeat(2_000));
    assert!(
        clean(format!("{grows}<svg {NS}><text>{}</text></svg>", "&a;".repeat(100_000)).as_bytes()).is_none()
    );
}
