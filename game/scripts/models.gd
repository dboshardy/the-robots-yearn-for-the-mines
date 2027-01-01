class_name Models
extends RefCounted
## Placeholder models for the stylized render test. Forward is -Z, up is +Y,
## the origin sits on the ground at the center of the footprint.
##
## Silhouette rules from the design doc: walls long and low; defenses a squat
## base with the weapon on top, weapon shape showing the weapon; production
## blocky with one unique roof feature; units on legs, treads or wheels; crew
## person-sized and bright. Hive shapes are rounded and asymmetric.

const P := preload("res://scripts/palette.gd")
const K := preload("res://scripts/model_kit.gd")

static var _cache := {}


static func get_mesh(name: String) -> ArrayMesh:
	if not _cache.has(name):
		_cache[name] = K.build(parts_of(name) + detail_of(name))
	return _cache[name]


static func parts_of(name: String) -> Array:
	match name:
		"drone": return drone()
		"breacher": return breacher()
		"warrior": return warrior()
		"tunneler": return tunneler()
		"strider": return strider()
		"colossus": return colossus()
		"seismic_sensor": return seismic_sensor()
		"walker": return walker()
		"crew": return crew()
		"core": return core()
		"drill_large": return drill_large()
		"munitions_plant": return munitions_plant()
		"factory_small": return factory_small()
		"factory_medium": return factory_medium()
		"factory_large": return factory_large()
		"scout": return scout()
		"anti_swarm": return anti_swarm()
		"heavy_walker": return heavy_walker()
		"belt_fast": return belt_fast()
		"level_pip": return level_pip()
		"electric": return electric()
		"wire": return wire()
		"hedgehog": return hedgehog()
		"claymore": return claymore()
		"betty": return betty()
		"conveyor": return conveyor()
		"belt": return belt()
		"turret_bed_s": return turret_bed(4.0, 0.7)
		"turret_bed_m": return turret_bed(4.0, 1.0)
		"turret_bed_l": return turret_bed(6.0, 1.4)
		"trestle": return trestle()
		"hub": return hub()
		"depot": return depot()
		"drill_small": return drill_small()
		"crystal_drill": return crystal_drill()
		"builder_bot": return builder_bot()
		"item": return item()
		"wall": return wall()
		"bastion": return bastion()
		"trench": return trench()
		"field_mine": return field_mine()
		"mine_field": return mine_field()
		"field_post": return field_post()
		"field_tape": return field_tape()
		"autocannon": return autocannon()
		"machine_gun": return machine_gun()
		"mortar": return mortar()
		"lancer": return lancer()
		"gatling": return gatling()
		"flamethrower": return flamethrower()
		"autocannon_double": return autocannon_double()
		"arc_projector": return arc_projector()
		"heavy_cannon": return heavy_cannon()
		"field_mine_laser": return field_mine_laser()
		"field_mine_arc": return field_mine_arc()
		"laser_field": return mine_field("field_mine_laser")
		"arc_field": return mine_field("field_mine_arc")
		"ore_deposit": return ore_deposit()
		"crystal_deposit": return crystal_deposit()
		"rock": return rock()
		"nest": return nest()
		"reactor": return reactor()
		"solar_array": return solar_array()
		"wind_turbine": return wind_turbine()
		"wind_rotor": return wind_rotor()
		"wind_turbine_full": return wind_turbine() + _moved(wind_rotor(), ROTOR_AT)
		"nest_ruin": return nest_ruin()
		"gate": return gate()
		"gate_ruin": return gate_ruin()
	push_error("Models: unknown model %s" % name)
	return []


# --- Detail ----------------------------------------------------------------
# Small parts for close zoom, added on top of each model's main shapes. They
# stay inside the silhouette: none changes how a model reads at far zoom.

static func detail_of(name: String) -> Array:
	var d := []
	match name:
		"machine_gun":
			d = _mount(0.9, 0.8)
		"gatling":
			d = _mount(1.0, 0.8)
			d.append(K.cyl(0.2, 0.2, 0.5, Vector3(0, 1.25, -0.15), P.GUNMETAL_DARK, 12, Vector3(90, 0, 0)))
			d.append(_pipe(Vector3(0.6, 1.3, 0.2), Vector3(0.25, 1.4, -0.3), 0.08, P.AMMO))
			d.append(K.box(Vector3(0.08, 0.2, 0.25), Vector3(0, 1.72, 0.0), P.GUNMETAL_DARK))
			d.append_array(_grille(Vector3(-0.56, 1.2, 0.3), 0.7, 0.4, 90.0))
		"autocannon", "autocannon_double":
			d = _mount(1.3, 1.0)
			var w := 1.0 if name == "autocannon" else 1.2
			d.append(K.cyl(0.32, 0.36, 0.12, Vector3(0.3, 2.06, 0.0), P.GUNMETAL_DARK, 12))
			d.append(K.box(Vector3(0.15, 0.25, 0.3), Vector3(-0.4, 2.12, -0.4), P.GUNMETAL_DARK))
			d.append_array(_grille(Vector3(-w * 0.8, 1.5, 0.2), 0.9, 0.45, 90.0))
			d.append_array(_grille(Vector3(0, 1.45, 1.01), 1.0, 0.4, 0.0))
		"flamethrower":
			d = _mount(1.0, 0.7)
			for side in [-1.0, 1.0]:
				d.append(_pipe(Vector3(side * 0.42, 1.0, 0.25), Vector3(side * 0.15, 0.95, -0.6), 0.06, P.GUNMETAL_DARK))
				d.append(K.box(Vector3(0.06, 0.66, 0.06), Vector3(side * 0.42, 1.25, 1.0), P.GUNMETAL_DARK))
			d.append(K.ball(0.07, Vector3(0, 0.95, -2.25), P.LAMP))
			d.append(K.box(Vector3(0.6, 0.06, 0.9), Vector3(0, 1.32, -0.2), P.GUNMETAL_DARK))
		"lancer":
			d = _mount(1.0, 0.8)
			for k in 4:
				d.append(K.box(Vector3(1.26, 0.05, 0.08), Vector3(0, 1.0 + k * 0.15, 0.85), P.GUNMETAL, Vector3.ZERO))
			for side in [-1.0, 1.0]:
				d.append(_pipe(Vector3(side * 0.2, 1.75, 0.1), Vector3(side * 0.22, 1.45, -0.9), 0.05, P.ACCENT))
		"arc_projector":
			d = _mount(1.0, 0.6)
			for k in 3:
				var a := TAU * k / 3.0
				var at := Vector3(cos(a) * 0.45, 1.25, sin(a) * 0.45)
				d.append(K.cyl(0.08, 0.1, 0.5, at, P.CONCRETE, 8))
				d.append(K.cyl(0.12, 0.12, 0.04, at + Vector3(0, 0.1, 0), P.CONCRETE, 8))
				d.append(_pipe(at + Vector3(0, 0.25, 0), Vector3(0, 1.6, 0), 0.03, P.ORE))
		"heavy_cannon":
			d = _mount(1.9, 0.9)
			for side in [-1.0, 1.0]:
				d.append(K.cyl(0.12, 0.12, 1.6, Vector3(side * 0.5, 1.45, -1.4), P.GUNMETAL, 10, Vector3(90, 0, 0)))
				d.append(K.box(Vector3(0.3, 0.2, 0.15), Vector3(side * 0.6, 2.25, -0.98), P.GLASS))
			d.append(K.cyl(0.4, 0.45, 0.15, Vector3(-0.5, 2.37, 0.6), P.GUNMETAL_DARK, 12))
			d.append_array(_grille(Vector3(0, 1.5, 1.61), 1.6, 0.6, 0.0))
			for k in 3:
				d.append(K.box(Vector3(0.08, 0.08, 0.5), Vector3(-0.2 + k * 0.2, 1.8, -4.7), P.GUNMETAL, Vector3.ZERO))
		"mortar":
			d = _mount(1.2, 0.7)
			for k in 3:
				d.append(K.cyl(0.14, 0.14, 0.55, Vector3(0.75 - k * 0.32, 0.98, 0.85), P.AMMO, 10))
				d.append(K.ball(0.14, Vector3(0.75 - k * 0.32, 1.25, 0.85), P.HAZARD, Vector3(1, 1.4, 1), 10, 5))
			d.append(K.box(Vector3(1.2, 0.08, 0.35), Vector3(0, 0.74, 0.85), P.GUNMETAL_DARK))
		"core":
			pass
		"drill_large":
			d.append_array(_grille(Vector3(-3.01, 0.5, 0), 3.0, 0.5, 90.0))
			d.append_array(_grille(Vector3(0, 0.5, -3.01), 3.0, 0.5, 0.0))
			d.append_array(_ladder(Vector3(1.6, 0.9, -1.75), 7.4, 0.0))
			d.append(K.ball(0.15, Vector3(0, 9.65, -0.9), P.LAMP))
			d.append(_pipe(Vector3(1.6, 1.4, 1.6), Vector3(0.4, 1.4, 0.4), 0.15, P.GUNMETAL_DARK))
		"drill_small":
			d.append_array(_grille(Vector3(-1.81, 0.4, 0), 1.8, 0.4, 90.0))
			d.append(K.ball(0.1, Vector3(0, 5.62, -0.4), P.LAMP))
			d.append(_pipe(Vector3(0.9, 1.0, 0.9), Vector3(0.25, 1.0, 0.25), 0.1, P.GUNMETAL_DARK))
		"crystal_drill":
			for k in 3:
				var a := k * TAU / 3.0 + PI / 3.0
				d.append_array(_grille(Vector3(cos(a), 0, sin(a)) * 1.72 + Vector3(0, 2.0, 0), 1.2, 0.6,
					rad_to_deg(PI / 2.0 - a)))
			d.append(K.ball(0.12, Vector3(0, 3.75, -1.7), P.LAMP))
		"munitions_plant":
			d.append_array(_grille(Vector3(-4.01, 2.6, 0), 3.0, 1.0, 90.0))
			d.append_array(_grille(Vector3(4.01, 2.6, 1.2), 2.0, 0.8, 90.0))
			d.append(K.box(Vector3(2.4, 2.8, 0.15), Vector3(-1.5, 1.4, -2.8), P.GUNMETAL_DARK))
			for k in 6:
				d.append(K.box(Vector3(2.3, 0.05, 0.05), Vector3(-1.5, 0.3 + k * 0.45, -2.89), P.GUNMETAL))
			d.append(K.ball(0.15, Vector3(-1.5, 3.0, -2.95), P.LAMP))
			d.append(_pipe(Vector3(-2.5, 4.3, 1.0), Vector3(-2.5, 4.3, -1.8), 0.18, P.GUNMETAL_DARK))
			d.append(K.box(Vector3(1.6, 0.6, 1.2), Vector3(2.4, 4.6, 1.4), P.GUNMETAL_DARK))
		"factory_small", "factory_medium", "factory_large":
			var half: float = {"factory_small": 3.5, "factory_medium": 5.0, "factory_large": 6.0}[name]
			var roof: float = {"factory_small": 3.9, "factory_medium": 4.92, "factory_large": 6.4}[name]
			var door_w: float = {"factory_small": 3.2, "factory_medium": 5.0, "factory_large": 6.5}[name]
			var door_h: float = {"factory_small": 2.8, "factory_medium": 3.8, "factory_large": 5.0}[name]
			# Ribs on the bay door, lamps either side, vents on the walls and roof.
			for k in int(door_h / 0.45):
				d.append(K.box(Vector3(door_w - 0.1, 0.05, 0.05), Vector3(0, 0.3 + k * 0.45, -half - 0.22),
					P.GUNMETAL))
			for side in [-1.0, 1.0]:
				d.append(K.ball(0.14, Vector3(side * (door_w * 0.5 + 0.4), door_h, -half - 0.1), P.LAMP))
				d.append_array(_grille(Vector3(side * (half + 0.01), roof * 0.6, half * 0.4), half * 0.6, 0.6,
					90.0))
				d.append(K.box(Vector3(0.9, 0.5, 0.9), Vector3(side * half * 0.5, roof + 0.25, half * 0.55),
					P.GUNMETAL_DARK))
			d.append(_pipe(Vector3(half - 0.3, 0.2, half + 0.15), Vector3(half - 0.3, roof, half + 0.15), 0.15,
				P.GUNMETAL_DARK))
		"hub":
			d = _bolts(Vector3(0, 0.8, 0), 1.65, 12)
			d.append(K.ball(0.12, Vector3(0, 2.5, 0), P.LAMP))
		"depot":
			for k in 2:
				d.append(K.box(Vector3(2.24, 0.08, 2.04), Vector3(-1.4, 1.0 + k * 0.9, -1.3), P.GUNMETAL_DARK))
			d.append(K.ball(0.14, Vector3(2.1, 5.6, 0.4), P.LAMP))
			d.append(K.box(Vector3(0.05, 1.4, 0.05), Vector3(2.1, 4.5, -1.2), P.GUNMETAL_DARK))
		"seismic_sensor":
			d.append_array(_grille(Vector3(1.01, 1.15, 0), 1.2, 0.5, 90.0))
		"wall":
			# Pour seams on both faces and rebar ends on top.
			for side in [-1.0, 1.0]:
				for k in 3:
					d.append(K.box(Vector3(0.05, 3.2, 0.03), Vector3(-2.0 + k * 2.0, 1.9, side * 0.91), P.ROCK))
				for k in 8:
					d.append(K.cyl(0.04, 0.04, 0.2, Vector3(-3.5 + k * 1.0, 3.7, side * 0.5), P.ORE, 6))
		"walker":
			d.append_array(_grille(Vector3(0, 2.3, 1.21), 1.4, 0.5, 0.0))
			d.append(K.cyl(0.03, 0.03, 0.9, Vector3(-0.6, 3.2, 0.9), P.GUNMETAL_DARK, 4))
			d.append(K.ball(0.08, Vector3(0.5, 2.86, -1.0), P.LAMP))
		"heavy_walker":
			d.append_array(_grille(Vector3(0, 2.8, 1.71), 2.4, 0.7, 0.0))
			d.append(K.cyl(0.04, 0.04, 1.4, Vector3(1.2, 4.1, 1.2), P.GUNMETAL_DARK, 4))
			for side in [-1.0, 1.0]:
				d.append(K.ball(0.1, Vector3(side * 0.6, 3.4, -1.75), P.LAMP))
		"anti_swarm":
			for side in [-1.0, 1.0]:
				for k in 4:
					d.append(K.cyl(0.18, 0.18, 0.06, Vector3(side * 0.94, 0.28, -0.7 + k * 0.47), P.GUNMETAL, 10,
						Vector3(0, 0, 90)))
			d.append(K.ball(0.07, Vector3(0.3, 1.6, -0.35), P.LAMP))
		"scout":
			d.append(K.box(Vector3(0.4, 0.3, 0.25), Vector3(0, 1.2, 0.62), P.GUNMETAL_DARK))
			d.append(K.ball(0.05, Vector3(0.2, 2.45, 0.3), P.LAMP))
	return d


## Turntable ring and bolt circle where a weapon sits on its base of
## radius `r`, whose top is at height `y`.
static func _mount(r: float, y: float) -> Array:
	var d := [K.cyl(r * 0.78, r * 0.82, 0.12, Vector3(0, y + 0.06, 0), P.GUNMETAL_DARK, 20)]
	d.append_array(_bolts(Vector3(0, y, 0), r * 0.9, 10))
	return d


## `n` bolt heads in a circle of radius `r` on a flat top at `at`.
static func _bolts(at: Vector3, r: float, n: int) -> Array:
	var d := []
	for k in n:
		var a := TAU * k / n
		d.append(K.cyl(0.06, 0.06, 0.08, at + Vector3(cos(a) * r, 0.04, sin(a) * r), P.GUNMETAL_DARK, 6))
	return d


## A louvred vent `w` wide and `h` tall, its face at `at`, turned `yaw`
## degrees about Y (0: facing +Z).
static func _grille(at: Vector3, w: float, h: float, yaw: float) -> Array:
	var b := Basis(Vector3.UP, deg_to_rad(yaw))
	var d := [K.box(Vector3(w, h, 0.1), at, P.GUNMETAL_DARK, Vector3(0, yaw, 0))]
	var n := maxi(2, int(h / 0.14))
	for k in n:
		var y := -h * 0.5 + (k + 0.5) * h / n
		d.append(K.box(Vector3(w * 0.9, 0.04, 0.08), at + b * Vector3(0, y, 0.06), P.GUNMETAL,
			Vector3(-30, yaw, 0)))
	return d


## A ladder `height` tall from `at`, rungs along X, turned `yaw` about Y.
static func _ladder(at: Vector3, height: float, yaw: float) -> Array:
	var b := Basis(Vector3.UP, deg_to_rad(yaw))
	var d := []
	for side in [-1.0, 1.0]:
		d.append(K.box(Vector3(0.06, height, 0.06), at + b * Vector3(side * 0.25, height * 0.5, 0),
			P.GUNMETAL_DARK, Vector3(0, yaw, 0)))
	for k in int(height / 0.4):
		d.append(K.box(Vector3(0.5, 0.04, 0.04), at + b * Vector3(0, 0.3 + k * 0.4, 0), P.GUNMETAL,
			Vector3(0, yaw, 0)))
	return d


## A round pipe of radius `r` from `a` to `b`.
static func _pipe(a: Vector3, b: Vector3, r: float, color: Color) -> Dictionary:
	var dir := (b - a)
	var length := dir.length()
	var rot := Basis(Quaternion(Vector3.UP, dir / length)).get_euler() * (180.0 / PI)
	return K.cyl(r, r, length, (a + b) * 0.5, color, 10, rot)


# --- Units ---------------------------------------------------------------

static func drone() -> Array:
	var parts := [
		K.ball(0.5, Vector3(0, 0.38, 0.28), P.HIVE_CHITIN, Vector3(0.9, 0.6, 1.1), 12, 6),
		K.ball(0.3, Vector3(0, 0.42, -0.15), P.HIVE_DARK, Vector3.ONE, 10, 6),
		K.ball(0.2, Vector3(0, 0.36, -0.42), P.HIVE_CHITIN, Vector3(1.1, 0.9, 1.0), 10, 5),
		K.box(Vector3(0.06, 0.06, 0.25), Vector3(0.1, 0.3, -0.62), P.HIVE_GLOW, Vector3(0, -20, 0)),
		K.box(Vector3(0.06, 0.06, 0.25), Vector3(-0.1, 0.3, -0.62), P.HIVE_GLOW, Vector3(0, 20, 0)),
		K.box(Vector3(0.12, 0.05, 0.5), Vector3(0, 0.66, 0.3), P.HIVE_GLOW),
	]
	for side in [-1.0, 1.0]:
		for k in 3:
			var z := -0.25 + k * 0.28
			parts.append(K.box(Vector3(0.55, 0.06, 0.06), Vector3(side * 0.38, 0.22, z), P.HIVE_DARK,
				Vector3(0, (k - 1) * 25.0 * side, side * -35.0)))
	return parts


## Swollen drone carrying a glowing blast sac on its back.
static func breacher() -> Array:
	var parts := [
		K.ball(0.55, Vector3(0, 0.45, 0.1), P.HIVE_CHITIN, Vector3(1.0, 0.7, 1.2), 11, 6),
		K.ball(0.65, Vector3(0, 0.95, 0.25), P.HIVE_GLOW, Vector3(1.0, 0.85, 1.1), 13, 7),
		K.ball(0.28, Vector3(0, 0.45, -0.55), P.HIVE_DARK, Vector3(1.1, 0.9, 1.0), 10, 5),
		K.box(Vector3(0.07, 0.07, 0.3), Vector3(0.12, 0.35, -0.82), P.HIVE_GLOW, Vector3(0, -20, 0)),
		K.box(Vector3(0.07, 0.07, 0.3), Vector3(-0.12, 0.35, -0.82), P.HIVE_GLOW, Vector3(0, 20, 0)),
	]
	for k in 3:
		parts.append(K.box(Vector3(0.9, 0.06, 0.08), Vector3(0, 1.05 + k * 0.18 - 0.18, 0.25 + (k - 1) * 0.35),
			P.HIVE_DARK))
	for side in [-1.0, 1.0]:
		for k in 3:
			var z := -0.3 + k * 0.32
			parts.append(K.box(Vector3(0.6, 0.07, 0.07), Vector3(side * 0.45, 0.24, z), P.HIVE_DARK,
				Vector3(0, (k - 1) * 25.0 * side, side * -35.0)))
	return parts


## Big upright Hive commander: armored body, a glowing crest and two raised
## scythe arms.
static func warrior() -> Array:
	var parts := [
		K.ball(0.95, Vector3(0, 1.1, 0.35), P.HIVE_CHITIN, Vector3(1.0, 0.75, 1.3), 13, 7),
		K.ball(0.7, Vector3(0, 1.6, -0.45), P.HIVE_DARK, Vector3(1.0, 1.1, 1.0), 13, 7),
		K.ball(0.42, Vector3(0, 1.95, -1.05), P.HIVE_CHITIN, Vector3(1.0, 0.9, 1.2), 11, 6),
		K.box(Vector3(0.12, 0.1, 0.35), Vector3(0.18, 1.8, -1.45), P.HIVE_GLOW, Vector3(0, -20, 0)),
		K.box(Vector3(0.12, 0.1, 0.35), Vector3(-0.18, 1.8, -1.45), P.HIVE_GLOW, Vector3(0, 20, 0)),
	]
	# Crest along the back.
	for k in 4:
		parts.append(K.box(Vector3(0.12, 0.55 - k * 0.08, 0.35), Vector3(0, 2.25 - k * 0.15, -0.6 + k * 0.4),
			P.HIVE_GLOW, Vector3(-20, 0, 0)))
	for side in [-1.0, 1.0]:
		# Scythe arms.
		parts.append(K.box(Vector3(0.16, 1.1, 0.16), Vector3(side * 0.7, 2.0, -0.7), P.HIVE_DARK,
			Vector3(-30, 0, side * -20)))
		parts.append(K.box(Vector3(0.1, 0.12, 1.2), Vector3(side * 0.9, 2.5, -1.3), P.HIVE_CHITIN,
			Vector3(25, side * 10, 0)))
		for k in 3:
			var z := -0.5 + k * 0.6
			parts.append(K.box(Vector3(1.1, 0.12, 0.12), Vector3(side * 0.85, 0.5, z), P.HIVE_DARK,
				Vector3(0, (k - 1) * 22.0 * side, side * -40.0)))
	return parts


## Ascendant strider: a smooth lens-shaped body high on two long legs, a
## glowing band around it and a laser emitter under the front.
static func strider() -> Array:
	var parts := [
		K.ball(1.3, Vector3(0, 4.2, 0), P.ASC_SHELL, Vector3(1.0, 0.45, 1.25), 12, 6),
		K.cyl(1.32, 1.32, 0.12, Vector3(0, 4.2, 0), P.ASC_GLOW, 16),
		K.ball(0.55, Vector3(0, 4.75, 0), P.ASC_DARK, Vector3(1.0, 0.5, 1.0), 10, 4),
		K.cyl(0.14, 0.22, 0.9, Vector3(0, 3.8, -1.2), P.ASC_DARK, 8, Vector3(90, 0, 0)),
		K.ball(0.16, Vector3(0, 3.8, -1.68), P.ASC_GLOW, Vector3.ONE, 8, 4),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.22, 2.4, 0.22), Vector3(side * 0.8, 2.6, 0), P.ASC_SHELL, Vector3(0, 0, side * 12)))
		parts.append(K.box(Vector3(0.2, 2.0, 0.2), Vector3(side * 1.05, 1.0, 0), P.ASC_DARK, Vector3(0, 0, side * -8)))
		parts.append(K.ball(0.2, Vector3(side * 1.0, 1.9, 0), P.ASC_GLOW, Vector3.ONE, 8, 4))
		parts.append(K.box(Vector3(0.5, 0.12, 0.8), Vector3(side * 1.15, 0.06, 0), P.ASC_SHELL))
	return parts


## Ascendant colossus: a wide dome on four legs with a ring of light and a
## large disc cannon in front.
static func colossus() -> Array:
	var parts := [
		K.ball(2.4, Vector3(0, 5.6, 0), P.ASC_SHELL, Vector3(1.0, 0.55, 1.0), 14, 7),
		K.cyl(2.42, 2.42, 0.18, Vector3(0, 5.3, 0), P.ASC_GLOW, 20),
		K.ball(1.0, Vector3(0, 6.7, 0), P.ASC_DARK, Vector3(1.0, 0.45, 1.0), 12, 5),
		K.cyl(0.9, 0.9, 0.35, Vector3(0, 5.2, -2.3), P.ASC_DARK, 16, Vector3(90, 0, 0)),
		K.cyl(0.55, 0.55, 0.38, Vector3(0, 5.2, -2.35), P.ASC_GLOW, 16, Vector3(90, 0, 0)),
	]
	for k in 4:
		var a := deg_to_rad(45.0 + 90.0 * k)
		var d := Vector3(sin(a), 0, cos(a))
		parts.append(K.box(Vector3(0.4, 3.2, 0.4), d * 1.8 + Vector3(0, 3.4, 0), P.ASC_SHELL,
			Vector3(rad_to_deg(-d.z) * 0.3, 0, rad_to_deg(d.x) * 0.3)))
		parts.append(K.box(Vector3(0.36, 2.6, 0.36), d * 2.4 + Vector3(0, 1.3, 0), P.ASC_DARK))
		parts.append(K.ball(0.3, d * 2.2 + Vector3(0, 2.7, 0), P.ASC_GLOW, Vector3.ONE, 8, 4))
		parts.append(K.box(Vector3(0.8, 0.15, 0.8), d * 2.4 + Vector3(0, 0.08, 0), P.ASC_SHELL))
	return parts


## Wide flat beetle with a drill horn and digging claws.
static func tunneler() -> Array:
	var parts := [
		K.ball(1.0, Vector3(0, 0.6, 0.25), P.HIVE_CHITIN, Vector3(1.0, 0.5, 1.25), 13, 7),
		K.box(Vector3(0.06, 0.08, 2.2), Vector3(0, 1.08, 0.25), P.HIVE_DARK),
		K.ball(0.5, Vector3(0, 0.55, -0.9), P.HIVE_DARK, Vector3(1.2, 0.8, 1.0), 11, 6),
		K.cyl(0.04, 0.3, 1.0, Vector3(0, 0.7, -1.55), P.HIVE_GLOW, 6, Vector3(-80, 0, 0)),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.18, 0.12, 0.7), Vector3(side * 0.5, 0.35, -1.35), P.HIVE_CHITIN,
			Vector3(0, side * -25, 0)))
		for k in 3:
			var z := -0.4 + k * 0.5
			parts.append(K.box(Vector3(0.8, 0.1, 0.12), Vector3(side * 0.85, 0.25, z), P.HIVE_DARK,
				Vector3(0, (k - 1) * 20.0 * side, side * -30.0)))
	return parts


static func walker() -> Array:
	var parts := []
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.45, 1.5, 0.55), Vector3(side * 0.75, 0.85, 0.1), P.GUNMETAL_DARK))
		parts.append(K.box(Vector3(0.7, 0.25, 1.0), Vector3(side * 0.75, 0.12, -0.05), P.GUNMETAL))
		parts.append(K.box(Vector3(0.55, 0.5, 0.65), Vector3(side * 0.8, 1.6, 0.1), P.HAZARD))
	parts.append_array([
		K.box(Vector3(2.0, 1.1, 2.2), Vector3(0, 2.25, 0.1), P.OLIVE),
		K.box(Vector3(1.4, 0.5, 0.4), Vector3(0, 2.4, -1.05), P.GLASS),
		K.box(Vector3(0.45, 0.12, 2.0), Vector3(0, 2.86, 0.1), P.ACCENT),
		K.box(Vector3(0.6, 0.6, 0.9), Vector3(1.25, 2.3, 0.2), P.GUNMETAL),
		K.cyl(0.14, 0.14, 1.8, Vector3(1.25, 2.3, -1.0), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)),
		K.cyl(0.2, 0.2, 0.3, Vector3(1.25, 2.3, -1.85), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)),
		K.box(Vector3(0.5, 0.5, 0.6), Vector3(-1.2, 2.3, 0.5), P.AMMO),
	])
	return parts


static func crew() -> Array:
	return [
		K.box(Vector3(0.18, 0.8, 0.2), Vector3(0.12, 0.4, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.18, 0.8, 0.2), Vector3(-0.12, 0.4, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.5, 0.6, 0.3), Vector3(0, 1.1, 0), P.SUIT),
		K.box(Vector3(0.4, 0.5, 0.22), Vector3(0, 1.15, 0.24), P.GUNMETAL),
		K.ball(0.17, Vector3(0, 1.58, 0), P.HELMET, Vector3.ONE, 8, 5),
		K.box(Vector3(0.24, 0.1, 0.06), Vector3(0, 1.6, -0.16), P.GLASS),
		K.box(Vector3(0.08, 0.08, 0.06), Vector3(0, 1.74, -0.12), P.LAMP),
	]


## Fast two-legged runner with a sensor mast; no weapon.
static func scout() -> Array:
	var parts := []
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.2, 1.0, 0.25), Vector3(side * 0.3, 0.5, 0), P.GUNMETAL_DARK))
	parts.append_array([
		K.box(Vector3(0.8, 0.45, 1.1), Vector3(0, 1.2, 0), P.OLIVE),
		K.box(Vector3(0.5, 0.2, 0.3), Vector3(0, 1.3, -0.6), P.GLASS),
		K.cyl(0.04, 0.04, 1.0, Vector3(0.2, 1.9, 0.3), P.GUNMETAL_DARK, 4),
		K.box(Vector3(0.3, 0.08, 0.08), Vector3(0.2, 2.4, 0.3), P.ACCENT),
	])
	return parts


## Squat tracked unit with a wide scattergun.
static func anti_swarm() -> Array:
	var parts := []
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.45, 0.55, 2.0), Vector3(side * 0.7, 0.28, 0), P.GUNMETAL_DARK))
	parts.append_array([
		K.box(Vector3(1.3, 0.6, 1.7), Vector3(0, 0.8, 0.05), P.OLIVE),
		K.box(Vector3(1.4, 0.12, 1.8), Vector3(0, 0.55, 0.05), P.HAZARD),
		K.box(Vector3(0.9, 0.45, 0.9), Vector3(0, 1.35, 0.1), P.GUNMETAL),
		K.box(Vector3(0.9, 0.25, 0.9), Vector3(0, 1.35, -0.7), P.GUNMETAL_DARK),
		K.box(Vector3(1.0, 0.3, 0.12), Vector3(0, 1.35, -1.2), P.ACCENT),
		K.box(Vector3(0.4, 0.35, 0.4), Vector3(-0.55, 1.15, 0.6), P.AMMO),
	])
	return parts


## Four-legged heavy walker with a long lance cannon.
static func heavy_walker() -> Array:
	var parts := []
	for sx in [-1.0, 1.0]:
		for sz in [-1.0, 1.0]:
			parts.append(K.box(Vector3(0.55, 2.2, 0.6), Vector3(sx * 1.5, 1.1, sz * 1.2), P.GUNMETAL_DARK))
			parts.append(K.box(Vector3(0.8, 0.3, 0.9), Vector3(sx * 1.5, 0.15, sz * 1.2), P.GUNMETAL))
	parts.append_array([
		K.box(Vector3(3.2, 1.4, 3.4), Vector3(0, 2.8, 0), P.OLIVE),
		K.box(Vector3(3.3, 0.25, 3.5), Vector3(0, 2.1, 0), P.HAZARD),
		K.box(Vector3(1.6, 0.6, 0.4), Vector3(0, 3.0, -1.75), P.GLASS),
		K.box(Vector3(1.2, 1.0, 1.6), Vector3(0, 3.9, 0.3), P.GUNMETAL),
		K.cyl(0.22, 0.22, 3.6, Vector3(0, 3.9, -2.2), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.32, 0.32, 0.5, Vector3(0, 3.9, -3.9), P.ACCENT, 8, Vector3(90, 0, 0)),
		K.box(Vector3(0.8, 0.7, 1.0), Vector3(-1.2, 3.8, 1.0), P.AMMO),
		K.box(Vector3(0.6, 0.14, 2.4), Vector3(0, 3.55, 0.2), P.ACCENT),
	])
	return parts


# --- Production and base -------------------------------------------------

static func core() -> Array:
	var parts := [
		K.cyl(6.5, 7.0, 1.4, Vector3(0, 0.7, 0), P.GUNMETAL, 6),
		K.cyl(4.8, 5.2, 3.2, Vector3(0, 3.0, 0), P.OLIVE, 6),
		K.cyl(4.95, 4.95, 0.35, Vector3(0, 3.9, 0), P.ACCENT, 6),
		K.cyl(5.25, 5.25, 0.3, Vector3(0, 1.6, 0), P.HAZARD, 6),
		K.ball(3.4, Vector3(0, 4.6, 0), P.GUNMETAL, Vector3(1, 0.55, 1), 6, 4),
		K.cyl(0.15, 0.25, 6.0, Vector3(1.6, 8.0, 0.5), P.GUNMETAL_DARK, 5),
		K.box(Vector3(1.8, 0.3, 0.3), Vector3(1.6, 10.6, 0.5), P.GUNMETAL_DARK),
		K.box(Vector3(2.4, 2.2, 1.2), Vector3(0, 2.7, -5.0), P.GUNMETAL_DARK),
		K.box(Vector3(1.8, 0.5, 1.4), Vector3(-3.5, 5.0, 1.5), P.GUNMETAL),
	]
	# Detail for close zoom; none of it changes the silhouette.
	for k in 6:
		var a := deg_to_rad(k * 60.0)
		var out := Vector3(sin(a), 0, cos(a))
		# Buttresses between the base and the body.
		parts.append(K.box(Vector3(0.9, 1.6, 1.6), out * 5.3 + Vector3(0, 1.9, 0), P.GUNMETAL_DARK,
			Vector3(0, rad_to_deg(a), 0)))
		# Vent grilles on the body faces.
		var face := deg_to_rad(30.0 + k * 60.0)
		var fo := Vector3(sin(face), 0, cos(face))
		parts.append(K.box(Vector3(1.6, 0.7, 0.12), fo * 4.42 + Vector3(0, 2.6, 0), P.GUNMETAL_DARK,
			Vector3(0, rad_to_deg(face), 0)))
		for r in 3:
			parts.append(K.box(Vector3(1.4, 0.06, 0.08), fo * 4.5 + Vector3(0, 2.4 + r * 0.2, 0),
				P.GUNMETAL, Vector3(0, rad_to_deg(face), 0)))
	# Hatch on the dome, a lamp on the mast, and coolant pipes down the side.
	parts.append(K.cyl(0.8, 0.9, 0.25, Vector3(-1.2, 6.25, -1.0), P.GUNMETAL_DARK, 12))
	parts.append(K.ball(0.18, Vector3(1.6, 11.0, 0.5), P.LAMP))
	for side in [-1.0, 1.0]:
		parts.append(K.cyl(0.18, 0.18, 3.0, Vector3(side * 1.6, 2.9, -4.75), P.GUNMETAL, 10))
	return parts


static func drill_large() -> Array:
	var parts := [
		K.box(Vector3(6, 1.0, 6), Vector3(0, 0.5, 0), P.GUNMETAL),
		K.box(Vector3(2.4, 1.8, 2.4), Vector3(2.8, 1.9, 2.8), P.ORE),
		K.box(Vector3(2.6, 0.3, 2.6), Vector3(2.8, 0.95, 2.8), P.HAZARD),
		K.cyl(0.5, 0.2, 3.0, Vector3(0, 1.5, 0), P.GUNMETAL_DARK, 6),
		K.box(Vector3(1.6, 1.0, 1.6), Vector3(0, 9.0, 0), P.OLIVE),
		K.box(Vector3(0.3, 0.3, 1.7), Vector3(0, 9.6, 0), P.ACCENT),
	]
	# Derrick: four legs leaning in to the head.
	for sx in [-1.0, 1.0]:
		for sz in [-1.0, 1.0]:
			parts.append(K.box(Vector3(0.3, 8.6, 0.3), Vector3(sx * 1.35, 5.0, sz * 1.35),
				P.OLIVE_DARK, Vector3(sz * -10.0, 0, sx * 10.0)))
	for y in [3.0, 5.5]:
		parts.append(K.box(Vector3(3.2 - y * 0.25, 0.2, 0.2), Vector3(0, y, -1.5 + y * 0.12), P.HAZARD))
	return parts


static func munitions_plant() -> Array:
	return [
		K.box(Vector3(8, 4, 5.5), Vector3(0, 2, 0), P.GUNMETAL),
		K.box(Vector3(8.2, 0.4, 5.7), Vector3(0, 4.1, 0), P.OLIVE_DARK),
		K.cyl(0.7, 0.8, 6.0, Vector3(-2.5, 7.0, 1.0), P.GUNMETAL_DARK, 8),
		K.cyl(0.7, 0.8, 6.0, Vector3(-0.6, 7.0, 1.0), P.GUNMETAL_DARK, 8),
		K.cyl(0.82, 0.82, 0.5, Vector3(-2.5, 9.6, 1.0), P.HAZARD, 8),
		K.cyl(0.82, 0.82, 0.5, Vector3(-0.6, 9.6, 1.0), P.HAZARD, 8),
		K.box(Vector3(2.4, 1.2, 0.4), Vector3(2.2, 4.6, -1.5), P.ACCENT),
		K.box(Vector3(1.4, 1.0, 1.4), Vector3(4.6, 0.5, -1.8), P.AMMO),
		K.box(Vector3(1.4, 1.0, 1.4), Vector3(4.6, 1.5, -1.8), P.AMMO),
		K.box(Vector3(1.4, 1.0, 1.4), Vector3(4.6, 0.5, -0.2), P.AMMO),
	]


static func factory_small() -> Array:
	var parts := [
		K.box(Vector3(7, 3.6, 7), Vector3(0, 1.8, 0), P.OLIVE),
		K.box(Vector3(3.2, 2.8, 0.3), Vector3(0, 1.4, -3.55), P.GUNMETAL_DARK),
		K.box(Vector3(3.4, 0.3, 0.35), Vector3(0, 2.95, -3.6), P.HAZARD),
		K.box(Vector3(7.2, 0.3, 7.2), Vector3(0, 3.75, 0), P.GUNMETAL),
		K.box(Vector3(7.6, 0.5, 0.5), Vector3(0, 6.6, 0), P.ACCENT),
		K.box(Vector3(0.6, 0.9, 0.9), Vector3(1.2, 6.0, 0), P.HAZARD),
	]
	# Gantry crane: the factory's roof feature.
	for sx in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.4, 3.0, 0.4), Vector3(sx * 3.4, 5.2, 0), P.GUNMETAL_DARK))
	return parts


## Medium robotics factory: wider hall with two gantry cranes.
static func factory_medium() -> Array:
	var parts := [
		K.box(Vector3(10, 4.6, 10), Vector3(0, 2.3, 0), P.OLIVE),
		K.box(Vector3(5.0, 3.8, 0.3), Vector3(0, 1.9, -5.05), P.GUNMETAL_DARK),
		K.box(Vector3(5.2, 0.35, 0.35), Vector3(0, 3.95, -5.1), P.HAZARD),
		K.box(Vector3(10.2, 0.35, 10.2), Vector3(0, 4.75, 0), P.GUNMETAL),
	]
	for z in [-2.0, 2.0]:
		parts.append(K.box(Vector3(10.6, 0.5, 0.5), Vector3(0, 7.8, z), P.ACCENT))
		for sx in [-1.0, 1.0]:
			parts.append(K.box(Vector3(0.45, 3.0, 0.45), Vector3(sx * 4.9, 6.4, z), P.GUNMETAL_DARK))
	parts.append(K.box(Vector3(0.7, 1.0, 1.0), Vector3(-1.5, 7.1, 2.0), P.HAZARD))
	return parts


## Large robotics factory: tall hall, gantry and a crystal-fed smelter stack.
static func factory_large() -> Array:
	var parts := [
		K.box(Vector3(12, 6.0, 12), Vector3(0, 3.0, 0), P.OLIVE_DARK),
		K.box(Vector3(6.5, 5.0, 0.3), Vector3(0, 2.5, -6.05), P.GUNMETAL_DARK),
		K.box(Vector3(6.7, 0.4, 0.4), Vector3(0, 5.2, -6.1), P.HAZARD),
		K.box(Vector3(12.2, 0.4, 12.2), Vector3(0, 6.2, 0), P.GUNMETAL),
		K.box(Vector3(12.6, 0.6, 0.6), Vector3(0, 10.0, -1.0), P.ACCENT),
		K.cyl(1.0, 1.2, 6.0, Vector3(3.6, 9.0, 3.6), P.GUNMETAL_DARK, 8),
		K.cyl(1.1, 1.1, 0.5, Vector3(3.6, 12.2, 3.6), P.CRYSTAL, 8),
	]
	for sx in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.55, 3.6, 0.55), Vector3(sx * 5.9, 8.2, -1.0), P.GUNMETAL_DARK))
	return parts


static func conveyor() -> Array:
	var parts := [
		K.box(Vector3(1.2, 0.35, 4.0), Vector3(0, 0.25, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.12, 0.2, 4.0), Vector3(0.62, 0.5, 0), P.HAZARD),
		K.box(Vector3(0.12, 0.2, 4.0), Vector3(-0.62, 0.5, 0), P.HAZARD),
	]
	for k in 3:
		parts.append(K.box(Vector3(0.5, 0.35, 0.5), Vector3(0, 0.6, -1.3 + k * 1.3), P.AMMO))
	return parts


## One meter of conveyor along +X, scaled to length by the structure layer:
## the ammunition line on the +Z side, the resource line on the other, and a
## divider between them.
static func belt() -> Array:
	return [
		K.box(Vector3(1.0, 0.3, 1.2), Vector3(0, 0.15, 0), P.GUNMETAL_DARK),
		K.box(Vector3(1.0, 0.03, 0.12), Vector3(0, 0.31, 0.46), P.AMMO),
		K.box(Vector3(1.0, 0.03, 0.12), Vector3(0, 0.31, -0.46), P.ORE),
		K.box(Vector3(1.0, 0.1, 0.06), Vector3(0, 0.34, 0), P.GUNMETAL),
		K.box(Vector3(1.0, 0.16, 0.1), Vector3(0, 0.36, 0.58), P.HAZARD),
		K.box(Vector3(1.0, 0.16, 0.1), Vector3(0, 0.36, -0.58), P.HAZARD),
	]


## Conveyor scaffold, 1 m tall (scaled to the deck's clearance), across X:
## two legs on pads, a cap beam under the deck and crossed braces.
static func trestle() -> Array:
	var parts := [
		K.box(Vector3(0.18, 0.08, 1.5), Vector3(0, 0.96, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.05, 1.25, 0.05), Vector3(0, 0.5, 0), P.HAZARD, Vector3(53, 0, 0)),
		K.box(Vector3(0.05, 1.25, 0.05), Vector3(0, 0.5, 0), P.HAZARD, Vector3(-53, 0, 0)),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(0.12, 1.0, 0.12), Vector3(0, 0.5, side * 0.62), P.GUNMETAL))
		parts.append(K.box(Vector3(0.35, 0.06, 0.35), Vector3(0, 0.03, side * 0.62), P.CONCRETE))
	return parts


## The conveyor bed of a turret, by its size ("" for anything else).
static func turret_bed_of(kind: String) -> String:
	var rate := Battle.turret_line_rate(kind)
	if rate <= 0.0:
		return ""
	return {4: "turret_bed_s", 6: "turret_bed_m"}.get(Battle.ports(kind), "turret_bed_l")


## A square ring of conveyor around a turret's base, `side` meters across
## and `width` wide: the ammunition line outside, the resource line inside.
static func turret_bed(side: float, width: float) -> Array:
	var parts := []
	var mid := (side - width) * 0.5
	for k in 4:
		var turn := Vector3(0, k * 90.0, 0)
		var out := Vector3(0, 0, 1).rotated(Vector3.UP, k * PI / 2.0)
		parts.append(K.box(Vector3(side, 0.3, width), out * mid + Vector3(0, 0.15, 0), P.GUNMETAL_DARK, turn))
		parts.append(K.box(Vector3(side - width * 0.5, 0.05, width * 0.22), out * (mid + width * 0.25) + Vector3(0, 0.32, 0), P.AMMO, turn))
		parts.append(K.box(Vector3(side - width * 1.5, 0.05, width * 0.22), out * (mid - width * 0.25) + Vector3(0, 0.32, 0), P.ORE, turn))
	return parts


## A faster belt: the plain belt with a chevron stripe in the middle.
static func belt_fast() -> Array:
	var parts := belt()
	parts.append(K.box(Vector3(0.35, 0.05, 0.5), Vector3(0, 0.33, 0), P.ACCENT, Vector3(0, 35, 0)))
	return parts


## One upgrade level, shown on a gun or hub base.
static func level_pip() -> Array:
	return [K.box(Vector3(0.4, 0.25, 0.25), Vector3(0, 0.12, 0), P.HAZARD)]


## Electrified wire on top of one 8 m wall piece, along X.
static func electric() -> Array:
	var parts := [K.box(Vector3(8, 0.08, 0.08), Vector3(0, 1.2, 0.2), P.CRYSTAL)]
	for k in 4:
		parts.append(K.cyl(0.08, 0.1, 1.2, Vector3(-3.0 + k * 2.0, 0.6, 0.2), P.GUNMETAL_DARK, 5))
		parts.append(K.ball(0.14, Vector3(-3.0 + k * 2.0, 1.2, 0.2), P.CRYSTAL, Vector3.ONE, 6, 3))
	return parts


## One meter of concertina wire along X: crossed loops.
static func wire() -> Array:
	var parts := []
	for k in 2:
		var x := -0.25 + k * 0.5
		parts.append(K.box(Vector3(0.04, 1.0, 0.04), Vector3(x, 0.5, 0), P.GUNMETAL, Vector3(0, 0, 35)))
		parts.append(K.box(Vector3(0.04, 1.0, 0.04), Vector3(x, 0.5, 0), P.GUNMETAL, Vector3(0, 0, -35)))
		parts.append(K.box(Vector3(0.04, 0.04, 0.9), Vector3(x, 0.8, 0), P.CONCRETE, Vector3(30, 0, 0)))
	return parts


## Steel hedgehog obstacle: three crossed beams.
static func hedgehog() -> Array:
	return [
		K.box(Vector3(1.8, 0.16, 0.16), Vector3(0, 0.6, 0), P.GUNMETAL_DARK, Vector3(0, 0, 35)),
		K.box(Vector3(1.8, 0.16, 0.16), Vector3(0, 0.6, 0), P.GUNMETAL_DARK, Vector3(0, 90, -35)),
		K.box(Vector3(0.16, 1.4, 0.16), Vector3(0, 0.6, 0), P.GUNMETAL_DARK, Vector3(35, 45, 0)),
	]


## Directional mine on stakes, facing -Z.
static func claymore() -> Array:
	return [
		K.box(Vector3(0.5, 0.3, 0.1), Vector3(0, 0.35, 0), P.OLIVE_DARK, Vector3(-10, 0, 0)),
		K.box(Vector3(0.04, 0.3, 0.04), Vector3(0.18, 0.12, 0.05), P.GUNMETAL_DARK),
		K.box(Vector3(0.04, 0.3, 0.04), Vector3(-0.18, 0.12, 0.05), P.GUNMETAL_DARK),
		K.box(Vector3(0.12, 0.04, 0.04), Vector3(0, 0.52, 0), P.HAZARD),
	]


## Bouncing mine: a buried canister with prongs.
static func betty() -> Array:
	return [
		K.cyl(0.22, 0.25, 0.12, Vector3(0, 0.06, 0), P.OLIVE_DARK, 8),
		K.cyl(0.03, 0.03, 0.2, Vector3(0.06, 0.2, 0), P.HAZARD, 4),
		K.cyl(0.03, 0.03, 0.2, Vector3(-0.06, 0.2, 0), P.HAZARD, 4),
	]


## A crate on a belt; tinted per item by instance color.
static func item() -> Array:
	return [K.box(Vector3(0.42, 0.32, 0.42), Vector3(0, 0.0, 0), Color.WHITE)]


static func hub() -> Array:
	var parts := [
		K.box(Vector3(3.8, 0.8, 3.8), Vector3(0, 0.4, 0), P.GUNMETAL),
		K.cyl(1.3, 1.5, 1.4, Vector3(0, 1.5, 0), P.OLIVE, 8),
		K.cyl(1.4, 1.4, 0.2, Vector3(0, 2.3, 0), P.ACCENT, 8),
	]
	for k in 4:
		var a := k * PI / 2.0
		parts.append(K.box(Vector3(0.9, 0.5, 0.9), Vector3(cos(a) * 1.7, 0.9, sin(a) * 1.7), P.HAZARD))
	return parts


## Supply depot: a pad with stacked ore bins and ammunition crates under
## a crane arm.
static func depot() -> Array:
	var parts := [
		K.box(Vector3(5.6, 0.6, 5.6), Vector3(0, 0.3, 0), P.GUNMETAL),
		K.box(Vector3(5.8, 0.2, 5.8), Vector3(0, 0.7, 0), P.HAZARD),
		K.box(Vector3(2.2, 1.6, 2.0), Vector3(-1.4, 1.6, -1.3), P.ORE),
		K.box(Vector3(2.2, 1.0, 2.0), Vector3(-1.4, 1.1, 1.2), P.ORE),
		K.cyl(0.25, 0.3, 4.6, Vector3(2.1, 3.1, 2.1), P.GUNMETAL_DARK, 6),
		K.box(Vector3(0.35, 0.35, 3.6), Vector3(2.1, 5.3, 0.4), P.ACCENT),
	]
	for k in 3:
		for j in 2:
			parts.append(K.box(Vector3(1.0, 0.8, 1.0), Vector3(1.0 + j * 1.1, 1.2 + k * 0.82, -1.4), P.AMMO))
	return parts


## Seismic sensor: a squat housing on three splayed legs, a probe driven
## into the ground, a needle drum on top and an amber lamp.
static func seismic_sensor() -> Array:
	var parts := [
		K.cyl(0.18, 0.1, 1.6, Vector3(0, 0.3, 0), P.GUNMETAL_DARK, 8),
		K.box(Vector3(2.0, 0.9, 2.0), Vector3(0, 1.15, 0), P.OLIVE),
		K.box(Vector3(2.1, 0.12, 2.1), Vector3(0, 1.65, 0), P.HAZARD),
		K.cyl(0.42, 0.42, 1.2, Vector3(0, 2.15, 0.1), P.GUNMETAL, 10, Vector3(0, 0, 90)),
		K.box(Vector3(0.05, 0.55, 0.05), Vector3(0.2, 2.6, -0.35), P.GUNMETAL_DARK, Vector3(0, 0, -25)),
		K.box(Vector3(0.9, 0.06, 0.5), Vector3(0, 2.15, -0.55), P.HELMET),
		K.ball(0.16, Vector3(-0.7, 1.95, -0.7), P.AMMO, Vector3.ONE, 8, 5),
	]
	for k in 3:
		var a := TAU * k / 3.0 + PI / 6.0
		var d := Vector3(cos(a), 0, sin(a))
		parts.append(K.box(Vector3(0.16, 1.5, 0.16), d * 1.2 + Vector3(0, 0.6, 0), P.GUNMETAL_DARK,
			Vector3(rad_to_deg(d.z) * 0.5, 0, -rad_to_deg(d.x) * 0.5)))
		parts.append(K.box(Vector3(0.45, 0.1, 0.45), d * 1.55 + Vector3(0, 0.05, 0), P.GUNMETAL))
	return parts


## Nuclear reactor: a containment dome beside a flared cooling tower, with a
## turbine hall across the front.
static func reactor() -> Array:
	var parts := [
		K.box(Vector3(7.6, 0.6, 7.6), Vector3(0, 0.3, 0), P.CONCRETE),
		K.cyl(1.9, 1.9, 2.4, Vector3(-1.6, 1.8, 1.4), P.CONCRETE, 20),
		K.ball(1.9, Vector3(-1.6, 3.0, 1.4), P.CONCRETE, Vector3.ONE, 20, 10),
		K.cyl(1.93, 1.93, 0.25, Vector3(-1.6, 2.6, 1.4), P.ACCENT, 20),
		K.cyl(1.1, 1.7, 3.2, Vector3(2.0, 2.2, 1.6), P.CONCRETE, 20),
		K.cyl(1.4, 1.1, 1.8, Vector3(2.0, 4.7, 1.6), P.CONCRETE, 20),
		K.cyl(1.15, 1.15, 0.05, Vector3(2.0, 5.62, 1.6), P.GUNMETAL_DARK, 20),
		K.cyl(1.42, 1.42, 0.2, Vector3(2.0, 5.4, 1.6), P.HAZARD, 20),
		K.box(Vector3(6.4, 1.8, 2.2), Vector3(0, 1.5, -2.2), P.OLIVE),
		K.box(Vector3(6.5, 0.2, 2.3), Vector3(0, 2.0, -2.2), P.HAZARD),
		K.box(Vector3(5.6, 0.4, 1.2), Vector3(0, 2.6, -2.2), P.GUNMETAL),
		K.ball(0.16, Vector3(-1.6, 5.0, 1.4), P.LAMP),
	]
	for k in 4:
		parts.append(K.box(Vector3(0.7, 0.5, 0.08), Vector3(-2.1 + k * 1.4, 1.35, -3.33), P.ACCENT))
	return parts


## Solar array: two tilted rows of blue panels on posts.
static func solar_array() -> Array:
	var cell := Color(0.10, 0.20, 0.48)
	var parts := [K.box(Vector3(5.6, 0.25, 5.6), Vector3(0, 0.12, 0), P.GUNMETAL_DARK)]
	for row in 2:
		var z := -1.35 + row * 2.7
		for sx in [-1.0, 1.0]:
			parts.append(K.cyl(0.12, 0.14, 1.5, Vector3(sx * 1.8, 0.9, z), P.GUNMETAL, 8))
		var tilt := Vector3(28, 0, 0)
		var b := Basis.from_euler(tilt * (PI / 180.0))
		var c := Vector3(0, 1.75, z)
		parts.append(K.box(Vector3(5.5, 0.14, 2.5), c, P.GUNMETAL, tilt))
		for i in 4:
			for j in 2:
				var off := Vector3(-2.02 + i * 1.35, 0.1, -0.6 + j * 1.2)
				parts.append(K.box(Vector3(1.25, 0.08, 1.1), c + b * off, cell, tilt))
	parts.append(K.box(Vector3(0.7, 0.7, 0.5), Vector3(2.2, 0.6, 0), P.ACCENT))
	return parts


## Hub of the wind turbine's blades, in the model's space.
const ROTOR_AT := Vector3(0, 10.0, -1.35)


## Wind turbine without its blades (they turn: see `wind_rotor`).
static func wind_turbine() -> Array:
	return [
		K.box(Vector3(3.4, 0.6, 3.4), Vector3(0, 0.3, 0), P.CONCRETE),
		K.cyl(0.28, 0.6, 9.6, Vector3(0, 5.2, 0), P.HELMET, 14),
		K.cyl(0.62, 0.62, 0.3, Vector3(0, 1.0, 0), P.HAZARD, 14),
		K.box(Vector3(0.9, 0.9, 2.2), Vector3(0, 10.0, 0), P.OLIVE),
		K.box(Vector3(0.8, 0.9, 0.7), Vector3(1.1, 1.0, 0.9), P.GUNMETAL),
		K.ball(0.12, Vector3(0, 10.55, 0.7), P.LAMP),
	]


static func wind_rotor() -> Array:
	var parts := [K.cyl(0.18, 0.38, 0.6, Vector3(0, 0, -0.1), P.GUNMETAL, 12, Vector3(-90, 0, 0))]
	for k in 3:
		var a := 120.0 * k
		var d := Vector3(-sin(deg_to_rad(a)), cos(deg_to_rad(a)), 0)
		parts.append(K.box(Vector3(0.42, 3.8, 0.1), d * 2.1, P.HELMET, Vector3(0, 0, a)))
		parts.append(K.box(Vector3(0.44, 0.35, 0.11), d * 3.7, P.HAZARD, Vector3(0, 0, a)))
	return parts


static func _moved(parts: Array, by: Vector3) -> Array:
	for p: Dictionary in parts:
		p.xform = (p.xform as Transform3D).translated(by)
	return parts


static func drill_small() -> Array:
	var parts := [
		K.box(Vector3(3.6, 0.8, 3.6), Vector3(0, 0.4, 0), P.GUNMETAL),
		K.cyl(0.35, 0.15, 2.0, Vector3(0, 1.2, 0), P.GUNMETAL_DARK, 6),
		K.box(Vector3(1.0, 0.7, 1.0), Vector3(0, 5.2, 0), P.OLIVE),
		K.box(Vector3(1.4, 1.0, 1.4), Vector3(1.2, 1.3, 1.2), P.ORE),
	]
	for sx in [-1.0, 1.0]:
		for sz in [-1.0, 1.0]:
			parts.append(K.box(Vector3(0.22, 5.0, 0.22), Vector3(sx * 0.8, 3.0, sz * 0.8),
				P.OLIVE_DARK, Vector3(sz * -9.0, 0, sx * 9.0)))
	return parts


static func crystal_drill() -> Array:
	var parts := [
		K.box(Vector3(5.6, 1.0, 5.6), Vector3(0, 0.5, 0), P.GUNMETAL),
		K.cyl(1.6, 2.0, 2.4, Vector3(0, 2.2, 0), P.OLIVE, 6),
		K.cyl(0.0, 1.2, 3.2, Vector3(0, 5.0, 0), P.CRYSTAL, 6),
		K.cyl(1.7, 1.7, 0.3, Vector3(0, 3.5, 0), P.ACCENT, 6),
	]
	for k in 3:
		var a := k * TAU / 3.0
		parts.append(K.box(Vector3(0.4, 2.6, 0.4), Vector3(cos(a) * 2.2, 2.0, sin(a) * 2.2), P.HAZARD))
	return parts


static func builder_bot() -> Array:
	return [
		K.box(Vector3(0.7, 0.35, 0.9), Vector3(0, 0.35, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.6, 0.45, 0.6), Vector3(0, 0.75, 0.05), P.HAZARD),
		K.box(Vector3(0.1, 0.1, 0.7), Vector3(0.22, 1.0, -0.35), P.GUNMETAL, Vector3(-30, 0, 0)),
		K.box(Vector3(0.1, 0.1, 0.7), Vector3(-0.22, 1.0, -0.35), P.GUNMETAL, Vector3(-30, 0, 0)),
		K.box(Vector3(0.2, 0.1, 0.08), Vector3(0, 0.9, -0.27), P.LAMP),
	]


# --- Walls and defenses --------------------------------------------------

## One 8 m wall segment along X, with crenellations and a socket on top.
static func wall() -> Array:
	var parts := [
		K.box(Vector3(8, 3.6, 1.8), Vector3(0, 1.8, 0), P.CONCRETE),
		K.box(Vector3(8.1, 0.35, 1.9), Vector3(0, 0.9, 0), P.HAZARD),
		K.cyl(0.6, 0.6, 0.1, Vector3(0, 3.65, 0), P.GUNMETAL_DARK, 8),
	]
	for k in 4:
		parts.append(K.box(Vector3(1.2, 0.9, 0.5), Vector3(-3.3 + k * 2.2, 4.05, -0.65), P.CONCRETE))
	return parts


## Tower under a gun on a wall, 4 m square at scale 1 (scaled to the
## gun's footprint): wall concrete, the wall's hazard band, a slightly
## wider cap and a parapet with corner merlons round the gun.
static func bastion() -> Array:
	var parts := [
		K.box(Vector3(4.0, 3.6, 4.0), Vector3(0, 1.8, 0), P.CONCRETE),
		K.box(Vector3(4.1, 0.35, 4.1), Vector3(0, 0.9, 0), P.HAZARD),
		K.box(Vector3(4.3, 0.2, 4.3), Vector3(0, 3.5, 0), P.CONCRETE.darkened(0.1)),
	]
	for sx in [-1.0, 1.0]:
		for sz in [-1.0, 1.0]:
			parts.append(K.box(Vector3(0.9, 0.7, 0.9), Vector3(sx * 1.7, 3.95, sz * 1.7), P.CONCRETE))
	return parts


## Trench piece, 8 m along X and 2 m across: a dark dug floor with
## duckboards, plank revetments and sandbag parapets on both edges.
static func trench() -> Array:
	var earth := Color(0.22, 0.18, 0.14)
	var plank := Color(0.45, 0.34, 0.22)
	var sand := Color(0.66, 0.58, 0.42)
	var parts := [
		K.box(Vector3(8.0, 0.04, 1.7), Vector3(0, 0.02, 0), earth),
		K.box(Vector3(8.0, 0.05, 0.5), Vector3(0, 0.06, 0), plank),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.box(Vector3(8.0, 0.35, 0.08), Vector3(0, 0.18, side * 0.86), plank, Vector3(side * 12.0, 0, 0)))
		for k in 7:
			var x := -3.45 + k * 1.15
			parts.append(K.box(Vector3(1.05, 0.3, 0.45), Vector3(x, 0.15, side * 1.15), sand))
			if k % 2 == 0:
				parts.append(K.box(Vector3(1.0, 0.26, 0.42), Vector3(x + 0.55, 0.42, side * 1.15), sand))
	# Slats across the duckboard.
	for k in 8:
		parts.append(K.box(Vector3(0.12, 0.07, 0.55), Vector3(-3.5 + k * 1.0, 0.09, 0), earth.lightened(0.15)))
	return parts


## Buried mine of a mine field: a flat disc with a hazard pressure plate.
static func field_mine() -> Array:
	return [
		K.cyl(0.38, 0.42, 0.07, Vector3(0, 0.035, 0), P.OLIVE_DARK, 10),
		K.cyl(0.16, 0.16, 0.05, Vector3(0, 0.09, 0), P.HAZARD, 8),
	]


## Icon of a mine field: posts, tape and a few mines.
static func mine_field(mine := "field_mine") -> Array:
	var parts := []
	for c in [Vector3(-1.6, 0, -1.6), Vector3(1.6, 0, -1.6), Vector3(1.6, 0, 1.6), Vector3(-1.6, 0, 1.6)]:
		for p in field_post():
			var q: Dictionary = p.duplicate()
			q.xform = Transform3D(q.xform.basis, q.xform.origin + c)
			parts.append(q)
	for x in [-1.6, 1.6]:
		parts.append(K.box(Vector3(0.02, 0.06, 3.2), Vector3(x, 0.75, 0), P.HAZARD))
	for z in [-1.6, 1.6]:
		parts.append(K.box(Vector3(3.2, 0.06, 0.02), Vector3(0, 0.75, z), P.HAZARD))
	for c in [Vector3(-0.7, 0, -0.6), Vector3(0.7, 0, -0.6), Vector3(0, 0, 0.7)]:
		for p in parts_of(mine):
			var q: Dictionary = p.duplicate()
			q.xform = Transform3D(q.xform.basis, q.xform.origin + c)
			parts.append(q)
	return parts


## Laser mine: a flat housing with a crystal lens facing up.
static func field_mine_laser() -> Array:
	return [
		K.cyl(0.36, 0.42, 0.1, Vector3(0, 0.05, 0), P.GUNMETAL_DARK, 10),
		K.cyl(0.2, 0.22, 0.08, Vector3(0, 0.13, 0), P.GUNMETAL, 8),
		K.ball(0.13, Vector3(0, 0.18, 0), P.CRYSTAL, Vector3(1, 0.6, 1), 8, 4),
	]


## Electric mine: a squat drum with a coil and a short spike.
static func field_mine_arc() -> Array:
	return [
		K.cyl(0.34, 0.38, 0.16, Vector3(0, 0.08, 0), P.GUNMETAL_DARK, 10),
		K.cyl(0.24, 0.24, 0.06, Vector3(0, 0.2, 0), P.ORE, 10),
		K.cyl(0.03, 0.05, 0.3, Vector3(0, 0.36, 0), P.GUNMETAL, 6),
	]


## Border post of a mine field.
static func field_post() -> Array:
	return [
		K.box(Vector3(0.12, 1.1, 0.12), Vector3(0, 0.55, 0), P.GUNMETAL_DARK),
		K.box(Vector3(0.45, 0.32, 0.04), Vector3(0, 0.95, 0), Color(0.85, 0.18, 0.14)),
	]


## Warning tape between two posts, 1 m along X (scaled to length).
static func field_tape() -> Array:
	return [K.box(Vector3(1.0, 0.06, 0.02), Vector3(0, 0.75, 0), P.HAZARD)]


static func autocannon() -> Array:
	return [
		K.cyl(1.3, 1.5, 1.0, Vector3(0, 0.5, 0), P.GUNMETAL, 8),
		K.box(Vector3(1.6, 1.0, 1.8), Vector3(0, 1.5, 0.1), P.OLIVE),
		K.box(Vector3(1.65, 0.2, 0.5), Vector3(0, 2.05, 0.6), P.ACCENT),
		K.cyl(0.22, 0.22, 2.4, Vector3(0, 1.5, -1.8), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)),
		K.cyl(0.3, 0.3, 0.4, Vector3(0, 1.5, -3.0), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)),
		K.box(Vector3(0.5, 0.6, 0.7), Vector3(0.95, 1.5, 0.3), P.AMMO),
	]


## Autocannon with its second barrel fitted.
static func autocannon_double() -> Array:
	var parts := [
		K.cyl(1.3, 1.5, 1.0, Vector3(0, 0.5, 0), P.GUNMETAL, 8),
		K.box(Vector3(2.0, 1.0, 1.8), Vector3(0, 1.5, 0.1), P.OLIVE),
		K.box(Vector3(2.05, 0.2, 0.5), Vector3(0, 2.05, 0.6), P.ACCENT),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.cyl(0.22, 0.22, 2.4, Vector3(side * 0.45, 1.5, -1.8), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)))
		parts.append(K.cyl(0.3, 0.3, 0.4, Vector3(side * 0.45, 1.5, -3.0), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)))
		parts.append(K.box(Vector3(0.45, 0.6, 0.7), Vector3(side * 1.2, 1.5, 0.3), P.AMMO))
	return parts


static func machine_gun() -> Array:
	var parts := [
		K.cyl(0.9, 1.1, 0.8, Vector3(0, 0.4, 0), P.GUNMETAL, 8),
		K.box(Vector3(1.0, 0.7, 1.1), Vector3(0, 1.15, 0.1), P.OLIVE),
		K.cyl(0.16, 0.16, 1.6, Vector3(0, 1.2, -1.2), P.GUNMETAL, 8, Vector3(90, 0, 0)),
		K.cyl(0.06, 0.06, 0.5, Vector3(0, 1.2, -2.2), P.GUNMETAL_DARK, 6, Vector3(90, 0, 0)),
		K.box(Vector3(0.35, 0.4, 0.45), Vector3(0.6, 1.1, 0.2), P.AMMO),
		# Gun shield, sight and the ammunition belt into the receiver.
		K.box(Vector3(1.3, 0.8, 0.08), Vector3(0, 1.35, -0.55), P.OLIVE_DARK, Vector3(-12, 0, 0)),
		K.box(Vector3(0.08, 0.18, 0.2), Vector3(0, 1.62, -0.2), P.GUNMETAL_DARK),
		K.box(Vector3(0.3, 0.05, 0.12), Vector3(0.4, 1.25, 0.1), P.AMMO, Vector3(0, 0, -25)),
		K.box(Vector3(0.12, 0.3, 0.12), Vector3(0, 0.95, 0.75), P.GUNMETAL_DARK),
	]
	# Cooling fins on the water jacket.
	for k in 3:
		parts.append(K.cyl(0.24, 0.24, 0.08, Vector3(0, 1.2, -0.7 - k * 0.4), P.GUNMETAL_DARK, 8,
			Vector3(90, 0, 0)))
	return parts


## Gatling gun: a cluster of six barrels round a spindle, a drum magazine.
static func gatling() -> Array:
	var parts := [
		K.cyl(1.0, 1.2, 0.8, Vector3(0, 0.4, 0), P.GUNMETAL, 8),
		K.box(Vector3(1.1, 0.8, 1.2), Vector3(0, 1.2, 0.2), P.OLIVE),
		K.cyl(0.42, 0.42, 0.3, Vector3(0, 1.25, -0.5), P.GUNMETAL_DARK, 10, Vector3(90, 0, 0)),
		K.cyl(0.42, 0.42, 0.12, Vector3(0, 1.25, -2.0), P.GUNMETAL_DARK, 10, Vector3(90, 0, 0)),
		K.cyl(0.5, 0.5, 0.5, Vector3(0.75, 1.15, 0.3), P.AMMO, 10, Vector3(0, 0, 90)),
	]
	for k in 6:
		var a := TAU * k / 6.0
		parts.append(K.cyl(0.07, 0.07, 1.9, Vector3(cos(a) * 0.26, 1.25 + sin(a) * 0.26, -1.4), P.GUNMETAL, 6,
			Vector3(90, 0, 0)))
	return parts


## Flamethrower: a nozzle on a short arm, two fuel tanks behind.
static func flamethrower() -> Array:
	var parts := [
		K.cyl(1.0, 1.2, 0.7, Vector3(0, 0.35, 0), P.GUNMETAL, 8),
		K.box(Vector3(0.9, 0.6, 1.0), Vector3(0, 1.0, -0.2), P.OLIVE),
		K.cyl(0.16, 0.2, 1.4, Vector3(0, 1.1, -1.3), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.26, 0.18, 0.35, Vector3(0, 1.1, -2.1), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.box(Vector3(0.12, 0.12, 0.2), Vector3(0, 0.92, -2.0), P.HAZARD),
	]
	for side in [-1.0, 1.0]:
		parts.append(K.cyl(0.32, 0.32, 1.3, Vector3(side * 0.42, 1.25, 0.75), Color(0.62, 0.16, 0.12), 10,
			Vector3(90, 0, 0)))
		parts.append(K.cyl(0.33, 0.33, 0.08, Vector3(side * 0.42, 1.25, 0.4), P.HAZARD, 10, Vector3(90, 0, 0)))
	return parts


## Lancer: a long lens barrel on a crystal housing.
static func lancer() -> Array:
	var parts := [
		K.cyl(1.0, 1.25, 0.8, Vector3(0, 0.4, 0), P.GUNMETAL, 8),
		K.box(Vector3(1.2, 0.9, 1.6), Vector3(0, 1.25, 0.2), P.GUNMETAL_DARK),
		K.box(Vector3(0.5, 0.5, 0.9), Vector3(0, 1.85, 0.5), P.CRYSTAL),
		K.cyl(0.2, 0.26, 2.6, Vector3(0, 1.3, -1.8), P.GUNMETAL, 8, Vector3(90, 0, 0)),
		K.cyl(0.32, 0.32, 0.25, Vector3(0, 1.3, -3.1), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.18, 0.18, 0.06, Vector3(0, 1.3, -3.24), P.CRYSTAL, 8, Vector3(90, 0, 0)),
	]
	# Focusing rings along the barrel.
	for k in 3:
		parts.append(K.cyl(0.3, 0.3, 0.08, Vector3(0, 1.3, -0.9 - k * 0.6), P.ACCENT, 8, Vector3(90, 0, 0)))
	return parts


## Arc projector: a mast with a coil column and a ball electrode.
static func arc_projector() -> Array:
	var parts := [
		K.cyl(1.0, 1.2, 0.6, Vector3(0, 0.3, 0), P.GUNMETAL, 8),
		K.box(Vector3(1.1, 0.6, 1.1), Vector3(0, 0.9, 0.1), P.GUNMETAL_DARK),
		K.cyl(0.22, 0.28, 1.8, Vector3(0, 2.1, 0), P.GUNMETAL, 8),
		K.ball(0.45, Vector3(0, 3.2, 0), P.CRYSTAL, Vector3.ONE, 10, 5),
		K.box(Vector3(0.12, 0.12, 0.9), Vector3(0, 3.0, -0.55), P.GUNMETAL_DARK),
	]
	for k in 4:
		parts.append(K.cyl(0.42, 0.42, 0.08, Vector3(0, 1.5 + k * 0.35, 0), P.ACCENT, 10))
	return parts


## Heavy cannon: a wide armored mount with a long thick barrel.
static func heavy_cannon() -> Array:
	return [
		K.cyl(1.9, 2.2, 0.9, Vector3(0, 0.45, 0), P.GUNMETAL, 10),
		K.box(Vector3(2.4, 1.4, 2.6), Vector3(0, 1.6, 0.3), P.OLIVE),
		K.box(Vector3(2.45, 0.25, 0.6), Vector3(0, 2.35, 0.9), P.ACCENT),
		K.cyl(0.36, 0.42, 4.0, Vector3(0, 1.8, -2.6), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.cyl(0.5, 0.5, 0.6, Vector3(0, 1.8, -4.7), P.GUNMETAL_DARK, 8, Vector3(90, 0, 0)),
		K.box(Vector3(0.7, 0.8, 1.0), Vector3(1.45, 1.5, 0.6), P.AMMO),
	]


static func mortar() -> Array:
	return [
		K.cyl(1.2, 1.4, 0.7, Vector3(0, 0.35, 0), P.GUNMETAL, 8),
		K.box(Vector3(0.3, 0.9, 0.3), Vector3(0.5, 1.0, 0.2), P.OLIVE),
		K.box(Vector3(0.3, 0.9, 0.3), Vector3(-0.5, 1.0, 0.2), P.OLIVE),
		K.cyl(0.42, 0.5, 1.8, Vector3(0, 1.6, -0.3), P.GUNMETAL_DARK, 8, Vector3(-40, 0, 0)),
		K.cyl(0.46, 0.46, 0.2, Vector3(0, 2.3, -0.9), P.HAZARD, 8, Vector3(-40, 0, 0)),
	]


# --- Terrain dressing ----------------------------------------------------

static func ore_deposit() -> Array:
	return [
		K.ball(1.6, Vector3(0, 0.4, 0), P.ORE, Vector3(1.2, 0.6, 1.0), 10, 5),
		K.ball(1.1, Vector3(2.2, 0.3, 1.0), P.ORE, Vector3(1.0, 0.7, 1.2), 10, 5),
		K.ball(0.9, Vector3(-1.8, 0.2, 1.6), P.ORE, Vector3(1.0, 0.8, 1.0), 10, 5),
	]


static func crystal_deposit() -> Array:
	var parts := []
	for k in 5:
		var a := k * 1.3
		parts.append(K.cyl(0.0, 0.45, 2.4 + (k % 3) * 0.8, Vector3(cos(a) * 1.2, 1.1, sin(a) * 1.2),
			P.CRYSTAL, 5, Vector3(cos(a) * 18.0, 0, sin(a) * 18.0)))
	return parts


static func rock() -> Array:
	return [K.ball(2.0, Vector3(0, 0.6, 0), P.ROCK, Vector3(1.3, 0.7, 1.0), 10, 5)]


## Hive spawn node: a ring of chitin mounds around a glowing pit.
## A destroyed nest: the burst rim, scorched, with the pods gone.
static func nest_ruin() -> Array:
	var parts := [
		K.cyl(3.0, 4.2, 0.35, Vector3(0, 0.15, 0), Color(0.12, 0.1, 0.1), 10),
		K.cyl(1.8, 1.4, 0.1, Vector3(0, 0.35, 0), P.HIVE_DARK, 8),
	]
	for k in 5:
		var a := TAU * k / 5.0 + 0.3
		var pos := Vector3(cos(a) * 3.2, 0.3, sin(a) * 3.2)
		parts.append(K.ball(0.6, pos, P.HIVE_DARK, Vector3(1.2, 0.5, 1.0), 6, 3))
	return parts


## Ascendant spawn structure: a standing ring of shell plates around a sheet
## of light, on a round plinth with four pylons.
static func gate() -> Array:
	var parts := [
		K.cyl(3.6, 4.2, 0.5, Vector3(0, 0.25, 0), P.ASC_DARK, 16),
		K.cyl(2.6, 2.6, 0.12, Vector3(0, 0.54, 0), P.ASC_GLOW, 16),
		K.cyl(2.2, 2.2, 0.1, Vector3(0, 3.4, 0), P.ASC_GLOW, 20, Vector3(90, 0, 0)),
	]
	for k in 12:
		var a := TAU * k / 12.0
		parts.append(K.box(Vector3(1.45, 0.55, 0.9), Vector3(cos(a) * 2.6, 3.4 + sin(a) * 2.6, 0),
			P.ASC_SHELL if k % 2 else P.ASC_DARK, Vector3(0, 0, rad_to_deg(a) + 90.0)))
	for k in 4:
		var a := TAU * (k + 0.5) / 4.0
		var d := Vector3(cos(a), 0, sin(a)) * 3.5
		parts.append(K.box(Vector3(0.5, 2.2, 0.5), d + Vector3(0, 1.3, 0), P.ASC_SHELL))
		parts.append(K.ball(0.32, d + Vector3(0, 2.65, 0), P.ASC_GLOW, Vector3.ONE, 8, 4))
	return parts


## A destroyed gate: the plinth, dark, with the ring broken over it.
static func gate_ruin() -> Array:
	var parts := [K.cyl(3.6, 4.2, 0.4, Vector3(0, 0.2, 0), Color(0.12, 0.12, 0.14), 16)]
	for k in 3:
		var a := TAU * k / 12.0 - 0.3
		parts.append(K.box(Vector3(1.45, 0.55, 0.9), Vector3(2.0 + cos(a) * 0.8, 0.8 + k * 0.9, 0),
			P.ASC_DARK, Vector3(0, 0, rad_to_deg(a) + 90.0)))
	for k in 4:
		var a := TAU * k / 4.0 + 0.7
		parts.append(K.box(Vector3(1.3, 0.5, 0.8), Vector3(cos(a) * 2.6, 0.6, sin(a) * 2.6),
			P.ASC_DARK, Vector3(12, rad_to_deg(a), 8)))
	return parts


static func nest() -> Array:
	var parts := [
		K.cyl(3.2, 4.2, 0.8, Vector3(0, 0.3, 0), P.HIVE_DARK, 10),
		K.cyl(1.6, 1.2, 0.3, Vector3(0, 0.75, 0), P.HIVE_GLOW, 8),
	]
	for k in 7:
		var a := TAU * k / 7.0
		var r := 3.0 + 0.4 * (k % 2)
		var pos := Vector3(cos(a) * r, 0.9, sin(a) * r)
		parts.append(K.ball(1.1 + 0.25 * (k % 3), pos, P.HIVE_CHITIN, Vector3(1.0, 1.4, 1.0), 6, 4))
		parts.append(K.box(Vector3(0.18, 1.6, 0.18), pos * 0.82 + Vector3(0, 1.4, 0), P.HIVE_DARK,
			Vector3(rad_to_deg(sin(a)) * 0.4, 0, -rad_to_deg(cos(a)) * 0.4)))
	return parts
