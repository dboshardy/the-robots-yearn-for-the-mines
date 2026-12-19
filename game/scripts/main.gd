extends Node3D
## Battle scene: generated terrain, the starting base, Hive spawn nodes, the
## game core running on its own threads, units drawn from its buffers,
## selection and move orders, camera, and the debug console and overlay.
##
## Launch arguments (after `--`):
##   --seed=N --threads=N        battle seed (default: random per session),
##                               worker threads (0 = default)
##   --wave=N                    launch a wave of N drones from the spawn nodes
##   --nospawn                   start with scheduled spawning off
##   --nobase                    no starting base (empty map with units)
##   --ticks=N                   with --shot or --smoke: ticks to wait first
##   --shot=PATH                 save a screenshot to PATH and quit
##   --smoke                     print stats and quit (exit code 1 on failure)
##   --cam=x,z,distance,yaw_deg  camera start

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const P := preload("res://scripts/palette.gd")

var battle := Battle.new()
var units: UnitLayer
var structures: StructureLayer
var fx: CombatFx
var hud: Hud
var build: BuildTool
var terrain: TerrainLayer
var selection: Selection
var rig: CameraRig
var console: DebugConsole
var overlay: DebugOverlay
var _args := {}
var _seed := 1
var _done := false


func _ready() -> void:
	_args = _parse_args()
	randomize()
	_seed = int(_args.get("seed", str(randi() % 1000000)))
	_build_environment()
	units = UnitLayer.new()
	units.name = "Units"
	add_child(units)
	units.setup(battle)
	structures = StructureLayer.new()
	structures.name = "Structures"
	structures.battle = battle
	add_child(structures)
	fx = CombatFx.new()
	fx.name = "CombatFx"
	add_child(fx)
	_build_camera()
	_build_ui()
	_start_battle(int(_args.get("threads", "0")))
	# The map comes from the core, so it is built after the battle starts.
	terrain = TerrainLayer.new()
	terrain.name = "Terrain"
	add_child(terrain)
	terrain.build(battle, _seed)
	_build_base()
	_build_nests()


func _exit_tree() -> void:
	battle.stop()


func _start_battle(threads: int) -> void:
	structures.reset()
	fx.reset()
	battle.start(_seed, threads)
	if not _args.has("nobase"):
		battle.starting_base()
	battle.spawn("walker", 14.0, 16.0, 4, 6.0)
	battle.spawn("crew", -4.0, 8.0, 6, 3.0)
	battle.set_spawning(not _args.has("nospawn"))
	if _args.has("wave"):
		battle.wave(int(_args["wave"]))


func _process(_delta: float) -> void:
	if battle.poll():
		units.upload(battle)
		structures.upload(battle)
	fx.consume(battle)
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
			battle.wave(2000)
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
	env.ambient_light_energy = 1.5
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


func _place(model: String, pos: Vector3, yaw_rad := 0.0, scl := 1.0) -> MeshInstance3D:
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(model)
	mi.material_override = K.toon_material()
	mi.position = pos + Vector3(0, battle.height_at(pos.x, pos.z), 0)
	mi.rotation.y = yaw_rad
	mi.scale = Vector3.ONE * scl
	add_child(mi)
	return mi


## Yaw that turns a model's forward (-Z) toward the direction `a` (radians,
## measured from +X toward +Z), matching the game core's heading convention.
static func _facing(a: float) -> float:
	return -a - PI / 2.0


## Scenery that is not yet part of the game core: deposits and conveyors.
## The Core, buildings, walls and guns come from the core (`starting_base`).
func _build_base() -> void:
	_place("ore_deposit", Vector3(21, 0, -9))
	_place("crystal_deposit", Vector3(62, 0, 48))
	# Conveyors: drill to Core, plant to Core.
	for x in [8.0, 12.0]:
		_place("conveyor", Vector3(x, 0, -4), PI / 2.0)
	for x in [-8.0, -12.0]:
		_place("conveyor", Vector3(x, 0, -2), PI / 2.0)


func _build_nests() -> void:
	for p in battle.spawn_nodes():
		_place("nest", Vector3(p.x, 0, p.y), randf() * TAU)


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
	hud = Hud.new()
	hud.battle = battle
	hud.structures = structures
	hud.restart_requested.connect(func() -> void: _start_battle(int(_args.get("threads", "0"))))
	layer.add_child(hud)
	layer.move_child(hud, 0)
	var box := SelectBox.new()
	layer.add_child(box)
	layer.move_child(box, 0)
	layer.add_child(console)
	selection = Selection.new()
	selection.name = "Selection"
	selection.battle = battle
	selection.camera = rig.camera
	selection.box = box
	add_child(selection)
	hud.camera = rig.camera
	# Added after Selection so it sees clicks first while building.
	build = BuildTool.new()
	build.name = "BuildTool"
	build.battle = battle
	build.selection = selection
	build.structures = structures
	build.hud = hud
	add_child(build)
