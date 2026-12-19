class_name BuildTool
extends Node3D
## Placing walls and guns.
##
## 1 wall, 2 machine gun, 3 autocannon, 4 mortar, X demolish. Esc or right
## click leaves build mode.
## Walls: left-drag from start to end. Angles snap to 15 degrees (G toggles
## snapping, hold Ctrl for a free angle); ends snap to nearby wall ends and
## guns so runs join up. Guns: left click to place; they face away from the
## Core (R turns them 45 degrees). Guns placed on a wall stand on top of it.
## The ghost is green when the spot is valid, red with the reason when not.

const M := preload("res://scripts/models.gd")
const MODES := {
	KEY_1: "wall",
	KEY_2: "machine_gun",
	KEY_3: "autocannon",
	KEY_4: "mortar",
	KEY_X: "demolish",
}
const LABELS := {
	"wall": "Wall",
	"machine_gun": "Machine gun",
	"autocannon": "Autocannon",
	"mortar": "Mortar",
	"demolish": "Demolish",
}
const SNAP_DEG := 15.0
const END_SNAP := 3.0
const WALL_MAX := 48.0
const WALL_PIECE := 8.0
const WALL_HEIGHT := 3.6

var battle: Battle
var selection: Selection
var structures: StructureLayer
var hud: Hud

var mode := ""
var snap := true
var _turn := 0.0  # extra facing for guns, radians
var _drag_from = null  # Vector2 while drawing a wall
var _ghost: Node3D
var _label: Label3D
var _ok_mat := _ghost_material(Color(0.35, 1.0, 0.45, 0.45))
var _bad_mat := _ghost_material(Color(1.0, 0.3, 0.25, 0.45))
var _ring_mat := _ghost_material(Color(1.0, 1.0, 1.0, 0.35))
var _other_ring_mat := _ghost_material(Color(0.6, 0.8, 1.0, 0.18))


func _ready() -> void:
	_ghost = Node3D.new()
	_ghost.name = "Ghost"
	add_child(_ghost)
	_label = Label3D.new()
	_label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	_label.no_depth_test = true
	_label.font_size = 40
	_label.fixed_size = true
	_label.pixel_size = 0.0005
	_label.outline_size = 10
	add_child(_label)
	_set_mode("")


func _set_mode(m: String) -> void:
	mode = m
	_drag_from = null
	_turn = 0.0
	_clear_ghost()
	_label.text = ""
	_update_bar()


func _update_bar() -> void:
	if hud == null:
		return
	if mode == "":
		hud.build_text = "Build: 1 wall  2 machine gun  3 autocannon  4 mortar  X demolish"
	else:
		var extra := ""
		match mode:
			"wall":
				extra = "drag to draw   G snap %s   Ctrl free angle" % ("on" if snap else "off")
			"demolish":
				extra = "click a structure"
			_:
				extra = "click to place   R turn"
		hud.build_text = "%s: %s   Esc or right click to leave" % [LABELS[mode], extra]


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo:
		var k := (event as InputEventKey).keycode
		if MODES.has(k):
			_set_mode("" if mode == MODES[k] else MODES[k])
			get_viewport().set_input_as_handled()
			return
		if mode == "":
			return
		match k:
			KEY_ESCAPE:
				_set_mode("")
			KEY_G:
				snap = not snap
				_update_bar()
			KEY_R:
				_turn += PI / 4.0
			_:
				return
		get_viewport().set_input_as_handled()
		return
	if mode == "":
		return
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
			_set_mode("")
			get_viewport().set_input_as_handled()
		elif mb.button_index == MOUSE_BUTTON_LEFT:
			var hit = selection.ground_hit(mb.position)
			get_viewport().set_input_as_handled()
			if hit == null:
				return
			var p := Vector2(hit.x, hit.z)
			match mode:
				"wall":
					if mb.pressed:
						_drag_from = _snap_end(p, -1.0)
					elif _drag_from != null:
						var plan := _wall_plan(_drag_from, p, mb.ctrl_pressed)
						if plan.ok:
							battle.place("wall", plan.a.x, plan.a.y, plan.b.x, plan.b.y, 0.0)
						_drag_from = null
				"demolish":
					if mb.pressed:
						var id := structures.structure_near(p, 4.0)
						if id >= 0 and structures.records[id].kind != "core":
							battle.demolish(id)
				_:
					if mb.pressed:
						var c: Dictionary = battle.check_place(mode, p.x, p.y, p.x, p.y)
						if c.ok:
							battle.place(mode, c.x, c.z, c.x, c.z, _facing(Vector2(c.x, c.z)))
	elif event is InputEventMouseMotion and mode == "wall" and _drag_from != null:
		get_viewport().set_input_as_handled()


func _process(_delta: float) -> void:
	if mode == "" or battle == null:
		return
	var vp := get_viewport()
	var hit = selection.ground_hit(vp.get_mouse_position())
	if hit == null:
		_clear_ghost()
		_label.text = ""
		return
	var p := Vector2(hit.x, hit.z)
	_clear_ghost()
	match mode:
		"wall":
			if _drag_from == null:
				var s := _snap_end(p, -1.0)
				_add_marker(s, _ok_mat)
				_label.text = ""
			else:
				var plan := _wall_plan(_drag_from, p, Input.is_key_pressed(KEY_CTRL))
				_wall_ghost(plan)
		"demolish":
			var id := structures.structure_near(p, 4.0)
			_label.text = ""
			if id >= 0:
				var r: Dictionary = structures.records[id]
				_label.text = "core cannot be removed" if r.kind == "core" else "remove %s" % LABELS.get(r.kind, r.kind)
				_label.modulate = Color(1, 0.5, 0.4)
				_label.position = r.pos + Vector3(0, 6, 0)
		_:
			_gun_ghost(p)


## Wall end snapping: to a nearby wall end or gun, else to the 2 m grid.
func _snap_end(p: Vector2, _unused: float) -> Vector2:
	var best := p
	var best_d := END_SNAP
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var pts: Array = [r.a, r.b] if r.kind == "wall" else [Vector2(r.pos.x, r.pos.z)]
		if r.kind != "wall" and Battle.weapon_range(r.kind).y == 0.0:
			continue
		for q in pts:
			var d := p.distance_to(q)
			if d < best_d:
				best_d = d
				best = q
	if best_d < END_SNAP:
		return best
	return (p / 2.0).round() * 2.0


func _wall_plan(a: Vector2, p: Vector2, free: bool) -> Dictionary:
	var d := p - a
	var length := minf(d.length(), WALL_MAX)
	var ang := d.angle()
	if snap and not free:
		var step := deg_to_rad(SNAP_DEG)
		ang = roundf(ang / step) * step
	var b := a + Vector2.from_angle(ang) * length
	# An end close to a wall end or gun joins it exactly.
	var joined := _snap_end(b, -1.0)
	if joined.distance_to(b) < END_SNAP and joined != (b / 2.0).round() * 2.0:
		b = joined
	var c: Dictionary = battle.check_place("wall", a.x, a.y, b.x, b.y)
	return {"a": a, "b": b, "ok": c.ok, "reason": c.reason}


func _wall_ghost(plan: Dictionary) -> void:
	var a: Vector2 = plan.a
	var b: Vector2 = plan.b
	var length := a.distance_to(b)
	var mat: Material = _ok_mat if plan.ok else _bad_mat
	if length > 0.5:
		var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
		var d := (b - a) / pieces
		for k in pieces:
			var c := a + d * (k + 0.5)
			var mi := MeshInstance3D.new()
			mi.mesh = M.get_mesh("wall")
			mi.material_override = mat
			mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y)
			mi.rotation.y = -atan2(d.y, d.x)
			mi.scale = Vector3(d.length() / WALL_PIECE, 1, 1)
			_ghost.add_child(mi)
	var mid := a.lerp(b, 0.5)
	_label.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 6.0, mid.y)
	_label.text = "%.0f m" % length if plan.ok else "%.0f m: %s" % [length, plan.reason]
	_label.modulate = Color(0.6, 1, 0.6) if plan.ok else Color(1, 0.5, 0.4)


func _gun_ghost(p: Vector2) -> void:
	var c: Dictionary = battle.check_place(mode, p.x, p.y, p.x, p.y)
	var at := Vector2(c.x, c.z)
	var y := battle.height_at(at.x, at.y)
	var on_wall: bool = c.get("on_wall", false)
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(mode)
	mi.material_override = _ok_mat if c.ok else _bad_mat
	mi.position = Vector3(at.x, y + (WALL_HEIGHT if on_wall else 0.0), at.y)
	mi.rotation.y = -_facing(at) - PI / 2.0
	_ghost.add_child(mi)
	var r := Battle.weapon_range(mode)
	_add_ring(Vector3(at.x, y + 0.2, at.y), r.y, _ring_mat)
	if r.x > 0.0:
		_add_ring(Vector3(at.x, y + 0.2, at.y), r.x, _bad_mat)
	# Ranges of the guns nearby, to see what the new one would overlap.
	for id in structures.records:
		var s: Dictionary = structures.records[id]
		var sr := Battle.weapon_range(s.kind)
		if sr.y == 0.0:
			continue
		var sp := Vector2(s.pos.x, s.pos.z)
		if sp.distance_to(at) < sr.y + r.y:
			_add_ring(Vector3(sp.x, s.pos.y + 0.15, sp.y), sr.y, _other_ring_mat)
	_label.position = Vector3(at.x, y + 7.0, at.y)
	_label.text = "%s%s" % [LABELS[mode], " on wall" if on_wall else ""] if c.ok else c.reason
	_label.modulate = Color(0.6, 1, 0.6) if c.ok else Color(1, 0.5, 0.4)


## Guns face away from the Core, plus any R turns.
func _facing(at: Vector2) -> float:
	return (at.angle() if at.length() > 0.1 else 0.0) + _turn


func _add_marker(p: Vector2, mat: Material) -> void:
	var s := SphereMesh.new()
	s.radius = 0.6
	s.height = 1.2
	var mi := MeshInstance3D.new()
	mi.mesh = s
	mi.material_override = mat
	mi.position = Vector3(p.x, battle.height_at(p.x, p.y) + 0.6, p.y)
	_ghost.add_child(mi)


func _add_ring(at: Vector3, radius: float, mat: Material) -> void:
	var t := TorusMesh.new()
	t.inner_radius = radius - 0.25
	t.outer_radius = radius + 0.25
	t.rings = 64
	t.ring_segments = 3
	var mi := MeshInstance3D.new()
	mi.mesh = t
	mi.material_override = mat
	mi.position = at
	mi.scale = Vector3(1, 0.2, 1)
	_ghost.add_child(mi)


func _clear_ghost() -> void:
	for c in _ghost.get_children():
		c.queue_free()


static func _ghost_material(color: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.no_depth_test = false
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m
