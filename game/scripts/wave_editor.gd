extends Control
## Wave curve editor (F6). A curve is a row of bars over a length of game
## time, like an equalizer: each bar is the supply every wave in its slice
## of time spends. Each wave's supply is split at random into Hive units by
## their supply cost, weighted by the chances below. When a curve's time
## runs out it repeats, holds its last bar, or hands over to another curve;
## a baseline can raise every pass after the first (0 becomes 100, then 200
## on the pass after, ...), by a set amount or by the curve's last bar.
##
## Sections: joins (white dots) split the curve into sections. Drag a join
## to move it (time and supply); double-click empty graph to add one,
## right-click a join to remove it. Each section is Rising, Falling or a
## Plateau (click its tab under the graph), has a bend handle (diamond at
## its middle: drag up or down to bow it), a roughness (mouse wheel over its
## tab) and a lock (the padlock on its tab). Randomize refills every
## unlocked section with a new random shape that still meets the joins.
## Dragging across bars elsewhere paints them by hand.
##
## Curves and settings are saved in user://wave_curves.json; the curve
## marked active is used in every battle from its start.

const SAVE_PATH := "user://wave_curves.json"
const KINDS := ["drone", "breacher", "warrior", "tunneler"]
const KIND_NAMES := ["Drone", "Breacher", "Warrior", "Tunneler"]
const ENDS := ["repeat", "hold", "next"]
const END_NAMES := ["Repeat from the start", "Hold the last bar", "Continue with another curve"]
const BASES := ["none", "fixed", "last"]
const BASE_NAMES := ["Next pass: same values", "Next pass: raise by", "Next pass: raise by the last bar"]
const SHAPES := ["rising", "falling", "plateau"]
const DIFFICULTIES := ["off", "easiest", "easy", "normal", "hard", "hardest"]
const DIFFICULTY_NAMES := ["Off", "Easiest", "Easy", "Normal", "Hard", "Hardest"]
const C_BG := Color(0.08, 0.09, 0.1, 0.96)

var battle: Battle

## {"curves": [curve], "active": name or "", "weights": [4],
## "escalate_min", "escalate_factor", "difficulty"}. A curve: {name,
## length_min, bars, end, next, base_mode, base_value, joins: [[time 0-1,
## supply]], sections: [{shape, bend -1..1, rough 0..1, locked, seed}]}.
var data := {}
var _cur := 0
var _canvas: Control
var _pick: OptionButton
var _name: LineEdit
var _length: SpinBox
var _count: SpinBox
var _max: SpinBox
var _end: OptionButton
var _next: OptionButton
var _base: OptionButton
var _base_value: SpinBox
var _weights: Array[SpinBox] = []
var _esc_min: SpinBox
var _esc_factor: SpinBox
var _difficulty: OptionButton
var _scale: SpinBox
var _status: Label
var _example: Label
var _quiet := false  # true while filling the controls from data


func _ready() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	visible = false
	_load()
	_build()
	_fill()


## Opens or closes the editor.
func toggle() -> void:
	visible = not visible
	if visible:
		_fill()


## Applies the active curve, escalation and difficulty to a battle that
## just started.
func apply_saved() -> void:
	_apply_settings()
	var i := _index_of(String(data.get("active", "")))
	if i >= 0:
		_send(i)


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if not (k and k.pressed and not k.echo):
		return
	if k.keycode == KEY_F6 or (visible and k.keycode == KEY_ESCAPE):
		toggle()
		get_viewport().set_input_as_handled()


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), Color(0, 0, 0, 0.55))


# --- Data ----------------------------------------------------------------

func _default_data() -> Dictionary:
	var c := _new_curve("Rising tide", 30.0, 20)
	c.joins = [[0.0, 4.0], [0.35, 40.0], [0.7, 120.0], [1.0, 250.0]]
	c.sections = [_section("rising"), _section("rising"), _section("rising")]
	c.end = "repeat"
	_refill(c, false)
	return {
		"curves": [c],
		"active": "",
		"weights": [10.0, 2.0, 1.0, 1.0],
		"escalate_min": 5.0,
		"escalate_factor": 1.5,
		"difficulty": "normal",
	}


func _new_curve(name: String, length_min: float, bars: int) -> Dictionary:
	var b := []
	b.resize(bars)
	b.fill(20.0)
	return {"name": name, "length_min": length_min, "bars": b, "end": "hold", "next": "",
		"base_mode": "none", "base_value": 100.0,
		"joins": [[0.0, 20.0], [1.0, 20.0]], "sections": [_section("plateau")]}


func _section(shape: String) -> Dictionary:
	return {"shape": shape, "bend": 0.0, "rough": 0.35, "locked": false, "seed": randi() % 100000}


func _load() -> void:
	data = _default_data()
	if not FileAccess.file_exists(SAVE_PATH):
		return
	var f := FileAccess.open(SAVE_PATH, FileAccess.READ)
	var parsed = JSON.parse_string(f.get_as_text())
	if not (parsed is Dictionary) or not (parsed as Dictionary).has("curves") or (parsed.curves as Array).is_empty():
		return
	for key in data:
		if (parsed as Dictionary).has(key):
			data[key] = parsed[key]
	for c in data.curves:
		var cd: Dictionary = c
		# Curves saved before sections: one section from end to end.
		if not cd.has("joins"):
			var bars: Array = cd.bars
			var a := float(bars.front())
			var b := float(bars.back())
			cd.joins = [[0.0, a], [1.0, b]]
			cd.sections = [_section("rising" if b > a else ("falling" if b < a else "plateau"))]
		if not cd.has("base_mode"):
			cd.base_mode = "none"
			cd.base_value = 100.0


func _save() -> void:
	var f := FileAccess.open(SAVE_PATH, FileAccess.WRITE)
	f.store_string(JSON.stringify(data, "  "))


func _curve() -> Dictionary:
	return data.curves[_cur]


func _index_of(name: String) -> int:
	for i in data.curves.size():
		if data.curves[i].name == name:
			return i
	return -1


## Supply added to every bar of each pass after a curve's first.
func _carry(c: Dictionary) -> float:
	match String(c.get("base_mode", "none")):
		"fixed": return float(c.base_value)
		"last": return float((c.bars as Array).back())
	return 0.0


# --- Section shapes --------------------------------------------------------

## Fraction 0-1 along a section at `u` (0-1): the bend bows the line.
static func _ease(u: float, bend: float) -> float:
	return pow(u, pow(2.0, bend * 1.6))


## Supply at `u` along a section between join values `a` and `b`, before
## noise.
static func _shape_at(s: Dictionary, a: float, b: float, u: float) -> float:
	if String(s.shape) == "plateau":
		# Ramps over the first and last 15% to a level between the ends,
		# raised or lowered by the bend.
		var level := (a + b) * 0.5 * (1.0 + float(s.bend) * 0.6)
		if u < 0.15:
			return lerpf(a, level, smoothstep(0.0, 1.0, u / 0.15))
		if u > 0.85:
			return lerpf(level, b, smoothstep(0.0, 1.0, (u - 0.85) / 0.15))
		return level
	return lerpf(a, b, _ease(u, float(s.bend)))


## Whether the join values fit the section's shape.
static func _fits(s: Dictionary, a: float, b: float) -> bool:
	match String(s.shape):
		"rising": return b >= a
		"falling": return b <= a
	return true


## Refills section bars from shape, bend, roughness and seed: every section,
## only unlocked ones, or only section `which`.
func _refill(c: Dictionary, only_unlocked: bool, which := -1) -> void:
	var joins: Array = c.joins
	var bars: Array = c.bars
	var n := bars.size()
	var last := (c.sections as Array).size() - 1
	for k in last + 1:
		var s: Dictionary = c.sections[k]
		if which >= 0 and k != which:
			continue
		if only_unlocked and bool(s.locked):
			continue
		var t0 := float(joins[k][0])
		var t1 := float(joins[k + 1][0])
		var a := float(joins[k][1])
		var b := float(joins[k + 1][1])
		var rng := RandomNumberGenerator.new()
		rng.seed = int(s.seed)
		var span := maxf(absf(b - a), (a + b) * 0.25)
		var amp := float(s.rough) * span * 0.6
		# A smoothed random walk, tapered to zero at both joins.
		var walk := 0.0
		for i in n:
			var tc := (i + 0.5) / n
			if tc < t0 or (tc >= t1 and k != last):
				continue
			var u := clampf((tc - t0) / maxf(t1 - t0, 1e-4), 0.0, 1.0)
			walk = walk * 0.6 + rng.randf_range(-1.0, 1.0)
			var v := _shape_at(s, a, b, u) + walk * amp * sin(PI * u)
			bars[i] = maxf(0.0, snappedf(v, 1.0))


# --- Sending to the core ---------------------------------------------------

## Sends curve `first` and every curve it can hand over to, `first` first.
func _send(first: int) -> void:
	if battle == null:
		return
	var order: Array[int] = [first]
	var k := 0
	while k < order.size():
		var c: Dictionary = data.curves[order[k]]
		if c.end == "next":
			var j := _index_of(String(c.next))
			if j >= 0 and not order.has(j):
				order.append(j)
		k += 1
	var names := PackedStringArray()
	var lengths := PackedFloat32Array()
	var counts := PackedInt32Array()
	var bars := PackedFloat32Array()
	var ends := PackedInt32Array()
	var carries := PackedFloat32Array()
	for i in order:
		var c: Dictionary = data.curves[i]
		names.append(c.name)
		lengths.append(float(c.length_min) * 60.0)
		counts.append((c.bars as Array).size())
		carries.append(_carry(c))
		for v in c.bars:
			bars.append(float(v))
		match c.end:
			"repeat": ends.append(0)
			"hold": ends.append(1)
			_:
				var j := _index_of(String(c.next))
				ends.append(2 + order.find(j) if j >= 0 else 1)
	var w := PackedFloat32Array()
	for v in data.weights:
		w.append(float(v))
	battle.set_wave_plan(names, lengths, counts, bars, ends, w, carries)


func _apply_settings() -> void:
	if battle:
		battle.set_escalation(float(data.escalate_min), float(data.escalate_factor))
		battle.set_difficulty(String(data.get("difficulty", "normal")))


# --- UI ------------------------------------------------------------------

func _build() -> void:
	var panel := PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = C_BG
	sb.set_content_margin_all(16)
	sb.set_corner_radius_all(4)
	panel.add_theme_stylebox_override("panel", sb)
	panel.set_anchors_preset(Control.PRESET_FULL_RECT)
	panel.offset_left = 30
	panel.offset_top = 20
	panel.offset_right = -30
	panel.offset_bottom = -20
	add_child(panel)
	var v := VBoxContainer.new()
	v.add_theme_constant_override("separation", 8)
	panel.add_child(v)

	var title := Label.new()
	title.text = "Wave curves (F6)   Drag joins (dots) and bends (diamonds). Double-click to add a join, right-click a join to remove it, drag elsewhere to paint bars. Section tabs: click for shape, mouse wheel for roughness, padlock to lock."
	title.autowrap_mode = TextServer.AUTOWRAP_WORD
	v.add_child(title)

	var row1 := HBoxContainer.new()
	v.add_child(row1)
	row1.add_child(_label("Curve"))
	_pick = OptionButton.new()
	_pick.custom_minimum_size.x = 200
	_pick.item_selected.connect(func(i: int) -> void:
		_cur = i
		_fill())
	row1.add_child(_pick)
	row1.add_child(_button("New", _on_new))
	row1.add_child(_button("Copy", _on_copy))
	row1.add_child(_button("Delete", _on_delete))
	row1.add_child(_label("   Name"))
	_name = LineEdit.new()
	_name.custom_minimum_size.x = 200
	_name.text_submitted.connect(func(_t: String) -> void: _rename())
	_name.focus_exited.connect(_rename)
	row1.add_child(_name)
	row1.add_child(_label("   Length (game minutes)"))
	_length = _spin(1, 240, 1, func(x: float) -> void: _curve().length_min = x)
	row1.add_child(_length)
	row1.add_child(_label("   Bars"))
	_count = _spin(4, 96, 1, _on_count)
	row1.add_child(_count)
	row1.add_child(_label("   Top of scale"))
	_max = _spin(10, 20000, 10, func(_x: float) -> void: pass)
	row1.add_child(_max)

	var row2 := HBoxContainer.new()
	v.add_child(row2)
	row2.add_child(_label("When it ends"))
	_end = OptionButton.new()
	for n in END_NAMES:
		_end.add_item(n)
	_end.item_selected.connect(func(i: int) -> void:
		if _quiet:
			return
		_curve().end = ENDS[i]
		_fill())
	row2.add_child(_end)
	_next = OptionButton.new()
	_next.custom_minimum_size.x = 180
	_next.item_selected.connect(func(i: int) -> void:
		if not _quiet:
			_curve().next = _next.get_item_text(i))
	row2.add_child(_next)
	row2.add_child(_label("   "))
	_base = OptionButton.new()
	for n in BASE_NAMES:
		_base.add_item(n)
	_base.item_selected.connect(func(i: int) -> void:
		if _quiet:
			return
		_curve().base_mode = BASES[i]
		_fill())
	row2.add_child(_base)
	_base_value = _spin(0, 100000, 10, func(x: float) -> void: _curve().base_value = x)
	row2.add_child(_base_value)

	_canvas = BarCanvas.new()
	_canvas.editor = self
	_canvas.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_canvas.custom_minimum_size.y = 300
	v.add_child(_canvas)

	var tools := HBoxContainer.new()
	v.add_child(tools)
	tools.add_child(_button("Randomize", _on_randomize))
	tools.add_child(_button("Smooth", _on_smooth))
	tools.add_child(_label("   Scale by"))
	_scale = SpinBox.new()
	_scale.min_value = 10
	_scale.max_value = 500
	_scale.step = 5
	_scale.value = 100
	_scale.suffix = "%"
	tools.add_child(_scale)
	tools.add_child(_button("Apply", _on_scale))

	var row3 := HBoxContainer.new()
	v.add_child(row3)
	row3.add_child(_label("Supply split, chance of each kind:"))
	for k in KINDS.size():
		row3.add_child(_label("   %s (supply %d)" % [KIND_NAMES[k], Battle.supply(KINDS[k])]))
		var s := _spin(0, 100, 0.5, func(x: float) -> void: data.weights[k] = x)
		_weights.append(s)
		row3.add_child(s)

	var row4 := HBoxContainer.new()
	v.add_child(row4)
	row4.add_child(_label("Escalation: every"))
	_esc_min = _spin(0, 120, 0.5, func(x: float) -> void:
		data.escalate_min = x
		_apply_settings())
	row4.add_child(_esc_min)
	row4.add_child(_label("game minutes (0: off), multiply supply by"))
	_esc_factor = _spin(1, 10, 0.05, func(x: float) -> void:
		data.escalate_factor = x
		_apply_settings())
	row4.add_child(_esc_factor)
	row4.add_child(_label("     Difficulty (sentry)"))
	_difficulty = OptionButton.new()
	for n in DIFFICULTY_NAMES:
		_difficulty.add_item(n)
	_difficulty.item_selected.connect(func(i: int) -> void:
		if _quiet:
			return
		data.difficulty = DIFFICULTIES[i]
		_apply_settings())
	row4.add_child(_difficulty)

	_example = Label.new()
	v.add_child(_example)

	var row5 := HBoxContainer.new()
	v.add_child(row5)
	row5.add_child(_button("Save", func() -> void:
		_save()
		_status.text = "Saved."))
	row5.add_child(_button("Use this curve", _on_use))
	row5.add_child(_button("Scripted waves", _on_scripted))
	row5.add_child(_button("Close", toggle))
	_status = Label.new()
	row5.add_child(_status)


func _fill() -> void:
	_quiet = true
	_cur = clampi(_cur, 0, data.curves.size() - 1)
	_pick.clear()
	_next.clear()
	for c in data.curves:
		var mark := "  (active)" if c.name == data.active else ""
		_pick.add_item(String(c.name) + mark)
		_next.add_item(c.name)
	_pick.select(_cur)
	var c := _curve()
	_name.text = c.name
	_length.value = float(c.length_min)
	_count.value = (c.bars as Array).size()
	var top := 10.0
	for b in c.bars:
		top = maxf(top, float(b))
	for j in c.joins:
		top = maxf(top, float(j[1]))
	_max.value = maxf(_max.value, ceilf(top * 1.25 / 10.0) * 10.0)
	_end.select(ENDS.find(c.end))
	_next.visible = c.end == "next"
	var j := _index_of(String(c.next))
	if j >= 0:
		_next.select(j)
	_base.visible = c.end != "hold"
	_base.select(maxi(0, BASES.find(String(c.base_mode))))
	_base_value.visible = c.end != "hold" and c.base_mode == "fixed"
	_base_value.value = float(c.base_value)
	for k in KINDS.size():
		_weights[k].value = float(data.weights[k])
	_esc_min.value = float(data.escalate_min)
	_esc_factor.value = float(data.escalate_factor)
	_difficulty.select(maxi(0, DIFFICULTIES.find(String(data.get("difficulty", "normal")))))
	_status.text = "Active in battles: %s" % (data.active if data.active != "" else "scripted waves")
	_quiet = false
	_canvas.queue_redraw()


func _label(t: String) -> Label:
	var l := Label.new()
	l.text = t
	return l


func _button(t: String, f: Callable) -> Button:
	var b := Button.new()
	b.text = t
	b.pressed.connect(f)
	return b


func _spin(lo: float, hi: float, step: float, f: Callable) -> SpinBox:
	var s := SpinBox.new()
	s.min_value = lo
	s.max_value = hi
	s.step = step
	s.value_changed.connect(func(x: float) -> void:
		if not _quiet:
			f.call(x)
			_canvas.queue_redraw())
	return s


func _rename() -> void:
	var n := _name.text.strip_edges()
	var c := _curve()
	if n == "" or n == c.name or _index_of(n) >= 0:
		_name.text = c.name
		return
	for o in data.curves:
		if o.next == c.name:
			o.next = n
	if data.active == c.name:
		data.active = n
	c.name = n
	_fill()


func _unique(base: String) -> String:
	var n := base
	var k := 2
	while _index_of(n) >= 0:
		n = "%s %d" % [base, k]
		k += 1
	return n


func _on_new() -> void:
	data.curves.append(_new_curve(_unique("Curve"), 20.0, 24))
	_cur = data.curves.size() - 1
	_fill()


func _on_copy() -> void:
	var c: Dictionary = _curve().duplicate(true)
	c.name = _unique(String(c.name))
	data.curves.append(c)
	_cur = data.curves.size() - 1
	_fill()


func _on_delete() -> void:
	if data.curves.size() <= 1:
		_status.text = "Keep at least one curve."
		return
	var gone: String = _curve().name
	data.curves.remove_at(_cur)
	if data.active == gone:
		data.active = ""
	for o in data.curves:
		if o.next == gone:
			o.end = "hold"
			o.next = ""
	_fill()


func _on_count(x: float) -> void:
	var c := _curve()
	var n := int(x)
	var old: Array = c.bars
	var out := []
	for k in n:
		out.append(old[mini(int(float(k) / n * old.size()), old.size() - 1)])
	c.bars = out
	_refill(c, false)


func _on_randomize() -> void:
	var c := _curve()
	for s in c.sections:
		if not bool(s.locked):
			s.seed = randi() % 100000
	_refill(c, true)
	_canvas.queue_redraw()


func _on_smooth() -> void:
	var bars: Array = _curve().bars
	var src := bars.duplicate()
	for i in bars.size():
		var a := float(src[maxi(i - 1, 0)])
		var b := float(src[mini(i + 1, src.size() - 1)])
		bars[i] = snappedf((a + 2.0 * float(src[i]) + b) / 4.0, 1.0)
	_canvas.queue_redraw()


func _on_scale() -> void:
	var f := _scale.value / 100.0
	var c := _curve()
	var bars: Array = c.bars
	for i in bars.size():
		bars[i] = snappedf(float(bars[i]) * f, 1.0)
	for j in c.joins:
		j[1] = snappedf(float(j[1]) * f, 1.0)
	_scale.value = 100
	_fill()


func _on_use() -> void:
	data.active = _curve().name
	_save()
	_send(_cur)
	_apply_settings()
	_fill()
	_status.text = "Using \"%s\" from now on, and in new battles. Saved." % data.active


func _on_scripted() -> void:
	data.active = ""
	_save()
	if battle:
		battle.set_wave_plan(PackedStringArray(), PackedFloat32Array(), PackedInt32Array(),
			PackedFloat32Array(), PackedInt32Array(), PackedFloat32Array(), PackedFloat32Array())
	_apply_settings()
	_fill()
	_status.text = "Using the scripted waves. Saved."


## One example of how `supply` splits, like the core does.
func example_mix(supply: int) -> String:
	var left := supply
	var counts := [0, 0, 0, 0]
	var rng := RandomNumberGenerator.new()
	rng.seed = supply * 7919
	while true:
		var fits: Array[int] = []
		var total := 0.0
		for k in 4:
			if float(data.weights[k]) > 0.0 and Battle.supply(KINDS[k]) <= left:
				fits.append(k)
				total += float(data.weights[k])
		if fits.is_empty():
			break
		var r := rng.randf() * total
		var pick: int = fits.back()
		for k in fits:
			if r < float(data.weights[k]):
				pick = k
				break
			r -= float(data.weights[k])
		counts[pick] += 1
		left -= Battle.supply(KINDS[pick])
	var parts: PackedStringArray = []
	for k in 4:
		if counts[k] > 0:
			parts.append("%d %s%s" % [counts[k], KIND_NAMES[k].to_lower(), "" if counts[k] == 1 else "s"])
	return ", ".join(parts) if not parts.is_empty() else "nothing"


## The graph: bars, joins, bend handles and section tabs.
class BarCanvas extends Control:
	var editor
	var _hover := -1
	var _drag := ""  # "join", "bend", "paint" or ""
	var _drag_k := -1
	const PAD_L := 56.0
	const PAD_B := 22.0
	const TAB_H := 40.0
	const HANDLE := 9.0

	func _plot() -> Rect2:
		return Rect2(Vector2(PAD_L, 8), size - Vector2(PAD_L + 8, PAD_B + TAB_H + 16))

	func _tabs() -> Rect2:
		var r := _plot()
		return Rect2(Vector2(r.position.x, r.end.y + PAD_B + 4), Vector2(r.size.x, TAB_H))

	func _top() -> float:
		return maxf(float(editor._max.value), 1.0)

	func _to_screen(t: float, v: float) -> Vector2:
		var r := _plot()
		return Vector2(r.position.x + r.size.x * t, r.end.y - r.size.y * clampf(v / _top(), 0.0, 1.0))

	func _from_screen(p: Vector2) -> Vector2:
		var r := _plot()
		return Vector2(clampf((p.x - r.position.x) / r.size.x, 0.0, 1.0),
			clampf((r.end.y - p.y) / r.size.y, 0.0, 1.0) * _top())

	func _bend_point(k: int) -> Vector2:
		var c: Dictionary = editor._curve()
		var j0: Array = c.joins[k]
		var j1: Array = c.joins[k + 1]
		var tm := (float(j0[0]) + float(j1[0])) * 0.5
		var v: float = editor._shape_at(c.sections[k], float(j0[1]), float(j1[1]), 0.5)
		return _to_screen(tm, v)

	func _join_at(p: Vector2) -> int:
		var c: Dictionary = editor._curve()
		for k in c.joins.size():
			var j: Array = c.joins[k]
			if _to_screen(float(j[0]), float(j[1])).distance_to(p) <= HANDLE + 3:
				return k
		return -1

	func _bend_at(p: Vector2) -> int:
		var c: Dictionary = editor._curve()
		for k in c.sections.size():
			if _bend_point(k).distance_to(p) <= HANDLE + 3:
				return k
		return -1

	func _tab_at(p: Vector2) -> int:
		var tr := _tabs()
		if not tr.has_point(p):
			return -1
		var c: Dictionary = editor._curve()
		var t := (p.x - tr.position.x) / tr.size.x
		for k in c.sections.size():
			if t >= float(c.joins[k][0]) and t <= float(c.joins[k + 1][0]):
				return k
		return -1

	func _gui_input(event: InputEvent) -> void:
		var c: Dictionary = editor._curve()
		var mm := event as InputEventMouseMotion
		var mb := event as InputEventMouseButton
		if mb and mb.pressed:
			var tab := _tab_at(mb.position)
			if tab >= 0:
				_tab_click(tab, mb)
			elif mb.button_index == MOUSE_BUTTON_LEFT and mb.double_click:
				_add_join(mb.position)
			elif mb.button_index == MOUSE_BUTTON_LEFT:
				_drag_k = _join_at(mb.position)
				_drag = "join"
				if _drag_k < 0:
					_drag_k = _bend_at(mb.position)
					_drag = "bend" if _drag_k >= 0 else "paint"
				if _drag == "paint":
					_paint(mb.position)
			elif mb.button_index == MOUSE_BUTTON_RIGHT:
				var k := _join_at(mb.position)
				if k > 0 and k < c.joins.size() - 1:
					c.joins.remove_at(k)
					c.sections.remove_at(k)
					editor._refill(c, false, k - 1)
		elif mb and not mb.pressed and mb.button_index == MOUSE_BUTTON_LEFT:
			_drag = ""
		elif mm:
			_hover = _bar_at(mm.position)
			match _drag:
				"join": _move_join(mm.position)
				"bend": _move_bend(mm.position)
				"paint": _paint(mm.position)
			_update_example()
		queue_redraw()
		accept_event()

	func _tab_click(k: int, mb: InputEventMouseButton) -> void:
		var c: Dictionary = editor._curve()
		var s: Dictionary = c.sections[k]
		var tr := _tabs()
		var x1 := tr.position.x + tr.size.x * float(c.joins[k + 1][0])
		match mb.button_index:
			MOUSE_BUTTON_WHEEL_UP:
				s.rough = clampf(float(s.rough) + 0.05, 0.0, 1.0)
			MOUSE_BUTTON_WHEEL_DOWN:
				s.rough = clampf(float(s.rough) - 0.05, 0.0, 1.0)
			MOUSE_BUTTON_LEFT:
				if mb.position.x > x1 - 24:
					s.locked = not bool(s.locked)
					return
				var shapes: Array = editor.SHAPES
				s.shape = shapes[(shapes.find(s.shape) + 1) % shapes.size()]
			_:
				return
		editor._refill(c, false, k)

	func _add_join(p: Vector2) -> void:
		var c: Dictionary = editor._curve()
		var q := _from_screen(p)
		for k in c.sections.size():
			if q.x > float(c.joins[k][0]) and q.x < float(c.joins[k + 1][0]):
				c.joins.insert(k + 1, [q.x, snappedf(q.y, 1.0)])
				var s: Dictionary = (c.sections[k] as Dictionary).duplicate()
				s.seed = randi() % 100000
				c.sections.insert(k + 1, s)
				editor._refill(c, false, k)
				editor._refill(c, false, k + 1)
				return

	func _move_join(p: Vector2) -> void:
		var c: Dictionary = editor._curve()
		var k := _drag_k
		var q := _from_screen(p)
		var j: Array = c.joins[k]
		j[1] = snappedf(q.y, 1.0)
		if k > 0 and k < c.joins.size() - 1:
			var lo := float(c.joins[k - 1][0]) + 0.02
			var hi := float(c.joins[k + 1][0]) - 0.02
			j[0] = clampf(q.x, lo, hi)
		if k > 0:
			editor._refill(c, false, k - 1)
		if k < c.sections.size():
			editor._refill(c, false, k)

	func _move_bend(p: Vector2) -> void:
		var c: Dictionary = editor._curve()
		var k := _drag_k
		var s: Dictionary = c.sections[k]
		var a := float(c.joins[k][1])
		var b := float(c.joins[k + 1][1])
		var want := _from_screen(p).y
		if s.shape == "plateau":
			var mid := maxf((a + b) * 0.5, 1.0)
			s.bend = clampf((want / mid - 1.0) / 0.6, -1.0, 1.0)
		else:
			# Solve 0.5^(2^(1.6 bend)) = fraction of the way from a to b.
			var f := 0.5
			if absf(b - a) > 0.5:
				f = clampf((want - a) / (b - a), 0.02, 0.98)
			s.bend = clampf(log(log(f) / log(0.5)) / log(2.0) / 1.6, -1.0, 1.0)
		editor._refill(c, false, k)

	func _bar_at(p: Vector2) -> int:
		var r := _plot()
		var bars: Array = editor._curve().bars
		if bars.is_empty() or p.x < r.position.x or p.x > r.end.x or p.y > r.end.y:
			return -1
		return clampi(int((p.x - r.position.x) / r.size.x * bars.size()), 0, bars.size() - 1)

	func _paint(p: Vector2) -> void:
		var k := _bar_at(p)
		if k < 0:
			return
		editor._curve().bars[k] = snappedf(_from_screen(p).y, 1.0)

	func _update_example() -> void:
		if _hover < 0:
			return
		var c: Dictionary = editor._curve()
		var bars: Array = c.bars
		var len_min: float = c.length_min
		var t0 := len_min * _hover / bars.size()
		var t1 := len_min * (_hover + 1) / bars.size()
		var s := int(bars[_hover])
		editor._example.text = "Bar %d, minutes %.1f to %.1f: %d supply per wave (all spawn points), for example %s" % [
			_hover + 1, t0, t1, s, editor.example_mix(s)]

	func _draw() -> void:
		var r := _plot()
		draw_rect(r, Color(0, 0, 0, 0.35))
		var font := get_theme_default_font()
		var c: Dictionary = editor._curve()
		var bars: Array = c.bars
		var top := _top()
		for k in 6:
			var y := r.end.y - r.size.y * k / 5.0
			draw_line(Vector2(r.position.x, y), Vector2(r.end.x, y), Color(1, 1, 1, 0.08))
			draw_string(font, Vector2(4, y + 5), "%d" % roundi(top * k / 5.0), HORIZONTAL_ALIGNMENT_LEFT, -1, 12)
		var len_min: float = c.length_min
		var step := maxf(1.0, pow(10.0, floorf(log(len_min) / log(10.0))) / 2.0)
		var m := 0.0
		while m <= len_min + 0.01:
			var x := r.position.x + r.size.x * m / len_min
			draw_line(Vector2(x, r.position.y), Vector2(x, r.end.y), Color(1, 1, 1, 0.08))
			draw_string(font, Vector2(x - 8, r.end.y + 16), "%dm" % roundi(m), HORIZONTAL_ALIGNMENT_LEFT, -1, 12)
			m += step
		# Bars.
		var w := r.size.x / maxf(bars.size(), 1)
		for k in bars.size():
			var h := clampf(float(bars[k]) / top, 0.0, 1.0) * r.size.y
			var col := Color(0.95, 0.4, 0.35)
			if k == _hover:
				col = col.lightened(0.3)
			draw_rect(Rect2(r.position.x + k * w + 1, r.end.y - h, w - 2, h), col)
		# Section shapes, joins and bend handles.
		var joins: Array = c.joins
		for k in c.sections.size():
			var s: Dictionary = c.sections[k]
			var a := float(joins[k][1])
			var b := float(joins[k + 1][1])
			var t0 := float(joins[k][0])
			var t1 := float(joins[k + 1][0])
			var pts := PackedVector2Array()
			for i in 25:
				var u := i / 24.0
				var bv: float = editor._shape_at(s, a, b, u)
				pts.append(_to_screen(lerpf(t0, t1, u), bv))
			draw_polyline(pts, Color(1, 1, 1, 0.55), 2.0)
			var bp := _bend_point(k)
			var dia := PackedVector2Array([bp + Vector2(0, -HANDLE), bp + Vector2(HANDLE, 0),
				bp + Vector2(0, HANDLE), bp + Vector2(-HANDLE, 0)])
			draw_colored_polygon(dia, Color(1.0, 0.85, 0.3))
			if k > 0:
				var x := r.position.x + r.size.x * t0
				draw_dashed_line(Vector2(x, r.position.y), Vector2(x, r.end.y), Color(1, 1, 1, 0.3), 1.0, 6.0)
		for j in joins:
			var jp := _to_screen(float(j[0]), float(j[1]))
			draw_circle(jp, HANDLE, Color(1, 1, 1))
			draw_circle(jp, HANDLE - 3, Color(0.2, 0.22, 0.25))
		# Section tabs.
		var tr := _tabs()
		for k in c.sections.size():
			var s: Dictionary = c.sections[k]
			var x0 := tr.position.x + tr.size.x * float(joins[k][0])
			var x1 := tr.position.x + tr.size.x * float(joins[k + 1][0])
			var box := Rect2(Vector2(x0 + 2, tr.position.y), Vector2(x1 - x0 - 4, tr.size.y))
			var ok: bool = editor._fits(s, float(joins[k][1]), float(joins[k + 1][1]))
			draw_rect(box, Color(0.18, 0.2, 0.23) if ok else Color(0.4, 0.15, 0.12))
			var label := String(s.shape).capitalize()
			if not ok:
				label += " (ends don't fit)"
			draw_string(font, box.position + Vector2(6, 16), label, HORIZONTAL_ALIGNMENT_LEFT, box.size.x - 30, 13)
			draw_string(font, box.position + Vector2(6, 33), "rough %d%%" % roundi(float(s.rough) * 100.0),
				HORIZONTAL_ALIGNMENT_LEFT, box.size.x - 30, 12, Color(1, 1, 1, 0.6))
			# Padlock at the right of the tab.
			var lp := Vector2(box.end.x - 14, box.position.y + 22)
			var lc := Color(1.0, 0.85, 0.3) if bool(s.locked) else Color(1, 1, 1, 0.35)
			draw_rect(Rect2(lp - Vector2(6, 2), Vector2(12, 10)), lc)
			draw_arc(lp - Vector2(0, 2), 4.0, PI, TAU, 8, lc, 2.0)
		# Where the battle is on this curve.
		var b: Battle = editor.battle
		if b:
			var st := b.stats()
			if not st.is_empty() and int(st.get("plan_curve", -1)) == 0 and c.name == editor.data.active and len_min > 0.0:
				var t: float = float(st.plan_t) / 60.0
				var x := r.position.x + r.size.x * clampf(t / len_min, 0.0, 1.0)
				draw_line(Vector2(x, r.position.y), Vector2(x, r.end.y), Color(0.4, 1.0, 0.6), 2.0)
				draw_string(font, Vector2(x + 4, r.position.y + 14), "now", HORIZONTAL_ALIGNMENT_LEFT, -1, 12,
					Color(0.4, 1.0, 0.6))
		var end_text := {"repeat": "then repeats", "hold": "then holds the last bar",
			"next": "then continues with \"%s\"" % c.next}
		var tail: String = end_text.get(c.end, "")
		var carry: float = editor._carry(c)
		if c.end != "hold" and carry > 0.0:
			tail += ", %d higher each pass" % roundi(carry)
		draw_string(font, Vector2(r.end.x - 340, r.position.y + 16), tail,
			HORIZONTAL_ALIGNMENT_LEFT, 330, 13, Color(1, 1, 1, 0.7))
