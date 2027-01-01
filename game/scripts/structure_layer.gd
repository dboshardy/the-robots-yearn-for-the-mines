class_name StructureLayer
extends Node3D
## Draws the game core's structures: walls as runs of wall pieces, conveyors
## as belts, guns turning toward their aim (interpolated between ticks), the
## Core and buildings. Construction sites are drawn as a cyan blueprint that
## rises from the ground as they build. Conveyor sites lie in place as a faint
## outline, and the finished part extends from the end they are built from. Nodes are created and removed as structures appear,
## finish and die.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const WALL_PIECE := 8.0  # length of the wall model, meters
const WALL_HEIGHT := 3.6
## Every wind turbine faces the same way, into the map's wind.
const WIND_YAW := 0.0
const LANE_GAP := 1.3  # meters between parallel conveyor lines
# Add-on numbers match game_core::upgrades::Addon.
const ADDON_CONCERTINA := 1
const ADDON_OBSTACLES := 2
const ADDON_CLAYMORE := 3
const ADDON_BETTY := 4
const ADDON_ELECTRIC := 5
# Matches game_core::upgrades: trap strips 3 m and 4.5 m out, mines 1.5 m.
const STRIP_OFFSETS := [3.0, 4.5]
const MINE_OFFSET := 1.5
const MINE_SPACING := {ADDON_CLAYMORE: 6.0, ADDON_BETTY: 5.0}

## Color of everything another miner owns.
const OTHER := Color(1.0, 0.55, 0.1)

var battle: Battle
## Draws the other miners' structures instead of the player's.
var others := false
## Latest structure records by id: {kind, pos, a, b, yaw, aim, prev_aim, hp,
## on_wall, built, progress, status, mag, free_ports, ammo_flow, res_flow,
## queue, queue_t, start_free, end_free, fire, site, filter, priority, stock_ore,
## stock_ammo, target_ore, target_ammo, level, speed_level, addon,
## mines_armed, mines, upgrading, up_addon, up_progress, up_kit, ability_cd,
## barrage, spacing, ammo, ammo_rate, max_rate, ammo_stall, res_stall, mw,
## from_end, helped}.
var records := {}
var _built := {}  # id -> look the node was made for (built, level, add-on)
static var _blueprint: StandardMaterial3D
static var _outline: StandardMaterial3D
var _growing := {}  # id of a conveyor site -> its pieces (see _belt_run)
var _nodes := {}  # id -> Node3D
var _guns := {}  # id -> Node3D that turns
var _rotors := {}  # id -> Node3D of a built wind turbine's blades


func reset() -> void:
	for n in _nodes.values():
		n.queue_free()
	_nodes.clear()
	_guns.clear()
	_rotors.clear()
	_built.clear()
	_growing.clear()
	records.clear()


## Reads the latest structures. Call after `battle.poll()` returns true.
func upload(battle: Battle) -> void:
	var f := battle.miner_structures() if others else battle.structures()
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
			"free_ports": int(f[i + 18]),
			# Conveyor lines: 1 runs from a to b, -1 back, 0 not in use.
			"ammo_flow": int(f[i + 19]) % 3 - 1,
			"res_flow": int(f[i + 19]) / 3 - 1,
			"queue": int(f[i + 20]),
			"queue_t": f[i + 21],
			"res_rate": f[i + 22],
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
			"level": int(f[i + 32]),
			"speed_level": int(f[i + 33]),
			"addon": int(f[i + 34]),
			"mines_armed": int(f[i + 35]),
			"mines": int(f[i + 36]),
			"upgrading": int(f[i + 37]),
			"up_addon": int(f[i + 38]),
			"up_progress": f[i + 39],
			"up_kit": f[i + 40] > 0.5,
			"ability_cd": f[i + 41],
			"barrage": f[i + 42] > 0.5,
			"spacing": f[i + 43],
			"ammo": int(f[i + 44]),
			"ammo_rate": f[i + 45],
			"max_rate": f[i + 46],
			"ammo_stall": f[i + 47],
			"res_stall": f[i + 48],
			"mw": f[i + 49],
			"from_end": (int(f[i + 50]) & 1) != 0,
			"helped": (int(f[i + 50]) & 2) != 0,
		}
		records[id] = r
		seen[id] = true
		var look := _look(r)
		if _nodes.has(id) and _built[id] != look:
			_nodes[id].queue_free()
			_nodes.erase(id)
			_guns.erase(id)
			_rotors.erase(id)
			_growing.erase(id)
		if not _nodes.has(id):
			_create(id, r, battle)
			_built[id] = look
		if not r.built:
			var h: float = 0.12 + 0.88 * float(r.progress)
			if _growing.has(id):
				_grow(_growing[id], float(r.progress), r.from_end)
			elif r.kind in ["wall", "trench", "mine_field", "laser_field", "arc_field"]:
				# The node of these sits at the world origin: scale each
				# piece on its own ground, not the node.
				for piece: Node3D in _nodes[id].get_children():
					piece.scale.y = h
			else:
				(_nodes[id] as Node3D).scale = Vector3(1, h, 1)
	for id in _nodes.keys():
		if not seen.has(id):
			_nodes[id].queue_free()
			_nodes.erase(id)
			_guns.erase(id)
			_rotors.erase(id)
			_built.erase(id)
			_growing.erase(id)
			records.erase(id)


func _process(delta: float) -> void:
	if battle and not battle.is_paused():
		for id in _rotors:
			(_rotors[id] as Node3D).rotate_object_local(Vector3.FORWARD, delta * 1.6)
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
	var mat: Material = _built_material() if r.built else _blueprint_material()
	match r.kind:
		"conveyor":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var d := b - a
			var length := d.length()
			var steps := maxi(1, ceili(length / 4.0))
			# One belt per line, side by side; follow the ground in pieces of
			# up to 4 m.
			var lanes := 1 + int(r.level)
			var side := Vector2(-d.y, d.x).normalized() * LANE_GAP
			# Where this conveyor bridges over older ones.
			var over := _crossings(id, a, b)
			if not over.is_empty():
				steps = maxi(steps, ceili(length))
			for lane in lanes:
				var off := side * (lane - (lanes - 1) * 0.5)
				if r.built:
					_belt_run(root, a + off, b + off, steps, mat, battle, int(r.speed_level), over)
				else:
					# The outline of the whole conveyor, and the finished
					# part over it.
					var parts: Array = _growing.get_or_add(id, [])
					for solid in [false, true]:
						_belt_run(root, a + off, b + off, steps,
							_built_material() if solid else _outline_material(), battle,
							int(r.speed_level), over, parts, solid)
		"wall":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var length := a.distance_to(b)
			var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
			var d := (b - a) / pieces
			var yaw := -atan2(d.y, d.x)
			# Upgraded walls are thicker.
			var thick := 1.0 + 0.15 * int(r.level)
			for k in pieces:
				var c := a + d * (k + 0.5)
				var mi := _mesh("wall", mat)
				mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y)
				mi.rotation.y = yaw
				mi.scale = Vector3(d.length() / WALL_PIECE * 1.02, 1, thick)
				root.add_child(mi)
				if r.built and int(r.addon) == ADDON_ELECTRIC:
					var e := _mesh("electric", mat)
					e.position = mi.position + Vector3(0, WALL_HEIGHT, 0)
					e.rotation.y = yaw
					e.scale = Vector3(d.length() / WALL_PIECE * 1.02, 1, 1)
					root.add_child(e)
			if r.built and int(r.addon) > 0:
				_addon(root, r, mat, battle)
		"trench":
			var a: Vector2 = r.a
			var b: Vector2 = r.b
			var length := a.distance_to(b)
			var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
			var d := (b - a) / pieces
			var yaw := -atan2(d.y, d.x)
			for k in pieces:
				var c := a + d * (k + 0.5)
				_place(root, "trench", mat, battle, c, yaw, Vector3(d.length() / WALL_PIECE * 1.01, 1, 1))
		"mine_field", "laser_field", "arc_field":
			_mine_field(id, root, r, mat, battle)
		_:
			var pos: Vector3 = r.pos
			if r.on_wall:
				pos.y += WALL_HEIGHT
			root.position = pos
			if r.on_wall:
				# The gun stands on its own tower, joined to the wall.
				var side := maxf(Battle.footprint(r.kind), 2.0) + 0.6
				var tower := _mesh("bastion", mat)
				var ground := battle.height_at(pos.x, pos.z)
				tower.position = Vector3(0, ground - pos.y, 0)
				tower.scale = Vector3(side / 4.0, (pos.y - ground) / WALL_HEIGHT, side / 4.0)
				root.add_child(tower)
			var model: String = r.kind
			if r.kind == "autocannon" and int(r.speed_level) > 0:
				model = "autocannon_double"
			var mi := _mesh(model, mat)
			root.add_child(mi)
			if r.kind == "wind_turbine":
				var rotor := _mesh("wind_rotor", mat)
				rotor.position = Models.ROTOR_AT
				mi.add_child(rotor)
				if r.built:
					_rotors[id] = rotor
			# The conveyor bed turrets pass items on with, wider on larger
			# ones. It stands still while the gun turns.
			var bed := M.turret_bed_of(r.kind)
			if bed != "":
				root.add_child(_mesh(bed, mat))
			# One pip per upgrade level on guns and hubs.
			for k in int(r.level):
				var pip := _mesh("level_pip", mat)
				pip.position = Vector3(-0.9 + k * 0.6, 0.1, 1.7 if r.kind != "hub" else 2.0)
				root.add_child(pip)
			if Battle.weapon_range(r.kind).y > 0.0:
				_guns[id] = mi
				mi.rotation.y = -float(r.aim) - PI / 2.0
			elif r.kind == "wind_turbine":
				mi.rotation.y = -WIND_YAW - PI / 2.0
			else:
				mi.rotation.y = -float(r.yaw) - PI / 2.0 if r.kind != "core" else 0.0


## What a structure's node shows: rebuilt when any of this changes.
static func _look(r: Dictionary) -> String:
	return "%s|%s|%d|%d|%d|%d|%s" % [r.kind, r.built, r.level, r.speed_level, r.addon, r.mines_armed, r.on_wall]


func _belt_run(root: Node3D, a: Vector2, b: Vector2, steps: int, mat: Material, battle: Battle,
		speed: int, over: Array = [], parts: Array = [], solid := false) -> void:
	var d := b - a
	var length := d.length()
	if length < 0.01:
		return
	var dir := d / length
	var side := Vector2(-dir.y, dir.x)
	# The deck lies on the ground, at most 35 degrees up or down; down
	# steeper ground it zigzags sideways (see the core's deck_path).
	var poly := battle.deck_path(a.x, a.y, b.x, b.y)
	var ss: Array[float] = []
	for k in range(0, poly.size(), 3):
		ss.append(poly[k])
	for k in range(1, steps):
		ss.append(length * k / steps)
	ss.sort()
	var pts: Array[Vector3] = []
	for s in ss:
		if not pts.is_empty() and s - _along(pts[-1], a, dir) < 0.05:
			continue
		var q := _deck_at(poly, s)
		var g := a + dir * s + side * q.x
		pts.append(Vector3(g.x, q.y + _lift(over, s), g.y))
	for k in pts.size() - 1:
		var p0 := pts[k]
		var p1 := pts[k + 1]
		var flat := Vector2(p1.x - p0.x, p1.z - p0.z)
		# Faster belts carry a chevron stripe per speed level.
		var mi := _mesh("belt" if speed == 0 else "belt_fast", mat)
		mi.position = (p0 + p1) * 0.5
		mi.rotation = Vector3(0, -atan2(flat.y, flat.x), atan2(p1.y - p0.y, flat.length()))
		mi.scale = Vector3((p1 - p0).length() + 0.05, 1, 1)
		root.add_child(mi)
		parts.append({"node": mi, "solid": solid, "p0": p0, "p1": p1,
			"s0": _along(p0, a, dir) / length, "s1": _along(p1, a, dir) / length})
	# Trestles about 4 m apart where the deck stands clear of the ground.
	var yaw := -atan2(d.y, d.x)
	var next := 0.0
	for p in pts:
		var s := _along(p, a, dir)
		if s < next:
			continue
		var ground := battle.height_at(p.x, p.z)
		var clear := p.y - ground
		if clear < TRESTLE_MIN:
			continue
		next = s + 4.0
		var tr := _mesh("trestle", mat)
		tr.position = Vector3(p.x, ground, p.z)
		tr.rotation = Vector3(0, yaw, 0)
		tr.scale = Vector3(1, clear, 1)
		root.add_child(tr)
		parts.append({"node": tr, "solid": solid, "s0": s / length, "s1": s / length})


## Shows a conveyor site finished up to `progress` (0 to 1) of its length,
## from its start or its end: the finished part solid, the rest as outline.
static func _grow(parts: Array, progress: float, from_end: bool) -> void:
	for part: Dictionary in parts:
		var lo := 0.0
		var hi := progress
		if part.solid == from_end:
			lo = 1.0 - progress if from_end else progress
			hi = 1.0
		elif from_end:
			hi = 1.0 - progress
		var node: Node3D = part.node
		if not part.has("p0"):
			node.visible = part.s0 >= lo and part.s0 <= hi
			continue
		var t0 := maxf(lo, part.s0)
		var t1 := minf(hi, part.s1)
		node.visible = t1 - t0 > 1e-4
		if not node.visible:
			continue
		# The stretch of this piece inside [lo, hi].
		var span: float = part.s1 - part.s0
		var q0: Vector3 = part.p0.lerp(part.p1, (t0 - part.s0) / span)
		var q1: Vector3 = part.p0.lerp(part.p1, (t1 - part.s0) / span)
		node.position = (q0 + q1) * 0.5
		node.scale.x = q0.distance_to(q1) + 0.05


static func _along(p: Vector3, a: Vector2, dir: Vector2) -> float:
	return (Vector2(p.x, p.z) - a).dot(dir)


## Sideways offset (x) and height (y) of a deck path `s` meters along its
## straight line; `poly` holds (s, side, height) triples in order.
static func _deck_at(poly: PackedFloat32Array, s: float) -> Vector2:
	if poly.size() < 3:
		return Vector2.ZERO
	if s <= poly[0]:
		return Vector2(poly[1], poly[2])
	for k in range(3, poly.size(), 3):
		if s <= poly[k]:
			var t := (s - poly[k - 3]) / maxf(poly[k] - poly[k - 3], 1e-4)
			return Vector2(lerpf(poly[k - 2], poly[k + 1], t), lerpf(poly[k - 1], poly[k + 2], t))
	var n := poly.size()
	return Vector2(poly[n - 2], poly[n - 1])


## Deck clearance below which a conveyor lies on the ground, meters.
const TRESTLE_MIN := 0.35


const BRIDGE_HEIGHT := 1.4
const BRIDGE_RAMP := 3.5


## Meters along conveyor `id` (from `a` to `b`) where it crosses an older
## conveyor; it bridges over those.
func _crossings(id: int, a: Vector2, b: Vector2) -> Array:
	var out := []
	var r := b - a
	for o in records:
		if o >= id or records[o].kind != "conveyor":
			continue
		var c: Vector2 = records[o].a
		var e: Vector2 = records[o].b
		# Lines that meet at a node already join there.
		if minf(minf(c.distance_to(a), c.distance_to(b)), minf(e.distance_to(a), e.distance_to(b))) < 6.0:
			continue
		var s: Vector2 = e - c
		var den := r.cross(s)
		if absf(den) < 1e-6:
			continue
		var t := (c - a).cross(s) / den
		var u := (c - a).cross(r) / den
		if t > 0.02 and t < 0.98 and u > 0.02 and u < 0.98:
			out.append(t * r.length())
	return out


## Height of a bridge `at` meters along a conveyor.
func _lift(over: Array, at: float) -> float:
	var h := 0.0
	for x in over:
		h = maxf(h, BRIDGE_HEIGHT * smoothstep(0.0, 1.0, 1.0 - absf(at - float(x)) / BRIDGE_RAMP))
	return h


## The side of a wall away from the Core, as a unit vector on the ground.
func _wall_out(r: Dictionary) -> Vector2:
	var a: Vector2 = r.a
	var b: Vector2 = r.b
	var n := (b - a).normalized()
	n = Vector2(-n.y, n.x)
	var core := Vector2.ZERO
	for id in records:
		if records[id].kind == "core":
			core = Vector2(records[id].pos.x, records[id].pos.z)
	return n if ((a + b) * 0.5 - core).dot(n) >= 0.0 else -n


## Border posts with warning tape around the field, and its armed mines.
func _mine_field(id: int, root: Node3D, r: Dictionary, mat: Material, battle: Battle) -> void:
	var lo: Vector2 = r.a
	var hi: Vector2 = r.b
	var corners := [lo, Vector2(hi.x, lo.y), hi, Vector2(lo.x, hi.y)]
	for k in 4:
		var p0: Vector2 = corners[k]
		var p1: Vector2 = corners[(k + 1) % 4]
		var n := maxi(1, ceili(p0.distance_to(p1) / 4.0))
		var yaw := -atan2(p1.y - p0.y, p1.x - p0.x)
		for j in n:
			var q0 := p0.lerp(p1, float(j) / n)
			var q1 := p0.lerp(p1, float(j + 1) / n)
			_place(root, "field_post", mat, battle, q0, yaw, Vector3.ONE)
			_place(root, "field_tape", mat, battle, (q0 + q1) * 0.5, yaw, Vector3(q0.distance_to(q1), 1, 1))
	for m in battle.field_mines(id):
		if m.z > 0.5:
			_place(root, BuildTool.FIELD_MINE[r.kind], mat, battle, Vector2(m.x, m.y), 0.0, Vector3.ONE)


## Wire, obstacles or mines outside a wall.
func _addon(root: Node3D, r: Dictionary, mat: Material, battle: Battle) -> void:
	var a: Vector2 = r.a
	var b: Vector2 = r.b
	var length := a.distance_to(b)
	var out := _wall_out(r)
	var yaw := -atan2(b.y - a.y, b.x - a.x)
	var addon := int(r.addon)
	match addon:
		ADDON_CONCERTINA:
			for off in STRIP_OFFSETS:
				var n := maxi(1, ceili(length / 2.0))
				for k in n:
					var c := a.lerp(b, (k + 0.5) / n) + out * float(off)
					_place(root, "wire", mat, battle, c, yaw, Vector3(length / n, 1, 1))
		ADDON_OBSTACLES:
			for j in STRIP_OFFSETS.size():
				var n := maxi(1, floori(length / 3.0))
				for k in n:
					# Staggered rows.
					var t := (k + 0.5 + 0.5 * j) / (n + 0.5)
					var c := a.lerp(b, t) + out * float(STRIP_OFFSETS[j])
					_place(root, "hedgehog", mat, battle, c, yaw + k * 0.7, Vector3.ONE)
		ADDON_CLAYMORE, ADDON_BETTY:
			var n := int(r.mines) if int(r.mines) > 0 else maxi(1, floori(length / float(MINE_SPACING[addon])))
			var armed := int(r.mines_armed)
			# Models face -Z: turn that toward the outside.
			var face := atan2(-out.x, -out.y)
			for k in n:
				if k >= armed:
					break
				var c := a.lerp(b, (k + 0.5) / n) + out * MINE_OFFSET
				_place(root, "claymore" if addon == ADDON_CLAYMORE else "betty", mat, battle, c, face,
					Vector3.ONE)


func _place(root: Node3D, model: String, mat: Material, battle: Battle, c: Vector2, yaw: float,
		scale: Vector3) -> void:
	var mi := _mesh(model, mat)
	# The root sits at the origin for walls.
	mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y) - root.position
	mi.rotation.y = yaw
	mi.scale = scale
	root.add_child(mi)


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


func _built_material() -> Material:
	return K.miner_material() if others else K.toon_material()


static func _outline_material() -> StandardMaterial3D:
	if _outline == null:
		_outline = _blueprint_material().duplicate()
		_outline.albedo_color.a = 0.2
	return _outline


## Whether a Core is shown at `at`.
func core_at(at: Vector3) -> bool:
	for id in records:
		var r: Dictionary = records[id]
		if r.kind == "core" and Vector2(r.pos.x - at.x, r.pos.z - at.z).length() < 2.0:
			return true
	return false


## The structure a unit could shoot under a ground point (its footprint plus
## 1 m), or -1: no conveyors, trenches or mine fields.
func target_at(p: Vector2) -> int:
	var best := -1
	var best_d := INF
	for id in records:
		var r: Dictionary = records[id]
		if r.kind in ["conveyor", "trench", "mine_field", "laser_field", "arc_field"]:
			continue
		var d: float
		if r.kind == "wall":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b)) - 1.0
		else:
			var q := (p - Vector2(r.pos.x, r.pos.z)).abs()
			d = maxf(q.x, q.y) - Battle.footprint(r.kind) * 0.5
		if d <= 1.0 and d < best_d:
			best_d = d
			best = id
	return best


## Nearest structure id to a ground point within `radius`, or -1. Walls count
## by distance to their line.
func structure_near(p: Vector2, radius: float) -> int:
	var best := -1
	var best_d := radius
	for id in records:
		var r: Dictionary = records[id]
		var d: float
		if r.kind == "wall" or r.kind == "conveyor" or r.kind == "trench":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b))
		elif r.kind in ["mine_field", "laser_field", "arc_field"]:
			var lo: Vector2 = r.a
			var hi: Vector2 = r.b
			d = p.distance_to(p.clamp(lo, hi))
		else:
			d = p.distance_to(Vector2(r.pos.x, r.pos.z))
		if d < best_d:
			best_d = d
			best = id
	return best
