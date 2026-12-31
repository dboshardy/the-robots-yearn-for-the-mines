extends Control
## Title menu (at launch), pause menu (Esc or F10 during a battle) and the
## choice to leave or keep mining (when the battle is won).
## The battle is paused while the menu is open. `picked` names the button:
## mission, tutorial, choose_size, random:<size>, resume, leave, restart, title, quit.

signal picked(action: String)

const C_BG := Color(0.06, 0.065, 0.075, 0.92)
const C_TITLE := Color(1.0, 0.85, 0.4)
const C_TEXT := Color(0.94, 0.94, 0.94)
const C_MUTED := Color(0.65, 0.65, 0.68)

var battle: Battle
var mode := "title"
var _box: VBoxContainer
var _title: Label
var _sub: Label
var _buttons: VBoxContainer


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	var center := CenterContainer.new()
	center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	var panel := PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = C_BG
	sb.set_content_margin_all(28)
	sb.set_corner_radius_all(4)
	sb.border_color = C_TITLE
	sb.border_width_left = 3
	panel.add_theme_stylebox_override("panel", sb)
	center.add_child(panel)
	_box = VBoxContainer.new()
	_box.add_theme_constant_override("separation", 10)
	_box.custom_minimum_size = Vector2(420, 0)
	panel.add_child(_box)
	_title = Label.new()
	_title.add_theme_font_size_override("font_size", 30)
	_title.add_theme_color_override("font_color", C_TITLE)
	_box.add_child(_title)
	_sub = Label.new()
	_sub.add_theme_font_size_override("font_size", 14)
	_sub.add_theme_color_override("font_color", C_MUTED)
	_sub.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_box.add_child(_sub)
	_buttons = VBoxContainer.new()
	_buttons.add_theme_constant_override("separation", 8)
	_box.add_child(_buttons)
	visible = false


## Opens the menu in `title`, `size` (random map), `pause` or `won` mode and pauses the battle.
func open(as_mode: String) -> void:
	mode = as_mode
	for c in _buttons.get_children():
		c.queue_free()
	if mode == "title":
		_title.text = "The Robots Yearn for the Mines"
		_sub.text = "Land a mining colony, build a defense, and hold out against the Hive or the Ascendant."
		_add("First landing", "The first mission: pick a landing site, then meet the ore quota or destroy every Hive nest.", "mission")
		_add("Tutorial", "A guided battle with a long build time and small waves.", "tutorial")
		_add("Random map", "Hive or Ascendant, at random. Choose the map size next.", "choose_size")
		_add("Quit", "", "quit")
	elif mode == "size":
		_title.text = "Random map"
		_sub.text = "Choose a map size. The enemy is the Hive or the Ascendant, at random. Difficulty is set in the wave editor (F6)."
		for m in Battle.map_sizes():
			_add(String(m.key).capitalize(), "%d m wide, %d landing sites, quota %s ore." % [int(m.width), int(m.sites),
				ResourceBar.num(float(m.quota))], "random:" + String(m.key))
		_add("Back", "", "back")
	elif mode == "won":
		var s := battle.stats()
		var conquest := String(s.victory) == "conquest"
		_title.text = "Conquest" if conquest else "Quota met"
		_sub.text = ("Every %s is destroyed." % Aliens.full_nest(battle) if conquest else "The Core holds the %s ore the landlord takes." % ResourceBar.num(float(s.quota))) \
			+ " Leave now, or keep mining: ore above the quota is yours when you leave. If the Core falls, you lose it all."
		# First, so a key pressed as the menu opens does not leave.
		_add("Keep mining", "Leave later from the pause menu (Esc or F10).", "resume")
		_add_leave(s)
	else:
		_title.text = "Paused"
		var name := battle.mission_name() if battle else ""
		_sub.text = name if name != "" else "Seed %d" % (battle.seed() if battle else 0)
		_add("Resume", "Esc", "resume")
		var s := battle.stats() if battle else {}
		if not s.is_empty() and bool(s.can_leave):
			_add_leave(s)
		_add("Restart", "Start this battle again from the landing.", "restart")
		_add("Main menu", "", "title")
		_add("Quit", "", "quit")
	visible = true
	move_to_front()
	if battle:
		battle.set_paused(true)
	(_buttons.get_child(0) as Button).call_deferred("grab_focus")


func close() -> void:
	visible = false
	if battle:
		battle.set_paused(false)


func _add_leave(s: Dictionary) -> void:
	var over := maxf(float(s.ore) - float(s.quota), 0.0)
	var hint := "The landlord takes %s ore." % ResourceBar.num(floorf(minf(float(s.ore), float(s.quota))))
	_add("Leave with %s ore" % ResourceBar.num(floorf(over)), hint, "leave")


func _add(text: String, hint: String, action: String) -> void:
	var b := Button.new()
	b.text = text
	b.tooltip_text = hint
	b.custom_minimum_size = Vector2(0, 40)
	b.add_theme_font_size_override("font_size", 18)
	b.pressed.connect(func() -> void: _pick(action))
	_buttons.add_child(b)
	if hint != "" and mode in ["title", "size", "won"]:
		var l := Label.new()
		l.text = hint
		l.add_theme_font_size_override("font_size", 12)
		l.add_theme_color_override("font_color", C_MUTED)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		_buttons.add_child(l)


func _pick(action: String) -> void:
	if action in ["choose_size", "back"]:
		open("size" if action == "choose_size" else "title")
		return
	if action in ["resume", "mission", "leave"]:
		close()
	picked.emit(action)


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if not (k and k.pressed and not k.echo):
		return
	if visible and mode == "size" and k.keycode == KEY_ESCAPE:
		open("title")
		get_viewport().set_input_as_handled()
	elif visible and mode in ["pause", "won"] and (k.keycode == KEY_ESCAPE or k.keycode == KEY_F10):
		close()
		get_viewport().set_input_as_handled()
	elif visible:
		# Nothing under the menu takes keys while it is open.
		get_viewport().set_input_as_handled()


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), Color(0, 0, 0, 0.55))
