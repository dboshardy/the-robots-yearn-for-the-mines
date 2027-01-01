extends Node3D
## Battle scene: generated terrain with landing sites, deposits and the
## Hive area; the game core running on its own threads; units, structures
## and conveyor items drawn from its buffers; selection, orders and the
## build tool; camera, HUD, and the debug console and overlay.
##
## The battle opens on the map: pick a landing site (click its marker or
## press its number). The Core lands there with a small base, and the Hive's
## countdown starts.
##
## Launch arguments (after `--`):
##   --seed=N --threads=N        battle seed (default: random per session),
##                               worker threads (0 = default)
##   --site=N                    land at site N (1-based) at once
##   --pick                      with --shot or --smoke: stay on the site
##                               picker (they land at site 1 otherwise)
##   --fortress                  the milestone 2 test base: a wall ring with
##                               guns that never run dry, at site 1
##   --debug                     debug mode: endless resources, instant builds
##   --wave=N                    launch a wave of N drones from the spawn nodes
##   --nospawn                   scheduled spawning off
##   --ticks=N                   with --shot or --smoke: ticks to wait first
##   --shot=PATH                 save a screenshot to PATH and quit
##   --smoke                     print stats and quit (exit code 1 on failure)
##   --cam=x,z,distance,yaw_deg  camera start

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")
const P := preload("res://scripts/palette.gd")
const TUTORIAL := preload("res://scripts/tutorial.gd")
const MINIMAP := preload("res://scripts/minimap.gd")
const ALERTS := preload("res://scripts/alerts.gd")
const ICONS := preload("res://scripts/icons.gd")
const TUNNELS := preload("res://scripts/tunnel_layer.gd")
const WAVE_EDITOR := preload("res://scripts/wave_editor.gd")
const BATTLE_REPORT := preload("res://scripts/battle_report.gd")
const TUNING := preload("res://scripts/tuning.gd")
const MISSION_PATH := "res://data/missions/first_mission.toml"
const TUTORIAL_PATH := "res://data/missions/tutorial.toml"
const MENU := preload("res://scripts/menu.gd")

## A menu choice that reloads the scene: launch arguments for the next battle.
static var _choice := {}
## The title menu shows once per launch.
static var _titled := false

var battle := Battle.new()
var units: UnitLayer
var structures: StructureLayer
## The other miners' structures.
var others: StructureLayer
var items: ItemLayer
var map_layer: MapLayer
var inspector: Inspector
var orders: OrderTool
var fx: CombatFx
var tunnels: Node3D
var wave_editor: Control
var report: Control
var tuning: Control
var hud: Hud
var build: BuildTool
var blueprints: BlueprintTool
var load_overlay: LoadOverlay
var terrain: TerrainLayer
var selection: Selection
var rig: CameraRig
var console: DebugConsole
var overlay: DebugOverlay
var tutorial: PanelContainer
var minimap: Control
var alerts: Control
var _args := {}
var menu: Control
var _seed := 1
var _env: Environment
var _done := false
var _fog_t := 0.0
var _landed := false
## The choice to leave or keep mining was shown.
var _offered := false


func _ready() -> void:
	_args = _parse_args()
	var plain_launch := _args.is_empty()
	_args.merge(_choice, true)
	_choice = {}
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
	others = StructureLayer.new()
	others.name = "OtherMiners"
	others.battle = battle
	others.others = true
	add_child(others)
	var effects := Effects.new()
	effects.name = "Effects"
	add_child(effects)
	fx = CombatFx.new()
	fx.name = "CombatFx"
	add_child(fx)
	items = ItemLayer.new()
	items.name = "Items"
	add_child(items)
	_build_camera()
	add_child(ICONS.new())
	_build_ui()
	tuning.load_now()
	_start_battle(int(_args.get("threads", "0")))
	# The map comes from the core, so it is built after the battle starts.
	terrain = TerrainLayer.new()
	terrain.name = "Terrain"
	add_child(terrain)
	terrain.build(battle, battle.seed())
	map_layer = MapLayer.new()
	map_layer.name = "Map"
	add_child(map_layer)
	map_layer.build(battle)
	hud.sites = map_layer.sites
	_after_start()
	if (plain_launch and not _titled) or _args.has("title"):
		_titled = true
		menu.open("title")


func _exit_tree() -> void:
	battle.stop()


func _start_battle(threads: int) -> void:
	structures.reset()
	others.reset()
	fx.reset()
	if tunnels:
		tunnels.reset()
	if report:
		report.reset()
	_start_from_mission(threads)
	_landed = false
	_offered = false
	if map_layer:
		_after_start()


## The mission file (`res://data/missions/first_mission.toml`, or
## `--mission=PATH`) unless `--seed` asks for a generated map. A file with
## errors falls back to the seed and the errors show at the top.
func _start_from_mission(threads: int) -> void:
	tuning.mission_errors = PackedStringArray()
	if _args.has("seed"):
		var size := String(_args.get("size", "small"))
		if not battle.start_map(_seed, threads, size, String(_args.get("aliens", ""))):
			push_warning("--size is small, medium or large; --aliens is hive or ascendant")
			battle.start(_seed, threads)
		return
	var path := String(_args.get("mission", MISSION_PATH))
	tuning.mission_path = path
	if not FileAccess.file_exists(path):
		tuning.mission_errors = PackedStringArray(["no such file"])
		battle.start(_seed, threads)
		return
	var errors: PackedStringArray = battle.start_mission(FileAccess.get_file_as_string(path), threads)
	if not errors.is_empty():
		tuning.mission_errors = errors
		push_warning("Mission file %s has errors:\n%s" % [path, "\n".join(errors)])
		battle.start(_seed, threads)
	else:
		print("Mission \"%s\" from %s" % [battle.mission_name(), path])
	tuning.queue_redraw()


## Sets the camera's limits, view distance and haze for the map's size.
## Returns the distance that shows the whole map.
func _fit_camera() -> float:
	var k := battle.terrain_half() / 256.0
	rig.map_half = battle.terrain_half()
	rig.max_distance = 620.0 * k
	rig.camera.far = 1200.0 * k
	_env.fog_depth_begin = 260.0 * k
	_env.fog_depth_end = 1100.0 * k
	return 600.0 * k


## Landing from launch arguments, and the overview camera until then.
func _after_start() -> void:
	map_layer.set_landed(false)
	minimap.visible = false
	alerts.enabled = false
	alerts.entries.clear()
	build.enabled = false
	if blueprints:
		blueprints.stop()
	build._update_bar()
	hud.inspect_id = -1
	rig.yaw = 0.0
	rig.distance = _fit_camera()
	rig.position = Vector3(0, 0, rig.map_half * 0.1)
	rig.target_distance = rig.distance
	# The difficulty sets how far along other miners are: before landing.
	if _args.has("tutorial"):
		# The tutorial's waves come from its mission file alone.
		battle.set_escalation(10.0, 1.25)
	else:
		wave_editor.apply_saved()
	if _args.has("difficulty"):
		battle.set_difficulty(_args["difficulty"])
	if _args.has("fortress"):
		battle.fortress()
	elif _args.has("site"):
		battle.land(maxi(0, int(_args["site"]) - 1))
	elif battle.mission_site() > 0:
		battle.land(battle.mission_site() - 1)
	elif (_args.has("smoke") or _args.has("shot")) and not _args.has("pick"):
		battle.land(0)
	if _args.has("debug"):
		battle.set_debug(true)
	if _args.has("nospawn"):
		battle.set_spawning(false)
	if _args.has("escalate"):
		var e: PackedStringArray = (_args["escalate"] as String).split(",")
		battle.set_escalation(float(e[0]), float(e[1]) if e.size() > 1 else 1.5)
	if _args.has("tactic"):
		battle.hive_tactic(String(_args.tactic))
	if _args.has("wave"):
		battle.wave(int(_args["wave"]))
	if _args.has("cam"):
		_apply_cam_arg()


func _on_menu(action: String) -> void:
	match action:
		"mission":
			if _args.has("tutorial") or _args.has("seed"):
				_reload({})
		"tutorial":
			_reload({"mission": TUTORIAL_PATH, "tutorial": "1"})
		var a when a.begins_with("random:"):
			_reload({"seed": str(randi() % 1000000), "size": a.trim_prefix("random:")})
		"leave":
			battle.leave()
		"restart":
			menu.close()
			_start_battle(int(_args.get("threads", "0")))
		"title":
			_reload({"title": "1"})
		"quit":
			get_tree().quit()


## Starts the scene again with these launch arguments (a new map needs new
## terrain, which is built once per scene).
func _reload(args: Dictionary) -> void:
	_choice = args
	battle.set_paused(false)
	get_tree().reload_current_scene()


func _land(site: int) -> void:
	if _landed or site < 0 or site >= map_layer.sites.size():
		return
	battle.land(site)
	if _args.has("nospawn"):
		battle.set_spawning(false)


func _on_landed(site: int) -> void:
	_landed = true
	map_layer.set_landed(true)
	build.enabled = true
	build._update_bar()
	if _args.has("tutorial"):
		tutorial.open_full()
	elif not (_args.has("smoke") or _args.has("shot")):
		tutorial.on_landed()
	minimap.selection = selection
	minimap.build()
	minimap.visible = true
	alerts.enabled = true
	if site >= 0 and site < map_layer.sites.size():
		var s: Dictionary = map_layer.sites[site]
		rig.home = Vector3(s.x, 0, s.z)
		if not _args.has("cam"):
			rig.position = rig.home
			rig.target_distance = 110.0


func _process(_delta: float) -> void:
	if battle.poll():
		units.upload(battle)
		structures.upload(battle)
		others.upload(battle)
		map_layer.update_nests(battle)
		map_layer.update_miners(battle, others)
		var st := battle.stats()
		if not _landed and int(st.get("landed", -1)) >= 0:
			_on_landed(int(st.landed))
		if not _offered and bool(st.get("won", false)) and not bool(st.defeated) and not menu.visible:
			_offered = true
			# A paused battle would never reach the tick these wait for.
			if not (_args.has("smoke") or _args.has("shot")):
				menu.open("won")
	items.refresh(battle)
	_fog_t += _delta
	if _fog_t > 0.25:
		_fog_t = 0.0
		terrain.update_fog(battle)
		terrain.update_trees(battle)
		fx.fog = battle.fog()
		fx.fog_n = int(battle.fog_grid().x)
	fx.consume(battle)
	RenderingServer.global_shader_parameter_set("tick_alpha", battle.tick_alpha())
	if not _done and (_args.has("shot") or _args.has("smoke")):
		var s := battle.stats()
		if not s.is_empty() and int(s.tick) >= int(_args.get("ticks", "40")):
			_done = true
			_finish(s)


func _unhandled_input(event: InputEvent) -> void:
	if not _landed and event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_LEFT and mb.pressed:
			var hit = selection.ground_hit(mb.position)
			if hit != null:
				var i: int = map_layer.site_at(Vector2(hit.x, hit.z))
				if i >= 0:
					_land(i)
					get_viewport().set_input_as_handled()
		return
	if not (event is InputEventKey and event.pressed and not event.echo):
		return
	var key := (event as InputEventKey).keycode
	if not _landed and key >= KEY_1 and key <= KEY_9:
		_land(key - KEY_1)
		return
	match key:
		KEY_ESCAPE, KEY_F10:
			if not menu.visible:
				menu.open("pause")
		KEY_EQUAL, KEY_KP_ADD:
			battle.set_speed(battle.speed() + 1)
		KEY_MINUS, KEY_KP_SUBTRACT:
			battle.set_speed(battle.speed() - 1)
		KEY_F8:
			var on := not bool(battle.stats().get("debug", false))
			battle.set_debug(on)
			console.print_line("debug mode %s" % ("on" if on else "off"))
		KEY_QUOTELEFT:
			console.toggle()
		KEY_F3:
			overlay.visible = not overlay.visible
		KEY_P:
			hud.show_prod = not hud.show_prod
		KEY_L:
			load_overlay.toggle()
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
	# Lit for a stylized realistic look: a dusty sky for ambient light and
	# reflections, filmic tone mapping, ambient occlusion and a soft glow
	# (occlusion and glow need the Forward+ renderer).
	var sky_mat := ProceduralSkyMaterial.new()
	sky_mat.sky_top_color = Color(0.28, 0.33, 0.42)
	sky_mat.sky_horizon_color = Color(0.55, 0.5, 0.45)
	sky_mat.ground_bottom_color = Color(0.18, 0.15, 0.13)
	sky_mat.ground_horizon_color = Color(0.5, 0.45, 0.4)
	var sky := Sky.new()
	sky.sky_material = sky_mat
	env.sky = sky
	env.background_mode = Environment.BG_COLOR
	env.background_color = Color(0.11, 0.12, 0.16)
	env.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	env.ambient_light_energy = 1.4
	env.reflected_light_source = Environment.REFLECTION_SOURCE_SKY
	env.tonemap_mode = Environment.TONE_MAPPER_AGX
	env.tonemap_exposure = 1.1
	# Two scales of occlusion: contact shadows under parts (SSAO) and soft
	# bounce light between buildings and the ground (SSIL).
	env.ssao_enabled = true
	env.ssao_radius = 1.5
	env.ssao_intensity = 1.8
	env.ssao_detail = 0.6
	env.ssil_enabled = true
	env.ssil_radius = 4.0
	env.ssil_intensity = 0.6
	env.glow_enabled = true
	env.glow_intensity = 0.5
	env.glow_bloom = 0.03
	env.glow_hdr_threshold = 1.2
	env.adjustment_enabled = true
	env.adjustment_saturation = 0.92
	env.adjustment_contrast = 1.06
	# Dusty air: distance haze tinted by the sun, so far parts of the map
	# fall back behind the fight.
	env.fog_enabled = true
	env.fog_mode = Environment.FOG_MODE_DEPTH
	env.fog_light_color = Color(0.36, 0.34, 0.33)
	env.fog_sun_scatter = 0.15
	env.fog_aerial_perspective = 0.35
	env.fog_depth_begin = 260.0
	env.fog_depth_end = 1100.0
	_env = env
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)

	var sun := DirectionalLight3D.new()
	sun.name = "Sun"
	# Low afternoon sun: long shadows give every structure a readable
	# footprint at far zoom.
	sun.rotation_degrees = Vector3(-44, -38, 0)
	sun.light_color = Color(1.0, 0.92, 0.8)
	sun.light_energy = 2.7
	sun.shadow_enabled = true
	sun.shadow_blur = 1.5
	sun.light_angular_distance = 0.8
	sun.directional_shadow_max_distance = 320.0
	add_child(sun)
	# Cool fill from the far side (light bounced off the sky), no shadows,
	# so the shadowed sides of models keep their shape.
	var fill := DirectionalLight3D.new()
	fill.name = "Fill"
	fill.rotation_degrees = Vector3(-30, 142, 0)
	fill.light_color = Color(0.62, 0.72, 0.9)
	fill.light_energy = 0.35
	fill.light_specular = 0.2
	fill.shadow_enabled = false
	add_child(fill)


func _build_camera() -> void:
	rig = CameraRig.new()
	rig.name = "CameraRig"
	var cam := Camera3D.new()
	cam.name = "Camera3D"
	cam.fov = 45.0
	cam.far = 1200.0
	rig.add_child(cam)
	rig.ground_height = func(x: float, z: float) -> float: return battle.height_at(x, z)
	add_child(rig)


func _apply_cam_arg() -> void:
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
	# F3 shows it; hidden at start unless asked for.
	overlay.visible = _args.has("overlay")
	console = DebugConsole.new()
	console.battle = battle
	console.restart_requested.connect(_start_battle)
	hud = Hud.new()
	hud.battle = battle
	hud.structures = structures
	hud.others = others
	overlay.hud = hud
	hud.restart_requested.connect(func() -> void: _start_battle(int(_args.get("threads", "0"))))
	layer.add_child(hud)
	layer.move_child(hud, 0)
	# Far-zoom icons sit under the HUD and over the 3D view.
	var icons := FarIcons.new()
	icons.battle = battle
	icons.structures = structures
	icons.others = others
	icons.rig = rig
	layer.add_child(icons)
	layer.move_child(icons, 0)
	var box := SelectBox.new()
	layer.add_child(box)
	layer.move_child(box, 0)
	layer.add_child(console)
	alerts = ALERTS.new()
	alerts.battle = battle
	alerts.camera = rig.camera
	alerts.rig = rig
	layer.add_child(alerts)
	layer.move_child(alerts, 1)
	fx.alerts = alerts
	minimap = MINIMAP.new()
	minimap.battle = battle
	minimap.structures = structures
	minimap.others = others
	minimap.rig = rig
	minimap.alerts = alerts
	layer.add_child(minimap)
	wave_editor = WAVE_EDITOR.new()
	wave_editor.battle = battle
	layer.add_child(wave_editor)
	tuning = TUNING.new()
	if _args.has("tuning"):
		tuning.path = String(_args.tuning)
	layer.add_child(tuning)
	report = BATTLE_REPORT.new()
	report.battle = battle
	layer.add_child(report)
	hud.report = report
	report.restart_requested.connect(func() -> void: _start_battle(int(_args.get("threads", "0"))))
	menu = MENU.new()
	menu.battle = battle
	layer.add_child(menu)
	menu.picked.connect(_on_menu)
	tutorial = TUTORIAL.new()
	tutorial.structures = structures
	tutorial.hud = hud
	layer.add_child(tutorial)
	selection = Selection.new()
	selection.name = "Selection"
	selection.battle = battle
	selection.camera = rig.camera
	selection.box = box
	selection.others = others
	add_child(selection)
	hud.camera = rig.camera
	# Added after Selection so it sees clicks first while building.
	build = BuildTool.new()
	build.name = "BuildTool"
	build.battle = battle
	build.selection = selection
	build.structures = structures
	build.hud = hud
	tunnels = TUNNELS.new()
	tunnels.name = "Tunnels"
	tunnels.battle = battle
	tunnels.structures = structures
	tunnels.hud = hud
	tunnels.build = build
	add_child(tunnels)
	# Between Selection and BuildTool: clicks on structures select them
	# unless a build tool is active.
	inspector = Inspector.new()
	inspector.name = "Inspector"
	inspector.battle = battle
	inspector.selection = selection
	inspector.structures = structures
	inspector.hud = hud
	inspector.build = build
	add_child(inspector)
	# After Inspector: pending orders take clicks before it picks structures.
	orders = OrderTool.new()
	orders.name = "Orders"
	orders.battle = battle
	orders.selection = selection
	orders.structures = structures
	orders.hud = hud
	orders.build = build
	orders.rig = rig
	add_child(orders)
	hud.selection = selection
	add_child(build)
	# Last: while copying or stamping it takes clicks before anything else.
	blueprints = BlueprintTool.new()
	blueprints.name = "Blueprints"
	blueprints.battle = battle
	blueprints.hud = hud
	blueprints.build = build
	blueprints.selection = selection
	add_child(blueprints)
	orders.blueprints = blueprints
	load_overlay = LoadOverlay.new()
	load_overlay.name = "LoadOverlay"
	load_overlay.battle = battle
	load_overlay.structures = structures
	add_child(load_overlay)
