//! In-place polygon editing for parts, in the spirit of ProBuilder: pick
//! faces or vertices of the selected part in the Scene view, push and pull
//! faces along their normal, extrude them (Ctrl+drag or Ctrl+E), and drag
//! vertices. Each edit is saved as an OBJ under `assets/meshes/edited/` and
//! the part's MeshRenderer3D points at it, so edited parts work in games
//! like any imported model.

use super::*;
use std::collections::BTreeSet;

pub(super) const EDITED_MESH_DIR: &str = "assets/meshes/edited";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MeshEditMode {
    Face,
    Vertex,
}

/// A polygon mesh in the part's local space. Faces wind counter-clockwise
/// when seen from outside, like the engine's primitives.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct EditMesh {
    pub positions: Vec<Vec3>,
    pub faces: Vec<Vec<usize>>,
}

#[derive(Clone, Debug)]
pub(super) struct MeshEditState {
    pub entity: u64,
    pub component: usize,
    pub mode: MeshEditMode,
    pub mesh: EditMesh,
    pub selected_faces: BTreeSet<usize>,
    pub selected_vertices: BTreeSet<usize>,
    pub drag: Option<MeshEditDrag>,
    /// The file the last edit was saved to. When the part's mesh path no
    /// longer matches (undo, or an edit in the Inspector) the cage reloads.
    pub saved_path: Option<String>,
    /// What the current drag is doing, shown beside the cursor.
    pub readout: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct MeshEditDrag {
    start_mouse: (f32, f32),
    moved: bool,
    /// Started with Ctrl: the faces were extruded before moving.
    extruding: bool,
    vertices: Vec<usize>,
    start_positions: Vec<Vec3>,
    kind: MeshDragKind,
}

#[derive(Clone, Copy, Debug)]
enum MeshDragKind {
    /// Slide along a world-space line through `origin`.
    Along {
        origin: Vec3,
        direction: Vec3,
        start_t: f32,
    },
    /// Slide in the camera-facing plane through `origin`.
    Plane { origin: Vec3, normal: Vec3 },
}

impl EditMesh {
    /// A unit cube, matching the engine's cube primitive.
    pub(super) fn cube(size: Vec3) -> Self {
        let (x, y, z) = (size.x * 0.5, size.y * 0.5, size.z * 0.5);
        let positions = vec![
            Vec3::new(-x, -y, z),
            Vec3::new(x, -y, z),
            Vec3::new(x, y, z),
            Vec3::new(-x, y, z),
            Vec3::new(-x, -y, -z),
            Vec3::new(x, -y, -z),
            Vec3::new(x, y, -z),
            Vec3::new(-x, y, -z),
        ];
        let faces = vec![
            vec![0, 1, 2, 3],
            vec![5, 4, 7, 6],
            vec![1, 5, 6, 2],
            vec![4, 0, 3, 7],
            vec![3, 2, 6, 7],
            vec![4, 5, 1, 0],
        ];
        Self { positions, faces }
    }

    /// Read the `v` and `f` records of an OBJ file, keeping polygons whole.
    pub(super) fn parse_obj(text: &str) -> Option<Self> {
        let mut mesh = EditMesh::default();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            match parts.next() {
                Some("v") => {
                    let values: Vec<f32> = parts
                        .take(3)
                        .filter_map(|value| value.parse().ok())
                        .collect();
                    if values.len() != 3 {
                        return None;
                    }
                    mesh.positions
                        .push(Vec3::new(values[0], values[1], values[2]));
                }
                Some("f") => {
                    let count = mesh.positions.len() as i64;
                    let face: Option<Vec<usize>> = parts
                        .map(|token| {
                            let index: i64 = token.split('/').next()?.parse().ok()?;
                            let index = if index < 0 { count + index } else { index - 1 };
                            (0..count).contains(&index).then_some(index as usize)
                        })
                        .collect();
                    let face = face?;
                    if face.len() >= 3 {
                        mesh.faces.push(face);
                    }
                }
                _ => {}
            }
        }
        (!mesh.faces.is_empty()).then_some(mesh)
    }

    /// Weld a triangle mesh by position and merge coplanar triangle pairs
    /// back into quads, so primitives edit as faces rather than triangles.
    pub(super) fn from_triangles(positions: &[[f32; 3]], indices: &[u32]) -> Option<Self> {
        let mut mesh = EditMesh::default();
        let mut welded: HashMap<[i64; 3], usize> = HashMap::new();
        let mut remap = Vec::with_capacity(positions.len());
        for position in positions {
            let key = position.map(|value| (value * 10_000.0).round() as i64);
            let index = *welded.entry(key).or_insert_with(|| {
                mesh.positions
                    .push(Vec3::new(position[0], position[1], position[2]));
                mesh.positions.len() - 1
            });
            remap.push(index);
        }
        let mut triangles: Vec<[usize; 3]> = indices
            .chunks_exact(3)
            .filter_map(|tri| {
                let tri = [
                    *remap.get(tri[0] as usize)?,
                    *remap.get(tri[1] as usize)?,
                    *remap.get(tri[2] as usize)?,
                ];
                (tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2]).then_some(tri)
            })
            .collect();
        let mut used = vec![false; triangles.len()];
        for first in 0..triangles.len() {
            if used[first] {
                continue;
            }
            used[first] = true;
            let a = triangles[first];
            let normal_a = mesh.face_normal(&a);
            let mut merged = None;
            for second in first + 1..triangles.len() {
                if used[second] {
                    continue;
                }
                let b = triangles[second];
                if dot_vec3(normal_a, mesh.face_normal(&b)) < 0.999 {
                    continue;
                }
                // Shared edge a[i]->a[i+1] appears reversed in b.
                for i in 0..3 {
                    let (p, q) = (a[i], a[(i + 1) % 3]);
                    if let Some(j) = (0..3).find(|&j| b[j] == q && b[(j + 1) % 3] == p) {
                        let other = b[(j + 2) % 3];
                        let quad = vec![p, other, q, a[(i + 2) % 3]];
                        merged = Some((second, quad));
                        break;
                    }
                }
                if merged.is_some() {
                    break;
                }
            }
            match merged {
                Some((second, quad)) => {
                    used[second] = true;
                    mesh.faces.push(quad);
                }
                None => mesh.faces.push(a.to_vec()),
            }
        }
        triangles.clear();
        (!mesh.faces.is_empty()).then_some(mesh)
    }

    pub(super) fn face_normal(&self, face: &[usize]) -> Vec3 {
        // Newell's method: robust for any planar-ish polygon.
        let mut normal = Vec3::ZERO;
        for (index, &current) in face.iter().enumerate() {
            let a = self.positions[current];
            let b = self.positions[face[(index + 1) % face.len()]];
            normal.x += (a.y - b.y) * (a.z + b.z);
            normal.y += (a.z - b.z) * (a.x + b.x);
            normal.z += (a.x - b.x) * (a.y + b.y);
        }
        normalized_vec3(normal)
    }

    pub(super) fn face_centre(&self, face: &[usize]) -> Vec3 {
        let sum = face.iter().fold(Vec3::ZERO, |sum, &index| {
            add_vec3(sum, self.positions[index])
        });
        scale_vec3(sum, 1.0 / face.len().max(1) as f32)
    }

    /// Extrude the given faces as one region: their vertices are copied, the
    /// faces move onto the copies and side walls join each boundary edge.
    /// Returns the copied vertex indices.
    pub(super) fn extrude(&mut self, faces: &BTreeSet<usize>) -> Vec<usize> {
        let mut edge_count: HashMap<(usize, usize), usize> = HashMap::new();
        for &face in faces {
            let polygon = &self.faces[face];
            for index in 0..polygon.len() {
                let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
                *edge_count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut copies: HashMap<usize, usize> = HashMap::new();
        let mut walls = Vec::new();
        for &face in faces {
            let polygon = self.faces[face].clone();
            for index in 0..polygon.len() {
                let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
                if edge_count[&(a.min(b), a.max(b))] == 1 {
                    walls.push((a, b));
                }
            }
            for &vertex in &polygon {
                copies.entry(vertex).or_insert_with(|| {
                    self.positions.push(self.positions[vertex]);
                    self.positions.len() - 1
                });
            }
            self.faces[face] = polygon.iter().map(|vertex| copies[vertex]).collect();
        }
        for (a, b) in walls {
            self.faces.push(vec![a, b, copies[&b], copies[&a]]);
        }
        let mut moved: Vec<usize> = copies.into_values().collect();
        moved.sort_unstable();
        moved
    }

    /// OBJ text with flat per-face normals and box-projected UVs.
    pub(super) fn to_obj(&self) -> String {
        let mut text = String::from("# NeoLOVE edited mesh\n");
        for position in &self.positions {
            text.push_str(&format!("v {} {} {}\n", position.x, position.y, position.z));
        }
        let mut uv_index = 1;
        for (face_index, face) in self.faces.iter().enumerate() {
            let normal = self.face_normal(face);
            text.push_str(&format!("vn {} {} {}\n", normal.x, normal.y, normal.z));
            let (ax, ay, az) = (normal.x.abs(), normal.y.abs(), normal.z.abs());
            for &vertex in face {
                let p = self.positions[vertex];
                let (u, v) = if ax >= ay && ax >= az {
                    (p.z, p.y)
                } else if ay >= az {
                    (p.x, p.z)
                } else {
                    (p.x, p.y)
                };
                text.push_str(&format!("vt {u} {v}\n"));
            }
            text.push('f');
            for &vertex in face {
                text.push_str(&format!(" {}/{}/{}", vertex + 1, uv_index, face_index + 1));
                uv_index += 1;
            }
            text.push('\n');
        }
        text
    }
}

/// Closest point parameter on the line `origin + t * direction` to a ray.
fn line_parameter_closest_to_ray(origin: Vec3, direction: Vec3, ray: (Vec3, Vec3)) -> Option<f32> {
    let (ray_origin, ray_direction) = ray;
    let w = sub_vec3(origin, ray_origin);
    let a = dot_vec3(direction, direction);
    let b = dot_vec3(direction, ray_direction);
    let c = dot_vec3(ray_direction, ray_direction);
    let d = dot_vec3(direction, w);
    let e = dot_vec3(ray_direction, w);
    let denominator = a * c - b * b;
    if denominator.abs() < 1.0e-6 {
        return None;
    }
    let t = (b * e - c * d) / denominator;
    t.is_finite().then_some(t)
}

fn point_in_polygon(points: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

impl EditorApp {
    pub(super) fn mesh_edit_active(&self) -> bool {
        self.studio
            .mesh_edit
            .as_ref()
            .is_some_and(|edit| self.scene.entity(edit.entity).is_some())
    }

    /// Start editing the selected part's mesh, or stop if already editing.
    pub(super) fn toggle_mesh_edit(&mut self) {
        if self.studio.mesh_edit.take().is_some() {
            self.status = "Finished editing mesh".to_string();
            return;
        }
        let Some(id) = self.selected else {
            self.status = "Select a part to edit its mesh".to_string();
            return;
        };
        let Some((component, props)) =
            self.scene.entity(id).and_then(|entity| {
                entity.components.iter().enumerate().find_map(
                    |(index, component)| match component {
                        Component::Core { name, props } if name == "MeshRenderer3D" => {
                            Some((index, props.clone()))
                        }
                        _ => None,
                    },
                )
            })
        else {
            self.status = "Only parts with a MeshRenderer3D have a mesh to edit".to_string();
            return;
        };
        let path = prop_string_like(&props, &["mesh_path"]).unwrap_or_default();
        let primitive = prop_string_like(&props, &["primitive"]).unwrap_or_else(|| "cube".into());
        let mesh = if path.trim().to_ascii_lowercase().ends_with(".obj") {
            std::fs::read_to_string(self.project_root.join(path.trim()))
                .ok()
                .and_then(|text| EditMesh::parse_obj(&text))
        } else if path.trim().is_empty() && primitive.trim().eq_ignore_ascii_case("cube") {
            Some(EditMesh::cube(Vec3::new(1.0, 1.0, 1.0)))
        } else if primitive.trim().eq_ignore_ascii_case("terrain") {
            None
        } else {
            self.viewport_renderer_mesh(&props).and_then(|mesh| {
                mesh.with_read(|data, _| {
                    let positions: Vec<[f32; 3]> =
                        data.vertices.iter().map(|vertex| vertex.position).collect();
                    EditMesh::from_triangles(&positions, &data.indices)
                })
                .ok()
                .flatten()
            })
        };
        let Some(mesh) = mesh else {
            self.status =
                "This part's mesh can't be edited (terrain or unreadable model)".to_string();
            return;
        };
        self.studio.mesh_edit = Some(MeshEditState {
            entity: id,
            component,
            mode: MeshEditMode::Face,
            mesh,
            selected_faces: BTreeSet::new(),
            selected_vertices: BTreeSet::new(),
            drag: None,
            saved_path: None,
            readout: None,
        });
        self.status =
            "Editing mesh: click faces, drag to push or pull, Ctrl+drag to extrude".to_string();
    }

    /// Save the edited polygons and point the part at them.
    fn commit_mesh_edit(&mut self) {
        let Some(edit) = self.studio.mesh_edit.as_ref() else {
            return;
        };
        let (entity, component) = (edit.entity, edit.component);
        let obj = edit.mesh.to_obj();
        let current = self
            .scene
            .entity(entity)
            .and_then(|entity| entity.components.get(component))
            .and_then(|component| match component {
                Component::Core { props, .. } => prop_string_like(props, &["mesh_path"]),
                _ => None,
            })
            .unwrap_or_default();
        let _ = current;
        // Every edit gets a new file so undo, which restores the old path,
        // also restores the old shape.
        let name: String = self
            .scene
            .entity(entity)
            .map(|entity| entity.name.clone())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let name = name.trim_matches('-').to_string();
        let path = (1..)
            .map(|revision| format!("{EDITED_MESH_DIR}/{name}-{entity}-{revision}.obj"))
            .find(|path| !self.project_root.join(path).exists())
            .expect("an unused file name");
        let full = self.project_root.join(&path);
        if let Some(parent) = full.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.status = format!("Couldn't save the mesh: {error}");
            return;
        }
        if let Err(error) = std::fs::write(&full, obj) {
            self.status = format!("Couldn't save the mesh: {error}");
            return;
        }
        self.mesh_cache.borrow_mut().remove(&path);
        if let Some(Component::Core { props, .. }) = self
            .scene
            .entity_mut(entity)
            .and_then(|entity| entity.components.get_mut(component))
        {
            let mut renderer = Component::Core {
                name: "MeshRenderer3D".to_string(),
                props: std::mem::take(props),
            };
            renderer.set_core_text("mesh_path", &path);
            if let Component::Core { props: updated, .. } = renderer {
                *props = updated;
            }
        }
        if let Some(edit) = self.studio.mesh_edit.as_mut() {
            edit.saved_path = Some(path);
        }
        self.preview_runtime = None;
        self.mark_dirty();
    }

    /// Draw the cage of the part being edited and handle picking and drags.
    /// Returns true when it used the pointer this frame.
    pub(super) fn mesh_edit_viewport(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        view_projection: Mat4,
    ) -> bool {
        let Some(mut edit) = self.studio.mesh_edit.take() else {
            return false;
        };
        let Some(model) = self.entity_world_model_3d(edit.entity) else {
            return false;
        };
        if let Some(saved) = edit.saved_path.as_deref() {
            let current = self
                .scene
                .entity(edit.entity)
                .and_then(|entity| entity.components.get(edit.component))
                .and_then(|component| match component {
                    Component::Core { props, .. } => prop_string_like(props, &["mesh_path"]),
                    _ => None,
                })
                .unwrap_or_default();
            if current != saved {
                // Undo or an Inspector edit changed the mesh: reload it.
                let (entity, mode) = (edit.entity, edit.mode);
                let previous_selection = self.selected;
                self.selected = Some(entity);
                self.toggle_mesh_edit();
                self.selected = previous_selection;
                if let Some(edit) = self.studio.mesh_edit.as_mut() {
                    edit.mode = mode;
                }
                return false;
            }
        }
        let theme = self.config.theme.clone();
        let camera = self.viewport_camera_3d.position;
        let projected: Vec<Option<(f32, f32, f32)>> = edit
            .mesh
            .positions
            .iter()
            .map(|position| {
                project_world_point(view_projection, model.transform_point(*position), area)
            })
            .collect();
        let world_normal = |mesh: &EditMesh, face: &[usize]| {
            normalized_vec3(model.transform_direction(mesh.face_normal(face)))
        };

        // A push/pull arrow on each selected face, about 56 px long.
        let display_scale = viewport_display_scale(ui.input.display_scale);
        let pixels_to_world = |point: Vec3| {
            let distance = length_vec3(sub_vec3(point, camera)).max(0.01);
            2.0 * distance * (self.viewport_camera_3d.fov.to_radians() * 0.5).tan()
                / area.h.max(1.0)
        };
        // (face, screen start, screen tip)
        type Arrow = (usize, (f32, f32), (f32, f32));
        let arrows: Vec<Arrow> = if edit.mode == MeshEditMode::Face {
            edit.selected_faces
                .iter()
                .take(16)
                .filter_map(|&index| {
                    let face = edit.mesh.faces.get(index)?;
                    let centre = model.transform_point(edit.mesh.face_centre(face));
                    let normal = world_normal(&edit.mesh, face);
                    let tip = add_vec3(centre, scale_vec3(normal, pixels_to_world(centre) * 56.0 * display_scale));
                    let from = project_world_point(view_projection, centre, area)?;
                    let to = project_world_point(view_projection, tip, area)?;
                    Some((index, (from.0, from.1), (to.0, to.1)))
                })
                .collect()
        } else {
            Vec::new()
        };

        // Hover: a selected face's arrow, then the front-most face containing
        // the cursor, or the nearest vertex.
        let (mx, my) = (ui.input.mouse_x, ui.input.mouse_y);
        let inside = area.contains(mx, my);
        let mut hovered_face = None;
        let mut hovered_vertex = None;
        let mut hovered_arrow = None;
        if inside && edit.drag.is_none() {
            for &(index, from, to) in &arrows {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let length_sq = (dx * dx + dy * dy).max(1.0e-6);
                let t = (((mx - from.0) * dx + (my - from.1) * dy) / length_sq).clamp(0.0, 1.0);
                let (px, py) = (from.0 + dx * t, from.1 + dy * t);
                if (px - mx).powi(2) + (py - my).powi(2) <= (9.0 * display_scale).powi(2) {
                    hovered_arrow = Some(index);
                }
            }
        }
        if inside && edit.drag.is_none() && hovered_arrow.is_none() {
            match edit.mode {
                MeshEditMode::Face => {
                    let mut best = f32::INFINITY;
                    for (index, face) in edit.mesh.faces.iter().enumerate() {
                        let centre = model.transform_point(edit.mesh.face_centre(face));
                        if dot_vec3(world_normal(&edit.mesh, face), sub_vec3(camera, centre)) <= 0.0
                        {
                            continue;
                        }
                        let Some(points) = face
                            .iter()
                            .map(|&vertex| projected[vertex].map(|(x, y, _)| (x, y)))
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        let depth = length_vec3(sub_vec3(centre, camera));
                        if depth < best && point_in_polygon(&points, mx, my) {
                            best = depth;
                            hovered_face = Some(index);
                        }
                    }
                }
                MeshEditMode::Vertex => {
                    let radius = 9.0 * display_scale;
                    let mut best = (radius * radius, f32::INFINITY);
                    for (index, point) in projected.iter().enumerate() {
                        if let Some((x, y, depth)) = point {
                            let distance = (x - mx).powi(2) + (y - my).powi(2);
                            if distance < best.0 || (distance <= best.0 + 1.0 && *depth < best.1) {
                                best = (distance, *depth);
                                hovered_vertex = Some(index);
                            }
                        }
                    }
                }
            }
        }

        // Faces: fill selected and hovered ones, outline every front face.
        for (index, face) in edit.mesh.faces.iter().enumerate() {
            let Some(points) = face
                .iter()
                .map(|&vertex| projected[vertex].map(|(x, y, _)| (x, y)))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let centre = model.transform_point(edit.mesh.face_centre(face));
            let facing = dot_vec3(world_normal(&edit.mesh, face), sub_vec3(camera, centre)) > 0.0;
            let selected = edit.mode == MeshEditMode::Face && edit.selected_faces.contains(&index);
            let fill = if selected {
                Some([255, 170, 40, 120])
            } else if hovered_face == Some(index) {
                Some([theme.accent[0], theme.accent[1], theme.accent[2], 110])
            } else {
                None
            };
            if let Some(fill) = fill.filter(|_| facing) {
                for corner in 1..points.len() - 1 {
                    ui.painter
                        .fill_triangle(points[0], points[corner], points[corner + 1], fill);
                }
            }
            let (edge, width) = if selected && facing {
                ([255, 190, 70, 255], 2.5)
            } else if hovered_face == Some(index) && facing {
                (theme.accent, 2.5)
            } else if facing {
                ([235, 240, 250, 200], 1.5)
            } else {
                ([235, 240, 250, 55], 1.0)
            };
            for corner in 0..points.len() {
                let (a, b) = (points[corner], points[(corner + 1) % points.len()]);
                gizmo_line(&mut ui.painter, a, b, width * display_scale, edge);
            }
        }
        // Push/pull arrows on the selected faces.
        for &(index, from, to) in &arrows {
            let hot = hovered_arrow == Some(index) || edit.drag.is_some();
            let color = if hot { [255, 226, 120, 255] } else { [255, 180, 50, 255] };
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let length = (dx * dx + dy * dy).sqrt();
            if length < 4.0 {
                continue;
            }
            let (ux, uy) = (dx / length, dy / length);
            let head = 12.0 * display_scale;
            let base = (to.0 - ux * head, to.1 - uy * head);
            let width = if hot { 4.0 } else { 3.0 } * display_scale;
            gizmo_line(&mut ui.painter, from, base, width + 2.0 * display_scale, [14, 15, 18, 200]);
            gizmo_line(&mut ui.painter, from, base, width, color);
            let half = 6.5 * display_scale;
            ui.painter.fill_triangle(
                (to.0 + ux * 1.5, to.1 + uy * 1.5),
                (base.0 - uy * (half + 1.5) - ux, base.1 + ux * (half + 1.5) - uy),
                (base.0 + uy * (half + 1.5) - ux, base.1 - ux * (half + 1.5) - uy),
                [14, 15, 18, 200],
            );
            ui.painter.fill_triangle(
                to,
                (base.0 - uy * half, base.1 + ux * half),
                (base.0 + uy * half, base.1 - ux * half),
                color,
            );
            ui.painter.fill_circle(from.0, from.1, 3.5 * display_scale, color);
        }
        if edit.mode == MeshEditMode::Vertex {
            for (index, point) in projected.iter().enumerate() {
                let Some((x, y, _)) = point else { continue };
                let selected = edit.selected_vertices.contains(&index);
                let size = if selected || hovered_vertex == Some(index) {
                    9.0
                } else {
                    6.0
                } * display_scale;
                let color = if selected {
                    [255, 170, 40, 255]
                } else if hovered_vertex == Some(index) {
                    theme.accent
                } else {
                    [235, 240, 250, 230]
                };
                let outline = size + 2.0 * display_scale;
                ui.painter.fill_rect(
                    Rect::new(x - outline * 0.5, y - outline * 0.5, outline, outline),
                    [14, 15, 18, 200],
                );
                ui.painter
                    .fill_rect(Rect::new(x - size * 0.5, y - size * 0.5, size, size), color);
            }
        }

        // 1 and 2 pick the mode; A selects everything in it.
        if inside
            && !ui.has_focus()
            && !ui.input.ctrl
            && !ui.input.right_down
            && edit.drag.is_none()
        {
            match ui.input.typed.as_str() {
                "1" => edit.mode = MeshEditMode::Face,
                "2" => edit.mode = MeshEditMode::Vertex,
                "a" | "A" if !self.config.settings.viewport_fly_without_mouse_hold => match edit.mode {
                    MeshEditMode::Face => edit.selected_faces = (0..edit.mesh.faces.len()).collect(),
                    MeshEditMode::Vertex => {
                        edit.selected_vertices = (0..edit.mesh.positions.len()).collect()
                    }
                },
                _ => {}
            }
        }

        // Ctrl+E extrudes the selected faces by one snap step.
        if ui.input.command_key == 'e'
            && edit.mode == MeshEditMode::Face
            && !edit.selected_faces.is_empty()
        {
            let step = self.config.layout.grid_3d.clamp(0.0001, 100_000.0);
            let normal = edit.selected_faces.iter().fold(Vec3::ZERO, |sum, &face| {
                add_vec3(sum, world_normal(&edit.mesh, &edit.mesh.faces[face]))
            });
            let normal = normalized_vec3(normal);
            let moved = edit.mesh.extrude(&edit.selected_faces);
            if let Some(local) = inverse_transform_direction_3d(model, scale_vec3(normal, step)) {
                for vertex in moved {
                    edit.mesh.positions[vertex] = add_vec3(edit.mesh.positions[vertex], local);
                }
            }
            self.studio.mesh_edit = Some(edit);
            self.commit_mesh_edit();
            self.status = "Extruded faces".to_string();
            return true;
        }

        let ray = viewport_mouse_ray_3d(self.viewport_camera_3d, area, mx, my);
        let mut used = false;
        if inside && ui.input.mouse_pressed && !ui.input.alt {
            used = true;
            match edit.mode {
                MeshEditMode::Face => match hovered_arrow.or(hovered_face) {
                    Some(face) => {
                        if ui.input.shift {
                            if !edit.selected_faces.remove(&face) {
                                edit.selected_faces.insert(face);
                            }
                        } else if !edit.selected_faces.contains(&face) {
                            edit.selected_faces = BTreeSet::from([face]);
                        }
                        if edit.selected_faces.contains(&face) {
                            let normal = world_normal(&edit.mesh, &edit.mesh.faces[face]);
                            let vertices: Vec<usize> = if ui.input.ctrl {
                                edit.mesh.extrude(&edit.selected_faces)
                            } else {
                                let set: BTreeSet<usize> = edit
                                    .selected_faces
                                    .iter()
                                    .flat_map(|&face| edit.mesh.faces[face].iter().copied())
                                    .collect();
                                set.into_iter().collect()
                            };
                            let origin = model
                                .transform_point(edit.mesh.face_centre(&edit.mesh.faces[face]));
                            if let Some(start_t) =
                                line_parameter_closest_to_ray(origin, normal, ray)
                            {
                                edit.drag = Some(MeshEditDrag {
                                    start_mouse: (mx, my),
                                    moved: ui.input.ctrl,
                                    extruding: ui.input.ctrl,
                                    start_positions: vertices
                                        .iter()
                                        .map(|&v| edit.mesh.positions[v])
                                        .collect(),
                                    vertices,
                                    kind: MeshDragKind::Along {
                                        origin,
                                        direction: normal,
                                        start_t,
                                    },
                                });
                            }
                        }
                    }
                    None if !ui.input.shift => edit.selected_faces.clear(),
                    None => {}
                },
                MeshEditMode::Vertex => match hovered_vertex {
                    Some(vertex) => {
                        if ui.input.shift {
                            if !edit.selected_vertices.remove(&vertex) {
                                edit.selected_vertices.insert(vertex);
                            }
                        } else if !edit.selected_vertices.contains(&vertex) {
                            edit.selected_vertices = BTreeSet::from([vertex]);
                        }
                        if edit.selected_vertices.contains(&vertex) {
                            let vertices: Vec<usize> =
                                edit.selected_vertices.iter().copied().collect();
                            edit.drag = Some(MeshEditDrag {
                                start_mouse: (mx, my),
                                moved: false,
                                extruding: false,
                                start_positions: vertices
                                    .iter()
                                    .map(|&v| edit.mesh.positions[v])
                                    .collect(),
                                vertices,
                                kind: MeshDragKind::Plane {
                                    origin: model.transform_point(edit.mesh.positions[vertex]),
                                    normal: camera_forward(self.viewport_camera_3d.euler),
                                },
                            });
                        }
                    }
                    None if !ui.input.shift => edit.selected_vertices.clear(),
                    None => {}
                },
            }
        }

        if let Some(mut drag) = edit.drag.take() {
            used = true;
            if ui.input.mouse_down {
                let snap = self.config.layout.snap && !ui.input.shift;
                let step = self.config.layout.grid_3d.clamp(0.0001, 100_000.0);
                let snap_value = |value: f32| {
                    if snap {
                        (value / step).round() * step
                    } else {
                        value
                    }
                };
                let world_delta = match drag.kind {
                    MeshDragKind::Along {
                        origin,
                        direction,
                        start_t,
                    } => line_parameter_closest_to_ray(origin, direction, ray)
                        .map(|t| scale_vec3(direction, snap_value(t - start_t))),
                    MeshDragKind::Plane { origin, normal } => {
                        let denominator = dot_vec3(ray.1, normal);
                        (denominator.abs() > 1.0e-5).then(|| {
                            let t = dot_vec3(sub_vec3(origin, ray.0), normal) / denominator;
                            let hit = add_vec3(ray.0, scale_vec3(ray.1, t));
                            let delta = sub_vec3(hit, origin);
                            Vec3::new(
                                snap_value(delta.x),
                                snap_value(delta.y),
                                snap_value(delta.z),
                            )
                        })
                    }
                };
                let pixels = (mx - drag.start_mouse.0).abs() + (my - drag.start_mouse.1).abs();
                if pixels > 2.0 {
                    drag.moved = true;
                }
                if drag.moved
                    && let Some(world_delta) = world_delta
                    && let Some(local) = inverse_transform_direction_3d(model, world_delta)
                {
                    for (vertex, start) in drag.vertices.iter().zip(&drag.start_positions) {
                        edit.mesh.positions[*vertex] = add_vec3(*start, local);
                    }
                    let readout = match drag.kind {
                        MeshDragKind::Along { direction, .. } => {
                            let signed = dot_vec3(world_delta, direction);
                            format!(
                                "{} {:+.2}",
                                if drag.extruding { "Extrude" } else if signed >= 0.0 { "Pull" } else { "Push" },
                                signed
                            )
                        }
                        MeshDragKind::Plane { .. } => {
                            format!("Move {:.2}", length_vec3(world_delta))
                        }
                    };
                    self.status = format!("Mesh: {readout} units");
                    edit.readout = Some(readout);
                }
                edit.drag = Some(drag);
            } else if drag.moved {
                edit.readout = None;
                self.studio.mesh_edit = Some(edit);
                self.commit_mesh_edit();
                return true;
            } else {
                edit.readout = None;
            }
        }
        if let Some(readout) = edit.readout.as_deref().filter(|_| edit.drag.is_some()) {
            let width = ui.painter.text_width(readout, 13.0) + 14.0;
            let chip = Rect::new(mx + 16.0, my + 12.0, width, 22.0);
            ui.painter.fill_round_rect(chip, 5.0, [14, 16, 20, 225]);
            ui.painter
                .text(chip.x + 7.0, chip.y + 4.0, readout, 13.0, [255, 226, 150, 255]);
        }
        self.studio.mesh_edit = Some(edit);
        used
    }

    /// Mode switch and actions over the Scene view while editing, plus a
    /// card at the bottom that says what to do next.
    pub(super) fn mesh_edit_toolbar(&mut self, ui: &mut Ui, area: Rect) {
        let Some(edit) = self.studio.mesh_edit.as_ref() else {
            return;
        };
        let mode = edit.mode;
        let faces = edit.selected_faces.len();
        let vertices = edit.selected_vertices.len();
        let dragging = edit.drag.is_some();
        let name = self
            .scene
            .entity(edit.entity)
            .map(|entity| entity.name.clone())
            .unwrap_or_default();
        let theme = self.config.theme.clone();
        let h = TOOLBAR_H - 12.0;
        let gap = 5.0;
        let title = format!("Editing {name}");
        let title_w = ui.painter.text_width(&title, 13.0).min(180.0);
        let label_w = |ui: &Ui, text: &str| h + ui.painter.text_width(text, 14.0) + 10.0;
        let buttons = [
            label_w(ui, "Faces"),
            label_w(ui, "Vertices"),
            label_w(ui, "Extrude"),
            h,
            label_w(ui, "Done"),
        ];
        let width = 12.0 + title_w + 14.0 + buttons.iter().sum::<f32>() + gap * 4.0 + 16.0 + 12.0;
        let bar = Rect::new(area.x + (area.w - width) * 0.5, area.y + 8.0, width, h + 12.0);
        ui.painter.fill_round_rect(bar, theme.corner_radius + 2.0, theme.toolbar);
        ui.painter
            .stroke_round_rect(bar, theme.corner_radius + 2.0, theme.border);
        let top = bar.y + 6.0;
        ui.painter.text_clipped(
            bar.x + 12.0,
            top + (h - 13.0) * 0.5,
            &title,
            13.0,
            theme.text_dim,
            title_w,
        );
        let mut x = bar.x + 12.0 + title_w + 14.0;
        for (label, glyph, target, keys, width) in [
            ("Faces", icon::CROP_SQUARE, MeshEditMode::Face, "1", buttons[0]),
            ("Vertices", icon::MY_LOCATION, MeshEditMode::Vertex, "2", buttons[1]),
        ] {
            let rect = Rect::new(x, top, width, h);
            if ui.strip_pill(rect, glyph, label, mode == target)
                && let Some(edit) = self.studio.mesh_edit.as_mut()
            {
                edit.mode = target;
                edit.drag = None;
            }
            ui.tooltip(
                rect,
                &format!(
                    "{label} mode ({keys}): click {} to select them",
                    label.to_lowercase()
                ),
            );
            x += width + gap;
        }
        ui.painter
            .fill_rect(Rect::new(x + 3.0, top + 4.0, 1.0, h - 8.0), theme.border);
        x += 11.0;
        let extrude = Rect::new(x, top, buttons[2], h);
        let can_extrude = mode == MeshEditMode::Face && faces > 0;
        if ui.strip_pill(extrude, icon::ARROW_UPWARD, "Extrude", false) && can_extrude {
            ui.input.command_key = 'e';
        }
        if !can_extrude {
            // Dim it: there is nothing to extrude yet.
            ui.painter
                .fill_round_rect(extrude, theme.corner_radius, [theme.toolbar[0], theme.toolbar[1], theme.toolbar[2], 140]);
        }
        ui.tooltip(
            extrude,
            if can_extrude {
                "Extrude the selected faces one step (Ctrl+E)"
            } else {
                "Select one or more faces to extrude them (Ctrl+E)"
            },
        );
        x += buttons[2] + gap;
        let all = Rect::new(x, top, h, h);
        if ui.strip_pill(all, icon::SELECT_ALL, "", false)
            && let Some(edit) = self.studio.mesh_edit.as_mut()
        {
            match edit.mode {
                MeshEditMode::Face => edit.selected_faces = (0..edit.mesh.faces.len()).collect(),
                MeshEditMode::Vertex => {
                    edit.selected_vertices = (0..edit.mesh.positions.len()).collect()
                }
            }
        }
        ui.tooltip(all, "Select all (A)");
        x += h + gap;
        let done = Rect::new(x, top, buttons[4], h);
        if ui.strip_pill(done, icon::CHECK, "Done", true) || (ui.input.escape && !dragging) {
            self.studio.mesh_edit = None;
            self.status = "Finished editing mesh".to_string();
            return;
        }
        ui.tooltip(done, "Stop editing the mesh (Esc)");

        // What to do next, for the current mode and selection.
        let snap = if self.config.layout.snap {
            format!("Snaps to {} units; hold Shift to move freely", format_num(self.config.layout.grid_3d))
        } else {
            "Snapping is off".to_string()
        };
        let (headline, detail) = match (mode, dragging) {
            (_, true) => ("Release to finish".to_string(), snap),
            (MeshEditMode::Face, false) if faces == 0 => (
                "Click a face to select it".to_string(),
                "Shift+click adds more faces. Press 2 to work with vertices.".to_string(),
            ),
            (MeshEditMode::Face, false) => (
                format!(
                    "{faces} face{} selected: drag the arrow to push or pull",
                    if faces == 1 { "" } else { "s" }
                ),
                "Ctrl+drag extrudes new geometry. Ctrl+E extrudes one step.".to_string(),
            ),
            (MeshEditMode::Vertex, false) if vertices == 0 => (
                "Click a corner to select it".to_string(),
                "Shift+click adds more. Press 1 to work with faces.".to_string(),
            ),
            (MeshEditMode::Vertex, false) => (
                format!(
                    "{vertices} corner{} selected: drag to move",
                    if vertices == 1 { "" } else { "s" }
                ),
                "They slide in the plane facing the camera.".to_string(),
            ),
        };
        let card_w = ui
            .painter
            .text_width(&headline, 14.0)
            .max(ui.painter.text_width(&detail, 12.0))
            + 28.0;
        let card = Rect::new(
            area.x + (area.w - card_w) * 0.5,
            area.bottom() - 92.0,
            card_w,
            48.0,
        );
        ui.painter
            .fill_round_rect(card, theme.corner_radius + 2.0, [14, 16, 20, 215]);
        ui.painter
            .text(card.x + 14.0, card.y + 7.0, &headline, 14.0, [240, 242, 248, 255]);
        ui.painter
            .text(card.x + 14.0, card.y + 27.0, &detail, 12.0, [170, 176, 190, 255]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_faces_point_outwards_and_extrude_adds_walls() {
        let mut mesh = EditMesh::cube(Vec3::new(1.0, 1.0, 1.0));
        for face in &mesh.faces {
            let normal = mesh.face_normal(face);
            let centre = mesh.face_centre(face);
            assert!(
                dot_vec3(normal, centre) > 0.4,
                "face {face:?} points inwards"
            );
        }
        let top = mesh
            .faces
            .iter()
            .position(|face| mesh.face_normal(face).y > 0.9)
            .expect("top face");
        let moved = mesh.extrude(&BTreeSet::from([top]));
        assert_eq!(moved.len(), 4);
        assert_eq!(mesh.faces.len(), 10);
        for vertex in &moved {
            mesh.positions[*vertex].y += 1.0;
        }
        for face in &mesh.faces {
            let normal = mesh.face_normal(face);
            let centre = mesh.face_centre(face);
            let from_axis = Vec3::new(centre.x, centre.y - 0.5, centre.z);
            assert!(
                dot_vec3(normal, from_axis) > 0.0,
                "face {face:?} with normal {normal:?} points inwards after extrude"
            );
        }
        let round_trip = EditMesh::parse_obj(&mesh.to_obj()).expect("obj");
        assert_eq!(round_trip.faces, mesh.faces);
        assert_eq!(round_trip.positions.len(), mesh.positions.len());
        // The engine's importer reads the file too.
        let dir = std::env::temp_dir().join(format!("neolove-mesh-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("edited.obj");
        std::fs::write(&path, mesh.to_obj()).expect("write");
        let imported = crate::mesh::import_from_path(&path).expect("import");
        let triangles = imported
            .with_read(|data, _| data.indices.len() / 3)
            .expect("read");
        assert_eq!(triangles, 20);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn triangle_meshes_weld_into_quads() {
        let cube = crate::mesh::primitive_mesh("cube", Default::default()).expect("cube");
        let mesh = cube
            .with_read(|data, _| {
                let positions: Vec<[f32; 3]> =
                    data.vertices.iter().map(|vertex| vertex.position).collect();
                EditMesh::from_triangles(&positions, &data.indices)
            })
            .expect("read")
            .expect("mesh");
        assert_eq!(mesh.positions.len(), 8);
        assert_eq!(mesh.faces.len(), 6);
        assert!(mesh.faces.iter().all(|face| face.len() == 4));
    }
}
