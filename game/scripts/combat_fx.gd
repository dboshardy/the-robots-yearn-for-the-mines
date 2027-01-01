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
var sound := SoundFx.new()

const MAX_TRACERS := 800
const MAX_BITS := 4000
const MAX_CORPSES := 3000
const CORPSE_LIFE := 40.0
const MAX_CHARRED := 1500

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
const GATLING := 22
const FLAME := 23
const FIRE := 24
const BLAST := 25
## Ammunition numbers match game_core::weapons::Ammo.
const AMMO_CHAIN := 1
const AMMO_EXPLODING := 2
const AMMO_INCENDIARY := 3
## Flame colors, hottest first.
const FLAME_COLORS := [Color(1.0, 0.92, 0.55), Color(1.0, 0.62, 0.18), Color(0.95, 0.32, 0.08)]
const SMOKE := Color(0.22, 0.21, 0.2)
## Deaths that blow a drone apart.
const BLOWN_APART := [MORTAR, CLAYMORE, BETTY, LANCE, MINE, BLAST, HEAVY_CANNON, BURST, ENERGY_CANNON]
## Beams: drawn the whole way at once for a moment.
const BEAMS := [LASER, LANCER, ARC]
const ASCENDANT := ["strider", "colossus", "gate"]
## The sound each weapon makes when it fires (see SoundFx).
const SHOT_SOUND := {
	MG: "machine_gun", WALKER_GUN: "machine_gun", RIFLE: "rifle", SCATTER: "rifle",
	GATLING: "gatling", AUTOCANNON: "autocannon", MORTAR: "mortar",
	HEAVY_CANNON: "cannon", LANCE: "cannon", FLAME: "flame",
	LASER: "laser", LANCER: "laser", ENERGY_CANNON: "energy", ARC: "arc",
}
## The sound each blast makes where it lands.
const IMPACT_SOUND := {
	MORTAR: "explosion_small", BLAST: "explosion_small", CLAYMORE: "explosion_small",
	BETTY: "explosion_small", LANCE: "explosion_small", MINE: "explosion_small",
	HEAVY_CANNON: "explosion_large", BURST: "explosion_large", ENERGY_CANNON: "explosion_large",
	ARC_MINE: "arc", LASER_MINE: "laser",
}
## Blasts that leave a scorch on the ground, and its radius.
const SCORCH := {
	MORTAR: 1.6, HEAVY_CANNON: 2.2, BURST: 2.0, MINE: 1.8, ENERGY_CANNON: 2.0,
	CLAYMORE: 1.2, BETTY: 1.0, BLAST: 0.6, LANCE: 1.2,
}
const MAX_SCORCH := 800
const SCORCH_LIFE := 30.0
## Hive unit kinds (game_core::kinds::UnitKind) and how big their deaths are.
const HIVE_SIZE := {"drone": 1.0, "breacher": 1.2, "warrior": 2.2, "tunneler": 2.0, "nest": 4.0,
	"strider": 3.0, "colossus": 5.0, "gate": 5.0}
# Speeds for tracer travel, m/s (rounds in the core use the same).
const SPEED := {0: 260.0, 1: 140.0, 3: 120.0, 4: 200.0, 6: 150.0, 7: 180.0, 12: 35.0, 16: 45.0, 19: 110.0,
	22: 260.0}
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
	22: Color(1.0, 0.8, 0.3),
}
## Tracer color by ammunition (standard keeps the weapon's).
const AMMO_COLOR := {1: Color(0.85, 0.9, 1.0), 2: Color(1.0, 0.35, 0.2), 3: Color(1.0, 0.5, 0.1)}

## Fog of war bytes from the core (empty: fog off) and cells per side.
## Hive deaths in fog leave no effect, so they do not give positions away.
var fog := PackedByteArray()
var fog_n := 0
const FOG_CELL := 4.0

var _tracers: Array = []  # [from, to, age, life, color, beam]
var _bits: Array = []  # [pos, vel, age, life, size, color, gravity, glow]
var _corpses: Array = []  # [transform, birth time]
var _corpse_head := 0
var _clock := 0.0
var _sink_timer := 0.0

var _tracer_mm := MultiMesh.new()
var _bit_mm := MultiMesh.new()
## Bits that give light (flames, embers): unshaded, full color.
var _glow_mm := MultiMesh.new()
## Bits that float (smoke, dust): soft sprites that fade out.
var _soft_mm := MultiMesh.new()
var _corpse_mm := MultiMesh.new()
## Burnt drones: the same pool rules, fully charred and flatter.
var _charred: Array = []
var _charred_head := 0
var _charred_mm := MultiMesh.new()
## Scorch marks: [transform, time made].
var _scorches: Array = []
var _scorch_head := 0
var _scorch_mm := MultiMesh.new()
var _shell_mm := MultiMesh.new()


func _ready() -> void:
	add_child(sound)
	var box := BoxMesh.new()
	box.size = Vector3(0.09, 0.09, 1.0)
	_tracer_mm = _pool("Tracers", box, _glow_material(), MAX_TRACERS)

	var chunk := SphereMesh.new()
	chunk.radius = 0.5
	chunk.height = 1.0
	chunk.radial_segments = 5
	chunk.rings = 2
	_bit_mm = _pool("Bits", chunk, FX.particle_material(false), MAX_BITS)
	var quad := QuadMesh.new()
	quad.size = Vector2(1.6, 1.6)
	_glow_mm = _pool("GlowBits", quad, _sprite_material(true), MAX_BITS)
	_soft_mm = _pool("SoftBits", quad, _sprite_material(false), MAX_BITS)

	var corpse_mat := ShaderMaterial.new()
	corpse_mat.shader = load("res://shaders/toon_fx.gdshader")
	corpse_mat.set_shader_parameter("char_amount", 0.55)
	_corpse_mm = _pool("Corpses", M.get_mesh("drone"), corpse_mat, MAX_CORPSES, false)
	var charred_mat := ShaderMaterial.new()
	charred_mat.shader = corpse_mat.shader
	charred_mat.set_shader_parameter("char_amount", 1.0)
	_charred_mm = _pool("Charred", M.get_mesh("drone"), charred_mat, MAX_CHARRED, false)

	var disc := CylinderMesh.new()
	disc.top_radius = 1.0
	disc.bottom_radius = 1.0
	disc.height = 0.02
	disc.radial_segments = 12
	disc.rings = 1
	_scorch_mm = _pool("Scorch", disc, FX.particle_material(false), MAX_SCORCH)

	var shell := SphereMesh.new()
	shell.radius = 0.28
	shell.height = 0.56
	shell.radial_segments = 6
	shell.rings = 3
	_shell_mm = _pool("Shells", shell, FX.flat_material(Color(0.15, 0.15, 0.16)), 256, false)


## Soft camera-facing sprite for pooled bits: additive for flames, alpha
## blended for smoke. Instance color carries tint and fade.
static func _sprite_material(additive: bool) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.vertex_color_use_as_albedo = true
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	if additive:
		m.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
	m.billboard_mode = BaseMaterial3D.BILLBOARD_ENABLED
	m.billboard_keep_scale = true
	m.albedo_texture = Effects.puff_texture()
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m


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
	mi.custom_aabb = AABB(Vector3(-800, -20, -800), Vector3(1600, 120, 1600))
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
	_charred.clear()
	_charred_head = 0
	_charred_mm.visible_instance_count = 0
	_scorches.clear()
	_scorch_head = 0
	_scorch_mm.visible_instance_count = 0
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
		# Another miner's losses are no alert.
		var ours := not (type in [2, 3] and b.x > 0.5)
		if alerts and ours and type in [2, 3, 7, 8, 10, 11, 12, 13, 16, 17, 18, 19]:
			alerts.on_event(type, sub, a, e[i + 9])
		match type:
			14:
				if _seen(a):
					_shield(a, e[i + 8], sub == 1)
			0:
				_shot(sub, a, b, int(e[i + 8]))
			15:
				if _seen(a):
					_burning(a, e[i + 8])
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


func _shot(weapon: int, from: Vector3, to: Vector3, ammo := 0) -> void:
	if SHOT_SOUND.has(weapon) and _seen(from):
		sound.play(SHOT_SOUND[weapon], from)
	if weapon == FLAME:
		if _seen(from) or _seen(to):
			_flame_stream(from, to)
		return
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
			_add_bit(from + Vector3(0, 0.2, 0), Vector3(randf_range(-0.5, 0.5), 1.5, randf_range(-0.5, 0.5)),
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
	var color: Color = AMMO_COLOR.get(ammo, TRACER_COLOR.get(weapon, Color.WHITE))
	_tracers.append([from, to, 0.0, life, color, false])
	if ammo == AMMO_CHAIN and _tracers.size() < MAX_TRACERS:
		# The second round on the chain, beside the first.
		var side := (to - from).cross(Vector3.UP).normalized() * 0.35
		_tracers.append([from + side, to + side, 0.0, life, color, false])
	elif ammo == AMMO_INCENDIARY:
		# A few embers fall off the round's path.
		_add_flame(from.lerp(to, 0.5), Vector3(0, -1.0, 0), 0.4, 0.2, FLAME_COLORS[1])


## The flamethrower's stream: blobs thrown from the nozzle that swell and
## cool as they fly, reaching a little past the aim point.
func _flame_stream(from: Vector3, to: Vector3) -> void:
	var dir := to - from
	var dist := dir.length()
	if dist < 0.1:
		return
	var reach := dist + 3.0
	var v := dir / dist * 32.0
	var life := reach / 32.0
	for k in 7:
		var jitter := Vector3(randf_range(-1, 1), randf_range(-0.3, 0.8), randf_range(-1, 1)) * 1.4
		var c: Color = FLAME_COLORS[k % 3]
		_add_flame(from, v + jitter, life * randf_range(0.8, 1.0), randf_range(0.35, 0.7), c)
	_add_flame(from, Vector3.ZERO, 0.08, 0.6, FLAME_COLORS[0])


## A Hive unit on fire: tongues of flame over it, some smoke.
func _burning(at: Vector3, size: float) -> void:
	sound.play("burn", at)
	var r := size + 0.2
	var p := at + Vector3(randf_range(-r, r) * 0.6, size * 0.8 + 0.2, randf_range(-r, r) * 0.6)
	_add_flame(p, Vector3(0, 2.5, 0), 0.45, 0.3 + size * 0.5, FLAME_COLORS[randi() % 3])
	if randf() < 0.3:
		_add_bit(p + Vector3(0, 0.5, 0), Vector3(randf_range(-0.3, 0.3), 1.6, randf_range(-0.3, 0.3)), 1.2,
			0.4 + size * 0.4, SMOKE, false)


func _impact(weapon: int, at: Vector3) -> void:
	if _seen(at):
		if IMPACT_SOUND.has(weapon):
			sound.play(IMPACT_SOUND[weapon], at)
		if SCORCH.has(weapon):
			_add_scorch(at, SCORCH[weapon])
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
		BLAST:
			# An exploding round: a small fireball.
			_add_flame(at, Vector3.ZERO, 0.12, 1.2, FLAME_COLORS[0])
			_add_flame(at, Vector3(0, 1.2, 0), 0.3, 0.9, FLAME_COLORS[1])
			_sparks(at, 6, Color(1.0, 0.6, 0.25), 6.0)
			_add_bit(at, Vector3(0, 1.0, 0), 0.9, 0.8, SMOKE, false)
		GATLING:
			_sparks(at, 1, Color(1.0, 0.8, 0.4), 3.0)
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
		var size: float = HIVE_SIZE[name]
		if weapon == FIRE or weapon == FLAME:
			# Burnt out: blackened plates collapse in a cloud of smoke.
			for k in int(5 * size):
				var v := Vector3(randf_range(-1, 1), randf_range(0.2, 0.8), randf_range(-1, 1)) * 2.0 * size
				_add_bit(at + Vector3(0, 0.5 * size, 0), v, 1.6, 0.28 * size, Color(0.08, 0.07, 0.07), true)
			_smoke(at, int(4 * size), size)
			return
		if weapon == GATLING:
			# Shredded: many small pieces.
			for k in int(16 * size):
				var v := Vector3(randf_range(-1, 1), randf_range(0.3, 1.0), randf_range(-1, 1)) * 3.5 * size
				_add_bit(at + Vector3(0, 0.6 * size, 0), v, 1.0, 0.1 * size, chit if k % 3 else glow, true)
			return
		# Specialists: a burst of chunks sized to the body; breachers go off.
		for k in int(6 * size):
			var v := Vector3(randf_range(-1, 1), randf_range(0.8, 1.6), randf_range(-1, 1)) * 4.0 * size
			_add_bit(at + Vector3(0, 0.6 * size, 0), v, 1.2, 0.25 * size, chit if k % 2 else P.HIVE_DARK, true)
		_sparks(at, int(4 * size), glow, 5.0)
		return
	if weapon in BLOWN_APART:
		weapon = MORTAR
	match weapon:
		FIRE, FLAME:
			# Burnt: a charred body that slumps flat, smoke rising off it.
			_smoke(at, 3, 1.0)
			for k in 3:
				_add_flame(at + Vector3(0, 0.4, 0), Vector3(randf_range(-0.5, 0.5), 1.0, randf_range(-0.5, 0.5)),
					0.5, 0.25, FLAME_COLORS[k])
			_add_charred(at, heading)
			return
		GATLING:
			# Mulched: a spray of shreds and nothing left whole.
			for k in 14:
				var v := Vector3(randf_range(-1, 1), randf_range(0.2, 0.9), randf_range(-1, 1)) * 4.0
				_add_bit(at + Vector3(0, 0.35, 0), v, 0.8, randf_range(0.08, 0.14), chit if k % 3 else P.HIVE_DARK, true)
			for k in 4:
				_add_bit(at + Vector3(0, 0.3, 0), Vector3(randf_range(-1, 1), 0.4, randf_range(-1, 1)) * 2.0,
					0.5, 0.12, glow, true)
			return
		MORTAR:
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
	sound.play("explosion_large", at, minf(power - 2.0, 4.0))
	_add_scorch(at, 1.5 + power)


## Clods of dirt thrown up from the ground.
func _dirt(at: Vector3, count: int, speed: float) -> void:
	for k in count:
		var v := Vector3(randf_range(-0.6, 0.6), randf_range(0.8, 1.4), randf_range(-0.6, 0.6)) * speed
		_add_bit(at + Vector3(0, 0.2, 0), v, 1.2, randf_range(0.15, 0.4), Color(0.36, 0.3, 0.24), true)


func _sparks(at: Vector3, count: int, color: Color, speed: float) -> void:
	for k in count:
		var v := Vector3(randf_range(-1, 1), randf_range(0.3, 1.2), randf_range(-1, 1)).normalized() * speed
		_add_bit(at, v, 0.25, 0.09, color, true)


func _add_bit(pos: Vector3, vel: Vector3, life: float, size: float, color: Color, gravity: bool, glow := false) -> void:
	if _bits.size() >= MAX_BITS:
		return
	_bits.append([pos, vel, 0.0, life, size, color, gravity, glow])


## A bit that gives light: flames, embers, hot sparks.
func _add_flame(pos: Vector3, vel: Vector3, life: float, size: float, color: Color) -> void:
	_add_bit(pos, vel, life, size, color, false, true)


## Smoke puffs rising from a spot.
func _smoke(at: Vector3, n: int, size: float) -> void:
	for k in n:
		var v := Vector3(randf_range(-0.4, 0.4), randf_range(1.2, 2.0), randf_range(-0.4, 0.4))
		_add_bit(at + Vector3(0, 0.5 * size, 0), v, randf_range(1.4, 2.2), 0.5 * size + 0.2, SMOKE, false)


## A scorch mark on the ground where a blast went off: a faint outer ring
## of soot and a darker, off-center core. It fades away.
func _add_scorch(at: Vector3, radius: float) -> void:
	var r := radius * randf_range(0.85, 1.15)
	_scorch_disc(at + Vector3(0, 0.03, 0), r, Color(0.2, 0.17, 0.14))
	var off := Vector3(randf_range(-0.2, 0.2), 0.0, randf_range(-0.2, 0.2)) * r
	_scorch_disc(at + off + Vector3(0, 0.05, 0), r * randf_range(0.45, 0.6), Color(0.08, 0.07, 0.06))


func _scorch_disc(at: Vector3, r: float, color: Color) -> void:
	var t := Transform3D(Basis(Vector3.UP, randf() * TAU).scaled(Vector3(r, 1.0, r * randf_range(0.7, 1.0))), at)
	var slot := _scorches.size()
	if slot < MAX_SCORCH:
		_scorches.append([t, _clock, color])
	else:
		slot = _scorch_head
		_scorches[slot] = [t, _clock, color]
		_scorch_head = (_scorch_head + 1) % MAX_SCORCH
	_scorch_mm.visible_instance_count = _scorches.size()
	_scorch_mm.set_instance_transform(slot, t)
	_scorch_mm.set_instance_color(slot, color)


## A burnt drone: fully charred, slumped flatter than other corpses.
func _add_charred(at: Vector3, heading: float) -> void:
	var b := Basis(Vector3.UP, -heading - PI / 2.0).scaled(Vector3(1.1, 0.22, 0.9))
	var t := Transform3D(b, at + Vector3(0, -0.05, 0))
	var cap := _charred_mm.instance_count
	var slot := _charred.size()
	if slot < cap:
		_charred.append([t, _clock])
	else:
		slot = _charred_head
		_charred[slot] = [t, _clock]
		_charred_head = (_charred_head + 1) % cap
	_charred_mm.visible_instance_count = _charred.size()
	_charred_mm.set_instance_transform(slot, t)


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
		# The streak grows out of the barrel: its tail never lies behind it.
		var gone := dist if beam else dist * float(t[2]) / float(t[3])
		var length := gone if beam else clampf(gone, 0.05, 3.0)
		var head: Vector3 = from + dir / dist * gone
		var basis := Basis.looking_at(dir / dist, Vector3.UP if absf(dir.y) < dist * 0.99 else Vector3.RIGHT)
		basis = basis.scaled_local(Vector3(1, 1, length))
		_tracer_mm.set_instance_transform(live, Transform3D(basis, head - dir / dist * length * 0.5))
		_tracer_mm.set_instance_color(live, t[4])
		live += 1
		k += 1
	_tracer_mm.visible_instance_count = live

	# Bits: flashes, sparks, chunks and puffs; glowing ones in their own pool.
	live = 0
	var glow_live := 0
	var soft_live := 0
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
		if b[7]:
			# Flames swell, then cool toward red as they fade.
			s = float(b[4]) * (0.6 + f * 0.8) * (1.0 - f * f)
			var c: Color = b[5]
			_glow_mm.set_instance_transform(glow_live, Transform3D(Basis().scaled(Vector3.ONE * s), b[0]))
			_glow_mm.set_instance_color(glow_live, c.lerp(Color(0.6, 0.1, 0.02), f * 0.8))
			glow_live += 1
		elif not b[6]:
			# Smoke and dust: spread out as they rise and thin to nothing.
			s = float(b[4]) * (0.8 + f * 1.4)
			var c: Color = b[5]
			c.a = minf(1.0, f * 8.0) * (1.0 - f) * 0.8
			_soft_mm.set_instance_transform(soft_live, Transform3D(Basis().scaled(Vector3.ONE * s), b[0]))
			_soft_mm.set_instance_color(soft_live, c)
			soft_live += 1
		else:
			_bit_mm.set_instance_transform(live, Transform3D(Basis().scaled(Vector3.ONE * s), b[0]))
			_bit_mm.set_instance_color(live, b[5])
			live += 1
		k += 1
	_bit_mm.visible_instance_count = live
	_glow_mm.visible_instance_count = glow_live
	_soft_mm.visible_instance_count = soft_live

	# Corpses: lie still, then sink into the ground. Checked a few times a
	# second; only old ones move.
	_clock += delta
	_sink_timer -= delta
	if _sink_timer <= 0.0:
		_sink_timer = 0.25
		_sink(_corpses, _corpse_mm)
		_sink(_charred, _charred_mm)
		_fade_scorches()


## Old corpses in a pool sink into the ground.
func _sink(list: Array, mm: MultiMesh) -> void:
	for c in list.size():
		var e: Array = list[c]
		var age: float = _clock - e[1]
		if age < CORPSE_LIFE - 5.0:
			continue
		var t: Transform3D = e[0]
		t.origin.y -= 10.0 if age > CORPSE_LIFE else (age - CORPSE_LIFE + 5.0) / 5.0 * 0.6
		mm.set_instance_transform(c, t)


## Scorch marks lighten toward the ground color, then go.
func _fade_scorches() -> void:
	for c in _scorches.size():
		var e: Array = _scorches[c]
		var age: float = _clock - e[1]
		if age < SCORCH_LIFE * 0.5:
			continue
		if age > SCORCH_LIFE:
			var t: Transform3D = e[0]
			t.origin.y -= 10.0
			_scorch_mm.set_instance_transform(c, t)
			continue
		var f := (age - SCORCH_LIFE * 0.5) / (SCORCH_LIFE * 0.5)
		var color: Color = e[2]
		_scorch_mm.set_instance_color(c, color.lerp(Color(0.42, 0.36, 0.3), f))
