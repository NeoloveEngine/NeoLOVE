//! Shared offline documentation catalog for the editor and MCP server.
pub(crate) struct SourcePage {
    pub(crate) slug: &'static str,
    pub(crate) title: &'static str,
    pub(crate) body: &'static str,
}

const INDIVIDUAL_PAGES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/manual_sources.rs"));
const GUIDES: &[(&str, &str, &str)] = &[
    (
        "mesh-material-controls",
        "MeshRenderer3D material controls",
        include_str!("../docs/mesh-material-controls.md"),
    ),
    (
        "pathfinding",
        "Pathfinding in 2D and 3D",
        include_str!("../docs/pathfinding.md"),
    ),
    (
        "windows-and-viewports",
        "Windows and Viewport2D",
        include_str!("../docs/windows-and-viewports.md"),
    ),
    (
        "platform-diagnostics",
        "Platform APIs and diagnostics",
        include_str!("../docs/platform-diagnostics.md"),
    ),
    (
        "writing-documentation",
        "Writing engine documentation",
        include_str!("../docs/writing-documentation.md"),
    ),
];

pub(crate) fn pages() -> Vec<SourcePage> {
    let mut pages: Vec<_> = INDIVIDUAL_PAGES
        .iter()
        .map(|&(slug, source)| parse_page(slug, source))
        .collect();
    pages.extend(
        GUIDES
            .iter()
            .map(|&(slug, title, body)| SourcePage { slug, title, body }),
    );
    pages
}

/// A standalone page normally needs only a filename and level-one heading.
/// An optional leading page marker can provide a shorter navigation title.
fn parse_page(slug: &'static str, source: &'static str) -> SourcePage {
    let source = source.trim_start();
    let (first, rest) = source.split_once('\n').unwrap_or((source, ""));
    if let Some((marker_slug, title)) = first
        .trim()
        .strip_prefix("<!-- page: ")
        .and_then(|line| line.strip_suffix(" -->"))
        .and_then(|header| header.split_once(" | "))
    {
        debug_assert_eq!(slug, marker_slug, "manual page marker must match filename");
        return SourcePage {
            slug,
            title,
            body: rest,
        };
    }

    let title = first.trim().strip_prefix("# ").unwrap_or(slug);
    SourcePage {
        slug,
        title,
        body: source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn plain_markdown_and_explicit_titles_are_supported() {
        let plain = parse_page("example", "# Example title\n\nHello.");
        assert_eq!(plain.title, "Example title");
        assert!(plain.body.starts_with("# Example title"));
        let labelled = parse_page(
            "example",
            "<!-- page: example | Short -->\n# Example title\n\n```md\n<!-- page: literal | Literal -->\n```",
        );
        assert_eq!(labelled.title, "Short");
        assert!(labelled.body.contains("page: literal"));
        for &(slug, source) in INDIVIDUAL_PAGES {
            let page = parse_page(slug, source);
            assert!(
                page.body.trim_start().starts_with("# "),
                "{slug} is missing a page heading"
            );
        }
        let mut slugs = HashSet::new();
        for page in super::pages() {
            assert!(slugs.insert(page.slug), "duplicate page: {}", page.slug);
            assert!(!page.body.trim().is_empty(), "empty page: {}", page.slug);
        }
    }
}
