class_name TerrainLayer
extends Node3D
## Draws the battle map from the game core's terrain: one mesh of navigation
## cells (rock cells lifted and colored), boulders scattered on rock, and a
## backdrop plane past the map edge.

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

	# One triangle list with a normal per face: shared corners would smooth
	# both the lighting and the rock-to-ground color edge.
	var verts := PackedVector3Array()
	var colors := PackedColorArray()
	var normals := PackedVector3Array()
	verts.resize(n * n * 6)
	colors.resize(n * n * 6)
	normals.resize(n * n * 6)
	var w := n + 1
	var i := 0
	for z in n:
		for x in n:
			var c := Color(1, 0, 0) if blocked[z * n + x] else Color(0, 0, 0)
			var p00 := Vector3(-half + x * cell, h[z * w + x], -half + z * cell)
			var p10 := Vector3(-half + (x + 1) * cell, h[z * w + x + 1], -half + z * cell)
			var p01 := Vector3(-half + x * cell, h[(z + 1) * w + x], -half + (z + 1) * cell)
			var p11 := Vector3(-half + (x + 1) * cell, h[(z + 1) * w + x + 1], -half + (z + 1) * cell)
			# Split along the diagonal that keeps the higher pair together, so
			# rock edges read as ridges instead of zigzags.
			var tris: Array
			if absf(p00.y - p11.y) > absf(p10.y - p01.y):
				tris = [p00, p10, p01, p10, p11, p01]
			else:
				tris = [p00, p10, p11, p00, p11, p01]
			for t in 2:
				var a: Vector3 = tris[t * 3]
				var b: Vector3 = tris[t * 3 + 1]
				var d: Vector3 = tris[t * 3 + 2]
				var nrm := (d - a).cross(b - a).normalized()
				for v in [a, b, d]:
					verts[i] = v
					colors[i] = c
					normals[i] = nrm
					i += 1
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = verts
	arrays[Mesh.ARRAY_COLOR] = colors
	arrays[Mesh.ARRAY_NORMAL] = normals
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	var mi := MeshInstance3D.new()
	mi.name = "TerrainMesh"
	mi.mesh = mesh
	mi.material_override = mat
	add_child(mi)

	# Backdrop past the map edge, below the lowest ground.
	var plane := PlaneMesh.new()
	plane.size = Vector2(900, 900)
	var back := MeshInstance3D.new()
	back.name = "Backdrop"
	back.mesh = plane
	back.position.y = -2.6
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
