class_name StructureLayer
extends Node3D
## Draws the game core's structures: walls as runs of wall pieces, guns
## turning toward their aim (interpolated between ticks), the Core and
## buildings. Nodes are created and removed as structures appear and die.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const WALL_PIECE := 8.0  # length of the wall model, meters
const WALL_HEIGHT := 3.6

var battle: Battle
## Latest structure records by id: {kind, pos, a, b, yaw, aim, prev_aim, hp, on_wall}.
var records := {}
var _nodes := {}  # id -> Node3D
var _guns := {}  # id -> Node3D that turns


func reset() -> void:
	for n in _nodes.values():
		n.queue_free()
	_nodes.clear()
	_guns.clear()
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
		}
		records[id] = r
		seen[id] = true
		if not _nodes.has(id):
			_create(id, r, battle)
	for id in _nodes.keys():
		if not seen.has(id):
			_nodes[id].queue_free()
			_nodes.erase(id)
			_guns.erase(id)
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
	match r.kind:
		"wall":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var length := a.distance_to(b)
			var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
			var d := (b - a) / pieces
			var yaw := -atan2(d.y, d.x)
			for k in pieces:
				var c := a + d * (k + 0.5)
				var mi := _mesh("wall")
				mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y)
				mi.rotation.y = yaw
				mi.scale = Vector3(d.length() / WALL_PIECE * 1.02, 1, 1)
				root.add_child(mi)
		_:
			var pos: Vector3 = r.pos
			if r.on_wall:
				pos.y += WALL_HEIGHT
			root.position = pos
			var mi := _mesh(r.kind)
			root.add_child(mi)
			if Battle.weapon_range(r.kind).y > 0.0:
				_guns[id] = mi
				mi.rotation.y = -float(r.aim) - PI / 2.0
			else:
				mi.rotation.y = -float(r.yaw) - PI / 2.0 if r.kind != "core" else 0.0


func _mesh(model: String) -> MeshInstance3D:
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(model)
	mi.material_override = K.toon_material()
	return mi


## Nearest structure id to a ground point within `radius`, or -1. Walls count
## by distance to their line.
func structure_near(p: Vector2, radius: float) -> int:
	var best := -1
	var best_d := radius
	for id in records:
		var r: Dictionary = records[id]
		var d: float
		if r.kind == "wall":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b))
		else:
			d = p.distance_to(Vector2(r.pos.x, r.pos.z))
		if d < best_d:
			best_d = d
			best = id
	return best
