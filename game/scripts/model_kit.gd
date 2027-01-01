class_name ModelKit
extends RefCounted
## Builds placeholder models from primitive shapes.
##
## Each model is one ArrayMesh surface, so a whole unit draws with one
## material and one MultiMesh. CUSTOM1 holds the albedo color per vertex
## (not COLOR: the Compatibility renderer multiplies COLOR by the MultiMesh
## instance color, which units do not upload). CUSTOM0 holds a smooth normal
## per vertex, which the outline pass extrudes along so hard-edged boxes still
## get a closed outline.

static var _toon: ShaderMaterial
static var _toon_unit: ShaderMaterial
static var _toon_miner: ShaderMaterial


## Material for static objects (MeshInstance3D).
static func toon_material() -> ShaderMaterial:
	if _toon == null:
		_toon = _make("res://shaders/toon.gdshader", "res://shaders/outline.gdshader")
	return _toon


## The same in another miner's color.
static func miner_material() -> ShaderMaterial:
	if _toon_miner == null:
		_toon_miner = _make("res://shaders/toon.gdshader", "res://shaders/outline.gdshader")
		_toon_miner.set_shader_parameter("other_miner", 1.0)
	return _toon_miner


## Material for MultiMesh units, interpolated between game ticks.
static func unit_material() -> ShaderMaterial:
	if _toon_unit == null:
		_toon_unit = _make("res://shaders/toon_unit.gdshader", "res://shaders/outline_unit.gdshader")
	return _toon_unit


## The outline pass is kept off: the models are lit and shaded instead of
## outlined (see the design doc, "Visual language").
static func _make(body: String, _outline: String) -> ShaderMaterial:
	var m := ShaderMaterial.new()
	m.shader = load(body)
	return m


## Surface by palette color: [metallic, roughness]; roughness above 1 marks
## an emissive part glowing at (roughness - 1) times its color.
static func surface_of(c: Color) -> Vector2:
	const P := preload("res://scripts/palette.gd")
	match c:
		P.GUNMETAL, P.GUNMETAL_DARK:
			return Vector2(0.4, 0.45)
		P.OLIVE, P.OLIVE_DARK:
			return Vector2(0.15, 0.58)
		P.CONCRETE, P.ROCK:
			return Vector2(0.0, 0.92)
		P.HAZARD:
			return Vector2(0.1, 0.5)
		P.ACCENT:
			return Vector2(0.0, 1.6)
		P.GLASS:
			return Vector2(0.0, 0.08)
		P.LAMP:
			return Vector2(0.0, 4.0)
		P.HIVE_GLOW:
			return Vector2(0.0, 2.5)
		P.CRYSTAL:
			return Vector2(0.0, 1.5)
		P.HIVE_CHITIN, P.HIVE_DARK:
			return Vector2(0.0, 0.32)
		P.HELMET:
			return Vector2(0.0, 0.3)
		P.AMMO, P.ORE:
			return Vector2(0.2, 0.5)
	return Vector2(0.1, 0.65)


## A part: a primitive mesh placed by `xform`, in one flat color.
static func part(mesh: PrimitiveMesh, xform: Transform3D, color: Color) -> Dictionary:
	return {"mesh": mesh, "xform": xform, "color": color}


static func _xf(pos: Vector3, rot_deg: Vector3, scl: Vector3) -> Transform3D:
	var b := Basis.from_euler(rot_deg * (PI / 180.0)).scaled(scl)
	return Transform3D(b, pos)


## A box with chamfered edges: the bevels catch the light, so edges read
## as machined metal and poured concrete rather than flat polygons. The
## chamfer is 18% of the thinnest side, at most 12 cm; boxes thinner than
## 4 cm stay sharp.
static func box(size: Vector3, pos: Vector3, color: Color, rot_deg := Vector3.ZERO) -> Dictionary:
	var b := minf(minf(size.x, minf(size.y, size.z)) * 0.18, 0.12)
	if b < 0.008:
		var m := BoxMesh.new()
		m.size = size
		return part(m, _xf(pos, rot_deg, Vector3.ONE), color)
	return {"arrays": bevel_box_arrays(size, b), "xform": _xf(pos, rot_deg, Vector3.ONE), "color": color}


## Mesh arrays (vertex and flat normal, no index) of a box of `size` with
## every edge chamfered by `b`: 6 faces, 12 edge strips, 8 corner triangles.
static func bevel_box_arrays(size: Vector3, b: float) -> Array:
	var h := size * 0.5
	# Three points per corner, one on each face that meets there.
	var pt := func(axis: int, sx: float, sy: float, sz: float) -> Vector3:
		var v := Vector3(sx * (h.x - b), sy * (h.y - b), sz * (h.z - b))
		v[axis] = [sx, sy, sz][axis] * h[axis]
		return v
	var quads := []
	var tris := []
	var signs := [-1.0, 1.0]
	for axis in 3:
		for s: float in signs:
			# Face: the four corner points on this face.
			var q := []
			for u: float in [-1.0, 1.0, 1.0, -1.0]:
				var w: float = -1.0 if q.size() < 2 else 1.0
				var c := [0.0, 0.0, 0.0]
				c[axis] = s
				c[(axis + 1) % 3] = u
				c[(axis + 2) % 3] = w
				q.append(pt.call(axis, c[0], c[1], c[2]))
			quads.append(q)
	for axis in 3:
		# Edges running along `axis`: between the faces of the other two axes.
		var a1 := (axis + 1) % 3
		var a2 := (axis + 2) % 3
		for s1: float in signs:
			for s2: float in signs:
				var c0 := [0.0, 0.0, 0.0]
				var c1 := [0.0, 0.0, 0.0]
				c0[a1] = s1
				c0[a2] = s2
				c0[axis] = -1.0
				c1[a1] = s1
				c1[a2] = s2
				c1[axis] = 1.0
				quads.append([pt.call(a1, c0[0], c0[1], c0[2]), pt.call(a1, c1[0], c1[1], c1[2]),
					pt.call(a2, c1[0], c1[1], c1[2]), pt.call(a2, c0[0], c0[1], c0[2])])
	for sx: float in signs:
		for sy: float in signs:
			for sz: float in signs:
				tris.append([pt.call(0, sx, sy, sz), pt.call(1, sx, sy, sz), pt.call(2, sx, sy, sz)])
	for q: Array in quads:
		tris.append([q[0], q[1], q[2]])
		tris.append([q[0], q[2], q[3]])
	var verts := PackedVector3Array()
	var normals := PackedVector3Array()
	for t: Array in tris:
		var a: Vector3 = t[0]
		var bb: Vector3 = t[1]
		var c: Vector3 = t[2]
		var n := (bb - a).cross(c - a)
		# Convex and centered: the outward normal points away from the middle.
		# Godot's front faces wind clockwise seen from outside.
		if n.dot(a + bb + c) < 0.0:
			n = -n
			var tmp := bb
			bb = c
			c = tmp
		n = n.normalized()
		verts.append_array([a, c, bb])
		normals.append_array([n, n, n])
	var out := []
	out.resize(Mesh.ARRAY_MAX)
	out[Mesh.ARRAY_VERTEX] = verts
	out[Mesh.ARRAY_NORMAL] = normals
	out[Mesh.ARRAY_INDEX] = PackedInt32Array()
	return out


## Cylinder along +Y, centered on `pos`.
static func cyl(radius_top: float, radius_bottom: float, height: float, pos: Vector3, color: Color,
		sides := 16, rot_deg := Vector3.ZERO) -> Dictionary:
	var m := CylinderMesh.new()
	m.top_radius = radius_top
	m.bottom_radius = radius_bottom
	m.height = height
	m.radial_segments = sides
	m.rings = 1
	return part(m, _xf(pos, rot_deg, Vector3.ONE), color)


static func ball(radius: float, pos: Vector3, color: Color, scl := Vector3.ONE, segments := 14,
		rings := 8, rot_deg := Vector3.ZERO) -> Dictionary:
	var m := SphereMesh.new()
	m.radius = radius
	m.height = radius * 2.0
	m.radial_segments = segments
	m.rings = rings
	return part(m, _xf(pos, rot_deg, scl), color)


## Merges parts into one mesh with colors and smooth outline normals.
static func build(parts: Array) -> ArrayMesh:
	var verts := PackedVector3Array()
	var normals := PackedVector3Array()
	var colors := PackedFloat32Array()
	var custom := PackedFloat32Array()
	for pi in parts.size():
		var p: Dictionary = parts[pi]
		var arrays: Array = p["arrays"] if p.has("arrays") else (p["mesh"] as PrimitiveMesh).get_mesh_arrays()
		var v: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
		var n: PackedVector3Array = arrays[Mesh.ARRAY_NORMAL]
		var idx: PackedInt32Array = arrays[Mesh.ARRAY_INDEX]
		var xf: Transform3D = p["xform"]
		var nb := xf.basis.inverse().transposed()
		var color: Color = p["color"]
		var lin := color.srgb_to_linear()
		var surf := surface_of(color)
		lin.a = surf.x
		var start := verts.size()
		var count := idx.size() if not idx.is_empty() else v.size()
		for k in count:
			var i: int = idx[k] if not idx.is_empty() else k
			verts.append(xf * v[i])
			normals.append((nb * n[i]).normalized())
			# Palette colors are sRGB; shaders work in linear space.
			colors.append_array([lin.r, lin.g, lin.b, lin.a])
		_smooth_normals(verts, normals, start, custom, surf.y)
	var out := [] as Array
	out.resize(Mesh.ARRAY_MAX)
	out[Mesh.ARRAY_VERTEX] = verts
	out[Mesh.ARRAY_NORMAL] = normals
	out[Mesh.ARRAY_CUSTOM0] = custom
	out[Mesh.ARRAY_CUSTOM1] = colors
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, out, [], {},
		(Mesh.ARRAY_CUSTOM_RGBA_FLOAT << Mesh.ARRAY_FORMAT_CUSTOM0_SHIFT)
		| (Mesh.ARRAY_CUSTOM_RGBA_FLOAT << Mesh.ARRAY_FORMAT_CUSTOM1_SHIFT))
	return mesh


## Appends one smooth normal (as RGBA float) per vertex from `start` on,
## averaging the face normals of every triangle that shares the position.
static func _smooth_normals(verts: PackedVector3Array, normals: PackedVector3Array, start: int,
		custom: PackedFloat32Array, rough: float) -> void:
	var acc := {}
	var keys := []
	for t in range(start, verts.size(), 3):
		var a := verts[t]
		var b := verts[t + 1]
		var c := verts[t + 2]
		var fn := (b - a).cross(c - a)
		# Point the face normal the same way as the mesh's own normals.
		if fn.dot(normals[t] + normals[t + 1] + normals[t + 2]) < 0.0:
			fn = -fn
		for v in [a, b, c]:
			var key := Vector3i((v * 1000.0).round())
			acc[key] = acc.get(key, Vector3.ZERO) + fn
			keys.append(key)
	for key in keys:
		var sn: Vector3 = (acc[key] as Vector3).normalized()
		custom.append_array([sn.x, sn.y, sn.z, rough])
