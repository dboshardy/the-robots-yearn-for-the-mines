class_name TerrainLayer
extends Node3D
## Draws the battle map from the game core's terrain: one smooth mesh over
## the navigation cell corners (rock lifted, softened and roughened), boulders
## scattered on rock, and a backdrop plane past the map edge.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")

var _mat: ShaderMaterial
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
	_mat = mat

	# Shared corners with smooth normals. Rock corners (lifted by the core)
	# are softened with their neighbors and roughened with noise so cliffs
	# read as weathered rock rather than steps; corners touching open ground
	# keep the core's height so units stand on the drawn ground.
	var w := n + 1
	var rockf := PackedFloat32Array()
	rockf.resize(w * w)
	for z in w:
		for x in w:
			var k := 0
			var r := 0
			for dz in [-1, 0]:
				for dx in [-1, 0]:
					var cx: int = x + dx
					var cz: int = z + dz
					if cx < 0 or cz < 0 or cx >= n or cz >= n:
						continue
					k += 1
					r += 1 if blocked[cz * n + cx] else 0
			rockf[z * w + x] = float(r) / maxf(k, 1)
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
			colors[z * w + x] = Color(rockf[z * w + x], 0, 0)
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

	_scatter_boulders(battle, n, cell, half, blocked, seed)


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
