//! Offline manual in the editor's native widget system.
mod definitions;
mod highlight;
mod layout;
mod markdown;

use super::app::HEADER_H;
use super::ui::{self, FrameInput, Painter, Rect, Theme, Ui, icon};
use crate::ProjectLanguage;
use layout::{Layout, Paint};
use markdown::{Block, Group, Location, Manual};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SEARCH_ID: &str = "docs-search";

fn manual(language: ProjectLanguage) -> &'static Manual {
    static MANUALS: [OnceLock<Manual>; ProjectLanguage::ALL.len()] =
        [const { OnceLock::new() }; ProjectLanguage::ALL.len()];
    MANUALS[language as usize].get_or_init(|| Manual::load(language))
}

#[derive(Default)]
pub(super) struct InputState {
    focus: Option<String>,
    buffer: String,
    cursor: usize,
    selection: Option<usize>,
    pointer: Option<String>,
}

impl InputState {
    pub(super) fn frame(
        &mut self,
        painter: Painter<'_>,
        input: FrameInput,
        theme: Theme,
        draw: impl FnOnce(&mut Ui<'_>),
    ) {
        let mut ui = Ui::new(
            painter,
            input,
            theme,
            self.focus.take(),
            std::mem::take(&mut self.buffer),
            self.cursor,
            self.selection,
            self.pointer.take(),
        );
        draw(&mut ui);
        (
            self.focus,
            self.buffer,
            self.cursor,
            self.selection,
            self.pointer,
        ) = ui.into_focus_state();
    }
}

pub(super) struct Docs {
    language: ProjectLanguage,
    /// The project's language, which the manual follows unless the reader
    /// picked another one from the header menu.
    project_language: Option<ProjectLanguage>,
    chosen_language: Option<ProjectLanguage>,
    /// Anchor of the open language menu.
    language_menu: Option<Rect>,
    last_language_check: Option<Instant>,
    location: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
    expanded: Option<Group>,
    outline: bool,
    query: String,
    hits: Vec<Location>,
    nav_scroll: f32,
    reveal_navigation: bool,
    article_scroll: f32,
    /// Where a jump within the page started, while it glides.
    glide: Option<(f32, Instant)>,
    layout: Option<(usize, usize, Theme, Layout)>,
    jump: bool,
    copied: Option<usize>,
    clipboard: Option<arboard::Clipboard>,
}

impl Default for Docs {
    fn default() -> Self {
        Self {
            language: ProjectLanguage::default(),
            project_language: None,
            chosen_language: None,
            language_menu: None,
            last_language_check: None,
            location: Location::default(),
            back: Vec::new(),
            forward: Vec::new(),
            expanded: Some(Group::GettingStarted),
            outline: false,
            query: String::new(),
            hits: Vec::new(),
            nav_scroll: 0.0,
            reveal_navigation: false,
            article_scroll: 0.0,
            glide: None,
            layout: None,
            jump: false,
            copied: None,
            clipboard: None,
        }
    }
}

impl Docs {
    pub(super) fn frame(&mut self, ui: &mut Ui<'_>, project_root: &Path) {
        self.refresh_language(project_root);
        // Sampled before any widget runs so the click that opened the menu
        // does not also close it, and the page under the menu stays inert.
        let menu_open = self.language_menu.is_some();
        if menu_open {
            ui.input_block = Some(Rect::new(0.0, 0.0, ui.painter.width(), ui.painter.height()));
        }
        let theme = ui.theme.clone();
        let (width, height) = (ui.painter.width(), ui.painter.height());
        let side = (width * 0.255).clamp(192.0, 258.0);
        ui.painter.clear(theme.viewport_bg);
        ui.painter
            .fill_rect(Rect::new(0.0, 0.0, side, height), theme.panel);
        ui.painter
            .fill_rect(Rect::new(0.0, 0.0, width, HEADER_H), theme.header);
        ui.painter
            .fill_rect(Rect::new(0.0, HEADER_H, width, 1.0), theme.border);
        ui.painter.fill_rect(
            Rect::new(side, HEADER_H, 1.0, height - HEADER_H),
            theme.border,
        );

        ui.icon(16.0, HEADER_H / 2.0, icon::ARTICLE, 16.0, theme.text);
        ui.painter.text(30.0, 5.0, "Docs", 14.0, theme.text);
        let label = self.language.label();
        let label_width = ui.painter.text_width(label, 13.0);
        let picker = Rect::new(
            width - label_width - 34.0,
            3.0,
            label_width + 28.0,
            HEADER_H - 6.0,
        );
        let back_button = Rect::new(76.0, 3.0, 26.0, HEADER_H - 6.0);
        let forward_button = Rect::new(104.0, 3.0, 26.0, HEADER_H - 6.0);
        if !self.back.is_empty() {
            ui.tooltip(back_button, "Previous page");
            if ui.icon_toggle(back_button, icon::CHEVRON_LEFT, false, theme.text)
                && let Some(location) = self.back.pop()
            {
                self.forward.push(self.location);
                self.set_location(location);
            }
        } else {
            ui.icon(
                back_button.x + 13.0,
                HEADER_H * 0.5,
                icon::CHEVRON_LEFT,
                15.0,
                theme.text_dim,
            );
        }
        if !self.forward.is_empty() {
            ui.tooltip(forward_button, "Next page");
            if ui.icon_toggle(forward_button, icon::CHEVRON_RIGHT, false, theme.text)
                && let Some(location) = self.forward.pop()
            {
                self.back.push(self.location);
                self.set_location(location);
            }
        } else {
            ui.icon(
                forward_button.x + 13.0,
                HEADER_H * 0.5,
                icon::CHEVRON_RIGHT,
                15.0,
                theme.text_dim,
            );
        }
        let title_x = side + 16.0;
        let page = &manual(self.language).pages[self.location.page];
        ui.painter.text_clipped(
            title_x,
            5.0,
            page.title,
            14.0,
            theme.text,
            (picker.x - title_x - 8.0).max(0.0),
        );
        let hovered = picker.contains(ui.input.mouse_x, ui.input.mouse_y);
        if hovered || menu_open {
            ui.painter
                .fill_round_rect(picker, theme.corner_radius, theme.button_active);
        }
        ui.painter
            .text(picker.x + 8.0, 5.0, label, 13.0, theme.text);
        ui.painter.icon_centered(
            picker.right() - 11.0,
            picker.y + picker.h * 0.5,
            icon::EXPAND_MORE,
            15.0,
            theme.text_dim,
        );
        ui.tooltip(
            picker,
            if self.chosen_language.is_some() {
                "Example language (picked)"
            } else {
                "Example language (follows the project)"
            },
        );
        if hovered && ui.input.mouse_pressed && !menu_open {
            self.language_menu = Some(picker);
            ui.wants_redraw = true;
        }
        let show_clear = !self.query.is_empty();
        let search_width = side - if show_clear { 44.0 } else { 16.0 };
        let search = Rect::new(8.0, 34.0, search_width, 25.0);
        if ui.input.focus_selection {
            ui.focus_text(SEARCH_ID, &self.query);
        }
        let response = ui.text_field(SEARCH_ID, search, &self.query);
        if response.changed {
            self.query = response.text;
            self.hits = manual(self.language).search(&self.query);
            self.nav_scroll = 0.0;
        }
        if show_clear {
            let clear = Rect::new(search.right() + 4.0, search.y, 23.0, search.h);
            ui.tooltip(clear, "Clear search");
            if ui.icon_toggle(clear, icon::CLOSE, false, theme.text_dim) {
                self.query.clear();
                self.hits.clear();
                self.nav_scroll = 0.0;
                self.reveal_navigation = true;
                ui.focus_text(SEARCH_ID, "");
            }
        }
        let searching = !self.query.trim().is_empty();
        if !ui.has_focus() && self.query.is_empty() {
            ui.painter.text_clipped(
                search.x + 7.0,
                search.y + 4.0,
                if self.outline {
                    "Search this page"
                } else {
                    "Search docs"
                },
                14.0,
                theme.text_dim,
                search.w - 14.0,
            );
        }
        if searching
            && ui.input.enter
            && let Some(&location) = self
                .hits
                .iter()
                .find(|hit| !self.outline || hit.page == self.location.page)
        {
            self.navigate(location);
        }

        let tabs_y = 66.0;
        {
            let left = Rect::new(8.0, tabs_y, (side - 21.0) * 0.35, 25.0);
            let right = Rect::new(left.right() + 5.0, tabs_y, side - left.right() - 13.0, 25.0);
            for (rect, label, outline) in [(left, "Topics", false), (right, "On this page", true)] {
                let active = self.outline == outline;
                if ui.button_colored(
                    rect,
                    label,
                    if active {
                        theme.button_active
                    } else {
                        theme.panel_alt
                    },
                    theme.text,
                ) && !active
                {
                    self.outline = outline;
                    self.nav_scroll = 0.0;
                    self.reveal_navigation = true;
                }
            }
        }

        let top = 101.0;
        let navigation = Rect::new(9.0, top, side - 18.0, height - top - 12.0);
        self.navigation(ui, navigation, searching);

        let available = (width - side - 56.0).max(64.0);
        let article_width = available.min(756.0);
        let x = side + (width - side - article_width) * 0.5;
        let area = Rect::new(x, HEADER_H + 1.0, article_width, height - HEADER_H - 1.0);
        self.article(ui, area, side);

        if menu_open {
            ui.input_block = None;
        }
        if let Some(anchor) = self.language_menu {
            self.language_menu(ui, anchor, menu_open);
        }
    }

    /// The example-language list under the header picker. Choosing the
    /// project's own language goes back to following the project.
    fn language_menu(&mut self, ui: &mut Ui<'_>, anchor: Rect, interactive: bool) {
        let theme = ui.theme.clone();
        let row_h = 26.0;
        let width = 168.0;
        let rows = ProjectLanguage::ALL.len() as f32;
        let x = (anchor.right() - width).max(2.0);
        let rect = Rect::new(x, anchor.bottom() + 4.0, width, rows * row_h + 8.0);
        let appear = ui.begin_appear(ui::motion::key("docs_languages", "", 0.0, 0.0), rect.right(), rect.y);
        ui.painter
            .fill_round_rect(rect, theme.corner_radius, theme.panel);
        ui.painter
            .stroke_round_rect(rect, theme.corner_radius, theme.border);
        let mut picked = None;
        for (index, language) in ProjectLanguage::ALL.into_iter().enumerate() {
            let row = Rect::new(
                x + 2.0,
                rect.y + 4.0 + index as f32 * row_h,
                width - 4.0,
                row_h,
            );
            let hovered = row.contains(ui.input.mouse_x, ui.input.mouse_y);
            let lit = ui.highlight("docs_language", language.label(), row, theme.corner_radius, theme.button_active, hovered);
            ui.painter
                .text(row.x + 8.0 + lit * 2.0, row.y + 5.0, language.label(), 13.0, theme.text);
            if self.project_language == Some(language) {
                let tag = "project";
                let tag_w = ui.painter.text_width(tag, 11.0);
                ui.painter.text(
                    row.right() - tag_w - 26.0,
                    row.y + 7.0,
                    tag,
                    11.0,
                    theme.text_dim,
                );
            }
            if language == self.language {
                ui.painter.icon_centered(
                    row.right() - 12.0,
                    row.y + row_h * 0.5,
                    icon::CHECK,
                    14.0,
                    theme.accent,
                );
            }
            if hovered && ui.input.mouse_pressed {
                picked = Some(language);
            }
        }
        ui.end_appear(appear);
        if !interactive {
            return;
        }
        if let Some(language) = picked {
            self.chosen_language = (self.project_language != Some(language)).then_some(language);
            self.set_language(language);
            self.language_menu = None;
            ui.wants_redraw = true;
        } else if ui.input.escape
            || (ui.input.mouse_pressed && !rect.contains(ui.input.mouse_x, ui.input.mouse_y))
        {
            self.language_menu = None;
            ui.wants_redraw = true;
        }
    }

    fn refresh_language(&mut self, project_root: &Path) {
        let now = Instant::now();
        if self
            .last_language_check
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(500))
        {
            return;
        }
        self.last_language_check = Some(now);
        if let Ok(language) = ProjectLanguage::read(project_root) {
            self.project_language = Some(language);
            self.set_language(self.chosen_language.unwrap_or(language));
        }
    }

    fn set_language(&mut self, language: ProjectLanguage) {
        if language != self.language {
            let next = manual(language);
            let previous = manual(self.language);
            // A reader can scroll to an example without selecting its heading.
            // Keep that section visible when the new language changes code length.
            if !self.jump
                && let Some((page, _, _, layout)) = &self.layout
                && *page == self.location.page
            {
                self.location.section =
                    previous.pages[*page].sections.iter().rposition(|section| {
                        section.level > 1
                            && layout.offsets[section.block] <= self.article_scroll + 24.0
                    });
            }
            self.location = next.translate_location(self.location, previous);
            for location in self.back.iter_mut().chain(self.forward.iter_mut()) {
                *location = next.translate_location(*location, previous);
            }
            self.language = language;
            self.hits = next.search(&self.query);
            self.nav_scroll = 0.0;
            self.reveal_navigation = true;
            self.layout = None;
            self.copied = None;
            self.jump = true;
        }
    }

    fn navigate(&mut self, location: Location) {
        if location != self.location {
            self.back.push(self.location);
            self.forward.clear();
        }
        self.set_location(location);
    }

    fn set_location(&mut self, location: Location) {
        if location.page != self.location.page {
            self.expanded = Some(manual(self.language).pages[location.page].group);
            self.copied = None;
            if self.outline && self.query.is_empty() {
                self.nav_scroll = 0.0;
            }
        }
        self.location = location;
        self.reveal_navigation = true;
        self.jump = true;
    }

    fn navigation(&mut self, ui: &mut Ui<'_>, area: Rect, searching: bool) {
        let theme = ui.theme.clone();
        enum Row<'a> {
            Group(Group),
            Entry {
                location: Location,
                label: &'a str,
                hint: Option<&'a str>,
                indent: f32,
            },
        }
        let mut rows = Vec::new();
        if searching {
            rows.extend(
                self.hits
                    .iter()
                    .filter(|hit| !self.outline || hit.page == self.location.page)
                    .map(|&location| {
                        let page = &manual(self.language).pages[location.page];
                        let section = location.section.map(|section| &page.sections[section]);
                        Row::Entry {
                            location,
                            label: section.map_or(page.title, |section| section.title.as_str()),
                            hint: Some(section.map_or(page.group.name(), |_| page.title)),
                            indent: 0.0,
                        }
                    }),
            );
        } else if self.outline {
            let page = &manual(self.language).pages[self.location.page];
            rows.extend(
                page.sections
                    .iter()
                    .enumerate()
                    .filter(|(_, section)| section.level > 1)
                    .map(|(section_index, section)| Row::Entry {
                        location: Location {
                            page: self.location.page,
                            section: Some(section_index),
                        },
                        label: &section.title,
                        hint: None,
                        indent: 9.0 * (section.level.saturating_sub(2).min(3)) as f32,
                    }),
            );
        } else {
            for group in Group::ALL {
                rows.push(Row::Group(group));
                if self.expanded == Some(group) {
                    rows.extend(
                        manual(self.language)
                            .pages
                            .iter()
                            .enumerate()
                            .filter(|(_, page)| page.group == group)
                            .map(|(page, item)| Row::Entry {
                                location: Location {
                                    page,
                                    section: None,
                                },
                                label: item.title,
                                hint: None,
                                indent: 10.0,
                            }),
                    );
                }
            }
        }
        if rows.is_empty() {
            let message = if searching {
                if self.outline {
                    "No matches on this page. Select Topics to search all docs."
                } else {
                    "No results. Try a component or topic name."
                }
            } else {
                "This article has no sections."
            };
            ui.painter
                .text_wrapped(area.shrink(8.0), message, 14.0, 20.0, theme.text_dim);
            return;
        }

        let row_h = if searching { 44.0 } else { 26.0 };
        if std::mem::take(&mut self.reveal_navigation)
            && let Some(index) = rows.iter().position(|row| match row {
                Row::Entry { location, .. } if searching || self.outline => {
                    *location == self.location
                }
                Row::Entry { location, .. } => location.page == self.location.page,
                Row::Group(_) => false,
            })
        {
            let top = index as f32 * row_h;
            if top < self.nav_scroll {
                self.nav_scroll = top;
            } else if top + row_h > self.nav_scroll + area.h {
                self.nav_scroll = (top + row_h - area.h).max(0.0);
            }
        }
        scroll(
            ui,
            "docs-nav-scroll",
            area,
            area.right() - 4.0,
            row_h * rows.len() as f32,
            &mut self.nav_scroll,
        );

        let previous_clip = ui.painter.push_clip(area);
        ui.set_input_clip(area);
        let mut next = None;
        // A group that opens fades its pages in, while the groups below glide
        // out of the way.
        let list = ui::motion::key("docs_list", "", 0.0, 0.0);
        let shown = ui.since_change(
            list,
            self.expanded.map_or(0, |group| 1 + group as u64) << 2 | u64::from(self.outline) << 1 | u64::from(searching),
            0.2,
        );
        for (index, row) in rows.into_iter().enumerate() {
            let mut top = index as f32 * row_h;
            if let Row::Group(group) = &row {
                top = ui.animate(ui::motion::key("docs_group", group.name(), 0.0, 0.0), top, top);
            }
            let top = area.y + top - self.nav_scroll;
            let rect = Rect::new(area.x + 2.0, top + 1.0, area.w - 11.0, row_h - 2.0);
            if rect.bottom() <= area.y || rect.y >= area.bottom() {
                continue;
            }
            match row {
                Row::Group(group) => {
                    let hovered = ui.hovered(rect);
                    // Pages of a closing group may still be gliding out below.
                    ui.painter.fill_rect(rect, theme.panel);
                    ui.highlight("docs_group", group.name(), rect, theme.corner_radius, theme.panel_alt, hovered);
                    if hovered && ui.input.mouse_pressed {
                        self.expanded = (self.expanded != Some(group)).then_some(group);
                    }
                    let open = if self.expanded == Some(group) { 1.0 } else { 0.0 };
                    let open = ui.animate(ui::motion::key("docs_fold", group.name(), 0.0, 0.0), open, open);
                    ui.fold_triangle(rect.x + 13.0, rect.y + rect.h * 0.5, open, theme.text_dim);
                    ui.painter
                        .text(rect.x + 26.0, rect.y + 5.0, group.name(), 14.0, theme.text);
                }
                Row::Entry {
                    location,
                    label,
                    hint,
                    indent,
                } => {
                    let active = if searching || self.outline {
                        self.location == location
                    } else {
                        self.location.page == location.page
                    };
                    let hovered = ui.hovered(rect);
                    let fade = ui.painter.set_fade(ui.painter.fade() * shown);
                    let lit = ui.highlight("docs_row", label, rect, theme.corner_radius, theme.panel_alt, hovered);
                    let chosen =
                        ui.highlight("docs_page", label, rect, theme.corner_radius, theme.button_active, active);
                    if chosen > 0.01 {
                        let bar = (rect.h - 8.0) * chosen;
                        ui.painter.fill_round_rect(
                            Rect::new(rect.x + 2.0, rect.y + (rect.h - bar) * 0.5, 2.0, bar),
                            1.0,
                            theme.accent,
                        );
                    }
                    let padding = 11.0 + indent + lit.max(chosen) * 2.0;
                    let label_y = rect.y + if hint.is_some() { 4.0 } else { 5.0 };
                    let label_width = rect.w - padding - 8.0;
                    ui.painter.text_clipped(
                        rect.x + padding,
                        label_y,
                        label,
                        14.0,
                        theme.text,
                        label_width,
                    );
                    if let Some(hint) = hint {
                        ui.painter.text_clipped(
                            rect.x + padding,
                            rect.y + 23.0,
                            hint,
                            11.5,
                            theme.text_dim,
                            rect.w - padding - 8.0,
                        );
                    }
                    ui.painter.set_fade(fade);
                    if hovered {
                        if ui.painter.text_width(label, 14.0) > label_width {
                            ui.tooltip(rect, label);
                        }
                        if ui.input.mouse_pressed {
                            next = Some(location);
                        }
                    }
                }
            }
        }
        ui.painter.set_clip_raw(previous_clip);
        ui.reset_input_clip();
        if let Some(location) = next {
            self.navigate(location);
        }
    }

    fn article(&mut self, ui: &mut Ui<'_>, area: Rect, sidebar_width: f32) {
        let theme = ui.theme.clone();
        let page = &manual(self.language).pages[self.location.page];
        let font = ui.painter.font_identity();
        if self
            .layout
            .as_ref()
            .is_none_or(|(index, old_font, old_theme, layout)| {
                *index != self.location.page
                    || *old_font != font
                    || *old_theme != theme
                    || layout.width != area.w
            })
        {
            let next = Layout::new(page, &ui.painter, &theme, area.w);
            if let Some((index, _, _, previous)) = &self.layout
                && *index == self.location.page
                && !self.jump
                && self.article_scroll > 0.0
            {
                if let Some(section) = self.location.section
                    && (previous.offsets[page.sections[section].block] - self.article_scroll).abs()
                        <= 24.0
                {
                    self.jump = true;
                } else {
                    let block = previous
                        .offsets
                        .partition_point(|offset| *offset <= self.article_scroll)
                        .saturating_sub(1);
                    self.article_scroll += next.offsets[block] - previous.offsets[block];
                }
            }
            self.layout = Some((self.location.page, font, theme.clone(), next));
        }
        let (_, _, _, layout) = self.layout.as_ref().expect("laid out above");
        let mut jumped = false;
        let before = self.article_scroll;
        if std::mem::take(&mut self.jump) {
            jumped = true;
            self.article_scroll = self
                .location
                .section
                .map(|section| (layout.offsets[page.sections[section].block] - 12.0).max(0.0))
                .unwrap_or(0.0);
        }
        if !ui.has_focus() {
            if ui.input.home {
                self.article_scroll = 0.0;
            }
            if ui.input.end {
                self.article_scroll = layout.height;
            }
            self.article_scroll += ui.input.nudge_y * 40.0;
        }
        let scroll_area = Rect::new(
            sidebar_width + 1.0,
            area.y,
            ui.painter.width() - sidebar_width - 1.0,
            area.h,
        );
        let track_x = ui.painter.width() - 11.0;
        scroll(
            ui,
            "docs-article-scroll",
            scroll_area,
            track_x,
            layout.height,
            &mut self.article_scroll,
        );

        // Another page fades in; a jump within one glides there, unless the
        // reader scrolls.
        let page_shown = ui.since_change(
            ui::motion::key("docs_article", "", 0.0, 0.0),
            ((self.location.page as u64) << 8) | self.language as u64,
            0.24,
        );
        if jumped && page_shown >= 1.0 {
            self.glide = Some((before, Instant::now()));
        } else if page_shown < 1.0 || ui.input.scroll != 0.0 || ui.input.mouse_down {
            self.glide = None;
        }
        let scroll = match self.glide {
            Some((from, started)) if !ui::motion::reduced() => {
                let progress = (started.elapsed().as_secs_f32() / 0.35).min(1.0);
                if progress < 1.0 {
                    ui.wants_redraw = true;
                } else {
                    self.glide = None;
                }
                from + (self.article_scroll - from) * ui::motion::ease_out_cubic(progress)
            }
            _ => self.article_scroll,
        };
        let scroll = scroll - (1.0 - page_shown) * 10.0;
        let fade = ui.painter.set_fade(ui.painter.fade() * page_shown);

        let previous_clip = ui.painter.push_clip(area);
        ui.set_input_clip(area);
        let mut clicked_link = None;
        for item in &layout.items {
            let mut r = item.rect;
            r.x += area.x;
            r.y += area.y - scroll;
            if r.bottom() <= area.y || r.y >= area.bottom() {
                continue;
            }
            match &item.paint {
                Paint::Background { color, radius } => {
                    ui.painter.fill_round_rect(r, *radius, *color)
                }
                Paint::Text {
                    text,
                    size,
                    color,
                    link,
                    inline_code,
                } => {
                    if *inline_code {
                        ui.painter.fill_round_rect(
                            Rect::new(r.x - 1.0, r.y + 2.0, r.w + 2.0, *size + 1.0),
                            3.0,
                            theme.panel_alt,
                        );
                    }
                    ui.painter.text(r.x, r.y, text, *size, *color);
                    if let Some(link) = link {
                        let hovered = ui.hovered(r);
                        // The accent underline grows from the middle.
                        let line = Rect::new(r.x, r.y + *size + 1.0, r.w, 1.0);
                        ui.painter.fill_rect(line, theme.text_dim);
                        let lit = ui.animate(
                            ui::motion::key("docs_link", link, r.x, item.rect.y),
                            if hovered { 1.0 } else { 0.0 },
                            0.0,
                        );
                        if lit > 0.01 {
                            ui.painter.fill_rect(
                                Rect::new(line.x + line.w * (1.0 - lit) * 0.5, line.y, line.w * lit, 1.0),
                                theme.accent,
                            );
                        }
                        if hovered {
                            ui.tooltip(r, link);
                            if ui.input.mouse_pressed {
                                clicked_link = Some(link.clone());
                            }
                        }
                    }
                }
                Paint::Copy { block } => {
                    let label = if self.copied == Some(*block) {
                        "Copied"
                    } else {
                        "Copy"
                    };
                    if ui.button(r, label)
                        && let Block::Code { text, .. } = &page.blocks[*block]
                    {
                        // X11 and Wayland can require the owning clipboard
                        // handle to outlive the click.
                        if self.clipboard.is_none() {
                            self.clipboard = arboard::Clipboard::new().ok();
                        }
                        let copied = self
                            .clipboard
                            .as_mut()
                            .is_some_and(|clipboard| clipboard.set_text(text.as_str()).is_ok())
                            || ui::write_clipboard_with_helper(text);
                        if copied {
                            self.copied = Some(*block);
                        }
                    }
                }
            }
        }
        ui.painter.set_clip_raw(previous_clip);
        ui.painter.set_fade(fade);
        ui.reset_input_clip();
        if let Some(link) = clicked_link {
            if let Some(location) = manual(self.language).link(self.location.page, &link) {
                self.navigate(location);
            } else if link.starts_with("https://") || link.starts_with("http://") {
                open_url(&link);
            }
        }
    }
}

fn scroll(
    ui: &mut Ui<'_>,
    id: &str,
    area: Rect,
    track_x: f32,
    content_height: f32,
    offset: &mut f32,
) {
    let limit = (content_height - area.h).max(0.0);
    if limit == 0.0 {
        *offset = 0.0;
        return;
    }
    if ui.hovered(area) {
        *offset -= ui.input.scroll * 37.0;
    }
    let track = Rect::new(track_x, area.y + 4.0, 7.0, (area.h - 8.0).max(1.0));
    let handle = (track.h * area.h / content_height).clamp(16.0f32.min(track.h), track.h);
    let travel = (track.h - handle).max(1.0);
    if ui.pointer_drag(id, track) {
        *offset = (ui.input.mouse_y - track.y - handle * 0.5) * limit / travel;
    }
    *offset = offset.clamp(0.0, limit);
    let y = track.y + *offset / limit * travel;
    let near = ui.hovered(track);
    let near = ui.animate(ui::motion::key(id, "", 0.0, 0.0), if near { 1.0 } else { 0.0 }, 0.0);
    let color = ui::mix_rgba(ui.theme.border, ui.theme.splitter_hover, near);
    ui.painter.fill_round_rect(
        Rect::new(track.x + 1.0 - near, y, 4.0 + near * 2.0, handle),
        2.0 + near,
        color,
    );
}

pub(super) fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(target_os = "windows")]
    let command = "explorer";
    #[cfg(all(unix, not(target_os = "macos")))]
    let command = "xdg-open";
    let _ = std::process::Command::new(command).arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docs_window_renders_component_pages_and_switches_language() {
        let fonts = ui::load_fonts().expect("editor fonts");
        let mut docs = Docs::default();
        let mut input = InputState::default();
        let location = manual(ProjectLanguage::Luau)
            .search("Sprite2D")
            .into_iter()
            .next()
            .expect("component search");
        docs.navigate(location);
        for (language, width, height) in [
            (ProjectLanguage::Luau, 1000, 720),
            (ProjectLanguage::Rust, 650, 420),
        ] {
            docs.set_language(language);
            let mut pixels = vec![0; width * height];
            input.frame(
                Painter::new(&mut pixels, width, height, fonts.clone()),
                FrameInput::default(),
                Theme::default(),
                |ui| docs.frame(ui, Path::new("/nonexistent-docs-test-project")),
            );
            assert_eq!(
                manual(language).pages[docs.location.page].slug,
                "component-sprite2d"
            );
            let (_, _, _, layout) = docs.layout.as_ref().expect("document layout");
            assert!(
                layout
                    .items
                    .iter()
                    .any(|item| matches!(item.paint, Paint::Copy { .. }))
            );
            assert!(pixels.iter().any(|&pixel| pixel != pixels[0]));
        }
    }
}
