class_name GatlingTurret
extends Node3D
## Gatling gun defense with its own animations and damage states.
##
## Built from primitives (ModelKit) as articulated parts:
##   base -> yaw (turret) -> pitch -> cradle (recoil) -> rotor (barrel spin)
## Forward is -Z, like every other model.
##
## Firing: the barrel cluster spins up, then fires at `ROUNDS_PER_SECOND`
## while spinning. Each round flashes the muzzle, every few rounds send a
## tracer, casings leave the ejection port, the cradle vibrates back and the
## barrels heat up and glow. When firing stops the barrels spin down, smoke
## and cool.
##
## Damage: `set_damage(level)` with Damage.INTACT .. Damage.DESTROYED swaps
## parts and effects: pockmarks, a missing side panel, a bent antenna and
## barrel, charring, smoke, sparks, fire, and for DESTROYED a slumped turret,
## debris and a burning wreck.

const K := preload("res://scripts/model_kit.gd")
const P := preload("res://scripts/palette.gd")
const FX := preload("res://scripts/defenses/fx.gd")

enum Damage { INTACT, LIGHT, MODERATE, HEAVY, DESTROYED }

const ROUNDS_PER_SECOND := 30.0
const TRACER_EVERY := 4
const SPIN_MAX := 42.0  # rad/s of the barrel cluster at full rate
const SPIN_ACCEL := 60.0  # rad/s^2
const SPIN_DRAG := 18.0  # rad/s^2 when not firing
const HEAT_RATE := 0.22  # heat per second of fire
const COOL_RATE := 0.12
const RECOIL := 0.09  # m the cradle is pushed back at full rate

const CHAR_BY_LEVEL := [0.0, 0.08, 0.22, 0.42, 0.85]

## Set true to fire (the barrels spin up first).
var trigger := false
var damage := Damage.INTACT
## Turret yaw and barrel pitch targets in radians; eased toward.
var aim_yaw := 0.0
var aim_pitch := 0.0

var _yaw: Node3D
var _pitch: Node3D
var _cradle: Node3D
var _rotor: Node3D
var _muzzle: Node3D
var _eject: Node3D
var _antenna: Node3D
var _drum: Node3D
var _mantlet: Node3D
var _parts := {}  # name -> MeshInstance3D, for damage swaps
var _body_mat: ShaderMaterial
var _barrel_mat: ShaderMaterial

var _spin := 0.0
var _heat := 0.0
var _shot_clock := 0.0
var _rounds := 0
var _recoil := 0.0
var _jam := 0.0  # seconds left in a stoppage (HEAVY damage)
var _rng := RandomNumberGenerator.new()

var _flash: Node3D
var _flash_light: OmniLight3D
var _blur: MeshInstance3D
var _casings: CPUParticles3D
var _muzzle_smoke: CPUParticles3D
var _smoke: CPUParticles3D
var _sparks: CPUParticles3D
var _fire: CPUParticles3D
var _wreck_smoke: CPUParticles3D
var _tracers: Array[MeshInstance3D] = []
var _tracer_vel: Array[Vector3] = []
var _tracer_life: Array[float] = []
var _wreck: Node3D
var _since_destroyed := 0.0


func _ready() -> void:
	_rng.seed = hash(name)
	_body_mat = _fx_material()
	_barrel_mat = _fx_material()
	_build()
	set_damage(damage)


func _fx_material() -> ShaderMaterial:
	var m := ShaderMaterial.new()
	m.shader = load("res://shaders/toon_fx.gdshader")
	var o := ShaderMaterial.new()
	o.shader = load("res://shaders/outline.gdshader")
	m.next_pass = o
	return m


# --- Construction ----------------------------------------------------------

func _mesh(parent: Node3D, part_name: String, parts: Array, mat: Material = null) -> MeshInstance3D:
	var mi := MeshInstance3D.new()
	mi.name = part_name
	mi.mesh = K.build(parts)
	mi.material_override = mat if mat else _body_mat
	parent.add_child(mi)
	_parts[part_name] = mi
	return mi


func _node(parent: Node3D, node_name: String, pos: Vector3) -> Node3D:
	var n := Node3D.new()
	n.name = node_name
	n.position = pos
	parent.add_child(n)
	return n


func _build() -> void:
	# Base: armored octagonal plinth with a hazard band and anchor blocks.
	var base := [
		K.cyl(1.55, 1.8, 0.8, Vector3(0, 0.4, 0), P.GUNMETAL, 8),
		K.cyl(1.62, 1.66, 0.14, Vector3(0, 0.68, 0), P.HAZARD, 8),
		K.cyl(1.25, 1.4, 0.22, Vector3(0, 0.9, 0), P.GUNMETAL_DARK, 8),
	]
	for k in 4:
		var a := PI / 4.0 + k * PI / 2.0
		base.append(K.box(Vector3(0.5, 0.35, 0.5), Vector3(cos(a) * 1.65, 0.18, sin(a) * 1.65),
			P.CONCRETE, Vector3(0, -rad_to_deg(a), 0)))
	_mesh(self, "base", base)

	_yaw = _node(self, "Yaw", Vector3(0, 1.0, 0))
	_mesh(_yaw, "ring", [K.cyl(1.12, 1.18, 0.26, Vector3(0, 0.13, 0), P.GUNMETAL_DARK, 10)])
	_mesh(_yaw, "housing", [
		# Open on the right (+X) behind the removable side panel.
		K.box(Vector3(1.4, 1.05, 2.0), Vector3(-0.2, 0.78, 0.35), P.OLIVE),
		K.box(Vector3(0.4, 0.14, 2.0), Vector3(0.7, 1.24, 0.35), P.OLIVE),
		K.box(Vector3(0.4, 0.14, 2.0), Vector3(0.7, 0.32, 0.35), P.OLIVE),
		K.box(Vector3(0.4, 1.05, 0.14), Vector3(0.7, 0.78, -0.58), P.OLIVE),
		K.box(Vector3(1.86, 0.12, 0.3), Vector3(0, 1.18, -0.45), P.ACCENT),
		K.box(Vector3(1.2, 0.5, 0.5), Vector3(0, 0.55, 1.45), P.OLIVE_DARK),  # rear motor box
		K.box(Vector3(0.9, 0.08, 0.35), Vector3(0, 0.82, 1.71), P.HAZARD),
	])
	_mesh(_yaw, "roof", [
		K.box(Vector3(1.8, 0.22, 1.5), Vector3(0, 1.4, 0.55), P.OLIVE_DARK, Vector3(-6, 0, 0)),
		K.box(Vector3(0.5, 0.16, 0.5), Vector3(-0.45, 1.58, 0.75), P.GUNMETAL),  # hatch
	])
	# Roof torn open: two bent halves with a gap between them.
	_mesh(_yaw, "roof_broken", [
		K.box(Vector3(0.7, 0.2, 1.5), Vector3(-0.55, 1.42, 0.55), P.OLIVE_DARK, Vector3(-6, 0, 9)),
		K.box(Vector3(0.6, 0.2, 1.2), Vector3(0.62, 1.5, 0.7), P.OLIVE_DARK, Vector3(-14, 8, -24)),
	])
	for side in [-1.0, 1.0]:
		var nm := "panel_l" if side < 0 else "panel_r"
		_mesh(_yaw, nm, [
			K.box(Vector3(0.12, 0.85, 1.7), Vector3(side * 0.96, 0.8, 0.35), P.OLIVE),
			K.box(Vector3(0.13, 0.12, 1.7), Vector3(side * 0.97, 0.45, 0.35), P.HAZARD),
		])
	# Bent right panel hanging off its lower hinge.
	_mesh(_yaw, "panel_r_broken", [
		K.box(Vector3(0.12, 0.85, 0.9), Vector3(1.28, 0.42, 0.7), P.OLIVE, Vector3(0, 12, -52)),
	])
	# Machinery behind the right panel: seen once the panel is gone.
	_mesh(_yaw, "internals", [
		K.box(Vector3(0.1, 0.8, 1.9), Vector3(0.52, 0.78, 0.35), P.GUNMETAL_DARK),  # back wall
		K.cyl(0.22, 0.22, 1.3, Vector3(0.7, 0.62, 0.35), P.GUNMETAL, 8, Vector3(90, 0, 0)),
		K.box(Vector3(0.3, 0.28, 0.45), Vector3(0.72, 1.0, 0.95), P.GUNMETAL),
		K.box(Vector3(0.25, 0.22, 0.3), Vector3(0.72, 1.0, -0.2), P.ACCENT),
		K.box(Vector3(0.06, 0.06, 1.4), Vector3(0.84, 0.45, 0.3), P.HAZARD),
		K.box(Vector3(0.06, 0.06, 1.1), Vector3(0.84, 0.82, 0.2), P.SUIT),
	])

	# Bullet strikes: dark dents on the front face, left panel and roof.
	_mesh(_yaw, "pocks", _pocks(14, 1, 0.07, 0.12))
	_mesh(_yaw, "pocks_heavy", _pocks(18, 2, 0.12, 0.22))
	var right_pocks := []
	var r := RandomNumberGenerator.new()
	r.seed = 3
	for k in 7:
		var sz := r.randf_range(0.07, 0.13)
		right_pocks.append(K.box(Vector3(0.03, sz, sz), Vector3(1.025, r.randf_range(0.5, 1.15),
			r.randf_range(-0.4, 1.1)), Color(0.08, 0.08, 0.08), Vector3(r.randf() * 90.0, 0, 0)))
	_mesh(_yaw, "pocks_r", right_pocks)

	# Ammo drum and feed chute on the left.
	_drum = _node(_yaw, "Drum", Vector3(-1.35, 0.8, 0.55))
	_mesh(_drum, "drum", [
		K.cyl(0.55, 0.55, 0.7, Vector3.ZERO, P.GUNMETAL, 10, Vector3(0, 0, 90)),
		K.cyl(0.57, 0.57, 0.14, Vector3.ZERO, P.AMMO, 10, Vector3(0, 0, 90)),
		K.cyl(0.3, 0.3, 0.74, Vector3.ZERO, P.GUNMETAL_DARK, 6, Vector3(0, 0, 90)),
	])
	_mesh(_yaw, "chute", [
		K.box(Vector3(0.7, 0.16, 0.28), Vector3(-0.95, 1.02, -0.15), P.GUNMETAL_DARK, Vector3(0, 25, 0)),
	])

	# Sensor mast with an accent lens.
	_antenna = _node(_yaw, "Antenna", Vector3(0.6, 1.5, 0.95))
	_mesh(_antenna, "antenna", [
		K.box(Vector3(0.08, 0.7, 0.08), Vector3(0, 0.35, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.3, 0.18, 0.24), Vector3(0, 0.75, 0), P.GUNMETAL),
		K.box(Vector3(0.18, 0.1, 0.05), Vector3(0, 0.75, -0.13), P.ACCENT),
	])

	# Gun: pitch pivot at the trunnions, recoiling cradle, spinning rotor.
	_pitch = _node(_yaw, "Pitch", Vector3(0, 0.85, -0.6))
	_mesh(_pitch, "trunnions", [
		K.cyl(0.16, 0.16, 1.3, Vector3.ZERO, P.GUNMETAL_DARK, 8, Vector3(0, 0, 90)),
	])
	_cradle = _node(_pitch, "Cradle", Vector3.ZERO)
	_mesh(_cradle, "motor", [
		K.cyl(0.4, 0.42, 1.0, Vector3(0, 0, 0.2), P.GUNMETAL_DARK, 10, Vector3(90, 0, 0)),
		K.cyl(0.2, 0.2, 0.2, Vector3(0, 0, 0.8), P.GUNMETAL, 8, Vector3(90, 0, 0)),
	])
	_mantlet = _node(_cradle, "Mantlet", Vector3(0, 0, -0.42))
	_mesh(_mantlet, "mantlet", [
		K.box(Vector3(1.05, 0.85, 0.22), Vector3.ZERO, P.OLIVE_DARK),
		K.box(Vector3(1.07, 0.1, 0.24), Vector3(0, -0.3, 0), P.HAZARD),
	])
	_rotor = _node(_cradle, "Rotor", Vector3(0, 0, -0.6))
	var barrels := []
	var bent := []
	for k in 6:
		var a := k * TAU / 6.0
		var off := Vector3(cos(a) * 0.21, sin(a) * 0.21, 0)
		barrels.append(K.cyl(0.065, 0.065, 2.4, off + Vector3(0, 0, -1.2), P.GUNMETAL, 6,
			Vector3(90, 0, 0)))
		if k == 1:
			# One barrel bent outward halfway down.
			bent.append(K.cyl(0.065, 0.065, 1.2, off + Vector3(0, 0, -0.6), P.GUNMETAL, 6,
				Vector3(90, 0, 0)))
			bent.append(K.cyl(0.065, 0.065, 1.2, off + Vector3(0.12, 0.2, -1.75), P.GUNMETAL, 6,
				Vector3(78, 0, -10)))
		else:
			bent.append(barrels[-1])
	_mesh(_rotor, "barrels", barrels, _barrel_mat)
	_mesh(_rotor, "barrels_bent", bent, _barrel_mat)
	_mesh(_rotor, "clamps", [
		K.cyl(0.34, 0.34, 0.14, Vector3(0, 0, -0.35), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.32, 0.32, 0.12, Vector3(0, 0, -1.5), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.31, 0.31, 0.1, Vector3(0, 0, -2.3), P.HAZARD, 8, Vector3(90, 0, 0)),
	])
	# Motion blur disc, shown only at high spin.
	_blur = MeshInstance3D.new()
	var disc := CylinderMesh.new()
	disc.top_radius = 0.3
	disc.bottom_radius = 0.3
	disc.height = 2.0
	disc.radial_segments = 12
	_blur.mesh = disc
	_blur.rotation_degrees = Vector3(90, 0, 0)
	_blur.position = Vector3(0, 0, -1.3)
	_blur.material_override = FX.blur_material()
	_cradle.add_child(_blur)

	_muzzle = _node(_rotor.get_parent() as Node3D, "Muzzle", Vector3(0, 0, -3.05))
	_eject = _node(_cradle, "Eject", Vector3(0.45, -0.05, -0.1))

	_flash = FX.muzzle_flash()
	_muzzle.add_child(_flash)
	_flash_light = OmniLight3D.new()
	_flash_light.light_color = Color(1.0, 0.75, 0.35)
	_flash_light.omni_range = 7.0
	_flash_light.light_energy = 0.0
	_flash_light.shadow_enabled = false
	_muzzle.add_child(_flash_light)

	_casings = FX.casings()
	_eject.add_child(_casings)
	_muzzle_smoke = FX.smoke(18, 1.6, 0.18, Color(0.62, 0.6, 0.57))
	_muzzle.add_child(_muzzle_smoke)

	# Damage effects, positioned on the turret so they turn with it.
	_smoke = FX.smoke(24, 3.0, 0.35, Color(0.3, 0.29, 0.28))
	_smoke.position = Vector3(0.3, 1.5, 0.6)
	_yaw.add_child(_smoke)
	_sparks = FX.sparks()
	_sparks.position = Vector3(0.9, 0.9, 0.4)
	_yaw.add_child(_sparks)
	_fire = FX.fire(30, 0.35)
	_fire.position = Vector3(0.2, 1.45, 0.7)
	_yaw.add_child(_fire)

	_build_wreck()


## `count` dents of `min_size`..`max_size` m, placed by a fixed seed.
func _pocks(count: int, seed_value: int, min_size: float, max_size: float) -> Array:
	var r := RandomNumberGenerator.new()
	r.seed = seed_value
	var dark := Color(0.08, 0.08, 0.08)
	var out := []
	for k in count:
		var sz := r.randf_range(min_size, max_size)
		var spin := r.randf() * 90.0
		match k % 3:
			0:  # front face
				out.append(K.box(Vector3(sz, sz, 0.03), Vector3(r.randf_range(-0.85, 0.85),
					r.randf_range(0.35, 1.2), -0.665), dark, Vector3(0, 0, spin)))
			1:  # left panel
				out.append(K.box(Vector3(0.03, sz, sz), Vector3(-1.025, r.randf_range(0.5, 1.15),
					r.randf_range(-0.4, 1.1)), dark, Vector3(spin, 0, 0)))
			2:  # roof
				out.append(K.box(Vector3(sz, 0.03, sz), Vector3(r.randf_range(-0.8, 0.8), 1.52,
					r.randf_range(0.0, 1.2)), dark, Vector3(-6, spin, 0)))
	return out


## Debris, scorch and a burning column for the destroyed state. Lives on the
## root, not the turret, so it stays put.
func _build_wreck() -> void:
	_wreck = _node(self, "Wreck", Vector3.ZERO)
	var scorch := MeshInstance3D.new()
	var disc := CylinderMesh.new()
	disc.top_radius = 3.4
	disc.bottom_radius = 3.4
	disc.height = 0.02
	disc.radial_segments = 14
	scorch.mesh = disc
	scorch.position = Vector3(0, 0.01, 0)
	scorch.material_override = FX.flat_material(Color(0.1, 0.09, 0.08))
	_wreck.add_child(scorch)
	var chunks := []
	var r := RandomNumberGenerator.new()
	r.seed = 7
	var colors := [P.OLIVE, P.OLIVE_DARK, P.GUNMETAL, P.GUNMETAL_DARK, P.HAZARD]
	for k in 14:
		var a := r.randf() * TAU
		var d := r.randf_range(1.9, 3.6)
		var s := Vector3(r.randf_range(0.15, 0.6), r.randf_range(0.06, 0.2), r.randf_range(0.15, 0.7))
		chunks.append(K.box(s, Vector3(cos(a) * d, s.y * 0.5, sin(a) * d), colors[k % colors.size()],
			Vector3(r.randf_range(-25, 25), r.randf() * 360.0, r.randf_range(-25, 25))))
	# The side panels and the drum, thrown clear.
	chunks.append(K.box(Vector3(0.12, 0.85, 1.7), Vector3(-2.6, 0.08, 1.2), P.OLIVE, Vector3(0, 30, 86)))
	chunks.append(K.cyl(0.55, 0.55, 0.7, Vector3(2.4, 0.55, 1.8), P.GUNMETAL, 10, Vector3(0, 40, 90)))
	chunks.append(K.cyl(0.57, 0.57, 0.14, Vector3(2.4, 0.55, 1.8), P.AMMO, 10, Vector3(0, 40, 90)))
	_mesh(_wreck, "debris", chunks)
	_wreck_smoke = FX.smoke(40, 5.0, 0.6, Color(0.16, 0.15, 0.15))
	_wreck_smoke.position = Vector3(0, 2.0, 0.2)
	_wreck.add_child(_wreck_smoke)
	var embers := FX.fire(36, 0.5)
	embers.name = "WreckFire"
	embers.position = Vector3(0, 1.6, 0.3)
	_wreck.add_child(embers)


# --- Damage ------------------------------------------------------------------

## Sets the damage state. With `animate`, a step up plays the explosion for
## that step (see `_explode_into`); a step down (repair) just swaps parts.
func set_damage(level: int, animate := false) -> void:
	var from := damage
	damage = level as Damage
	if _yaw == null:
		return
	var lv := damage
	var old_yaw_pos := _yaw.position
	var old_yaw_rot := _yaw.rotation
	_show("pocks", lv >= Damage.LIGHT and lv < Damage.DESTROYED)
	_show("pocks_heavy", lv >= Damage.MODERATE and lv < Damage.DESTROYED)
	_show("pocks_r", lv == Damage.LIGHT)
	_show("roof", lv < Damage.HEAVY)
	_show("roof_broken", lv >= Damage.HEAVY)
	_show("panel_r", lv < Damage.MODERATE)
	_show("panel_r_broken", lv == Damage.MODERATE or lv == Damage.HEAVY)
	_show("panel_l", lv < Damage.DESTROYED)
	_show("drum", lv < Damage.DESTROYED)
	_show("chute", lv < Damage.DESTROYED)
	_show("barrels", lv < Damage.HEAVY)
	_show("barrels_bent", lv >= Damage.HEAVY)
	_antenna.visible = lv < Damage.DESTROYED
	_antenna.rotation_degrees = Vector3(0, 0, -38.0 if lv >= Damage.MODERATE else 0.0)
	_drum.rotation_degrees = Vector3(8.0 if lv >= Damage.MODERATE else 0.0, 0, 0)
	_drum.scale = Vector3(1, 0.86, 1) if lv >= Damage.MODERATE else Vector3.ONE
	_mantlet.rotation_degrees = Vector3(0, 0, 9.0 if lv >= Damage.HEAVY else 0.0)
	_wreck.visible = lv == Damage.DESTROYED
	_body_mat.set_shader_parameter("char_amount", CHAR_BY_LEVEL[lv])
	_barrel_mat.set_shader_parameter("char_amount", CHAR_BY_LEVEL[lv] * 0.7)
	_smoke.emitting = lv >= Damage.LIGHT and lv < Damage.DESTROYED
	_smoke.amount = [1, 8, 16, 24, 1][lv]
	_sparks.emitting = lv >= Damage.MODERATE and lv < Damage.DESTROYED
	_fire.emitting = lv == Damage.HEAVY
	_wreck_smoke.emitting = lv == Damage.DESTROYED
	(_wreck.get_node("WreckFire") as CPUParticles3D).emitting = lv == Damage.DESTROYED
	if lv == Damage.DESTROYED:
		# Turret knocked off its ring, gun slumped to the ground.
		_yaw.position = Vector3(0.25, 0.72, 0.1)
		_yaw.rotation_degrees = Vector3(11, aim_yaw_deg(), -16)
		_pitch.rotation_degrees = Vector3(-24, 0, 0)
		_rotor.rotation = Vector3.ZERO
		trigger = false
		_spin = 0.0
		_since_destroyed = 0.0
	else:
		_yaw.position = Vector3(0, 1.0, 0)
		_yaw.rotation_degrees = Vector3(0, aim_yaw_deg(), 0)
	if animate and lv > from:
		_explode_into(lv)
		if lv == Damage.DESTROYED:
			_throw_turret(old_yaw_pos, old_yaw_rot)


## Explosion for reaching `level`, placed where that level's damage shows.
func _explode_into(level: int) -> void:
	var olive := [P.OLIVE, P.OLIVE_DARK]
	var metal := [P.GUNMETAL, P.GUNMETAL_DARK]
	match level:
		Damage.LIGHT:
			_blast(Vector3(0, 1.5, -0.8), 0.6, metal)
		Damage.MODERATE:
			_blast(Vector3(1.1, 0.9, 0.4), 1.1, olive + [P.HAZARD])
		Damage.HEAVY:
			_blast(Vector3(0.2, 1.6, 0.6), 1.6, olive + metal)
		Damage.DESTROYED:
			_blast(Vector3(0, 1.0, 0.2), 3.0, olive + metal + [P.HAZARD])
			# The ammunition drum cooks off a moment later.
			get_tree().create_timer(0.35).timeout.connect(
				func(): Explosion.spawn(_wreck, to_global(Vector3(2.4, 0.8, 1.8)), 1.4,
					[P.AMMO, P.GUNMETAL], global_position.y))


## Blast at a point given in turret (yaw) space, so it follows the turret's
## current facing.
func _blast(local: Vector3, p: float, colors: Array) -> void:
	Explosion.spawn(self, _yaw.to_global(local), p, colors, global_position.y)


## Destroyed: the turret is thrown up off its ring and lands in the wreck pose.
func _throw_turret(from_pos: Vector3, from_rot: Vector3) -> void:
	var to_pos := _yaw.position
	var to_rot := _yaw.rotation
	_yaw.position = from_pos
	_yaw.rotation = from_rot
	var t := create_tween()
	t.tween_property(_yaw, "position", to_pos + Vector3(0.4, 1.8, 0.2), 0.32) \
		.set_trans(Tween.TRANS_QUAD).set_ease(Tween.EASE_OUT)
	t.tween_property(_yaw, "position", to_pos, 0.38) \
		.set_trans(Tween.TRANS_QUAD).set_ease(Tween.EASE_IN)
	t.tween_property(_yaw, "position", to_pos + Vector3(0, 0.15, 0), 0.1)
	t.tween_property(_yaw, "position", to_pos, 0.12)
	var r := create_tween()
	r.tween_property(_yaw, "rotation", to_rot + Vector3(0.35, 0.6, -0.3), 0.32)
	r.tween_property(_yaw, "rotation", to_rot, 0.5)


func aim_yaw_deg() -> float:
	return rad_to_deg(aim_yaw)


func _show(part_name: String, on: bool) -> void:
	(_parts[part_name] as MeshInstance3D).visible = on


# --- Animation ---------------------------------------------------------------

func _process(delta: float) -> void:
	_update_tracers(delta)
	if damage == Damage.DESTROYED:
		_since_destroyed += delta
		_flash.visible = false
		_flash_light.light_energy = 0.0
		_casings.emitting = false
		_heat = maxf(0.0, _heat - COOL_RATE * delta)
		_barrel_mat.set_shader_parameter("heat", _heat)
		return

	# Aim, with a little lag; heavy damage makes the traverse sluggish.
	var slew := 2.5 if damage < Damage.HEAVY else 1.2
	_yaw.rotation.y = lerp_angle(_yaw.rotation.y, aim_yaw, 1.0 - exp(-slew * delta))
	_pitch.rotation.x = lerpf(_pitch.rotation.x, aim_pitch, 1.0 - exp(-slew * delta))

	# Stoppages under heavy damage: the gun jams for a moment now and then.
	if _jam > 0.0:
		_jam -= delta
	elif damage == Damage.HEAVY and trigger and _rng.randf() < delta * 0.6:
		_jam = _rng.randf_range(0.4, 1.0)
		_sparks.restart()

	var max_spin := SPIN_MAX * (0.75 if damage >= Damage.MODERATE else 1.0)
	if trigger and _jam <= 0.0:
		_spin = minf(max_spin, _spin + SPIN_ACCEL * delta)
	else:
		_spin = maxf(0.0, _spin - SPIN_DRAG * delta)
	_rotor.rotate_object_local(Vector3.FORWARD, _spin * delta)
	# Damaged rotors wobble.
	if damage >= Damage.MODERATE and _spin > 1.0:
		var w := 0.012 * (damage - 1)
		_rotor.position = Vector3(_rng.randf_range(-w, w), _rng.randf_range(-w, w), -0.6)
	var blur_mat := _blur.material_override as StandardMaterial3D
	var blur_a := smoothstep(20.0, SPIN_MAX, _spin) * 0.55
	blur_mat.albedo_color.a = blur_a
	_blur.visible = blur_a > 0.01

	var firing := trigger and _jam <= 0.0 and _spin >= max_spin * 0.8
	if firing:
		_shot_clock += delta * ROUNDS_PER_SECOND
		while _shot_clock >= 1.0:
			_shot_clock -= 1.0
			_fire_round()
		_heat = minf(1.0, _heat + HEAT_RATE * delta)
	else:
		_shot_clock = 0.0
		_heat = maxf(0.0, _heat - COOL_RATE * delta)
	_barrel_mat.set_shader_parameter("heat", _heat)

	# Flash: a new random shape every frame while firing.
	_flash.visible = firing and _rng.randf() < 0.8
	if _flash.visible:
		var s := _rng.randf_range(0.7, 1.25)
		_flash.scale = Vector3(s, s, _rng.randf_range(0.8, 1.5))
		_flash.rotation.z = _rng.randf() * TAU
	_flash_light.light_energy = _rng.randf_range(2.0, 4.0) if _flash.visible else 0.0

	# Recoil: the cradle rides back while firing and buzzes with each round.
	var target := RECOIL if firing else 0.0
	_recoil = lerpf(_recoil, target, 1.0 - exp(-14.0 * delta))
	var buzz := (sin(Time.get_ticks_msec() * 0.19) * 0.5 + 0.5) * 0.03 if firing else 0.0
	_cradle.position = Vector3(0, 0, _recoil + buzz)
	_yaw.rotation.z = (_rng.randf_range(-0.006, 0.006) if firing else 0.0)

	_casings.emitting = firing
	if trigger == false and _heat > 0.15 and not _muzzle_smoke.emitting:
		_muzzle_smoke.emitting = true
	elif firing:
		_muzzle_smoke.emitting = false


func _fire_round() -> void:
	_rounds += 1
	if _rounds % TRACER_EVERY == 0:
		_spawn_tracer()


func _spawn_tracer() -> void:
	var t: MeshInstance3D
	var i := _tracer_life.find(0.0)
	if i < 0:
		t = FX.tracer()
		get_tree().current_scene.add_child(t)
		_tracers.append(t)
		_tracer_vel.append(Vector3.ZERO)
		_tracer_life.append(0.0)
		i = _tracers.size() - 1
	t = _tracers[i]
	var basis := _muzzle.global_basis.orthonormalized()
	# Small dispersion.
	var dir := (-basis.z + basis.x * _rng.randf_range(-0.02, 0.02) + basis.y * _rng.randf_range(-0.02, 0.02)).normalized()
	t.global_position = _muzzle.global_position + dir * 0.5
	t.look_at(t.global_position + dir, Vector3.UP if absf(dir.y) < 0.95 else Vector3.RIGHT)
	t.visible = true
	_tracer_vel[i] = dir * 140.0
	_tracer_life[i] = 0.45


func _update_tracers(delta: float) -> void:
	for i in _tracers.size():
		if _tracer_life[i] <= 0.0:
			continue
		_tracer_life[i] = maxf(0.0, _tracer_life[i] - delta)
		_tracers[i].global_position += _tracer_vel[i] * delta
		if _tracer_life[i] == 0.0:
			_tracers[i].visible = false
