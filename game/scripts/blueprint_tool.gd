class_name BlueprintTool
extends Node3D
## Blueprints: copy a group of structures and stamp it elsewhere.
##
## Ctrl+C (or the Blueprint button): drag a rectangle; every structure
## whose center is inside it (but the Core) is copied, relative to the grid
## point nearest the middle. Stamping starts at once.
## Ctrl+V (or the Stamp button): the copy follows the mouse as a ghost,
## green where a piece fits and red where it does not. R turns it a
## quarter turn; left click places every piece that fits as a
## construction site (Shift-click keeps the stamp for more); Esc or right
## click leaves. Builders build stamped sites like any other, and their
## ore is paid as they build. The last copy is kept for the battle.

var battle: Battle
var hud: Hud
var build: BuildTool
var selection: Selection

## "", "copy" or "stamp".
var mode := ""
## The last copy: Battle.PIECE_FLOATS floats a piece.
var pieces := PackedFloat32Array()
var _turns := 0
var _from = null  # Vector2 while dragging the copy rectangle
var _mesh := ImmediateMesh.new()
var _view: MeshInstance3D
var _label: Label3D


func _ready() -> void:
	_view = MeshInstance3D.new()
	_view.mesh = _mesh
	_view.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.vertex_color_use_as_albedo = true
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	_view.material_override = m
	add_child(_view)
	_label = Label3D.new()
	_label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	_label.no_depth_test = true
	_label.font_size = 40
	_label.fixed_size = true
	_label.pixel_size = 0.0005
	_label.outline_size = 12
	add_child(_label)


func count() -> int:
	return pieces.size() / Battle.PIECE_FLOATS


func active() -> bool:
	return mode != ""


## Starts copying (drag a rectangle next).
func start_copy() -> void:
	build._set_mode("")
	selection.selected.clear()
	hud.inspect_id = -1
	mode = "copy"
	_from = null
	_bar()


## Starts stamping the last copy, if there is one.
func start_stamp() -> void:
	if count() == 0:
		return
	build._set_mode("")
	selection.selected.clear()
	hud.inspect_id = -1
	mode = "stamp"
	_bar()


func stop() -> void:
	mode = ""
	_from = null
	_mesh.clear_surfaces()
	_label.text = ""
	build._update_bar()


func _bar() -> void:
	match mode:
		"copy":
			hud.build_text = "Blueprint: drag a rectangle over the structures to copy   Esc or right click to leave"
		"stamp":
			hud.build_text = "Stamp blueprint (%d pieces): click to place   Shift-click keep stamping   R turn   Esc or right click to leave" % count()


func _unhandled_input(event: InputEvent) -> void:
	if not build.enabled:
		return
	if event is InputEventKey and event.pressed and not event.echo:
		var k := event as InputEventKey
		if k.ctrl_pressed or k.meta_pressed:
			if k.keycode == KEY_C:
				start_copy()
				get_viewport().set_input_as_handled()
			elif k.keycode == KEY_V and count() > 0:
				start_stamp()
				get_viewport().set_input_as_handled()
			return
		if mode == "":
			return
		match k.keycode:
			KEY_ESCAPE:
				stop()
			KEY_R:
				if mode == "stamp":
					_turns = (_turns + 1) % 4
			_:
				# Other keys (the build menus) leave the tool.
				if k.keycode in [KEY_B, KEY_V, KEY_X]:
					stop()
				return
		get_viewport().set_input_as_handled()
		return
	if mode == "":
		return
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
			stop()
			get_viewport().set_input_as_handled()
			return
		if mb.button_index != MOUSE_BUTTON_LEFT:
			return
		var hit = selection.ground_hit(mb.position)
		get_viewport().set_input_as_handled()
		if hit == null:
			return
		var p := Vector2(hit.x, hit.z)
		if mode == "copy":
			if mb.pressed:
				_from = p
			elif _from != null:
				var from: Vector2 = _from
				_from = null
				var copied := battle.copy_blueprint(from.x, from.y, p.x, p.y)
				if copied.is_empty():
					_label.text = "nothing to copy here"
					return
				pieces = copied
				_turns = 0
				start_stamp()
		elif mode == "stamp" and mb.pressed:
			battle.stamp(pieces, p.x, p.y, _turns)
			if not mb.shift_pressed:
				stop()
	elif event is InputEventMouseMotion and mode != "":
		get_viewport().set_input_as_handled()


func _process(_delta: float) -> void:
	if mode == "":
		return
	_mesh.clear_surfaces()
	var hit = selection.ground_hit(get_viewport().get_mouse_position())
	if hit == null:
		return
	var p := Vector2(hit.x, hit.z)
	if mode == "copy":
		_label.position = hit + Vector3(0, 3, 0)
		if _from == null:
			_label.text = "drag over the structures to copy"
			return
		var from: Vector2 = _from
		_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
		_rect(from, p, Color(0.3, 0.9, 1.0, 0.18))
		_mesh.surface_end()
		_label.text = "%d x %d m" % [int(absf(p.x - from.x)), int(absf(p.y - from.y))]
		return
	# Stamp: every piece where it would go.
	var fits := 0
	var ore := 0.0
	var load := 0.0
	_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	for i in count():
		var pc := Battle.blueprint_piece(pieces, i, p.x, p.y, _turns)
		if pc.is_empty():
			continue
		var kind: String = pc.kind
		var a: Vector2 = pc.a
		var b: Vector2 = pc.b
		var ok := true
		if kind == "conveyor":
			load += a.distance_to(b) * Battle.power_load(kind)
		elif kind in BuildTool.FIELDS:
			load += float(battle.check_field(kind, a.x, a.y, b.x, b.y, float(pc.yaw)).get("mw", 0.0))
		else:
			load += Battle.power_load(kind)
		if kind != "conveyor":
			var c := battle.check_place(kind, a.x, a.y, b.x, b.y)
			ok = bool(c.ok)
			ore += float(c.get("cost", 0.0))
		else:
			ore += a.distance_to(b) * Battle.ore_cost("conveyor")
		if ok:
			fits += 1
		var col := Color(0.35, 1.0, 0.45, 0.5) if ok else Color(1.0, 0.3, 0.25, 0.5)
		if kind == "conveyor":
			col = Color(0.3, 0.9, 1.0, 0.6)
			_line(a, b, 0.5, col)
		elif kind == "wall" or kind == "trench":
			_line(a, b, 1.6, col)
		elif kind in BuildTool.FIELDS:
			_rect(a, b, col)
		else:
			var h := Battle.footprint(kind) * 0.5
			_rect(a - Vector2(h, h), a + Vector2(h, h), col)
			# Facing tick for guns.
			if Battle.weapon_range(kind).y > 0.0:
				var d := Vector2.from_angle(float(pc.yaw))
				_line(a, a + d * (h + 1.5), 0.3, Color(1, 1, 1, 0.8))
	_mesh.surface_end()
	_label.position = hit + Vector3(0, 4, 0)
	_label.text = "%d of %d pieces fit   about %d ore, %s MW" % [fits, count(), int(ore), Hud.mw(load)]
	var st := battle.stats()
	var free := float(st.get("power_supply", 0.0)) - float(st.get("power_used", 0.0))
	if bool(st.get("power_metered", false)) and load > free:
		_label.text += "\nonly %s MW free: pieces past that are left out" % Hud.mw(maxf(free, 0.0))


func _y(p: Vector2) -> float:
	return battle.height_at(p.x, p.y) + 0.25


func _rect(p: Vector2, q: Vector2, col: Color) -> void:
	var lo := Vector2(minf(p.x, q.x), minf(p.y, q.y))
	var hi := Vector2(maxf(p.x, q.x), maxf(p.y, q.y))
	var y := _y((lo + hi) * 0.5)
	var c := [Vector3(lo.x, y, lo.y), Vector3(hi.x, y, lo.y), Vector3(hi.x, y, hi.y), Vector3(lo.x, y, hi.y)]
	for v in [c[0], c[1], c[2], c[0], c[2], c[3]]:
		_mesh.surface_set_color(col)
		_mesh.surface_add_vertex(v)


func _line(a: Vector2, b: Vector2, width: float, col: Color) -> void:
	var d := b - a
	if d.length() < 0.01:
		d = Vector2(0.01, 0)
	var n := d.normalized().orthogonal() * width * 0.5
	var c := [a + n, b + n, b - n, a - n]
	var v := []
	for q: Vector2 in c:
		v.append(Vector3(q.x, _y(q), q.y))
	for w in [v[0], v[1], v[2], v[0], v[2], v[3]]:
		_mesh.surface_set_color(col)
		_mesh.surface_add_vertex(w)
