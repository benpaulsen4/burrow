//! Marker and widget positions for every element on mockup board R1.

use burrow_core::markdown::*;

fn text_of(src: &str, r: Range) -> String {
    let lines: Vec<&str> = src.split('\n').collect();
    if r.start.line == r.end.line {
        lines[r.start.line as usize][r.start.col as usize..r.end.col as usize].to_string()
    } else {
        // Multi-line: join the covered text with \n.
        let mut out = String::new();
        for l in r.start.line..=r.end.line {
            let line = lines.get(l as usize).copied().unwrap_or("");
            let a = if l == r.start.line {
                r.start.col as usize
            } else {
                0
            };
            let b = if l == r.end.line {
                (r.end.col as usize).min(line.len())
            } else {
                line.len()
            };
            out.push_str(&line[a..b]);
            if l != r.end.line {
                out.push('\n');
            }
        }
        out
    }
}

fn markers(src: &str, el: &Element) -> Vec<String> {
    el.markers.iter().map(|m| text_of(src, *m)).collect()
}

fn find(m: &Model, kind: ElementKind) -> &Element {
    m.elements
        .iter()
        .find(|e| e.kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} in {:#?}", m.elements))
}

#[test]
fn heading_marker_is_hashes_and_space() {
    let s = "## Heading 2";
    let m = parse(s);
    let e = find(&m, ElementKind::Heading);
    assert_eq!(markers(s, e), ["## "]);
    assert!(m.styles.contains(&(
        Style::Heading(2),
        Range::new(Pos::new(0, 0), Pos::new(0, 12))
    )));
}

#[test]
fn closed_heading_hides_trailing_hashes() {
    let s = "# Title ##";
    let e = find(&parse(s), ElementKind::Heading).clone();
    assert_eq!(markers(s, &e), ["# ", " ##"]);
}

#[test]
fn inline_styles_hide_their_delimiters() {
    let s = "Some **bold**, *italic*, ~~struck~~, ==highlighted== and `code`.";
    let m = parse(s);
    let got: Vec<Vec<String>> = m
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Inline)
        .map(|e| markers(s, e))
        .collect();
    assert!(got.contains(&vec!["**".to_string(), "**".to_string()]));
    assert!(got.contains(&vec!["*".to_string(), "*".to_string()]));
    assert!(got.contains(&vec!["~~".to_string(), "~~".to_string()]));
    assert!(got.contains(&vec!["==".to_string(), "==".to_string()]));
    assert!(got.contains(&vec!["`".to_string(), "`".to_string()]));
    assert!(m.decos.iter().any(|d| matches!(
        d,
        Deco::Pill {
            kind: PillKind::Code,
            ..
        }
    )));
}

#[test]
fn wikilink_with_alias_hides_target() {
    let s = "See [[Network notes|the network notes]] ok";
    let m = parse(s);
    let e = find(&m, ElementKind::WikiLink);
    assert_eq!(markers(s, e), ["[[Network notes|", "]]"]);
    let l = &m.links[0];
    assert_eq!(
        (l.kind, l.target.as_str(), l.alias.as_deref()),
        (LinkKind::Wiki, "Network notes", Some("the network notes"))
    );
}

#[test]
fn wikilink_heading_is_split_off() {
    let m = parse("[[NAS#Disks]]");
    assert_eq!(m.links[0].target, "NAS");
    assert_eq!(m.links[0].heading.as_deref(), Some("Disks"));
}

#[test]
fn markdown_link_markers_wrap_the_text() {
    let s = "the [Podman docs](https://docs.podman.io) here";
    let m = parse(s);
    let e = find(&m, ElementKind::Link);
    assert_eq!(markers(s, e), ["[", "](https://docs.podman.io)"]);
    assert_eq!(m.links[0].kind, LinkKind::Markdown);
    assert_eq!(m.links[0].target, "https://docs.podman.io");
}

#[test]
fn bare_url_is_an_autolink_without_markers() {
    let m = parse("go to https://example.com now");
    assert_eq!(m.links[0].kind, LinkKind::Auto);
    assert!(m.elements.iter().all(|e| e.kind != ElementKind::Link));
}

#[test]
fn tags_are_found_but_not_in_code_links_or_numbers() {
    let s = "#homelab and #todo/later, not `#code`, [[a#b]], #123 or x#y";
    let m = parse(s);
    let names: Vec<&str> = m.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["homelab", "todo/later"]);
    assert_eq!(text_of(s, m.tags[0].range), "#homelab");
}

#[test]
fn bullet_marker_hides_and_draws_a_bullet_with_depth() {
    let s = "- Router\n- Server\n  - Jellyfin";
    let m = parse(s);
    let items: Vec<&Element> = m
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::ListItem)
        .collect();
    assert_eq!(items.len(), 3);
    assert_eq!(markers(s, items[0]), ["-"]);
    assert_eq!(markers(s, items[2]), ["-"]);
    let depths: Vec<u8> = m
        .decos
        .iter()
        .filter_map(|d| match d {
            Deco::Bullet { depth, .. } => Some(*depth),
            _ => None,
        })
        .collect();
    assert_eq!(depths, [0, 0, 1]);
}

#[test]
fn ordered_list_marker_stays_visible() {
    let m = parse("1. Back up\n2. Update");
    assert!(m.elements.iter().all(|e| e.kind != ElementKind::ListItem));
    assert_eq!(
        m.styles
            .iter()
            .filter(|(s, _)| *s == Style::ListMarker)
            .count(),
        2
    );
}

#[test]
fn task_marker_symbol_and_state() {
    let s = "- [x] Set up Tailscale\n- [ ] Move Jellyfin";
    let m = parse(s);
    let tasks: Vec<&Widget> = m
        .widgets
        .iter()
        .filter(|w| matches!(w, Widget::Task { .. }))
        .collect();
    assert_eq!(tasks.len(), 2);
    match tasks[0] {
        Widget::Task {
            element,
            symbol,
            checked,
            text_start,
            ..
        } => {
            assert!(*checked);
            assert_eq!(markers(s, &m.elements[*element]), ["- [x] "]);
            assert_eq!(*symbol, Pos::new(0, 3));
            assert_eq!(*text_start, Pos::new(0, 6));
        }
        _ => unreachable!(),
    }
    assert!(matches!(tasks[1], Widget::Task { checked: false, .. }));
    assert!(
        m.styles
            .iter()
            .any(|(st, r)| *st == Style::TaskDone && r.start.line == 0)
    );
}

#[test]
fn nested_task_marker_starts_at_the_bullet() {
    let s = "- Parent\n  - [ ] Child";
    let m = parse(s);
    let w = m
        .widgets
        .iter()
        .find(|w| matches!(w, Widget::Task { .. }))
        .unwrap();
    assert_eq!(markers(s, &m.elements[w.element()]), ["- [ ] "]);
}

#[test]
fn plain_quote_is_a_quote_block() {
    let s = "> The best time\n> was yesterday.";
    let m = parse(s);
    assert_eq!(markers(s, find(&m, ElementKind::Quote)), ["> ", "> "]);
    assert!(m.decos.contains(&Deco::Block {
        kind: BlockKind::Quote,
        first: 0,
        last: 1
    }));
}

#[test]
fn callout_kind_title_and_markers() {
    let s = "> [!tip] Use a long passphrase\n> Store it safely.";
    let m = parse(s);
    let e = find(&m, ElementKind::Callout);
    assert_eq!(markers(s, e), ["> [!tip] ", "> "]);
    assert!(m.decos.contains(&Deco::Block {
        kind: BlockKind::Callout(CalloutKind::Tip),
        first: 0,
        last: 1
    }));
    assert!(
        m.styles
            .iter()
            .any(|(st, r)| *st == Style::CalloutTitle(CalloutKind::Tip)
                && text_of(s, *r) == "Use a long passphrase")
    );
}

#[test]
fn callout_aliases_map_to_four_kinds() {
    for (name, kind) in [
        ("info", CalloutKind::Note),
        ("success", CalloutKind::Tip),
        ("caution", CalloutKind::Warning),
        ("error", CalloutKind::Danger),
        ("abstract", CalloutKind::Note),
    ] {
        assert_eq!(CalloutKind::from_type(name), kind, "{name}");
    }
}

#[test]
fn fenced_code_hides_whole_fence_lines_and_records_language() {
    let s = "```bash\nrestic snapshots\n```\nafter";
    let m = parse(s);
    let e = find(&m, ElementKind::CodeBlock);
    assert_eq!(
        e.markers,
        vec![
            Range::new(Pos::new(0, 0), Pos::new(1, 0)),
            Range::new(Pos::new(2, 0), Pos::new(3, 0))
        ]
    );
    assert!(m.decos.contains(&Deco::CodeLang {
        line: 1,
        fence: 0,
        lang: "bash".into()
    }));
    assert!(m.tags.is_empty());
}

#[test]
fn unclosed_fence_hides_only_the_opening_line() {
    let s = "```\ncode";
    let m = parse(s);
    assert_eq!(find(&m, ElementKind::CodeBlock).markers.len(), 1);
}

#[test]
fn table_rows_and_markers_keep_last_newline() {
    let s = "| Service | Port |\n|---|---|\n| Jellyfin | 8096 |\n\nafter";
    let m = parse(s);
    let w = m
        .widgets
        .iter()
        .find(|w| matches!(w, Widget::Table { .. }))
        .unwrap();
    match w {
        Widget::Table {
            rows,
            first_line,
            last_line,
            element,
            ..
        } => {
            assert_eq!(
                rows,
                &vec![
                    vec!["Service".to_string(), "Port".to_string()],
                    vec!["Jellyfin".to_string(), "8096".to_string()]
                ]
            );
            assert_eq!((*first_line, *last_line), (0, 2));
            let mk = &m.elements[*element].markers;
            assert_eq!(mk[0], Range::new(Pos::new(0, 0), Pos::new(1, 0)));
            assert_eq!(
                *mk.last().unwrap(),
                Range::new(Pos::new(2, 0), Pos::new(2, 19))
            );
        }
        _ => unreachable!(),
    }
}

#[test]
fn escaped_pipe_stays_in_cell() {
    let m = parse("| a \\| b | c |\n|---|---|\n| 1 | 2 |");
    match &m.widgets[0] {
        Widget::Table { rows, .. } => {
            assert_eq!(rows[0], vec!["a \\| b".to_string(), "c".to_string()])
        }
        _ => unreachable!(),
    }
}

#[test]
fn a_row_ending_in_an_escaped_backslash_has_no_phantom_cell() {
    let m = parse("| a | b |\n| - | - |\n| x \\\\| y \\\\|\n");
    let rows = match &m.widgets[..] {
        [Widget::Table { rows, .. }] => rows,
        w => panic!("{w:?}"),
    };
    assert_eq!(
        rows[1].len(),
        burrow_core::table::cells("| x \\\\| y \\\\|").len()
    );
    assert_eq!(rows[1], ["x \\\\", "y \\\\"]);
}

/// The grid's rows of `s`'s only table.
fn grid(s: &str) -> Vec<Vec<String>> {
    match &parse(s).widgets[..] {
        [Widget::Table { rows, .. }] => rows.clone(),
        w => panic!("{w:?}"),
    }
}

#[test]
fn the_grid_has_the_cells_editing_finds_in_every_row() {
    for row in [
        "| x | y |",
        "x | y",
        "  | x | y |  ",
        "   | x | y |\t",
        "| a \\| b | c |",
        "| a \\| b | c \\|",
        "| a \\\\| b",
        "| | |",
        "||",
        "| x |\u{a0}",
    ] {
        let want: Vec<String> = burrow_core::table::cells(row)
            .into_iter()
            .map(|c| row[c.text].to_string())
            .collect();
        let rows = grid(&format!("| a | b |\n|---|---|\n{row}"));
        assert_eq!(rows.get(1), Some(&want), "{row:?}");
    }
}

#[test]
fn grid_cells_trim_spaces_and_tabs_only() {
    // As GFM (comrak) does: a no-break space is cell text, even before a
    // row's first pipe.
    let rows = grid("| a | b |\n|---|---|\n| \u{a0}x\u{a0} |\t y\t|\n\u{a0}| p | q |");
    assert_eq!(rows[1], ["\u{a0}x\u{a0}", "y"]);
    assert_eq!(rows[2], ["\u{a0}", "p", "q"]);
}

#[test]
fn image_on_its_own_line_with_size_hint() {
    let s = "![Network diagram|380](attachments/network.png)";
    let m = parse(s);
    match &m.widgets[0] {
        Widget::Image {
            source, size, line, ..
        } => {
            assert_eq!(source, &ImageSource::Path("attachments/network.png".into()));
            assert_eq!(
                *size,
                Some(SizeHint {
                    width: 380,
                    height: None
                })
            );
            assert_eq!(*line, 0);
        }
        w => panic!("{w:?}"),
    }
}

#[test]
fn image_embed_with_width_and_height() {
    let m = parse("![[network.png|300x200]]");
    match &m.widgets[0] {
        Widget::Image { source, size, .. } => {
            assert_eq!(source, &ImageSource::Embed("network.png".into()));
            assert_eq!(
                *size,
                Some(SizeHint {
                    width: 300,
                    height: Some(200)
                })
            );
        }
        w => panic!("{w:?}"),
    }
}

#[test]
fn note_embed_is_left_as_plain_text() {
    let m = parse("![[Some note]]");
    assert!(m.widgets.is_empty());
    assert!(m.elements.is_empty());
}

#[test]
fn inline_image_is_not_a_widget() {
    assert!(parse("text ![x](a.png) text").widgets.is_empty());
}

#[test]
fn horizontal_rule() {
    let s = "above\n\n---\n\nbelow";
    let m = parse(s);
    assert_eq!(markers(s, find(&m, ElementKind::Rule)), ["---"]);
    assert!(m.decos.contains(&Deco::Rule { line: 2 }));
}

#[test]
fn front_matter_is_never_revealed_and_positions_after_it_hold() {
    let s = "---\ntags: [a]\n---\n# Café **naïve** x";
    let m = parse(s);
    let fm = find(&m, ElementKind::FrontMatter);
    assert!(fm.never_reveal);
    assert_eq!(
        m.front_matter,
        Some(Range::new(Pos::new(0, 0), Pos::new(3, 0)))
    );
    let strong = m
        .elements
        .iter()
        .find(|e| e.kind == ElementKind::Inline)
        .unwrap();
    assert_eq!(text_of(s, strong.range), "**naïve**");
    assert!(
        m.tags.is_empty(),
        "front matter is not scanned for inline tags"
    );
}

#[test]
fn crlf_text_parses_with_the_same_positions() {
    let s = "**bold**\r\nnext";
    let m = parse(s);
    let e = find(&m, ElementKind::Inline);
    assert_eq!(e.range, Range::new(Pos::new(0, 0), Pos::new(0, 8)));
}

#[test]
fn touches_has_one_character_of_slack() {
    let line = "0123456789abcdef";
    let r = Range::new(Pos::new(0, 5), Pos::new(0, 10));
    assert!(r.touches(Caret::new(Pos::new(0, 4), line)));
    assert!(r.touches(Caret::new(Pos::new(0, 11), line)));
    assert!(!r.touches(Caret::new(Pos::new(0, 3), line)));
    assert!(!r.touches(Caret::new(Pos::new(0, 12), line)));
}

// ---- Positions follow GTK's line breaking (spec ED-02) ----

#[test]
fn paragraph_separator_starts_a_new_gtk_line() {
    let s = "a\u{2029}**b**";
    let m = parse(s);
    let e = find(&m, ElementKind::Inline);
    assert_eq!(e.range, Range::new(Pos::new(1, 0), Pos::new(1, 5)));
}

#[test]
fn lone_carriage_return_is_a_line_break() {
    let s = "a\r\r**b**";
    let e = find(&parse(s), ElementKind::Inline).clone();
    assert_eq!(e.range.start.line, 2);
}

#[test]
fn byte_order_mark_is_kept_and_front_matter_still_found() {
    let s = "\u{feff}---\na: b\n---\n**x**";
    let m = parse(s);
    assert!(m.front_matter.is_some());
    let e = find(&m, ElementKind::Inline);
    assert_eq!(e.range, Range::new(Pos::new(3, 0), Pos::new(3, 5)));
}

#[test]
fn block_reference_stays_plain_text() {
    let m = parse("see [[Note#^abc123]]");
    assert!(m.links.is_empty());
    assert!(m.elements.is_empty());
}

#[test]
fn list_item_reveals_only_around_its_marker() {
    let s = "- Router";
    let e = find(&parse(s), ElementKind::ListItem).clone();
    assert_eq!(e.range, Range::new(Pos::new(0, 0), Pos::new(0, 1)));
    assert!(
        e.range.touches(Caret::new(Pos::new(0, 2), s)),
        "cursor at the start of the text reveals the marker"
    );
    assert!(!e.range.touches(Caret::new(Pos::new(0, 5), s)));
}

// ---- Tags, indented markers, image lines and table tags ----

#[test]
fn tag_on_the_line_after_front_matter_is_found() {
    let m = parse("---\na: b\n---\n#tag");
    let names: Vec<&str> = m.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["tag"]);
}

#[test]
fn tag_directly_before_excluded_ranges_is_found() {
    for s in ["#tag`c`", "#tag[[x]]", "#tag[l](u)"] {
        let m = parse(s);
        let names: Vec<&str> = m.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["tag"], "{s}");
        assert_eq!(text_of(s, m.tags[0].range), "#tag", "{s}");
    }
}

#[test]
fn indented_bullet_marker_is_the_dash() {
    let s = " - x";
    let m = parse(s);
    let e = find(&m, ElementKind::ListItem);
    assert_eq!(markers(s, e), ["-"]);
    assert!(m.decos.contains(&Deco::Bullet {
        at: Pos::new(0, 1),
        depth: 0
    }));
}

#[test]
fn indented_bullet_with_multibyte_text() {
    let s = "   - éé";
    let m = parse(s);
    let e = find(&m, ElementKind::ListItem);
    assert_eq!(markers(s, e), ["-"]);
    assert!(m.decos.contains(&Deco::Bullet {
        at: Pos::new(0, 3),
        depth: 0
    }));
}

#[test]
fn indented_ordered_item_marks_the_number() {
    let s = " 1. x";
    let m = parse(s);
    let r = m
        .styles
        .iter()
        .find(|(st, _)| *st == Style::ListMarker)
        .unwrap()
        .1;
    assert_eq!(text_of(s, r), "1. ");
}

#[test]
fn indented_task_marker_starts_at_the_bullet() {
    let s = "  - [x] done";
    let m = parse(s);
    let w = m
        .widgets
        .iter()
        .find(|w| matches!(w, Widget::Task { .. }))
        .unwrap();
    assert_eq!(markers(s, &m.elements[w.element()]), ["- [x] "]);
    match w {
        Widget::Task {
            symbol, text_start, ..
        } => {
            assert_eq!(*symbol, Pos::new(0, 5));
            assert_eq!(*text_start, Pos::new(0, 8));
        }
        _ => unreachable!(),
    }
}

#[test]
fn dash_data_row_stays_in_the_table() {
    let m = parse("| a | b |\n|---|---|\n| - | - |");
    match &m.widgets[0] {
        Widget::Table { rows, .. } => {
            assert_eq!(
                rows,
                &vec![
                    vec!["a".to_string(), "b".to_string()],
                    vec!["-".to_string(), "-".to_string()]
                ]
            );
        }
        _ => unreachable!(),
    }
}

#[test]
fn inline_images_are_styled_as_links_without_markers() {
    for s in ["text ![x](a.png) text", "text ![[a.png]] text"] {
        let m = parse(s);
        assert!(m.widgets.is_empty(), "{s}");
        assert!(m.elements.is_empty(), "{s}");
        let r = m
            .styles
            .iter()
            .find(|(st, _)| *st == Style::Link)
            .unwrap_or_else(|| panic!("no link style for {s}"))
            .1;
        assert_eq!(text_of(s, r), &s[5..s.len() - 5], "{s}");
    }
}

fn image_lines(m: &Model) -> Vec<i32> {
    m.widgets
        .iter()
        .filter_map(|w| match w {
            Widget::Image { line, .. } => Some(*line),
            _ => None,
        })
        .collect()
}

#[test]
fn consecutive_markdown_images_are_each_standalone() {
    let m = parse("![a](x.png)\n![b](y.png)");
    assert_eq!(image_lines(&m), [0, 1]);
    assert_eq!(
        m.elements
            .iter()
            .filter(|e| e.kind == ElementKind::Image)
            .count(),
        2
    );
}

#[test]
fn consecutive_mixed_image_forms_are_each_standalone() {
    let m = parse("![[a.png]]\n![b|300](b.png)");
    assert_eq!(image_lines(&m), [0, 1]);
    match &m.widgets[0] {
        Widget::Image { source, .. } => assert_eq!(source, &ImageSource::Embed("a.png".into())),
        w => panic!("{w:?}"),
    }
    match &m.widgets[1] {
        Widget::Image { source, size, .. } => {
            assert_eq!(source, &ImageSource::Path("b.png".into()));
            assert_eq!(size.map(|s| s.width), Some(300));
        }
        w => panic!("{w:?}"),
    }
}

#[test]
fn image_line_after_text_line_is_standalone() {
    let m = parse("text\n![a](x.png)");
    assert_eq!(image_lines(&m), [1]);
    assert!(m.styles.iter().all(|(s, _)| *s != Style::Link));
}

#[test]
fn image_with_text_on_its_line_stays_inline() {
    let m = parse("text ![a](x.png)\n![b](y.png)");
    assert_eq!(image_lines(&m), [1]);
    assert!(
        m.styles
            .iter()
            .any(|(s, r)| *s == Style::Link && r.start.line == 0)
    );
}

#[test]
fn consecutive_images_with_crlf_and_in_quotes() {
    let m = parse("![a](x.png)\r\n![b](y.png)\r\n");
    assert_eq!(image_lines(&m), [0, 1]);
    let m = parse("> ![a](x.png)\n> ![b](y.png)");
    assert_eq!(image_lines(&m), [0, 1]);
}

#[test]
fn tags_in_table_cells_are_found_without_pills() {
    let s = "| a |\n|---|\n| #x |";
    let m = parse(s);
    assert_eq!(m.tags.len(), 1);
    assert_eq!(m.tags[0].name, "x");
    assert_eq!(m.tags[0].range.start.line, 2);
    assert!(
        !m.decos
            .iter()
            .any(|d| matches!(d, Deco::Pill { range, .. } if range.start.line == 2))
    );
    assert!(!m.styles.iter().any(|(st, _)| *st == Style::Tag));
}

#[test]
fn excluded_content_in_table_cells_has_no_tags() {
    for s in [
        "| a |\n|---|\n| `#c` |",
        "| a |\n|---|\n| [[#h]] |",
        "| a |\n|---|\n| [t #x](u) |",
    ] {
        assert!(parse(s).tags.is_empty(), "{s}");
    }
}

#[test]
fn tags_in_link_text_are_not_tags() {
    assert!(parse("[see #tag](u)").tags.is_empty());
}

#[test]
fn table_cell_tags_next_to_code_and_links() {
    let m = parse("| a | b |\n|---|---|\n| `#c` #d | [l #e](u) #f |");
    let names: Vec<&str> = m.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["d", "f"]);
}

#[test]
fn table_inside_a_callout_still_yields_tags() {
    let m = parse("> | a |\n> |---|\n> | #x |");
    assert_eq!(m.tags.len(), 1);
    assert_eq!(m.tags[0].name, "x");
}

#[test]
fn two_images_on_one_line_stay_inline() {
    let m = parse("![a](x.png) ![b](y.png)");
    assert!(m.widgets.is_empty());
}

// ---- Parents, remote images, hashing ----

#[test]
fn bold_in_a_link_in_a_callout_has_both_as_ancestors() {
    let s = "> [!tip] T\n> see [**b**](u)";
    let m = parse(s);
    let bold = m
        .elements
        .iter()
        .position(|e| e.kind == ElementKind::Inline)
        .unwrap();
    let link = m.elements[bold].parent.expect("bold has a parent");
    assert_eq!(m.elements[link].kind, ElementKind::Link);
    let callout = m.elements[link].parent.expect("link has a parent");
    assert_eq!(m.elements[callout].kind, ElementKind::Callout);
    assert_eq!(m.elements[callout].parent, None);
}

#[test]
fn inline_in_a_list_item_points_at_the_item() {
    let m = parse("- a **b**");
    let bold = find(&m, ElementKind::Inline);
    let item = bold.parent.expect("parent");
    assert_eq!(m.elements[item].kind, ElementKind::ListItem);
}

#[test]
fn top_level_elements_and_front_matter_have_no_parent() {
    let m = parse("---\na: b\n---\n# H **x**\n\n**y**");
    assert_eq!(find(&m, ElementKind::FrontMatter).parent, None);
    assert_eq!(find(&m, ElementKind::Heading).parent, None);
    let inlines: Vec<_> = m
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Inline)
        .collect();
    assert_eq!(
        inlines[0].parent.map(|p| m.elements[p].kind),
        Some(ElementKind::Heading)
    );
    assert_eq!(inlines[1].parent, None);
}

#[test]
fn web_images_are_remote() {
    let m = parse("![a](https://example.com/x.png)\n\n![b](HTTP://e.com/y.png)\n\n![c](local.png)");
    let sources: Vec<_> = m
        .widgets
        .iter()
        .filter_map(|w| match w {
            Widget::Image { source, .. } => Some(source.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        sources,
        [
            ImageSource::Remote("https://example.com/x.png".into()),
            ImageSource::Remote("HTTP://e.com/y.png".into()),
            ImageSource::Path("local.png".into()),
        ]
    );
}

#[test]
fn models_hash_and_compare_by_value() {
    use std::collections::HashSet;
    let a = parse("# H\n\n- [ ] t **b** #tag\n\n|a|\n|-|\n|1|");
    let set: HashSet<Model> = [
        a.clone(),
        parse("# H\n\n- [ ] t **b** #tag\n\n|a|\n|-|\n|1|"),
    ]
    .into();
    assert_eq!(set.len(), 1);
    assert_ne!(a, parse("# H2"));
}

// ---- Markers inside containers ----

fn all(m: &Model, kind: ElementKind) -> Vec<&Element> {
    m.elements.iter().filter(|e| e.kind == kind).collect()
}

#[test]
fn nested_quote_hides_its_own_marker() {
    let s = "> > nested\n> > two";
    let m = parse(s);
    let quotes = all(&m, ElementKind::Quote);
    assert_eq!(markers(s, quotes[0]), ["> ", "> "]);
    assert_eq!(
        quotes[1].markers[0],
        Range::new(Pos::new(0, 2), Pos::new(0, 4))
    );
    assert_eq!(
        quotes[1].markers[1],
        Range::new(Pos::new(1, 2), Pos::new(1, 4))
    );
}

#[test]
fn quote_in_a_list_item_hides_its_marker_on_every_line() {
    let s = "- > quote\n  > more";
    let m = parse(s);
    let q = find(&m, ElementKind::Quote);
    assert_eq!(
        q.markers,
        [
            Range::new(Pos::new(0, 2), Pos::new(0, 4)),
            Range::new(Pos::new(1, 2), Pos::new(1, 4)),
        ]
    );
}

#[test]
fn heading_in_a_quote_hides_its_hashes() {
    let s = "> # Heading";
    let m = parse(s);
    let h = find(&m, ElementKind::Heading);
    assert_eq!(markers(s, h), ["# "]);
    let style = m
        .styles
        .iter()
        .find(|(st, _)| *st == Style::Heading(1))
        .unwrap()
        .1;
    assert_eq!(
        text_of(s, style),
        "# Heading",
        "the quote's `> ` isn't heading text"
    );
}

#[test]
fn table_in_a_callout_has_no_quote_column() {
    let s = "> [!note] T\n> |a|b|\n> |-|-|\n> |1|2|";
    let m = parse(s);
    let rows = m
        .widgets
        .iter()
        .find_map(|w| match w {
            Widget::Table { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows, [["a", "b"], ["1", "2"]]);
}

// ---- Setext headings and fences ----

#[test]
fn setext_heading_hides_its_underline_and_the_break_before_it() {
    let s = "Title\n=====\n\npara";
    let m = parse(s);
    let h = find(&m, ElementKind::Heading);
    assert_eq!(h.range, Range::new(Pos::new(0, 0), Pos::new(1, 5)));
    assert_eq!(h.markers, [Range::new(Pos::new(0, 5), Pos::new(1, 5))]);
    let (style, r) = m
        .styles
        .iter()
        .find(|(st, _)| matches!(st, Style::Heading(_)))
        .unwrap();
    assert_eq!(*style, Style::Heading(1));
    assert_eq!(text_of(s, *r), "Title");
}

#[test]
fn setext_level_two_uses_dashes() {
    let m = parse("Sub\n---");
    assert!(m.styles.iter().any(|(st, _)| *st == Style::Heading(2)));
}

#[test]
fn a_shorter_fence_inside_a_long_fence_doesnt_close_it() {
    let s = "````\ncode\n```";
    let e = find(&parse(s), ElementKind::CodeBlock).clone();
    assert_eq!(markers(s, &e), ["````\n"], "only the opening fence hides");
}

#[test]
fn fence_in_a_quote_closes_after_the_quote_marker() {
    let s = "> ```sh\n> code\n> ```";
    let e = find(&parse(s), ElementKind::CodeBlock).clone();
    assert_eq!(e.markers.len(), 2, "both fence lines hide");
}

#[test]
fn table_cells_make_no_inline_elements_but_keep_link_refs() {
    let src = "| a | b |\n|---|---|\n| **bold** [l](http://x.io) | `c` [[W]] #t |\n";
    let m = parse(src);
    assert_eq!(m.elements.len(), 1, "{:?}", m.elements);
    assert_eq!(m.elements[0].kind, ElementKind::Table);
    assert!(m.styles.is_empty(), "{:?}", m.styles);
    assert!(m.decos.is_empty(), "{:?}", m.decos);
    let kinds: Vec<_> = m.links.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, vec![LinkKind::Markdown, LinkKind::Wiki]);
    assert_eq!(m.links[1].target, "W");
    assert_eq!(m.tags.len(), 1);
}

/// Lines carrying a `Style::BlockAfter`.
fn block_after_lines(m: &Model) -> Vec<i32> {
    m.styles
        .iter()
        .filter(|(s, _)| *s == Style::BlockAfter)
        .map(|(_, r)| r.start.line)
        .collect()
}

#[test]
fn block_after_lands_on_the_line_after_the_block() {
    // §6.1 G11: the space below a block belongs above the next line.
    assert_eq!(block_after_lines(&parse("> a\n> b\n\ntext")), [2]);
    assert_eq!(block_after_lines(&parse("> [!note]\n> body\n\ntext")), [2]);
    assert_eq!(block_after_lines(&parse("```\ncode\n```\ntext")), [3]);
    // An unclosed fence's content runs to the end of the note.
    assert_eq!(block_after_lines(&parse("```\ncode\nmore")), [] as [i32; 0]);
}

#[test]
fn block_after_is_not_emitted_at_the_end_of_the_note() {
    assert!(block_after_lines(&parse("> a\n> b")).is_empty());
    assert!(block_after_lines(&parse("```\ncode\n```")).is_empty());
    // A trailing newline leaves an empty last line, which can carry it.
    assert_eq!(block_after_lines(&parse("> a\n")), [1]);
}

#[test]
fn heading_after_lands_on_the_line_after_the_heading() {
    let m = parse("## Heading 2\ntext");
    assert!(
        m.styles
            .iter()
            .any(|(s, r)| *s == Style::HeadingAfter(2) && r.start.line == 1)
    );
    let m = parse("## Heading 2");
    assert!(
        m.styles
            .iter()
            .all(|(s, _)| !matches!(s, Style::HeadingAfter(_)))
    );
}

#[test]
fn highlight_gets_one_pill_per_line() {
    let s = "a ==marked== b\n\n==two\nlines== c\n\n> ==in\n> quote==\n";
    let m = parse(s);
    let pills: Vec<_> = m
        .decos
        .iter()
        .filter_map(|d| match d {
            Deco::Pill {
                kind: PillKind::Highlight,
                range,
            } => Some((
                range.start.line,
                range.start.col,
                range.end.line,
                range.end.col,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        pills,
        [
            (0, 2, 0, 12),
            (2, 0, 2, 5),
            (3, 0, 3, 7),
            (5, 2, 5, 6),
            (6, 2, 6, 9)
        ]
    );
}

/// Lines carrying a `Style::BlockFirst`.
fn block_first_lines(m: &Model) -> Vec<i32> {
    m.styles
        .iter()
        .filter(|(s, _)| *s == Style::BlockFirst)
        .map(|(_, r)| r.start.line)
        .collect()
}

#[test]
fn a_fenced_block_pads_from_its_opening_fence() {
    // ED-08, §6.1 G11: the box's top padding is above the fence, so the
    // revealed fence sits as far from the box top as the closing fence
    // does from its bottom. A hidden fence's space carries to the next line.
    assert_eq!(block_first_lines(&parse("```\ncode\n```\ntext")), [0]);
    assert_eq!(block_first_lines(&parse("a\n\n```sh\ncode\nmore")), [2]);
    // Quotes and indented code start at their first line, as before.
    assert_eq!(block_first_lines(&parse("> a\n> b")), [0]);
    assert_eq!(
        block_first_lines(&parse("para\n\n    code\n")),
        [] as [i32; 0]
    );
}

#[test]
fn a_fence_with_no_code_lines_is_an_empty_code_block() {
    // ED-08: it keeps its opening fence as a one-line box (the editor draws
    // that fence transparent), so it isn't a thin bar.
    for s in ["```\n```\ntext", "```", "```sh\n```"] {
        let m = parse(s);
        let e = find(&m, ElementKind::EmptyCodeBlock);
        assert_eq!(e.markers[0].start, Pos::new(0, 0), "{s:?}");
        assert!(
            m.styles
                .iter()
                .any(|(st, r)| *st == Style::CodeBlock && r.start.line == 0),
            "the fence line is styled as a code line: {s:?}"
        );
        assert_eq!(block_first_lines(&m), [0], "{s:?}");
    }
    assert_eq!(block_after_lines(&parse("```\n```\ntext")), [2]);
    // Only a closed one has a closing fence to hide.
    let closed = parse("```\n```");
    assert_eq!(find(&closed, ElementKind::EmptyCodeBlock).markers.len(), 2);
    let open = parse("```");
    assert_eq!(find(&open, ElementKind::EmptyCodeBlock).markers.len(), 1);
    // A block with code is not empty.
    let full = parse("```\ncode\n```");
    assert!(
        full.elements
            .iter()
            .all(|e| e.kind != ElementKind::EmptyCodeBlock)
    );
}

#[test]
fn fence_lines_take_the_code_inset() {
    // A revealed fence lines up with the code.
    let fences = |s: &str| -> Vec<i32> {
        parse(s)
            .styles
            .iter()
            .filter(|(st, _)| *st == Style::CodeFence)
            .map(|(_, r)| r.start.line)
            .collect()
    };
    assert_eq!(fences("a\n\n```js\ncode\n```\n"), [2, 4]);
    assert_eq!(fences("```\ncode"), [0]);
    assert_eq!(fences("    indented\n"), [] as [i32; 0]);
    // In a quote and in a list item, but not on the item's own line, where
    // the inset would move the bullet.
    assert_eq!(fences("> ```\n> a\n> ```\n"), [0, 2]);
    assert_eq!(fences("- x\n\n  ```\n  a\n  ```\n"), [2, 4]);
    assert_eq!(fences("- ```js\n  a\n  ```\n"), [2]);
}

#[test]
fn a_closed_blocks_code_style_takes_its_last_line_break() {
    // An empty last code line (Enter at the end of the last one) has
    // only its line break to carry the code's look.
    let m = parse("```\na\n\n```\n");
    assert!(
        m.styles
            .iter()
            .any(|(st, r)| *st == Style::CodeBlock && r.end == Pos::new(3, 0))
    );
}

#[test]
fn an_unclosed_fence_takes_the_empty_last_line() {
    // The empty line after an unclosed fence's last line is where the next
    // code line is typed, so it's in the block.
    for (s, last) in [
        ("```js\nconst a = 1;\n", 2),
        ("# T\n\n```\na\nb\n", 5),
        ("```\n", 1),
    ] {
        let m = parse(s);
        let e = find(&m, ElementKind::CodeBlock);
        assert_eq!(e.range.end, Pos::new(last, 0), "{s:?}");
        assert_eq!(e.markers.len(), 1, "{s:?}");
        assert!(
            m.styles
                .iter()
                .any(|(st, r)| *st == Style::CodeBlock && r.end == Pos::new(last, 0)),
            "{s:?}"
        );
        assert!(
            m.decos.iter().any(|d| matches!(
                d,
                Deco::Block { kind: BlockKind::Code, last: l, .. } if *l == last
            )),
            "{s:?}"
        );
        assert!(block_after_lines(&m).is_empty(), "{s:?}");
        // The cursor there reveals the block.
        let line = "";
        let on = active_elements(&m, Cursor::Caret(Caret::new(Pos::new(last, 0), line)));
        let i = m.elements.iter().position(|x| x == e).unwrap();
        assert!(on[i], "{s:?}");
    }
    // A closed block, and one in a quote, end where they did.
    let m = parse("```\na\n```\n");
    assert_eq!(find(&m, ElementKind::CodeBlock).range.end.line, 2);
    let m = parse("> ```\n> a\n");
    assert_eq!(find(&m, ElementKind::CodeBlock).range.end.line, 1);
    // No line break at the end: no empty line to take.
    let m = parse("```\na");
    assert_eq!(find(&m, ElementKind::CodeBlock).range.end, Pos::new(1, 1));
}

#[test]
fn is_code_block_covers_empty_blocks_too() {
    assert!(ElementKind::CodeBlock.is_code_block());
    assert!(ElementKind::EmptyCodeBlock.is_code_block());
    assert!(!ElementKind::Quote.is_code_block());
    // The language label of an empty block sits on its fence.
    let m = parse("```sh\n```");
    assert!(m.decos.contains(&Deco::CodeLang {
        line: 0,
        fence: 0,
        lang: "sh".into()
    }));
}

/// Where the list markers start, by line.
fn list_markers(m: &Model) -> Vec<Pos> {
    m.styles
        .iter()
        .filter(|(s, _)| *s == Style::ListMarker)
        .map(|(_, r)| r.start)
        .collect()
}

fn has_heading(m: &Model) -> bool {
    m.elements.iter().any(|e| e.kind == ElementKind::Heading)
}

#[test]
fn an_empty_nested_item_is_a_list_item_not_a_setext_underline() {
    // Spec §20: Enter then Tab under `- a` gives `  - `,
    // which CommonMark reads as an underline making `a` a heading.
    for s in ["- a\n  - \n", "- a\n  -\n", "- a\n  -   \n"] {
        let m = parse(s);
        assert!(!has_heading(&m), "{s:?}");
        assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 2)], "{s:?}");
        let bullets: Vec<(Pos, u8)> = m
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Bullet { at, depth } => Some((*at, *depth)),
                _ => None,
            })
            .collect();
        assert_eq!(bullets, [(Pos::new(0, 0), 0), (Pos::new(1, 2), 1)], "{s:?}");
        let items = m
            .elements
            .iter()
            .filter(|e| e.kind == ElementKind::ListItem)
            .count();
        assert_eq!(items, 2, "{s:?}");
    }
    // Deeper: under a nested item.
    let m = parse("- a\n  - b\n    - \n");
    assert!(!has_heading(&m));
    assert_eq!(
        list_markers(&m),
        [Pos::new(0, 0), Pos::new(1, 2), Pos::new(2, 4)]
    );
}

#[test]
fn an_empty_nested_item_folded_into_the_text_is_a_list_item() {
    // An empty item can't interrupt a paragraph, so CommonMark reads these
    // as the parent item's text.
    let m = parse("- a\n  * \n");
    assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 2)]);
    let m = parse("1. a\n   1. \n");
    assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 3)]);
    let m = parse("- [ ] a\n  - \n");
    assert!(!has_heading(&m));
    assert!(list_markers(&m).contains(&Pos::new(1, 2)));
    let m = parse("> - a\n>   - \n");
    assert!(!has_heading(&m));
    assert!(list_markers(&m).contains(&Pos::new(1, 4)));
}

#[test]
fn setext_headings_outside_lists_are_unchanged() {
    for s in ["a\n---\n", "a\n-\n", "a\n- \n", "> a\n> -\n"] {
        let m = parse(s);
        assert!(has_heading(&m), "{s:?}");
        assert!(list_markers(&m).is_empty(), "{s:?}");
    }
    // In a list item, a longer underline is still an underline, and text
    // after a marker is text.
    assert!(has_heading(&parse("- a\n  ---\n")));
    let m = parse("- a\n  -x\n");
    assert_eq!(list_markers(&m), [Pos::new(0, 0)]);
}

#[test]
fn an_empty_nested_item_in_a_tab_indented_list_is_a_list_item() {
    // N2: a tab reaches the item's text column (columns, not bytes).
    for s in ["- a\n\t-\n", "- a\n\t- \n", "1. a\n\t1.\n"] {
        let m = parse(s);
        assert!(!has_heading(&m), "{s:?}");
        assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 1)], "{s:?}");
    }
}

#[test]
fn a_lone_non_ascii_character_under_a_list_item_does_not_panic() {
    // The lone-marker check sliced a byte count inside a
    // multi-byte character.
    for s in [
        "- a\n  é\n",
        "- a\n  日\n",
        "- Shopping\n  😀\n",
        "- a\n  b\n  →\n",
    ] {
        let m = parse(s);
        assert_eq!(list_markers(&m), [Pos::new(0, 0)], "{s:?}");
    }
}

#[test]
fn a_table_knows_its_start_column_after_a_list_marker_or_quote() {
    let col = |text: &str| {
        parse(text)
            .widgets
            .iter()
            .find_map(|w| match w {
                Widget::Table { start_col, .. } => Some(*start_col),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(col("| a | b |\n|---|---|\n"), 0);
    assert_eq!(col("- | a | b |\n  |---|---|\n  | 1 | 2 |\n"), 2);
    assert_eq!(col("1. | a | b |\n   |---|---|\n"), 3);
    assert_eq!(col("> | a | b |\n> |---|---|\n"), 2);
    assert_eq!(col("> - | a | b |\n>   |---|---|\n"), 4);
    // A tab after the marker: the column is a byte column, at the pipe.
    assert_eq!(col("-\t| a | b |\n\t|---|---|\n"), 2);
}

/// ED-23: an image's alt text, for a screen reader: the Markdown alt or the
/// embed's alias, without Obsidian's size hint; none when only a size (or
/// nothing) is given.
#[test]
fn images_keep_their_alt_text_without_the_size_hint() {
    let alts: Vec<Option<String>> = parse(
        "![Network diagram|380](a.png)\n\n![](b.png)\n\n![[c.png|Rack photo]]\n\n![[d.png|300x200]]\n\n![|200](e.png)\n\n![[f.png]]",
    )
    .widgets
    .iter()
    .filter_map(|w| match w {
        Widget::Image { alt, .. } => Some(alt.clone()),
        _ => None,
    })
    .collect();
    assert_eq!(
        alts,
        [
            Some("Network diagram".to_string()),
            None,
            Some("Rack photo".to_string()),
            None,
            None,
            None,
        ]
    );
}

#[test]
fn bmp_embed_is_an_image_like_the_vault_says() {
    let m = parse("![[scan.bmp]]");
    assert!(
        matches!(&m.widgets[..], [Widget::Image { source: ImageSource::Embed(s), .. }] if s == "scan.bmp"),
        "{:?}",
        m.widgets
    );
}

#[test]
fn no_tags_inside_html() {
    for src in [
        "<!-- #draft -->\n",
        "<span style=\"color: #ff0000\">x</span>\n",
        "<pre>\n#inpre\n</pre>\n",
    ] {
        assert!(parse(src).tags.is_empty(), "{src:?}");
    }
    assert_eq!(parse("text #real\n").tags.len(), 1);
}

fn embed_cols(src: &str) -> Vec<(i32, i32, i32)> {
    parse(src)
        .embeds
        .iter()
        .map(|r| {
            assert_eq!(r.start.line, r.end.line, "{src:?}");
            (r.start.line, r.start.col, r.end.col)
        })
        .collect()
}

#[test]
fn embeds_are_in_the_model() {
    assert_eq!(
        embed_cols("see ![[Note]] and ![[a.png|200]]."),
        [(0, 4, 13), (0, 18, 32)]
    );
    assert_eq!(embed_cols("[[Note]] is a link, not an embed"), []);
    assert_eq!(embed_cols("an unclosed ![[Note"), []);
    // Columns are bytes.
    assert_eq!(embed_cols("café ![[Ünï]]"), [(0, 6, 16)]);
    assert_eq!(
        embed_cols("one\n![[a.png]]\n\n- ![[B]]"),
        [(1, 0, 10), (3, 2, 8)]
    );
}

#[test]
fn embeds_in_tables_quotes_and_with_headings_are_in_the_model() {
    // A table cell shows raw text; Obsidian writes a sized image as `\|200`.
    assert_eq!(
        embed_cols("| a | b |\n|---|---|\n| ![[x.png\\|200]] | ![[n]] |"),
        [(2, 2, 17), (2, 20, 26)]
    );
    assert_eq!(
        embed_cols("| ![[x.png]] | z |\n|---|---|\n| 1 | 2 |"),
        [(0, 2, 12)]
    );
    // After a quote's own prefix.
    assert_eq!(embed_cols("> see ![[n]]"), [(0, 6, 12)]);
    assert_eq!(
        embed_cols("> | ![[x.png\\|20]] |\n> |---|\n> | z |"),
        [(0, 4, 18)]
    );
    assert_eq!(
        embed_cols("![[x#h]] and ![[y#^b]]"),
        [(0, 0, 8), (0, 13, 22)]
    );
}
