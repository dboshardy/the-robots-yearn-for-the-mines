class_name Explosion
extends Node3D
## One-shot stylized explosion that removes itself when done.
##
## Layers, all scaled by `power` (1 = a panel blown off, 3 = a turret
## destroyed): a white-hot flash ball, a shockwave ring on the ground, a
## fireball of puffs, sparks, debris chunks in the given colors, a smoke
## burst that lingers, and a light pulse.

const FX := preload("res://scripts/defenses/fx.gd")

var power := 1.0
var debris_colors: Array = [Color(0.43, 0.46, 0.31), Color(0.2, 0.21, 0.23)]
## Height of the ground under the explosion, relative to its origin, for the
## shockwave ring.
var ground_offset := -1.0

var _age := 0.0
var _flash: MeshInstance3D
var _ring: MeshInstance3D
var _light: OmniLight3D


static func spawn(parent: Node, at: Vector3, p: float, colors: Array = [], ground_y := 0.0) -> Explosion:
	var e := Explosion.new()
	e.power = p
	if not colors.is_empty():
		e.debris_colors = colors
	e.ground_offset = ground_y - at.y
	# Position before entering the tree: particles start emitting in _ready.
	e.position = (parent as Node3D).to_local(at) if parent is Node3D else at
	parent.add_child(e)
	return e


func _ready() -> void:
	var p := power
	_flash = MeshInstance3D.new()
	var ball := SphereMesh.new()
	ball.radius = 1.0
	ball.height = 2.0
	ball.radial_segments = 10
	ball.rings = 5
	ball.material = FX.flat_material(Color(1.0, 0.97, 0.8), true)
	_flash.mesh = ball
	_flash.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	_flash.scale = Vector3.ONE * 0.01
	add_child(_flash)

	_ring = MeshInstance3D.new()
	var torus := TorusMesh.new()
	torus.inner_radius = 0.85
	torus.outer_radius = 1.0
	torus.rings = 24
	torus.ring_segments = 4
	torus.material = FX.flat_material(Color(1.0, 0.85, 0.55), true)
	_ring.mesh = torus
	_ring.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	_ring.position = Vector3(0, ground_offset + 0.1, 0)
	_ring.scale = Vector3(0.1, 0.3, 0.1)
	add_child(_ring)

	_light = OmniLight3D.new()
	_light.light_color = Color(1.0, 0.7, 0.35)
	_light.omni_range = 10.0 * p
	_light.light_energy = 8.0
	add_child(_light)

	_burst(FX.fire(int(12 * p), 0.3 * sqrt(p)), 2.5 * p, 5.0 * p, 0.75)
	var smoke := FX.smoke(int(10 * p), 2.4, 0.32 * sqrt(p), Color(0.2, 0.19, 0.19))
	_burst(smoke, 1.0 * p, 2.2 * p, 2.4)
	smoke.gravity = Vector3(0.3, 1.2, 0)
	var sparks := FX.sparks()
	sparks.amount = int(30 * p)
	_burst(sparks, 5.0, 10.0 * sqrt(p), 0.9)
	sparks.spread = 180.0

	for c in debris_colors:
		var chunks := CPUParticles3D.new()
		var box := BoxMesh.new()
		box.size = Vector3(0.22, 0.1, 0.3) * sqrt(p)
		box.material = FX.flat_material(c)
		chunks.mesh = box
		chunks.amount = int(6 * p)
		chunks.gravity = Vector3(0, -16, 0)
		chunks.angular_velocity_min = -540.0
		chunks.angular_velocity_max = 540.0
		chunks.particle_flag_rotate_y = true
		chunks.direction = Vector3.UP
		_burst(chunks, 4.0 * sqrt(p), 9.0 * sqrt(p), 1.6)
		chunks.spread = 70.0


func _burst(p: CPUParticles3D, v_min: float, v_max: float, life: float) -> void:
	p.one_shot = true
	p.explosiveness = 1.0
	p.lifetime = life
	p.initial_velocity_min = v_min
	p.initial_velocity_max = v_max
	p.direction = Vector3.UP
	p.spread = 180.0
	p.local_coords = false
	add_child(p)
	p.emitting = true


func _process(delta: float) -> void:
	_age += delta
	var p := power
	# Flash: grows fast, then collapses.
	var f := 0.0
	if _age < 0.07:
		f = _age / 0.07
	elif _age < 0.3:
		f = 1.0 - (_age - 0.07) / 0.23
	_flash.visible = f > 0.0
	_flash.scale = Vector3.ONE * maxf(0.01, f * 1.3 * p)
	# Shockwave: expands and thins out.
	var r := clampf(_age / 0.45, 0.0, 1.0)
	_ring.visible = r < 1.0
	_ring.scale = Vector3(0.3 + r * 4.5 * p, 0.3 * (1.0 - r) + 0.02, 0.3 + r * 4.5 * p)
	_light.light_energy = maxf(0.0, 8.0 * (1.0 - _age / 0.5))
	if _age > 3.0:
		queue_free()
