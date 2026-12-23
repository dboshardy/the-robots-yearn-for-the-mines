extends Node3D
## Hive tunnels and seismic sensors on the ground.
##
## A detected tunnel: a dashed red line from the dig front to the predicted
## exit, a red circle the size of the prediction's error and a countdown
## over it. An undetected tunnel shows only in its last seconds, as a dark
## crack at the exact exit. Seismic sensors tracking a dig pulse their amber
## lamp; a selected sensor shows its range with a ripple running out to it.

const DASH := 2.0  # meters per dash and gap
const C_LINE := Color(1.0, 0.25, 0.2, 0.85)
const C_RING := Color(1.0, 0.2, 0.15, 0.9)
const C_FILL := Color(1.0, 0.2, 0.15, 0.18)
const C_CRACK := Color(0.12, 0.08, 0.06, 0.85)
const C_RANGE := Color(1.0, 0.75, 0.3, 0.45)
const C_LAMP := Color(1.0, 0.65, 0.2)

var battle: Battle
var structures: StructureLayer
var hud: Hud
var build: BuildTool
## Latest tunnel views from the core (see Battle.tunnels).
var tunnels: Array = []

var _dyn: Node3D
var _labels := {}  # tunnel id -> Label3D
var _clock := 0.0
var _mats := {}


func _ready() -> void:
	_dyn = Node3D.new()
	add_child(_dyn)


func reset() -> void:
	tunnels = []
	for l in _labels.values():
		l.queue_free()
	_labels.clear()


func _process(delta: float) -> void:
	_clock += delta
	if battle == null:
		return
	tunnels = battle.tunnels()
	for c in _dyn.get_children():
		c.queue_free()
	var live := {}
	for t in tunnels:
		var head: Vector3 = t.head
		var exit: Vector3 = t.exit
		if bool(t.detected):
			_dashes(head, exit)
			_ring(exit, float(t.error), 0.35, C_RING)
			_disc(exit, float(t.error), C_FILL)
			var l := _label(int(t.id))
			l.text = "Tunnel %d s" % ceili(float(t.eta))
			l.position = exit + Vector3(0, 4.0, 0)
			live[int(t.id)] = true
		else:
			# Cracking open: a dark patch that grows as it opens.
			var f := clampf(1.0 - float(t.eta) / 2.0, 0.2, 1.0)
			_disc(exit, 1.0 + 2.5 * f, C_CRACK)
			_ring(exit, 1.0 + 2.5 * f, 0.25, C_CRACK)
	for id in _labels.keys():
		if not live.has(id):
			_labels[id].queue_free()
			_labels.erase(id)
	_sensors()


## Lamps on sensors that track a dig, and the range of the selected sensor.
func _sensors() -> void:
	if structures == null:
		return
	var selected := hud.inspect_id if hud else -1
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var range := Battle.sensor_range(r.kind)
		if range <= 0.0 or not bool(r.built):
			continue
		var p: Vector3 = r.pos
		var tracking := false
		for t in tunnels:
			var h: Vector3 = t.head
			if bool(t.detected) and Vector2(h.x - p.x, h.z - p.z).length() <= range:
				tracking = true
		if tracking:
			var pulse := 0.5 + 0.5 * sin(_clock * 8.0)
			var lamp := MeshInstance3D.new()
			var sm := SphereMesh.new()
			sm.radius = 0.3 + 0.25 * pulse
			sm.height = sm.radius * 2.0
			lamp.mesh = sm
			lamp.material_override = _glow(C_LAMP, 1.5 + 3.0 * pulse)
			lamp.position = p + Vector3(0, 2.9, 0)
			_dyn.add_child(lamp)
		if id == selected:
			_ring(p, range, 0.3, C_RANGE)
			# A ripple running out to the edge every two seconds.
			var f := fmod(_clock, 2.0) / 2.0
			_ring(p, maxf(range * f, 1.0), 0.2, Color(C_RANGE, 0.5 * (1.0 - f)))


func _dashes(a: Vector3, b: Vector3) -> void:
	var d := Vector2(b.x - a.x, b.z - a.z)
	var len := d.length()
	if len < 0.5:
		return
	var dir := d / len
	# Dashes crawl toward the exit.
	var s := fmod(_clock * 3.0, DASH * 2.0) - DASH * 2.0
	while s < len:
		var s0 := maxf(s, 0.0)
		var s1 := minf(s + DASH, len)
		if s1 > s0:
			var mid := Vector2(a.x, a.z) + dir * ((s0 + s1) * 0.5)
			var box := BoxMesh.new()
			box.size = Vector3(0.5, 0.08, s1 - s0)
			var mi := MeshInstance3D.new()
			mi.mesh = box
			mi.material_override = _flat(C_LINE)
			mi.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 0.25, mid.y)
			mi.rotation.y = atan2(dir.x, dir.y)
			_dyn.add_child(mi)
		s += DASH * 2.0


func _ring(at: Vector3, r: float, width: float, color: Color) -> void:
	var t := TorusMesh.new()
	t.inner_radius = maxf(r - width, 0.05)
	t.outer_radius = r + width
	t.rings = 64
	t.ring_segments = 3
	var mi := MeshInstance3D.new()
	mi.mesh = t
	mi.material_override = _flat(color)
	mi.scale = Vector3(1, 0.2, 1)
	mi.position = Vector3(at.x, battle.height_at(at.x, at.z) + 0.3, at.z)
	_dyn.add_child(mi)


func _disc(at: Vector3, r: float, color: Color) -> void:
	var cm := CylinderMesh.new()
	cm.top_radius = r
	cm.bottom_radius = r
	cm.height = 0.05
	cm.radial_segments = 40
	var mi := MeshInstance3D.new()
	mi.mesh = cm
	mi.material_override = _flat(color)
	mi.position = Vector3(at.x, battle.height_at(at.x, at.z) + 0.2, at.z)
	_dyn.add_child(mi)


func _label(id: int) -> Label3D:
	if _labels.has(id):
		return _labels[id]
	var l := Label3D.new()
	l.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	l.no_depth_test = true
	l.fixed_size = true
	l.pixel_size = 0.0006
	l.font_size = 40
	l.outline_size = 10
	l.modulate = Color(1.0, 0.45, 0.35)
	add_child(l)
	_labels[id] = l
	return l


func _flat(color: Color) -> StandardMaterial3D:
	var key := color.to_html()
	if _mats.has(key):
		return _mats[key]
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	_mats[key] = m
	return m


func _glow(color: Color, energy: float) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.albedo_color = color
	m.emission_enabled = true
	m.emission = color
	m.emission_energy_multiplier = energy
	return m
