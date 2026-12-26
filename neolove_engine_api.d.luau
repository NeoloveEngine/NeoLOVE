-- neolove engine api definitions

export type Color4Value = {
	r: number,
	g: number,
	b: number,
	a: number,
}

export type Vec2 = {
	x: number,
	y: number,
}

export type Vec3 = {
	x: number,
	y: number,
	z: number,
}

-- The Vec3 that the engine gives out. It can calculate: + - * / work, too.
export type Vec3Value = typeof(setmetatable({} :: {
	x: number,
	y: number,
	z: number,
	-- How long it is.
	magnitude: number,
	-- The same direction with length 1.
	unit: Vec3Value,
	add: (self: Vec3Value, other: Vec3) -> Vec3Value,
	sub: (self: Vec3Value, other: Vec3) -> Vec3Value,
	-- `mul(-1)` turns it around.
	mul: (self: Vec3Value, factor: number) -> Vec3Value,
	-- 1 for unit vectors that point the same way, 0 at a right angle, -1 for opposites.
	dot: (self: Vec3Value, other: Vec3) -> number,
	-- A direction at a right angle to both.
	cross: (self: Vec3Value, other: Vec3) -> Vec3Value,
	-- From here (0) to the goal (1).
	lerp: (self: Vec3Value, goal: Vec3, alpha: number) -> Vec3Value,
	distanceTo: (self: Vec3Value, other: Vec3) -> number,
	-- In degrees.
	angleTo: (self: Vec3Value, other: Vec3) -> number,
}, {} :: {
	__add: (Vec3Value, Vec3) -> Vec3Value,
	__sub: (Vec3Value, Vec3) -> Vec3Value,
	__mul: ((Vec3Value, number) -> Vec3Value) & ((number, Vec3Value) -> Vec3Value) & ((Vec3Value, Vec3) -> Vec3Value),
	__div: (Vec3Value, number) -> Vec3Value,
	__unm: (Vec3Value) -> Vec3Value,
	__eq: (Vec3Value, Vec3Value) -> boolean,
}))

-- A place and a rotation in 3D. It never changes; its methods return a new one.
-- `a * b` is b seen from a, `pose * point` brings a point into the world, and
-- `pose + vector` moves it.
export type Pose = typeof(setmetatable({} :: {
	x: number,
	y: number,
	z: number,
	position: Vec3Value,
	-- Degrees, like an entity's rotation_x, rotation_y and rotation_z.
	rotation: Vec3Value,
	-- Where it faces, with length 1.
	lookVector: Vec3Value,
	rightVector: Vec3Value,
	upVector: Vec3Value,
	-- Move along its own axes. Forward is -z.
	offset: (self: Pose, x: number, y: number, z: number) -> Pose,
	-- Turn around its own axes, in degrees.
	turn: (self: Pose, x: number, y: number, z: number) -> Pose,
	-- Go to a place, and keep the rotation.
	moveTo: (self: Pose, position: Vec3) -> Pose,
	-- Move along the world's axes.
	moveBy: (self: Pose, movement: Vec3) -> Pose,
	-- Turn to face a place.
	face: (self: Pose, target: Vec3, up: Vec3?) -> Pose,
	-- From here (0) to the goal (1), turning the short way.
	lerp: (self: Pose, goal: Pose, alpha: number) -> Pose,
	-- The other pose, seen from this one, in the world.
	mul: (self: Pose, other: Pose) -> Pose,
	-- The other pose in the world, seen from this one.
	toLocal: (self: Pose, other: Pose) -> Pose,
	inverse: (self: Pose) -> Pose,
	pointToWorld: (self: Pose, point: Vec3) -> Vec3Value,
	pointToLocal: (self: Pose, point: Vec3) -> Vec3Value,
	directionToWorld: (self: Pose, direction: Vec3) -> Vec3Value,
	directionToLocal: (self: Pose, direction: Vec3) -> Vec3Value,
	-- How far the rotations are apart, in degrees.
	angleTo: (self: Pose, other: Pose) -> number,
}, {} :: {
	__mul: ((Pose, Pose) -> Pose) & ((Pose, Vec3Value) -> Vec3Value),
	__add: (Pose, Vec3) -> Pose,
	__sub: (Pose, Vec3) -> Pose,
	__eq: (Pose, Pose) -> boolean,
}))

export type PoseModule = {
	-- At the origin, not turned.
	identity: Pose,
	new: (x: number?, y: number?, z: number?) -> Pose,
	-- A place, and a rotation in degrees.
	at: (position: Vec3, rotation: Vec3?) -> Pose,
	-- Degrees, like an entity's rotation_x, rotation_y and rotation_z.
	fromRotation: (x: number, y: number, z: number) -> Pose,
	fromAxisAngle: (axis: Vec3, degrees: number) -> Pose,
	-- At one place, facing another.
	lookAt: (from: Vec3, target: Vec3, up: Vec3?) -> Pose,
	-- At a place, facing a direction.
	lookAlong: (from: Vec3, direction: Vec3, up: Vec3?) -> Pose,
}

export type PositionPivot = "center" | "top_right"

export type EntityListenEvent = "leftClick" | "rightClick" | "middleClick" | "scrollUp" | "scrollDown" | "mouseEntered" | "mouseExited"

export type EntityListenInfo = {
	kind: EntityListenEvent,
	type: EntityListenEvent,
	button: "left" | "right" | "middle"?,
	x: number,
	y: number,
	mouseX: number,
	mouseY: number,
	localX: number,
	localY: number,
	local_x: number,
	local_y: number,
	wheelX: number,
	wheelY: number,
	amount: number,
}

export type Connection = {
	Disconnect: (self: Connection) -> boolean,
	disconnect: (self: Connection) -> boolean,
	IsConnected: (self: Connection) -> boolean,
	isConnected: (self: Connection) -> boolean,
}

export type Entity = {
	id: number,
	name: string,
	x: number,
	y: number,
	-- 3D position. The X/Y axes continue to use x and y.
	position_z: number,
	anchor_x: number,
	anchor_y: number,
	pivot_x: number?,
	pivot_y: number?,
	rotation: number,
	-- XYZ Euler angles in degrees for 3D transforms.
	rotation_x: number,
	rotation_y: number,
	rotation_z: number,
	rotation_pivot: string,
	rotation_pivot_x: number?,
	rotation_pivot_y: number?,
	position_pivot: PositionPivot?,
	z: number,
	size_x: number,
	size_y: number,
	scale: number,
	scale_x: number,
	scale_y: number,
	scale_z: number,
	raycastable: boolean?,
	-- Hides the parts of descendants that fall outside this entity's bounds.
	clip_children: boolean?,
	screen_space: boolean?,
	parent: Entity?,
	children: { Entity },
	components: { ComponentInstance },
	listen: (self: Entity, event: EntityListenEvent | string, callback: (entity: Entity, event: EntityListenInfo) -> ()) -> Connection,
	Listen: (self: Entity, event: EntityListenEvent | string, callback: (entity: Entity, event: EntityListenInfo) -> ()) -> Connection,
	delete: (self: Entity) -> (),
	Delete: (self: Entity) -> (),
	addComponent: <T>(self: Entity, component: T) -> T & ComponentInstance,
	AddComponent: <T>(self: Entity, component: T) -> T & ComponentInstance,
	removeComponent: (self: Entity, target: number | ComponentInstance) -> boolean,
	RemoveComponent: (self: Entity, target: number | ComponentInstance) -> boolean,
	-- The first component of a kind, such as `core.Rect2D`, a component's name or a script's file name; nil if there is none.
	getComponent: ((self: Entity, component: string) -> ComponentInstance?) & (<T>(self: Entity, component: T) -> (T & ComponentInstance)?),
	GetComponent: ((self: Entity, component: string) -> ComponentInstance?) & (<T>(self: Entity, component: T) -> (T & ComponentInstance)?),
	-- Every component of a kind, or all of them, in a new list.
	getComponents: ((self: Entity, component: string?) -> { ComponentInstance }) & (<T>(self: Entity, component: T) -> { T & ComponentInstance }),
	GetComponents: ((self: Entity, component: string?) -> { ComponentInstance }) & (<T>(self: Entity, component: T) -> { T & ComponentInstance }),
	hasComponent: (self: Entity, component: Component | string) -> boolean,
	HasComponent: (self: Entity, component: Component | string) -> boolean,
	-- Like `getComponent`, but searches the entity and then everything below it.
	getComponentInChildren: ((self: Entity, component: string) -> ComponentInstance?) & (<T>(self: Entity, component: T) -> (T & ComponentInstance)?),
	GetComponentInChildren: ((self: Entity, component: string) -> ComponentInstance?) & (<T>(self: Entity, component: T) -> (T & ComponentInstance)?),
	-- Like `getComponents`, but searches the entity and everything below it.
	getComponentsInChildren: ((self: Entity, component: string?) -> { ComponentInstance }) & (<T>(self: Entity, component: T) -> { T & ComponentInstance }),
	GetComponentsInChildren: ((self: Entity, component: string?) -> { ComponentInstance }) & (<T>(self: Entity, component: T) -> { T & ComponentInstance }),
	duplicate: (self: Entity, parent: Entity?) -> Entity,
	Duplicate: (self: Entity, parent: Entity?) -> Entity,
	findFirstChild: (self: Entity, name: string) -> Entity?,
	FindFirstChild: (self: Entity, name: string) -> Entity?,
	hasTag: (self: Entity, tag: string) -> boolean,
	HasTag: (self: Entity, tag: string) -> boolean,
	isInLayer: (self: Entity, layer: number) -> boolean,
	IsInLayer: (self: Entity, layer: number) -> boolean,
	-- Compatibility aliases; Tag and Layer are shared by 2D and 3D.
	hasTag3D: (self: Entity, tag: string) -> boolean,
	HasTag3D: (self: Entity, tag: string) -> boolean,
	isInLayer3D: (self: Entity, layer: number) -> boolean,
	IsInLayer3D: (self: Entity, layer: number) -> boolean,
	getWorldPosition: (self: Entity) -> (number, number),
	GetWorldPosition: (self: Entity) -> (number, number),
	getWorldRotation: (self: Entity) -> number,
	GetWorldRotation: (self: Entity) -> number,
	getWorldPosition3D: (self: Entity) -> (number, number, number),
	GetWorldPosition3D: (self: Entity) -> (number, number, number),
	getWorldRotation3D: (self: Entity) -> (number, number, number),
	GetWorldRotation3D: (self: Entity) -> (number, number, number),
	-- Where the entity is and how it is turned in the 3D world.
	getPose: (self: Entity) -> Pose,
	GetPose: (self: Entity) -> Pose,
	setPose: (self: Entity, pose: Pose) -> (),
	SetPose: (self: Entity, pose: Pose) -> (),
	-- The same, seen from its parent.
	getLocalPose: (self: Entity) -> Pose,
	GetLocalPose: (self: Entity) -> Pose,
	setLocalPose: (self: Entity, pose: Pose) -> (),
	SetLocalPose: (self: Entity, pose: Pose) -> (),
	-- Face another entity or a place in the 3D world.
	lookAt: (self: Entity, target: Entity | Vec3, up: Vec3?) -> (),
	LookAt: (self: Entity, target: Entity | Vec3, up: Vec3?) -> (),
	-- Where the entity faces in the 3D world, with length 1.
	getLookVector: (self: Entity) -> Vec3Value,
	GetLookVector: (self: Entity) -> Vec3Value,
	getRightVector: (self: Entity) -> Vec3Value,
	GetRightVector: (self: Entity) -> Vec3Value,
	getUpVector: (self: Entity) -> Vec3Value,
	GetUpVector: (self: Entity) -> Vec3Value,
	isInside: (self: Entity, world_x: number, world_y: number) -> boolean,
	IsInside: (self: Entity, world_x: number, world_y: number) -> boolean,
	[string]: any,
}

export type System = {
	awake: ((self: System) -> ())?,
	update: ((self: System, dt: number) -> ())?,
	lateUpdate: ((self: System, dt: number) -> ())?,
	fixedUpdate: ((self: System, dt: number) -> ())?,
	[string]: any,
}

export type CollisionCallback = (
	selfEntity: Entity,
	selfCollider: Collider2D,
	otherEntity: Entity,
	otherCollider: Collider2D,
	otherId: number
) -> ()

export type Component = {
	name: string?,
	__neolove_component: string?,
	enabled: boolean?,
	awake: ((entity: Entity, component: ComponentInstance) -> ())?,
	update: ((entity: Entity, component: ComponentInstance, dt: number) -> ())?,
	destroy: ((entity: Entity, component: ComponentInstance) -> ())?,
	onDestroy: ((entity: Entity, component: ComponentInstance) -> ())?,
	NEOLOVE_RENDERING: boolean?,
	[string]: any,
}

-- Has the fields of Component itself, because `Component & {}` would make every
-- field that a script adds `any & any`, which Luau refuses to call.
export type ComponentInstance = {
	name: string?,
	__neolove_component: string?,
	awake: ((entity: Entity, component: ComponentInstance) -> ())?,
	update: ((entity: Entity, component: ComponentInstance, dt: number) -> ())?,
	destroy: ((entity: Entity, component: ComponentInstance) -> ())?,
	onDestroy: ((entity: Entity, component: ComponentInstance) -> ())?,
	NEOLOVE_RENDERING: boolean?,
	entity: Entity?,
	-- True unless something switches the component off; while it is off it neither updates nor draws.
	enabled: boolean,
	remove: (self: ComponentInstance) -> boolean,
	Remove: (self: ComponentInstance) -> boolean,
	getEntity: (self: ComponentInstance) -> Entity?,
	GetEntity: (self: ComponentInstance) -> Entity?,
	[string]: any,
}

export type ShaderHandle = {
	setUniform1f: (self: ShaderHandle, name: string, x: number) -> (),
	setUniform2f: (self: ShaderHandle, name: string, x: number, y: number) -> (),
	setUniform3f: (self: ShaderHandle, name: string, x: number, y: number, z: number) -> (),
	setUniform4f: (self: ShaderHandle, name: string, x: number, y: number, z: number, w: number) -> (),
	setUniformColor: (self: ShaderHandle, name: string, color: Color4Value) -> (),
	setTexture: (self: ShaderHandle, name: string, image: ImageHandle) -> (),
}

export type ImageHandle = {
	width: (self: ImageHandle) -> number,
	height: (self: ImageHandle) -> number,
	size: (self: ImageHandle) -> (number, number),
	getPixel: (self: ImageHandle, x: number, y: number) -> Color4Value,
	setPixel: (self: ImageHandle, x: number, y: number, color: Color4Value) -> (),
	fill: (self: ImageHandle, color: Color4Value) -> (),
	upload: (self: ImageHandle) -> (),
	export: (self: ImageHandle, path: string) -> (),
	save: (self: ImageHandle, path: string) -> (),
	unload: (self: ImageHandle) -> (),
	isUnloaded: (self: ImageHandle) -> boolean,
}

export type CubemapFaces<T> = {
	positive_x: T,
	negative_x: T,
	positive_y: T,
	negative_y: T,
	positive_z: T,
	negative_z: T,
}

export type CubemapHandle = {
	size: (self: CubemapHandle) -> number,
	face: (self: CubemapHandle, name: string) -> ImageHandle,
	getFace: (self: CubemapHandle, name: string) -> ImageHandle,
}

-- Vertex and index arguments use Lua's one-based indexing. A vertex accepts
-- flat x/y/z, u/v fields or nested position/normal/uv/tangent tables.
export type MeshVertexInput = {
	x: number?,
	y: number?,
	z: number?,
	u: number?,
	v: number?,
	position: Vec3?,
	normal: Vec3?,
	uv: ({ u: number, v: number } | Vec2)?,
	tangent: ({ x: number, y: number, z: number, w: number })?,
}

export type MeshVertex = {
	x: number,
	y: number,
	z: number,
	nx: number,
	ny: number,
	nz: number,
	u: number,
	v: number,
	tx: number,
	ty: number,
	tz: number,
	tw: number,
}

export type MeshBounds = {
	min_x: number,
	min_y: number,
	min_z: number,
	max_x: number,
	max_y: number,
	max_z: number,
	center_x: number,
	center_y: number,
	center_z: number,
	radius: number,
}

export type MeshMaterial = {
	name: string,
	metallic: number,
	roughness: number,
	double_sided: boolean,
	alpha_mode: "opaque" | "mask" | "blend",
	alpha_cutoff: number,
	base_color_texture: string?,
	normal_texture: string?,
	metallic_roughness_texture: string?,
	emissive_texture: string?,
	base_color_image: ImageHandle?,
	normal_image: ImageHandle?,
	metallic_roughness_image: ImageHandle?,
	emissive_image: ImageHandle?,
	base_color: Color4Value,
	emissive: Color4Value,
}

export type MeshMaterialTextureSlot =
	"base"
	| "base_color"
	| "albedo"
	| "diffuse"
	| "normal"
	| "normal_map"
	| "metallic_roughness"
	| "orm"
	| "emissive"
	| "emission"

export type Material3DOptions = {
	name: string?,
	color: Color4Value?,
	emissive: Color4Value?,
	metallic: number?,
	roughness: number?,
	double_sided: boolean?,
	alpha_mode: ("opaque" | "mask" | "blend")?,
	alpha_cutoff: number?,
	base_color_texture: (string | ImageHandle)?,
	normal_texture: (string | ImageHandle)?,
	metallic_roughness_texture: (string | ImageHandle)?,
	emissive_texture: (string | ImageHandle)?,
}

-- Material handles have shared identity. Successful edits commit atomically,
-- increment revision(), and are visible to every bound renderer next frame.
export type Material3DHandle = {
	revision: (self: Material3DHandle) -> number,
	identity: (self: Material3DHandle) -> number,
	get: (self: Material3DHandle) -> MeshMaterial,
	setColor: (self: Material3DHandle, color: Color4Value) -> number,
	setPbr: (self: Material3DHandle, metallic: number, roughness: number) -> number,
	setEmissive: (self: Material3DHandle, color: Color4Value) -> number,
	setTexture: (self: Material3DHandle, slot: MeshMaterialTextureSlot, source: (string | ImageHandle)?, texCoord: number?) -> number,
	setAlpha: (self: Material3DHandle, mode: "opaque" | "mask" | "blend", cutoff: number?) -> number,
	setDoubleSided: (self: Material3DHandle, enabled: boolean) -> number,
}

export type PhysicsMaterial3DOptions = {
	name: string?,
	friction: number?,
	restitution: number?,
}

export type PhysicsMaterial3DValue = {
	name: string,
	friction: number,
	restitution: number,
}

-- Shared surface response used by every bound Collider3D. Values must remain
-- finite and within 0..1; successful edits are visible on the next update.
export type PhysicsMaterial3DHandle = {
	revision: (self: PhysicsMaterial3DHandle) -> number,
	identity: (self: PhysicsMaterial3DHandle) -> number,
	get: (self: PhysicsMaterial3DHandle) -> PhysicsMaterial3DValue,
	setFriction: (self: PhysicsMaterial3DHandle, friction: number) -> number,
	setRestitution: (self: PhysicsMaterial3DHandle, restitution: number) -> number,
	set: (self: PhysicsMaterial3DHandle, friction: number, restitution: number) -> number,
}

export type PrimitiveMeshKind = "cube" | "sphere" | "plane" | "cylinder" | "capsule" | "cone" | "quad"

-- Options for `assets.terrainMesh`. Without `heightmap`, heights come from seeded fractal noise.
export type TerrainMeshOptions = {
	-- Uniform width/depth in world units (default 64).
	size: number?,
	width: number?,
	depth: number?,
	-- Grid cells per side, 1..1024 (default 128).
	resolution: number?,
	resolution_x: number?,
	resolution_z: number?,
	-- World height of a fully white / maximum sample (default 8).
	height: number?,
	-- Sample value that sits at y = 0 (default 0).
	midlevel: number?,
	-- Grayscale heightmap image or path; UV (0, 0) is the top-left pixel.
	heightmap: (ImageHandle | string)?,
	seed: number?,
	-- Noise features per world unit (default 0.05).
	frequency: number?,
	-- Noise detail layers, 1..12 (default 5).
	octaves: number?,
	persistence: number?,
	lacunarity: number?,
}

export type PrimitiveMeshOptions = {
	-- `size` sets all three axes; axis-specific fields override it.
	size: number?,
	width: number?,
	height: number?,
	depth: number?,
	length: number?,
	size_x: number?,
	size_y: number?,
	size_z: number?,
	radius: number?,
	segments: number?,
	rings: number?,
	segments_x: number?,
	segments_z: number?,
}

-- Mesh handles have shared identity. Successful edits commit atomically,
-- increment revision(), and are visible to renderers and mesh colliders.
export type MeshHandle = {
	revision: (self: MeshHandle) -> number,
	identity: (self: MeshHandle) -> number,
	vertexCount: (self: MeshHandle) -> number,
	indexCount: (self: MeshHandle) -> number,
	triangleCount: (self: MeshHandle) -> number,
	bounds: (self: MeshHandle) -> MeshBounds,
	getVertex: (self: MeshHandle, index: number) -> MeshVertex,
	setVertex: (self: MeshHandle, index: number, vertex: MeshVertexInput, recomputeNormals: boolean?) -> number,
	setPosition: (self: MeshHandle, index: number, x: number, y: number, z: number, recomputeNormals: boolean?) -> number,
	getIndex: (self: MeshHandle, index: number) -> number,
	setIndex: (self: MeshHandle, index: number, vertexIndex: number) -> number,
	replaceGeometry: (self: MeshHandle, vertices: { MeshVertexInput }, indices: { number }?) -> number,
	recomputeNormals: (self: MeshHandle) -> number,
	materialCount: (self: MeshHandle) -> number,
	getMaterial: (self: MeshHandle, index: number) -> MeshMaterial,
	setMaterialTexture: (self: MeshHandle, index: number, slot: MeshMaterialTextureSlot, source: (string | ImageHandle)?, texCoord: number?) -> number,
	setMaterialColor: (self: MeshHandle, index: number, color: Color4Value) -> number,
	setMaterialPbr: (self: MeshHandle, index: number, metallic: number, roughness: number) -> number,
	setMaterialEmissive: (self: MeshHandle, index: number, color: Color4Value) -> number,
	setMaterialAlpha: (self: MeshHandle, index: number, mode: "opaque" | "mask" | "blend", cutoff: number?) -> number,
	setMaterialDoubleSided: (self: MeshHandle, index: number, enabled: boolean) -> number,
	-- Cached imported/primitive handles share geometry and pose. Clone before
	-- independently animating several instances of the same asset.
	cloneDetached: (self: MeshHandle) -> MeshHandle,
	animationNames: (self: MeshHandle) -> { string },
	animationDuration: (self: MeshHandle, name: string) -> number?,
	sampleAnimation: (self: MeshHandle, name: string, time: number, looped: boolean?) -> number,
	playAnimation: (self: MeshHandle, name: string, looped: boolean?, speed: number?) -> (),
	-- Start `name` while the current clip keeps playing and fades out over `duration` seconds.
	-- Move vertices along their normals by `(height(u, v) - midlevel) * strength`, then rebuild normals.
	displace: (self: MeshHandle, heightmap: ImageHandle | string | (u: number, v: number) -> number, strength: number, midlevel: number?) -> number,
	crossFadeAnimation: (self: MeshHandle, name: string, duration: number, looped: boolean?, speed: number?) -> (),
	-- Weight (0..1) of the incoming clip during a crossfade, or nil when none is in progress.
	animationBlendWeight: (self: MeshHandle) -> number?,
	updateAnimation: (self: MeshHandle, deltaSeconds: number) -> boolean,
	pauseAnimation: (self: MeshHandle, paused: boolean?) -> (),
	stopAnimation: (self: MeshHandle) -> (),
	jointCount: (self: MeshHandle) -> number,
}

export type SoundHandle = {
	sampleRate: (self: SoundHandle) -> number,
	channels: (self: SoundHandle) -> number,
	len: (self: SoundHandle) -> number,
	getSample: (self: SoundHandle, index: number) -> number,
	setSample: (self: SoundHandle, index: number, value: number) -> (),
	upload: (self: SoundHandle) -> (),
	export: (self: SoundHandle, path: string) -> (),
	save: (self: SoundHandle, path: string) -> (),
	unload: (self: SoundHandle) -> (),
	isUnloaded: (self: SoundHandle) -> boolean,
}

export type RaycastHit = {
	entity: Entity,
	id: number,
	distance: number,
	x: number,
	y: number,
	normalX: number,
	normalY: number,
	normal_x: number,
	normal_y: number,
}

export type RaycastOptions = {
	ignore: Entity | { Entity }?,
	ignoreEntity: Entity | { Entity }?,
}

-- "nearest": crisp pixel art. "linear": bilinear. "smooth": mipmapped
-- trilinear filtering with alpha-correct edges, best for sprites drawn
-- smaller or larger than their source image.
export type TextureFilterMode = "nearest" | "linear" | "smooth"

export type AppModule = {
	bg: Color4Value,
	antiAliasing: "off" | "standard" | "high" | "ultra",
	-- Sprite scaling filter. "smooth" = mipmapped, halo-free scaling.
	textureFilter: TextureFilterMode?,
	setMaxFps: (fps: number?) -> (),
	getMaxFps: () -> number?,
	setShowFps: (enabled: boolean?) -> (),
	getShowFps: () -> boolean,
	nearestNeighborScaling: boolean,
	setNearestNeighborScaling: (enabled: boolean?) -> (),
	getNearestNeighborScaling: () -> boolean,
	setTextureFilter: (mode: TextureFilterMode?) -> (),
	getTextureFilter: () -> TextureFilterMode,
	setAntiAliasing: (mode: ("off" | "standard" | "high" | "ultra")?) -> (),
	getAntiAliasing: () -> "off" | "standard" | "high" | "ultra",
}

export type InputModule = {
	isKeyDown: (key: string) -> boolean,
	isKeyPressed: (key: string) -> boolean,
	isKeyReleased: (key: string) -> boolean,
	isMouseDown: (button: string?) -> boolean,
	isMousePressed: (button: string?) -> boolean,
	isMouseReleased: (button: string?) -> boolean,
	getMouseWheel: () -> (number, number),
	isScrollingIn: () -> boolean,
	isScrollingOut: () -> boolean,
	getScrollInAmount: () -> number,
	getMouseDelta: () -> (number, number),
	setMouseLocked: (locked: boolean) -> (),
	isMouseLocked: () -> boolean,
	-- Player preference for MouseLook3D: flips each component's own invert settings.
	setInvertMouse: (invertX: boolean, invertY: boolean) -> (),
	getInvertMouse: () -> (boolean, boolean),
	getLastKeyPressed: () -> string?,
	getCharPressed: () -> string?,
	-- Give an action the keys that trigger it, instead of those it had. Besides key
	-- names there are "mouse left", "mouse right", "mouse middle", "wheel up" and "wheel down".
	bindAction: (name: string, bindings: string | { string }) -> (),
	unbindAction: (name: string) -> boolean,
	getActionBindings: (name: string) -> { string }?,
	-- An action goes down with the first of its keys and up with the last one.
	isActionDown: (name: string) -> boolean,
	isActionPressed: (name: string) -> boolean,
	isActionReleased: (name: string) -> boolean,
	-- -1, 0 or 1 for two opposite actions.
	getAxis: (negative: string, positive: string) -> number,
	-- A direction of length 0 or 1 for four actions. Down is positive, like `y` in 2D.
	getVector: (left: string, right: string, up: string, down: string) -> (number, number),
	showKeyboard: (implicit: boolean?) -> boolean,
	openKeyboard: (implicit: boolean?) -> boolean,
	hideKeyboard: (implicitOnly: boolean?) -> boolean,
	closeKeyboard: (implicitOnly: boolean?) -> boolean,
}

export type CsgOperation = "union" | "difference" | "intersection"
export type CsgTransform = {
	position: Vec3?,
	rotation: Vec3?,
	scale: Vec3?,
}

export type AssetsModule = {
	loadImage: (pathOrBase64Png: string) -> ImageHandle,
	loadImageBase64: (base64Png: string) -> ImageHandle,
	loadCubemap: (faces: CubemapFaces<string>) -> CubemapHandle,
	loadCubeMap: (faces: CubemapFaces<string>) -> CubemapHandle,
	newCubemap: (faces: CubemapFaces<ImageHandle>) -> CubemapHandle,
	newCubeMap: (faces: CubemapFaces<ImageHandle>) -> CubemapHandle,
	-- Imports .obj, .gltf, .glb, or ASCII/binary .fbx geometry. glTF/GLB image
	-- dependencies and supported glTF/ASCII-FBX armatures are retained by the mesh.
	loadMesh: (path: string) -> MeshHandle,
	primitiveMesh: (kind: PrimitiveMeshKind | string, options: PrimitiveMeshOptions?) -> MeshHandle,
	booleanMesh: (left: MeshHandle, right: MeshHandle, operation: CsgOperation, transform: CsgTransform?) -> MeshHandle,
	-- Build an independent heightmap or procedural-noise terrain grid centered on the origin.
	terrainMesh: (options: TerrainMeshOptions?) -> MeshHandle,
	newMesh: (vertices: { MeshVertexInput }, indices: { number }?) -> MeshHandle,
	newMaterial3D: (options: Material3DOptions?) -> Material3DHandle,
	newMaterial: (options: Material3DOptions?) -> Material3DHandle,
	newPhysicsMaterial3D: (options: PhysicsMaterial3DOptions?) -> PhysicsMaterial3DHandle,
	newPhysicsMaterial: (options: PhysicsMaterial3DOptions?) -> PhysicsMaterial3DHandle,
	-- .neomaterial texture sources resolve relative to the material file.
	loadMaterial3D: (path: string) -> Material3DHandle,
	loadMaterial: (path: string) -> Material3DHandle,
	loadPhysicsMaterial3D: (path: string) -> PhysicsMaterial3DHandle,
	loadPhysicsMaterial: (path: string) -> PhysicsMaterial3DHandle,
	saveMaterial3D: (material: Material3DHandle, path: string) -> (),
	saveMaterial: (material: Material3DHandle, path: string) -> (),
	savePhysicsMaterial3D: (material: PhysicsMaterial3DHandle, path: string) -> (),
	savePhysicsMaterial: (material: PhysicsMaterial3DHandle, path: string) -> (),
	snapPhoto: (x: number, y: number, x2: number, y2: number) -> ImageHandle,
	newImage: (width: number, height: number, color: Color4Value?) -> ImageHandle,
	loadSound: (path: string) -> SoundHandle,
	newSound: (sampleRate: number, channels: number, len: number, fill: number?) -> SoundHandle,
	unloadImage: (value: string | ImageHandle) -> boolean,
	unloadSound: (value: string | SoundHandle) -> boolean,
	-- Evicts a path from the cache; existing handles remain valid.
	unloadMesh: (path: string) -> boolean,
	unloadMaterial3D: (path: string) -> boolean,
	unloadPhysicsMaterial3D: (path: string) -> boolean,
	unloadPhysicsMaterial: (path: string) -> boolean,
	gc: () -> (number, number),
}

export type SpatialAudio3DDistanceModel = "inverse" | "linear" | "exponential"

export type SpatialAudio3DOptions = {
	voice_id: number?,
	voiceId: number?,
	looping: boolean?,
	volume: number?,
	min_distance: number?,
	minDistance: number?,
	max_distance: number?,
	maxDistance: number?,
	rolloff: number?,
	distance_model: SpatialAudio3DDistanceModel?,
	distanceModel: SpatialAudio3DDistanceModel?,
}

export type AudioModule = {
	play: (sound: SoundHandle, looped: boolean?, volume: number?) -> (),
	playOnce: (sound: SoundHandle, volume: number?) -> (),
	stop: (sound: SoundHandle) -> (),
	setVolume: (sound: SoundHandle, volume: number) -> (),
	playSpatial: (sound: SoundHandle, x: number, y: number, looped: boolean?, volume: number?) -> (),
	setPosition: (sound: SoundHandle, x: number, y: number) -> boolean,
	setListenerPosition: (x: number, y: number) -> (),
	playSpatial3D: (sound: SoundHandle, x: number, y: number, z: number, options: SpatialAudio3DOptions?) -> number,
	updateSpatial3D: (voiceId: number, x: number, y: number, z: number, options: SpatialAudio3DOptions?) -> boolean,
	stopSpatial3D: (voiceId: number) -> (),
	setListener3D: (x: number, y: number, z: number, forwardX: number, forwardY: number, forwardZ: number, upX: number, upY: number, upZ: number, earDistance: number?) -> (),
}

export type MediaPermissionStatus = "prompt" | "granted" | "denied" | "unavailable"
export type MediaDeviceKind = "microphone" | "camera"
export type MediaEnumerationKind = MediaDeviceKind | "all" | "both"

export type MediaDevice = {
	id: string,
	kind: MediaDeviceKind,
	label: string,
	isDefault: boolean,
}

export type MediaAudioConstraints = {
	deviceId: string?,
	sampleRate: number?,
	channels: number?,
	echoCancellation: boolean?,
	noiseSuppression: boolean?,
	autoGainControl: boolean?,
}

export type MediaVideoConstraints = {
	deviceId: string?,
	width: number?,
	height: number?,
	frameRate: number?,
	facingMode: ("user" | "environment" | "left" | "right")?,
}

export type MediaRequestOptions = {
	audio: (boolean | MediaAudioConstraints)?,
	video: (boolean | MediaVideoConstraints)?,
	microphone: (boolean | MediaAudioConstraints)?,
	camera: (boolean | MediaVideoConstraints)?,
}

export type MediaAudioFormat = {
	sampleRate: number,
	channels: number,
}

export type MediaVideoFormat = {
	width: number,
	height: number,
	frameRate: number,
}

export type MediaAudioSamples = MediaAudioFormat & {
	frameCount: number,
	droppedSamples: number,
	peak: number,
	rms: number,
	format: "f32le",
	samples: { number },
}

export type MediaAudioBytes = MediaAudioFormat & {
	frameCount: number,
	droppedSamples: number,
	peak: number,
	rms: number,
	format: "f32le",
	data: string,
}

export type MediaVideoFrame = {
	-- This is a live image reused by its stream. A later readVideoFrame call
	-- updates the pixels of previously held frame images instead of snapshotting.
	image: ImageHandle,
	width: number,
	height: number,
	timestamp: number,
	droppedFrames: number,
}

export type MediaStream = {
	stop: (self: MediaStream) -> (),
	isActive: (self: MediaStream) -> boolean,
	hasAudio: (self: MediaStream) -> boolean,
	hasVideo: (self: MediaStream) -> boolean,
	getAudioFormat: (self: MediaStream) -> MediaAudioFormat?,
	getVideoFormat: (self: MediaStream) -> MediaVideoFormat?,
	readAudio: (self: MediaStream, maxFrames: number?) -> MediaAudioSamples?,
	readAudioBytes: (self: MediaStream, maxFrames: number?) -> MediaAudioBytes?,
	readVideoFrame: (self: MediaStream) -> MediaVideoFrame?,
	getLastError: (self: MediaStream) -> string?,
}

export type MediaDeviceResult = {
	ok: boolean,
	devices: { MediaDevice }?,
	code: string?,
	error: string?,
}

export type MediaAccessResult = {
	ok: boolean,
	stream: MediaStream?,
	code: string?,
	error: string?,
}

export type MicrophoneModule = {
	listDevices: (callback: (result: MediaDeviceResult) -> ()) -> number,
	enumerateDevices: (callback: (result: MediaDeviceResult) -> ()) -> number,
	requestAccess: (((result: MediaAccessResult) -> ()) -> number)
		& ((constraints: MediaAudioConstraints, callback: (result: MediaAccessResult) -> ()) -> number)
		& ((deviceId: string, callback: (result: MediaAccessResult) -> ()) -> number),
	requestDevice: (deviceId: string, callback: (result: MediaAccessResult) -> ()) -> number,
	cancelRequest: (requestId: number) -> boolean,
	getPermissionStatus: () -> MediaPermissionStatus,
	isSupported: () -> boolean,
}

export type MediaModule = {
	enumerateDevices: (((result: MediaDeviceResult) -> ()) -> number) & ((kind: MediaEnumerationKind, callback: (result: MediaDeviceResult) -> ()) -> number),
	requestAccess: (options: MediaRequestOptions, callback: (result: MediaAccessResult) -> ()) -> number,
	cancelRequest: (requestId: number) -> boolean,
	getPermissionStatus: (kind: MediaDeviceKind) -> MediaPermissionStatus,
	permissions: () -> { microphone: MediaPermissionStatus, camera: MediaPermissionStatus },
	-- Reports platform/backend capability, not whether hardware is currently attached.
	-- "all"/"both" is true only when microphone and camera capture are both supported.
	isSupported: (kind: MediaEnumerationKind) -> boolean,
	stopAll: () -> number,
	_poll: () -> (),
	microphone: MicrophoneModule,
}

export type FsWalkEntry = {
	path: string,
	name: string,
	kind: "file" | "directory" | "symlink",
	isSymlink: boolean,
	size: number,
	readonly: boolean,
	modified: number?,
	isFile: boolean,
	isDir: boolean,
	is_file: boolean,
	is_dir: boolean,
}

export type FsModule = {
	stat: (path: string) -> FsWalkEntry?,
	isWebasm: () -> boolean,
	isWebAssembly: () -> boolean,
	isMobile: () -> boolean,
	isAndroid: () -> boolean,
	openFilePicker: () -> string?,
	openFolderPicker: () -> string?,
	getDataDirectory: () -> string,
	dataPath: (path: string) -> string,
	readFile: (path: string) -> string,
	readBytes: (path: string) -> string,
	writeFile: (path: string, content: string) -> (),
	appendFile: (path: string, content: string) -> (),
	exists: (path: string) -> boolean,
	isFile: (path: string) -> boolean,
	isDir: (path: string) -> boolean,
	createDir: (path: string) -> (),
	walk: (path: string?, recursive: boolean?) -> { FsWalkEntry },
	rename: (from: string, to: string) -> (),
	copy: (from: string, to: string) -> (),
	removeFile: (path: string) -> boolean,
}

-- Save games by name: letters, digits, "-" and "_". They also last in web builds.
export type SavesModule = {
	-- Saves numbers, strings, booleans and tables of them, instead of what had that name.
	save: (name: string, data: any) -> (),
	-- What was saved, or `default` if there is no such save.
	load: (name: string, default: any?) -> any,
	exists: (name: string) -> boolean,
	-- False if there was no such save.
	delete: (name: string) -> boolean,
	-- The names of all saves, sorted.
	list: () -> { string },
}

export type AndroidModule = {
	isAndroid: () -> boolean,
	getDeviceId: () -> string?,
	getSdkInt: () -> number?,
	getApiLevel: () -> number?,
	getBrand: () -> string?,
	getManufacturer: () -> string?,
	getModel: () -> string?,
	getDevice: () -> string?,
	getProduct: () -> string?,
	showKeyboard: (implicit: boolean?) -> boolean,
	openKeyboard: (implicit: boolean?) -> boolean,
	hideKeyboard: (implicitOnly: boolean?) -> boolean,
	closeKeyboard: (implicitOnly: boolean?) -> boolean,
}

export type MobileModule = {
	isMobile: () -> boolean,
	isEmulated: () -> boolean,
	isOnline: () -> boolean,
	isWifiEnabled: () -> boolean,
	isCellularEnabled: () -> boolean,
	isLowPowerMode: () -> boolean,
	getNetworkType: () -> "wifi" | "cellular" | "offline",
	getOrientation: () -> "portrait" | "landscape",
	isLandscape: () -> boolean,
	getDeviceSize: () -> (number, number),
	getSafeAreaInsets: () -> (number, number, number, number),
}

export type AsyncTask = {
	id: number,
	done: boolean,
	cancelled: boolean,
	status: "queued" | "running" | "suspended" | "completed" | "cancelled" | "error",
	error: string?,
	result: any,
	results: { any },
	cancel: (self: AsyncTask) -> boolean,
	Cancel: (self: AsyncTask) -> boolean,
	isDone: (self: AsyncTask) -> boolean,
	IsDone: (self: AsyncTask) -> boolean,
	getStatus: (self: AsyncTask) -> string,
	GetStatus: (self: AsyncTask) -> string,
	getError: (self: AsyncTask) -> string?,
	GetError: (self: AsyncTask) -> string?,
	getResult: (self: AsyncTask) -> ...any,
	GetResult: (self: AsyncTask) -> ...any,
}

export type AsyncModule = {
	yield: (...any) -> ...any,
	count: () -> number,
	cancelAll: () -> number,
} & ((callback: () -> ...any) -> AsyncTask)

export type HttpHeaders = { [string]: string }

export type HttpResponse = {
	ok: boolean,
	url: string,
	status: number?,
	body: string,
	error: string?,
	headers: HttpHeaders,
}

export type HttpRequestOptions = {
	url: string,
	method: string?,
	headers: HttpHeaders?,
	body: string?,
}

export type HttpModule = {
	request: ((url: string, callback: (response: HttpResponse) -> ()) -> number) & ((options: HttpRequestOptions, callback: (response: HttpResponse) -> ()) -> number),
	get: (url: string, callback: (response: HttpResponse) -> ()) -> number,
	_poll: () -> (),
}

export type CommandRunResult = {
	ok: boolean,
	statusCode: number,
	status_code: number,
	stdout: string,
	stderr: string,
	error: string?,
}

export type CommandDetachedResult = {
	ok: boolean,
	pid: number,
	error: string?,
}

export type CommandsModule = {
	run: (command: string, args: { string }?, cwd: string?) -> CommandRunResult,
	runDetached: (command: string, args: { string }?, cwd: string?) -> CommandDetachedResult,
}

export type ServerHostOptions = {
	transport: ("http" | "steam")?,
	host: string?,
	certPath: string?,
	keyPath: string?,
	cert_path: string?,
	key_path: string?,
}

export type ServerClientHandle = {
	key: string,
	is_host: boolean,
	send: (payload: buffer) -> boolean,
	addCallback: (callback: (payload: buffer) -> ()) -> (),
	addcallback: (callback: (payload: buffer) -> ()) -> (),
	disconnect: () -> boolean,
	isConnected: () -> boolean,
	getKey: () -> string,
	isHost: () -> boolean,
	getKickReason: () -> string?,
}

export type ServerEventClientHandle = ServerClientHandle & {
	on: (self: ServerEventClientHandle, eventName: string, callback: (data: any, eventName: string, client: ServerEventClientHandle) -> ()) -> ((data: any, eventName: string, client: ServerEventClientHandle) -> ()),
	once: (self: ServerEventClientHandle, eventName: string, callback: (data: any, eventName: string, client: ServerEventClientHandle) -> ()) -> ((data: any, eventName: string, client: ServerEventClientHandle) -> ()),
	off: (self: ServerEventClientHandle, eventName: string, callback: (...any) -> ()) -> boolean,
	onAny: (self: ServerEventClientHandle, callback: (eventName: string, data: any, client: ServerEventClientHandle) -> ()) -> ((eventName: string, data: any, client: ServerEventClientHandle) -> ()),
	emit: (self: ServerEventClientHandle, eventName: string, data: any) -> boolean,
	sendEvent: (self: ServerEventClientHandle, eventName: string, data: any) -> boolean,
}

export type HostedServerHandle = {
	client: ServerClientHandle,
	port: number,
	url: string,
	stop: () -> boolean,
	getPort: () -> number,
	getUrl: () -> string,
	send: (self: HostedServerHandle, clientKey: string, payload: buffer) -> boolean,
	broadcast: (self: HostedServerHandle, payload: buffer) -> number,
	getClients: (self: HostedServerHandle) -> { string },
	getClientCount: (self: HostedServerHandle) -> number,
}

export type HostedServerServiceHandle = HostedServerHandle & {
	service: ServerService,
	emit: (self: HostedServerServiceHandle, eventName: string, data: any) -> number,
	sendEvent: (self: HostedServerServiceHandle, clientKey: string, eventName: string, data: any) -> boolean,
}

export type ServerPeer = {
	key: string,
	steamId: string?,
	is_host: boolean,
	tags: { string },
	send: (self: ServerPeer, payload: buffer) -> boolean,
	emit: (self: ServerPeer, eventName: string, data: any) -> boolean,
	kick: (self: ServerPeer, reason: string?) -> (),
	isConnected: (self: ServerPeer) -> boolean,
}

export type ServerService = {
	name: string?,
	onStart: ((self: ServerService, host: HostedServerServiceHandle) -> ())?,
	onConnect: ((self: ServerService, client: ServerPeer) -> ())?,
	onMessage: ((self: ServerService, client: ServerPeer, eventName: string, data: any) -> ())?,
	onDisconnect: ((self: ServerService, client: ServerPeer) -> ())?,
	host: (self: ServerService, port: number, options: ServerHostOptions?) -> HostedServerServiceHandle,
	connect: (self: ServerService, url: string) -> ServerEventClientHandle,
	[string]: any,
}

export type DiscordActivity = {
	type: ("playing" | "streaming" | "listening" | "watching" | "competing")?,
	state: string?,
	details: string?,
	startTimestamp: number?,
	endTimestamp: number?,
	largeImage: string?,
	largeText: string?,
	smallImage: string?,
	smallText: string?,
	partyId: string?,
	partySize: number?,
	partyMax: number?,
	partyPublic: boolean?,
	joinSecret: string?,
	matchSecret: string?, -- Game SDK only
	spectateSecret: string?, -- Game SDK only
	instance: boolean?, -- Game SDK only
}

export type DiscordUser = {
	id: string,
	username: string,
	displayName: string,
	globalName: string?,
	avatarUrl: string,
	discriminator: string?,
	provisional: boolean,
}

export type DiscordFriend = DiscordUser & {
	status: "online" | "idle" | "dnd" | "offline",
	playing: boolean,
}

export type DiscordRequest = {
	type: "join" | "spectate",
	userId: string,
	username: string,
	displayName: string,
}

export type DiscordStatus =
	"disconnected"
	| "signingIn"
	| "connecting"
	| "connected"
	| "ready"
	| "reconnecting"
	| "disconnecting"
	| "httpWait"

export type DiscordModule = {
	init: (applicationId: (string | number)?) -> (boolean, string?),
	getBackend: () -> ("social" | "game")?,
	isReady: () -> boolean,
	getStatus: () -> DiscordStatus,
	signIn: () -> (boolean, string?),
	signOut: () -> (),
	isSignedIn: () -> boolean,
	getUser: () -> DiscordUser?,
	getAppUser: (() -> DiscordUser?)?,
	setActivity: (activity: DiscordActivity) -> (boolean, string?),
	clearActivity: () -> boolean,
	registerCommand: (command: string) -> boolean,
	registerSteam: (steamAppId: number) -> boolean,
	takeJoinRequest: () -> string?,
	takeSpectateRequest: () -> string?,
	takeJoinAsk: () -> DiscordRequest?,
	respondJoinAsk: (userId: string, accept: boolean) -> boolean,
	takeInvite: () -> DiscordRequest?,
	acceptInvite: (userId: string) -> boolean,
	getFriends: () -> { DiscordFriend },
	sendInvite: (userId: string, message: string?) -> (boolean, string?),
	askToJoin: (userId: string) -> (boolean, string?),
	isOverlayActive: () -> boolean,
	getLastError: () -> string?,
	now: () -> number,
	shutdown: () -> (),
	_poll: () -> (),
}

export type ServerTemplate<T> = {
	create: (options: { [string]: any }) -> T,
}

export type SteamFriend = {
	steamId: string,
	name: string,
	status: "online" | "busy" | "away" | "offline",
	playing: boolean,
}

export type ServersModule = {
	template: <T>(factory: (options: { [string]: any }) -> T) -> ServerTemplate<T>,
	use: <T>(template: ServerTemplate<T>, options: { [string]: any }?) -> T,
	initSteam: () -> (boolean, string?),
	getSteamId: () -> string?,
	getSteamPersonaName: () -> string?,
	inviteSteam: (url: string) -> boolean,
	getSteamFriends: () -> { SteamFriend },
	inviteSteamFriend: (steamId: string, url: string) -> (boolean, string?),
	publishSteamJoinCode: ((code: string, address: string) -> (boolean, string?))?,
	findSteamJoinCode: ((code: string) -> (boolean, string?))?,
	requestSteamTicket: ((identity: string) -> (boolean, string?))?,
	pollSteamTicket: (() -> (string?, string?))?,
	pollSteamJoinCode: (() -> (("published" | "found" | "error")?, string?))?,
	clearSteamJoinCode: (() -> ())?,
	takeSteamJoinRequest: () -> string?,
	host: (scriptPath: string, port: number, options: ServerHostOptions?) -> HostedServerHandle,
	connect: (url: string) -> ServerClientHandle,
	define: (definition: { [string]: any }) -> ServerService,
	service: (definition: { [string]: any }) -> ServerService,
	createService: (definition: { [string]: any }) -> ServerService,
	create_service: (definition: { [string]: any }) -> ServerService,
	serializeTable: (value: any) -> buffer,
	serialize_table: (value: any) -> buffer,
	deserializeTable: (payload: buffer) -> any,
	deserialize_table: (payload: buffer) -> any,
	generateUuid4: () -> string,
	generate_uuid4: () -> string,
	generateUuid7: () -> string,
	generate_uuid7: () -> string,
	sha256: (value: string | buffer) -> string,
	sha128: (value: string | buffer) -> string,
	_poll: () -> (),
}

export type ShaderLoadOptions = {
	-- Render 2D effects at half size in WebAssembly. Useful for soft backgrounds.
	webHalfResolution: boolean?,
	uniforms: { string }?,
	images: { string }?,
	textures: { string }?,
	pipelines: { string }?,
	[string]: any,
}

export type ShadersModule = {
	DEFAULT_VERTEX_SHADER: string,
	load: (vertexPath: string, fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
	loadFragment: (fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
	load3DFragment: (fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
	fromSource: (vertexSource: string, fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
	fromFragmentSource: (fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
	from3DFragmentSource: (fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
	supports3D: () -> boolean,
	supports3DShaders: () -> boolean,
}

-- Numbers in the memory of the graphics card. Positions start at 1.
export type GpuBuffer = {
	-- How many numbers it holds.
	count: (self: GpuBuffer) -> number,
	-- Replaces numbers, from position `first` (1) on.
	write: (self: GpuBuffer, values: { number }, first: number?) -> (),
	-- Waits for the runs that use this buffer, then copies numbers back: all of
	-- them, or `count` from position `first` on.
	read: (self: GpuBuffer, first: number?, count: number?) -> { number },
	-- Whether `read` would return without waiting.
	isReady: (self: GpuBuffer) -> boolean,
	-- Fills an image from a "uint" buffer with one number per pixel, row by row:
	-- red | green << 8 | blue << 16 | alpha << 24.
	copyToImage: (self: GpuBuffer, image: ImageHandle) -> (),
	-- Frees its memory now rather than when the garbage collector finds it.
	unload: (self: GpuBuffer) -> (),
}

export type GpuProgram = {
	-- Runs main() once for every number below `x`, or every pair below `x` and `y`,
	-- or every triple. `inputs` has the program's buffers and uniforms by name.
	-- Returns at once; runs happen in order.
	run: (self: GpuProgram, inputs: { [string]: any }, x: number, y: number?, z: number?) -> (),
}

-- Runs large calculations on the graphics card.
export type GpuModule = {
	-- False without a Vulkan graphics driver, on the web and on phones.
	isAvailable: () -> boolean,
	deviceName: () -> string?,
	-- Compiles a GLSL compute shader from a file of the project.
	load: (path: string) -> GpuProgram,
	fromSource: (source: string) -> GpuProgram,
	-- Makes a buffer from a list of numbers, or one with that many zeros. `kind` is
	-- "float" (the default), "int" or "uint".
	newBuffer: (values: { number } | number, kind: ("float" | "int" | "uint")?) -> GpuBuffer,
}

-- A plugin in the project's `plugins` folder.
export type PluginInfo = {
	name: string,
	title: string,
	version: string,
	description: string,
	author: string,
	-- Its folder, such as `plugins/screen-shake`.
	path: string,
}

-- The plugins of this project. Their `main` scripts run before the game does.
export type PluginsModule = {
	-- Every plugin that is switched on.
	list: () -> { PluginInfo },
	has: (name: string) -> boolean,
	-- What the plugin's `main` script returned. Starts the plugin if it has not started yet.
	require: (name: string) -> any,
}

-- A package in the project's `packages` folder.
export type PackageInfo = {
	name: string,
	title: string,
	version: string,
	description: string,
	author: string,
	-- Its folder, such as `packages/toolbox`.
	path: string,
}

-- The packages of this project: libraries of scripts, prefabs and assets.
export type PackagesModule = {
	list: () -> { PackageInfo },
	has: (name: string) -> boolean,
	-- What the package's `main` script returned. It runs when the game first asks for it.
	-- `toolbox/math.luau` is a script of the package instead.
	require: (name: string) -> any,
	-- The project path of a file in a package, for every function that takes one. Raises an
	-- error if the package does not have it. Without a file, the package's folder.
	path: (name: string, file: string?) -> string,
	-- The project paths of all files in a package, or in one of its folders.
	files: (name: string, folder: string?) -> { string },
	-- Puts a prefab of a package in the game. `fields`, such as `x` and `y`, are set before
	-- its components start.
	spawn: (name: string, prefab: string, parent: Entity?, fields: { [string]: any }?) -> Entity,
}

-- A component of an entity in the scene that is open in the editor.
export type EditorComponent = {
	-- Such as `Rect2D`, or the path of a script.
	name: string,
	properties: { [string]: any },
}

-- An entity of the scene that is open in the editor.
export type EditorEntity = {
	id: number,
	name: string,
	parent: number?,
	x: number,
	y: number,
	position_z: number,
	size_x: number,
	size_y: number,
	rotation: number,
	enabled: boolean,
	components: { EditorComponent },
}

-- Work that a plugin's window started with `editor.start`.
export type EditorJob = {
	running: boolean,
	-- It was stopped with `editor.stop`.
	stopped: boolean,
	-- Why it failed.
	error: string?,
	-- What its function returned.
	result: any,
	-- The bytes that it downloaded so far.
	received: number,
	-- How much of the current file is there, from 0 to 1, if that is known.
	part: number?,
}

-- An online library of assets that a plugin added.
export type EditorLibrary = {
	id: number,
	title: string,
	website: string,
	-- Such as `sprite` and `sound`.
	types: { string },
}

-- Where an asset of a library is in the project.
export type EditorInstalledAsset = {
	folder: string,
	installed: boolean,
	-- The most important file.
	main: string?,
	files: { string },
}

export type EditorLicenseTerms = {
	-- What it asks for, in a sentence.
	meaning: string,
	-- For `panel.badge`.
	color: string,
}

-- Changes the scene that is open in the editor. Only commands and windows of plugins have it.
-- All changes of one command are undone together, as are those of one drawing of a window.
export type EditorModule = {
	-- What the person chose for one of the command's options.
	option: (name: string) -> any,
	-- `2d` or `3d`.
	sceneKind: () -> string,
	-- The entities that were selected, by their ids.
	selection: () -> { number },
	-- Selects entities once the command is done.
	select: (entities: { number }) -> (),
	entities: () -> { EditorEntity },
	entity: (entity: number) -> EditorEntity?,
	-- The first entity with that name.
	find: (name: string) -> number?,
	-- Creates an entity and returns its id. `fields` are like those of `editor.change`.
	create: (name: string, fields: { [string]: any }?, parent: number?) -> number,
	-- Changes fields such as `name`, `x`, `y`, `position_z`, `size_x`, `rotation_y`, `scale` and `enabled`.
	change: (entity: number, fields: { [string]: any }) -> (),
	-- Puts the entity in another one, or in none.
	setParent: (entity: number, parent: number?) -> (),
	-- Removes the entity and everything in it.
	remove: (entity: number) -> (),
	-- Adds an engine component such as `Rect2D`, or a script by its path. Returns its place in the entity, counted from 1.
	addComponent: (entity: number, component: string, properties: { [string]: any }?) -> number,
	-- Changes properties of the component at a place in the entity, counted from 1.
	setComponent: (entity: number, index: number, properties: { [string]: any }) -> (),
	removeComponent: (entity: number, index: number) -> (),
	-- Shows a line in the editor's status bar when the command is done.
	message: (text: string) -> (),
	-- Downloads JSON and returns its values. Waits for it, and raises an error if it fails.
	-- `options` can have `headers`, a table of names and texts, and `cache`: for how many seconds an earlier answer will do.
	fetchJson: (url: string, options: { [string]: any }?) -> any,
	-- Downloads a text, such as a web page.
	fetchText: (url: string, options: { [string]: any }?) -> string,
	-- Downloads a file to a path in the project.
	download: (url: string, path: string, options: { [string]: any }?) -> (),
	-- Unpacks a zip archive of the project into a folder, and returns the paths of its files.
	-- Names that some systems can't have are changed.
	unzip: (path: string, folder: string) -> { string },
	-- Writes a PNG whose channels `r`, `g`, `b` and `a` are each the brightness of another picture, or a number up to 255.
	-- Channels that are left out come from the picture `base`, or are 255.
	packImage: (path: string, channels: { [string]: any }) -> (),
	-- Turns a picture of the project into another format: `.png`, `.jpg` or `.hdr`. It reads `.exr`, too.
	convertImage: (path: string, target: string) -> (),
	-- A folder of the project that is deleted when the command is done.
	temporaryFolder: () -> string,
	-- Calls a function of the window's script, or of another script, in the background.
	-- Returns the job's number. Only windows can start jobs.
	start: (functionName: string, argument: any?, script: string?) -> number,
	-- How far a job is.
	job: (job: number) -> EditorJob,
	stop: (job: number) -> (),
	-- What `editor.use` would do with a file now, such as `Add to scene`, or nothing. Only for windows, like the next ones.
	useLabel: (path: string) -> string?,
	-- Puts a file of the project to use: applies a material, adds a model, picture or sound, or changes the sky or font.
	-- `entities` stand in for the selection.
	use: (path: string, entities: { number }?) -> (),
	-- Shows a file or a folder in the Project panel.
	showFile: (path: string) -> (),
	-- Opens a web page.
	openPage: (address: string) -> (),
	-- Opens the Plugins window and searches there.
	findPlugins: (query: string?) -> (),
	-- Where the window was opened: `menu`, `project` or `materials`.
	place: () -> string,
	-- Closes the window.
	close: () -> (),
	-- The libraries of assets of all plugins.
	libraries: () -> { EditorLibrary },
	-- Starts a search. `search` has `type`, `query`, `offset` and `license`. The job's result has `assets` and `count`.
	searchLibrary: (library: number, search: { [string]: any }) -> number,
	-- Asks a library for the rest of an asset with `more`. The job's result is the asset.
	assetDetails: (library: number, asset: any) -> number,
	-- Downloads an asset into its folder. The job's result is the path of its most important file.
	installAsset: (library: number, assetType: string, asset: any, choice: string?) -> number,
	-- Where an asset is, or would be.
	installedAsset: (library: number, assetType: string, asset: string) -> EditorInstalledAsset,
	-- What a license such as `CC-BY 4.0` asks for.
	licenseTerms: (license: string) -> EditorLicenseTerms,
}

export type TransformModule = {
	getWorldPosition: (entity: Entity) -> (number, number),
	getWorldRotation: (entity: Entity) -> number,
	getWorldPosition3D: (entity: Entity) -> (number, number, number),
	get_world_position_3d: (entity: Entity) -> (number, number, number),
	getWorldRotation3D: (entity: Entity) -> (number, number, number),
	get_world_rotation_3d: (entity: Entity) -> (number, number, number),
	lookAt: (from_x: number, from_y: number, to_x: number, to_y: number) -> number,
	look_at: (from_x: number, from_y: number, to_x: number, to_y: number) -> number,
	GetEntitiesInFront: (world_x: number, world_y: number, minimum_z: number?) -> { Entity },
	getEntitiesInFront: (world_x: number, world_y: number, minimum_z: number?) -> { Entity },
	-- Intersects world-space oriented boxes: anchors, pivots, rotation and
	-- scale all count, in 2D and 3D alike. A 3D volume comes from an enabled
	-- Collider3D, else a MeshRenderer3D, else an explicit size_z on the
	-- entity; anything else is measured as its 2D rectangle.
	doTheyOverlap: (entities: { Entity }) -> boolean,
	raycast: (
		origin_x: number,
		origin_y: number,
		dir_x: number,
		dir_y: number,
		max_distance: number?,
		options: RaycastOptions?
	) -> RaycastHit?,
}

export type EcsModule = {
	addSystem: (system: System) -> (),
	newEntity: (name: string, parent: Entity?, x: number?, y: number?) -> Entity,
	deleteEntity: (entity: Entity) -> (),
	duplicateEntity: (targetEntity: Entity, parent: Entity) -> Entity,
	findFirstChild: (parent: Entity, name: string) -> Entity?,
	findByTag: (tag: string) -> { Entity },
	FindByTag: (tag: string) -> { Entity },
	findByLayer: (layer: number) -> { Entity },
	FindByLayer: (layer: number) -> { Entity },
	-- Compatibility aliases; prefer the dimension-independent names above.
	findByTag3D: (tag: string) -> { Entity },
	FindByTag3D: (tag: string) -> { Entity },
	findByLayer3D: (layer: number) -> { Entity },
	FindByLayer3D: (layer: number) -> { Entity },
	root: Entity,
	addComponent: (entity: Entity, component: Component) -> ComponentInstance,
	removeComponent: (entity: Entity, target: number | ComponentInstance) -> boolean,
	loadScene: (path: string) -> (),
}

export type PrefabTemplate = {
	name: string?,
	x: number?,
	y: number?,
	position_z: number?,
	anchor_x: number?,
	anchor_y: number?,
	pivot_x: number?,
	pivot_y: number?,
	rotation: number?,
	rotation_x: number?,
	rotation_y: number?,
	rotation_z: number?,
	rotation_pivot: string?,
	rotation_pivot_x: number?,
	rotation_pivot_y: number?,
	position_pivot: PositionPivot?,
	z: number?,
	size_x: number?,
	size_y: number?,
	scale: number?,
	scale_x: number?,
	scale_y: number?,
	scale_z: number?,
	parent: PrefabTemplate?,
	children: { PrefabTemplate }?,
	components: { Component }?,
	[string]: any,
}

export type PrefabUiModule = {
	label: PrefabTemplate,
	panel: PrefabTemplate,
	dialog: PrefabTemplate,
	statusChip: PrefabTemplate,
	status_chip: PrefabTemplate,
}

export type PrefabsModule = {
	capture: (entity: Entity) -> PrefabTemplate,
	component: <T>(source: T & Component, overrides: { [string]: any }?) -> T & Component,
	load: (path: string) -> PrefabTemplate,
	register: (name: string, source: string | Entity | PrefabTemplate) -> PrefabTemplate,
	get: (name: string) -> PrefabTemplate?,
	remove: (name: string) -> boolean,
	instantiate: (source: string | Entity | PrefabTemplate, parent: Entity?) -> Entity,
	duplicate: (source: string | Entity | PrefabTemplate, parent: Entity?) -> Entity,
	ui: PrefabUiModule,
}

export type EasingStyle =
	"linear"
	| "sine"
	| "quad"
	| "cubic"
	| "quart"
	| "quint"
	| "expo"
	| "circ"
	| "back"
	| "bounce"

export type EasingDirection = "in" | "out" | "inOut" | "in_out"

export type TweenHandle = {
	id: number,
	cancel: (self: TweenHandle) -> boolean,
	Cancel: (self: TweenHandle) -> boolean,
	isDone: (self: TweenHandle) -> boolean,
	IsDone: (self: TweenHandle) -> boolean,
}

export type TweeningModule = {
	to: (
		target: { [any]: any },
		key: any,
		value: number,
		duration: number,
		style: EasingStyle?,
		direction: EasingDirection?,
		onComplete: (() -> ())?
	) -> TweenHandle,
	new: (
		target: { [any]: any },
		key: any,
		value: number,
		duration: number,
		style: EasingStyle?,
		direction: EasingDirection?,
		onComplete: (() -> ())?
	) -> TweenHandle,
	create: (
		target: { [any]: any },
		key: any,
		value: number,
		duration: number,
		style: EasingStyle?,
		direction: EasingDirection?,
		onComplete: (() -> ())?
	) -> TweenHandle,
	cancelAll: () -> number,
	cancel_all: () -> number,
	count: () -> number,
	ease: (t: number, style: EasingStyle?, direction: EasingDirection?) -> number,
	update: (dt: number) -> (),
}

export type TimerHandle = {
	-- These return false if the timer is done, or already paused or running.
	cancel: (self: TimerHandle) -> boolean,
	pause: (self: TimerHandle) -> boolean,
	resume: (self: TimerHandle) -> boolean,
	isDone: (self: TimerHandle) -> boolean,
	isPaused: (self: TimerHandle) -> boolean,
	-- Seconds until the next run, or 0 if there is none.
	remaining: (self: TimerHandle) -> number,
}

-- Callbacks in game time. A timer with an owner ends when that entity is deleted.
export type TimersModule = {
	after: (seconds: number, callback: () -> (), owner: Entity?) -> TimerHandle,
	-- Runs `count` times, or until it is cancelled.
	every: (seconds: number, callback: () -> (), count: number?, owner: Entity?) -> TimerHandle,
	cancelAll: () -> number,
	pauseAll: () -> number,
	resumeAll: () -> number,
	count: () -> number,
}

export type AnimationKeyframe = {
	time: number,
	value: number,
	out_x: number?,
	out_y: number?,
	in_x: number?,
	in_y: number?,
}
export type AnimationTrack = {
	property: string,
	interpolation: "linear" | "step" | "hold" | "bezier"?,
	keys: { AnimationKeyframe },
}
export type AnimationClip = {
	duration: number?,
	looping: boolean?,
	looped: boolean?,
	tracks: { AnimationTrack },
}
export type AnimationHandle = {
	id: number,
	play: (self: AnimationHandle) -> (),
	pause: (self: AnimationHandle) -> (),
	stop: (self: AnimationHandle) -> (),
	seek: (self: AnimationHandle, time: number) -> (),
	setSpeed: (self: AnimationHandle, speed: number) -> (),
	isPlaying: (self: AnimationHandle) -> boolean,
}
export type AnimationModule = {
	load: (path: string) -> AnimationClip,
	Load: (path: string) -> AnimationClip,
	new: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
	create: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
	play: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
}

export type BaseDrawableComponent = ComponentInstance & {
	NEOLOVE_RENDERING: boolean,
	color: Color4Value,
	shader: ShaderHandle?,
	visible: boolean,
}

export type Rect2D = BaseDrawableComponent

export type EntityScaler = ComponentInstance & {
	__neolove_component: "EntityScaler",
	enabled: boolean,
	edit_with_percent: boolean,
	editWithPercent: boolean?,
	x_percent: number,
	y_percent: number,
	size_x_percent: number,
	size_y_percent: number,
	xPercent: number?,
	yPercent: number?,
	sizeXPercent: number?,
	sizeYPercent: number?,
	percent_x: number?,
	percent_y: number?,
	percentX: number?,
	percentY: number?,
	offset_x: number,
	offset_y: number,
	offsetX: number?,
	offsetY: number?,
	pivot_x: number,
	pivot_y: number,
	pivotX: number?,
	pivotY: number?,
}

-- Centers the rendered scene on its entity. The first enabled Camera is used
-- automatically; call SetActive when a scene has more than one camera.
export type Camera = ComponentInstance & {
	__neolove_component: "Camera",
	enabled: boolean,
	-- Returns false only when the component is disabled or detached.
	SetActive: (self: Camera) -> boolean,
	setActive: (self: Camera) -> boolean,
	IsActive: (self: Camera) -> boolean,
	isActive: (self: Camera) -> boolean,
}

-- Camera transforms use entity x/y/position_z and XYZ Euler degrees. The
-- first enabled Camera3D is selected automatically unless SetActive is used.
export type ScreenPoint3D = {
	x: number,
	y: number,
	z: number,
	visible: boolean,
}

export type Camera3D = ComponentInstance & {
	__neolove_component: "Camera3D",
	NEOLOVE_RENDERING: boolean,
	enabled: boolean,
	projection: "perspective" | "orthographic",
	fov: number,
	orthographic_size: number,
	near_clip: number,
	far_clip: number,
	-- 31-bit camera mask; a RenderLayer3D is visible when any bit overlaps.
	render_mask: number,
	SetActive: (self: Camera3D) -> boolean,
	setActive: (self: Camera3D) -> boolean,
	IsActive: (self: Camera3D) -> boolean,
	isActive: (self: Camera3D) -> boolean,
	worldToScreen: (self: Camera3D, point: Vec3) -> ScreenPoint3D?,
	screenToWorld: (self: Camera3D, point: Vec3) -> Vec3Value,
}

export type Environment3DMode = "solid" | "gradient" | "sky" | "equirectangular" | "cubemap"
export type Fog3DMode = "linear" | "exponential" | "exponential_squared"

-- A scene environment renders before 3D geometry and ignores camera
-- translation. `texture`/`texture_path` expect an equirectangular panorama;
-- cubemap mode accepts `cubemap` or all six signed-axis image fields.
export type Environment3D = ComponentInstance & {
	__neolove_component: "Environment3D",
	NEOLOVE_RENDERING: boolean,
	enabled: boolean,
	mode: Environment3DMode,
	color: Color4Value,
	top_color: Color4Value,
	bottom_color: Color4Value,
	texture: ImageHandle?,
	texture_path: string,
	cubemap: CubemapHandle?,
	positive_x: ImageHandle?,
	negative_x: ImageHandle?,
	positive_y: ImageHandle?,
	negative_y: ImageHandle?,
	positive_z: ImageHandle?,
	negative_z: ImageHandle?,
	rotation: number,
	intensity: number,
	-- World-space sky and ground fill light, independent of the backdrop.
	ambient_sky: Color4Value,
	ambient_ground: Color4Value,
	ambient_intensity: number,
	fog_enabled: boolean,
	fog_mode: Fog3DMode,
	fog_color: Color4Value,
	fog_start: number,
	fog_end: number,
	fog_density: number,
	-- World height above which fog thins out.
	fog_height: number,
	-- How fast fog thins out above `fog_height`, per unit; 0 is the same fog at every height.
	fog_height_falloff: number,
	-- Sky mode: put the sun where the first directional light shines from.
	sun_from_light: boolean,
	sun_elevation: number,
	-- Degrees around the horizon: 0 is -Z, 90 is +X.
	sun_azimuth: number,
	sun_size: number,
	sky_color: Color4Value,
	ground_color: Color4Value,
	haze: number,
	clouds: number,
	stars: number,
	ao_enabled: boolean,
	ao_radius: number,
	ao_intensity: number,
	ao_bias: number,
	-- What occluded surfaces fade towards. Black (default) darkens; a colour tints.
	ao_color: Color4Value,
	-- What shadowed light fades towards. Black (default) is a full shadow.
	shadow_color: Color4Value,
}

export type Skybox3D = Environment3D

-- Local cubemap image-based lighting inside a finite world-space influence
-- volume. Overlaps resolve by priority and blend smoothly into the global
-- Environment3D near the probe boundary.
export type ReflectionProbe3D = ComponentInstance & {
	__neolove_component: "ReflectionProbe3D",
	NEOLOVE_RENDERING: boolean,
	enabled: boolean,
	visible: boolean,
	cubemap: CubemapHandle?,
	positive_x: ImageHandle?,
	negative_x: ImageHandle?,
	positive_y: ImageHandle?,
	negative_y: ImageHandle?,
	positive_z: ImageHandle?,
	negative_z: ImageHandle?,
	size_x: number,
	size_y: number,
	size_z: number,
	blend_distance: number,
	intensity: number,
	rotation: number,
	priority: number,
}

-- A hierarchy-aware visual switch. It affects 3D rendering only: scripts and
-- physics keep running. Disabling inherit_parent makes an explicit boundary.
export type Visibility3D = ComponentInstance & {
	__neolove_component: "Visibility3D",
	enabled: boolean,
	visible: boolean,
	inherit_parent: boolean,
	effective_visible: boolean,
	isVisible: (self: Visibility3D) -> boolean,
	IsVisible: (self: Visibility3D) -> boolean,
}

-- Render membership mask tested against Camera3D.render_mask.
export type RenderLayer3D = ComponentInstance & {
	__neolove_component: "RenderLayer3D",
	enabled: boolean,
	mask: number,
	matchesMask: (self: RenderLayer3D, cameraOrMask: Camera3D | number) -> boolean,
	MatchesMask: (self: RenderLayer3D, cameraOrMask: Camera3D | number) -> boolean,
}

-- Dimension-independent gameplay/organization metadata. Tag does not alter
-- visibility or rendering and can be attached in 2D and 3D scenes.
export type Tag = ComponentInstance & {
	__neolove_component: "Tag",
	enabled: boolean,
	tag: string,
	matches: (self: Tag, tag: string) -> boolean,
	Matches: (self: Tag, tag: string) -> boolean,
}

-- A gameplay/organization layer. This does not alter rendering; use
-- RenderLayer3D for camera filtering. It is valid in 2D and 3D scenes.
export type Layer = ComponentInstance & {
	__neolove_component: "Layer",
	enabled: boolean,
	layer: number,
	name: string,
	matches: (self: Layer, layer: number) -> boolean,
	Matches: (self: Layer, layer: number) -> boolean,
}

-- Source-compatible aliases from the short-lived 3D-only naming.
export type Tag3D = Tag
export type Layer3D = Layer

export type LODForce3D = "automatic" | "lod0" | "lod1" | "lod2" | "culled"

-- Camera-distance mesh selection consumed by MeshRenderer3D. Empty lower LOD
-- slots fall back toward LOD 0; an empty LOD 0 inherits mesh_path.
export type LODGroup3D = ComponentInstance & {
	__neolove_component: "LODGroup3D",
	enabled: boolean,
	lod0_mesh: string,
	lod1_mesh: string,
	lod2_mesh: string,
	lod1_distance: number,
	lod2_distance: number,
	cull_distance: number,
	force_level: LODForce3D,
	-- Runtime-observed state. -1 means culled.
	active_level: number,
	camera_distance: number,
}

export type MeshRenderer3D = ComponentInstance & {
	__neolove_component: "MeshRenderer3D",
	-- Texture filter override; "inherit" keeps mipmapped smooth filtering.
	filter: ("inherit" | TextureFilterMode)?,
	NEOLOVE_RENDERING: boolean,
	mesh: MeshHandle?,
	mesh_path: string,
	-- An imported path takes precedence. Use "none" for a script-assigned mesh.
	primitive: PrimitiveMeshKind | "none" | "terrain" | string,
	primitive_size_x: number,
	primitive_size_y: number,
	primitive_size_z: number,
	primitive_radius: number,
	primitive_height: number,
	primitive_segments: number,
	primitive_rings: number,
	csg_operation: CsgOperation | "none",
	csg_primitive: PrimitiveMeshKind,
	csg_position_x: number,
	csg_position_y: number,
	csg_position_z: number,
	csg_rotation_x: number,
	csg_rotation_y: number,
	csg_rotation_z: number,
	csg_scale_x: number,
	csg_scale_y: number,
	csg_scale_z: number,
	-- `primitive = "terrain"` settings. Without a heightmap, seeded noise is used.
	terrain_size_x: number,
	terrain_size_z: number,
	terrain_resolution: number,
	terrain_height: number,
	terrain_heightmap: (ImageHandle | string)?,
	terrain_seed: number,
	terrain_frequency: number,
	terrain_octaves: number,
	-- Displace any managed (non-terrain) mesh along its normals by a heightmap.
	displacement_map: (ImageHandle | string)?,
	displacement_strength: number,
	-- Heightmap value left in place; also the zero level for terrain.
	displacement_midlevel: number,
	-- Assign an ImageHandle here to texture the mesh immediately.
	texture: ImageHandle?,
	-- A singular override for material slot 1, or per-submesh-slot overrides.
	-- Nil entries fall back to the material embedded in the mesh.
	material: Material3DHandle?,
	materials: { Material3DHandle? },
	-- Legacy authoring metadata. Use material:setTexture("normal", image).
	-- Fallback PBR settings: used only when no assigned/imported material exists.
	normal_texture: ImageHandle?,
	color: Color4Value,
	-- Legacy authoring metadata. Use Material3D PBR factors for native shading.
	metallic: number,
	roughness: number,
	surface_shader: "pbr" | "toon" | "rim" | "unlit",
	visible: boolean,
	-- Live on native Vulkan shadow maps; retained by other backends for parity.
	casts_shadows: boolean,
	receives_shadows: boolean,
	double_sided: boolean,
	shader: ShaderHandle?,
	animation: string,
	animation_autoplay: boolean,
	animation_looping: boolean,
	animation_playing: boolean,
	-- Component-managed playback currently accepts finite non-negative speeds.
	animation_speed: number,
	-- Seconds to crossfade when `animation` changes during playback; 0 cuts instantly.
	animation_blend_time: number,
	playAnimation: (self: MeshRenderer3D, clip: string?) -> (),
	PlayAnimation: (self: MeshRenderer3D, clip: string?) -> (),
	-- Blend into `clip` over `duration` seconds (defaults to `animation_blend_time`).
	crossFade: (self: MeshRenderer3D, clip: string, duration: number?) -> (),
	CrossFade: (self: MeshRenderer3D, clip: string, duration: number?) -> (),
	pauseAnimation: (self: MeshRenderer3D) -> (),
	PauseAnimation: (self: MeshRenderer3D) -> (),
	stopAnimation: (self: MeshRenderer3D) -> (),
	StopAnimation: (self: MeshRenderer3D) -> (),
}

export type Light3DKind = "point" | "spot" | "directional" | "sun" | "spotlight"

export type Light3D = ComponentInstance & {
	__neolove_component: "Light3D",
	NEOLOVE_RENDERING: boolean,
	kind: Light3DKind,
	color: Color4Value,
	intensity: number,
	range: number,
	spot_angle: number,
	spot_softness: number,
	-- -1 uses spot_softness. Otherwise angle in degrees, clamped to spot_angle.
	spot_inner_angle: number,
	-- 0 selects the automatic near plane; point and spot lights only.
	shadow_near_clip: number,
	falloff: number,
	specular_strength: number,
	-- Live shadow controls. Distance applies to directional lights.
	casts_shadows: boolean,
	shadow_bias: number,
	shadow_distance: number,
	shadow_strength: number,
	shadow_softness: number,
	visible: boolean,
}

export type ParticleEmissionShape3D = "point" | "box" | "sphere" | "cone"

export type ParticleSystem3D = ComponentInstance & {
	filter: ("inherit" | TextureFilterMode)?,
	__neolove_component: "ParticleSystem3D",
	NEOLOVE_RENDERING: boolean,
	enabled: boolean,
	visible: boolean,
	playing: boolean,
	looping: boolean,
	duration: number,
	emission_rate: number,
	max_particles: number,
	shape: ParticleEmissionShape3D,
	box_size_x: number,
	box_size_y: number,
	box_size_z: number,
	sphere_radius: number,
	cone_angle: number,
	cone_length: number,
	direction_x: number,
	direction_y: number,
	direction_z: number,
	spread: number,
	lifetime: number,
	lifetime_min: number,
	lifetime_max: number,
	speed: number,
	speed_min: number,
	speed_max: number,
	gravity_x: number,
	gravity_y: number,
	gravity_z: number,
	drag: number,
	start_size: number,
	end_size: number,
	start_color: Color4Value,
	end_color: Color4Value,
	start_rotation: number,
	angular_velocity: number,
	texture: ImageHandle?,
	particle_count: number,
	seed: number,
	play: (self: ParticleSystem3D) -> (),
	Play: (self: ParticleSystem3D) -> (),
	pause: (self: ParticleSystem3D) -> (),
	Pause: (self: ParticleSystem3D) -> (),
	stop: (self: ParticleSystem3D) -> (),
	Stop: (self: ParticleSystem3D) -> (),
	emit: (self: ParticleSystem3D, count: number?) -> (),
	Emit: (self: ParticleSystem3D, count: number?) -> (),
}

-- A body that gravity, forces and other colliders move and spin. Every field can
-- change at any time. The simulation runs 60 fixed steps per second.
export type Rigidbody3D = ComponentInstance & {
	__neolove_component: "Rigidbody3D",
	enabled: boolean,
	is_static: boolean,
	is_kinematic: boolean,
	mass: number,
	gravity_scale: number,
	gravity_x: number,
	gravity_y: number,
	gravity_z: number,
	-- 0 works it out from the mass and the shape.
	angular_inertia: number,
	max_linear_speed: number,
	max_angular_speed: number,
	addForce: (self: Rigidbody3D, force: Vec3) -> (),
	addImpulse: (self: Rigidbody3D, impulse: Vec3) -> (),
	addTorque: (self: Rigidbody3D, torque: Vec3) -> (),
	addAngularImpulse: (self: Rigidbody3D, impulse: Vec3) -> (),
	linear_damping: number,
	angular_damping: number,
	velocity_x: number,
	velocity_y: number,
	velocity_z: number,
	angular_velocity_x: number,
	angular_velocity_y: number,
	angular_velocity_z: number,
	freeze_x: boolean,
	freeze_y: boolean,
	freeze_z: boolean,
	freeze_rotation_x: boolean,
	freeze_rotation_y: boolean,
	freeze_rotation_z: boolean,
	-- Keep a fast body from passing through thin colliders.
	continuous_collision: boolean,
	auto_resolve: boolean,
	-- Overlap that physics3d.resolveBody leaves. Only without auto_resolve.
	contact_slop: number,
	ccd_hit: boolean,
	ccd_hit_count: number,
	ccd_entity_id: number?,
	ccd_distance: number,
	ccd_time_fraction: number,
	ccd_normal_x: number,
	ccd_normal_y: number,
	ccd_normal_z: number,
	ccd_quality: Physics3DContactQuality?,
	onContact: Physics3DContactCallback?,
	onTrigger: Physics3DContactCallback?,
	setOnContact: (self: Rigidbody3D, callback: Physics3DContactCallback?) -> (),
	setOnTrigger: (self: Rigidbody3D, callback: Physics3DContactCallback?) -> (),
}

export type Collider3DShape = "box" | "sphere" | "capsule" | "mesh"

export type Collider3D = ComponentInstance & {
	__neolove_component: "Collider3D",
	enabled: boolean,
	is_trigger: boolean,
	shape: Collider3DShape,
	mesh: MeshHandle?,
	mesh_path: string,
	-- Reserved metadata; mesh raycasts always use the exact triangle BVH.
	convex: boolean,
	-- Editor setting: keep the collider sized to the MeshRenderer3D primitive.
	-- Ignored at runtime; the size fields below are what physics uses.
	fit_to_mesh: boolean?,
	size_x: number,
	size_y: number,
	size_z: number,
	radius: number,
	height: number,
	offset_x: number,
	offset_y: number,
	offset_z: number,
	physics_material: PhysicsMaterial3DHandle?,
	restitution: number,
	friction: number,
	non_physics: boolean,
	layer: number,
	mask: number,
}

export type Trigger3DOverlap = {
	entity_id: number,
	is_trigger: boolean,
	-- Exit events omit contact quality because the shapes no longer overlap.
	quality: Physics3DContactQuality?,
	exact: boolean?,
}

export type Trigger3DCallback = (overlap: Trigger3DOverlap) -> ()

-- Dedicated non-resolving volume. Geometry and collision filtering use the
-- same native registry and narrow phase as Collider3D.
export type Trigger3D = ComponentInstance & {
	__neolove_component: "Trigger3D",
	enabled: boolean,
	is_trigger: boolean,
	non_physics: boolean,
	shape: Collider3DShape,
	mesh: MeshHandle?,
	mesh_path: string,
	convex: boolean,
	size_x: number,
	size_y: number,
	size_z: number,
	radius: number,
	height: number,
	offset_x: number,
	offset_y: number,
	offset_z: number,
	layer: number,
	mask: number,
	overlap_count: number,
	overlapping_entity_ids: { number },
	onEnter: Trigger3DCallback?,
	onStay: Trigger3DCallback?,
	onExit: Trigger3DCallback?,
	setOnEnter: (self: Trigger3D, callback: Trigger3DCallback?) -> (),
	setOnStay: (self: Trigger3D, callback: Trigger3DCallback?) -> (),
	setOnExit: (self: Trigger3D, callback: Trigger3DCallback?) -> (),
}

export type Joint3DKind = "ball" | "hinge" | "slider" | "fixed" | "rope" | "spring"

-- Holds the Rigidbody3D of its entity to another one, or to the world.
export type Joint3D = ComponentInstance & {
	__neolove_component: "Joint3D",
	enabled: boolean,
	kind: Joint3DKind,
	-- The entity it is joined to. Without one, it is joined to the world.
	connected_entity: Entity?,
	-- Finds connected_entity by its name when that isn't set.
	connected_name: string,
	-- Where the joint is, and its axis, seen from its entity.
	anchor_x: number,
	anchor_y: number,
	anchor_z: number,
	axis_x: number,
	axis_y: number,
	axis_z: number,
	-- The far end of a rope or spring, seen from the other entity.
	connected_anchor_x: number,
	connected_anchor_y: number,
	connected_anchor_z: number,
	-- Degrees for hinges and balls, units for sliders.
	use_limits: boolean,
	lower_limit: number,
	upper_limit: number,
	motor_speed: number,
	max_motor_force: number,
	use_spring: boolean,
	target: number,
	stiffness: number,
	damping: number,
	-- Of a rope or spring. 0 keeps the distance it starts with.
	length: number,
	-- 0 never breaks.
	break_force: number,
	contacts_enabled: boolean,
	broken: boolean,
	position: number,
	force: number,
	onBreak: ((joint: Joint3D) -> ())?,
	connect: (self: Joint3D, entity: Entity?) -> (),
	setOnBreak: (self: Joint3D, callback: ((joint: Joint3D) -> ())?) -> (),
}

export type CharacterController3D = ComponentInstance & {
	__neolove_component: "CharacterController3D",
	enabled: boolean,
	radius: number,
	-- Complete capsule height including both hemispheres.
	height: number,
	center_x: number,
	center_y: number,
	center_z: number,
	skin_width: number,
	max_slope_degrees: number,
	step_height: number,
	ground_snap_distance: number,
	max_iterations: number,
	-- The most force it pushes a Rigidbody3D with. 0 pushes nothing.
	push_force: number,
	layer: number,
	mask: number,
	include_triggers: boolean,
	use_gravity: boolean,
	gravity: number,
	velocity_x: number,
	velocity_y: number,
	velocity_z: number,
	grounded: boolean,
	ground_entity_id: number?,
	ground_normal_x: number,
	ground_normal_y: number,
	ground_normal_z: number,
	collision_count: number,
	onCollision: ((hit: Physics3DSweepHit) -> ())?,
	onGrounded: ((ground: Physics3DGroundHit) -> ())?,
	move: (self: CharacterController3D, x: number, y: number, z: number) -> CharacterController3DMoveResult,
	Move: (self: CharacterController3D, x: number, y: number, z: number) -> CharacterController3DMoveResult,
	setOnCollision: (self: CharacterController3D, callback: ((hit: Physics3DSweepHit) -> ())?) -> (),
	setOnGrounded: (self: CharacterController3D, callback: ((ground: Physics3DGroundHit) -> ())?) -> (),
}

-- Authored local-space ray query evaluated through the same native collider
-- registry as physics3d.raycast. Runtime hit fields are refreshed every cast.
export type Raycast3D = ComponentInstance & {
	__neolove_component: "Raycast3D",
	enabled: boolean,
	offset_x: number,
	offset_y: number,
	offset_z: number,
	direction_x: number,
	direction_y: number,
	direction_z: number,
	max_distance: number,
	layer: number,
	mask: number,
	include_triggers: boolean,
	exclude_self: boolean,
	hit: boolean,
	hit_entity_id: number?,
	hit_distance: number,
	hit_x: number,
	hit_y: number,
	hit_z: number,
	normal_x: number,
	normal_y: number,
	normal_z: number,
	onHit: ((hit: Physics3DRaycastHit) -> ())?,
	cast: (self: Raycast3D) -> Physics3DRaycastHit?,
	setOnHit: (self: Raycast3D, callback: ((hit: Physics3DRaycastHit) -> ())?) -> (),
}

export type Shape2DShape = "box" | "circle" | "triangle" | "right_triangle" | "righttriangle" | "rightangledtriangle"
export type TriangleCorner = "bl" | "br" | "tl" | "tr" | "bottomright" | "rightbottom" | "topleft" | "lefttop" | "topright" | "righttop"

export type Shape2D = BaseDrawableComponent & {
	shape: Shape2DShape,
	triangle_corner: TriangleCorner,
	offset_x: number,
	offset_y: number,
	size_x: number,
	size_y: number,
}

-- 2D lighting. Emits light into the lighting compositor when the `lighting`
-- system is enabled. Positions and aim come from the entity transform.
export type Light2DKind = "point" | "spot" | "directional"

export type Light2D = ComponentInstance & {
	__neolove_component: "Light2D",
	NEOLOVE_RENDERING: boolean,
	-- "point" radiates in every direction, "spot" is a cone aimed by the
	-- entity's rotation, "directional" floods the scene from one direction.
	kind: Light2DKind,
	color: Color4Value,
	intensity: number,
	-- Reach in pixels for point/spot lights.
	radius: number,
	-- Distance-attenuation exponent: 1 linear, 2 quadratic, and so on.
	falloff: number,
	-- Extra aim rotation in degrees added to the entity rotation (spot/directional).
	angleOffset: number,
	-- Full cone width in degrees for spot lights.
	coneAngle: number,
	-- 0 is a hard cone edge, 1 fades across the whole cone.
	coneSoftness: number,
	castsShadows: boolean,
	-- Per-light penumbra in pixels. Negative means "use lighting.setShadows".
	shadowSoftness: number,
	visible: boolean,
}

-- Blocks light and contributes ambient occlusion using the entity's bounds.
export type LightOccluderShape = "box" | "circle"

export type LightOccluder2D = ComponentInstance & {
	__neolove_component: "LightOccluder2D",
	NEOLOVE_RENDERING: boolean,
	shape: LightOccluderShape,
	visible: boolean,
}

export type ParticleEmitterShape = "point" | "box" | "circle"
export type ParticleColorKeypoint = { time: number, color: Color4Value }
export type ParticleNumberKeypoint = { time: number, value: number }

export type ParticleSystem2D = BaseDrawableComponent & {
	filter: ("inherit" | TextureFilterMode)?,
	__neolove_component: "ParticleSystem2D",
	image: ImageHandle?,
	playing: boolean,
	looping: boolean,
	duration: number,
	emission_rate: number,
	max_particles: number,
	lifetime: number,
	speed: number,
	direction: number,
	spread: number,
	spin: number, -- maximum spin in degrees per second
	start_size: number,
	end_size: number,
	start_color: Color4Value,
	end_color: Color4Value,
	color_sequence: { ParticleColorKeypoint },
	transparency_sequence: { ParticleNumberKeypoint },
	shape: ParticleEmitterShape,
	radius: number,
	gravity_x: number,
	gravity_y: number,
	particle_count: number,
	play: (self: ParticleSystem2D) -> (),
	Play: (self: ParticleSystem2D) -> (),
	pause: (self: ParticleSystem2D) -> (),
	Pause: (self: ParticleSystem2D) -> (),
	stop: (self: ParticleSystem2D) -> (),
	Stop: (self: ParticleSystem2D) -> (),
	emit: (self: ParticleSystem2D, count: number?) -> (),
	Emit: (self: ParticleSystem2D, count: number?) -> (),
}

export type AnimationController = ComponentInstance & {
	__neolove_component: "AnimationController",
	animation: AnimationClip?,
	autoplay: boolean,
	looping: boolean,
	playing: boolean,
	speed: number,
	play: (self: AnimationController) -> (),
	Play: (self: AnimationController) -> (),
	pause: (self: AnimationController) -> (),
	Pause: (self: AnimationController) -> (),
	stop: (self: AnimationController) -> (),
	Stop: (self: AnimationController) -> (),
}

export type SpatialSound2D = ComponentInstance & {
	__neolove_component: "SpatialSound2D",
	sound: SoundHandle?,
	volume: number,
	looping: boolean,
	autoplay: boolean,
	play: (self: SpatialSound2D) -> boolean,
	Play: (self: SpatialSound2D) -> boolean,
	stop: (self: SpatialSound2D) -> (),
	Stop: (self: SpatialSound2D) -> (),
}

export type AudioSource3D = ComponentInstance & {
	__neolove_component: "AudioSource3D",
	enabled: boolean,
	sound: SoundHandle?,
	volume: number,
	looping: boolean,
	autoplay: boolean,
	distance_model: SpatialAudio3DDistanceModel,
	min_distance: number,
	max_distance: number,
	rolloff: number,
	play: (self: AudioSource3D) -> boolean,
	Play: (self: AudioSource3D) -> boolean,
	stop: (self: AudioSource3D) -> (),
	Stop: (self: AudioSource3D) -> (),
}

-- Rotates its entity from mouse motion: yaw on `rotation_y`, pitch on `rotation_x`.
export type MouseLook3D = ComponentInstance & {
	__neolove_component: "MouseLook3D",
	enabled: boolean,
	-- Degrees per pixel of mouse motion.
	sensitivity: number,
	invert_x: boolean,
	invert_y: boolean,
	-- "both", or "yaw"/"pitch" to split body and head rotation across entities.
	axes: "both" | "yaw" | "pitch",
	min_pitch: number,
	max_pitch: number,
	-- Lock and hide the cursor while enabled; set false (e.g. in a pause menu) to free it.
	lock_cursor: boolean,
}

export type AudioListener3D = ComponentInstance & {
	__neolove_component: "AudioListener3D",
	enabled: boolean,
	ear_distance: number,
	SetActive: (self: AudioListener3D) -> boolean,
	setActive: (self: AudioListener3D) -> boolean,
	IsActive: (self: AudioListener3D) -> boolean,
	isActive: (self: AudioListener3D) -> boolean,
}

export type TextScaleMode = "none" | "fit" | "fit_width" | "fit_height"
export type TextAlignX = "left" | "center" | "right"
export type TextAlignY = "top" | "center" | "bottom"
export type TextWrapMode = "none" | "word" | "char"
export type TextBoundsMode = "content" | "entity" | "box" | "bounds"

export type TextFontOptions = {
	path: string?,
	file: string?,
	source: string?,
	builtin: string?,
	name: string?,
}

export type TextFont = string | TextFontOptions

export type UiTextStyle = {
	scale: number,
	min_scale: number,
	align_x: TextAlignX,
	align_y: TextAlignY,
	text_scale: TextScaleMode,
	wrap: TextWrapMode | boolean,
	padding: number,
	padding_x: number,
	padding_y: number,
	line_spacing: number,
	letter_spacing: number,
	tab_size: number,
	tab_width: number?,
	font: TextFont?,
	antialiasing: "inherit" | "off" | "standard" | "high",
}

export type TextBox = BaseDrawableComponent & UiTextStyle & {
	text: string,
	used_scale: number,
	size_mode: TextBoundsMode,
	scale_x: number,
	scale_y: number,
	dx: number,
	dy: number,
	line_count: number,
	setBold: (self: TextBox, startIndex: number, endIndex: number) -> (),
	setItalic: (self: TextBox, startIndex: number, endIndex: number) -> (),
	setUnderline: (self: TextBox, startIndex: number, endIndex: number) -> (),
	setColor: (self: TextBox, startIndex: number, endIndex: number, color: Color4Value) -> (),
	setSize: (self: TextBox, startIndex: number, endIndex: number, scale: number) -> (),
	setFont: (self: TextBox, startIndex: number, endIndex: number, fontPath: string) -> (),
	setOffset: (self: TextBox, startIndex: number, endIndex: number, x: number, y: number) -> (),
	setPixelOffset: (self: TextBox, startIndex: number, endIndex: number, x: number, y: number) -> (),
	setCharacterOffset: (self: TextBox, charIndex: number, x: number, y: number) -> (),
	clearFormatting: (self: TextBox, startIndex: number?, endIndex: number?) -> (),
	clearAllFormatting: (self: TextBox) -> (),
	getLetterCount: (self: TextBox) -> number,
	getLetterPosition: (self: TextBox, charIndex: number) -> (number?, number?),
	getLetterBounds: (self: TextBox, charIndex: number) -> (number?, number?, number?, number?),
	getClosestLetterIndex: (self: TextBox, x: number, y: number) -> number?,
	getClosestCharacterIndex: (self: TextBox, x: number, y: number) -> number?,
}

export type TextLabel = TextBox
export type RudimentaryTextLabel = TextBox

export type TextInput = BaseDrawableComponent & UiTextStyle & {
	__neolove_component: "TextInput",
	text: string,
	placeholder: string,
	enabled: boolean,
	locked: boolean,
	hovered: boolean,
	focused: boolean,
	password: boolean,
	max_length: number,
	submit_on_enter: boolean,
	clear_on_submit: boolean,
	blur_on_submit: boolean,
	cursor_index: number,
	text_color: Color4Value,
	placeholder_color: Color4Value,
	caret_color: Color4Value,
	background_color: Color4Value,
	hover_background_color: Color4Value,
	focus_background_color: Color4Value,
	disabled_background_color: Color4Value,
	border_color: Color4Value,
	hover_border_color: Color4Value,
	focus_border_color: Color4Value,
	disabled_border_color: Color4Value,
	disabled_text_color: Color4Value,
	border_width: number,
	corner_radius: number,
	caret_width: number,
	background_image: ImageHandle?,
	icon_image: ImageHandle?,
	icon_color: Color4Value,
	icon_size: number,
	icon_gap: number,
	icon_side: "left" | "right",
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	setBold: (self: TextInput, startIndex: number, endIndex: number) -> (),
	setItalic: (self: TextInput, startIndex: number, endIndex: number) -> (),
	setUnderline: (self: TextInput, startIndex: number, endIndex: number) -> (),
	setColor: (self: TextInput, startIndex: number, endIndex: number, color: Color4Value) -> (),
	setSize: (self: TextInput, startIndex: number, endIndex: number, scale: number) -> (),
	setFont: (self: TextInput, startIndex: number, endIndex: number, fontPath: string) -> (),
	setOffset: (self: TextInput, startIndex: number, endIndex: number, x: number, y: number) -> (),
	setPixelOffset: (self: TextInput, startIndex: number, endIndex: number, x: number, y: number) -> (),
	setCharacterOffset: (self: TextInput, charIndex: number, x: number, y: number) -> (),
	clearFormatting: (self: TextInput, startIndex: number?, endIndex: number?) -> (),
	clearAllFormatting: (self: TextInput) -> (),
	focus: (self: TextInput) -> (),
	Focus: (self: TextInput) -> (),
	blur: (self: TextInput) -> (),
	Blur: (self: TextInput) -> (),
	onChanged: ((entity: Entity, component: TextInput, text: string) -> ())?,
	onSubmit: ((entity: Entity, component: TextInput, text: string) -> ())?,
	onFocus: ((entity: Entity, component: TextInput) -> ())?,
	onBlur: ((entity: Entity, component: TextInput) -> ())?,
}

-- A customizable UI container. Defaults match Visual Studio Code's Dark+ theme.
export type Panel = BaseDrawableComponent & {
	__neolove_component: "Panel",
	filter: ("inherit" | TextureFilterMode)?,
	background_color: Color4Value,
	border_color: Color4Value,
	border_width: number,
	corner_radius: number,
	background_image: ImageHandle?,
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
}
export type Frame = Panel

-- An interactive button. Every state colour (including hover) is configurable.
export type Button = BaseDrawableComponent & UiTextStyle & {
	__neolove_component: "Button",
	text: string,
	enabled: boolean,
	hovered: boolean,
	-- Mouse clicks or Tab grant exclusive focus; Enter/Space activate the button.
	focused: boolean,
	pressed: boolean,
	background_color: Color4Value,
	hover_background_color: Color4Value,
	pressed_background_color: Color4Value,
	disabled_background_color: Color4Value,
	border_color: Color4Value,
	hover_border_color: Color4Value,
	pressed_border_color: Color4Value,
	disabled_border_color: Color4Value,
	text_color: Color4Value,
	hover_text_color: Color4Value,
	pressed_text_color: Color4Value,
	disabled_text_color: Color4Value,
	border_width: number,
	corner_radius: number,
	icon_image: ImageHandle?,
	icon_color: Color4Value,
	icon_size: number,
	icon_gap: number,
	icon_side: "left" | "right",
	background_image: ImageHandle?,
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	focus: (self: Button) -> (),
	Focus: (self: Button) -> (),
	blur: (self: Button) -> (),
	Blur: (self: Button) -> (),
	onClick: ((entity: Entity, component: Button) -> ())?,
	onPress: ((entity: Entity, component: Button) -> ())?,
	onRelease: ((entity: Entity, component: Button) -> ())?,
	onHoverEnter: ((entity: Entity, component: Button) -> ())?,
	onHoverLeave: ((entity: Entity, component: Button) -> ())?,
	onFocus: ((entity: Entity, component: Button) -> ())?,
	onBlur: ((entity: Entity, component: Button) -> ())?,
}

-- A draggable value slider. Hover colours for the track, fill, and thumb are
-- each configurable.
export type Slider = BaseDrawableComponent & {
	__neolove_component: "Slider",
	enabled: boolean,
	hovered: boolean,
	-- Focused sliders support arrows, Home/End, and PageUp/PageDown.
	focused: boolean,
	dragging: boolean,
	min: number,
	max: number,
	value: number,
	fraction: number,
	step: number,
	orientation: "horizontal" | "vertical",
	track_thickness: number,
	thumb_size: number,
	thumb_corner_radius: number,
	corner_radius: number,
	border_width: number,
	background_color: Color4Value,
	hover_background_color: Color4Value,
	disabled_background_color: Color4Value,
	border_color: Color4Value,
	hover_border_color: Color4Value,
	disabled_border_color: Color4Value,
	fill_color: Color4Value,
	hover_fill_color: Color4Value,
	disabled_fill_color: Color4Value,
	thumb_color: Color4Value,
	hover_thumb_color: Color4Value,
	disabled_thumb_color: Color4Value,
	background_image: ImageHandle?,
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	setValue: (self: Slider, value: number) -> (),
	SetValue: (self: Slider, value: number) -> (),
	focus: (self: Slider) -> (),
	Focus: (self: Slider) -> (),
	blur: (self: Slider) -> (),
	Blur: (self: Slider) -> (),
	onChanged: ((entity: Entity, component: Slider, value: number) -> ())?,
	onFocus: ((entity: Entity, component: Slider) -> ())?,
	onBlur: ((entity: Entity, component: Slider) -> ())?,
}

-- A selectable dropdown with a scrollable popup menu.
export type Dropdown = BaseDrawableComponent & UiTextStyle & {
	__neolove_component: "Dropdown",
	enabled: boolean,
	open: boolean,
	hovered: boolean,
	-- Focused dropdowns support arrows/Home/End and Enter/Space/Escape.
	focused: boolean,
	hover_index: number,
	selected_index: number,
	selected_text: string,
	selected_value: string,
	scroll_index: number,
	placeholder: string,
	options: { any },
	item_height: number,
	item_corner_radius: number,
	item_icon_size: number,
	item_icon_gap: number,
	menu_gap: number,
	max_visible_items: number,
	open_upwards: boolean,
	background_color: Color4Value,
	hover_background_color: Color4Value,
	open_background_color: Color4Value,
	disabled_background_color: Color4Value,
	border_color: Color4Value,
	hover_border_color: Color4Value,
	open_border_color: Color4Value,
	disabled_border_color: Color4Value,
	text_color: Color4Value,
	disabled_text_color: Color4Value,
	menu_background_color: Color4Value,
	menu_border_color: Color4Value,
	item_background_color: Color4Value,
	item_hover_background_color: Color4Value,
	item_selected_background_color: Color4Value,
	item_text_color: Color4Value,
	item_hover_text_color: Color4Value,
	item_selected_text_color: Color4Value,
	border_width: number,
	corner_radius: number,
	background_image: ImageHandle?,
	icon_image: ImageHandle?,
	icon_color: Color4Value,
	icon_size: number,
	icon_gap: number,
	icon_side: "left" | "right",
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	focus: (self: Dropdown) -> (),
	Focus: (self: Dropdown) -> (),
	blur: (self: Dropdown) -> (),
	Blur: (self: Dropdown) -> (),
	onChanged: ((entity: Entity, component: Dropdown, index: number, value: string) -> ())?,
	onFocus: ((entity: Entity, component: Dropdown) -> ())?,
	onBlur: ((entity: Entity, component: Dropdown) -> ())?,
}

export type ScrollListItem = {
	text: string?,
	label: string?,
	name: string?,
	value: (string | number | boolean)?,
	id: (string | number | boolean)?,
	image: ImageHandle?,
	icon: ImageHandle?,
	image_color: Color4Value?,
	icon_color: Color4Value?,
}

-- A scrollable, keyboard-navigable list with exclusive focus and captured
-- scrollbar dragging. Options may be primitive values or ScrollListItem tables.
export type ScrollList = BaseDrawableComponent & UiTextStyle & {
	__neolove_component: "ScrollList",
	enabled: boolean,
	hovered: boolean,
	focused: boolean,
	hover_index: number,
	selected_index: number,
	selected_text: string,
	selected_value: string,
	scroll_index: number,
	options: { string | number | boolean | ScrollListItem },
	empty_text: string,
	item_height: number,
	item_spacing: number,
	item_corner_radius: number,
	item_icon_size: number,
	item_icon_gap: number,
	item_padding_x: number,
	item_padding_y: number,
	show_scrollbar: boolean,
	scrollbar_width: number,
	scrollbar_dragging: boolean,
	background_color: Color4Value,
	hover_background_color: Color4Value,
	focus_background_color: Color4Value,
	disabled_background_color: Color4Value,
	border_color: Color4Value,
	hover_border_color: Color4Value,
	focus_border_color: Color4Value,
	disabled_border_color: Color4Value,
	text_color: Color4Value,
	empty_text_color: Color4Value,
	disabled_text_color: Color4Value,
	item_background_color: Color4Value,
	item_hover_background_color: Color4Value,
	item_selected_background_color: Color4Value,
	item_text_color: Color4Value,
	item_hover_text_color: Color4Value,
	item_selected_text_color: Color4Value,
	scrollbar_color: Color4Value,
	scrollbar_thumb_color: Color4Value,
	border_width: number,
	corner_radius: number,
	background_image: ImageHandle?,
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	focus: (self: ScrollList) -> (),
	Focus: (self: ScrollList) -> (),
	blur: (self: ScrollList) -> (),
	Blur: (self: ScrollList) -> (),
	onChanged: ((entity: Entity, component: ScrollList, index: number, value: string) -> ())?,
	onFocus: ((entity: Entity, component: ScrollList) -> ())?,
	onBlur: ((entity: Entity, component: ScrollList) -> ())?,
}

export type Sprite2D = BaseDrawableComponent & {
	-- Overrides app.textureFilter for this component.
	filter: ("inherit" | TextureFilterMode)?,
	__neolove_component: "Sprite2D" | "Image2D",
	image: ImageHandle?,
	source_x: number?,
	source_y: number?,
	source_w: number?,
	source_h: number?,
	source_width: number?,
	source_height: number?,
	sourceX: number?,
	sourceY: number?,
	sourceW: number?,
	sourceH: number?,
	sourceWidth: number?,
	sourceHeight: number?,
}

export type Image2D = Sprite2D

export type SpriteSheet2D = BaseDrawableComponent & {
	-- Overrides app.textureFilter for this component.
	filter: ("inherit" | TextureFilterMode)?,
	__neolove_component: "SpriteSheet2D",
	image: ImageHandle?,
	frame_width: number,
	frame_height: number,
	columns: number,
	frame_count: number,
	spacing: number,
	margin: number,
	frame: number,
	fps: number,
	playing: boolean,
	looping: boolean,
	play: (self: SpriteSheet2D) -> (),
	pause: (self: SpriteSheet2D) -> (),
	stop: (self: SpriteSheet2D) -> (),
	setFrame: (self: SpriteSheet2D, frame: number) -> (),
	set_frame: (self: SpriteSheet2D, frame: number) -> (),
}

export type Viewport2D = ComponentInstance & {
    __neolove_component: "Viewport2D",
    -- Defaults to "nearest"; "inherit" follows app.textureFilter.
    filter: ("inherit" | TextureFilterMode)?,
    scene: string,
    visible: boolean,
    paused: boolean,
    resolution_x: number,
    resolution_y: number,
    input_enabled: boolean,
    mouse_input: boolean,
    keyboard_input: boolean,
    focus_on_click: boolean,
    focused: boolean,
}

export type NineSliceSprite2D = BaseDrawableComponent & {
	-- Overrides app.textureFilter for this component.
	filter: ("inherit" | TextureFilterMode)?,
	__neolove_component: "NineSliceSprite2D",
	image: ImageHandle?,
	source_x: number?,
	source_y: number?,
	source_w: number?,
	source_h: number?,
	source_width: number?,
	source_height: number?,
	sourceX: number?,
	sourceY: number?,
	sourceW: number?,
	sourceH: number?,
	sourceWidth: number?,
	sourceHeight: number?,
	slice_left: number,
	slice_right: number,
	slice_top: number,
	slice_bottom: number,
	sliceLeft: number?,
	sliceRight: number?,
	sliceTop: number?,
	sliceBottom: number?,
}

export type TileTexture2D = BaseDrawableComponent & {
	-- Overrides app.textureFilter for this component.
	filter: ("inherit" | TextureFilterMode)?,
	image: ImageHandle?,
	tile_width: number,
	tile_height: number,
	offset_x: number,
	offset_y: number,
}

export type Tilemap2D = BaseDrawableComponent & {
	-- Overrides app.textureFilter for this component.
	filter: ("inherit" | TextureFilterMode)?,
	image: ImageHandle?,
	map_width: number,
	map_height: number,
	tile_width: number,
	tile_height: number,
	tiles: string | { number },
	spacing: number,
	margin: number,
}

export type Spritebox2D = ComponentInstance & {
	__neolove_component: "Spritebox2D",
	computed: boolean,
	alpha_threshold: number,
	rect_count: number,
	bounds_x: number,
	bounds_y: number,
	bounds_w: number,
	bounds_h: number,
	ComputeSpritebox: (self: Spritebox2D) -> boolean,
	computeSpritebox: (self: Spritebox2D) -> boolean,
	IsInside: (self: Spritebox2D, x: number, y: number) -> boolean,
	isInside: (self: Spritebox2D, x: number, y: number) -> boolean,
	IsIntersecting: (self: Spritebox2D, other: Entity | Spritebox2D) -> boolean,
	isIntersecting: (self: Spritebox2D, other: Entity | Spritebox2D) -> boolean,
}

export type Collider2D = ComponentInstance & {
	__neolove_component: "Collider2D",
	enabled: boolean,
	is_trigger: boolean,
	collision_layer: number,
	collision_mask: number,
	non_physics: boolean,
	-- Bodies pass through from below and the sides, and stand on top.
	one_way: boolean,
	offset_x: number,
	offset_y: number,
	size_x: number,
	size_y: number,
	shape: string,
	triangle_corner: TriangleCorner,
	restitution: number,
	friction: number,
	touching: boolean,
	last_hit_id: number,
	onCollisionEnter: CollisionCallback?,
	onCollisionStay: CollisionCallback?,
	onCollisionExit: CollisionCallback?,
	onTriggerEnter: CollisionCallback?,
	onTriggerStay: CollisionCallback?,
	onTriggerExit: CollisionCallback?,
	setOnCollisionEnter: (self: Collider2D, callback: CollisionCallback?) -> (),
	setOnCollisionStay: (self: Collider2D, callback: CollisionCallback?) -> (),
	setOnCollisionExit: (self: Collider2D, callback: CollisionCallback?) -> (),
	setOnTriggerEnter: (self: Collider2D, callback: CollisionCallback?) -> (),
	setOnTriggerStay: (self: Collider2D, callback: CollisionCallback?) -> (),
	setOnTriggerExit: (self: Collider2D, callback: CollisionCallback?) -> (),
}

export type RigidbodyBoundsMode = "none" | "window"

export type Rigidbody2D = ComponentInstance & {
	__neolove_component: "Rigidbody2D",
	velocity_x: number,
	velocity_y: number,
	force_x: number,
	force_y: number,
	acceleration_x: number,
	acceleration_y: number,
	gravity_x: number,
	gravity_y: number,
	gravity_scale: number,
	mass: number,
	inertia: number,
	linear_damping: number,
	angular_damping: number,
	restitution: number,
	friction: number,
	sleep_epsilon: number,
	can_sleep: boolean,
	continuous_collision: boolean,
	is_sleeping: boolean,
	bounds_mode: RigidbodyBoundsMode | string,
	freeze_x: boolean,
	freeze_y: boolean,
	freeze_rotation: boolean,
	is_static: boolean,
	is_kinematic: boolean,
	collision_enabled: boolean,
	grounded: boolean,
	max_speed: number,
	max_angular_speed: number,
	angular_velocity: number,
	torque: number,
	addForce: (self: Rigidbody2D, fx: number, fy: number) -> (),
	addImpulse: (self: Rigidbody2D, ix: number, iy: number) -> (),
	addTorque: (self: Rigidbody2D, torque: number) -> (),
	addAngularImpulse: (self: Rigidbody2D, impulse: number) -> (),
	setVelocity: (self: Rigidbody2D, vx: number, vy: number) -> (),
	getVelocity: (self: Rigidbody2D) -> (number, number),
	setAngularVelocity: (self: Rigidbody2D, omega: number) -> (),
	getAngularVelocity: (self: Rigidbody2D) -> number,
	setGravity: (self: Rigidbody2D, gx: number, gy: number) -> (),
}

export type Bolt2D = ComponentInstance & {
	__neolove_component: "Bolt2D",
	enabled: boolean,
	target_entity: Entity?,
	target: Entity?,
	x: number,
	y: number,
	offset_x: number,
	offset_y: number,
	strength: number,
	contacts_enabled: boolean,
	current_force: number,
	force: number,
	attach: (self: Bolt2D, targetEntity: Entity) -> (),
	link: (self: Bolt2D, targetEntity: Entity) -> (),
}

export type LegacyBolt2D = ComponentInstance & {
	__neolove_component: "LegacyBolt2D",
	enabled: boolean,
	target_entity: Entity?,
	target: Entity?,
	x: number,
	y: number,
	offset_x: number,
	offset_y: number,
	strength: number,
	contacts_enabled: boolean,
	current_force: number,
	force: number,
	attach: (self: LegacyBolt2D, targetEntity: Entity) -> (),
	link: (self: LegacyBolt2D, targetEntity: Entity) -> (),
}

export type Rope2D = ComponentInstance & {
	__neolove_component: "Rope2D",
	enabled: boolean,
	entity_a: Entity?,
	entity_b: Entity?,
	min_length: number,
	max_length: number,
	-- 1 doesn't stretch. Less is elastic.
	stiffness: number,
	-- Of an elastic rope. 1 doesn't swing.
	damping: number,
	break_force: number,
	current_length: number,
	tension: number,
	snapped: boolean,
	link: (self: Rope2D, entityA: Entity, entityB: Entity) -> (),
}

-- What a physics2d query looks at. Without options: every collider.
export type Physics2DQueryOptions = {
	-- Collision layer of the query, 1 if only mask is set.
	layer: number?,
	-- Layers it finds. -1 is all.
	mask: number?,
	-- Default true.
	include_triggers: boolean?,
	-- Skips this entity, and colliders of children that are part of its body.
	exclude_entity_id: number?,
}

export type Physics2DHit = {
	entity_id: number,
	entity: Entity?,
	-- In pixels, along the ray or the movement of the circle.
	distance: number,
	x: number,
	y: number,
	-- Away from the collider that was hit.
	normal_x: number,
	normal_y: number,
	is_trigger: boolean,
}

-- Asks where Collider2D shapes are, as of the last physics step.
export type Physics2DModule = {
	-- The nearest collider on a ray. The direction may have any length.
	raycast: (
		x: number,
		y: number,
		dir_x: number,
		dir_y: number,
		max_distance: number?,
		options: Physics2DQueryOptions?
	) -> Physics2DHit?,
	-- Every collider on a ray, nearest first.
	raycastAll: (
		x: number,
		y: number,
		dir_x: number,
		dir_y: number,
		max_distance: number?,
		options: Physics2DQueryOptions?
	) -> { Physics2DHit },
	-- The first collider that a circle meets when it moves by dx, dy.
	circleCast: (
		x: number,
		y: number,
		radius: number,
		dx: number,
		dy: number,
		options: Physics2DQueryOptions?
	) -> Physics2DHit?,
	-- Entities whose colliders overlap a circle, by id.
	overlapCircle: (x: number, y: number, radius: number, options: Physics2DQueryOptions?) -> { Entity },
	-- The same for a box from its top left corner, turned around its middle.
	overlapBox: (
		x: number,
		y: number,
		width: number,
		height: number,
		rotation: number?,
		options: Physics2DQueryOptions?
	) -> { Entity },
	overlapPoint: (x: number, y: number, options: Physics2DQueryOptions?) -> { Entity },
}

export type Physics3DRaycastOptions = {
	layer: number?,
	mask: number?,
	include_triggers: boolean?,
	exclude_entity_id: number?,
}

export type Physics3DRaycastHit = {
	entity_id: number,
	distance: number,
	x: number,
	y: number,
	z: number,
	normal_x: number,
	normal_y: number,
	normal_z: number,
	front_face: boolean,
	is_trigger: boolean,
	-- Present for mesh colliders; indices are one-based for Luau.
	triangle_index: number?,
	barycentric: { number }?,
}

export type Physics3DSweepHit = {
	entity_id: number,
	distance: number,
	x: number,
	y: number,
	z: number,
	normal_x: number,
	normal_y: number,
	normal_z: number,
	is_trigger: boolean,
}

export type Physics3DGroundHit = {
	entity_id: number?,
	normal_x: number,
	normal_y: number,
	normal_z: number,
}

export type CharacterController3DMoveResult = {
	moved_x: number,
	moved_y: number,
	moved_z: number,
	grounded: boolean,
	ground_entity_id: number?,
	ground_normal_x: number,
	ground_normal_y: number,
	ground_normal_z: number,
	collisions: { Physics3DSweepHit },
}

export type Physics3DBroadphasePair = {
	first_id: number,
	second_id: number,
	has_trigger: boolean,
}

export type Physics3DContactQuality = "exact" | "bounds"

export type Physics3DContactOptions = {
	include_triggers: boolean?,
	include_bounds: boolean?,
	entity_id: number?,
}

export type Physics3DContact = {
	first_id: number,
	second_id: number,
	normal_x: number,
	normal_y: number,
	normal_z: number,
	penetration: number,
	x: number,
	y: number,
	z: number,
	is_trigger: boolean,
	quality: Physics3DContactQuality,
	exact: boolean,
	can_resolve: boolean,
}

export type Physics3DBodyContact = {
	self_id: number,
	other_id: number,
	-- The entity that has the other collider. It can be a child of other_id.
	collider_id: number,
	normal_x: number,
	normal_y: number,
	normal_z: number,
	penetration: number,
	x: number,
	y: number,
	z: number,
	is_trigger: boolean,
	quality: Physics3DContactQuality,
	exact: boolean,
	can_resolve: boolean,
	continuous: boolean,
	distance: number?,
	time_fraction: number?,
}

export type Physics3DContactCallback = (contact: Physics3DBodyContact) -> ()

export type Physics3DResolveOptions = {
	response: boolean?,
	correction_percent: number?,
	slop: number?,
}

export type Physics3DResolveResult = {
	contacts: { Physics3DBodyContact },
	contact_count: number,
	trigger_count: number,
	exact_count: number,
	bounds_count: number,
	resolved_count: number,
	grounded: boolean,
	correction_x: number,
	correction_y: number,
	correction_z: number,
	ccd_hit: boolean,
	ccd_hit_count: number,
	ccd_time_fraction: number,
	ccd_adjustment_x: number,
	ccd_adjustment_y: number,
	ccd_adjustment_z: number,
}

export type Physics3DModule = {
	raycast: (
		origin_x: number,
		origin_y: number,
		origin_z: number,
		dir_x: number,
		dir_y: number,
		dir_z: number,
		max_distance: number?,
		options: Physics3DRaycastOptions?
	) -> Physics3DRaycastHit?,
	-- Continuous upright-capsule cast. `height` is the total capsule height and
	-- dx/dy/dz are a displacement, not a normalized direction.
	sweepCapsule: (
		center_x: number,
		center_y: number,
		center_z: number,
		radius: number,
		height: number,
		dx: number,
		dy: number,
		dz: number,
		options: Physics3DRaycastOptions?
	) -> Physics3DSweepHit?,
	sweep_capsule: (
		center_x: number,
		center_y: number,
		center_z: number,
		radius: number,
		height: number,
		dx: number,
		dy: number,
		dz: number,
		options: Physics3DRaycastOptions?
	) -> Physics3DSweepHit?,
	-- Runs deterministic broadphase + primitive narrowphase. `bounds` contacts
	-- are conservative candidates, not exact mesh/ellipsoid manifolds.
	contacts: (options: Physics3DContactOptions?) -> { Physics3DContact },
	-- Runs optional translational CCD, then resolves discrete exact primitive
	-- contacts. For bodies with auto_resolve = false, which the simulation leaves alone.
	resolveBody: (
		entity: Entity,
		body: Rigidbody3D,
		options: Physics3DResolveOptions?
	) -> Physics3DResolveResult,
	broadphasePairs: () -> { Physics3DBroadphasePair },
}

-- Quality/resolution of the 2D light map.
export type LightQuality = "low" | "medium" | "high" | "ultra"

-- Global 2D lighting controls. Settings persist across frames; toggle the whole
-- system with `setEnabled`. Lights and occluders come from `Light2D` /
-- `LightOccluder2D` components. Software renders the map directly; Vulkan
-- composites a CPU-generated map on the GPU; web capture uses the CPU path.
export type LightingModule = {
	setEnabled: (enabled: boolean?) -> (),
	enable: () -> (),
	disable: () -> (),
	isEnabled: () -> boolean,
	-- Base light present everywhere. Full white at intensity 1 leaves the scene
	-- unlit; lower it to create darkness for lights to cut through.
	setAmbient: (color: Color4Value, intensity: number?) -> (),
	setAmbientIntensity: (intensity: number) -> (),
	getAmbient: () -> (Color4Value, number),
	-- Darken ambient light near occluder edges. radius/intensity/samples optional.
	setAmbientOcclusion: (enabled: boolean?, radius: number?, intensity: number?, samples: number?) -> (),
	-- Toggle occluder shadows. `softness` (pixels) adds a penumbra; 0 is hard.
	setShadows: (enabled: boolean?, softness: number?) -> (),
	-- Glow added where light exceeds full brightness on software/web CPU paths.
	-- The native Vulkan light-map encoding currently clamps over-bright values.
	setBloom: (amount: number) -> (),
	-- Output multiplier applied after lighting.
	setExposure: (value: number) -> (),
	setQuality: (quality: LightQuality) -> (),
	getQuality: () -> LightQuality,
	-- The light color reaching a screen-space position (from the last completed
	-- frame), or nil when the point is off-screen. White when lighting is off.
	sample: (x: number, y: number) -> Color4Value?,
	getAt: (x: number, y: number) -> Color4Value?,
	sampleAt: (x: number, y: number) -> Color4Value?,
	reset: () -> (),
}

export type PostProcessEffectName =
	"bloom"
	| "light_shafts"
	| "god_rays"
	| "exposure_tonemap"
	| "exposure"
	| "tonemap"
	| "color_grade"
	| "color_adjust"
	| "brightness_contrast_saturation"
	| "bcs"
	| "duotone"
	| "sepia"
	| "gradient_map"
	| "grayscale"
	| "greyscale"
	| "invert"
	| "negative"
	| "fxaa"
	| "antialias"
	| "sharpen"
	| "blur"
	| "depth_of_field"
	| "dof"
	| "tilt_shift"
	| "motion_blur"
	| "motionblur"
	| "radial_blur"
	| "zoom_blur"
	| "vignette"
	| "chromatic_aberration"
	| "chromatic_abberation"
	| "chromatic"
	| "lens_distortion"
	| "fisheye"
	| "film_grain"
	| "grain"
	| "noise"
	| "outline"
	| "halftone"
	| "pixelate"
	| "pixelated"
	| "pixelation"
	| "palette"
	| "quantization"
	| "quantize"
	| "posterize"
	| "crt"
	| "glitch"
	| "wave"

export type PostProcessPresetName =
	"cinematic"
	| "vivid"
	| "dream"
	| "noir"
	| "horror"
	| "vintage"
	| "comic"
	| "retro_crt"
	| "vhs"
	| "handheld"
	| "miniature"

-- Only fields used by an effect are read. All effect passes are ordered and
-- use one-based stack indices in Luau. Pixels are logical window pixels.
export type PostProcessOptions = {
	soft: boolean?,
	enabled: boolean?,
	threshold: number?,
	intensity: number?,
	radius: number?,
	block_size: number?,
	offset_pixels: number?,
	angle_degrees: number?,
	strength: number?,
	levels: number?,
	dither_strength: number?,
	softness: number?,
	amount: number?,
	brightness: number?,
	contrast: number?,
	saturation: number?,
	exposure: number?,
	operator: ("none" | "off" | "reinhard" | "aces" | "aces_filmic" | "hable" | "agx" | "neutral")?,
	gamma: number?,
	size: number?,
	colored: boolean?,
	temperature: number?,
	tint: number?,
	hue_degrees: number?,
	vibrance: number?,
	lift: number?,
	midtones: number?,
	gain: number?,
	shadow_color: Color4Value?,
	highlight_color: Color4Value?,
	thickness: number?,
	color: Color4Value?,
	curvature: number?,
	scanlines: number?,
	line_size: number?,
	mask: number?,
	zoom: number?,
	amplitude: number?,
	wavelength: number?,
	speed: number?,
	-- Positions as fractions of the window: 0.5, 0.5 is its middle.
	center_x: number?,
	center_y: number?,
	length: number?,
	focus_distance: number?,
	focus_range: number?,
	palette: ("gameboy" | "cga" | "pico8" | "c64" | "gray4" | "mono")?,
}

export type PostProcessModule = {
	setEnabled: (enabled: boolean?) -> (),
	isEnabled: () -> boolean,
	add: (kind: PostProcessEffectName, options: PostProcessOptions?) -> number,
	-- Change some settings of the effect at a one-based index. False if there is none.
	setOptions: (index: number, options: PostProcessOptions) -> boolean,
	-- Replace the whole stack with a ready-made look.
	applyPreset: (name: PostProcessPresetName) -> (),
	-- The names `applyPreset` accepts.
	getPresets: () -> { string },
	remove: (index: number) -> boolean,
	move: (fromIndex: number, toIndex: number) -> boolean,
	setPassEnabled: (index: number, enabled: boolean) -> boolean,
	clear: () -> (),
	resetHistory: () -> (),
	count: () -> number,
}

-- A generated sky. Angles are in degrees.
export type SkyOptions = {
	sun_from_light: boolean?,
	sun_elevation: number?,
	sun_azimuth: number?,
	sun_size: number?,
	sky_color: Color4Value?,
	ground_color: Color4Value?,
	haze: number?,
	clouds: number?,
	stars: number?,
}

export type Environment3DModule = {
	setSolid: (color: Color4Value) -> (),
	setGradient: (top: Color4Value, bottom: Color4Value) -> (),
	setEquirectangular: (image: ImageHandle, rotationDegrees: number?) -> (),
	setCubemap: (cubemap: CubemapHandle, rotationDegrees: number?) -> (),
	-- Show a generated sky. Options left out keep their value.
	setSky: (options: SkyOptions?) -> (),
	setEnabled: (enabled: boolean) -> (),
	setIntensity: (intensity: number) -> (),
	setAmbient: (sky: Color4Value, ground: Color4Value, intensity: number?) -> (),
	clearAmbient: () -> (),
	setFog: (color: Color4Value, options: {
		mode: Fog3DMode?,
		start_distance: number?,
		end_distance: number?,
		start: number?,
		["end"]: number?,
		density: number?,
		height: number?,
		height_falloff: number?,
	}?) -> (),
	clearFog: () -> (),
	setAmbientOcclusion: (options: {
		radius: number?,
		intensity: number?,
		bias: number?,
		color: Color4Value?,
	}?) -> (),
	clearAmbientOcclusion: () -> (),
	clear: () -> (),
}

export type ScreenSpace = ComponentInstance & {
	__neolove_component: "ScreenSpace",
}

export type CoreModule = {
	ScreenSpace: ScreenSpace,
	Rect2D: Rect2D,
	Light2D: Light2D,
	LightOccluder2D: LightOccluder2D,
	EntityScaler: EntityScaler,
	Camera: Camera,
	Camera3D: Camera3D,
	Environment3D: Environment3D,
	Skybox3D: Skybox3D,
	ReflectionProbe3D: ReflectionProbe3D,
	Visibility3D: Visibility3D,
	RenderLayer3D: RenderLayer3D,
	Tag: Tag,
	Layer: Layer,
	Tag3D: Tag3D,
	Layer3D: Layer3D,
	LODGroup3D: LODGroup3D,
	MeshRenderer3D: MeshRenderer3D,
	Light3D: Light3D,
	ParticleSystem3D: ParticleSystem3D,
	Rigidbody3D: Rigidbody3D,
	Collider3D: Collider3D,
	Trigger3D: Trigger3D,
	Joint3D: Joint3D,
	CharacterController3D: CharacterController3D,
	Raycast3D: Raycast3D,
	Shape2D: Shape2D,
	ParticleSystem2D: ParticleSystem2D,
	AnimationController: AnimationController,
	SpatialSound2D: SpatialSound2D,
	AudioSource3D: AudioSource3D,
	AudioListener3D: AudioListener3D,
	MouseLook3D: MouseLook3D,
	TextBox: TextBox,
	TextLabel: TextLabel,
	RudimentaryTextLabel: RudimentaryTextLabel,
	TextInput: TextInput,
	Panel: Panel,
	Frame: Frame,
	Button: Button,
	Slider: Slider,
	Dropdown: Dropdown,
	ScrollList: ScrollList,
	Sprite2D: Sprite2D,
	SpriteSheet2D: SpriteSheet2D,
	Image2D: Image2D,
	Viewport2D: Viewport2D,
	NineSliceSprite2D: NineSliceSprite2D,
	["9SliceSprite2D"]: NineSliceSprite2D,
	TileTexture2D: TileTexture2D,
	Tilemap2D: Tilemap2D,
	Spritebox2D: Spritebox2D,
	Collider2D: Collider2D,
	Rigidbody2D: Rigidbody2D,
	Bolt2D: Bolt2D,
	LegacyBolt2D: LegacyBolt2D,
	Rope2D: Rope2D,
	String2D: Rope2D,
}

-- A seedable random-number generator. Create independent, reproducible streams
-- with `Rng.new(seed)` instead of sharing `math.random`'s hidden global state.
export type RngInstance = {
	-- Float in [0, 1).
	next: (self: RngInstance) -> number,
	-- number() -> [0,1); number(max) -> [0,max); number(min,max) -> [min,max).
	number: (self: RngInstance, min: number?, max: number?) -> number,
	float: (self: RngInstance, min: number?, max: number?) -> number,
	range: (self: RngInstance, min: number?, max: number?) -> number,
	-- Inclusive integer. integer(max) -> [1,max]; integer(min,max) -> [min,max].
	integer: (self: RngInstance, min: number, max: number?) -> number,
	int: (self: RngInstance, min: number, max: number?) -> number,
	-- True with probability p (default 0.5).
	boolean: (self: RngInstance, p: number?) -> boolean,
	bool: (self: RngInstance, p: number?) -> boolean,
	sign: (self: RngInstance) -> number,
	angle: (self: RngInstance) -> number,
	unit: (self: RngInstance) -> (number, number),
	pick: (self: RngInstance, list: { any }) -> any,
	shuffle: (self: RngInstance, list: { any }) -> { any },
	seed: (self: RngInstance, seed: number) -> (),
	clone: (self: RngInstance) -> RngInstance,
	Clone: (self: RngInstance) -> RngInstance,
}

export type RngModule = {
	new: (seed: number?) -> RngInstance,
	fromString: (text: string) -> RngInstance,
} & ((seed: number?) -> RngInstance)

declare function Color4(r: number, g: number, b: number, a: number?): Color4Value
declare function Vec3(x: number?, y: number?, z: number?): Vec3Value
declare Pose: PoseModule
declare function Inspector<T>(defaultValue: T, max: number?, fractional: boolean?): T
-- Inspector reference placeholders. The visual editor replaces these with a
-- selected scene entity/component when it generates the scene.
declare IEntity: Entity
declare IComponent: ComponentInstance
declare IImage: ImageHandle
declare IAudio: SoundHandle
declare IShader: ShaderHandle
declare IAnimation: AnimationClip
-- Register the current behaviour module in the editor's "Add Component" picker,
-- so it can be attached to entities like a core component. Call it at module
-- scope, e.g. `IComponentPicker(Behaviour)`.
declare function IComponentPicker(behaviour: any): ()
declare function die(reason: string?): ()
declare function softrequire(modulePathOrSource: string, allowedModules: { [string]: any } | { string }?): any

declare app: AppModule
declare input: InputModule
declare userInput: InputModule
declare assets: AssetsModule
declare audio: AudioModule
declare media: MediaModule
declare microphone: MicrophoneModule
declare fs: FsModule
declare saves: SavesModule
declare android: AndroidModule
declare mobile: MobileModule
declare http: HttpModule
declare commands: CommandsModule
declare command: CommandsModule
declare servers: ServersModule
declare discord: DiscordModule
declare shaders: ShadersModule
declare gpu: GpuModule
declare plugins: PluginsModule
declare packages: PackagesModule
declare editor: EditorModule
declare panel: PanelModule
declare ecs: EcsModule
declare prefabs: PrefabsModule
declare prefab: PrefabsModule
declare tweening: TweeningModule
declare tween: TweeningModule
declare timers: TimersModule
declare animation: AnimationModule
declare animations: AnimationModule
declare transform: TransformModule
declare transforms: TransformModule
declare core: CoreModule
declare lighting: LightingModule
declare physics2d: Physics2DModule
declare physics2D: Physics2DModule
declare physics3d: Physics3DModule
declare physics3D: Physics3DModule
declare postprocess: PostProcessModule
declare postProcess: PostProcessModule
declare environment3d: Environment3DModule
declare environment3D: Environment3DModule
declare skybox: Environment3DModule
declare Rng: RngModule
declare async: AsyncModule

declare mouse: Vec2
declare window: Vec2 & {
    -- Desktop logical screen coordinates. Returns false when movement is disabled/unsupported.
    setPosition: (x: number, y: number) -> boolean,
    getPosition: () -> (number?, number?),
    setDecorations: (enabled: boolean) -> (),
    setFullscreen: (enabled: boolean) -> (),
    isFullscreen: () -> boolean,
}

-- A* over axis-adjacent cells. Cell coordinates are zero-based; paths use world coordinates.
export type NavigationPoint = { x: number, y: number, z: number? }
export type NavigationGrid = {
    setBlocked: (self: NavigationGrid, cell: NavigationPoint, blocked: boolean) -> (),
    blockBox: (self: NavigationGrid, minimum: NavigationPoint, maximum: NavigationPoint, blocked: boolean) -> (),
    isWalkable: (self: NavigationGrid, position: NavigationPoint) -> boolean,
    revision: (self: NavigationGrid) -> number,
    findPath: (self: NavigationGrid, start: NavigationPoint, goal: NavigationPoint, maxVisited: number?) -> ({NavigationPoint}?, string),
}
export type NavigationGridOptions = {
    width: number, height: number, depth: number?, cellSize: number?,
    originX: number?, originY: number?, originZ: number?,
}
declare pathfinding: {
    newGrid2D: (options: NavigationGridOptions) -> NavigationGrid,
    newGrid3D: (options: NavigationGridOptions) -> NavigationGrid,
}

-- Native code (Rust, C, C++) compiled from the project's native/ folder.
-- See "Native code" in the docs. Works from every project language.
-- access = "data" loads a module that can only compute and return values:
-- its functions get copies of their arguments (tables, strings, numbers,
-- buffers) and cannot read or change the game. "engine" (the default) gives
-- full engine access.
export type NativeOptions = {
    access: ("data" | "engine")?,
}
export type NativeModule = {
    -- Functions registered with export (Rust), neo_export (C) or neo::export_fn (C++).
    [string]: any,
}
declare native: {
    -- True when the project has native/ sources or a packaged native library.
    available: boolean,
    -- The library's exported functions; with a name, a registered component module.
    require: (name: string?, options: NativeOptions?) -> NativeModule,
    -- Recompiles native/ (the running game keeps the library it loaded).
    rebuild: () -> (),
}
-- Loads a native component module by script path, e.g. "native/src/player.rs".
declare function requireNative(path: string, options: NativeOptions?): NativeModule
export type FormsEvent = "click" | "change" | "doubleclick" | "rightclick" | "mousedown" | "mousemove" | "mouseup" | "mouseenter" | "mouseleave" | "wheel" | "keydown" | "keyup" | "focus" | "blur" | "drop" | "resize" | "columnclick" | "edit" | "closing" | "close"
-- forms.event(): details of the event being handled. Fields that the event has
-- no value for are 0, "", false or empty.
export type FormsEventInfo = {
    event: string,
    control: string,
    -- The mouse, from the control's top left corner; the new size for resize.
    x: number,
    y: number,
    -- edit: the new text of the cell.
    text: string,
    -- edit and columnclick: the cell, from 0.
    row: number,
    column: number,
    -- keydown and keyup: like "S", "Enter" or "F5".
    key: string,
    -- Command on macOS counts as ctrl.
    ctrl: boolean,
    shift: boolean,
    alt: boolean,
    -- Notches the wheel turned; up is positive.
    wheel: number,
    -- drop: full paths.
    files: { string },
}
-- Pixel color: "#rgb", "#rrggbb", "#rrggbbaa", a name like "red", or {r, g, b, a} (0-255).
export type FormsColor = string | { r: number, g: number, b: number, a: number? }
-- forms.canvas(name): draw on a Canvas control. Call methods with ':'.
export type FormsCanvas = {
    name: string,
    clear: (self: FormsCanvas, color: FormsColor?) -> (),
    fillRect: (self: FormsCanvas, x: number, y: number, width: number, height: number, color: FormsColor?) -> (),
    strokeRect: (self: FormsCanvas, x: number, y: number, width: number, height: number, color: FormsColor?, lineWidth: number?) -> (),
    line: (self: FormsCanvas, x1: number, y1: number, x2: number, y2: number, color: FormsColor?, lineWidth: number?) -> (),
    -- points = {x1, y1, x2, y2, ...}
    polyline: (self: FormsCanvas, points: { number }, color: FormsColor?, lineWidth: number?) -> (),
    fillPolygon: (self: FormsCanvas, points: { number }, color: FormsColor?) -> (),
    fillCircle: (self: FormsCanvas, x: number, y: number, radius: number, color: FormsColor?) -> (),
    strokeCircle: (self: FormsCanvas, x: number, y: number, radius: number, color: FormsColor?, lineWidth: number?) -> (),
    text: (self: FormsCanvas, text: string, x: number, y: number, color: FormsColor?, size: number?) -> (),
    -- Draw a project image file, optionally scaled to width x height.
    image: (self: FormsCanvas, path: string, x: number, y: number, width: number?, height: number?) -> (),
    setPixel: (self: FormsCanvas, x: number, y: number, color: FormsColor) -> (),
    -- "#rrggbbaa"
    getPixel: (self: FormsCanvas, x: number, y: number) -> string,
    width: (self: FormsCanvas) -> number,
    height: (self: FormsCanvas) -> number,
    -- Save the drawing as a PNG (project-relative path).
    save: (self: FormsCanvas, path: string) -> (),
    -- Put the drawing on the clipboard.
    copy: (self: FormsCanvas) -> (),
    -- Draw the clipboard's picture; false when it holds none.
    paste: (self: FormsCanvas, x: number?, y: number?) -> boolean,
}
-- One entry of a menu. Entries with a name raise "click".
export type FormsMenuItem = {
    name: string?,
    -- "-" is a line; "&" marks the letter that Alt picks it with.
    text: string?,
    -- Like "Ctrl+Shift+S"; Ctrl is Command on macOS.
    shortcut: string?,
    checkable: boolean?,
    checked: boolean?,
    enabled: boolean?,
    items: { FormsMenuItem }?,
}
-- forms.setTray options. menu names a context menu of the main form.
export type FormsTray = {
    icon: string?,
    tooltip: string?,
    menu: string?,
}
-- How a program started with forms.run ended.
export type FormsRunResult = {
    ok: boolean,
    code: number,
    output: string,
    errors: string,
}
-- forms.create spec. kind: label, button, textbox, textarea, checkbox, radiobutton,
-- combobox, listbox, progressbar, slider, numberbox, groupbox, image, canvas, panel,
-- scrollbox, filepicker, tabs, split, table, tree, datepicker, timepicker, link,
-- separator, colorbutton, toggle.
export type FormsControlSpec = {
    kind: string,
    name: string?,
    -- Dialog form to add to (default "main").
    form: string?,
    -- Panel, group box or scroll box to put it in; x/y are then relative to it.
    parent: string?,
    x: number?, y: number?, width: number?, height: number?,
    text: string?, items: { string }?, value: number?, min: number?, max: number?,
    selectedIndex: number?, checked: boolean?, enabled: boolean?, visible: boolean?,
    border: boolean?, group: string?, image: string?,
    -- "contain" | "cover" | "stretch" | "center"
    fit: string?,
    -- File pickers: "open" | "save" | "folder", and the file types offered,
    -- like "Images: png jpg | All files: *".
    mode: string?,
    filter: string?,
    -- Edges it keeps its distance to: "left top", "all", "none", ...
    anchor: string?,
    -- "none" | "top" | "bottom" | "left" | "right" | "fill"
    dock: string?,
    -- Containers: space around docked controls.
    padding: number?,
    -- Inside tabs and split panes: which page or pane, from 0.
    page: number?,
    tooltip: string?, font: string?, fontSize: number?,
    bold: boolean?, italic: boolean?, underline: boolean?,
    -- "#rrggbb"; empty for the system's.
    color: string?, background: string?,
    -- "default" | "left" | "center" | "right"
    align: string?,
    -- "default" | "hand" | "text" | "cross" | "wait" | "move" | "horizontal" | "vertical" | "no"
    cursor: string?,
    placeholder: string?, password: boolean?, readOnly: boolean?, maxLength: number?, noWrap: boolean?,
    multi: boolean?, editable: boolean?, sortable: boolean?, vertical: boolean?, indeterminate: boolean?,
    step: number?, decimals: number?,
    url: string?,
    -- Tables: "Title", "Title:width" or "Title:width:right", and the cells.
    columns: { string }?,
    rows: { { string } }?,
    tabIndex: number?,
    contextMenu: string?,
}
-- Options for forms.openFile/openFiles/saveFile/pickFolder. filters is a
-- list like { {"Images", "png", "jpg"}, {"All files", "*"} }; folder may be
-- relative to the project; name is the suggested file name (saveFile).
export type FormsFileOptions = {
    title: string?,
    folder: string?,
    name: string?,
    filters: { { string } }?,
}
export type FormsModule = {
    -- Host OS: "windows", "macos" or "linux". Native projects only.
    platform: string,
    -- True when the form uses Unify UI (one look on every OS).
    unified: boolean,
    -- Run callback(controlName) when the user clicks or changes a control.
    -- Image/Canvas events (click, mousedown, mousemove, mouseup) also pass the
    -- mouse position: callback(name, x, y). forms.on("dialog", "close", fn)
    -- runs when the user closes a dialog window.
    -- Controls on dialog forms are named "form.control". Menu items raise
    -- "click" by their names; "tray" is the icon of forms.setTray.
    on: (control: string, event: FormsEvent, callback: (control: string, x: number, y: number) -> ()) -> (),
    -- Properties: text, checked, value, min, max, selectedIndex (0-based, -1 = none),
    -- selectedItem, items, enabled, visible, x, y, width, height, image, fit,
    -- group, and everything forms.create takes; selectedIndexes, selectedPath
    -- (trees), focused; parent and kind (read only). Hiding or disabling a
    -- container hides or disables everything in it. Forms have title, x, y,
    -- width, height, minWidth, minHeight, maxWidth, maxHeight, state, visible,
    -- topmost, resizable, icon, status, padding; menu items have text, enabled,
    -- checked, items.
    get: (control: string, property: string) -> any,
    set: (control: string, property: string, value: any) -> (),
    -- Names of the controls on a form (default "main").
    controls: (form: string?) -> { string },
    -- Add a control at runtime; returns its name.
    create: (spec: FormsControlSpec) -> string,
    -- Remove a control (and everything inside a panel, group box or scroll box).
    -- Scroll boxes also have "scrollX"/"scrollY" (forms.get/forms.set).
    destroy: (control: string) -> (),
    exists: (control: string) -> boolean,
    canvas: (control: string) -> FormsCanvas,
    -- Names of every form: "main" first, then dialogs.
    forms: () -> { string },
    -- Show a dialog form; modal defaults to the form's own setting.
    open: (form: string, modal: boolean?) -> (),
    -- Hide a dialog ("main" ends the app).
    close: (form: string) -> (),
    isOpen: (form: string) -> boolean,
    -- Click a button, check box or radio button as the user would.
    click: (control: string) -> (),
    -- Details of the event being handled; nil outside handlers.
    event: () -> FormsEventInfo?,
    -- Keep the control from acting on the event (keydown, wheel, rightclick,
    -- edit), or the window from closing (closing).
    cancelEvent: () -> (),
    -- Give a control the keyboard, and the name of the one that has it.
    focus: (control: string) -> (),
    focused: () -> string?,
    -- Rows and columns count from 0. Without an index, rows and items go last.
    -- Both return where the new one is.
    addRow: (table: string, cells: { string }, index: number?) -> number,
    removeRow: (table: string, index: number) -> (),
    getCell: (table: string, row: number, column: number) -> string,
    setCell: (table: string, row: number, column: number, text: string) -> (),
    sort: (table: string, column: number, descending: boolean?) -> (),
    addItem: (control: string, text: string, index: number?) -> number,
    removeItem: (control: string, index: number) -> (),
    -- Replace a form's menu bar.
    setMenu: (menu: { FormsMenuItem }, form: string?) -> (),
    -- Show one of a form's context menus at the mouse.
    popup: (menu: string, form: string?) -> (),
    getClipboard: () -> string,
    setClipboard: (text: string) -> (),
    -- Open a web address, or a file or folder in the app it belongs to.
    openUrl: (target: string) -> (),
    -- A notification of the OS.
    notify: (text: string, title: string?) -> (),
    -- An icon by the clock (macOS: in the menu bar); nil removes it.
    setTray: (tray: FormsTray?) -> (),
    -- Run a program without waiting. callback gets its result once it ends.
    run: (program: string, arguments: { string }?, callback: ((result: FormsRunResult) -> ())?) -> number,
    stopRun: (run: number) -> (),
    -- What the app was started with, such as files to open.
    arguments: () -> { string },
    -- The OS's choice: "light" or "dark".
    theme: () -> string,
    messageBox: (text: string, title: string?) -> (),
    -- Native OS dialogs. Each blocks until the user answers and returns nil
    -- (or an empty list / false) when they cancel. Paths are absolute.
    openFile: (options: FormsFileOptions?) -> string?,
    openFiles: (options: FormsFileOptions?) -> { string },
    saveFile: (options: FormsFileOptions?) -> string?,
    pickFolder: (options: FormsFileOptions?) -> string?,
    -- Yes/No question: true for Yes.
    confirm: (text: string, title: string?) -> boolean,
    -- The OS color picker: "#rrggbb", or nil when cancelled.
    pickColor: (initial: FormsColor?, title: string?) -> string?,
    setTitle: (title: string, form: string?) -> (),
    -- Repeating / one-shot timers; both return an id for cancel.
    every: (seconds: number, callback: () -> ()) -> number,
    after: (seconds: number, callback: () -> ()) -> number,
    cancel: (timer: number) -> (),
    -- Close the window and end the app.
    quit: () -> (),
}
-- Native app forms (projects with kind = "native"): OS-native controls.
declare forms: FormsModule

-- What a plugin's window shows. The parts go below each other, in the order of the calls.
-- Fields return their new value, and buttons whether they were clicked.
export type PanelModule = {
	-- Options: `size` (`small`, `normal`, `large`, `title`), `color`, `lines`, `width`.
	text: (text: any, options: { [string]: any }?) -> (),
	-- Options: `icon`, `primary`, `compact`, `active`, `disabled` (`true`, or why), `tooltip`, `width`, `id`.
	button: (label: string, options: { [string]: any }?) -> boolean,
	-- A line of text. Options of all fields: `hint`, `tooltip`, `width`, `id`.
	input: (label: string, value: string, options: { [string]: any }?) -> string,
	-- A line of text that counts once Enter is pressed.
	search: (label: string, value: string, options: { [string]: any }?) -> string,
	-- Options: `min`, `max`, `step`.
	number: (label: string, value: number, options: { [string]: any }?) -> number,
	-- Options: `min`, `max`, `step`.
	slider: (label: string, value: number, options: { [string]: any }?) -> number,
	checkbox: (label: string, value: boolean, options: { [string]: any }?) -> boolean,
	-- `choices` are texts, or tables with `id`, `name` and `icon`. Returns the id of the chosen one.
	dropdown: (label: string, value: any, choices: { any }, options: { [string]: any }?) -> any,
	-- Like `dropdown`, with all choices next to each other. Options: `vertical`, `compact`, `width`.
	tabs: (name: string, value: any, choices: { any }, options: { [string]: any }?) -> any,
	-- Tiles with pictures. Items have `id`, `name`, `image`, `icon`, `badge`, `badgeColor`, `check`, `progress` and `tooltip`.
	-- Returns the id of the item that was clicked. Options: `selected`, `size`, `height`, `more`.
	grid: (name: string, items: { any }, options: { [string]: any }?) -> any,
	-- Like `grid`, with a line for each item.
	list: (name: string, items: { any }, options: { [string]: any }?) -> any,
	-- Whether the person scrolled to the end of a grid with the option `more`.
	wantsMore: (name: string) -> boolean,
	-- A picture from the internet or the project. Options: `width`, `height`, `icon`.
	image: (source: string, options: { [string]: any }?) -> (),
	-- A short text with a dot. Options: `color`.
	badge: (text: string, options: { [string]: any }?) -> (),
	-- Opens a web page. Options: `icon`, `tooltip`.
	link: (label: string, address: string, options: { [string]: any }?) -> (),
	-- A button that plays a sound from the internet or the project.
	listen: (source: string, options: { [string]: any }?) -> (),
	-- A bar, from 0 to 1. Without a number it moves. Options: `text`, `color`.
	progress: (part: number?, options: { [string]: any }?) -> (),
	-- Says something in the middle of an empty window.
	notice: (title: string, text: string?, icon: string?) -> (),
	separator: () -> (),
	space: (size: number?) -> (),
	-- Puts what `content` draws next to each other. Options of all groups: `width`, `height`, `gap`.
	row: (content: () -> (), options: { [string]: any }?) -> (),
	-- Below each other, inside a row.
	column: (content: () -> (), options: { [string]: any }?) -> (),
	-- With a background of its own.
	box: (content: () -> (), options: { [string]: any }?) -> (),
	-- Scrolls when there is too much in it.
	scroll: (content: () -> (), options: { [string]: any }?) -> (),
	-- With a title that folds it. Options: `open`.
	section: (title: string, content: () -> (), options: { [string]: any }?) -> (),
	-- Changes the window's title.
	title: (title: string) -> (),
	width: () -> number,
	height: () -> number,
	-- Draws again after so many seconds, also if nothing happens.
	refresh: (seconds: number) -> (),
}
