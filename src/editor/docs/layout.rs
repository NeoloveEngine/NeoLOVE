use super::highlight::Highlighter;
use super::markdown::{Block, Page, Span};
use crate::editor::ui::{Painter, Rect, Rgba, Theme, readable_text_color};

const BODY: f32 = 15.0;

pub(super) enum Paint {
    Text {
        text: String,
        size: f32,
        color: Rgba,
        link: Option<String>,
        inline_code: bool,
    },
    Background {
        color: Rgba,
        radius: f32,
    },
    Copy {
        block: usize,
    },
}

pub(super) struct Item {
    pub(super) rect: Rect,
    pub(super) paint: Paint,
}

pub(super) struct Layout {
    pub(super) items: Vec<Item>,
    pub(super) offsets: Vec<f32>,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Layout {
    pub(super) fn new(page: &Page, painter: &Painter<'_>, theme: &Theme, width: f32) -> Self {
        let mut self_ = Self {
            items: Vec::new(),
            offsets: Vec::new(),
            width,
            height: 26.0,
        };
        for (block_index, block) in page.blocks.iter().enumerate() {
            self_.offsets.push(self_.height);
            match block {
                Block::Heading { level, spans } => {
                    let size = match level {
                        1 => 31.0,
                        2 => 23.0,
                        3 => 19.0,
                        _ => 16.0,
                    };
                    if *level > 1 {
                        self_.height += 13.0;
                    }
                    let (items, height) =
                        wrap(painter, theme, theme.viewport_bg, spans, size, width);
                    self_.append(items, 0.0, self_.height);
                    self_.height += height + 10.0;
                }
                Block::Paragraph {
                    spans,
                    depth,
                    quote,
                } => {
                    let indent = (*depth as f32 * 17.0).min(width * 0.33);
                    let (items, height) = wrap(
                        painter,
                        theme,
                        theme.viewport_bg,
                        spans,
                        BODY,
                        width - indent,
                    );
                    if *quote {
                        self_.background(
                            Rect::new(indent - 12.0, self_.height, 2.0, height),
                            theme.border,
                            1.0,
                        );
                    }
                    self_.append(items, indent, self_.height);
                    self_.height += height + if *depth > 0 { 5.0 } else { 12.0 };
                }
                Block::Code { language, text } => {
                    let top = self_.height;
                    let mut y = top + 38.0;
                    let mut items = Vec::new();
                    if !language.is_empty() && language != "text" {
                        let label = language.split_whitespace().next().unwrap_or(language);
                        let label = match label {
                            "luau" => "Luau",
                            "python" | "py" => "Python",
                            "csharp" | "cs" => "C#",
                            "javascript" | "js" => "JavaScript",
                            "typescript" | "ts" => "TypeScript",
                            "glsl" => "GLSL",
                            "rust" | "rs" => "Rust",
                            "c" => "C",
                            "cpp" | "cxx" => "C++",
                            "sh" | "bash" | "shell" => "Shell",
                            "json" => "JSON",
                            "toml" => "TOML",
                            label => label,
                        };
                        items.push(text_item(
                            label,
                            14.0,
                            top + 10.0,
                            width - 96.0,
                            12.0,
                            readable_text_color(theme.panel_alt, theme.text_dim),
                            None,
                            false,
                        ));
                    }
                    let mut highlighter = Highlighter::new(language);
                    for line in text.trim_end_matches('\n').lines() {
                        let expanded;
                        let line = if line.contains('\t') {
                            expanded = line.replace('\t', "    ");
                            &expanded
                        } else {
                            line
                        };
                        let mut x = 14.0;
                        let right = width - 14.0;
                        for (token, kind) in highlighter.line(line) {
                            for (slice, measured) in chunks(painter, token, 13.0, width - 28.0) {
                                if x > 14.0 && x + measured > right {
                                    x = 14.0;
                                    y += 18.0;
                                }
                                items.push(text_item(
                                    slice,
                                    x,
                                    y,
                                    measured,
                                    13.0,
                                    kind.color(theme),
                                    None,
                                    false,
                                ));
                                x += measured;
                            }
                        }
                        y += 18.0;
                    }
                    self_.background(
                        Rect::new(0.0, top, width, y - top + 10.0),
                        theme.panel_alt,
                        theme.corner_radius,
                    );
                    self_.items.extend(items);
                    self_.items.push(Item {
                        rect: Rect::new(width - 78.0, top + 5.0, 70.0, 26.0),
                        paint: Paint::Copy { block: block_index },
                    });
                    self_.height = y + 23.0;
                }
                Block::Table(rows) => {
                    self_.table(painter, theme, rows);
                    self_.height += 14.0;
                }
                Block::Rule => {
                    self_.background(
                        Rect::new(0.0, self_.height + 6.0, width, 1.0),
                        theme.border,
                        0.0,
                    );
                    self_.height += 16.0;
                }
            }
        }
        self_.height += 24.0;
        self_
    }

    fn table(&mut self, painter: &Painter<'_>, theme: &Theme, rows: &[Vec<Vec<Span>>]) {
        let count = rows.iter().map(Vec::len).max().unwrap_or(0);
        if count == 0 {
            return;
        }
        // Give explanatory columns more room than identifier columns while
        // keeping every column readable at the minimum window size.
        let mut weights = vec![1.0f32; count];
        for row in rows {
            for (column, cell) in row.iter().enumerate() {
                let len: usize = cell.iter().map(|span| span.text.chars().count()).sum();
                weights[column] = weights[column].max((len as f32).sqrt().clamp(5.0, 16.0));
            }
        }
        let total: f32 = weights.iter().sum();
        let base = self.width / count as f32;
        let column_widths: Vec<_> = weights
            .iter()
            .map(|weight| base * 0.55 + self.width * 0.45 * weight / total)
            .collect();
        for (row_index, row) in rows.iter().enumerate() {
            let color = match row_index {
                0 => theme.header,
                n if n % 2 == 0 => theme.panel,
                _ => theme.viewport_bg,
            };
            let mut x = 0.0;
            let mut height: f32 = 29.0;
            let mut columns = Vec::new();
            for (cell, width) in row.iter().zip(&column_widths) {
                let (items, h) = wrap(painter, theme, color, cell, 13.0, width - 14.0);
                height = height.max(h + 13.0);
                columns.push((x, items));
                x += width;
            }
            let y = self.height;
            self.background(Rect::new(0.0, y, self.width, height), color, 0.0);
            self.background(
                Rect::new(0.0, y + height - 1.0, self.width, 1.0),
                theme.border,
                0.0,
            );
            for (x, items) in columns {
                self.append(items, x + 7.0, y + 6.0);
            }
            self.height += height;
        }
    }

    fn append(&mut self, mut items: Vec<Item>, x: f32, y: f32) {
        for item in &mut items {
            item.rect.x += x;
            item.rect.y += y;
        }
        self.items.extend(items);
    }

    fn background(&mut self, rect: Rect, color: Rgba, radius: f32) {
        self.items.push(Item {
            rect,
            paint: Paint::Background { color, radius },
        });
    }
}

fn wrap(
    painter: &Painter<'_>,
    theme: &Theme,
    background: Rgba,
    spans: &[Span],
    size: f32,
    width: f32,
) -> (Vec<Item>, f32) {
    let mut items = Vec::new();
    let mut x = 0.0;
    let mut y = 0.0;
    let step = size * 1.47;
    let width = width.max(12.0);
    let space = painter.text_width(" ", size);
    for span in spans {
        let color = if span.link.is_some() {
            readable_text_color(background, theme.accent)
        } else {
            theme.text
        };
        let font_size = if span.emphasis && size <= BODY {
            size + 0.35
        } else {
            size
        };
        for piece in span.text.split_inclusive(char::is_whitespace) {
            let word = piece.trim_end_matches(char::is_whitespace);
            if !word.is_empty() {
                let word_width = painter.text_width(word, font_size);
                if x > 0.0 && x + word_width > width {
                    x = 0.0;
                    y += step;
                }
                for (chunk, chunk_width) in chunks(painter, word, font_size, width) {
                    if x > 0.0 && x + chunk_width > width {
                        x = 0.0;
                        y += step;
                    }
                    items.push(text_item(
                        chunk,
                        x,
                        y,
                        chunk_width,
                        font_size,
                        color,
                        span.link.as_deref(),
                        span.code && size <= BODY,
                    ));
                    x += chunk_width;
                }
            }
            if piece.ends_with('\n') {
                x = 0.0;
                y += step;
            } else if piece.len() != word.len() && x > 0.0 {
                x += space;
            }
        }
    }
    (items, y + step)
}

fn chunks<'a>(painter: &Painter<'_>, text: &'a str, size: f32, width: f32) -> Vec<(&'a str, f32)> {
    let text_width = painter.text_width(text, size);
    if text_width <= width {
        return vec![(text, text_width)];
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    for (i, ch) in text.char_indices() {
        let mut encoded = [0; 4];
        let glyph_width = painter.text_width(ch.encode_utf8(&mut encoded), size);
        if i > start && used + glyph_width > width {
            chunks.push((&text[start..i], used));
            start = i;
            used = 0.0;
        }
        used += glyph_width;
    }
    chunks.push((&text[start..], used));
    chunks
}

fn text_item(
    value: &str,
    x: f32,
    y: f32,
    width: f32,
    size: f32,
    color: Rgba,
    link: Option<&str>,
    inline_code: bool,
) -> Item {
    Item {
        rect: Rect::new(x, y, width, size * 1.47),
        paint: Paint::Text {
            text: value.to_owned(),
            size,
            color,
            link: link.map(str::to_owned),
            inline_code,
        },
    }
}
