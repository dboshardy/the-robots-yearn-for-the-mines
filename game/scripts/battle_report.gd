extends Control
## Battle report (F7, and on its own when the battle ends): the outcome,
## time and wave reached; curves over the battle for the Core's store,
## ammunition made and fired per minute, and units on each side; Hive units
## killed per weapon; structures lost per sector around the Core; Colony
## units lost. Hover a curve for its values at that time. Esc or F7 closes
## it; R (after the end) starts a new battle.

signal restart_requested

const C_BG := Color(0.07, 0.075, 0.085, 0.97)
const C_PANEL := Color(0.11, 0.115, 0.13)
const C_GRID := Color(1, 1, 1, 0.08)
const C_TEXT := Color(0.937, 0.937, 0.937)  # #efefef
const C_MUTED := Color(0.612, 0.612, 0.612)  # #9c9c9c
# Categorical slots 1 and 2 for a dark surface (blue, orange), in that order.
const C_S1 := Color("#338ced")
const C_S2 := Color("#e76624")
const KIND_NAMES := {
	"drone": "Drones", "breacher": "Breachers", "warrior": "Warriors", "tunneler": "Tunnelers",
	"strider": "Striders", "colossus": "Colossi",
	"nest": "Nests", "gate": "Gates", "walker": "Walkers", "crew": "Crew", "builder_bot": "Builder bots",
	"scout": "Scouts", "anti_swarm": "Anti-swarm units", "heavy_walker": "Heavy walkers",
}

var battle: Battle
## Set by the HUD's owner: the HUD hides its end panels while this shows.
var hud: Control
var _r := {}
var _shown_end := false
var _charts: Array = []  # [rect, title, series names, series arrays, unit]


func _ready() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	visible = false


func reset() -> void:
	_shown_end = false
	visible = false


func toggle() -> void:
	visible = not visible
	if visible:
		_open()


func _process(_delta: float) -> void:
	if battle == null:
		return
	if visible:
		# Cover the screen: a Control under a CanvasLayer does not take the
		# viewport size from its anchors alone.
		var vs := get_viewport_rect().size
		if size != vs:
			position = Vector2.ZERO
			size = vs
		# Refresh twice a second while open.
		if Engine.get_process_frames() % 30 == 0:
			_refresh()
		queue_redraw()
	elif not _shown_end:
		var s := battle.stats()
		if not s.is_empty() and (bool(s.left) or bool(s.defeated)):
			_shown_end = true
			visible = true
			_open()


## Drawn above the other panels on the same layer.
func _open() -> void:
	move_to_front()
	_refresh()


func _refresh() -> void:
	_r = battle.report()
	queue_redraw()


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if not (k and k.pressed and not k.echo):
		return
	if k.keycode == KEY_F7 or (visible and k.keycode == KEY_ESCAPE):
		toggle()
		get_viewport().set_input_as_handled()
	elif visible and k.keycode == KEY_R and bool(_r.get("ended", false)):
		visible = false
		restart_requested.emit()
		get_viewport().set_input_as_handled()


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouseMotion:
		queue_redraw()


# --- Drawing ---------------------------------------------------------------

func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), Color(0, 0, 0, 0.5))
	if _r.is_empty() or size.x < 600.0 or size.y < 400.0:
		return
	var font := get_theme_default_font()
	var w := minf(size.x - 40.0, 1240.0)
	var h := minf(size.y - 40.0, 800.0)
	var box := Rect2((size - Vector2(w, h)) * 0.5, Vector2(w, h))
	draw_rect(box, C_BG)
	var x0 := box.position.x + 24.0
	var y := box.position.y + 40.0
	draw_string(font, Vector2(x0, y), _headline(), HORIZONTAL_ALIGNMENT_LEFT, -1, 26, C_TEXT)
	var dur := int(_r.duration_s)
	var sub := "%d:%02d since landing    Wave %d reached" % [dur / 60, dur % 60, int(_r.wave)]
	if bool(_r.left):
		sub += "    Landlord took %s ore    You keep %s ore" % [ResourceBar.num(floorf(_r.delivered)), ResourceBar.num(floorf(_r.kept))]
	draw_string(font, Vector2(x0, y + 26.0), sub, HORIZONTAL_ALIGNMENT_LEFT, -1, 16, C_MUTED)
	var keys := "R new battle    Esc or F7 close" if bool(_r.ended) else "Esc or F7 close"
	draw_string(font, Vector2(box.end.x - 24.0 - 260.0, y), keys, HORIZONTAL_ALIGNMENT_RIGHT, 260, 15, C_MUTED)

	# Three curves on the left, two bar charts and a list on the right.
	var top := y + 50.0
	var left_w := w * 0.58
	var ch := (box.end.y - top - 24.0 - 2 * 14.0) / 3.0
	var cols := _columns()
	_charts.clear()
	_line_chart(font, Rect2(x0, top, left_w, ch), "Core's store", ["Ore", "Crystals"],
		[cols[1], cols[2]], cols[0])
	_line_chart(font, Rect2(x0, top + ch + 14.0, left_w, ch), "Ammunition per minute (rounds)",
		["Made", "Fired"], [cols[5], cols[6]], cols[0])
	_line_chart(font, Rect2(x0, top + 2.0 * (ch + 14.0), left_w, ch), "Units", ["Colony", "Hive"],
		[cols[7], cols[8]], cols[0])
	var rx := x0 + left_w + 24.0
	var rw := box.end.x - 24.0 - rx
	var kh := (box.end.y - top - 24.0) * 0.42
	_kills(font, Rect2(rx, top, rw, kh))
	var sh := (box.end.y - top - 24.0) * 0.36
	_sectors(font, Rect2(rx, top + kh + 14.0, rw, sh))
	_colony_lost(font, Rect2(rx, top + kh + sh + 28.0, rw, box.end.y - 24.0 - (top + kh + sh + 28.0)))
	_hover(font)


func _headline() -> String:
	if bool(_r.defeated):
		return "Defeat: the Core was destroyed"
	if bool(_r.won):
		var how := "Conquest" if String(_r.victory) == "conquest" else "Quota met"
		return "Victory: %s" % how if bool(_r.left) else "%s, still mining" % how
	return "Battle report so far"


## Samples split into columns: t, ore, crystals, ammo, mined, made, fired,
## colony, hive.
func _columns() -> Array:
	var n := Battle.REPORT_FLOATS
	var f: PackedFloat32Array = _r.samples
	var cols := []
	for c in n:
		cols.append(PackedFloat32Array())
	for i in range(0, f.size(), n):
		for c in n:
			cols[c].append(f[i + c])
	return cols


func _panel(font: Font, r: Rect2, title: String) -> Rect2:
	draw_rect(r, C_PANEL)
	draw_string(font, r.position + Vector2(10, 20), title, HORIZONTAL_ALIGNMENT_LEFT, -1, 15, C_TEXT)
	return Rect2(r.position + Vector2(10, 30), r.size - Vector2(20, 40))


func _line_chart(font: Font, r: Rect2, title: String, names: Array, series: Array,
		t: PackedFloat32Array) -> void:
	var area := _panel(font, r, title)
	# Legend, top right of the panel.
	var lx := r.end.x - 10.0
	for k in range(names.size() - 1, -1, -1):
		var label: String = names[k]
		var tw := font.get_string_size(label, HORIZONTAL_ALIGNMENT_LEFT, -1, 13).x
		lx -= tw
		draw_string(font, Vector2(lx, r.position.y + 20), label, HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
		lx -= 16.0
		draw_line(Vector2(lx, r.position.y + 15), Vector2(lx + 12, r.position.y + 15), _color(k), 2.0)
		lx -= 12.0
	# Plot area leaves room for the y labels on the left and time below.
	var plot := Rect2(area.position + Vector2(44, 0), area.size - Vector2(44, 18))
	var top := 1.0
	for s in series:
		for v in s:
			top = maxf(top, v)
	# Four grid steps of a round size.
	top = _nice(top / 4.0) * 4.0
	for g in 5:
		var gy := plot.end.y - plot.size.y * g / 4.0
		draw_line(Vector2(plot.position.x, gy), Vector2(plot.end.x, gy), C_GRID, 1.0)
		draw_string(font, Vector2(area.position.x, gy + 4), _short(top * g / 4.0),
			HORIZONTAL_ALIGNMENT_RIGHT, 38, 11, C_MUTED)
	var t_end := t[t.size() - 1] if t.size() > 0 else 1.0
	t_end = maxf(t_end, 60.0)
	for m in _time_ticks(t_end):
		var gx: float = plot.position.x + plot.size.x * float(m) / t_end
		draw_string(font, Vector2(gx - 20, plot.end.y + 15), "%d:%02d" % [int(m) / 60, int(m) % 60],
			HORIZONTAL_ALIGNMENT_CENTER, 40, 11, C_MUTED)
	_charts.append([plot, title, names, series, t, top, t_end])
	if t.size() < 2:
		draw_string(font, plot.position + Vector2(0, plot.size.y * 0.5), "Not enough time yet",
			HORIZONTAL_ALIGNMENT_CENTER, plot.size.x, 13, C_MUTED)
		return
	for k in series.size():
		var s: PackedFloat32Array = series[k]
		var pts := PackedVector2Array()
		for i in s.size():
			pts.append(Vector2(plot.position.x + plot.size.x * t[i] / t_end,
				plot.end.y - plot.size.y * clampf(s[i] / top, 0.0, 1.0)))
		draw_polyline(pts, _color(k), 2.0, true)


func _kills(font: Font, r: Rect2) -> void:
	var area := _panel(font, r, "Hive units killed, by weapon")
	var kills: Dictionary = _r.kills
	if kills.is_empty():
		draw_string(font, area.position + Vector2(0, 20), "None yet", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
		return
	var top := 1
	for k in kills:
		top = maxi(top, int(kills[k]))
	var rows := mini(kills.size(), 8)
	var rh := minf(area.size.y / rows, 26.0)
	var label_w := 120.0
	var bar_w := area.size.x - label_w - 50.0
	var i := 0
	for k in kills:
		if i >= rows:
			break
		var n := int(kills[k])
		var y := area.position.y + i * rh
		draw_string(font, Vector2(area.position.x, y + rh * 0.5 + 5), String(k).capitalize(),
			HORIZONTAL_ALIGNMENT_LEFT, label_w - 6, 13, C_TEXT)
		var bw := maxf(2.0, bar_w * n / top)
		_bar(Rect2(area.position.x + label_w, y + rh * 0.2, bw, rh * 0.6), C_S1)
		draw_string(font, Vector2(area.position.x + label_w + bw + 6, y + rh * 0.5 + 5), str(n),
			HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
		i += 1


## Structures and conveyors lost per sector: a stacked bar per sector.
func _sectors(font: Font, r: Rect2) -> void:
	var area := _panel(font, r, "Lost per sector around the Core")
	# Legend.
	var lx := r.end.x - 10.0
	for k in [1, 0]:
		var label: String = ["Structures", "Conveyors"][k]
		var tw := font.get_string_size(label, HORIZONTAL_ALIGNMENT_LEFT, -1, 13).x
		lx -= tw
		draw_string(font, Vector2(lx, r.position.y + 20), label, HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
		lx -= 16.0
		draw_rect(Rect2(lx, r.position.y + 10, 10, 10), _color(k))
		lx -= 12.0
	var a: PackedInt32Array = _r.lost_by_sector
	var b: PackedInt32Array = _r.belts_lost_by_sector
	var names: PackedStringArray = _r.sectors
	var top := 1
	for k in a.size():
		top = maxi(top, a[k] + b[k])
	var n := a.size()
	if top == 1 and a[0] + b[0] <= 1:
		var any := false
		for k in n:
			any = any or a[k] + b[k] > 0
		if not any:
			draw_string(font, area.position + Vector2(0, 20), "None lost", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
	var slot := area.size.x / n
	var base := area.end.y - 16.0
	var hmax := area.size.y - 34.0
	for k in n:
		var x := area.position.x + slot * k + slot * 0.2
		var bw := slot * 0.6
		var ha := hmax * a[k] / top
		var hb := hmax * b[k] / top
		if a[k] > 0:
			_bar(Rect2(x, base - ha, bw, ha), C_S1)
		if b[k] > 0:
			# 2 px surface gap between stacked segments.
			_bar(Rect2(x, base - ha - hb - (2.0 if a[k] > 0 else 0.0), bw, hb), C_S2)
		if a[k] + b[k] > 0:
			draw_string(font, Vector2(x - 10, base - ha - hb - 8), str(a[k] + b[k]),
				HORIZONTAL_ALIGNMENT_CENTER, bw + 20, 12, C_MUTED)
		var short := _abbrev(names[k])
		draw_string(font, Vector2(x - 10, base + 14), short, HORIZONTAL_ALIGNMENT_CENTER, bw + 20, 12, C_MUTED)
	draw_line(Vector2(area.position.x, base), Vector2(area.end.x, base), C_GRID, 1.0)


func _colony_lost(font: Font, r: Rect2) -> void:
	var area := _panel(font, r, "Colony units lost")
	var lost: Dictionary = _r.colony_lost
	var killed: Dictionary = _r.hive_killed
	var line := ""
	for k in lost:
		line += "%s %d    " % [KIND_NAMES.get(k, k), int(lost[k])]
	if line == "":
		line = "None"
	draw_string(font, area.position + Vector2(0, 16), line, HORIZONTAL_ALIGNMENT_LEFT, area.size.x, 13, C_TEXT)
	var hive := ""
	for k in killed:
		hive += "%s %d    " % [KIND_NAMES.get(k, k), int(killed[k])]
	draw_string(font, area.position + Vector2(0, 40), "Hive killed:", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, C_MUTED)
	draw_string(font, area.position + Vector2(0, 58), hive if hive != "" else "None",
		HORIZONTAL_ALIGNMENT_LEFT, area.size.x, 13, C_TEXT)


## Crosshair and values on the curve under the mouse.
func _hover(font: Font) -> void:
	var m := get_local_mouse_position()
	for c in _charts:
		var plot: Rect2 = c[0]
		if plot.size.x <= 0.0 or plot.size.y <= 0.0 or not plot.grow(4).has_point(m):
			continue
		var t: PackedFloat32Array = c[4]
		if t.size() < 2:
			return
		var t_end: float = c[6]
		var at := clampf((m.x - plot.position.x) / plot.size.x, 0.0, 1.0) * t_end
		# Nearest sample.
		var best := 0
		for i in t.size():
			if absf(t[i] - at) < absf(t[best] - at):
				best = i
		var x := plot.position.x + plot.size.x * t[best] / t_end
		draw_line(Vector2(x, plot.position.y), Vector2(x, plot.end.y), Color(1, 1, 1, 0.35), 1.0)
		var lines := ["%d:%02d" % [int(t[best]) / 60, int(t[best]) % 60]]
		var series: Array = c[3]
		var names: Array = c[2]
		var top: float = c[5]
		for k in series.size():
			var v: float = (series[k] as PackedFloat32Array)[best]
			lines.append("%s  %s" % [names[k], _short(v)])
			var y := plot.end.y - plot.size.y * clampf(v / top, 0.0, 1.0)
			draw_circle(Vector2(x, y), 5.0, C_BG)
			draw_circle(Vector2(x, y), 4.0, _color(k))
		var tw := 0.0
		for l in lines:
			tw = maxf(tw, font.get_string_size(l, HORIZONTAL_ALIGNMENT_LEFT, -1, 13).x)
		var bx := x + 12.0 if x + 12.0 + tw + 16.0 < plot.end.x else x - 12.0 - tw - 16.0
		var tip := Rect2(bx, plot.position.y + 4, tw + 16, 8 + lines.size() * 18)
		draw_rect(tip, Color(0, 0, 0, 0.85))
		for i in lines.size():
			draw_string(font, tip.position + Vector2(8, 18 + i * 18), lines[i], HORIZONTAL_ALIGNMENT_LEFT, -1, 13,
				C_TEXT if i == 0 else C_MUTED)
		return


func _bar(r: Rect2, color: Color) -> void:
	# Rounded data end: a 2 px radius look on small bars.
	draw_rect(r, color)


func _color(k: int) -> Color:
	return C_S1 if k == 0 else C_S2


static func _abbrev(name: String) -> String:
	var parts := name.split("-")
	var out := ""
	for p in parts:
		out += p.substr(0, 1).to_upper()
	return out


## A round axis top at or above `v`.
static func _nice(v: float) -> float:
	var p := pow(10.0, floorf(log(v) / log(10.0)))
	for m in [1.0, 2.0, 2.5, 5.0, 10.0]:
		if v <= m * p:
			return m * p
	return 10.0 * p


static func _short(v: float) -> String:
	if v >= 10000.0:
		return "%.0fk" % (v / 1000.0)
	if v >= 1000.0:
		return "%.1fk" % (v / 1000.0)
	if v < 10.0 and absf(v - roundf(v)) > 0.01:
		return "%.1f" % v
	return str(roundi(v))


## Times for the x-axis labels: about five, on whole minutes.
static func _time_ticks(t_end: float) -> Array:
	var step := 60.0
	for s in [60.0, 120.0, 300.0, 600.0, 900.0, 1800.0]:
		step = s
		if t_end / s <= 6.0:
			break
	var out := []
	var m := 0.0
	while m <= t_end:
		out.append(m)
		m += step
	return out
