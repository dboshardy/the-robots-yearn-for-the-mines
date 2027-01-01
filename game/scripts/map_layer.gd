class_name MapLayer
extends Node3D
## What the map shows besides terrain and structures: ore and crystal
## deposits, the enemy area with its nests or gates, and the landing sites until the
## colony has landed.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")

var sites: Array = []
var _site_nodes: Array[Node3D] = []
## Per spawn node: its nest model, HP label, and the HP last shown.
var _nests: Array[MeshInstance3D] = []
var _nest_labels: Array[Label3D] = []
var _nest_hp: Array[float] = []
## Per other miner: a label over its Core, and a fallen Core's wreck shown.
var _miner_labels: Array[Label3D] = []


func build(battle: Battle) -> void:
	for c in get_children():
		c.queue_free()
	_site_nodes.clear()
	_nests.clear()
	_nest_labels.clear()
	_nest_hp.clear()
	_miner_labels.clear()
	for d in battle.deposits():
		var model := "ore_deposit" if d.kind == "ore" else "crystal_deposit"
		var r: float = d.radius
		# A patch: a few clusters spread over the deposit's area.
		var n := 3 if r < 8.0 else 5
		for k in n:
			var a := k * TAU / n + 0.4
			var off := Vector2.from_angle(a) * r * 0.5 if k > 0 else Vector2.ZERO
			var p := Vector2(d.x, d.z) + off
			var mi := MeshInstance3D.new()
			mi.mesh = M.get_mesh(model)
			mi.material_override = K.toon_material()
			mi.position = Vector3(p.x, battle.height_at(p.x, p.y), p.y)
			mi.rotation.y = a * 1.7
			mi.scale = Vector3.ONE * (1.3 if k == 0 else 0.9)
			add_child(mi)
		_ring(battle, Vector2(d.x, d.z), r,
			Color(0.74, 0.45, 0.22, 0.35) if d.kind == "ore" else Color(0.62, 0.42, 0.92, 0.35), 0.15)
	# The enemy area and its nests or gates.
	var h := battle.hive_area()
	var tint := Aliens.color(battle)
	_ring(battle, Vector2(h.x, h.y), h.z, Color(tint, 0.5), 0.6)
	_disc(battle, Vector2(h.x, h.y), h.z, Color(tint.darkened(0.35), 0.18))
	for p in battle.spawn_nodes():
		var mi := MeshInstance3D.new()
		mi.mesh = M.get_mesh(Aliens.nest(battle))
		mi.material_override = K.toon_material()
		mi.position = Vector3(p.x, battle.height_at(p.x, p.y), p.y)
		mi.rotation.y = randf() * TAU
		add_child(mi)
		_nests.append(mi)
		_nest_hp.append(1.0)
		var label := Label3D.new()
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.no_depth_test = true
		label.fixed_size = true
		label.pixel_size = 0.0005
		label.font_size = 40
		label.outline_size = 10
		label.modulate = tint.lightened(0.5)
		label.position = mi.position + Vector3(0, 7.0, 0)
		label.visible = false
		add_child(label)
		_nest_labels.append(label)
	sites = battle.sites()
	for i in sites.size():
		var s: Dictionary = sites[i]
		var root := Node3D.new()
		var at := Vector2(s.x, s.z)
		root.position = Vector3(at.x, battle.height_at(at.x, at.y), at.y)
		add_child(root)
		_site_nodes.append(root)
		var t := TorusMesh.new()
		t.inner_radius = 21.0
		t.outer_radius = 23.0
		t.rings = 64
		t.ring_segments = 3
		var mi := MeshInstance3D.new()
		mi.mesh = t
		mi.material_override = _flat(Color(0.35, 1.0, 0.6, 0.6))
		mi.scale = Vector3(1, 0.3, 1)
		mi.position.y = 0.4
		root.add_child(mi)
		var label := Label3D.new()
		label.text = "%d  %s" % [i + 1, s.style]
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.no_depth_test = true
		label.fixed_size = true
		label.pixel_size = 0.0006
		label.font_size = 48
		label.outline_size = 12
		label.modulate = Color(0.6, 1.0, 0.7)
		label.position.y = 14.0
		root.add_child(label)


## Shows each nest's HP once it is hit, and a ruin once it falls.
func update_nests(battle: Battle) -> void:
	var states := battle.nests()
	for i in mini(states.size(), _nests.size()):
		var hp: float = states[i].z
		if is_equal_approx(hp, _nest_hp[i]):
			continue
		_nest_hp[i] = hp
		var label := _nest_labels[i]
		if hp <= 0.0:
			_nests[i].mesh = M.get_mesh(Aliens.nest(battle) + "_ruin")
			label.visible = false
		else:
			label.visible = hp < 0.999
			label.text = "%s %d%%" % [Aliens.nest(battle).capitalize(), ceili(hp * 100.0)]


## Names each other miner's Core once it has been seen (it is in `others`),
## with its level and HP.
func update_miners(battle: Battle, others: StructureLayer) -> void:
	var miners := battle.miners()
	while _miner_labels.size() < miners.size():
		var label := Label3D.new()
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.no_depth_test = true
		label.fixed_size = true
		label.pixel_size = 0.0005
		label.font_size = 40
		label.outline_size = 10
		label.modulate = StructureLayer.OTHER.lightened(0.4)
		add_child(label)
		_miner_labels.append(label)
	for i in _miner_labels.size():
		var label := _miner_labels[i]
		label.visible = i < miners.size() and not bool(miners[i].fallen) and others.core_at(miners[i].at)
		if label.visible:
			var m: Dictionary = miners[i]
			label.position = m.at + Vector3(0, 12.0, 0)
			label.text = "Miner, level %d" % int(m.level)
			if float(m.core_hp) < 0.999:
				label.text += "   Core %d%%" % ceili(float(m.core_hp) * 100.0)


## Hides the site markers once the colony has landed.
func set_landed(landed: bool) -> void:
	for n in _site_nodes:
		n.visible = not landed


## Index of the site whose marker holds the ground point, or -1.
func site_at(p: Vector2) -> int:
	for i in sites.size():
		if Vector2(sites[i].x, sites[i].z).distance_to(p) < 26.0:
			return i
	return -1


func _ring(battle: Battle, c: Vector2, r: float, color: Color, lift: float) -> void:
	var t := TorusMesh.new()
	t.inner_radius = r - 0.4
	t.outer_radius = r + 0.4
	t.rings = 96
	t.ring_segments = 3
	var mi := MeshInstance3D.new()
	mi.mesh = t
	mi.material_override = _flat(color)
	mi.scale = Vector3(1, 0.2, 1)
	mi.position = Vector3(c.x, battle.height_at(c.x, c.y) + lift, c.y)
	add_child(mi)


func _disc(battle: Battle, c: Vector2, r: float, color: Color) -> void:
	var cm := CylinderMesh.new()
	cm.top_radius = r
	cm.bottom_radius = r
	cm.height = 0.1
	cm.radial_segments = 48
	var mi := MeshInstance3D.new()
	mi.mesh = cm
	mi.material_override = _flat(color)
	mi.position = Vector3(c.x, battle.height_at(c.x, c.y) + 0.3, c.y)
	add_child(mi)


static func _flat(color: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m
