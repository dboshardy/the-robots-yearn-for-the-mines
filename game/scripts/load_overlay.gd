class_name LoadOverlay
extends Node3D
## Conveyor load overlay (L): every conveyor drawn as a colored band by how
## much of its most items per minute it carries, and red where items wait
## at its end because nothing takes them (backed up). The five busiest
## conveyors are labeled with their items per minute.
##
## Reading it: a red line is a bottleneck downstream of it (the node at its
## end is full, or its next conveyor is). An orange line near 100% is at
## its limit: add a parallel line (U) or raise its speed (S).

const BACKED_UP := 0.3
const LABELS := 5

var battle: Battle
var structures: StructureLayer
var on := false
var _mesh := ImmediateMesh.new()
var _labels: Array[Label3D] = []
var _t := 0.0


func _ready() -> void:
	var mi := MeshInstance3D.new()
	mi.mesh = _mesh
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.vertex_color_use_as_albedo = true
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	m.no_depth_test = true
	mi.material_override = m
	add_child(mi)
	for k in LABELS:
		var l := Label3D.new()
		l.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		l.no_depth_test = true
		l.fixed_size = true
		l.pixel_size = 0.0005
		l.font_size = 34
		l.outline_size = 10
		l.visible = false
		add_child(l)
		_labels.append(l)


func toggle() -> void:
	on = not on
	if not on:
		_mesh.clear_surfaces()
		for l in _labels:
			l.visible = false


## Color for a conveyor: share of its limit in use, or backed up.
static func color_of(use: float, stall: float) -> Color:
	if stall >= BACKED_UP:
		return Color(1.0, 0.2, 0.2, 0.85)
	if use < 0.05:
		return Color(0.55, 0.55, 0.6, 0.6)
	if use < 0.5:
		return Color(0.3, 0.85, 1.0, 0.8).lerp(Color(0.4, 1.0, 0.45, 0.8), use / 0.5)
	return Color(0.4, 1.0, 0.45, 0.8).lerp(Color(1.0, 0.6, 0.15, 0.85), clampf((use - 0.5) / 0.5, 0.0, 1.0))


func _process(delta: float) -> void:
	if not on:
		return
	# Rates change once a second in the core; redraw a few times a second.
	_t -= delta
	if _t > 0.0:
		return
	_t = 0.25
	_mesh.clear_surfaces()
	var busiest := []
	var any := false
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		if r.kind != "conveyor" or not r.built:
			continue
		if not any:
			_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
			any = true
		var cap := maxf(float(r.max_rate), 1.0)
		var use := float(r.rate) / cap
		_band(r.a, r.b, color_of(use, float(r.stall)))
		busiest.append([float(r.rate), id])
	if any:
		_mesh.surface_end()
	busiest.sort_custom(func(x: Array, y: Array) -> bool: return x[0] > y[0])
	for k in LABELS:
		var l := _labels[k]
		if k >= busiest.size() or float(busiest[k][0]) < 1.0:
			l.visible = false
			continue
		var r: Dictionary = structures.records[busiest[k][1]]
		var mid: Vector2 = (r.a + r.b) * 0.5
		l.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 2.5, mid.y)
		l.text = "%d/min (%d%%)" % [int(busiest[k][0]), roundi(float(busiest[k][0]) / maxf(float(r.max_rate), 1.0) * 100.0)]
		l.visible = true


func _band(a: Vector2, b: Vector2, col: Color) -> void:
	var d := b - a
	if d.length() < 0.01:
		return
	var n := d.normalized().orthogonal() * 0.6
	var q := [a + n, b + n, b - n, a - n]
	var v := []
	for p: Vector2 in q:
		v.append(Vector3(p.x, battle.height_at(p.x, p.y) + 0.6, p.y))
	for w in [v[0], v[1], v[2], v[0], v[2], v[3]]:
		_mesh.surface_set_color(col)
		_mesh.surface_add_vertex(w)
