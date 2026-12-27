extends RefCounted
## Stylized effects shared by defenses: muzzle flash, tracers, casings,
## smoke, sparks and fire. Puffs are opaque low-poly balls that grow and
## shrink instead of transparent sprites: they match the toon look and cost
## no overdraw sorting.

static var _cache := {}


static func flat_material(color: Color, unshaded := false) -> StandardMaterial3D:
	var key := "flat_%s_%s" % [color.to_html(), unshaded]
	if not _cache.has(key):
		var m := StandardMaterial3D.new()
		m.albedo_color = color
		m.roughness = 1.0
		if unshaded:
			m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		_cache[key] = m
	return _cache[key]


## Material that takes the particle color (from `color_ramp`).
static func particle_material(unshaded: bool) -> StandardMaterial3D:
	var key := "particle_%s" % unshaded
	if not _cache.has(key):
		var m := StandardMaterial3D.new()
		m.vertex_color_use_as_albedo = true
		m.roughness = 1.0
		if unshaded:
			m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		_cache[key] = m
	return _cache[key]


## See-through grey for the spinning barrel blur.
static func blur_material() -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.albedo_color = Color(0.25, 0.26, 0.28, 0.0)
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m


## A soft camera-facing puff about `radius` across: additive for fire and
## flashes, alpha blended for smoke.
static func _puff_mesh(radius: float, additive: bool) -> QuadMesh:
	var m := QuadMesh.new()
	m.size = Vector2.ONE * radius * 2.6
	var mat := StandardMaterial3D.new()
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.vertex_color_use_as_albedo = true
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	if additive:
		mat.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
	mat.billboard_mode = BaseMaterial3D.BILLBOARD_PARTICLES
	mat.billboard_keep_scale = true
	mat.albedo_texture = Effects.puff_texture()
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	m.material = mat
	return m


static func _grow_shrink() -> Curve:
	var c := Curve.new()
	c.add_point(Vector2(0.0, 0.25))
	c.add_point(Vector2(0.25, 1.0))
	c.add_point(Vector2(1.0, 0.0))
	return c


static func _ramp(colors: Array, offsets: Array) -> Gradient:
	var g := Gradient.new()
	g.colors = PackedColorArray(colors)
	g.offsets = PackedFloat32Array(offsets)
	return g


## Star of bright cones pointing forward (-Z) and out to the sides.
static func muzzle_flash() -> Node3D:
	var root := Node3D.new()
	root.name = "Flash"
	var core := flat_material(Color(1.0, 0.95, 0.7), true)
	var outer := flat_material(Color(1.0, 0.62, 0.15), true)
	var shapes := [
		[0.0, 0.0, 0.32, 1.5, outer],
		[0.0, 0.0, 0.18, 1.0, core],
		[90.0, 0.0, 0.12, 0.55, outer],
		[90.0, 120.0, 0.12, 0.55, outer],
		[90.0, 240.0, 0.12, 0.55, outer],
	]
	for s in shapes:
		var cone := CylinderMesh.new()
		cone.top_radius = 0.0
		cone.bottom_radius = s[2]
		cone.height = s[3]
		cone.radial_segments = 6
		cone.rings = 1
		cone.material = s[4]
		var mi := MeshInstance3D.new()
		mi.mesh = cone
		mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		var pivot := Node3D.new()
		pivot.rotation_degrees = Vector3(0, 0, s[1])
		if s[0] == 0.0:
			# Forward: cylinder +Y turned to -Z.
			mi.rotation_degrees = Vector3(-90, 0, 0)
			mi.position = Vector3(0, 0, -s[3] * 0.5)
		else:
			mi.position = Vector3(0, s[3] * 0.5, -0.05)
		pivot.add_child(mi)
		root.add_child(pivot)
	var ball := MeshInstance3D.new()
	ball.mesh = _puff_mesh(0.22, true)
	root.add_child(ball)
	root.visible = false
	return root


static func tracer() -> MeshInstance3D:
	var m := BoxMesh.new()
	m.size = Vector3(0.07, 0.07, 2.2)
	m.material = flat_material(Color(1.0, 0.85, 0.4), true)
	var mi := MeshInstance3D.new()
	mi.mesh = m
	mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	mi.visible = false
	return mi


## Brass casings thrown out to the right (+X) of the emitter.
static func casings() -> CPUParticles3D:
	var p := CPUParticles3D.new()
	p.name = "Casings"
	var box := BoxMesh.new()
	box.size = Vector3(0.04, 0.04, 0.12)
	box.material = flat_material(Color(0.86, 0.66, 0.26))
	p.mesh = box
	p.amount = 48
	p.lifetime = 0.9
	p.emitting = false
	p.local_coords = false
	p.direction = Vector3(1, 0.7, 0.3)
	p.spread = 18.0
	p.initial_velocity_min = 3.5
	p.initial_velocity_max = 5.0
	p.gravity = Vector3(0, -14, 0)
	p.angular_velocity_min = -720.0
	p.angular_velocity_max = 720.0
	p.particle_flag_rotate_y = true
	return p


static func smoke(amount: int, lifetime: float, size: float, color: Color) -> CPUParticles3D:
	var p := CPUParticles3D.new()
	p.name = "Smoke"
	p.mesh = _puff_mesh(size, false)
	p.amount = amount
	p.lifetime = lifetime
	p.emitting = false
	p.local_coords = false
	p.direction = Vector3(0, 1, 0)
	p.spread = 14.0
	p.initial_velocity_min = 0.6
	p.initial_velocity_max = 1.2
	p.gravity = Vector3(0.35, 0.5, 0.0)  # drifts up and downwind
	p.damping_min = 0.2
	p.damping_max = 0.4
	p.scale_amount_min = 0.8
	p.scale_amount_max = 1.6
	p.scale_amount_curve = _grow_shrink()
	p.emission_shape = CPUParticles3D.EMISSION_SHAPE_SPHERE
	p.emission_sphere_radius = 0.2
	var thin := color.darkened(0.2)
	thin.a = 0.0
	var start := color.lightened(0.15)
	start.a = 0.0
	p.color_ramp = _ramp([start, color.lightened(0.15), color, thin], [0.0, 0.08, 0.5, 1.0])
	p.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	return p


static func sparks() -> CPUParticles3D:
	var p := CPUParticles3D.new()
	p.name = "Sparks"
	var box := BoxMesh.new()
	box.size = Vector3(0.03, 0.03, 0.18)
	box.material = particle_material(true)
	p.mesh = box
	p.amount = 24
	p.lifetime = 0.6
	p.explosiveness = 0.85  # bursts, not a stream
	p.emitting = false
	p.local_coords = false
	p.direction = Vector3(0.6, 1, 0)
	p.spread = 50.0
	p.initial_velocity_min = 3.0
	p.initial_velocity_max = 6.0
	p.gravity = Vector3(0, -12, 0)
	p.particle_flag_align_y = true
	p.color_ramp = _ramp([Color(1, 1, 0.8), Color(1, 0.7, 0.2), Color(0.9, 0.3, 0.05)], [0.0, 0.5, 1.0])
	p.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	return p


static func fire(amount: int, size: float) -> CPUParticles3D:
	var p := CPUParticles3D.new()
	p.name = "Fire"
	p.mesh = _puff_mesh(size, true)
	p.amount = amount
	p.lifetime = 0.8
	p.emitting = false
	p.local_coords = false
	p.direction = Vector3(0, 1, 0)
	p.spread = 12.0
	p.initial_velocity_min = 1.2
	p.initial_velocity_max = 2.2
	p.gravity = Vector3(0, 1.5, 0)
	p.emission_shape = CPUParticles3D.EMISSION_SHAPE_SPHERE
	p.emission_sphere_radius = size * 1.2
	var c := Curve.new()
	c.add_point(Vector2(0.0, 1.0))
	c.add_point(Vector2(1.0, 0.0))
	p.scale_amount_curve = c
	p.scale_amount_min = 0.8
	p.scale_amount_max = 1.4
	p.color_ramp = _ramp([Color(1, 0.95, 0.55), Color(1, 0.55, 0.1), Color(0.75, 0.15, 0.05),
		Color(0.2, 0.12, 0.1)], [0.0, 0.35, 0.75, 1.0])
	p.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	return p
