extends Node3D
## Milestone 0 scene: starting base as a stylized render test, the game core
## running on its own threads, units drawn from its buffers, camera, and the
## debug console and overlay.
##
## Launch arguments (after `--`):
##   --seed=N --threads=N        battle seed, worker threads (0 = default)
##   --wave=N                    spawn N drones from the map edges at start
##   --ticks=N                   with --shot or --smoke: ticks to wait first
##   --shot=PATH                 save a screenshot to PATH and quit
##   --smoke                     print stats and quit (exit code 1 on failure)
##   --cam=x,z,distance,yaw_deg  camera start

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const P := preload("res://scripts/palette.gd")

var battle := Battle.new()
var units: UnitLayer
var rig: CameraRig
var console: DebugConsole
var overlay: DebugOverlay
var _args := {}
var _seed := 1
var _done := false


func _ready() -> void:
	_args = _parse_args()
	_seed = int(_args.get("seed", "1"))
	_build_environment()
	_build_ground()
	_build_base()
	units = UnitLayer.new()
	units.name = "Units"
	add_child(units)
	units.setup(battle)
	_build_camera()
	_build_ui()
	_start_battle(int(_args.get("threads", "0")))


func _exit_tree() -> void:
	battle.stop()


func _start_battle(threads: int) -> void:
	battle.start(_seed, threads)
	battle.spawn("walker", 14.0, 16.0, 4, 6.0)
	battle.spawn("crew", -4.0, 8.0, 5, 3.0)
	if _args.has("wave"):
		console.wave(int(_args["wave"]))


func _process(_delta: float) -> void:
	if battle.poll():
		units.upload(battle)
	RenderingServer.global_shader_parameter_set("tick_alpha", battle.tick_alpha())
	if not _done and (_args.has("shot") or _args.has("smoke")):
		var s := battle.stats()
		if not s.is_empty() and int(s.tick) >= int(_args.get("ticks", "40")):
			_done = true
			_finish(s)


func _unhandled_input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed and not event.echo):
		return
	match (event as InputEventKey).keycode:
		KEY_QUOTELEFT:
			console.toggle()
		KEY_F3:
			overlay.visible = not overlay.visible
		KEY_F9:
			console.wave(2000)
			console.print_line("wave of 2000 drones")


func _finish(stats: Dictionary) -> void:
	if _args.has("smoke"):
		print("SMOKE ", JSON.stringify(stats))
		var ok: bool = int(stats.hive_units) + int(stats.colony_units) > 0
		get_tree().quit(0 if ok else 1)
		return
	# Let the frame with the latest buffers render, then save it.
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var img := get_viewport().get_texture().get_image()
	var path: String = _args["shot"]
	var err := img.save_png(path)
	print("SHOT ", path, " ", error_string(err), " ", JSON.stringify(stats))
	get_tree().quit(0 if err == OK else 1)


func _parse_args() -> Dictionary:
	var out := {}
	for a in OS.get_cmdline_user_args():
		var s := a.trim_prefix("--")
		var eq := s.find("=")
		if eq < 0:
			out[s] = "1"
		else:
			out[s.substr(0, eq)] = s.substr(eq + 1)
	return out


# --- Scene ---------------------------------------------------------------

func _build_environment() -> void:
	var env := Environment.new()
	env.background_mode = Environment.BG_COLOR
	env.background_color = Color(0.11, 0.12, 0.16)
	env.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	env.ambient_light_color = Color(0.55, 0.58, 0.70)
	env.ambient_light_energy = 0.55
	env.tonemap_mode = Environment.TONE_MAPPER_LINEAR
	env.fog_enabled = true
	env.fog_mode = Environment.FOG_MODE_DEPTH
	env.fog_light_color = Color(0.20, 0.21, 0.27)
	env.fog_depth_begin = 160.0
	env.fog_depth_end = 520.0
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)

	var sun := DirectionalLight3D.new()
	sun.name = "Sun"
	sun.rotation_degrees = Vector3(-52, -38, 0)
	sun.light_color = Color(1.0, 0.95, 0.86)
	sun.light_energy = 2.6
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 320.0
	add_child(sun)


func _build_ground() -> void:
	var plane := PlaneMesh.new()
	plane.size = Vector2(420, 420)
	var noise := FastNoiseLite.new()
	noise.seed = _seed
	noise.frequency = 0.02
	var tex := NoiseTexture2D.new()
	tex.noise = noise
	tex.seamless = true
	tex.width = 256
	tex.height = 256
	var mat := ShaderMaterial.new()
	mat.shader = load("res://shaders/ground.gdshader")
	mat.set_shader_parameter("noise", tex)
	var ground := MeshInstance3D.new()
	ground.name = "Ground"
	ground.mesh = plane
	ground.material_override = mat
	add_child(ground)


func _place(model: String, pos: Vector3, yaw_rad := 0.0, scl := 1.0) -> MeshInstance3D:
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(model)
	mi.material_override = K.toon_material()
	mi.position = pos
	mi.rotation.y = yaw_rad
	mi.scale = Vector3.ONE * scl
	add_child(mi)
	return mi


## Yaw that turns a model's forward (-Z) toward the direction `a` (radians,
## measured from +X toward +Z), matching the game core's heading convention.
static func _facing(a: float) -> float:
	return -a - PI / 2.0


func _build_base() -> void:
	_place("core", Vector3.ZERO)
	_place("ore_deposit", Vector3(21, 0, -9))
	_place("drill_large", Vector3(18, 0, -6))
	_place("munitions_plant", Vector3(-17, 0, -5))
	_place("factory_small", Vector3(-10, 0, 15), PI)
	_place("crystal_deposit", Vector3(62, 0, 48))
	# Conveyors: drill to Core, plant to Core.
	for x in [8.0, 12.0]:
		_place("conveyor", Vector3(x, 0, -4), PI / 2.0)
	for x in [-8.0, -12.0]:
		_place("conveyor", Vector3(x, 0, -2), PI / 2.0)

	# Wall ring with four gaps (north, south, east, west) as funnels.
	var radius := 38.0
	var segments := 30
	for k in segments:
		var a := TAU * k / segments
		if k % (segments / 4) == 0:
			continue
		var pos := Vector3(cos(a), 0, sin(a)) * radius
		_place("wall", pos, _facing(a), 1.0)
		var top := pos + Vector3(0, 3.6, 0)
		match k % 3:
			1:
				_place("autocannon", top, _facing(a))
			2:
				_place("machine_gun", top, _facing(a))
	for k in 6:
		var a := TAU * (k + 0.5) / 6.0
		_place("mortar", Vector3(cos(a), 0, sin(a)) * 27.0, _facing(a))

	# Rocks, deterministic from the seed.
	var rng := RandomNumberGenerator.new()
	rng.seed = _seed
	for k in 40:
		var a := rng.randf() * TAU
		var r := rng.randf_range(60.0, 190.0)
		_place("rock", Vector3(cos(a) * r, 0, sin(a) * r), rng.randf() * TAU, rng.randf_range(0.6, 2.4))


func _build_camera() -> void:
	rig = CameraRig.new()
	rig.name = "CameraRig"
	var cam := Camera3D.new()
	cam.name = "Camera3D"
	cam.fov = 45.0
	cam.far = 1200.0
	rig.add_child(cam)
	add_child(rig)
	if _args.has("cam"):
		var c: PackedStringArray = (_args["cam"] as String).split(",")
		rig.position = Vector3(float(c[0]), 0, float(c[1]))
		rig.distance = float(c[2])
		rig.target_distance = rig.distance
		rig.yaw = deg_to_rad(float(c[3]))


func _build_ui() -> void:
	var layer := CanvasLayer.new()
	add_child(layer)
	overlay = DebugOverlay.new()
	overlay.battle = battle
	layer.add_child(overlay)
	console = DebugConsole.new()
	console.battle = battle
	console.restart_requested.connect(_start_battle)
	layer.add_child(console)
