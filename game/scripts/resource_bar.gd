class_name ResourceBar
extends Control
## Resources at the top left: one cell each for ore, crystals, ammunition
## and power, with an icon, the amount, how it changes per minute, and a
## fill bar where there is a maximum. Hovering a cell explains it. The
## cells wrap to two columns when the window is too narrow for one row.

const ICONS := preload("res://scripts/icons.gd")

const CELL := Vector2(148, 56)
const GAP := 4.0
const AT := Vector2(8, 8)
const TIP_W := 330.0
## Ticks per second, and the time the per-minute change covers.
const TPS := 20
const WINDOW := 60 * TPS

const C_TEXT := Color(1, 1, 1)
const C_MUTED := Color(0.7, 0.75, 0.8)
const C_GOOD := Color(0.5, 1.0, 0.55)
const C_WARN := Color(1.0, 0.75, 0.3)
const C_BAD := Color(1.0, 0.45, 0.35)

## Where the space below the cells starts.
var bottom := AT.y + CELL.y
## [Rect2, cell] as drawn; see `_cells`.
var rects: Array = []

## Samples of [tick, ore, crystals, rounds], one per second, over WINDOW.
var _hist: Array = []
var _tip: Control
var _tip_cell := {}


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	# The tooltip draws over the guide and the F3 overlay below the cells.
	_tip = Control.new()
	_tip.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_tip.z_index = 1
	_tip.draw.connect(_draw_tip)
	add_child(_tip)


## Lays the cells out for this frame. Call before reading `bottom`.
func update(s: Dictionary) -> void:
	_sample(s)
	var cells := _cells(s)
	var cols := cells.size()
	# The Core HP bar is centered at the top.
	if AT.x + cols * (CELL.x + GAP) > (size.x - Hud.CORE_BAR_W) * 0.5 - 4.0:
		cols = 2
	rects = []
	_tip_cell = {}
	var mouse := get_local_mouse_position()
	for i in cells.size():
		var r := Rect2(AT + Vector2(i % cols, i / cols) * (CELL + Vector2(GAP, GAP)), CELL)
		rects.append([r, cells[i]])
		bottom = r.end.y
		if r.has_point(mouse):
			_tip_cell = cells[i]
	queue_redraw()
	_tip.queue_redraw()


func _sample(s: Dictionary) -> void:
	var tick := int(s.tick)
	if not _hist.is_empty() and tick < int(_hist.back()[0]):
		_hist.clear()  # a new battle
	if _hist.is_empty() or tick - int(_hist.back()[0]) >= TPS:
		_hist.append([tick, float(s.ore), float(s.crystals), float(s.ammo)])
	while _hist.size() > 1 and tick - int(_hist[0][0]) > WINDOW:
		_hist.pop_front()


## Change of sample column `k` over the last minute.
func _net(k: int, now: float) -> int:
	return roundi(now - float(_hist[0][k]))


## Cells: icon key, name, amount, text after it, note at the top right and
## its color, amount color, fill (0 to 1, or -1 for no bar), bar color, and
## tooltip lines.
func _cells(s: Dictionary) -> Array:
	var made: PackedFloat32Array = s.prod_minute
	var out := []
	var ore := float(s.ore)
	var target := float(s.quota)
	var net := _net(1, ore)
	out.append({"key": "ore", "name": "Ore", "amount": num(ore), "after": "/ " + num(target),
		"note": _rate(net), "note_col": _rate_col(net), "col": C_BAD if ore < 1.0 else C_TEXT,
		"fill": ore / maxf(target, 1.0), "bar": Palette.ORE.lightened(0.2), "tip": [
			"Held in the Core. Pays for building, repairs, units and ammunition.",
			"Last minute: %s mined, %s spent building and repairing, %s in all." % [num(made[0]), num(made[4]), _signed(net)],
			"Bar: %d%% of the %s ore quota. Ore above it is yours when you leave." % [int(ore / maxf(target, 1.0) * 100.0), num(target)]]})
	var crystals := float(s.crystals)
	net = _net(2, crystals)
	out.append({"key": "crystal", "name": "Crystals", "amount": num(crystals), "after": "",
		"note": _rate(net), "note_col": _rate_col(net), "col": C_MUTED if crystals < 1.0 else C_TEXT,
		"fill": -1.0, "bar": Palette.CRYSTAL, "tip": [
			"Held in the Core. Pays for energy weapons, upgrades, research and advanced units.",
			"Last minute: %s mined, %s in all." % [num(made[1]), _signed(net)]]})
	var ammo := float(s.ammo)
	var cap := float(s.ammo_cap)
	var full := ammo / maxf(cap, 1.0)
	net = _net(3, ammo)
	var ammo_col := C_TEXT
	if cap > 0.0 and full < 0.5:
		ammo_col = C_BAD if full < 0.25 else C_WARN
	out.append({"key": "ammo", "name": "Ammo", "amount": num(ammo), "after": "/ " + num(cap),
		"note": _rate(net), "note_col": _rate_col(net), "col": ammo_col,
		"fill": full, "bar": Palette.AMMO if ammo_col == C_TEXT else ammo_col, "tip": [
			"Rounds loaded in your guns, of what their magazines hold: %d%% full." % roundi(full * 100.0) if cap > 0.0 else "Rounds loaded in your guns. No gun uses ammunition yet.",
			"Last minute: %s made, %s fired." % [num(made[2]), num(made[3])]]})
	if bool(s.get("power_metered", false)):
		var used := float(s.power_used)
		var supply := float(s.power_supply)
		var short := used > supply + 0.05
		var free := supply - used
		out.append({"key": "power", "name": "Power", "amount": num(ceilf(used - 0.05)), "after": "/ %s MW" % num(supply),
			"note": "SHORT" if short else "%s free" % num(maxf(free, 0.0)), "note_col": C_BAD if short else C_MUTED,
			"col": C_BAD if short else C_TEXT, "fill": used / maxf(supply, 0.001),
			"bar": C_BAD if short else Palette.ASC_GLOW, "tip": [
				"Megawatts used by everything placed, of what your generators supply.",
				"Short by %s MW: conveyors slow down first, then production, then energy weapons. Build a generator (V, G)." % Hud.mw(used - supply) if short
				else "Only structures that need at most the free %s MW can be placed; conveyors always can. Generators (V, G) add supply." % Hud.mw(maxf(free, 0.0))]})
	return out


func _draw() -> void:
	var font := get_theme_default_font()
	for e in rects:
		var r: Rect2 = e[0]
		var c: Dictionary = e[1]
		draw_rect(r, Color(0.03, 0.04, 0.05, 0.85))
		draw_rect(r, Color(1.0, 0.85, 0.4) if c == _tip_cell else Color(0.45, 0.5, 0.55, 0.9), false, 1.0)
		ICONS.draw_resource(self, c.key, Rect2(r.position + Vector2(5, 14), Vector2(26, 26)))
		var x := r.position.x + 36.0
		var w := r.end.x - x - 6.0
		draw_string(font, Vector2(x, r.position.y + 15), c.name, HORIZONTAL_ALIGNMENT_LEFT, -1, 12, C_MUTED)
		draw_string(font, Vector2(x, r.position.y + 15), c.note, HORIZONTAL_ALIGNMENT_RIGHT, w, 12, c.note_col)
		draw_string(font, Vector2(x, r.position.y + 36), c.amount, HORIZONTAL_ALIGNMENT_LEFT, -1, 18, c.col)
		var aw := font.get_string_size(c.amount, HORIZONTAL_ALIGNMENT_LEFT, -1, 18).x
		draw_string(font, Vector2(x + aw + 4, r.position.y + 36), c.after, HORIZONTAL_ALIGNMENT_LEFT, -1, 12, C_MUTED)
		if float(c.fill) >= 0.0:
			var b := Rect2(x, r.position.y + 44, w, 5)
			draw_rect(b, Color(1, 1, 1, 0.14))
			draw_rect(Rect2(b.position, Vector2(w * clampf(c.fill, 0.0, 1.0), b.size.y)), c.bar)


func _draw_tip() -> void:
	if _tip_cell.is_empty():
		return
	var font := get_theme_default_font()
	var body := "\n".join(PackedStringArray(_tip_cell.tip))
	var h := 16.0 + font.get_multiline_string_size(body, HORIZONTAL_ALIGNMENT_LEFT, TIP_W - 16, 13).y
	var x := clampf(get_local_mouse_position().x - 20.0, 8.0, maxf(8.0, size.x - TIP_W - 8.0))
	var box := Rect2(Vector2(x, bottom + 6.0), Vector2(TIP_W, h))
	_tip.draw_rect(box, Color(0.02, 0.02, 0.03, 1.0))
	_tip.draw_rect(box, Color(0.45, 0.5, 0.55), false, 1.0)
	_tip.draw_multiline_string(font, box.position + Vector2(8, 20), body, HORIZONTAL_ALIGNMENT_LEFT, TIP_W - 16, 13, -1,
		Color(0.85, 0.88, 0.92))


## A whole number with thousands separators, rounded down: "12,345".
static func num(v: float) -> String:
	var digits := str(int(v))
	var out := ""
	while digits.length() > 3 and digits[-4] != "-":
		out = "," + digits.right(3) + out
		digits = digits.left(-3)
	return digits + out


static func _signed(v: int) -> String:
	return ("+" if v > 0 else "") + num(v)


static func _rate(v: int) -> String:
	return "%s/min" % _signed(v)


static func _rate_col(v: int) -> Color:
	return C_MUTED if v == 0 else (C_GOOD if v > 0 else C_BAD)
