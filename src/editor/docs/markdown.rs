use super::definitions;
use crate::ProjectLanguage;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::mem;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    GettingStarted,
    Editor,
    Components,
    Tutorials,
    Scripting,
    Rendering,
    Platform,
}

impl Group {
    pub(super) const ALL: [Self; 7] = [
        Self::GettingStarted,
        Self::Editor,
        Self::Components,
        Self::Tutorials,
        Self::Scripting,
        Self::Rendering,
        Self::Platform,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::GettingStarted => "Getting started",
            Self::Editor => "Visual editor",
            Self::Components => "Components",
            Self::Tutorials => "How-to guides",
            Self::Scripting => "Scripting and API",
            Self::Rendering => "Rendering",
            Self::Platform => "Platforms and tools",
        }
    }

    fn for_page(id: &str) -> Self {
        match id {
            id if id.starts_with("component-") => Self::Components,
            id if id.starts_with("tutorial-")
                || id.starts_with("recipe-")
                || matches!(id, "pathfinding" | "javascript-typescript-samples") =>
            {
                Self::Tutorials
            }
            "overview"
            | "install"
            | "quick-start"
            | "project-layout"
            | "project-config"
            | "programming-languages" => Self::GettingStarted,
            "editor" | "editor-files" | "inspector" | "packages" | "plugins" => Self::Editor,
            "core" | "rendering-3d" | "layout-effects" | "text" | "ui-components"
            | "image-components" | "spritebox" | "physics" | "physics-runtime" => Self::Components,
            "shaders" | "gpu" | "lighting" | "rendering" | "performance" | "mesh-material-controls" => {
                Self::Rendering
            }
            "builds"
            | "cli"
            | "web"
            | "android"
            | "ios"
            | "platform"
            | "mcp"
            | "troubleshooting"
            | "platform-diagnostics"
            | "writing-documentation"
            | "windows-and-viewports" => Self::Platform,
            _ => Self::Scripting,
        }
    }
}

pub(super) struct Manual {
    pub(super) pages: Vec<Page>,
}

pub(super) struct Page {
    pub(super) slug: &'static str,
    pub(super) title: &'static str,
    pub(super) group: Group,
    pub(super) sections: Vec<Section>,
    pub(super) blocks: Vec<Block>,
    search_text: String,
}

pub(super) struct Section {
    pub(super) title: String,
    pub(super) block: usize,
    pub(super) level: usize,
    slug: String,
    search_text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) struct Location {
    pub(super) page: usize,
    pub(super) section: Option<usize>,
}

#[derive(Clone, Default)]
pub(super) struct Span {
    pub(super) text: String,
    pub(super) code: bool,
    pub(super) emphasis: bool,
    pub(super) link: Option<String>,
}

#[derive(Clone)]
pub(super) enum Block {
    Heading {
        level: usize,
        spans: Vec<Span>,
    },
    Paragraph {
        spans: Vec<Span>,
        depth: usize,
        quote: bool,
    },
    Code {
        language: String,
        text: String,
    },
    Table(Vec<Vec<Vec<Span>>>),
    Rule,
}

impl Manual {
    pub(super) fn load(language: ProjectLanguage) -> Self {
        let pages = crate::manual_source::pages()
            .into_iter()
            .map(|page| Page::parse(page.slug, page.title, page.body, language))
            .collect();
        Self { pages }
    }

    pub(super) fn translate_location(&self, location: Location, previous: &Self) -> Location {
        let section = location.section.and_then(|index| {
            let slug = &previous.pages[location.page].sections[index].slug;
            self.pages[location.page]
                .sections
                .iter()
                .position(|section| section.slug == *slug)
        });
        Location {
            page: location.page,
            section,
        }
    }

    pub(super) fn search(&self, query: &str) -> Vec<Location> {
        let query = query.trim().to_lowercase();
        let component_query = query.strip_prefix("core.").unwrap_or(&query);
        let words: Vec<_> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let contains = |text: &str| words.iter().all(|word| text.contains(word));
        let mut hits = Vec::new();
        for (page, article) in self.pages.iter().enumerate() {
            let title = article.title.to_lowercase();
            let exact_page =
                title == query || (article.group == Group::Components && title == component_query);
            if exact_page || contains(&title) {
                hits.push((
                    if exact_page { 0 } else { 2 },
                    Location {
                        page,
                        section: None,
                    },
                ));
            }
            let mut found_section = false;
            for (section, heading) in article.sections.iter().enumerate() {
                let title = heading.title.to_lowercase();
                if heading.level > 1 && contains(&title) {
                    let exact = title == query || title.strip_prefix("core.") == Some(&query);
                    hits.push((
                        if exact { 1 } else { 2 },
                        Location {
                            page,
                            section: Some(section),
                        },
                    ));
                    found_section = true;
                } else if heading.level > 1 && contains(&heading.search_text) {
                    hits.push((
                        3,
                        Location {
                            page,
                            section: Some(section),
                        },
                    ));
                    found_section = true;
                }
            }
            if !found_section && !exact_page && !contains(&title) && contains(&article.search_text)
            {
                hits.push((
                    4,
                    Location {
                        page,
                        section: None,
                    },
                ));
            }
        }
        hits.sort_by_key(|(rank, location)| (*rank, location.page, location.section));
        hits.into_iter().map(|(_, hit)| hit).collect()
    }

    pub(super) fn link(&self, current_page: usize, href: &str) -> Option<Location> {
        if href.contains("://") {
            return None;
        }
        let (path, anchor) = href.split_once('#').unwrap_or((href, ""));
        let find_section = |page: usize| {
            let article = &self.pages[page];
            if article.slug == anchor {
                return Some(Location {
                    page,
                    section: None,
                });
            }
            article
                .sections
                .iter()
                .position(|section| section.slug == anchor)
                .map(|section| Location {
                    page,
                    section: Some(section),
                })
        };
        if path.is_empty() {
            if anchor.is_empty() {
                return Some(Location::default());
            }
            if let Some(page) = self.pages.iter().position(|page| page.slug == anchor) {
                return Some(Location {
                    page,
                    section: None,
                });
            }
            return find_section(current_page)
                .or_else(|| (0..self.pages.len()).find_map(find_section));
        }
        let slug = path.rsplit('/').next()?.strip_suffix(".md")?;
        let page = self.pages.iter().position(|article| article.slug == slug)?;
        if anchor.is_empty() {
            Some(Location {
                page,
                section: None,
            })
        } else {
            find_section(page)
        }
    }
}

impl Page {
    fn parse(
        slug: &'static str,
        title: &'static str,
        source: &str,
        language: ProjectLanguage,
    ) -> Self {
        let source = normalize_directives(&definitions::localize(source, language), language);
        let mut page = Self {
            slug,
            title,
            group: Group::for_page(slug),
            sections: Vec::new(),
            blocks: Vec::new(),
            search_text: source.to_lowercase(),
        };
        let mut spans = Vec::new();
        let mut emphasis = 0usize;
        let mut link: Option<String> = None;
        let mut code: Option<(String, String)> = None;
        let mut table = Vec::new();
        let mut cells = Vec::new();
        let mut lists: Vec<Option<u64>> = Vec::new();
        let mut quotes = 0usize;
        let paragraph = |blocks: &mut Vec<_>, spans: &mut Vec<_>, lists: &[Option<u64>], quotes| {
            if !spans.is_empty() {
                blocks.push(Block::Paragraph {
                    spans: mem::take(spans),
                    depth: lists.len() + quotes,
                    quote: quotes > 0,
                });
            }
        };

        let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        for event in Parser::new_ext(&source, options) {
            match event {
                Event::Start(Tag::CodeBlock(kind)) => {
                    let language = match kind {
                        CodeBlockKind::Fenced(tag) => tag.into_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    code = Some((language, String::new()));
                }
                Event::End(TagEnd::CodeBlock) => {
                    if let Some((language, text)) = code.take() {
                        page.blocks.push(Block::Code { language, text });
                    }
                }
                Event::End(TagEnd::Heading(level)) => {
                    let title: String =
                        spans.iter().map(|span: &Span| span.text.as_str()).collect();
                    let base = anchor(&title);
                    let mut slug = base.clone();
                    let mut suffix = 1;
                    while page.sections.iter().any(|section| section.slug == slug) {
                        slug = format!("{base}-{suffix}");
                        suffix += 1;
                    }
                    let level = level as usize;
                    page.sections.push(Section {
                        title,
                        slug,
                        block: page.blocks.len(),
                        level,
                        search_text: String::new(),
                    });
                    page.blocks.push(Block::Heading {
                        level,
                        spans: mem::take(&mut spans),
                    });
                }
                Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                    paragraph(&mut page.blocks, &mut spans, &lists, quotes);
                }
                Event::Start(Tag::List(start)) => {
                    paragraph(&mut page.blocks, &mut spans, &lists, quotes);
                    lists.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                }
                Event::Start(Tag::Item) => {
                    let text = if let Some(Some(next)) = lists.last_mut() {
                        let number = format!("{next}. ");
                        *next += 1;
                        number
                    } else {
                        "•  ".to_owned()
                    };
                    spans.push(Span {
                        text,
                        ..Span::default()
                    });
                }
                Event::Start(Tag::BlockQuote(_)) => quotes += 1,
                Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
                Event::Start(Tag::Strong | Tag::Emphasis) => emphasis += 1,
                Event::End(TagEnd::Strong | TagEnd::Emphasis) => emphasis -= 1,
                Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url.into_string()),
                Event::End(TagEnd::Link) => link = None,
                Event::End(TagEnd::TableCell) => cells.push(mem::take(&mut spans)),
                Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                    table.push(mem::take(&mut cells))
                }
                Event::End(TagEnd::Table) => page.blocks.push(Block::Table(mem::take(&mut table))),
                Event::Rule => page.blocks.push(Block::Rule),
                Event::TaskListMarker(checked) => spans.push(Span {
                    text: if checked { "[x] " } else { "[ ] " }.into(),
                    ..Span::default()
                }),
                Event::Text(text) => {
                    if let Some((_, content)) = code.as_mut() {
                        content.push_str(&text);
                    } else {
                        spans.push(Span {
                            text: text.into_string(),
                            code: false,
                            emphasis: emphasis > 0,
                            link: link.clone(),
                        });
                    }
                }
                Event::Code(text) => spans.push(Span {
                    text: definitions::localize_code(text.into_string(), language),
                    code: true,
                    emphasis: emphasis > 0,
                    link: link.clone(),
                }),
                Event::SoftBreak | Event::HardBreak => spans.push(Span {
                    text: if matches!(event, Event::SoftBreak) {
                        " "
                    } else {
                        "\n"
                    }
                    .into(),
                    ..Span::default()
                }),
                _ => {}
            }
        }
        for index in 0..page.sections.len() {
            let start = page.sections[index].block;
            let end = page
                .sections
                .get(index + 1)
                .map_or(page.blocks.len(), |section| section.block);
            let mut text = String::new();
            for block in &page.blocks[start..end] {
                match block {
                    Block::Heading { spans, .. } | Block::Paragraph { spans, .. } => {
                        for span in spans {
                            text.push_str(&span.text);
                        }
                    }
                    Block::Code { text: code, .. } => text.push_str(code),
                    Block::Table(rows) => {
                        for span in rows.iter().flatten().flatten() {
                            text.push_str(&span.text);
                            text.push(' ');
                        }
                    }
                    Block::Rule => {}
                }
                text.push(' ');
            }
            page.sections[index].search_text = text.to_lowercase();
        }
        page
    }
}

fn anchor(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter_map(|ch| match ch {
            ' ' => Some('-'),
            '_' | '-' => Some(ch),
            ch if ch.is_alphanumeric() => Some(ch),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Fence(Option<(char, usize)>);

impl Fence {
    // Returns true for the opening/closing marker and every line inside it.
    fn contains(&mut self, line: &str) -> bool {
        let marker = line.chars().next().filter(|ch| matches!(ch, '`' | '~'));
        if let Some(ch) = marker {
            let count = line.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                if self.0.is_none() {
                    self.0 = Some((ch, count));
                } else if let Some((active, length)) = self.0
                    && active == ch
                    && count >= length
                    && line[count..].trim().is_empty()
                {
                    self.0 = None;
                }
                return true;
            }
        }
        self.0.is_some()
    }
}

fn take_language_example(
    lines: &mut std::str::Lines<'_>,
    language: ProjectLanguage,
) -> Option<String> {
    // Shared introduction before the first language heading, the reader's
    // branch, and the Luau branch as a labelled fallback when the group has
    // no example in the reader's language. Groups without either (guides
    // comparing specific languages) keep all their tabs.
    let mut shared = String::new();
    let mut selected = String::new();
    let mut fallback: Option<(ProjectLanguage, String)> = None;
    let mut fence = Fence::default();
    let mut nesting = 0;
    let mut found = false;
    let mut branch: Option<ProjectLanguage> = None;
    for line in lines {
        let trimmed = line.trim();
        if !fence.contains(trimmed) {
            if trimmed == ":::" {
                if nesting == 0 {
                    if found {
                        return Some(shared + &selected);
                    }
                    let (other, text) = fallback?;
                    return Some(format!(
                        "{shared}\n*No {} example here; shown in {}.*\n\n{text}",
                        language.label(),
                        other.label()
                    ));
                }
                nesting -= 1;
            } else if trimmed.starts_with(":::") {
                nesting += 1;
            } else if nesting == 0
                && let Some(label) = trimmed.strip_prefix("== ")
            {
                // Leave platform choices and other non-language groups intact.
                let next = ProjectLanguage::parse(label).ok()?;
                found |= next == language;
                if next == ProjectLanguage::Luau {
                    fallback = Some((next, String::new()));
                }
                branch = Some(next);
                continue;
            }
        }
        let target = match branch {
            None => &mut shared,
            Some(current) if current == language => &mut selected,
            Some(current) => match &mut fallback {
                Some((first, text)) if *first == current => text,
                _ => continue,
            },
        };
        target.push_str(line);
        target.push('\n');
    }
    None
}

// Pick the project's example when this tab group has one. Keep the shared
// reference, platform tabs and examples for specialized language guides.
fn normalize_directives(source: &str, language: ProjectLanguage) -> String {
    let mut output = String::with_capacity(source.len());
    let mut fence = Fence::default();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if !fence.contains(trimmed) {
            if trimmed == "::: tabs" {
                let mut rest = lines.clone();
                if let Some(example) = take_language_example(&mut rest, language) {
                    lines = rest;
                    output.push('\n');
                    output.push_str(&normalize_directives(&example, language));
                    output.push('\n');
                    continue;
                }
            }
            if let Some(label) = trimmed.strip_prefix("== ") {
                let code_tag = ProjectLanguage::parse(label).map_or("", ProjectLanguage::code_tag);
                if !code_tag.is_empty()
                    && lines
                        .clone()
                        .find(|next| !next.trim().is_empty())
                        .is_some_and(|next| next.trim().strip_prefix("```") == Some(code_tag))
                {
                    output.push('\n');
                    continue;
                }
                output.push_str("\n**");
                output.push_str(label);
                output.push_str("**\n\n");
                continue;
            }
            if let Some(directive) = trimmed.strip_prefix(":::") {
                let directive = directive.trim();
                if !directive.is_empty() && directive != "tabs" {
                    let (kind, label) = directive.split_once(' ').unwrap_or((directive, ""));
                    let title = match kind {
                        "warning" => "Warning",
                        "tip" => "Tip",
                        "info" => "Note",
                        _ => "Details",
                    };
                    output.push_str("\n**");
                    if label.is_empty() {
                        output.push_str(title);
                    } else {
                        output.push_str(label);
                    }
                    output.push_str("**\n\n");
                } else {
                    output.push('\n');
                }
                continue;
            }
        }
        output.push_str(line);
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manual_indexes_components_and_resolves_cross_article_links() {
        let manual = Manual::load(ProjectLanguage::Luau);
        let hit = manual.search("Sprite2D")[0];
        let page = &manual.pages[hit.page];
        assert_eq!(page.slug, "component-sprite2d");
        assert_eq!(hit.section, None);
        assert!(page.group == Group::Components);
        let link = manual.link(hit.page, "#anti-aliasing").unwrap();
        assert_eq!(manual.pages[link.page].slug, "rendering");
        let guide = manual
            .link(hit.page, "docs/windows-and-viewports.md#viewport2d")
            .unwrap();
        assert_eq!(manual.pages[guide.page].slug, "windows-and-viewports");
        assert!(guide.section.is_some());
        assert!(manual.search("no_such_component_12345").is_empty());
    }

    #[test]
    fn each_editor_component_has_a_page_and_language_example() {
        for language in ProjectLanguage::ALL {
            let manual = Manual::load(language);
            for name in crate::scene::CORE_COMPONENTS
                .iter()
                .chain(crate::scene::ADVANCED_COMPONENTS)
            {
                let slug = format!("component-{}", name.to_lowercase());
                let page = manual
                    .pages
                    .iter()
                    .find(|page| page.slug == slug)
                    .unwrap_or_else(|| panic!("missing component page: {name}"));
                assert!(page.group == Group::Components);
                assert!(
                    page.blocks.iter().any(|block| matches!(block,
                        Block::Code { language: tag, .. } if tag == language.code_tag()
                    )),
                    "missing {} example on {name}",
                    language.label()
                );
            }
        }
    }

    #[test]
    fn section_search_finds_field_names_and_links_prefer_page_slugs() {
        let manual = Manual {
            pages: vec![
                Page::parse(
                    "overview",
                    "Overview",
                    "# Overview\n\n## component-example\n\nIntro",
                    ProjectLanguage::Luau,
                ),
                Page::parse(
                    "component-example",
                    "Example",
                    "# Example\n\n## Fields\n\n| Field | Default |\n|---|---|\n| velocity_y | 0 |\n",
                    ProjectLanguage::Luau,
                ),
            ],
        };
        assert_eq!(
            manual.search("core.Example")[0],
            Location {
                page: 1,
                section: None
            }
        );
        assert_eq!(
            manual.search("velocity_y")[0],
            Location {
                page: 1,
                section: Some(1)
            }
        );
        assert_eq!(
            manual.link(0, "#component-example"),
            Some(Location {
                page: 1,
                section: None
            })
        );
        assert_eq!(
            manual.link(0, "docs/manual/component-example.md#fields"),
            Some(Location {
                page: 1,
                section: Some(1)
            })
        );
        assert_eq!(
            manual.link(1, "overview.md"),
            Some(Location {
                page: 0,
                section: None
            })
        );
    }

    #[test]
    fn markdown_selects_the_language_tab_and_keeps_tables_and_literal_code() {
        let page = Page::parse(
            "test",
            "Test",
            "# Heading\n\n| A | B |\n|---|---|\n| a | `b` |\n\n::: tabs\n== Luau\n```luau\n-- == inside code\n```\n== Python\n```python\nprint(1)\n```\n:::\n",
            ProjectLanguage::Luau,
        );
        assert!(
            matches!(&page.blocks[1], Block::Table(rows) if rows.len() == 2 && rows[1][1][0].code)
        );
        assert!(page.blocks.iter().any(|block| matches!(block, Block::Code { language, text } if language == "luau" && text.contains("== inside code"))));
        assert!(
            !page
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Code { language, .. } if language == "python"))
        );
    }
    #[test]
    fn every_in_manual_anchor_link_resolves_in_every_language() {
        for language in ProjectLanguage::ALL {
            let manual = Manual::load(language);
            for (page, _) in manual.pages.iter().enumerate() {
                for anchor in [
                    "#native-code",
                    "#one-api-every-language",
                    "#inspector-and-behaviour-scripts",
                ] {
                    assert!(
                        manual.link(page, anchor).is_some(),
                        "{anchor} in {}",
                        language.label()
                    );
                }
            }
        }
        let mut missing = Vec::new();
        for language in ProjectLanguage::ALL {
            let manual = Manual::load(language);
            for (page_index, page) in manual.pages.iter().enumerate() {
                for block in &page.blocks {
                    let spans: Vec<&Span> = match block {
                        Block::Heading { spans, .. } | Block::Paragraph { spans, .. } => {
                            spans.iter().collect()
                        }
                        Block::Table(rows) => rows.iter().flatten().flatten().collect(),
                        _ => Vec::new(),
                    };
                    for link in spans.iter().filter_map(|span| span.link.as_deref()) {
                        let path = link.split('#').next().unwrap_or("");
                        let is_manual_page = path
                            .rsplit('/')
                            .next()
                            .and_then(|part| part.strip_suffix(".md"))
                            .is_some_and(|slug| {
                                manual.pages.iter().any(|candidate| candidate.slug == slug)
                            });
                        if (link.starts_with('#') || is_manual_page)
                            && manual.link(page_index, link).is_none()
                        {
                            missing.push(format!("{} ({}): {link}", page.slug, language.label()));
                        }
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "unresolved anchors: {missing:?}");
    }

    #[test]
    fn readers_never_see_unlabelled_definitions_or_examples_in_another_language() {
        for language in ProjectLanguage::ALL.into_iter().skip(1) {
            let mut stray = Vec::new();
            for page in &Manual::load(language).pages {
                // This guide is about writing pages, for every language.
                if page.slug == "writing-documentation" {
                    continue;
                }
                let mut before = String::new();
                for block in &page.blocks {
                    match block {
                        Block::Code { language: tag, .. }
                            if matches!(tag.as_str(), "luau" | "lua") && !before.contains("shown in Luau") =>
                        {
                            stray.push(page.slug)
                        }
                        Block::Paragraph { spans, .. } => {
                            before = spans.iter().map(|span| span.text.as_str()).collect();
                            assert!(!before.contains("Luau type notation"), "{}", page.slug);
                        }
                        _ => {}
                    }
                }
            }
            assert!(stray.is_empty(), "Luau shown to {} readers: {stray:?}", language.label());
        }
    }

    #[test]
    fn missing_language_tab_falls_back_to_one_labelled_example() {
        let source = "# H\n\n::: tabs\n== Luau\n```luau\nlocal a = 1\n```\n== Python\n```python\na = 1\n```\n:::\n\n::: tabs\n== Rust\n```rust\nlet a = 1;\n```\n:::\n";
        let page = Page::parse("h", "H", source, ProjectLanguage::Rust);
        let tags: Vec<&str> = page
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Code { language, .. } => Some(language.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(tags, ["luau", "rust"]);
        let page = Page::parse("h", "H", source, ProjectLanguage::Cpp);
        assert!(
            page.blocks.iter().all(
                |block| !matches!(block, Block::Code { language, .. } if language == "python")
            )
        );
    }

    #[test]
    fn bundled_quick_start_and_project_layout_follow_each_project_language() {
        for (language, types_file) in [
            (ProjectLanguage::Luau, "neolove_engine_api.d.luau"),
            (ProjectLanguage::Python, "neolove.pyi"),
            (ProjectLanguage::CSharp, "Engine.cs"),
            (ProjectLanguage::JavaScript, "neolove.d.ts"),
            (ProjectLanguage::TypeScript, "neolove.d.ts"),
        ] {
            let manual = Manual::load(language);
            let page = |slug| manual.pages.iter().find(|page| page.slug == slug).unwrap();
            let quick_start: Vec<_> = page("quick-start")
                .blocks
                .iter()
                .filter_map(|block| {
                    if let Block::Code { language, .. } = block {
                        ProjectLanguage::parse(language).ok()
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(quick_start, [language]);
            assert!(page("quick-start").blocks.iter().any(|block| matches!(block,
                Block::Code { language: tag, text }
                    if tag == "sh" && text.contains(&format!("--language {}", language.as_str()))
            )));
            let tree = page("project-layout")
                .blocks
                .iter()
                .find_map(|block| match block {
                    Block::Code { language, text } if language == "text" => Some(text),
                    _ => None,
                })
                .unwrap();
            assert!(tree.lines().any(|line| line.ends_with(language.entry())));
            assert!(tree.contains(types_file));
            assert!(
                !ProjectLanguage::ALL
                    .into_iter()
                    .any(|other| other != language
                        && tree.lines().any(|line| line.ends_with(other.entry())))
            );
            assert!(page("install").search_text.contains("windows powershell"));
            assert!(page("shaders").blocks.iter().any(|block| matches!(block,
                Block::Code { language, .. } if language == "glsl"
            )));
        }
    }

    #[test]
    fn language_specific_guides_keep_their_examples_when_no_tab_matches() {
        let source = "::: tabs\n== JavaScript\n```javascript\nconsole.log(1)\n```\n== TypeScript\n```typescript\nlet x: number = 1;\n```\n:::\n";
        let page = Page::parse("test", "Test", source, ProjectLanguage::Python);
        let languages: Vec<_> = page
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Code { language, .. } => Some(language.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(languages, ["javascript", "typescript"]);
    }
}
