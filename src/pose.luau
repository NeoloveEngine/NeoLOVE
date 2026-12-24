-- `Vec3` and `Pose`: places, directions and rotations without trigonometry.
-- Runs with the table of globals to fill in, and gives back a function that
-- finishes a new entity.
local globals = ...
local sqrt, sin, cos, atan2, acos, rad, deg = math.sqrt, math.sin, math.cos, math.atan2, math.acos, math.rad, math.deg
local abs, round, huge = math.abs, math.round, math.huge
local setmetatable, getmetatable, rawget, type, freeze = setmetatable, getmetatable, rawget, type, table.freeze
local lower, upper, sub, format = string.lower, string.upper, string.sub, string.format

-- Languages other than Luau pass the object itself to the methods named here.
local function bound(methods)
	local names = {}
	for name in methods do
		names[name] = true
		names[upper(sub(name, 1, 1)) .. sub(name, 2)] = true
	end
	return names
end

-- `value.lookVector` and `value.LookVector` are the same.
local function indexer(methods, computed)
	local names = bound(methods)
	return function(self, key)
		local method = methods[key]
		if method then
			return method
		end
		local get = computed[key]
		if get then
			return get(self)
		end
		if key == "__neolove_bound_methods" then
			return names
		end
		if type(key) ~= "string" then
			return nil
		end
		local first = sub(key, 1, 1)
		local small = lower(first)
		if small == first then
			return nil
		end
		key = small .. sub(key, 2)
		get = computed[key]
		if get then
			return get(self)
		end
		return methods[key] or rawget(self, key)
	end
end

-- Vectors ---------------------------------------------------------------------

local VecMeta, Vec = {}, {}

local function vec(x, y, z)
	return setmetatable({ x = x, y = y, z = z }, VecMeta)
end

local function finite(value)
	return type(value) == "number" and value == value and abs(value) < huge
end

-- Any table with x, y and z will do, and an entity stands for its place.
local worldOf
local function read(value, what)
	if type(value) == "table" then
		if rawget(value, "components") and rawget(value, "position_z") then
			local x, y, z = worldOf(value)
			return x, y, z
		end
		local x, y, z = value.x, value.y, value.z
		if finite(x) and finite(y) and finite(z) then
			return x, y, z
		end
	end
	error(`{what} must be a Vec3 with finite numbers`, 3)
end

local function unit(x, y, z)
	-- The largest part first, so that neither tiny nor huge vectors are lost.
	local most = abs(x)
	if abs(y) > most then most = abs(y) end
	if abs(z) > most then most = abs(z) end
	if most == 0 then
		return 0, 0, 0
	end
	x, y, z = x / most, y / most, z / most
	local length = sqrt(x * x + y * y + z * z)
	return x / length, y / length, z / length
end

local function cross(ax, ay, az, bx, by, bz)
	return ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx
end

function Vec.add(self, other)
	local x, y, z = read(other, "the vector to add")
	return vec(self.x + x, self.y + y, self.z + z)
end
function Vec.sub(self, other)
	local x, y, z = read(other, "the vector to subtract")
	return vec(self.x - x, self.y - y, self.z - z)
end
function Vec.mul(self, by)
	if type(by) == "number" then
		return vec(self.x * by, self.y * by, self.z * by)
	end
	local x, y, z = read(by, "the factor")
	return vec(self.x * x, self.y * y, self.z * z)
end
function Vec.div(self, by)
	return self / by
end
function Vec.dot(self, other)
	local x, y, z = read(other, "the other vector")
	return self.x * x + self.y * y + self.z * z
end
function Vec.cross(self, other)
	return vec(cross(self.x, self.y, self.z, read(other, "the other vector")))
end
function Vec.lerp(self, goal, alpha)
	local x, y, z = read(goal, "the goal")
	return vec(self.x + (x - self.x) * alpha, self.y + (y - self.y) * alpha, self.z + (z - self.z) * alpha)
end
function Vec.distanceTo(self, other)
	local x, y, z = read(other, "the other vector")
	return sqrt((self.x - x) ^ 2 + (self.y - y) ^ 2 + (self.z - z) ^ 2)
end
function Vec.angleTo(self, other)
	local ax, ay, az = unit(self.x, self.y, self.z)
	local bx, by, bz = unit(read(other, "the other vector"))
	local cx, cy, cz = cross(ax, ay, az, bx, by, bz)
	return deg(atan2(sqrt(cx * cx + cy * cy + cz * cz), ax * bx + ay * by + az * bz))
end

VecMeta.__index = indexer(Vec, {
	magnitude = function(self)
		return sqrt(self.x * self.x + self.y * self.y + self.z * self.z)
	end,
	unit = function(self)
		return vec(unit(self.x, self.y, self.z))
	end,
})
function VecMeta.__add(a, b)
	local ax, ay, az = read(a, "the left side of +")
	local bx, by, bz = read(b, "the right side of +")
	return vec(ax + bx, ay + by, az + bz)
end
function VecMeta.__sub(a, b)
	local ax, ay, az = read(a, "the left side of -")
	local bx, by, bz = read(b, "the right side of -")
	return vec(ax - bx, ay - by, az - bz)
end
function VecMeta.__mul(a, b)
	if type(a) == "number" then
		a, b = b, a
	end
	if type(b) == "number" then
		return vec(a.x * b, a.y * b, a.z * b)
	end
	local ax, ay, az = read(a, "the left side of *")
	local bx, by, bz = read(b, "the right side of *")
	return vec(ax * bx, ay * by, az * bz)
end
function VecMeta.__div(a, b)
	if type(b) == "number" and type(a) == "table" then
		return vec(a.x / b, a.y / b, a.z / b)
	end
	error("a Vec3 can only be divided by a number", 2)
end
function VecMeta.__unm(a)
	return vec(-a.x, -a.y, -a.z)
end
function VecMeta.__eq(a, b)
	return a.x == b.x and a.y == b.y and a.z == b.z
end
function VecMeta.__tostring(a)
	return format("%g, %g, %g", a.x, a.y, a.z)
end

globals.Vec3 = function(x, y, z)
	return vec(x or 0, y or 0, z or 0)
end

-- Rotations -------------------------------------------------------------------
-- Nine numbers, row by row. The columns are where X, Y and Z point.

-- Of degrees, and exact for quarter turns, so that a look vector there has true zeros.
local function sinCos(degrees)
	if degrees % 90 == 0 then
		local quarter = degrees / 90 % 4
		return if quarter == 1 then 1 elseif quarter == 3 then -1 else 0,
			if quarter == 0 then 1 elseif quarter == 2 then -1 else 0
	end
	local angle = rad(degrees)
	return sin(angle), cos(angle)
end

-- The same order as an entity: around X first, then Y, then Z.
local function fromDegrees(x, y, z)
	local sx, cx = sinCos(x)
	local sy, cy = sinCos(y)
	local sz, cz = sinCos(z)
	return cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx,
		sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx,
		-sy, cy * sx, cy * cx
end

local function multiply(a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r)
	return a * j + b * m + c * p, a * k + b * n + c * q, a * l + b * o + c * r,
		d * j + e * m + f * p, d * k + e * n + f * q, d * l + e * o + f * r,
		g * j + h * m + i * p, g * k + h * n + i * q, g * l + h * o + i * r
end

-- The angles of a rotation. Of all that mean the same, those nearest to the given ones.
local function toDegrees(a, b, c, d, e, f, g, h, i, nearX, nearY, nearZ)
	local level = sqrt(h * h + i * i)
	local y = atan2(-g, level)
	local x, z
	if level > 1e-6 then
		x, z = atan2(h, i), atan2(d, a)
	else
		-- X and Z turn around the same axis. Keep X.
		x = rad(nearX)
		z = if g < 0 then x - atan2(b, e) else atan2(-b, e) - x
	end
	x, y, z = deg(x), deg(y), deg(z)
	local function near(value, goal)
		return value + round((goal - value) / 360) * 360
	end
	local x1, y1, z1 = near(x, nearX), near(y, nearY), near(z, nearZ)
	local x2, y2, z2 = near(x + 180, nearX), near(180 - y, nearY), near(z + 180, nearZ)
	if abs(x2 - nearX) + abs(y2 - nearY) + abs(z2 - nearZ) + 1e-9 < abs(x1 - nearX) + abs(y1 - nearY) + abs(z1 - nearZ) then
		return x2, y2, z2
	end
	return x1, y1, z1
end

-- Forward is -Z. Straight up or down, `up` can't decide and another axis does.
local function facing(x, y, z, ux, uy, uz)
	local bx, by, bz = unit(-x, -y, -z)
	ux, uy, uz = unit(ux, uy, uz)
	local rx, ry, rz = cross(ux, uy, uz, bx, by, bz)
	if rx * rx + ry * ry + rz * rz < 1e-12 then
		rx, ry, rz = cross(0, 0, if by > 0 then -1 else 1, bx, by, bz)
		if rx * rx + ry * ry + rz * rz < 1e-12 then
			rx, ry, rz = cross(1, 0, 0, bx, by, bz)
		end
	end
	rx, ry, rz = unit(rx, ry, rz)
	local tx, ty, tz = cross(bx, by, bz, rx, ry, rz)
	return rx, tx, bx, ry, ty, by, rz, tz, bz
end

local function around(x, y, z, angle)
	local s, c = sin(angle), cos(angle)
	local t = 1 - c
	return t * x * x + c, t * x * y - s * z, t * x * z + s * y,
		t * x * y + s * z, t * y * y + c, t * y * z - s * x,
		t * x * z - s * y, t * y * z + s * x, t * z * z + c
end

-- The axis and angle of a rotation.
local function turnOf(a, b, c, d, e, f, g, h, i)
	local x, y, z = h - f, c - g, d - b
	local double = sqrt(x * x + y * y + z * z)
	local angle = atan2(double, a + e + i - 1)
	if double > 1e-7 then
		return x / double, y / double, z / double, angle
	elseif angle < 1 then
		return 0, 1, 0, 0
	end
	-- Half a turn: the axis is in what the diagonal and its neighbours share.
	if a >= e and a >= i then
		x, y, z = unit(a + 1, b, c)
	elseif e >= i then
		x, y, z = unit(b, e + 1, f)
	else
		x, y, z = unit(c, f, i + 1)
	end
	return x, y, z, angle
end

-- Poses -----------------------------------------------------------------------

local PoseMeta, Pose = {}, {}

local function pose(x, y, z, a, b, c, d, e, f, g, h, i)
	return freeze(setmetatable({
		x = x, y = y, z = z,
		__a = a, __b = b, __c = c,
		__d = d, __e = e, __f = f,
		__g = g, __h = h, __i = i,
	}, PoseMeta))
end

local function matrix(self)
	return self.__a, self.__b, self.__c, self.__d, self.__e, self.__f, self.__g, self.__h, self.__i
end

local function check(value, what)
	if type(value) ~= "table" or getmetatable(value) ~= PoseMeta then
		error(`{what} must be a Pose`, 3)
	end
	return value
end

local function toWorld(self, x, y, z)
	return self.__a * x + self.__b * y + self.__c * z,
		self.__d * x + self.__e * y + self.__f * z,
		self.__g * x + self.__h * y + self.__i * z
end

local function toLocal(self, x, y, z)
	return self.__a * x + self.__d * y + self.__g * z,
		self.__b * x + self.__e * y + self.__h * z,
		self.__c * x + self.__f * y + self.__i * z
end

local function compose(self, other)
	local x, y, z = toWorld(self, other.x, other.y, other.z)
	return pose(self.x + x, self.y + y, self.z + z,
		multiply(self.__a, self.__b, self.__c, self.__d, self.__e, self.__f, self.__g, self.__h, self.__i, matrix(other)))
end

function Pose.mul(self, other)
	return self * other
end
function Pose.add(self, movement)
	return self + movement
end
function Pose.sub(self, movement)
	return self - movement
end
function Pose.inverse(self)
	local x, y, z = toLocal(self, -self.x, -self.y, -self.z)
	return pose(x, y, z, self.__a, self.__d, self.__g, self.__b, self.__e, self.__h, self.__c, self.__f, self.__i)
end
function Pose.toLocal(self, other)
	return compose(Pose.inverse(self), check(other, "the other pose"))
end
function Pose.pointToWorld(self, point)
	local x, y, z = toWorld(self, read(point, "the point"))
	return vec(self.x + x, self.y + y, self.z + z)
end
function Pose.pointToLocal(self, point)
	local x, y, z = read(point, "the point")
	return vec(toLocal(self, x - self.x, y - self.y, z - self.z))
end
function Pose.directionToWorld(self, direction)
	return vec(toWorld(self, read(direction, "the direction")))
end
function Pose.directionToLocal(self, direction)
	return vec(toLocal(self, read(direction, "the direction")))
end
function Pose.offset(self, x, y, z)
	x, y, z = toWorld(self, x or 0, y or 0, z or 0)
	return pose(self.x + x, self.y + y, self.z + z, matrix(self))
end
function Pose.turn(self, x, y, z)
	return pose(self.x, self.y, self.z,
		multiply(self.__a, self.__b, self.__c, self.__d, self.__e, self.__f, self.__g, self.__h, self.__i, fromDegrees(x or 0, y or 0, z or 0)))
end
function Pose.moveTo(self, position)
	local x, y, z = read(position, "the position")
	return pose(x, y, z, matrix(self))
end
function Pose.moveBy(self, movement)
	local x, y, z = read(movement, "the movement")
	return pose(self.x + x, self.y + y, self.z + z, matrix(self))
end
function Pose.face(self, target, up)
	local x, y, z = read(target, "the target")
	x, y, z = x - self.x, y - self.y, z - self.z
	if x == 0 and y == 0 and z == 0 then
		return self
	end
	local ux, uy, uz = 0, 1, 0
	if up ~= nil then
		ux, uy, uz = read(up, "up")
	end
	return pose(self.x, self.y, self.z, facing(x, y, z, ux, uy, uz))
end
function Pose.lerp(self, goal, alpha)
	check(goal, "the goal")
	-- What is left to turn, seen from here.
	local a, b, c, d, e, f, g, h, i = matrix(self)
	local x, y, z, angle = turnOf(multiply(a, d, g, b, e, h, c, f, i, matrix(goal)))
	return pose(self.x + (goal.x - self.x) * alpha, self.y + (goal.y - self.y) * alpha, self.z + (goal.z - self.z) * alpha,
		multiply(a, b, c, d, e, f, g, h, i, around(x, y, z, angle * alpha)))
end
function Pose.angleTo(self, other)
	check(other, "the other pose")
	local a, b, c, d, e, f, g, h, i = matrix(self)
	local _, _, _, angle = turnOf(multiply(a, d, g, b, e, h, c, f, i, matrix(other)))
	return deg(angle)
end

PoseMeta.__index = indexer(Pose, {
	position = function(self)
		return vec(self.x, self.y, self.z)
	end,
	rotation = function(self)
		local a, b, c, d, e, f, g, h, i = matrix(self)
		return vec(toDegrees(a, b, c, d, e, f, g, h, i, 0, 0, 0))
	end,
	lookVector = function(self)
		-- Not `-0`.
		return vec(0 - self.__c, 0 - self.__f, 0 - self.__i)
	end,
	rightVector = function(self)
		return vec(self.__a, self.__d, self.__g)
	end,
	upVector = function(self)
		return vec(self.__b, self.__e, self.__h)
	end,
})
function PoseMeta.__mul(a, b)
	check(a, "the left side of *")
	if type(b) == "table" and getmetatable(b) == PoseMeta then
		return compose(a, b)
	end
	local x, y, z = toWorld(a, read(b, "the right side of *"))
	return vec(a.x + x, a.y + y, a.z + z)
end
function PoseMeta.__add(a, b)
	return Pose.moveBy(check(a, "the left side of +"), b)
end
function PoseMeta.__sub(a, b)
	check(a, "the left side of -")
	local x, y, z = read(b, "the right side of -")
	return pose(a.x - x, a.y - y, a.z - z, matrix(a))
end
function PoseMeta.__eq(a, b)
	if a.x ~= b.x or a.y ~= b.y or a.z ~= b.z then
		return false
	end
	for _, key in { "__a", "__b", "__c", "__d", "__e", "__f", "__g", "__h", "__i" } do
		if a[key] ~= b[key] then
			return false
		end
	end
	return true
end
function PoseMeta.__tostring(self)
	local turn = self.rotation
	return format("Pose(%g, %g, %g, turned %g, %g, %g)", self.x, self.y, self.z, turn.x, turn.y, turn.z)
end

local module = {}
module.identity = pose(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)

function module.new(x, y, z)
	if type(x) == "table" then
		x, y, z = read(x, "the position")
	end
	return pose(x or 0, y or 0, z or 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
end
function module.at(position, rotation)
	local x, y, z = read(position, "the position")
	if rotation == nil then
		return module.new(x, y, z)
	end
	return pose(x, y, z, fromDegrees(read(rotation, "the rotation")))
end
function module.fromRotation(x, y, z)
	return pose(0, 0, 0, fromDegrees(x or 0, y or 0, z or 0))
end
function module.fromAxisAngle(axis, degrees)
	local x, y, z = unit(read(axis, "the axis"))
	if x == 0 and y == 0 and z == 0 then
		error("the axis must point somewhere", 2)
	end
	return pose(0, 0, 0, around(x, y, z, rad(degrees)))
end
function module.lookAt(from, target, up)
	return Pose.face(module.at(from), target, up)
end
function module.lookAlong(from, direction, up)
	local x, y, z = read(from, "the position")
	local dx, dy, dz = read(direction, "the direction")
	-- Not by way of a target, where a large position would round the direction.
	return Pose.moveTo(Pose.face(module.identity, vec(dx, dy, dz), up), vec(x, y, z))
end
globals.Pose = module

-- Entities --------------------------------------------------------------------

local function field(entity, name, default)
	local value = entity[name]
	return if finite(value) then value else default
end

local function localTransform(entity)
	return field(entity, "x", 0), field(entity, "y", 0), field(entity, "position_z", 0),
		fromDegrees(field(entity, "rotation_x", 0), field(entity, "rotation_y", 0), field(entity, "rotation_z", 0))
end

function worldOf(entity)
	local x, y, z, a, b, c, d, e, f, g, h, i = localTransform(entity)
	local parent = entity.parent
	while parent do
		local px, py, pz, A, B, C, D, E, F, G, H, I = localTransform(parent)
		x, y, z = x * field(parent, "scale_x", 1), y * field(parent, "scale_y", 1), z * field(parent, "scale_z", 1)
		x, y, z = px + A * x + B * y + C * z, py + D * x + E * y + F * z, pz + G * x + H * y + I * z
		a, b, c, d, e, f, g, h, i = multiply(A, B, C, D, E, F, G, H, I, a, b, c, d, e, f, g, h, i)
		parent = parent.parent
	end
	return x, y, z, a, b, c, d, e, f, g, h, i
end

local function writeLocal(entity, x, y, z, a, b, c, d, e, f, g, h, i)
	entity.x, entity.y, entity.position_z = x, y, z
	entity.rotation_x, entity.rotation_y, entity.rotation_z = toDegrees(a, b, c, d, e, f, g, h, i,
		field(entity, "rotation_x", 0), field(entity, "rotation_y", 0), field(entity, "rotation_z", 0))
end

-- From the world into a parent: undo its parents first, then itself.
local function into(parent, x, y, z, a, b, c, d, e, f, g, h, i)
	if parent.parent then
		x, y, z, a, b, c, d, e, f, g, h, i = into(parent.parent, x, y, z, a, b, c, d, e, f, g, h, i)
	end
	local px, py, pz, A, B, C, D, E, F, G, H, I = localTransform(parent)
	x, y, z = x - px, y - py, z - pz
	x, y, z = A * x + D * y + G * z, B * x + E * y + H * z, C * x + F * y + I * z
	local sx, sy, sz = field(parent, "scale_x", 1), field(parent, "scale_y", 1), field(parent, "scale_z", 1)
	-- Something flattened has no way back.
	x = if sx == 0 then 0 else x / sx
	y = if sy == 0 then 0 else y / sy
	z = if sz == 0 then 0 else z / sz
	return x, y, z, multiply(A, D, G, B, E, H, C, F, I, a, b, c, d, e, f, g, h, i)
end

local function writeWorld(entity, x, y, z, a, b, c, d, e, f, g, h, i)
	if entity.parent then
		x, y, z, a, b, c, d, e, f, g, h, i = into(entity.parent, x, y, z, a, b, c, d, e, f, g, h, i)
	end
	writeLocal(entity, x, y, z, a, b, c, d, e, f, g, h, i)
end

local methods = {}
function methods.getPose(entity)
	return pose(worldOf(entity))
end
function methods.setPose(entity, value)
	check(value, "the pose")
	writeWorld(entity, value.x, value.y, value.z, matrix(value))
end
function methods.getLocalPose(entity)
	return pose(localTransform(entity))
end
function methods.setLocalPose(entity, value)
	check(value, "the pose")
	writeLocal(entity, value.x, value.y, value.z, matrix(value))
end
function methods.lookAt(entity, target, up)
	methods.setPose(entity, Pose.face(methods.getPose(entity), target, up))
end
function methods.getLookVector(entity)
	local _, _, _, _, _, c, _, _, f, _, _, i = worldOf(entity)
	return vec(0 - c, 0 - f, 0 - i)
end
function methods.getRightVector(entity)
	local _, _, _, a, _, _, d, _, _, g = worldOf(entity)
	return vec(a, d, g)
end
function methods.getUpVector(entity)
	local _, _, _, _, b, _, _, e, _, _, h = worldOf(entity)
	return vec(b, e, h)
end
local entityMethods = {}
for name, method in methods do
	entityMethods[name] = method
	entityMethods[upper(sub(name, 1, 1)) .. sub(name, 2)] = method
end

-- Adds the methods above, and lists all that the entity has for other languages.
return function(entity)
	for name, method in entityMethods do
		entity[name] = method
	end
	local names = {}
	for name, value in entity do
		if type(value) == "function" then
			names[name] = true
		end
	end
	entity.__neolove_bound_methods = names
end
