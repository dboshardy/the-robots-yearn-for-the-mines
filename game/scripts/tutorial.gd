extends PanelContainer
## Guided first expansion: a panel at the top left that walks through
## mining, pushing out with a hub, arming it and walling it. Each step ends
## when the game sees it done. It opens after the first landing until it has
## been finished or skipped once; F1 shows or hides it.

const SAVE := "user://tutorial.cfg"

## [title, text, what finishes it ("" = the Next button)].
const STEPS := [
	["Expand your defense",
		"Ore pays for everything and the Core stores it. Conveyors carry ore, crystals and shells between buildings. A site joined to the Core by conveyor builds from the Core's store, however far out it is.",
		""],
	["1. Mine more ore",
		"Press V, then S (Small drill), and click on an ore deposit: the orange rocks in a brown ring. Keep Tab on Auto: a conveyor to the nearest building is laid with it.",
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
		"Repeat: hub, guns, walls, each joined by conveyor. Two conveyors that cross and carry the same items join through a hub; others bridge over. Depots (B, D) hold ore far out. Hold 10,000 ore at once to win. F1 shows this guide again.",
		""],
]

var structures: Node
var step := 0
var _start := {}
var _title: Label
var _text: Label
var _next: Button


func _ready() -> void:
	position = Vector2(10, 70)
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
			open(step if step < STEPS.size() - 1 else 0)
		get_viewport().set_input_as_handled()


func _process(_delta: float) -> void:
	if not visible:
		return
	var goal: String = STEPS[step][2]
	if goal != "" and int(_counts().get(goal, 0)) > int(_start.get(goal, 0)):
		_advance()


func _advance() -> void:
	if step >= STEPS.size() - 1:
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
	_title.text = "%s   (%d/%d)" % [STEPS[step][0], step + 1, STEPS.size()]
	_text.text = STEPS[step][1]
	var goal: String = STEPS[step][2]
	_next.text = "Done" if step == STEPS.size() - 1 else ("Skip step" if goal != "" else "Next")
	reset_size()


## Built structures per tutorial goal.
func _counts() -> Dictionary:
	var out := {"drill": 0, "hub": 0, "gun": 0, "wall": 0}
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
			"machine_gun", "autocannon", "mortar":
				out.gun += 1
			"wall":
				out.wall += 1
	return out
