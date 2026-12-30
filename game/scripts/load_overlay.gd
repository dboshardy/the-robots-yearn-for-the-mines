class_name LoadOverlay
extends Node3D
## Conveyor load overlay (L): both lines of every conveyor drawn as colored
## bands by how much of their most items per minute they carry, and red where
## items wait at the end because nothing takes them (backed up). Arrowheads
## show which way each line runs: amber for ammunition, dark brown for ore and
## crystals. The five busiest lines are labeled with their items per minute.
##
## Reading it: a red band is a bottleneck downstream of it (the node at its
## end is full, or its next conveyor is). An orange line near 100% is at
## its limit: add a parallel line (U) or raise its speed (S).

const BACKED_UP := 0.3
const LABELS := 5
const C_AMMO := Color(1.0, 0.75, 0.2)
const C_RES := Color(0.35, 0.14, 0.05)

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
		var side: Vector2 = (r.b - r.a).normalized().orthogonal() * -0.4
		for key: String in ["ammo", "res"]:
			var rate := float(r[key + "_rate"])
			var flow := int(r[key + "_flow"])
			var off := side if key == "ammo" else -side
			var col := color_of(rate / cap, float(r[key + "_stall"])) if flow != 0 else color_of(0.0, 0.0)
			_band(r.a + off, r.b + off, col)
			if flow != 0:
				var a: Vector2 = r.a if flow > 0 else r.b
				var b: Vector2 = r.b if flow > 0 else r.a
				_arrows(a + off, b + off, C_AMMO if key == "ammo" else C_RES, 0.35 if key == "ammo" else 0.65)
			busiest.append([rate, id])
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


## Arrowheads about 8 m apart from `a` toward `b`, `at` of the way along each
## 8 m so those of the two lines do not cover each other.
func _arrows(a: Vector2, b: Vector2, col: Color, at: float) -> void:
	var length := a.distance_to(b)
	var dir := (b - a) / maxf(length, 0.01)
	var n := dir.orthogonal() * 0.55
	var count := maxi(1, roundi(length / 8.0))
	for k in count:
		var c := a + dir * length * (k + at) / count
		for p: Vector2 in [c + dir * 0.9, c - dir * 0.5 + n, c - dir * 0.5 - n]:
			_mesh.surface_set_color(col)
			_mesh.surface_add_vertex(Vector3(p.x, battle.height_at(p.x, p.y) + 0.75, p.y))


func _band(a: Vector2, b: Vector2, col: Color) -> void:
	var d := b - a
	if d.length() < 0.01:
		return
	var n := d.normalized().orthogonal() * 0.32
	var q := [a + n, b + n, b - n, a - n]
	var v := []
	for p: Vector2 in q:
		v.append(Vector3(p.x, battle.height_at(p.x, p.y) + 0.6, p.y))
	for w in [v[0], v[1], v[2], v[0], v[2], v[3]]:
		_mesh.surface_set_color(col)
		_mesh.surface_add_vertex(w)
