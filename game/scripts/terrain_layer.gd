class_name TerrainLayer
extends Node3D
## Draws the battle map from the game core's terrain: one smooth mesh over
## the navigation cell corners (rock lifted, softened and roughened), boulders
## scattered on rock, and a backdrop plane past the map edge.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")

var _mat: ShaderMaterial
var _trees := PackedByteArray()
## Per cell: instance index * 2 + multimesh (0 or 1), or -1.
var _tree_slot := PackedInt32Array()
var _tree_mm: Array[MultiMesh] = []

## Tree models per biome: [model 0, model 1, share of model 0, scale].
const TREE_KINDS := {
	"temperate_forest": ["conifer", "broadleaf", 0.45, 1.0],
	"rainforest": ["jungle", "broadleaf", 0.6, 1.15],
	"tundra": ["conifer_small", "conifer", 0.7, 0.7],
}

## Ground shader colors per biome (the core's mission-file keys).
const PALETTES := {
	"cratered": {"dark": Color(0.29, 0.28, 0.27), "mid": Color(0.42, 0.40, 0.38),
		"light_tone": Color(0.55, 0.53, 0.50), "rock_dark": Color(0.20, 0.20, 0.21),
		"rock_light": Color(0.40, 0.39, 0.38), "flat_mix": 0.0, "ejecta": Color(0.68, 0.66, 0.62)},
	"temperate_forest": {"dark": Color(0.22, 0.20, 0.15), "mid": Color(0.33, 0.30, 0.21),
		"light_tone": Color(0.42, 0.38, 0.27), "rock_dark": Color(0.24, 0.24, 0.23),
		"rock_light": Color(0.45, 0.44, 0.42), "flat_tone": Color(0.26, 0.34, 0.16), "flat_mix": 0.65,
		"ejecta": Color(0.45, 0.40, 0.30)},
	"rainforest": {"dark": Color(0.14, 0.12, 0.09), "mid": Color(0.24, 0.20, 0.14),
		"light_tone": Color(0.30, 0.26, 0.18), "rock_dark": Color(0.18, 0.19, 0.18),
		"rock_light": Color(0.36, 0.38, 0.34), "flat_tone": Color(0.16, 0.28, 0.11), "flat_mix": 0.8,
		"ejecta": Color(0.34, 0.28, 0.20)},
	"desert": {"dark": Color(0.55, 0.40, 0.26), "mid": Color(0.70, 0.54, 0.36),
		"light_tone": Color(0.80, 0.66, 0.46), "rock_dark": Color(0.42, 0.28, 0.20),
		"rock_light": Color(0.66, 0.46, 0.32), "flat_tone": Color(0.82, 0.68, 0.48), "flat_mix": 0.3,
		"ejecta": Color(0.86, 0.74, 0.55)},
	"tundra": {"dark": Color(0.25, 0.28, 0.22), "mid": Color(0.35, 0.39, 0.30),
		"light_tone": Color(0.44, 0.48, 0.38), "rock_dark": Color(0.26, 0.27, 0.28),
		"rock_light": Color(0.46, 0.47, 0.48), "flat_tone": Color(0.70, 0.73, 0.74), "flat_mix": 0.25,
		"ejecta": Color(0.58, 0.58, 0.55)},
	"glacier": {"dark": Color(0.62, 0.70, 0.78), "mid": Color(0.78, 0.85, 0.90),
		"light_tone": Color(0.90, 0.94, 0.97), "rock_dark": Color(0.10, 0.16, 0.24),
		"rock_light": Color(0.30, 0.38, 0.46), "flat_tone": Color(0.95, 0.97, 1.0), "flat_mix": 0.5,
		"ejecta": Color(0.92, 0.95, 0.98)},
}
var _fog_img: Image
var _fog_tex: ImageTexture


## Copies the fog of war into the ground shader. Fog off: full brightness.
func update_fog(battle: Battle) -> void:
	if _mat == null:
		return
	var f := battle.fog()
	if f.is_empty():
		_mat.set_shader_parameter("fog_on", 0.0)
		return
	var g := battle.fog_grid()
	var n := int(g.x)
	if _fog_img == null or _fog_img.get_width() != n:
		_fog_img = Image.create_from_data(n, n, false, Image.FORMAT_L8, f)
		_fog_tex = ImageTexture.create_from_image(_fog_img)
		_mat.set_shader_parameter("fog_tex", _fog_tex)
		_mat.set_shader_parameter("fog_size", n * g.y)
	else:
		_fog_img.set_data(n, n, false, Image.FORMAT_L8, f)
		_fog_tex.update(_fog_img)
	_mat.set_shader_parameter("fog_on", 1.0)


func build(battle: Battle, seed: int) -> void:
	var n := battle.terrain_n()
	var cell := battle.terrain_cell()
	var half := battle.terrain_half()
	var h := battle.terrain_heights()
	var blocked := battle.terrain_blocked()
	# Deep water is blocked too, but is not rock.
	var wet := battle.terrain_wet()
	if wet.size() == blocked.size():
		for i in blocked.size():
			if wet[i] != 0:
				blocked[i] = 0
	if n == 0:
		return
	var noise := FastNoiseLite.new()
	noise.seed = seed
	noise.frequency = 0.02
	var tex := NoiseTexture2D.new()
	tex.noise = noise
	tex.seamless = true
	tex.width = 256
	tex.height = 256
	var mat := ShaderMaterial.new()
	mat.shader = load("res://shaders/terrain.gdshader")
	mat.set_shader_parameter("noise", tex)
	var pal: Dictionary = PALETTES.get(battle.biome(), PALETTES["cratered"])
	for key in pal:
		mat.set_shader_parameter(key, pal[key])
	_mat = mat
	var tint := battle.terrain_tint()

	# Shared corners with smooth normals. Rock corners (lifted by the core)
	# are softened with their neighbors and roughened with noise so cliffs
	# read as weathered rock rather than steps; corners touching open ground
	# keep the core's height so units stand on the drawn ground.
	var w := n + 1
	var rockf := PackedFloat32Array()
	rockf.resize(w * w)
	var wetf := PackedFloat32Array()
	wetf.resize(w * w)
	for z in w:
		for x in w:
			var k := 0
			var r := 0
			var q := 0
			for dz in [-1, 0]:
				for dx in [-1, 0]:
					var cx: int = x + dx
					var cz: int = z + dz
					if cx < 0 or cz < 0 or cx >= n or cz >= n:
						continue
					k += 1
					r += 1 if blocked[cz * n + cx] else 0
					if wet.size() == n * n and wet[cz * n + cx] != 0:
						q += 1
			rockf[z * w + x] = float(r) / maxf(k, 1)
			wetf[z * w + x] = float(q) / maxf(k, 1)
	var hs := h.duplicate()
	var jag := FastNoiseLite.new()
	jag.seed = seed + 7
	jag.frequency = 0.15
	for _pass in 1:
		var nh := hs.duplicate()
		for z in range(1, n):
			for x in range(1, n):
				var f := rockf[z * w + x]
				if f < 1.0:
					continue
				var sum := 0.0
				for dz in [-1, 0, 1]:
					for dx in [-1, 0, 1]:
						sum += hs[(z + dz) * w + x + dx]
				nh[z * w + x] = lerpf(hs[z * w + x], sum / 9.0, 0.35)
		hs = nh
	for z in w:
		for x in w:
			if rockf[z * w + x] >= 1.0:
				hs[z * w + x] += jag.get_noise_2d(x, z) * 0.6
	var verts := PackedVector3Array()
	var colors := PackedColorArray()
	verts.resize(w * w)
	colors.resize(w * w)
	for z in w:
		for x in w:
			verts[z * w + x] = Vector3(-half + x * cell, hs[z * w + x], -half + z * cell)
			colors[z * w + x] = Color(rockf[z * w + x], tint[z * w + x] if tint.size() == w * w else 0.0,
					wetf[z * w + x])
	var idx := PackedInt32Array()
	idx.resize(n * n * 6)
	var t := 0
	for z in n:
		for x in n:
			var a := z * w + x
			var b := a + 1
			var c := a + w
			var d := c + 1
			# Split along the diagonal that keeps the higher pair together.
			if absf(hs[a] - hs[d]) > absf(hs[b] - hs[c]):
				for v in [a, b, c, b, d, c]:
					idx[t] = v
					t += 1
			else:
				for v in [a, b, d, a, d, c]:
					idx[t] = v
					t += 1
	var normals := PackedVector3Array()
	normals.resize(w * w)
	for k in range(0, idx.size(), 3):
		var pa := verts[idx[k]]
		var pb := verts[idx[k + 1]]
		var pc := verts[idx[k + 2]]
		var fn := (pc - pa).cross(pb - pa)
		for q in 3:
			normals[idx[k + q]] += fn
	for k in normals.size():
		normals[k] = normals[k].normalized()
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = verts
	arrays[Mesh.ARRAY_COLOR] = colors
	arrays[Mesh.ARRAY_NORMAL] = normals
	arrays[Mesh.ARRAY_INDEX] = idx
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	var mi := MeshInstance3D.new()
	mi.name = "TerrainMesh"
	mi.mesh = mesh
	mi.material_override = mat
	add_child(mi)

	# Backdrop past the map edge: a frame of four strips just below the edge
	# height, so it never covers valleys inside the map.
	var outer := maxf(450.0, half + 200.0)
	var depth := outer - half
	for k in 4:
		var plane := PlaneMesh.new()
		var along := 2.0 * outer if k < 2 else 2.0 * half
		plane.size = Vector2(along, depth) if k < 2 else Vector2(depth, along)
		var back := MeshInstance3D.new()
		back.name = "Backdrop%d" % k
		back.mesh = plane
		var off := half + depth * 0.5
		back.position = [Vector3(0, -2.6, -off), Vector3(0, -2.6, off),
				Vector3(-off, -2.6, 0), Vector3(off, -2.6, 0)][k]
		back.material_override = mat
		add_child(back)

	mat.set_shader_parameter("ice", 1.0 if battle.water_frozen() else 0.0)
	var level := battle.water_level()
	if not is_nan(level) and not battle.water_frozen():
		_build_water(level, h, n, cell, half)
	_scatter_boulders(battle, n, cell, half, blocked, seed)
	_build_trees(battle, n, cell, half, seed)


## Hides trees the core has cleared (building clears them). Cheap when
## nothing changed: the cover array is compared first.
func update_trees(battle: Battle) -> void:
	if _tree_mm.is_empty():
		return
	var now := battle.trees()
	if now.size() != _trees.size() or now == _trees:
		return
	for c in now.size():
		if _trees[c] != 0 and now[c] == 0:
			var k: int = _tree_slot[c]
			if k >= 0:
				var mm: MultiMesh = _tree_mm[k & 1]
				var t := mm.get_instance_transform(k >> 1)
				mm.set_instance_transform(k >> 1, Transform3D(Basis().scaled(Vector3.ZERO), t.origin))
	_trees = now


## One tree per forest cell, jittered, turned and sized at random: two
## models per biome (conifer and broadleaf mixes), drawn as two multimeshes.
func _build_trees(battle: Battle, n: int, cell: float, half: float, seed: int) -> void:
	_trees = battle.terrain_trees()
	if _trees.size() != n * n:
		return
	var kinds: Array = TREE_KINDS.get(battle.biome(), [])
	if kinds.is_empty():
		return
	var rng := RandomNumberGenerator.new()
	rng.seed = seed + 31
	_tree_slot.resize(n * n)
	_tree_slot.fill(-1)
	var xforms: Array = [[], []]
	for c in n * n:
		if _trees[c] == 0:
			continue
		var m := 0 if rng.randf() < float(kinds[2]) else 1
		var px := -half + (c % n + 0.5) * cell + rng.randf_range(-0.6, 0.6)
		var pz := -half + (c / n + 0.5) * cell + rng.randf_range(-0.6, 0.6)
		var sc := rng.randf_range(0.75, 1.3) * float(kinds[3])
		var b := Basis(Vector3.UP, rng.randf() * TAU).scaled(Vector3(sc, sc * rng.randf_range(0.9, 1.2), sc))
		_tree_slot[c] = xforms[m].size() * 2 + m
		xforms[m].append(Transform3D(b, Vector3(px, battle.height_at(px, pz) - 0.1, pz)))
	_tree_mm.clear()
	for m in 2:
		var mm := MultiMesh.new()
		mm.transform_format = MultiMesh.TRANSFORM_3D
		mm.mesh = _tree_mesh(String(kinds[m]))
		mm.instance_count = xforms[m].size()
		for k in xforms[m].size():
			mm.set_instance_transform(k, xforms[m][k])
		var mmi := MultiMeshInstance3D.new()
		mmi.name = "Trees%d" % m
		mmi.multimesh = mm
		add_child(mmi)
		_tree_mm.append(mm)


## Tree models: a trunk surface and a foliage surface, about 1 m wide at
## scale 1. Conifers: stacked cones; broadleaf: clustered round crowns;
## palm-like rainforest trees: tall trunk, flat wide crown.
static func _tree_mesh(kind: String) -> ArrayMesh:
	var trunk := SurfaceTool.new()
	trunk.begin(Mesh.PRIMITIVE_TRIANGLES)
	var leaf := SurfaceTool.new()
	leaf.begin(Mesh.PRIMITIVE_TRIANGLES)
	var bark := Color(0.30, 0.22, 0.15)
	var green := Color(0.16, 0.30, 0.14)
	match kind:
		"conifer", "conifer_small":
			green = Color(0.12, 0.24, 0.15) if kind == "conifer" else Color(0.20, 0.28, 0.20)
			trunk.append_from(_cyl(0.14, 0.18, 1.4, 6), 0, Transform3D(Basis(), Vector3(0, 0.7, 0)))
			var r := 1.25
			var y := 1.0
			for i in 3:
				leaf.append_from(_cyl(0.0, r, 1.7, 7), 0, Transform3D(Basis(), Vector3(0, y + 0.85, 0)))
				y += 1.0
				r *= 0.72
		"broadleaf", "jungle":
			var tall := 2.2 if kind == "broadleaf" else 4.2
			green = Color(0.20, 0.34, 0.13) if kind == "broadleaf" else Color(0.10, 0.26, 0.09)
			trunk.append_from(_cyl(0.14, 0.24, tall, 6), 0, Transform3D(Basis(), Vector3(0, tall * 0.5, 0)))
			for off in [Vector3(0, 0.4, 0), Vector3(0.6, 0.0, 0.3), Vector3(-0.5, 0.1, -0.4), Vector3(0.1, -0.1, 0.7)]:
				var sp := SphereMesh.new()
				sp.radius = 1.0 if kind == "broadleaf" else 1.3
				sp.height = sp.radius * (1.6 if kind == "broadleaf" else 1.0)
				sp.radial_segments = 8
				sp.rings = 4
				leaf.append_from(sp, 0, Transform3D(Basis(), Vector3(0, tall + 0.6, 0) + off))
	trunk.generate_normals()
	leaf.generate_normals()
	var mesh := trunk.commit()
	leaf.commit(mesh)
	var mt := StandardMaterial3D.new()
	mt.albedo_color = bark
	mt.roughness = 0.95
	var ml := StandardMaterial3D.new()
	ml.albedo_color = green
	ml.roughness = 0.9
	mesh.surface_set_material(0, mt)
	mesh.surface_set_material(1, ml)
	return mesh


static func _cyl(top: float, bottom: float, height: float, sides: int) -> CylinderMesh:
	var c := CylinderMesh.new()
	c.top_radius = top
	c.bottom_radius = bottom
	c.height = height
	c.radial_segments = sides
	c.rings = 1
	return c


## Open water: one surface at the water level. The shader reads the ground
## heights to tint by depth, fade at the shore and draw a foam line.
func _build_water(level: float, h: PackedFloat32Array, n: int, cell: float, half: float) -> void:
	var w := n + 1
	var img := Image.create(w, w, false, Image.FORMAT_RH)
	for z in w:
		for x in w:
			img.set_pixel(x, z, Color(h[z * w + x], 0, 0))
	var plane := PlaneMesh.new()
	plane.size = Vector2(2.0 * half, 2.0 * half)
	var mat := ShaderMaterial.new()
	mat.shader = load("res://shaders/water.gdshader")
	mat.set_shader_parameter("heights", ImageTexture.create_from_image(img))
	mat.set_shader_parameter("level", level)
	mat.set_shader_parameter("map_size", 2.0 * half)
	mat.set_shader_parameter("texel", 1.0 / w)
	var mi := MeshInstance3D.new()
	mi.name = "Water"
	mi.mesh = plane
	mi.position.y = level
	mi.material_override = mat
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(mi)


func _scatter_boulders(battle: Battle, n: int, cell: float, half: float,
		blocked: PackedByteArray, seed: int) -> void:
	var rng := RandomNumberGenerator.new()
	rng.seed = seed
	var xforms: Array[Transform3D] = []
	for z in range(1, n - 1):
		for x in range(1, n - 1):
			if not blocked[z * n + x] or rng.randf() > 0.07:
				continue
			# Only inside rock, so boulders never overhang open ground.
			if not (blocked[z * n + x - 1] and blocked[z * n + x + 1]
					and blocked[(z - 1) * n + x] and blocked[(z + 1) * n + x]):
				continue
			var px := -half + (x + 0.5) * cell
			var pz := -half + (z + 0.5) * cell
			var b := Basis(Vector3.UP, rng.randf() * TAU).scaled(Vector3.ONE * rng.randf_range(0.5, 1.1))
			xforms.append(Transform3D(b, Vector3(px, battle.height_at(px, pz) + 2.6, pz)))
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.mesh = M.get_mesh("rock")
	mm.instance_count = xforms.size()
	for k in xforms.size():
		mm.set_instance_transform(k, xforms[k])
	var mmi := MultiMeshInstance3D.new()
	mmi.name = "Boulders"
	mmi.multimesh = mm
	mmi.material_override = K.toon_material()
	add_child(mmi)
