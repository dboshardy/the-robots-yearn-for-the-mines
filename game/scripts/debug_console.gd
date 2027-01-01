class_name DebugConsole
extends PanelContainer
## Admin and debug commands. Toggle with ` (backquote). Type `help`.

signal restart_requested(threads: int)

var battle: Battle
var _log := RichTextLabel.new()
var _line := LineEdit.new()

const HELP := """Commands:
  help                         this list
  spawn <kind> <count> [x z] [spread]   kinds: drone, walker, crew, builder_bot, scout, anti_swarm, heavy_walker,
                                        breacher, warrior, tunneler, strider, colossus
  land <n>                     land at site n (1-based)
  debug on|off                 debug mode: endless resources, instant builds (F8)
  fortress                     milestone 2 test base: wall ring, guns never run dry
  wave <count>                 a wave of drones now, split over the spawn nodes
  ascendant <n> [c]            Ascendant wave now: n striders and c colossi, split over the spawn nodes
  testgun <kind> [ammo]        milestone 7 test: one built gun toward the nearest nest, guns never run dry;
                               ammo: standard, chain, exploding, incendiary
  testline mg|energy           milestone 6 test: 5 machine guns toward the nearest nest; energy adds 2 lancers,
                               2 arc projectors and a heavy cannon (all built, guns never run dry)
  nextwave <seconds>           move the next scheduled wave to that many seconds from now
  difficulty <name>            sentry: off, easiest, easy, normal, hard, hardest
  tactic direct|flank|surge    the Hive changes its attack now: shortest path, a way around the base, larger waves
  escalate <minutes> [factor]  spawning grows by factor (default 1.5) every that many game minutes; 0 turns it off
  stress <count>               remove all Hive, then wave <count>
  spawning on|off              scheduled spawning (trickle and waves)
  kill hive|colony             remove every unit of a side
  speed 1|2|3                  game speed
  threads <n>                  restart the battle with n worker threads (0 = default)
  clear                        clear this log"""


func _ready() -> void:
	visible = false
	anchor_left = 0.0
	anchor_right = 1.0
	offset_left = 12
	offset_right = -12
	offset_top = 12
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.02, 0.03, 0.04, 0.85)
	sb.set_content_margin_all(8)
	add_theme_stylebox_override("panel", sb)
	var box := VBoxContainer.new()
	add_child(box)
	_log.custom_minimum_size = Vector2(0, 220)
	_log.scroll_following = true
	_log.add_theme_font_size_override("normal_font_size", 14)
	box.add_child(_log)
	_line.placeholder_text = "type a command, Enter to run, ` to close"
	_line.text_submitted.connect(_on_submit)
	box.add_child(_line)
	print_line("Debug console. Type help.")


func toggle() -> void:
	visible = not visible
	if visible:
		_line.grab_focus()
		_line.clear()
	else:
		_line.release_focus()


func print_line(text: String) -> void:
	_log.append_text(text + "\n")


func _input(event: InputEvent) -> void:
	# Close with the same key while the line edit has focus.
	if visible and event is InputEventKey and event.pressed and event.keycode == KEY_QUOTELEFT:
		toggle()
		get_viewport().set_input_as_handled()


func _on_submit(text: String) -> void:
	_line.clear()
	if text.strip_edges() == "":
		return
	print_line("> " + text)
	print_line(run(text))


## Runs one command and returns what to print. Also used by launch arguments.
func run(text: String) -> String:
	var a := text.strip_edges().split(" ", false)
	if a.is_empty():
		return ""
	match a[0]:
		"help":
			return HELP
		"clear":
			_log.clear()
			return ""
		"spawn":
			if a.size() < 3:
				return "usage: spawn <kind> <count> [x z] [spread]"
			var x := float(a[3]) if a.size() > 4 else 0.0
			var z := float(a[4]) if a.size() > 4 else 0.0
			var spread := float(a[5]) if a.size() > 5 else 4.0 + sqrt(float(a[2]))
			if not battle.spawn(a[1], x, z, int(a[2]), spread):
				return "unknown kind %s (drone, breacher, warrior, tunneler, strider, colossus, walker, crew, builder_bot, scout, anti_swarm, heavy_walker)" % a[1]
			return "spawned %d %s" % [int(a[2]), a[1]]
		"land":
			if a.size() < 2:
				return "usage: land <n>"
			battle.land(int(a[1]) - 1)
			return "landing at site %d" % int(a[1])
		"debug":
			if a.size() < 2 or not a[1] in ["on", "off"]:
				return "usage: debug on|off"
			battle.set_debug(a[1] == "on")
			return "debug mode %s" % a[1]
		"fortress":
			battle.fortress()
			return "fortress built"
		"wave":
			if a.size() < 2:
				return "usage: wave <count>"
			battle.wave(int(a[1]))
			return "wave of %d %s" % [int(a[1]), "striders" if Aliens.ascendant(battle) else "drones"]
		"testgun":
			if a.size() < 2:
				return "usage: testgun <kind> [standard|chain|exploding|incendiary]"
			var ammo := ["standard", "chain", "exploding", "incendiary"].find(a[2] if a.size() > 2 else "standard")
			if ammo < 0 or not battle.test_gun(a[1], ammo):
				return "no gun kind %s or ammunition %s" % [a[1], a[2] if a.size() > 2 else ""]
			return "test gun: %s, %s" % [a[1], ["standard", "chain shot", "exploding shot", "incendiary"][ammo]]
		"testline":
			var energy := a.size() > 1 and a[1] == "energy"
			battle.test_line(energy)
			return "test line: machine guns%s" % (", lancers, arc projectors, heavy cannon" if energy else "")
		"ascendant":
			if a.size() < 2:
				return "usage: ascendant <striders> [colossi]"
			var spots := battle.nests()
			if spots.is_empty():
				return "no spawn nodes (land first)"
			var n := int(a[1])
			var c := int(a[2]) if a.size() > 2 else 0
			for k in spots.size():
				var p := spots[k]
				var ns := n / spots.size() + (1 if k < n % spots.size() else 0)
				var nc := c / spots.size() + (1 if k < c % spots.size() else 0)
				if ns > 0:
					battle.spawn("strider", p.x, p.y, ns, 4.0 + ns)
				if nc > 0:
					battle.spawn("colossus", p.x, p.y, nc, 5.0 + nc)
			return "Ascendant wave: %d striders, %d colossi" % [n, c]
		"difficulty":
			if a.size() < 2 or not battle.set_difficulty(a[1]):
				return "usage: difficulty off|easiest|easy|normal|hard|hardest"
			return "difficulty %s" % a[1]
		"tactic":
			if a.size() < 2 or not battle.hive_tactic(a[1]):
				return "usage: tactic direct|flank|surge"
			return "Hive tactic: %s" % a[1]
		"escalate":
			if a.size() < 2:
				return "usage: escalate <minutes> [factor]"
			var f := float(a[2]) if a.size() > 2 else 1.5
			battle.set_escalation(float(a[1]), f)
			if float(a[1]) <= 0.0:
				return "escalation off"
			return "spawning x%s every %s min" % [String.num(f, 2), a[1]]
		"nextwave":
			if a.size() < 2:
				return "usage: nextwave <seconds>"
			battle.wave_in(float(a[1]))
			return "next wave in %d s" % int(a[1])
		"stress":
			if a.size() < 2:
				return "usage: stress <count>"
			battle.kill_team("hive")
			battle.wave(int(a[1]))
			return "stress test: %d drones" % int(a[1])
		"spawning":
			if a.size() < 2 or not a[1] in ["on", "off"]:
				return "usage: spawning on|off"
			battle.set_spawning(a[1] == "on")
			return "scheduled spawning %s" % a[1]
		"kill":
			if a.size() < 2 or not battle.kill_team(a[1]):
				return "usage: kill hive|colony"
			return "removed %s units" % a[1]
		"speed":
			if a.size() < 2:
				return "usage: speed 1|2|3"
			battle.set_speed(int(a[1]))
			return "speed %dx" % clampi(int(a[1]), 1, 3)
		"threads":
			var n := int(a[1]) if a.size() > 1 else 0
			restart_requested.emit(n)
			return "restarted with %d worker threads" % (n if n > 0 else Battle.default_threads())
	return "unknown command %s; type help" % a[0]
