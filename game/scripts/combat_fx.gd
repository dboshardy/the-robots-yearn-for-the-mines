class_name CombatFx
extends Node3D
## Effects for the game core's combat events: tracers, muzzle flashes,
## impacts, mortar shells and blasts, death chunks and corpses.
##
## Everything small is drawn from a few pooled MultiMeshes and updated here
## each frame, so thousands of deaths cost no nodes. Big blasts (mortar
## impacts, destroyed structures) use the Explosion scene.

const M := preload("res://scripts/models.gd")
const FX := preload("res://scripts/defenses/fx.gd")
const P := preload("res://scripts/palette.gd")

## Receives alert events (see alerts.gd), when set.
var alerts: Node

const MAX_TRACERS := 800
const MAX_BITS := 4000
const MAX_CORPSES := 3000
const CORPSE_LIFE := 40.0

# Weapon numbers match game_core::weapons::WeaponKind.
const MG := 0
const AUTOCANNON := 1
const MORTAR := 2
const WALKER_GUN := 3
const RIFLE := 4
const SCATTER := 6
const LANCE := 7
const CLAYMORE := 8
const BETTY := 9
const SHOCK := 10
const WIRE := 11
const SPIT := 12
const BURST := 13
const MINE := 14
const LASER := 15
const ENERGY_CANNON := 16
const LANCER := 17
const ARC := 18
const HEAVY_CANNON := 19
const LASER_MINE := 20
const ARC_MINE := 21
## Beams: drawn the whole way at once for a moment.
const BEAMS := [LASER, LANCER, ARC]
const ASCENDANT := ["strider", "colossus"]
## Hive unit kinds (game_core::kinds::UnitKind) and how big their deaths are.
const HIVE_SIZE := {"drone": 1.0, "breacher": 1.2, "warrior": 2.2, "tunneler": 2.0, "nest": 4.0,
	"strider": 3.0, "colossus": 5.0}
# Speeds for tracer travel, m/s (rounds in the core use the same).
const SPEED := {0: 260.0, 1: 140.0, 3: 120.0, 4: 200.0, 6: 150.0, 7: 180.0, 12: 35.0, 16: 45.0, 19: 110.0}
const TRACER_COLOR := {
	0: Color(1.0, 0.85, 0.35),
	1: Color(1.0, 0.55, 0.2),
	3: Color(1.0, 0.6, 0.25),
	4: Color(1.0, 0.95, 0.6),
	6: Color(1.0, 0.75, 0.4),
	7: Color(0.6, 0.9, 1.0),
	12: Color(0.75, 1.0, 0.3),
	15: Color(0.45, 0.9, 1.0),
	16: Color(0.5, 0.95, 1.0),
	17: Color(0.55, 0.75, 1.0),
	18: Color(0.75, 0.65, 1.0),
	19: Color(1.0, 0.6, 0.25),
}

## Fog of war bytes from the core (empty: fog off) and cells per side.
## Hive deaths in fog leave no effect, so they do not give positions away.
var fog := PackedByteArray()
var fog_n := 0
const FOG_CELL := 4.0

var _tracers: Array = []  # [from, to, age, life, color, beam]
var _bits: Array = []  # [pos, vel, age, life, size, color, gravity]
var _corpses: Array = []  # [transform, birth time]
var _corpse_head := 0
var _clock := 0.0
var _sink_timer := 0.0

var _tracer_mm := MultiMesh.new()
var _bit_mm := MultiMesh.new()
var _corpse_mm := MultiMesh.new()
var _shell_mm := MultiMesh.new()


func _ready() -> void:
	var box := BoxMesh.new()
	box.size = Vector3(0.09, 0.09, 1.0)
	_tracer_mm = _pool("Tracers", box, _glow_material(), MAX_TRACERS)

	var chunk := SphereMesh.new()
	chunk.radius = 0.5
	chunk.height = 1.0
	chunk.radial_segments = 5
	chunk.rings = 2
	_bit_mm = _pool("Bits", chunk, FX.particle_material(false), MAX_BITS)

	var corpse_mat := ShaderMaterial.new()
	corpse_mat.shader = load("res://shaders/toon_fx.gdshader")
	corpse_mat.set_shader_parameter("char_amount", 0.55)
	_corpse_mm = _pool("Corpses", M.get_mesh("drone"), corpse_mat, MAX_CORPSES, false)

	var shell := SphereMesh.new()
	shell.radius = 0.28
	shell.height = 0.56
	shell.radial_segments = 6
	shell.rings = 3
	_shell_mm = _pool("Shells", shell, FX.flat_material(Color(0.15, 0.15, 0.16)), 256, false)


func _pool(n: String, mesh: Mesh, mat: Material, count: int, colors := true) -> MultiMesh:
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.use_colors = colors
	mm.mesh = mesh
	mm.instance_count = count
	mm.visible_instance_count = 0
	var mi := MultiMeshInstance3D.new()
	mi.name = n
	mi.multimesh = mm
	mi.material_override = mat
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	mi.custom_aabb = AABB(Vector3(-300, -20, -300), Vector3(600, 120, 600))
	add_child(mi)
	return mm


static func _glow_material() -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.vertex_color_use_as_albedo = true
	return m


func reset() -> void:
	_tracers.clear()
	_bits.clear()
	_corpses.clear()
	_corpse_head = 0
	_corpse_mm.visible_instance_count = 0
	_clock = 0.0


## Turns core events into effects. Call every frame.
func consume(battle: Battle) -> void:
	var e := battle.take_events()
	var n := Battle.EVENT_FLOATS
	for i in range(0, e.size(), n):
		var type := int(e[i])
		var sub := int(e[i + 1])
		var a := Vector3(e[i + 2], e[i + 3], e[i + 4])
		var b := Vector3(e[i + 5], e[i + 6], e[i + 7])
		if alerts and type in [2, 3, 7, 8, 10, 11, 12, 13]:
			alerts.on_event(type, sub, a, e[i + 9])
		match type:
			14:
				if _seen(a):
					_shield(a, e[i + 8], sub == 1)
			0:
				_shot(sub, a, b)
			1:
				_impact(sub, a)
			2:
				if _seen(a):
					_unit_died(sub, a, e[i + 8], int(e[i + 9]))
			3:
				_structure_died(Battle.struct_kind_name(sub), a)
			5:
				_ability(sub, a)
			6:
				_flare(a)
			4:
				if _seen(a):
					_sparks(a, 2, Color(0.9, 0.5, 0.6), 2.5)
			9:
				if _seen(a):
					_dirt(a, 10, 4.0)
			11:
				# The ground bursts open.
				_dirt(a, 30, 9.0)
				Explosion.spawn(self, a + Vector3(0, 0.3, 0), 0.6, [Color(0.36, 0.3, 0.24)], a.y)
			12:
				_dirt(a, 16, 5.0)
	var shells := battle.shells()
	_shell_mm.visible_instance_count = mini(shells.size(), _shell_mm.instance_count)
	for k in _shell_mm.visible_instance_count:
		_shell_mm.set_instance_transform(k, Transform3D(Basis(), shells[k]))


func _shot(weapon: int, from: Vector3, to: Vector3) -> void:
	# Muzzle flash: a short bright blob.
	if weapon == SPIT:
		if _seen(from) and _tracers.size() < MAX_TRACERS:
			_tracers.append([from, to, 0.0, maxf(from.distance_to(to) / 35.0, 0.05), TRACER_COLOR[SPIT], false])
		return
	if weapon in BEAMS:
		if (_seen(from) or _seen(to)) and _tracers.size() < MAX_TRACERS:
			_tracers.append([from, to, 0.0, 0.14, TRACER_COLOR[weapon], true])
			_add_bit(from, Vector3.ZERO, 0.1, 0.5, TRACER_COLOR[weapon], false)
		return
	if weapon == ENERGY_CANNON:
		if (_seen(from) or _seen(to)) and _tracers.size() < MAX_TRACERS:
			_add_bit(from, Vector3.ZERO, 0.2, 1.4, TRACER_COLOR[weapon], false)
			_tracers.append([from, to, 0.0, maxf(from.distance_to(to) / 45.0, 0.05), TRACER_COLOR[weapon], false])
		return
	var flash := Color(1.0, 0.9, 0.5) if weapon != MORTAR else Color(1.0, 0.7, 0.35)
	_add_bit(from, Vector3.ZERO, 0.06, 0.55 if weapon != RIFLE else 0.3, flash, false)
	if weapon == MORTAR:
		for k in 3:
			_add_bit(from + Vector3(0, 0.6, 0), Vector3(randf_range(-0.5, 0.5), 1.5, randf_range(-0.5, 0.5)),
				0.9, 0.5, Color(0.55, 0.55, 0.55), false)
		return
	if _tracers.size() >= MAX_TRACERS:
		return
	if weapon == SCATTER:
		# A spread of pellets.
		for k in 3:
			var off := Vector3(randf_range(-1.2, 1.2), 0, randf_range(-1.2, 1.2))
			_tracers.append([from, to + off, 0.0, maxf(from.distance_to(to) / 150.0, 0.04), TRACER_COLOR[SCATTER], false])
		return
	var life := maxf(from.distance_to(to) / float(SPEED.get(weapon, 200.0)), 0.04)
	if weapon == HEAVY_CANNON:
		_add_bit(from, Vector3.ZERO, 0.12, 1.4, Color(1.0, 0.8, 0.45), false)
	_tracers.append([from, to, 0.0, life, TRACER_COLOR.get(weapon, Color.WHITE), false])


func _impact(weapon: int, at: Vector3) -> void:
	match weapon:
		MORTAR:
			Explosion.spawn(self, at + Vector3(0, 0.4, 0), 0.55,
				[Color(0.33, 0.15, 0.28), Color(0.32, 0.29, 0.26)], at.y)
		AUTOCANNON, WALKER_GUN:
			_sparks(at, 4, Color(1.0, 0.7, 0.3), 5.0)
			_add_bit(at, Vector3(0, 1.0, 0), 0.4, 0.5, Color(0.45, 0.42, 0.4), false)
		LANCE:
			Explosion.spawn(self, at + Vector3(0, 0.4, 0), 0.4, [Color(0.6, 0.9, 1.0)], at.y)
		CLAYMORE:
			Explosion.spawn(self, at + Vector3(0, 0.5, 0), 0.7, [Color(0.32, 0.29, 0.26)], at.y)
			_sparks(at, 10, Color(1.0, 0.75, 0.3), 12.0)
		BETTY:
			# Springs up, then bursts at waist height.
			Explosion.spawn(self, at + Vector3(0, 1.2, 0), 0.6, [Color(0.32, 0.29, 0.26)], at.y)
			_sparks(at + Vector3(0, 1.2, 0), 8, Color(1.0, 0.75, 0.3), 9.0)
		SHOCK:
			_sparks(at, 4, Color(0.75, 0.6, 1.0), 4.0)
		WIRE:
			_sparks(at, 1, Color(0.8, 0.8, 0.8), 1.5)
		SPIT:
			_sparks(at, 4, TRACER_COLOR[SPIT], 2.5)
		BURST:
			Explosion.spawn(self, at + Vector3(0, 0.8, 0), 1.0,
				[P.HIVE_GLOW, Color(0.32, 0.29, 0.26)], at.y)
			_sparks(at, 12, P.HIVE_GLOW, 10.0)
		LASER, LANCER:
			_sparks(at, 5, TRACER_COLOR[weapon], 4.0)
		ARC:
			_sparks(at, 14, TRACER_COLOR[ARC], 7.0)
		ENERGY_CANNON:
			Explosion.spawn(self, at + Vector3(0, 0.6, 0), 0.9, [P.ASC_GLOW, Color(0.32, 0.29, 0.26)], at.y)
			_sparks(at, 10, P.ASC_GLOW, 8.0)
		HEAVY_CANNON:
			Explosion.spawn(self, at + Vector3(0, 0.6, 0), 1.0, [Color(0.32, 0.29, 0.26), Color(0.22, 0.18, 0.14)], at.y)
			_sparks(at, 10, Color(1.0, 0.75, 0.3), 12.0)
		LASER_MINE:
			# A beam straight up from the ground.
			_tracers.append([at, at + Vector3(0, 9, 0), 0.0, 0.25, TRACER_COLOR[LANCER], true])
			_sparks(at + Vector3(0, 1.5, 0), 8, TRACER_COLOR[LANCER], 5.0)
		ARC_MINE:
			for k in 16:
				var d := Vector3.FORWARD.rotated(Vector3.UP, TAU * k / 16.0)
				_add_bit(at + Vector3(0, 0.5, 0), d * 14.0, 0.4, 0.3, TRACER_COLOR[ARC], false)
		MINE:
			# A buried charge: a dirt column.
			Explosion.spawn(self, at + Vector3(0, 0.3, 0), 0.8, [Color(0.32, 0.29, 0.26), Color(0.22, 0.18, 0.14)], at.y)
			_sparks(at, 10, Color(1.0, 0.75, 0.3), 10.0)
		_:
			_sparks(at, 1, Color(1.0, 0.8, 0.4), 3.0)


## Whether a point is in sight (always, with fog off).
func _seen(at: Vector3) -> bool:
	if fog.is_empty() or fog_n == 0:
		return true
	var half := fog_n * FOG_CELL * 0.5
	var x := int(floor((at.x + half) / FOG_CELL))
	var z := int(floor((at.z + half) / FOG_CELL))
	if x < 0 or z < 0 or x >= fog_n or z >= fog_n:
		return false
	return fog[z * fog_n + x] == 2


## A scout's flare: a bright ball high over the spot, sparks falling.
func _flare(at: Vector3) -> void:
	_add_bit(at + Vector3(0, 12, 0), Vector3.ZERO, 3.0, 1.2, Color(1.0, 0.95, 0.7), false)
	_sparks(at + Vector3(0, 12, 0), 12, Color(1.0, 0.85, 0.5), 3.0)


## Ability numbers match game_core::abilities::Ability.
func _ability(ability: int, at: Vector3) -> void:
	match ability:
		0:  # Overdrive: a hot flash over the walker.
			_sparks(at + Vector3(0, 2.4, 0), 8, Color(1.0, 0.45, 0.15), 4.0)
		1:  # Sprint: a puff of dust.
			for k in 4:
				_add_bit(at + Vector3(0, 0.2, 0), Vector3(randf_range(-1, 1), 0.6, randf_range(-1, 1)),
					0.6, 0.4, Color(0.6, 0.55, 0.5), false)
		2:  # Emergency repair: a green ring of sparks, 12 m out.
			for k in 24:
				var d := Vector3.FORWARD.rotated(Vector3.UP, TAU * k / 24.0)
				_add_bit(at + Vector3(0, 0.6, 0), d * 12.0, 1.0, 0.35, Color(0.35, 1.0, 0.5), false)


func _unit_died(kind: int, at: Vector3, heading: float, weapon: int) -> void:
	var name := Battle.kind_name(kind)
	if not HIVE_SIZE.has(name):
		# Colony losses: a small blast and metal chunks.
		var power := 0.35
		match name:
			"walker", "anti_swarm": power = 0.8
			"heavy_walker": power = 1.3
		Explosion.spawn(self, at + Vector3(0, 1.0, 0), power, [], at.y)
		return
	var chit := P.HIVE_CHITIN
	var glow := P.HIVE_GLOW
	if name in ASCENDANT:
		# Shell plates thrown off, a flash of its light.
		var size: float = HIVE_SIZE[name]
		Explosion.spawn(self, at + Vector3(0, 0.8 * size, 0), 0.4 * size, [P.ASC_GLOW, P.ASC_DARK], at.y)
		for k in int(6 * size):
			var v := Vector3(randf_range(-1, 1), randf_range(0.8, 1.6), randf_range(-1, 1)) * 4.0 * size
			_add_bit(at + Vector3(0, 0.9 * size, 0), v, 1.4, 0.3 * size, P.ASC_SHELL if k % 2 else P.ASC_DARK, true)
		_sparks(at + Vector3(0, size, 0), int(5 * size), P.ASC_GLOW, 6.0)
		return
	if name != "drone":
		# Specialists: a burst of chunks sized to the body; breachers go off.
		var size: float = HIVE_SIZE[name]
		for k in int(6 * size):
			var v := Vector3(randf_range(-1, 1), randf_range(0.8, 1.6), randf_range(-1, 1)) * 4.0 * size
			_add_bit(at + Vector3(0, 0.6 * size, 0), v, 1.2, 0.25 * size, chit if k % 2 else P.HIVE_DARK, true)
		_sparks(at, int(4 * size), glow, 5.0)
		return
	match weapon:
		MORTAR, CLAYMORE, BETTY, LANCE, MINE:
			# Blown apart.
			for k in 6:
				var v := Vector3(randf_range(-1, 1), randf_range(0.8, 1.6), randf_range(-1, 1)) * 6.0
				_add_bit(at + Vector3(0, 0.4, 0), v, 1.1, 0.22, chit if k % 2 else P.HIVE_DARK, true)
			_sparks(at, 3, glow, 4.0)
			return
		AUTOCANNON, WALKER_GUN:
			# Torso blown off: one large chunk thrown, legs left behind.
			var back := Vector3(-cos(heading), 0, -sin(heading))
			_add_bit(at + Vector3(0, 0.5, 0), back * 5.0 + Vector3(0, 4.0, 0), 1.0, 0.4, chit, true)
			_sparks(at, 3, glow, 3.0)
		_:
			# Cut to pieces.
			for k in 3:
				var v := Vector3(randf_range(-1, 1), randf_range(0.5, 1.0), randf_range(-1, 1)) * 3.0
				_add_bit(at + Vector3(0, 0.4, 0), v, 0.8, 0.18, chit if k else glow, true)
	_add_corpse(at, heading)


## An Ascendant shield: a few glints on its surface when hit; a burst of
## light outward when it goes down.
func _shield(at: Vector3, radius: float, down: bool) -> void:
	var r := radius * 1.5 + 0.5
	if down:
		for k in 28:
			var d := Vector3(randf_range(-1, 1), randf_range(-0.4, 1), randf_range(-1, 1)).normalized()
			_add_bit(at + d * r, d * 6.0, 0.5, 0.45, P.ASC_GLOW, false)
		return
	for k in 2:
		var d := Vector3(randf_range(-1, 1), randf_range(-0.2, 1), randf_range(-1, 1)).normalized()
		_add_bit(at + d * r, Vector3.ZERO, 0.18, 0.7, Color(P.ASC_GLOW, 0.8), false)


func _structure_died(kind: String, at: Vector3) -> void:
	var power := 1.6
	match kind:
		"core":
			power = 5.0
		"wall":
			power = 1.4
		"drill_large", "munitions_plant", "factory_small":
			power = 3.0
		"factory_medium", "factory_large":
			power = 4.0
	Explosion.spawn(self, at + Vector3(0, 1.5, 0), power, [], at.y)


## Clods of dirt thrown up from the ground.
func _dirt(at: Vector3, count: int, speed: float) -> void:
	for k in count:
		var v := Vector3(randf_range(-0.6, 0.6), randf_range(0.8, 1.4), randf_range(-0.6, 0.6)) * speed
		_add_bit(at + Vector3(0, 0.2, 0), v, 1.2, randf_range(0.15, 0.4), Color(0.36, 0.3, 0.24), true)


func _sparks(at: Vector3, count: int, color: Color, speed: float) -> void:
	for k in count:
		var v := Vector3(randf_range(-1, 1), randf_range(0.3, 1.2), randf_range(-1, 1)).normalized() * speed
		_add_bit(at, v, 0.25, 0.09, color, true)


func _add_bit(pos: Vector3, vel: Vector3, life: float, size: float, color: Color, gravity: bool) -> void:
	if _bits.size() >= MAX_BITS:
		return
	_bits.append([pos, vel, 0.0, life, size, color, gravity])


func _add_corpse(at: Vector3, heading: float) -> void:
	var b := Basis(Vector3.UP, -heading - PI / 2.0).scaled(Vector3(1.0, 0.35, 1.0))
	var t := Transform3D(b, at + Vector3(0, -0.05, 0))
	var slot := _corpses.size()
	if slot < MAX_CORPSES:
		_corpses.append([t, _clock])
	else:
		slot = _corpse_head
		_corpses[slot] = [t, _clock]
		_corpse_head = (_corpse_head + 1) % MAX_CORPSES
	_corpse_mm.visible_instance_count = _corpses.size()
	_corpse_mm.set_instance_transform(slot, t)


func _process(delta: float) -> void:
	# Tracers: a streak that travels from muzzle to target.
	var live := 0
	var k := 0
	while k < _tracers.size():
		var t: Array = _tracers[k]
		t[2] += delta
		if t[2] >= t[3]:
			_tracers[k] = _tracers[_tracers.size() - 1]
			_tracers.pop_back()
			continue
		var from: Vector3 = t[0]
		var to: Vector3 = t[1]
		var dir := to - from
		var dist := dir.length()
		if dist < 0.01:
			k += 1
			continue
		var beam: bool = t[5]
		var length := dist if beam else minf(3.0, dist)
		var head: Vector3 = to if beam else from + dir * (float(t[2]) / float(t[3]))
		var basis := Basis.looking_at(dir / dist, Vector3.UP if absf(dir.y) < dist * 0.99 else Vector3.RIGHT)
		basis = basis.scaled(Vector3(1, 1, length))
		_tracer_mm.set_instance_transform(live, Transform3D(basis, head - dir / dist * length * 0.5))
		_tracer_mm.set_instance_color(live, t[4])
		live += 1
		k += 1
	_tracer_mm.visible_instance_count = live

	# Bits: flashes, sparks, chunks and puffs.
	live = 0
	k = 0
	while k < _bits.size():
		var b: Array = _bits[k]
		b[2] += delta
		if b[2] >= b[3]:
			_bits[k] = _bits[_bits.size() - 1]
			_bits.pop_back()
			continue
		if b[6]:
			b[1] += Vector3(0, -18.0, 0) * delta
		b[0] += b[1] * delta
		var f: float = b[2] / b[3]
		var s: float = float(b[4]) * (1.0 - f * 0.7)
		_bit_mm.set_instance_transform(live, Transform3D(Basis().scaled(Vector3.ONE * s), b[0]))
		_bit_mm.set_instance_color(live, b[5])
		live += 1
		k += 1
	_bit_mm.visible_instance_count = live

	# Corpses: lie still, then sink into the ground. Checked a few times a
	# second; only old ones move.
	_clock += delta
	_sink_timer -= delta
	if _sink_timer <= 0.0:
		_sink_timer = 0.25
		for c in _corpses.size():
			var e: Array = _corpses[c]
			var age: float = _clock - e[1]
			if age < CORPSE_LIFE - 5.0:
				continue
			var t: Transform3D = e[0]
			t.origin.y -= 10.0 if age > CORPSE_LIFE else (age - CORPSE_LIFE + 5.0) / 5.0 * 0.6
			_corpse_mm.set_instance_transform(c, t)
