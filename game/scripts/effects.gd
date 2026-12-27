class_name Effects
extends Node3D
## The effects pipeline: every blast in the game goes through here.
##
## Each preset (flash, fireball, smoke, dust, debris, sparks, shockwave) is a
## pool of one-shot GPU particle systems in world space. A blast takes the
## next system of each preset it needs, moves it, sets its size and colors,
## and restarts it; a system still playing from an older blast is reused
## when the pool runs out. So a barrage of a hundred shells costs a fixed
## number of nodes, and every explosion shares one look.
##
## Fire and smoke are soft camera-facing sprites (`puff_texture`): additive
## for fire, alpha blended for smoke and dust.

## One instance, set in `_ready`; blasts from anywhere use it.
static var instance: Effects

const POOL := 24
const LIGHTS := 8

static var _puff: Texture2D
static var _ring: Texture2D

var _pools := {}
var _next := {}
var _lights: Array[OmniLight3D] = []
var _light_age: Array[float] = []
var _light_power: Array[float] = []
var _light_head := 0


func _ready() -> void:
	instance = self
	for name: String in ["flash", "fireball", "smoke", "dust", "debris", "sparks", "ring"]:
		var pool: Array[GPUParticles3D] = []
		for k in POOL:
			var p := _make(name)
			add_child(p)
			pool.append(p)
		_pools[name] = pool
		_next[name] = 0
	for k in LIGHTS:
		var l := OmniLight3D.new()
		l.light_color = Color(1.0, 0.68, 0.32)
		l.light_energy = 0.0
		l.shadow_enabled = false
		l.visible = false
		add_child(l)
		_lights.append(l)
		_light_age.append(99.0)
		_light_power.append(1.0)


func _exit_tree() -> void:
	if instance == self:
		instance = null


## A blast at `at` of `power` (1 = a panel blown off, 3 = a turret
## destroyed, 5 = the Core): flash, fireball, smoke, sparks, debris in the
## given colors, and on the ground at `ground_y` a dust ring and a
## shockwave.
func explode(at: Vector3, power: float, debris_colors: Array = [], ground_y := NAN) -> void:
	var p := maxf(power, 0.2)
	var s := sqrt(p)
	var ground := at.y - 0.5 * s if is_nan(ground_y) else ground_y
	_fire("flash", at, s, 1, Color(1.0, 0.95, 0.8))
	_fire("fireball", at, s, int(8 + 8 * p), Color.WHITE)
	_fire("smoke", at + Vector3(0, 0.6 * s, 0), s, int(5 + 6 * p), Color.WHITE)
	_fire("sparks", at, s, int(12 + 18 * p), Color.WHITE)
	_fire("dust", Vector3(at.x, ground + 0.2, at.z), s, int(8 + 8 * p), Color.WHITE)
	_fire("ring", Vector3(at.x, ground + 0.15, at.z), s, 1, Color.WHITE)
	var colors := debris_colors if not debris_colors.is_empty() else [Color(0.43, 0.46, 0.31), Color(0.2, 0.21, 0.23)]
	for c: Color in colors:
		_fire("debris", at, s, int(4 + 5 * p), c)
	_flash_light(at, p)


## A small burst of fire with no debris: exploding rounds, fuel going up.
func fireball(at: Vector3, size: float) -> void:
	var s := maxf(size, 0.2)
	_fire("fireball", at, s, int(5 + 6 * s), Color.WHITE)
	_fire("smoke", at + Vector3(0, 0.4 * s, 0), s * 0.7, 3, Color.WHITE)
	_fire("sparks", at, s * 0.7, 8, Color.WHITE)


## Dirt thrown up from the ground: tunnels opening, shells in soft ground.
func dirt(at: Vector3, size: float) -> void:
	_fire("dust", at + Vector3(0, 0.2, 0), size, int(10 + 10 * size), Color.WHITE)
	_fire("debris", at, size, int(6 + 8 * size), Color(0.36, 0.3, 0.24))


func _fire(name: String, at: Vector3, size: float, amount: int, color: Color) -> void:
	var pool: Array = _pools[name]
	var i: int = _next[name]
	_next[name] = (i + 1) % pool.size()
	var p: GPUParticles3D = pool[i]
	var m := p.process_material as ParticleProcessMaterial
	var base: Dictionary = p.get_meta("base")
	m.scale_min = float(base.scale_min) * size
	m.scale_max = float(base.scale_max) * size
	m.initial_velocity_min = float(base.v_min) * size
	m.initial_velocity_max = float(base.v_max) * size
	if base.has("emit_r"):
		m.emission_sphere_radius = float(base.emit_r) * size
		m.emission_ring_radius = float(base.emit_r) * size
		m.emission_ring_inner_radius = float(base.emit_r) * size * 0.6
	if name == "debris":
		m.color = color
	p.amount = clampi(amount, 1, int(base.max_amount))
	p.global_position = at
	p.restart()


func _flash_light(at: Vector3, power: float) -> void:
	var i := _light_head
	_light_head = (i + 1) % LIGHTS
	var l := _lights[i]
	l.global_position = at + Vector3(0, 1.0, 0)
	l.omni_range = 8.0 + 4.0 * power
	l.visible = true
	_light_age[i] = 0.0
	_light_power[i] = power


func _process(delta: float) -> void:
	for i in LIGHTS:
		if _light_age[i] > 0.6:
			continue
		_light_age[i] += delta
		var f := 1.0 - _light_age[i] / 0.6
		_lights[i].light_energy = 6.0 * f * f * minf(_light_power[i], 3.0)
		_lights[i].visible = f > 0.0


# --- Presets -----------------------------------------------------------------

func _make(name: String) -> GPUParticles3D:
	var p := GPUParticles3D.new()
	p.name = name
	p.one_shot = true
	p.emitting = false
	p.explosiveness = 1.0
	p.local_coords = false
	p.fixed_fps = 0
	p.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	p.visibility_aabb = AABB(Vector3(-20, -5, -20), Vector3(40, 30, 40))
	var m := ParticleProcessMaterial.new()
	p.process_material = m
	m.direction = Vector3.UP
	var base := {}
	match name:
		"flash":
			# One white-hot ball, gone in a tenth of a second.
			p.amount = 1
			p.lifetime = 0.14
			m.spread = 0.0
			m.gravity = Vector3.ZERO
			m.scale_curve = _curve([[0.0, 0.4], [0.3, 1.0], [1.0, 0.0]])
			m.color_ramp = _gradient([[0.0, Color(1, 1, 0.9, 1)], [1.0, Color(1, 0.8, 0.4, 0)]])
			p.draw_pass_1 = _quad(_sprite_material(true))
			base = {"scale_min": 4.0, "scale_max": 4.0, "v_min": 0.0, "v_max": 0.0, "max_amount": 1}
		"fireball":
			# Billowing fire: fast out, slows, rises, cools from white to red
			# and fades.
			p.amount = 24
			p.lifetime = 0.75
			p.randomness = 0.5
			m.spread = 180.0
			m.damping_min = 6.0
			m.damping_max = 9.0
			m.gravity = Vector3(0, 2.5, 0)
			m.emission_shape = ParticleProcessMaterial.EMISSION_SHAPE_SPHERE
			m.angle_min = 0.0
			m.angle_max = 360.0
			m.scale_curve = _curve([[0.0, 0.5], [0.25, 1.0], [1.0, 0.7]])
			m.color_ramp = _gradient([[0.0, Color(1.0, 0.95, 0.75, 1)], [0.2, Color(1.0, 0.62, 0.2, 1)],
				[0.55, Color(0.85, 0.25, 0.06, 0.8)], [1.0, Color(0.2, 0.08, 0.04, 0)]])
			p.draw_pass_1 = _quad(_sprite_material(true))
			base = {"scale_min": 1.8, "scale_max": 3.0, "v_min": 3.0, "v_max": 7.0, "emit_r": 0.5, "max_amount": 24}
		"smoke":
			# Dark smoke that rises, spreads, drifts downwind and thins out.
			p.amount = 20
			p.lifetime = 4.5
			p.randomness = 0.4
			m.spread = 60.0
			m.damping_min = 1.5
			m.damping_max = 2.5
			m.gravity = Vector3(0.4, 1.0, 0.1)
			m.emission_shape = ParticleProcessMaterial.EMISSION_SHAPE_SPHERE
			m.angle_min = 0.0
			m.angle_max = 360.0
			m.angular_velocity_min = -20.0
			m.angular_velocity_max = 20.0
			m.scale_curve = _curve([[0.0, 0.35], [0.4, 0.85], [1.0, 1.0]])
			m.color_ramp = _gradient([[0.0, Color(0.16, 0.15, 0.14, 0.0)], [0.08, Color(0.16, 0.15, 0.14, 0.85)],
				[0.55, Color(0.3, 0.29, 0.27, 0.6)], [1.0, Color(0.42, 0.4, 0.37, 0.0)]])
			p.draw_pass_1 = _quad(_sprite_material(false))
			base = {"scale_min": 2.2, "scale_max": 3.4, "v_min": 1.0, "v_max": 3.0, "emit_r": 0.5, "max_amount": 20}
		"dust":
			# A ring of dust rolling out over the ground.
			p.amount = 24
			p.lifetime = 1.6
			p.randomness = 0.3
			m.emission_shape = ParticleProcessMaterial.EMISSION_SHAPE_RING
			m.emission_ring_axis = Vector3.UP
			m.emission_ring_height = 0.1
			m.direction = Vector3(1, 0.15, 0)
			m.spread = 180.0
			m.flatness = 0.9
			m.radial_velocity_min = 2.0
			m.radial_velocity_max = 5.0
			m.damping_min = 3.0
			m.damping_max = 5.0
			m.gravity = Vector3(0, 0.3, 0)
			m.angle_min = 0.0
			m.angle_max = 360.0
			m.scale_curve = _curve([[0.0, 0.4], [0.5, 1.0], [1.0, 1.0]])
			m.color_ramp = _gradient([[0.0, Color(0.52, 0.45, 0.37, 0.0)], [0.1, Color(0.52, 0.45, 0.37, 0.7)],
				[1.0, Color(0.58, 0.52, 0.45, 0.0)]])
			p.draw_pass_1 = _quad(_sprite_material(false))
			base = {"scale_min": 1.6, "scale_max": 2.6, "v_min": 0.5, "v_max": 2.0, "emit_r": 0.8, "max_amount": 24}
		"debris":
			# Chunks thrown up that tumble and fall.
			p.amount = 16
			p.lifetime = 1.8
			p.randomness = 0.4
			m.spread = 65.0
			m.gravity = Vector3(0, -18, 0)
			m.angular_velocity_min = -540.0
			m.angular_velocity_max = 540.0
			m.particle_flag_rotate_y = true
			m.collision_mode = ParticleProcessMaterial.COLLISION_DISABLED
			var box := BoxMesh.new()
			box.size = Vector3(0.22, 0.1, 0.3)
			var mat := StandardMaterial3D.new()
			mat.vertex_color_use_as_albedo = true
			mat.roughness = 0.85
			box.material = mat
			p.draw_pass_1 = box
			base = {"scale_min": 0.6, "scale_max": 1.4, "v_min": 5.0, "v_max": 10.0, "max_amount": 16}
		"sparks":
			# Hot streaks that fall and go out.
			p.amount = 64
			p.lifetime = 0.9
			p.randomness = 0.5
			m.spread = 180.0
			m.gravity = Vector3(0, -14, 0)
			m.particle_flag_align_y = true
			m.color_ramp = _gradient([[0.0, Color(1, 1, 0.85, 1)], [0.5, Color(1, 0.65, 0.2, 1)],
				[1.0, Color(0.8, 0.25, 0.05, 0)]])
			var streak := BoxMesh.new()
			streak.size = Vector3(0.035, 0.35, 0.035)
			var sm := StandardMaterial3D.new()
			sm.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
			sm.vertex_color_use_as_albedo = true
			sm.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
			sm.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
			streak.material = sm
			p.draw_pass_1 = streak
			base = {"scale_min": 0.8, "scale_max": 1.3, "v_min": 6.0, "v_max": 13.0, "max_amount": 64}
		"ring":
			# A shockwave over the ground: a flat ring that widens and fades.
			p.amount = 1
			p.lifetime = 0.45
			m.spread = 0.0
			m.gravity = Vector3.ZERO
			m.scale_curve = _curve([[0.0, 0.1], [1.0, 1.0]])
			m.color_ramp = _gradient([[0.0, Color(1.0, 0.9, 0.7, 0.8)], [1.0, Color(0.8, 0.7, 0.55, 0.0)]])
			var plane := PlaneMesh.new()
			plane.size = Vector2(1, 1)
			var rm := StandardMaterial3D.new()
			rm.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
			rm.vertex_color_use_as_albedo = true
			rm.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
			rm.albedo_texture = ring_texture()
			rm.cull_mode = BaseMaterial3D.CULL_DISABLED
			plane.material = rm
			p.draw_pass_1 = plane
			base = {"scale_min": 11.0, "scale_max": 11.0, "v_min": 0.0, "v_max": 0.0, "max_amount": 1}
	m.scale_min = float(base.scale_min)
	m.scale_max = float(base.scale_max)
	m.initial_velocity_min = float(base.v_min)
	m.initial_velocity_max = float(base.v_max)
	p.set_meta("base", base)
	return p


static func _quad(mat: Material) -> QuadMesh:
	var q := QuadMesh.new()
	q.size = Vector2(1, 1)
	q.material = mat
	return q


## Camera-facing soft sprite: additive (fire) or alpha blended (smoke).
static func _sprite_material(additive: bool) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.vertex_color_use_as_albedo = true
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	if additive:
		m.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
	m.billboard_mode = BaseMaterial3D.BILLBOARD_PARTICLES
	m.billboard_keep_scale = true
	m.albedo_texture = puff_texture()
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m


## A soft, ragged round puff: white, alpha falling off from the middle,
## broken up by noise. Made once.
static func puff_texture() -> Texture2D:
	if _puff == null:
		var n := 64
		var img := Image.create(n, n, false, Image.FORMAT_RGBA8)
		var noise := FastNoiseLite.new()
		noise.seed = 3
		noise.frequency = 0.09
		noise.fractal_octaves = 3
		for y in n:
			for x in n:
				var d := Vector2(x + 0.5 - n * 0.5, y + 0.5 - n * 0.5).length() / (n * 0.5)
				var a := clampf(1.0 - d, 0.0, 1.0)
				a = a * a * (3.0 - 2.0 * a)
				var v := noise.get_noise_2d(x, y) * 0.5 + 0.5
				a *= clampf(0.45 + v * 0.9, 0.0, 1.0)
				img.set_pixel(x, y, Color(1, 1, 1, a))
		img.generate_mipmaps()
		_puff = ImageTexture.create_from_image(img)
	return _puff


## A soft ring for shockwaves. Made once.
static func ring_texture() -> Texture2D:
	if _ring == null:
		var n := 64
		var img := Image.create(n, n, false, Image.FORMAT_RGBA8)
		for y in n:
			for x in n:
				var d := Vector2(x + 0.5 - n * 0.5, y + 0.5 - n * 0.5).length() / (n * 0.5)
				var a := clampf(1.0 - absf(d - 0.85) / 0.12, 0.0, 1.0)
				img.set_pixel(x, y, Color(1, 1, 1, a * a))
		img.generate_mipmaps()
		_ring = ImageTexture.create_from_image(img)
	return _ring


static func _curve(points: Array) -> CurveTexture:
	var c := Curve.new()
	for pt: Array in points:
		c.add_point(Vector2(pt[0], pt[1]))
	var t := CurveTexture.new()
	t.curve = c
	return t


static func _gradient(stops: Array) -> GradientTexture1D:
	var g := Gradient.new()
	var offsets := PackedFloat32Array()
	var colors := PackedColorArray()
	for s: Array in stops:
		offsets.append(s[0])
		colors.append(s[1])
	g.offsets = offsets
	g.colors = colors
	var t := GradientTexture1D.new()
	t.gradient = g
	return t
