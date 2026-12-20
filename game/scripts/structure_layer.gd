class_name StructureLayer
extends Node3D
## Draws the game core's structures: walls as runs of wall pieces, conveyors
## as belts, guns turning toward their aim (interpolated between ticks), the
## Core and buildings. Construction sites are drawn as a cyan blueprint that
## rises as they build. Nodes are created and removed as structures appear,
## finish and die.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const WALL_PIECE := 8.0  # length of the wall model, meters
const WALL_HEIGHT := 3.6

var battle: Battle
## Latest structure records by id: {kind, pos, a, b, yaw, aim, prev_aim, hp,
## on_wall, built, progress, status, mag, free_in, free_out, queue, queue_t,
## load, start_free, end_free, fire, site, filter, priority, stock_ore,
## stock_ammo, target_ore, target_ammo}.
var records := {}
var _built := {}  # id -> built state the node was made for
static var _blueprint: StandardMaterial3D
var _nodes := {}  # id -> Node3D
var _guns := {}  # id -> Node3D that turns


func reset() -> void:
	for n in _nodes.values():
		n.queue_free()
	_nodes.clear()
	_guns.clear()
	_built.clear()
	records.clear()


## Reads the latest structures. Call after `battle.poll()` returns true.
func upload(battle: Battle) -> void:
	var f := battle.structures()
	var n := Battle.STRUCT_FLOATS
	var seen := {}
	for i in range(0, f.size(), n):
		var id := int(f[i])
		var r := {
			"kind": Battle.struct_kind_name(int(f[i + 1])),
			"pos": Vector3(f[i + 2], f[i + 3], f[i + 4]),
			"a": Vector2(f[i + 5], f[i + 6]),
			"b": Vector2(f[i + 7], f[i + 8]),
			"yaw": f[i + 9],
			"aim": f[i + 10],
			"prev_aim": f[i + 11],
			"hp": f[i + 12],
			"on_wall": f[i + 13] > 0.5,
			"built": f[i + 14] > 0.5,
			"progress": f[i + 15],
			"status": int(f[i + 16]),
			"mag": f[i + 17],
			"free_in": int(f[i + 18]),
			"free_out": int(f[i + 19]),
			"queue": int(f[i + 20]),
			"queue_t": f[i + 21],
			"load": f[i + 22],
			"start_free": (int(f[i + 23]) & 1) != 0,
			"end_free": (int(f[i + 23]) & 2) != 0,
			"fire": int(f[i + 24]),
			"site": int(f[i + 25]),
			"filter": int(f[i + 26]),
			"priority": f[i + 27] > 0.5,
			"stock_ore": f[i + 28],
			"stock_ammo": int(f[i + 29]),
			"target_ore": int(f[i + 30]),
			"target_ammo": int(f[i + 31]),
		}
		records[id] = r
		seen[id] = true
		if _nodes.has(id) and _built[id] != r.built:
			_nodes[id].queue_free()
			_nodes.erase(id)
			_guns.erase(id)
		if not _nodes.has(id):
			_create(id, r, battle)
			_built[id] = r.built
		if not r.built:
			var h: float = 0.12 + 0.88 * float(r.progress)
			(_nodes[id] as Node3D).scale = Vector3(1, h, 1)
	for id in _nodes.keys():
		if not seen.has(id):
			_nodes[id].queue_free()
			_nodes.erase(id)
			_guns.erase(id)
			_built.erase(id)
			records.erase(id)


func _process(_delta: float) -> void:
	var alpha := battle.tick_alpha() if battle else 1.0
	for id in _guns:
		var r: Dictionary = records[id]
		var a: float = r.prev_aim + angle_difference(r.prev_aim, r.aim) * alpha
		(_guns[id] as Node3D).rotation.y = -a - PI / 2.0


func _create(id: int, r: Dictionary, battle: Battle) -> void:
	var root := Node3D.new()
	root.name = "S%d_%s" % [id, r.kind]
	add_child(root)
	_nodes[id] = root
	var mat: Material = K.toon_material() if r.built else _blueprint_material()
	match r.kind:
		"conveyor":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var d := b - a
			var length := d.length()
			var steps := maxi(1, ceili(length / 4.0))
			# Follow the ground in pieces of up to 4 m.
			for k in steps:
				var p0 := a + d * (float(k) / steps)
				var p1 := a + d * (float(k + 1) / steps)
				var c := (p0 + p1) * 0.5
				var y0 := battle.height_at(p0.x, p0.y)
				var y1 := battle.height_at(p1.x, p1.y)
				var mi := _mesh("belt", mat)
				mi.position = Vector3(c.x, (y0 + y1) * 0.5, c.y)
				mi.rotation = Vector3(0, -atan2(d.y, d.x), atan2(y1 - y0, length / steps))
				mi.scale = Vector3(length / steps + 0.05, 1, 1)
				root.add_child(mi)
		"wall":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var length := a.distance_to(b)
			var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
			var d := (b - a) / pieces
			var yaw := -atan2(d.y, d.x)
			for k in pieces:
				var c := a + d * (k + 0.5)
				var mi := _mesh("wall", mat)
				mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y)
				mi.rotation.y = yaw
				mi.scale = Vector3(d.length() / WALL_PIECE * 1.02, 1, 1)
				root.add_child(mi)
		_:
			var pos: Vector3 = r.pos
			if r.on_wall:
				pos.y += WALL_HEIGHT
			root.position = pos
			var mi := _mesh(r.kind, mat)
			root.add_child(mi)
			if Battle.weapon_range(r.kind).y > 0.0:
				_guns[id] = mi
				mi.rotation.y = -float(r.aim) - PI / 2.0
			else:
				mi.rotation.y = -float(r.yaw) - PI / 2.0 if r.kind != "core" else 0.0


func _mesh(model: String, mat: Material) -> MeshInstance3D:
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(model)
	mi.material_override = mat
	return mi


static func _blueprint_material() -> StandardMaterial3D:
	if _blueprint == null:
		_blueprint = StandardMaterial3D.new()
		_blueprint.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		_blueprint.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
		_blueprint.albedo_color = Color(0.3, 0.9, 1.0, 0.45)
		_blueprint.cull_mode = BaseMaterial3D.CULL_DISABLED
	return _blueprint


## Nearest structure id to a ground point within `radius`, or -1. Walls count
## by distance to their line.
func structure_near(p: Vector2, radius: float) -> int:
	var best := -1
	var best_d := radius
	for id in records:
		var r: Dictionary = records[id]
		var d: float
		if r.kind == "wall" or r.kind == "conveyor":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b))
		else:
			d = p.distance_to(Vector2(r.pos.x, r.pos.z))
		if d < best_d:
			best_d = d
			best = id
	return best
