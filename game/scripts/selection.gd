class_name Selection
extends Node3D
## Selecting and ordering Colony units.
##
## Left-drag: box select. Left-click: select one. Double-click: select every
## unit of that kind on screen. Shift adds to the selection. Right-click: move
## there (Shift: add a waypoint), or attack another miner's structure. H: hold ground. Esc: clear.

const RING_SIZE := {
	"walker": 1.9, "crew": 0.6, "drone": 0.8, "scout": 0.8, "anti_swarm": 1.3, "heavy_walker": 2.6,
}
const CLICK_PX := 24.0
const DRAG_PX := 6.0
const MOVE_COLOR := Color(0.35, 1.0, 0.45)
const ATTACK_COLOR := Color(1.0, 0.3, 0.2)
const HOLD_COLOR := Color(1.0, 0.85, 0.25)

var battle: Battle
var camera: Camera3D
## The other miners' structures (StructureLayer).
var others: StructureLayer
## Draws the drag box; a Control in a CanvasLayer.
var box: Control

var selected := {}  # id -> true
var _press_at := Vector2.ZERO
var _pressing := false
var _dragging := false
var _ring_mm := MultiMesh.new()
var _markers: Array = []  # [MeshInstance3D, age]


func _ready() -> void:
	var ring := TorusMesh.new()
	ring.inner_radius = 0.86
	ring.outer_radius = 1.0
	ring.rings = 24
	ring.ring_segments = 4
	_ring_mm.transform_format = MultiMesh.TRANSFORM_3D
	_ring_mm.mesh = ring
	_ring_mm.instance_count = 0
	var mi := MultiMeshInstance3D.new()
	mi.name = "SelectionRings"
	mi.multimesh = _ring_mm
	mi.material_override = _flat(MOVE_COLOR, false)
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(mi)


func selected_ids() -> PackedInt64Array:
	var out := PackedInt64Array()
	for id in selected:
		out.append(id)
	return out


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_LEFT:
			if mb.pressed:
				if mb.double_click:
					_select_kind_on_screen(mb.position, mb.shift_pressed)
					_pressing = false
				else:
					_press_at = mb.position
					_pressing = true
					_dragging = false
			elif _pressing:
				_pressing = false
				if _dragging:
					_box_select(Rect2(_press_at, mb.position - _press_at).abs(), mb.shift_pressed)
				else:
					_click_select(mb.position, mb.shift_pressed)
				_dragging = false
				_update_box(Rect2())
		elif mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed and not selected.is_empty():
			var hit = ground_hit(mb.position)
			if hit != null:
				var foe := others.target_at(Vector2(hit.x, hit.z)) if others else -1
				if foe >= 0:
					battle.order_attack(selected_ids(), foe)
				else:
					battle.order_move(selected_ids(), hit.x, hit.z, mb.shift_pressed)
				_marker(hit, ATTACK_COLOR if foe >= 0 else MOVE_COLOR)
	elif event is InputEventMouseMotion and _pressing:
		var mm := event as InputEventMouseMotion
		if not _dragging and mm.position.distance_to(_press_at) > DRAG_PX:
			_dragging = true
		if _dragging:
			_update_box(Rect2(_press_at, mm.position - _press_at).abs())
	elif event is InputEventKey and event.pressed and not event.echo:
		match (event as InputEventKey).keycode:
			KEY_H:
				if not selected.is_empty():
					battle.order_hold(selected_ids())
					var c = _selection_center()
					if c != null:
						_marker(c, HOLD_COLOR)
			KEY_ESCAPE:
				if not selected.is_empty():
					selected.clear()
					get_viewport().set_input_as_handled()


func _process(delta: float) -> void:
	_update_rings()
	for m in _markers.duplicate():
		m[1] += delta
		var t: float = m[1] / 0.9
		var node: MeshInstance3D = m[0]
		if t >= 1.0:
			node.queue_free()
			_markers.erase(m)
			continue
		node.scale = Vector3.ONE * lerpf(2.2, 0.6, t)
		(node.material_override as StandardMaterial3D).albedo_color.a = 1.0 - t


## Point on the ground under a screen position, or null.
func ground_hit(screen: Vector2):
	var o := camera.project_ray_origin(screen)
	var d := camera.project_ray_normal(screen)
	if d.y >= -1e-3:
		return null
	# March from where the ray is above any ground, then bisect.
	var t := maxf(0.0, (o.y - 45.0) / -d.y)
	var step := 2.0
	var prev := t
	for _i in 2000:
		var p := o + d * t
		if p.y <= battle.height_at(p.x, p.z):
			var lo := prev
			var hi := t
			for _j in 12:
				var mid := (lo + hi) * 0.5
				var q := o + d * mid
				if q.y <= battle.height_at(q.x, q.z):
					hi = mid
				else:
					lo = mid
			return o + d * hi
		prev = t
		t += step
	return null


func _screen_units() -> Array:
	# [id, kind, screen position] for every Colony unit in front of the camera.
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var pos := battle.colony_positions()
	var out := []
	for k in ids.size():
		var p: Vector3 = pos[k] + Vector3(0, 0.8, 0)
		if camera.is_position_behind(p):
			continue
		out.append([ids[k], kinds[k], camera.unproject_position(p)])
	return out


func _click_select(at: Vector2, add: bool) -> void:
	var best = null
	var best_d := CLICK_PX
	for u in _screen_units():
		var d: float = (u[2] as Vector2).distance_to(at)
		if d < best_d:
			best_d = d
			best = u
	if not add:
		selected.clear()
	if best != null:
		selected[best[0]] = true


func _box_select(r: Rect2, add: bool) -> void:
	if not add:
		selected.clear()
	for u in _screen_units():
		if r.has_point(u[2]):
			selected[u[0]] = true


func _select_kind_on_screen(at: Vector2, add: bool) -> void:
	var units := _screen_units()
	var kind := -1
	var best_d := CLICK_PX
	for u in units:
		var d: float = (u[2] as Vector2).distance_to(at)
		if d < best_d:
			best_d = d
			kind = u[1]
	if kind < 0:
		return
	if not add:
		selected.clear()
	var view := get_viewport().get_visible_rect()
	for u in units:
		if u[1] == kind and view.has_point(u[2]):
			selected[u[0]] = true


func _selection_center():
	var ids := battle.colony_ids()
	var pos := battle.colony_positions()
	var sum := Vector3.ZERO
	var n := 0
	for k in ids.size():
		if selected.has(ids[k]):
			sum += pos[k]
			n += 1
	return null if n == 0 else sum / n


func _update_rings() -> void:
	if battle == null:
		return
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var pos := battle.colony_positions()
	var xf: Array[Transform3D] = []
	var alive := {}
	for k in ids.size():
		if not selected.has(ids[k]):
			continue
		alive[ids[k]] = true
		var s: float = RING_SIZE.get(Battle.kind_name(kinds[k]), 1.0)
		xf.append(Transform3D(Basis().scaled(Vector3(s, 0.6, s)), pos[k] + Vector3(0, 0.08, 0)))
	# Dead units leave the selection. Skip while no snapshot has arrived.
	if ids.size() > 0 or not battle.stats().is_empty():
		for id in selected.keys():
			if not alive.has(id):
				selected.erase(id)
	if _ring_mm.instance_count < xf.size():
		_ring_mm.instance_count = maxi(16, nearest_po2(xf.size()))
	for k in xf.size():
		_ring_mm.set_instance_transform(k, xf[k])
	_ring_mm.visible_instance_count = xf.size()


func _update_box(r: Rect2) -> void:
	if box:
		box.set_meta("rect", r)
		box.queue_redraw()


func _marker(at: Vector3, color: Color) -> void:
	var ring := TorusMesh.new()
	ring.inner_radius = 0.8
	ring.outer_radius = 1.0
	ring.rings = 24
	ring.ring_segments = 4
	var mi := MeshInstance3D.new()
	mi.mesh = ring
	mi.material_override = _flat(color, true)
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	mi.position = at + Vector3(0, 0.15, 0)
	add_child(mi)
	_markers.append([mi, 0.0])


static func _flat(color: Color, fade: bool) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.albedo_color = color
	m.no_depth_test = true
	m.render_priority = 2
	if fade:
		m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	return m
