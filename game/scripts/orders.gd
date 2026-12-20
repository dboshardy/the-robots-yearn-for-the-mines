class_name OrderTool
extends Node3D
## Orders for selected units and for the structure shown in the panel,
## control groups, and the command card the HUD draws.
##
## Units: right click moves (Selection). M then click: move. T then click:
## patrol between where each unit stands and that point. G then click a
## structure: guard it. R: retreat to the Core. H: hold ground (Selection).
## Ctrl+number: make a control group of the selection. Shift+number: add
## the selection to it. Number: select the group; twice quickly: center the
## camera on it.
##
## Guns: F free fire, H hold fire. A then drag around the gun: field of
## fire, from where the drag starts to where it ends, out to the farthest
## point dragged (at most the gun's range). C then click: cover point.
## T then click near a Hive unit: focus on it. Mortars: S then click: fire
## at that spot; Shift-click adds more spots, shelled in turn.
## Hubs: F cycles what passes (anything, ore only, ammunition only), O
## switches between splitting evenly and filling outputs in order.
## Conveyors: F cycles what they carry. Depots: Q and W lower and raise the
## ore target by 50, E and R the crate target by 4.
## Esc or right click cancels a pending order.

const GROUP_KEYS := [KEY_1, KEY_2, KEY_3, KEY_4, KEY_5, KEY_6, KEY_7, KEY_8, KEY_9, KEY_0]
const FILTERS := [7, 1, 4]  # anything, ore only, ammunition only
const FILTER_NAMES := {7: "anything", 1: "ore only", 4: "ammunition only", 0: "nothing"}
const GUNS := ["machine_gun", "autocannon", "mortar"]
const DOUBLE_TAP := 0.4

var battle: Battle
var selection: Selection
var structures: StructureLayer
var hud: Hud
var build: BuildTool
var rig: CameraRig

## Pending order waiting for a click: "", "move", "patrol", "guard",
## "field", "cover", "focus", "spot".
var pending := ""
var groups := {}  # number -> Array of unit ids
var _last_group := -1
var _last_group_t := 0.0
var _had_units := false
## Field of fire being drawn: start angle, swept angle, last angle, range.
var _drag := {}
var _spots := PackedVector2Array()
var _overlay: MeshInstance3D
var _mesh := ImmediateMesh.new()
var _fill := _material(Color(1.0, 0.85, 0.3, 0.22))


func _ready() -> void:
	_overlay = MeshInstance3D.new()
	_overlay.mesh = _mesh
	_overlay.material_override = _fill
	_overlay.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(_overlay)


func _units() -> PackedInt64Array:
	return selection.selected_ids()


func _inspected() -> Dictionary:
	if hud.inspect_id < 0:
		return {}
	return structures.records.get(hud.inspect_id, {})


## Buttons for the HUD's command card: [key text, label, tooltip, action].
func card() -> Array:
	var out := []
	if not selection.selected.is_empty():
		out.append(["RMB", "Move", "Right click a point (Shift: add a waypoint). M then click works too.", "move"])
		out.append(["H", "Hold ground", "Stay here and fight anything that comes close.", "hold"])
		out.append(["T", "Patrol", "Then click: walk back and forth between here and there, firing on the way.", "patrol"])
		out.append(["G", "Guard", "Then click a structure: stand by it and go after the Hive near it.", "guard"])
		out.append(["R", "Retreat", "Walk back to the Core at once.", "retreat"])
		return out
	var r := _inspected()
	if r.is_empty() or not r.built:
		return out
	if r.kind in GUNS:
		out.append(["F", "Free fire", "Fire at any target in range.", "free"])
		out.append(["H", "Hold fire", "Never fire.", "holdfire"])
		out.append(["A", "Field of fire", "Then drag around the gun from one edge of the arc to the other. Fires only inside it.", "field"])
		out.append(["C", "Cover point", "Then click: targets near that point come first.", "cover"])
		out.append(["T", "Focus target", "Then click a Hive unit: shoot it first.", "focus"])
		if r.kind == "mortar":
			out.append(["S", "Fire at spot", "Then click: shell that point, targets or not. Shift-click adds spots.", "spot"])
	elif r.kind == "hub":
		out.append(["F", "Lets through", "Cycle: anything, ore only, ammunition only.", "filter"])
		out.append(["O", "Outputs", "Switch between splitting evenly and filling outputs in order.", "priority"])
	elif r.kind == "conveyor":
		out.append(["F", "Carries", "Cycle: anything, ore only, ammunition only.", "filter"])
	elif r.kind == "depot":
		out.append(["Q/W", "Ore target", "Lower or raise the ore the depot keeps by 50.", "ore"])
		out.append(["E/R", "Crate target", "Lower or raise the ammunition crates it keeps by 4.", "crates"])
	elif r.kind == "factory_small":
		out.append(["Q", "Builder bot", "Queue a builder bot (60 ore).", "bot"])
		out.append(["C", "Cancel", "Remove the last unit from the queue.", "cancel"])
	return out


func _unhandled_input(event: InputEvent) -> void:
	if battle == null or not build.enabled:
		return
	if event is InputEventMouseButton:
		_mouse_button(event as InputEventMouseButton)
	elif event is InputEventMouseMotion and not _drag.is_empty():
		_drag_motion((event as InputEventMouseMotion).position)
		get_viewport().set_input_as_handled()
	elif event is InputEventKey and event.pressed and not event.echo:
		_key(event as InputEventKey)


func _mouse_button(mb: InputEventMouseButton) -> void:
	if mb.pressed and mb.button_index == MOUSE_BUTTON_LEFT and pending == "":
		var a := _card_action_at(mb.position)
		if a != "":
			_act(a, mb.shift_pressed)
			get_viewport().set_input_as_handled()
		return
	if pending == "":
		return
	if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
		_cancel()
		get_viewport().set_input_as_handled()
		return
	if mb.button_index != MOUSE_BUTTON_LEFT:
		return
	get_viewport().set_input_as_handled()
	var hit = selection.ground_hit(mb.position)
	if pending == "field":
		if mb.pressed and hit != null:
			_drag_start(Vector2(hit.x, hit.z))
		elif not mb.pressed and not _drag.is_empty():
			_drag_finish()
		return
	if not mb.pressed or hit == null:
		return
	var p := Vector2(hit.x, hit.z)
	var id := hud.inspect_id
	match pending:
		"move":
			battle.order_move(_units(), p.x, p.y, mb.shift_pressed)
		"patrol":
			battle.order_patrol(_units(), p.x, p.y)
		"guard":
			var sid := structures.structure_near(p, 6.0)
			if sid < 0:
				return
			battle.order_guard(_units(), sid)
		"cover":
			battle.fire_cover(id, p.x, p.y)
		"focus":
			battle.fire_focus_at(id, p.x, p.y)
		"spot":
			_spots.append(p)
			if mb.shift_pressed:
				return
			battle.fire_spot(id, _spots)
			_spots = PackedVector2Array()
	pending = ""


func _key(k: InputEventKey) -> void:
	var code := k.keycode
	if code == KEY_ESCAPE and pending != "":
		_cancel()
		get_viewport().set_input_as_handled()
		return
	if code == KEY_ENTER and pending == "spot" and _spots.size() > 0:
		battle.fire_spot(hud.inspect_id, _spots)
		_spots = PackedVector2Array()
		pending = ""
		get_viewport().set_input_as_handled()
		return
	var g := GROUP_KEYS.find(code)
	if g >= 0 and not build.placing() and build.mode != "menu":
		_group_key(g, k.ctrl_pressed or k.meta_pressed, k.shift_pressed)
		get_viewport().set_input_as_handled()
		return
	var action := ""
	var units := not selection.selected.is_empty()
	var r := _inspected()
	if units:
		match code:
			KEY_M: action = "move"
			KEY_T: action = "patrol"
			KEY_G: action = "guard"
			KEY_R: action = "retreat"
	elif not r.is_empty() and r.built:
		if r.kind in GUNS:
			match code:
				KEY_F: action = "free"
				KEY_H: action = "holdfire"
				KEY_A: action = "field"
				KEY_C: action = "cover"
				KEY_T: action = "focus"
				KEY_S: action = "spot" if r.kind == "mortar" else ""
		elif r.kind == "hub":
			match code:
				KEY_F: action = "filter"
				KEY_O: action = "priority"
		elif r.kind == "conveyor":
			if code == KEY_F:
				action = "filter"
		elif r.kind == "depot":
			match code:
				KEY_Q: action = "ore-"
				KEY_W: action = "ore+"
				KEY_E: action = "crates-"
				KEY_R: action = "crates+"
	if action != "":
		_act(action, k.shift_pressed)
		get_viewport().set_input_as_handled()


## Runs a command card action.
func _act(a: String, _shift: bool) -> void:
	var id := hud.inspect_id
	var r := _inspected()
	match a:
		"move", "patrol", "guard", "field", "cover", "focus", "spot":
			pending = a
			_spots = PackedVector2Array()
		"hold":
			battle.order_hold(_units())
		"retreat":
			battle.order_retreat(_units())
		"free":
			battle.fire_free(id)
		"holdfire":
			battle.fire_hold(id)
		"filter":
			var k := FILTERS.find(int(r.filter))
			var next: int = FILTERS[(k + 1) % FILTERS.size()]
			if r.kind == "hub":
				battle.hub_rule(id, next, bool(r.priority))
			else:
				battle.belt_filter(id, next)
		"priority":
			battle.hub_rule(id, int(r.filter), not bool(r.priority))
		"ore", "ore+":
			battle.depot_target(id, int(r.target_ore) + 50, int(r.target_ammo))
		"ore-":
			battle.depot_target(id, maxi(0, int(r.target_ore) - 50), int(r.target_ammo))
		"crates", "crates+":
			battle.depot_target(id, int(r.target_ore), int(r.target_ammo) + 4)
		"crates-":
			battle.depot_target(id, int(r.target_ore), maxi(0, int(r.target_ammo) - 4))
		"bot":
			battle.queue_bot(id)
		"cancel":
			battle.cancel_unit(id)


func _cancel() -> void:
	pending = ""
	_drag = {}
	_spots = PackedVector2Array()


func _group_key(g: int, bind: bool, add: bool) -> void:
	var n := (g + 1) % 10
	if bind or add:
		if selection.selected.is_empty():
			return
		var ids: Array = [] if bind or not groups.has(n) else groups[n]
		for id in selection.selected:
			if not ids.has(id):
				ids.append(id)
		groups[n] = ids
		return
	if not groups.has(n):
		return
	var alive := {}
	for id in battle.colony_ids():
		alive[id] = true
	var ids: Array = groups[n].filter(func(id): return alive.has(id))
	groups[n] = ids
	selection.selected.clear()
	for id in ids:
		selection.selected[id] = true
	hud.inspect_id = -1
	var now := Time.get_ticks_msec() / 1000.0
	if _last_group == n and now - _last_group_t < DOUBLE_TAP:
		var c = selection._selection_center()
		if c != null and rig:
			rig.position = Vector3(c.x, 0, c.z)
	_last_group = n
	_last_group_t = now


# --- Field of fire drawing ----------------------------------------------

func _gun_pos() -> Vector2:
	var r := _inspected()
	return Vector2.ZERO if r.is_empty() else Vector2(r.pos.x, r.pos.z)


func _drag_start(p: Vector2) -> void:
	var a := (p - _gun_pos()).angle()
	_drag = {"from": a, "sweep": 0.0, "last": a, "range": (p - _gun_pos()).length()}


func _drag_motion(screen: Vector2) -> void:
	var hit = selection.ground_hit(screen)
	if hit == null:
		return
	var d := Vector2(hit.x, hit.z) - _gun_pos()
	var a := d.angle()
	_drag.sweep = clampf(float(_drag.sweep) + angle_difference(float(_drag.last), a), -TAU, TAU)
	_drag.last = a
	_drag.range = maxf(float(_drag.range), d.length())


func _drag_finish() -> void:
	var max_r := Battle.weapon_range(_inspected().get("kind", "")).y
	var sweep: float = _drag.sweep
	# A click or a tiny drag gives a 20 degree arc around that direction.
	if absf(sweep) < deg_to_rad(5.0):
		_drag.from = float(_drag.from) - deg_to_rad(10.0)
		sweep = deg_to_rad(20.0)
	battle.fire_field(hud.inspect_id, _drag.from, sweep, minf(float(_drag.range), max_r))
	_drag = {}
	pending = ""


# --- Overlay --------------------------------------------------------------

func _process(_delta: float) -> void:
	if selection == null:
		return
	# Selecting units closes the structure panel.
	var has_units := not selection.selected.is_empty()
	if has_units and not _had_units:
		hud.inspect_id = -1
	_had_units = has_units
	if pending in ["field", "cover", "focus", "spot"] and _inspected().is_empty():
		_cancel()
	if pending in ["move", "patrol", "guard"] and not has_units:
		_cancel()
	hud.card_buttons = card()
	hud.pending_text = _pending_text()
	_draw_overlay()


func _pending_text() -> String:
	match pending:
		"move": return "Click where to move"
		"patrol": return "Click the far end of the patrol"
		"guard": return "Click a structure to guard"
		"field": return "Drag around the gun from one edge of the arc to the other"
		"cover": return "Click the point to cover"
		"focus": return "Click a Hive unit to focus on"
		"spot": return "Click a spot to shell (Shift-click for more, Enter to finish)" if _spots.is_empty() else "%d spots: click the last one, or Enter" % _spots.size()
	return ""


func _card_action_at(p: Vector2) -> String:
	for b in hud.card_rects:
		if (b[0] as Rect2).has_point(p):
			return b[1]
	return ""


func _draw_overlay() -> void:
	_mesh.clear_surfaces()
	var r := _inspected()
	if r.is_empty() or not (r.kind in GUNS):
		return
	var gun := Vector2(r.pos.x, r.pos.z)
	var y0: float = r.pos.y
	var max_r := Battle.weapon_range(r.kind).y
	if not _drag.is_empty():
		_wedge(gun, y0, _drag.from, _drag.sweep, minf(float(_drag.range), max_r))
		return
	var o: Dictionary = battle.fire_order(hud.inspect_id)
	match int(o.code):
		3:
			_wedge(gun, y0, o.from, o.sweep, o.range)
		4:
			_disc(o.point, 14.0)
		5:
			for p in o.points:
				_disc(p, 2.5)
	for p in _spots:
		_disc(p, 2.5)


## A filled wedge on the ground from `from`, sweeping `sweep` radians.
func _wedge(c: Vector2, y: float, from: float, sweep: float, radius: float) -> void:
	var steps := maxi(3, ceili(absf(sweep) / deg_to_rad(4.0)))
	_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	for k in steps:
		var a0 := from + sweep * float(k) / steps
		var a1 := from + sweep * float(k + 1) / steps
		var p0 := c + Vector2.from_angle(a0) * radius
		var p1 := c + Vector2.from_angle(a1) * radius
		_mesh.surface_add_vertex(Vector3(c.x, y + 0.4, c.y))
		_mesh.surface_add_vertex(_ground(p0))
		_mesh.surface_add_vertex(_ground(p1))
	_mesh.surface_end()


func _disc(c: Vector2, radius: float) -> void:
	var steps := 24
	_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	var mid := _ground(c)
	for k in steps:
		var p0 := c + Vector2.from_angle(TAU * k / steps) * radius
		var p1 := c + Vector2.from_angle(TAU * (k + 1) / steps) * radius
		_mesh.surface_add_vertex(mid)
		_mesh.surface_add_vertex(_ground(p0))
		_mesh.surface_add_vertex(_ground(p1))
	_mesh.surface_end()


func _ground(p: Vector2) -> Vector3:
	return Vector3(p.x, battle.height_at(p.x, p.y) + 0.4, p.y)


static func _material(color: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	m.no_depth_test = true
	m.render_priority = 1
	return m
