//! Images dragged from the project panel, onto an Inspector field or, for an
//! HDR one, into a 3D scene to become its sky.

use super::*;

/// How wide pictures of HDR images are. They are only looked at small.
const PREVIEW_WIDTH: usize = 1024;

pub(super) fn is_hdr_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches_ignore_ascii_case(extension, &["hdr", "exr"]))
}

/// An image of the project to show in the editor.
pub(super) fn open_picture(path: &Path) -> Option<image::RgbaImage> {
    if is_hdr_image(path) {
        return crate::hdri::load(path).ok().map(|image| image.preview(PREVIEW_WIDTH));
    }
    image::open(path).ok().map(|image| image.to_rgba8())
}

impl EditorApp {
    /// Return true while an image from the project panel is over the 3D
    /// viewport.
    pub(super) fn handle_sky_drop_3d(&mut self, ui: &mut Ui, area: Rect) -> bool {
        let Some(path) = self.image_drag.clone() else {
            return false;
        };
        if !area.contains(ui.input.mouse_x, ui.input.mouse_y) {
            return false;
        }
        let target = is_hdr_image(&path);
        if ui.input.mouse_down {
            if target {
                self.hint_drop("Use as the sky".to_string());
            }
            ui.wants_redraw = true;
            return true;
        }
        if target && self.drag_card.moved {
            self.use_as_sky(&path);
        }
        self.image_drag = None;
        true
    }

    /// Take a dragged image into the field at `rect`.
    pub(super) fn image_dropped_on(&mut self, ui: &mut Ui, rect: Rect) -> Option<String> {
        if self.image_drag.is_none() || !self.drag_card.moved || !ui.hovered(rect) {
            return None;
        }
        if ui.input.mouse_down {
            self.hint_drop("Use this image".to_string());
            ui.painter.stroke_round_rect(rect, 3.0, self.config.theme.accent);
            return None;
        }
        let path = self.image_drag.take()?;
        Some(self.project_relative_path(&path))
    }

    /// Show an image all around the scene, in its environment or a new one.
    pub(super) fn use_as_sky(&mut self, path: &Path) {
        if self.scene.kind != SceneKind::ThreeD {
            self.status = "A sky needs a 3D scene".to_string();
            return;
        }
        let relative = self.project_relative_path(path);
        if let Err(error) = crate::hdri::load(path) {
            self.status = format!("Can't use {relative} as the sky: {error}");
            return;
        }
        let is_environment = |component: &Component| {
            matches!(component, Component::Core { name, .. } if name == "Environment3D" || name == "Skybox3D")
        };
        let found = self
            .scene
            .entities
            .iter()
            .find(|entity| entity.components.iter().any(is_environment))
            .map(|entity| entity.id);
        let id = match found {
            Some(id) => id,
            None => {
                let id = self.scene.add_entity("Environment", 0.0, 0.0).id;
                if let Some(entity) = self.scene.entity_mut(id) {
                    entity.components.push(Component::core("Environment3D"));
                }
                id
            }
        };
        let component = self
            .scene
            .entity_mut(id)
            .and_then(|entity| entity.components.iter_mut().find(|component| is_environment(component)));
        let Some(Component::Core { props, .. }) = component else {
            return;
        };
        // The fill light stood in for the light of the old sky. An HDR one has
        // its own.
        let new_kind = !props.iter().any(|prop| {
            prop.name == "mode"
                && matches!(&prop.value, PropValue::Enum { value, .. } if value == "equirectangular")
        });
        for prop in props {
            match (prop.name.as_str(), &mut prop.value) {
                ("mode", PropValue::Enum { value, .. }) => *value = "equirectangular".to_string(),
                ("texture", PropValue::Image(value)) => *value = relative.clone(),
                ("enabled", PropValue::Bool(value)) => *value = true,
                ("ambient_intensity", PropValue::Number(value)) if new_kind && is_hdr_image(path) => {
                    *value = 0.0;
                }
                _ => {}
            }
        }
        self.select_only(id);
        self.mark_dirty();
        self.status = format!("The sky is now {relative}");
    }
}
