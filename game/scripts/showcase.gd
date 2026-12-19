extends Node3D
## Model showcase: the Gatling gun in each damage state, firing on a cycle.
##
## Run: make showcase   (or godot --path game res://showcase.tscn)
##
## Keys:
##   Space        toggle the automatic fire cycle
##   F (hold)     fire every turret
##   Tab          select the next turret
##   1 .. 5       set the selected turret to intact, light, moderate, heavy, destroyed
##                (a step up plays that step's explosion)
##   D            demo: one turret firing, stepping from intact to destroyed
##   camera       as in the game (wheel, middle drag, Ctrl + middle drag, [ ])
##
## Launch arguments (after `--`):
##   --cam=x,z,distance,yaw_deg,pitch_deg   camera start
##   --focus=N                              center the camera on turret N (0..4)
##   --fire                                 all turrets fire from the start
##   --nolabels                             hide the labels and key hints
##   --only=N                               show only turret N (0..4)
##   --demo                                 start in demo mode
##   --shot=PATH --time=S                   screenshot after S seconds, then quit
##   --frames=DIR --start=S --duration=S    save every frame from S for D seconds
##                                          (run Godot with --fixed-fps 30), then quit

const GT := preload("res://scripts/defenses/gatling_turret.gd")
const LABELS := ["Intact", "Light damage", "Moderate damage", "Heavy damage", "Destroyed"]
const SPACING := 9.0
const FIRE_ON := 3.0
const FIRE_OFF := 2.2
const DEMO_TURRET := 2
const DEMO_STEP := 3.0  # seconds per damage step
const DEMO_HOLD := 4.5  # seconds destroyed before it resets

var turrets: Array[GatlingTurret] = []
var labels: Array[Label3D] = []
var rig: CameraRig
var auto_cycle := true
var selected := 0
var _args := {}
var _time := 0.0
var _frame := 0
var _hint: Label
var demo := false
var _demo_clock := 0.0


func _ready() -> void:
	_args = _parse_args()
	_build_environment()
	_build_ground()
	for k in LABELS.size():
		var t := GT.new()
		t.name = "Gatling%d" % k
		t.position = Vector3((k - 2) * SPACING, 0, 0)
		t.damage = k
		# Aim out to the front-left of the camera so tracers cross the view.
		t.aim_yaw = deg_to_rad(-135.0)
		t.aim_pitch = deg_to_rad(4.0)
		add_child(t)
		turrets.append(t)
		var l := Label3D.new()
		l.text = LABELS[k]
		l.font_size = 64
		l.pixel_size = 0.01
		l.outline_size = 12
		l.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		l.position = t.position + Vector3(0, 0.2, 3.6)
		l.visible = not _args.has("nolabels")
		add_child(l)
		labels.append(l)
		if _args.has("only") and int(_args["only"]) != k:
			t.visible = false
			t.process_mode = Node.PROCESS_MODE_DISABLED
			l.visible = false
	_build_camera()
	_build_ui()
	_select(0)
	if _args.has("demo"):
		_set_demo(true)


func _process(delta: float) -> void:
	_time += delta
	if demo:
		_demo_step(delta)
	var hold := Input.is_key_pressed(KEY_F) or _args.has("fire") or demo
	for k in turrets.size():
		var t := turrets[k]
		var cyc := fmod(_time + k * 0.6, FIRE_ON + FIRE_OFF)
		t.trigger = hold or (auto_cycle and cyc < FIRE_ON)
		# Walk the fire slowly across the front.
		t.aim_yaw = deg_to_rad(-135.0 + sin(_time * 0.5 + k) * 14.0)
	_capture()


func _unhandled_input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed and not event.echo):
		return
	var key := (event as InputEventKey).keycode
	match key:
		KEY_SPACE:
			auto_cycle = not auto_cycle
		KEY_TAB:
			_select((selected + 1) % turrets.size())
		KEY_1, KEY_2, KEY_3, KEY_4, KEY_5:
			turrets[selected].set_damage(key - KEY_1, true)
			labels[selected].text = LABELS[key - KEY_1]
		KEY_D:
			_set_demo(not demo)


func _set_demo(on: bool) -> void:
	demo = on
	_demo_clock = 0.0
	for k in turrets.size():
		var show := not on or k == DEMO_TURRET
		turrets[k].visible = show
		turrets[k].process_mode = Node.PROCESS_MODE_INHERIT if show else Node.PROCESS_MODE_DISABLED
		labels[k].visible = show and not _args.has("nolabels")
	var t := turrets[DEMO_TURRET]
	t.set_damage(GatlingTurret.Damage.INTACT if on else DEMO_TURRET)
	labels[DEMO_TURRET].text = LABELS[t.damage]
	if on and not _args.has("cam"):
		rig.position = t.position + Vector3(1.3, 0, -1.5)
		rig.distance = 17.0
		rig.target_distance = 17.0
		rig.yaw = deg_to_rad(-40.0)


## Demo: fire continuously and step the damage up every DEMO_STEP seconds,
## then rest destroyed and start again from intact.
func _demo_step(delta: float) -> void:
	var t := turrets[DEMO_TURRET]
	_demo_clock += delta
	var wait := DEMO_HOLD if t.damage == GatlingTurret.Damage.DESTROYED else DEMO_STEP
	if _demo_clock < wait:
		return
	_demo_clock = 0.0
	if t.damage == GatlingTurret.Damage.DESTROYED:
		t.set_damage(GatlingTurret.Damage.INTACT)
	else:
		t.set_damage(t.damage + 1, true)
	labels[DEMO_TURRET].text = LABELS[t.damage]


func _select(k: int) -> void:
	selected = k
	for i in labels.size():
		labels[i].modulate = Color(1.0, 0.85, 0.3) if i == k else Color(1, 1, 1)


# --- Capture -------------------------------------------------------------------

func _capture() -> void:
	if _args.has("shot") and _time >= float(_args.get("time", "3")):
		_args.erase("time")
		_save_and_quit(_args["shot"])
	elif _args.has("frames") and _time >= float(_args.get("start", "1")):
		if _time > float(_args.get("start", "1")) + float(_args.get("duration", "3")):
			print("FRAMES ", _frame)
			get_tree().quit()
			return
		await RenderingServer.frame_post_draw
		var path := "%s/f%04d.png" % [_args["frames"], _frame]
		_frame += 1
		get_viewport().get_texture().get_image().save_png(path)


func _save_and_quit(path: String) -> void:
	set_process(false)
	await RenderingServer.frame_post_draw
	var err := get_viewport().get_texture().get_image().save_png(path)
	print("SHOT ", path, " ", error_string(err))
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


# --- Scene -------------------------------------------------------------------

func _build_environment() -> void:
	var env := Environment.new()
	env.background_mode = Environment.BG_COLOR
	env.background_color = Color(0.11, 0.12, 0.16)
	env.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	env.ambient_light_color = Color(0.55, 0.58, 0.70)
	env.ambient_light_energy = 1.5
	env.tonemap_mode = Environment.TONE_MAPPER_LINEAR
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-52, -38, 0)
	sun.light_color = Color(1.0, 0.95, 0.86)
	sun.light_energy = 3.0
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 120.0
	add_child(sun)


func _build_ground() -> void:
	var plane := PlaneMesh.new()
	plane.size = Vector2(200, 200)
	var ground := MeshInstance3D.new()
	ground.mesh = plane
	# Plain ground so the models read clearly.
	var flat := StandardMaterial3D.new()
	flat.albedo_color = Color(0.42, 0.37, 0.31)
	flat.roughness = 1.0
	ground.material_override = flat
	add_child(ground)


func _build_camera() -> void:
	rig = CameraRig.new()
	rig.min_distance = 4.0
	rig.edge_margin = -1  # no edge panning in the showcase
	var cam := Camera3D.new()
	cam.name = "Camera3D"
	cam.fov = 40.0
	cam.far = 600.0
	rig.add_child(cam)
	add_child(rig)
	rig.distance = 40.0
	rig.target_distance = 40.0
	rig.yaw = 0.0
	rig.pitch = deg_to_rad(28.0)
	if _args.has("focus"):
		var k := int(_args["focus"])
		rig.position = turrets[k].position
		rig.distance = 11.0
		rig.target_distance = 11.0
	if _args.has("cam"):
		var c: PackedStringArray = (_args["cam"] as String).split(",")
		rig.position = Vector3(float(c[0]), 0, float(c[1]))
		rig.distance = float(c[2])
		rig.target_distance = rig.distance
		rig.yaw = deg_to_rad(float(c[3]))
		if c.size() > 4:
			rig.pitch = deg_to_rad(float(c[4]))


func _build_ui() -> void:
	var layer := CanvasLayer.new()
	add_child(layer)
	_hint = Label.new()
	_hint.text = "Space: fire cycle on/off   F: fire all   Tab: select   1-5: damage state   D: demo"
	_hint.position = Vector2(16, 12)
	_hint.add_theme_font_size_override("font_size", 18)
	_hint.add_theme_color_override("font_outline_color", Color.BLACK)
	_hint.add_theme_constant_override("outline_size", 6)
	layer.add_child(_hint)
	_hint.visible = not _args.has("nolabels")
