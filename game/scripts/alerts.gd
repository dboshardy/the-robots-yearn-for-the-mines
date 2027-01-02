extends Control
## Alerts and threat warnings over the battle view.
## - Alert log, left, above the minimap: wave launched, structure under
##   attack, structure or drill lost, crew killed. Each also pings the
##   minimap. Space moves the camera to the latest.
## - Wave warning, top center: the next wave due within WARN_S seconds, its
##   size and the direction it comes from.
## - Screen-edge arrows toward Hive groups in sight that are off screen (with
##   their count) and toward spawn nodes whose wave is due or just launched.

const WARN_S := 30.0
const LOG_LINES := 6
const LOG_LIFE := 25.0
const MERGE_S := 5.0
const ARROWS := 6

const C_WAVE := Color(1.0, 0.35, 0.3)
const C_ATTACK := Color(1.0, 0.7, 0.3)
const C_LOST := Color(1.0, 0.45, 0.4)
const C_CREW := Color(0.95, 0.6, 0.85)

const UNIT_NAMES := {1: "Walker", 2: "Crew member", 3: "Builder bot", 4: "Scout", 5: "Anti-swarm unit", 6: "Heavy walker"}
const STRUCT_NAMES := {
	"core": "Core", "wall": "Wall", "machine_gun": "Machine gun", "autocannon": "Autocannon",
	"mortar": "Mortar", "drill_large": "Large drill", "drill_small": "Small drill",
	"crystal_drill": "Crystal drill", "munitions_plant": "Munitions plant",
	"factory_small": "Small robotics factory", "conveyor": "Conveyor", "hub": "Hub",
	"depot": "Depot", "factory_medium": "Medium robotics factory",
	"factory_large": "Large robotics factory", "seismic_sensor": "Seismic sensor",
	"trench": "Trench", "mine_field": "Mine field",
	"laser_field": "Laser mine field", "arc_field": "Electric mine field",
	"reactor": "Nuclear reactor", "solar_array": "Solar array", "wind_turbine": "Wind turbine",
	"lancer": "Lancer", "arc_projector": "Arc projector", "heavy_cannon": "Heavy cannon",
	"gatling": "Gatling gun", "flamethrower": "Flamethrower",
}
const C_MINER := StructureLayer.OTHER
const C_TUNNEL := Color(1.0, 0.3, 0.2)

var battle: Battle
var camera: Camera3D
var rig: Node3D
var enabled := false

## {text, at: Vector3, color, time, count}, oldest first.
var entries: Array = []
## Wave launches per node position, to point arrows for a while after.
var _launched: Array = []


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE


func _now() -> float:
	return Time.get_ticks_msec() / 1000.0


## Adds an alert; one with the same text near the same spot within
## MERGE_S seconds counts up instead.
func add(text: String, at: Vector3, color: Color) -> void:
	var t := _now()
	for e in entries:
		if e.text == text and t - float(e.time) < MERGE_S and (e.at as Vector3).distance_to(at) < 100.0:
			e.count = int(e.count) + 1
			e.time = t
			e.at = at
			return
	entries.append({"text": text, "at": at, "color": color, "time": t, "count": 1})
	if entries.size() > 40:
		entries.pop_front()


## Alerts younger than `secs`, with their `age`.
func recent(secs: float) -> Array:
	var out := []
	var t := _now()
	for e in entries:
		var age := t - float(e.time)
		if age < secs:
			out.append({"at": e.at, "color": e.color, "age": age})
	return out


## Turns a core event (see Battle.take_events) into an alert.
func on_event(type: int, sub: int, at: Vector3, extra: float) -> void:
	match type:
		2:
			if UNIT_NAMES.has(sub):
				add("%s killed" % UNIT_NAMES[sub], at, C_CREW)
		3:
			var name: String = Battle.struct_kind_name(sub)
			if name in ["drill_small", "drill_large", "crystal_drill"]:
				add("Drill lost", at, C_LOST)
			elif name == "conveyor":
				add("Conveyor wrecked", at, C_LOST)
			else:
				add("%s destroyed" % STRUCT_NAMES.get(name, name), at, C_LOST)
		7:
			var n := int(extra)
			if sub == 1:
				add("Wave launched at another miner: %d %s unit%s" % [n, Aliens.name_of(battle), "" if n == 1 else "s"], at, C_MINER)
				return
			add("Wave launched: %d %s unit%s %s" % [n, Aliens.name_of(battle), "" if n == 1 else "s", _direction(at)], at, C_WAVE)
			_launched.append({"at": at, "time": _now()})
		8:
			var name: String = Battle.struct_kind_name(sub)
			add("%s under attack" % STRUCT_NAMES.get(name, name), at, C_ATTACK)
		10:
			add("Tunnel detected: surfaces in %d s" % roundi(extra), at, C_TUNNEL)
		11:
			add("Tunnel opened: %d Hive units" % int(extra), at, C_TUNNEL)
		12:
			add("Tunnel collapsed", at, Color(0.5, 1.0, 0.6))
		16:
			var text := "%s attack by the shortest path again" % Aliens.name_of(battle)
			if sub == 1:
				text = "%s: next waves go around the defenses" % Aliens.name_of(battle)
			elif sub == 2:
				text = "%s surge" % Aliens.name_of(battle)
			if extra > 1.0:
				text += ", next waves x%.1f" % extra
			add(text, at, C_WAVE)
		17:
			add("Another miner's base found", at, C_MINER)
		19:
			var n := int(extra)
			add("Another miner attacks: %d unit%s %s" % [n, "" if n == 1 else "s", _direction(at)], at, C_ATTACK)
		18:
			var n := int(extra)
			add("Another miner's Core destroyed: %d structure%s yours" % [n, " is" if n == 1 else "s are"], at, Color(0.5, 1.0, 0.6))
		13:
			var left := int(extra)
			var what := Aliens.full_nest(battle)
			add("%s destroyed: %d left" % [what, left] if left > 0 else "Last %s destroyed" % what, at, Color(0.5, 1.0, 0.6))


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if enabled and k and k.pressed and not k.echo and k.keycode == KEY_SPACE and not entries.is_empty():
		var at: Vector3 = entries.back().at
		rig.position = Vector3(at.x, rig.position.y, at.z)
		get_viewport().set_input_as_handled()


## True while the colony is short of power (one alert per shortage).
var _short := false


func _check_power() -> void:
	var s := battle.stats() if battle else {}
	if s.is_empty() or not enabled:
		return
	var share: PackedFloat32Array = s.power_share
	# Conveyors losing speed alone is shown in the top bar only.
	var short := minf(share[0], share[1]) < 0.995
	if short and not _short and rig:
		add("Power short: %s, build a generator (V, G)" % ("energy weapons and production slowed" if share[0] < 0.995 else "production slowed"),
			rig.home, Color(1.0, 0.45, 0.35))
	_short = short


func _process(_delta: float) -> void:
	_check_power()
	if enabled:
		queue_redraw()


## "from the north-east" for a point, seen from the Core. North is -z.
func _direction(at: Vector3) -> String:
	var d := Vector2(at.x - rig.home.x, at.z - rig.home.z)
	return "from the %s" % _compass(atan2(d.y, d.x))


func _compass(bearing: float) -> String:
	var names := ["east", "south-east", "south", "south-west", "west", "north-west", "north", "north-east"]
	var k := posmod(roundi(bearing / (PI / 4.0)), 8)
	return names[k]


func _draw() -> void:
	if not enabled or battle == null or camera == null:
		return
	var font := get_theme_default_font()
	_draw_warning(font)
	_draw_arrows(font)
	_draw_log(font)


func _draw_warning(font: Font) -> void:
	var s := battle.stats()
	if s.is_empty() or not bool(s.spawning):
		return
	var soon := {}
	# Waves at other miners need no warning.
	var threats: Array = battle.threats().filter(func(t): return bool(t.at_player))
	for t in threats:
		if float(t.next_wave_s) < WARN_S and (soon.is_empty() or float(t.next_wave_s) < float(soon.next_wave_s)):
			soon = t
	if soon.is_empty():
		return
	var total := 0
	for t in threats:
		if absf(float(t.next_wave_s) - float(soon.next_wave_s)) < 2.0:
			total += int(t.next_size)
	var text := "Wave in %d s: %d %s units from the %s" % [ceili(float(soon.next_wave_s)), total, Aliens.name_of(battle), _compass(float(soon.bearing))]
	if not bool(soon.seen):
		text += " (send a scout to pin it down)"
	var tw := font.get_string_size(text, HORIZONTAL_ALIGNMENT_LEFT, -1, 17).x
	var at := Vector2((size.x - tw) * 0.5, 120)
	draw_rect(Rect2(at - Vector2(12, 22), Vector2(tw + 24, 32)), Color(0.25, 0, 0, 0.8))
	draw_string(font, at, text, HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Color(1.0, 0.6, 0.5))


## Arrows at the screen edge toward things off screen.
func _draw_arrows(font: Font) -> void:
	var marks := []
	var groups := battle.hive_groups()
	for i in mini(groups.size(), ARROWS):
		var g := groups[i]
		marks.append([Vector3(g.x, battle.height_at(g.x, g.y), g.y), "%d" % int(g.z), C_WAVE])
	var t := _now()
	_launched = _launched.filter(func(l): return t - float(l.time) < 20.0)
	for th in battle.threats():
		if not bool(th.at_player):
			continue
		var due: bool = float(th.next_wave_s) < WARN_S
		var fresh := false
		for l in _launched:
			if Vector2(l.at.x, l.at.z).distance_to(Vector2(th.x, th.z)) < 5.0:
				fresh = true
		if not (due or fresh):
			continue
		var p := Vector3(th.x, 0, th.z)
		if not bool(th.seen):
			# Only the direction is known.
			p = rig.home + Vector3(cos(float(th.bearing)), 0, sin(float(th.bearing))) * 200.0
		marks.append([p, "wave" if due else "", C_ATTACK])
	var vp := size
	var center := vp * 0.5
	var inner := Rect2(Vector2(40, 90), vp - Vector2(80, 200))
	for m in marks:
		var w: Vector3 = m[0]
		var behind := camera.is_position_behind(w)
		var sp := camera.unproject_position(w)
		if not behind and inner.has_point(sp):
			continue
		var d := (sp - center)
		if behind:
			d = -d
		if d.length() < 1.0:
			continue
		d = d.normalized()
		# Where the ray from the center leaves the inner rectangle.
		var kx := (inner.size.x * 0.5) / maxf(absf(d.x), 1e-4)
		var kz := (inner.size.y * 0.5) / maxf(absf(d.y), 1e-4)
		var e := inner.get_center() + d * minf(kx, kz)
		var side := Vector2(-d.y, d.x)
		var col: Color = m[2]
		draw_colored_polygon(PackedVector2Array([e + d * 14.0, e - d * 6.0 + side * 9.0, e - d * 6.0 - side * 9.0]), col)
		if m[1] != "":
			var lp := e - d * 26.0 - Vector2(24, -5)
			draw_rect(Rect2(lp + Vector2(4, -14), Vector2(40, 19)), Color(0, 0, 0, 0.7))
			draw_string(font, lp, m[1], HORIZONTAL_ALIGNMENT_CENTER, 48, 14, col)


func _draw_log(font: Font) -> void:
	var t := _now()
	var shown := []
	for i in range(entries.size() - 1, -1, -1):
		var e: Dictionary = entries[i]
		if t - float(e.time) > LOG_LIFE:
			break
		shown.append(e)
		if shown.size() >= LOG_LINES:
			break
	if shown.is_empty():
		return
	var y0 := size.y - 210.0 - 46.0 - 12.0
	for i in shown.size():
		var e: Dictionary = shown[i]
		var age := t - float(e.time)
		var a := clampf((LOG_LIFE - age) / 5.0, 0.0, 1.0)
		var text: String = e.text if int(e.count) == 1 else "%s (x%d)" % [e.text, int(e.count)]
		if i == 0:
			text += "   Space: go there"
		var y := y0 - i * 20.0
		var tw := font.get_string_size(text, HORIZONTAL_ALIGNMENT_LEFT, -1, 14).x
		draw_rect(Rect2(Vector2(10, y - 15), Vector2(tw + 16, 20)), Color(0, 0, 0, 0.6 * a))
		var c: Color = e.color
		draw_string(font, Vector2(18, y), text, HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Color(c.r, c.g, c.b, a))
