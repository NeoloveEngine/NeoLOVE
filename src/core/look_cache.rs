//! Redraws labels and buttons that look the same as in the last frame.
//!
//! What such a component draws follows from its fields, where its entity is and
//! a few settings of `app`. Reading the fields one by one from Rust costs a
//! call each, so a small Luau function compares those that matter with a copy, and
//! the commands of the last frame are queued again if nothing differs.
use crate::renderer::{DrawCommand, SharedRenderState};
use crate::window::Placement;
use mlua::{AnyUserData, Function, Lua, Table, UserData};

/// `SAME` is replaced by a comparison of every field with its copy.
const CHECKER: &str = r##"
local globals, FIELDS, COUNT = ...
-- By component. Nothing in here may lead back to a component, which would then
-- never be collected, so functions are not kept.
local looks = setmetatable({}, { __mode = "k" })
-- How many updates to skip before copying a component again, so that one that
-- changes in every frame is not copied in vain each time.
local pauses = setmetatable({}, { __mode = "k" })
local PAUSE = 8

-- Whether a field can be compared. Images, for example, can change on their own.
local function comparable(name, value)
    local kind = type(value)
    if kind == "table" then
        if getmetatable(value) ~= nil then
            return false
        elseif name == "__letter_bounds" or name == "__letter_caret_start" or name == "__letter_caret_end" then
            return true
        elseif value.r == nil then
            -- Unused formatting, for example.
            return next(value) == nil
        end
        for part, amount in next, value do
            if (part ~= "r" and part ~= "g" and part ~= "b" and part ~= "a") or type(amount) ~= "number" then
                return false
            end
        end
        return true
    end
    return kind == "nil" or kind == "number" or kind == "string" or kind == "boolean"
end

local function app_settings()
    local app = globals.app
    if type(app) ~= "table" then
        return nil, nil, nil
    end
    return app.antiAliasing, app.textureFilter, app.nearestNeighborScaling
end

local function same(component, look)
    local copy = look.copy
    if not (SAME) then
        return false
    end
    local colors = look.colors
    for index = 1, #colors, 5 do
        local color, red = colors[index], colors[index + 1]
        if getmetatable(color) ~= nil then
            return false
        elseif red == false then
            if next(color) ~= nil then
                return false
            end
        elseif color.r ~= red or (color.g or false) ~= colors[index + 2]
            or (color.b or false) ~= colors[index + 3] or (color.a or false) ~= colors[index + 4]
        then
            return false
        end
    end
    local antialiasing, filter, nearest = app_settings()
    return antialiasing == look.antialiasing and filter == look.filter and nearest == look.nearest
end

-- The commands of the component, if it still looks like that.
local function check(component)
    local look = looks[component]
    if look == nil or getmetatable(component) ~= nil then
        return nil
    end
    if same(component, look) then
        return look.commands
    end
    looks[component] = nil
    pauses[component] = PAUSE
    return nil
end

-- Whether to call `keep` for a component.
local function wanted(component)
    local pause = pauses[component]
    if pause == nil then
        return true
    end
    pauses[component] = if pause > 1 then pause - 1 else nil
    return false
end

local function keep(component, commands)
    looks[component] = nil
    -- In case it can't be copied.
    pauses[component] = PAUSE * 4
    if getmetatable(component) ~= nil then
        return
    end
    local copy, colors = table.create(COUNT), {}
    for index, name in FIELDS do
        local value = component[name]
        if not comparable(name, value) then
            return
        end
        copy[index] = value
        if type(value) == "table" and (value.r ~= nil or next(value) == nil) then
            local at = #colors
            -- `false` stands for a part that is not set.
            colors[at + 1], colors[at + 2], colors[at + 3], colors[at + 4], colors[at + 5] =
                value, value.r or false, value.g or false, value.b or false, value.a or false
        end
    end
    pauses[component] = nil
    local antialiasing, filter, nearest = app_settings()
    looks[component] = {
        copy = copy, colors = colors, commands = commands,
        antialiasing = antialiasing, filter = filter, nearest = nearest,
    }
end

return check, wanted, keep
"##;

/// The fields text is laid out by. A test checks that both lists have every
/// field the components read to draw themselves.
const TEXT_FIELDS: &[&str] = &[
    "text",
    "scale",
    "min_scale",
    "text_scale",
    "textScale",
    "align_x",
    "align_y",
    "vertical_align",
    "wrap",
    "font",
    "padding",
    "padding_x",
    "padding_y",
    "line_spacing",
    "letter_spacing",
    "tab_size",
    "tab_width",
    "antialiasing",
    "__rich_text_ranges",
];

pub(crate) const LABEL_FIELDS: &[&[&str]] = &[
    TEXT_FIELDS,
    &[
        "color",
        "align",
        "size_mode",
        "bounds_mode",
        "auto_size",
        "scale_x",
        "scale_y",
        // Computed for scripts when it is drawn.
        "__layout_cache_id",
        "__letter_bounds",
        "__letter_caret_start",
        "__letter_caret_end",
    ],
];

pub(crate) const BUTTON_FIELDS: &[&[&str]] = &[
    TEXT_FIELDS,
    &[
        "enabled",
        "hovered",
        "focused",
        "pressed",
        "filter",
        "background_color",
        "hover_background_color",
        "pressed_background_color",
        "disabled_background_color",
        "border_color",
        "hover_border_color",
        "pressed_border_color",
        "disabled_border_color",
        "text_color",
        "hover_text_color",
        "pressed_text_color",
        "disabled_text_color",
        "border_width",
        "borderWidth",
        "corner_radius",
        "cornerRadius",
        "alignX",
        "alignY",
        "verticalAlign",
        // With one of these it is not remembered.
        "background_image",
        "icon_image",
        "content_image",
    ],
];

/// What a component drew, and where.
struct Look {
    placement: Placement,
    commands: Vec<DrawCommand>,
}

impl UserData for Look {}

pub(crate) struct LookCache {
    check: Function,
    wanted: Function,
    keep: Function,
}

impl LookCache {
    /// A cache for components that draw what `fields` say.
    pub(crate) fn new(lua: &Lua, fields: &[&[&str]]) -> mlua::Result<Self> {
        let fields = fields.concat();
        let same: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(index, name)| format!("component.{name} == copy[{}]", index + 1))
            .collect();
        let source = CHECKER.replace("SAME", &same.join(" and "));
        let count = fields.len();
        let (check, wanted, keep) = crate::entity_placement::load(lua, "=look_cache", &source)?
            .call((lua.globals(), fields, count))?;
        Ok(Self {
            check,
            wanted,
            keep,
        })
    }

    /// Queue what the component drew in the last frame, if it still looks the
    /// same.
    pub(crate) fn queue_unchanged(
        &self,
        component: &Table,
        placement: Placement,
        render_state: &SharedRenderState,
    ) -> mlua::Result<Seen> {
        let Some(look) = self.check.call::<Option<AnyUserData>>(component)? else {
            return Ok(Seen::Changed);
        };
        {
            let look = look.borrow::<Look>()?;
            if look.placement == placement {
                let mut renderer = render_state
                    .lock()
                    .map_err(|_| mlua::Error::external("render state lock poisoned"))?;
                for command in &look.commands {
                    renderer.queue(command.clone());
                }
                return Ok(Seen::Queued);
            }
        }
        Ok(Seen::Moved(look))
    }

    /// Remember what the component drew just now. `seen` is what
    /// [`Self::queue_unchanged`] said before that.
    pub(crate) fn remember(
        &self,
        lua: &Lua,
        component: &Table,
        placement: Placement,
        seen: Seen,
        commands: impl FnOnce() -> mlua::Result<Vec<DrawCommand>>,
    ) -> mlua::Result<()> {
        match seen {
            Seen::Queued => {}
            Seen::Moved(look) => {
                *look.borrow_mut::<Look>()? = Look {
                    placement,
                    commands: commands()?,
                }
            }
            Seen::Changed => {
                if self.wanted.call::<bool>(component)? {
                    let look = lua.create_userdata(Look {
                        placement,
                        commands: commands()?,
                    })?;
                    self.keep.call::<()>((component, look))?;
                }
            }
        }
        Ok(())
    }
}

/// How a component compares with what is remembered of it.
pub(crate) enum Seen {
    /// The same. It is drawn.
    Queued,
    /// The same, but somewhere else.
    Moved(AnyUserData),
    Changed,
}
