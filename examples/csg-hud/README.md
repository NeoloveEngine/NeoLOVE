# CSG and HUD

Run with `neolove run examples/csg-hud` or open the project in the editor.

A cylinder is subtracted from a cube with the MeshRenderer3D brush. Its mesh
collider uses the generated geometry. A rigid-body sphere bounces under gravity
and the Launch ball button applies an upward mass-dependent impulse. The HUD
uses a ScreenSpace root and displays after scene tonemapping. Point-light
falloff and specular strength are authored independently.
