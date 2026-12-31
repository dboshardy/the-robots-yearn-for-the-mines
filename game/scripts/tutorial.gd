extends PanelContainer
## Guided first expansion: a panel at the top left that walks through
## mining, pushing out with a hub, arming it and walling it. Each step ends
## when the game sees it done. It opens after the first landing until it has
## been finished or skipped once; F1 shows or hides it.
##
## The Tutorial (title menu) uses the longer FULL_STEPS: the camera, the
## first expansion, units and orders, threats, trenches and mines, seismic
## sensors, the goals, and the battle report.

const SAVE := "user://tutorial.cfg"

## [title, text, what finishes it ("" = the Next button)].
const STEPS := [
	["Expand your defense",
		"Ore pays for everything and the Core stores it. Every conveyor has two lines, one for shells and one for ore and crystals, and guns pass both on. A site joined to the Core by conveyor builds from the Core's store, however far out it is.",
		""],
	["1. Mine more ore",
		"Press V, then S (Small drill), and click on an ore deposit: the orange rocks in a brown ring. Keep Tab on Auto: a conveyor to the nearest building or gun is laid with it.",
		"drill"],
	["2. Push out with a hub",
		"Press B, then H (Hub). Place it 50 to 60 m from the Core, toward where the Hive comes from. Auto joins it to the network, so it builds from the Core's store.",
		"hub"],
	["3. Arm it",
		"Press B, then G (Machine gun), and place it next to the hub. Auto joins it to the hub; shells from the munitions plant reach it through the hub.",
		"gun"],
	["4. Wall it",
		"Press B, then W (Wall). Drag from the gun outward. A wall whose end touches a joined gun builds from the Core's store. Walls slow the Hive while the guns fire.",
		"wall"],
	["Keep going",
		"Repeat: hub, guns, walls, each joined by conveyor. Chain conveyors from gun to gun and on to a drill: shells go out and ore comes back on the same chain. Conveyors that cross join through a hub. Depots (B, D) hold ore far out. Hold 10,000 ore at once to win. F1 shows this guide again.",
		""],
]

## Steps for the Tutorial from the title menu.
const FULL_STEPS := [
	["Welcome",
		"This is the Core: it stores ore and its loss ends the battle. The Hive lands its first wave in 8 minutes. Pan with the arrow keys or the screen edges, zoom with the wheel, rotate with [ and ]. Home resets the camera. Esc pauses.",
		""],
	["1. Mine more ore",
		"Press V, then S (Small drill), and click on an ore deposit: the orange rocks in a brown ring. Keep Tab on Auto: a conveyor to the nearest building or gun is laid with it. Crew walk out and build it.",
		"drill"],
	["2. Push out with a hub",
		"Press B, then H (Hub). Place it in one of the two passes through the rock ring, toward the red Hive area on the minimap. Auto joins it to the network, so it builds from the Core's store.",
		"hub"],
	["3. Arm it",
		"Press B, then G (Machine gun), and place it next to the hub. Shells from the munitions plant reach it by conveyor. A gun with no shells goes silent.",
		"gun"],
	["4. Wall the pass",
		"Press B, then W (Wall). Drag across the pass from the gun to the rock. Walls slow the Hive while the guns fire. A wall whose end touches a joined gun builds from the Core's store.",
		"wall"],
	["5. Command your units",
		"Drag a box around the walkers to select them. Right-click a spot to move them there, H to hold where they stand, G then click a structure to guard it, R to send them back to the Core. Ctrl+1 makes control group 1; 1 selects it.",
		""],
	["6. Know where they come from",
		"The minimap (bottom left) shows the Hive area in red, and arrows at the screen edge point at incoming waves. Alerts appear above the minimap; Space moves the camera to the latest one.",
		""],
	["7. Keep the lights on",
		"The top bar shows power used and supplied, in megawatts. You land with a nuclear reactor; everything you place uses part of it, and nothing more fits once it is used up. Press V, then G to build the generator this site suits: here, a wind turbine.",
		"power"],
	["8. Slow them down",
		"Press B, then T (Trench) and drag in front of the wall: small Hive units are slowed and large ones stopped. Or B, then N (Mine field) and drag a rectangle: each mine blows up once and rearms from shells.",
		"trench"],
	["9. Hear them dig",
		"Tunnelers dig under walls and surface inside. Press B, then E (Seismic sensor) and place it near the walls: it marks where a tunnel will come up, so your guns are ready.",
		"seismic"],
	["10. How to win",
		"The top left shows your goals. Quota: hold 10,000 ore in the Core at once; the deposit at the base holds 6,000, so mine others too. Conquest: destroy every Hive nest. Then leave, or keep mining: the landlord takes the quota and ore above it is yours, but if the Core falls you lose it all.",
		""],
	["11. After the battle",
		"When you leave or the Core falls, the battle report opens: resources over time, kills per weapon, structures lost per side of the Core. F7 shows it at any time. F1 shows this guide again. Good luck.",
		""],
]

var structures: Node
## The guide sits below the HUD's top left text.
var hud: Hud
var step := 0
## FULL_STEPS when true (the Tutorial), STEPS otherwise.
var full := false
var _start := {}
var _title: Label
var _text: Label
var _next: Button


func _ready() -> void:
	custom_minimum_size = Vector2(380, 0)
	var style := StyleBoxFlat.new()
	style.bg_color = Color(0, 0, 0, 0.78)
	style.border_color = Color(1.0, 0.85, 0.4)
	style.border_width_left = 3
	style.content_margin_left = 12
	style.content_margin_right = 12
	style.content_margin_top = 8
	style.content_margin_bottom = 8
	add_theme_stylebox_override("panel", style)
	var box := VBoxContainer.new()
	add_child(box)
	_title = Label.new()
	_title.add_theme_color_override("font_color", Color(1.0, 0.85, 0.4))
	_title.add_theme_font_size_override("font_size", 16)
	box.add_child(_title)
	_text = Label.new()
	_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_text.custom_minimum_size = Vector2(356, 0)
	_text.add_theme_font_size_override("font_size", 13)
	box.add_child(_text)
	var row := HBoxContainer.new()
	box.add_child(row)
	_next = Button.new()
	_next.text = "Next"
	_next.pressed.connect(_advance)
	row.add_child(_next)
	var skip := Button.new()
	skip.text = "Close (F1)"
	skip.pressed.connect(_finish)
	row.add_child(skip)
	visible = false


## Opens the guide after landing unless it was finished before.
func on_landed() -> void:
	var cfg := ConfigFile.new()
	if cfg.load(SAVE) == OK and bool(cfg.get_value("tutorial", "done", false)):
		return
	open(0)


## The Tutorial's longer guide, from the start.
func open_full() -> void:
	full = true
	open(0)


func _steps() -> Array:
	return FULL_STEPS if full else STEPS


func open(at: int) -> void:
	step = at
	_start = _counts()
	visible = true
	_show()


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if k and k.pressed and not k.echo and k.keycode == KEY_F1:
		if visible:
			visible = false
		else:
			open(step if step < _steps().size() - 1 else 0)
		get_viewport().set_input_as_handled()


func _process(_delta: float) -> void:
	if not visible:
		return
	position = Vector2(10, hud.top_end + 10.0)
	var goal: String = _steps()[step][2]
	if goal != "" and int(_counts().get(goal, 0)) > int(_start.get(goal, 0)):
		_advance()


func _advance() -> void:
	if step >= _steps().size() - 1:
		_finish()
		return
	step += 1
	_start = _counts()
	_show()


func _finish() -> void:
	visible = false
	var cfg := ConfigFile.new()
	cfg.set_value("tutorial", "done", true)
	cfg.save(SAVE)


func _show() -> void:
	var steps := _steps()
	_title.text = "%s   (%d/%d)" % [steps[step][0], step + 1, steps.size()]
	_text.text = steps[step][1]
	var goal: String = steps[step][2]
	_next.text = "Done" if step == steps.size() - 1 else ("Skip step" if goal != "" else "Next")
	reset_size()


## Built structures per tutorial goal.
func _counts() -> Dictionary:
	var out := {"drill": 0, "hub": 0, "gun": 0, "wall": 0, "trench": 0, "seismic": 0, "power": 0}
	if structures == null:
		return out
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		if not r.built:
			continue
		match r.kind:
			"drill_small", "drill_large", "crystal_drill":
				out.drill += 1
			"hub":
				out.hub += 1
			"machine_gun", "autocannon", "mortar", "lancer", "arc_projector", "heavy_cannon", "gatling", "flamethrower":
				out.gun += 1
			"wall":
				out.wall += 1
			"trench", "mine_field", "laser_field", "arc_field":
				out.trench += 1
			"seismic_sensor":
				out.seismic += 1
			"reactor", "solar_array", "wind_turbine":
				out.power += 1
	return out
