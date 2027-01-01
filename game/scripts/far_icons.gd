class_name FarIcons
extends Control
## Strategic icons for far zoom. Past about 200 m a turret is a few pixels
## and a drone less than one, so each defense, Colony unit and Hive group
## in sight gets a flat screen-space icon on top of its model. The shape
## says what it is, the color whose it is:
##
## - Defenses (cyan): circle = machine gun or Gatling, square = autocannon,
##   big square = heavy cannon, half circle = mortar, triangle =
##   flamethrower, diamond = lancer, diamond with a dot = arc projector.
## - Colony units (green): chevron = walker, big chevron = heavy walker,
##   small square = anti-swarm, dot = scout, crew or builder.
## - Hive groups (red): a circle sized by group size, with the count.
##
## Icons fade in between FADE_FROM and FADE_TO meters of camera distance.
## Hive groups come from `hive_groups()`, which only lists groups in sight,
## so icons never show what the fog hides.

const FADE_FROM := 170.0
const FADE_TO := 260.0
const DEFENSE := Color(0.35, 0.85, 1.0)
const COLONY := Color(0.45, 1.0, 0.55)
const HIVE := Color(1.0, 0.28, 0.22)
const OUTLINE := Color(0.03, 0.04, 0.05, 0.85)

const SHAPES := {
	"machine_gun": "circle", "gatling": "circle",
	"autocannon": "square", "autocannon_double": "square",
	"heavy_cannon": "big_square", "mortar": "half_circle",
	"flamethrower": "triangle", "lancer": "diamond", "arc_projector": "diamond_dot",
}

var battle: Battle
var structures: StructureLayer
var others: StructureLayer
var rig: CameraRig
var _alpha := 0.0
var _font: Font


func _ready() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	_font = ThemeDB.fallback_font


## 0 when zoomed in, 1 at far zoom.
static func fade(distance: float) -> float:
	return smoothstep(FADE_FROM, FADE_TO, distance)


func _process(_delta: float) -> void:
	var a := fade(rig.distance) if rig else 0.0
	if a > 0.0 or _alpha > 0.0:
		queue_redraw()
	_alpha = a


func _draw() -> void:
	if _alpha <= 0.0 or battle == null:
		return
	var cam := get_viewport().get_camera_3d()
	if cam == null:
		return
	var view := get_viewport_rect().grow(16)
	for layer: StructureLayer in [structures, others]:
		if layer == null:
			continue
		for id in layer.records:
			var s: Dictionary = layer.records[id]
			var shape: String = SHAPES.get(s.kind, "")
			if shape == "":
				continue
			var w: Vector3 = s.pos + Vector3(0, 2.0, 0)
			if cam.is_position_behind(w):
				continue
			var p := cam.unproject_position(w)
			if view.has_point(p):
				var c := Color(StructureLayer.OTHER if layer.others else DEFENSE, _alpha * (1.0 if s.built else 0.45))
				_shape(shape, p, c)
	var kinds := battle.colony_kinds()
	var pos := battle.colony_positions()
	for i in mini(kinds.size(), pos.size()):
		var w := pos[i] + Vector3(0, 1.5, 0)
		if cam.is_position_behind(w):
			continue
		var p := cam.unproject_position(w)
		if view.has_point(p):
			_unit(Battle.kind_name(kinds[i]), p, Color(COLONY, _alpha))
	for g in battle.hive_groups():
		var w := Vector3(g.x, battle.height_at(g.x, g.y) + 1.0, g.y)
		if cam.is_position_behind(w):
			continue
		var p := cam.unproject_position(w)
		if not view.has_point(p):
			continue
		var r := clampf(3.0 + sqrt(g.z) * 0.9, 4.0, 16.0)
		draw_circle(p, r + 1.5, Color(OUTLINE, OUTLINE.a * _alpha))
		draw_circle(p, r, Color(HIVE, 0.85 * _alpha))
		if g.z >= 5.0:
			var t := str(int(g.z))
			var size := _font.get_string_size(t, HORIZONTAL_ALIGNMENT_LEFT, -1, 12)
			draw_string(_font, p + Vector2(-size.x * 0.5, r + 13.0), t, HORIZONTAL_ALIGNMENT_LEFT, -1, 12,
				Color(1, 0.85, 0.8, _alpha))


## A defense icon centered on `p`, with a dark rim so it reads on any ground.
func _shape(shape: String, p: Vector2, c: Color) -> void:
	var o := Color(OUTLINE, OUTLINE.a * c.a)
	match shape:
		"circle":
			draw_circle(p, 6.5, o)
			draw_circle(p, 5.0, c)
		"square":
			draw_rect(Rect2(p - Vector2(6.5, 6.5), Vector2(13, 13)), o)
			draw_rect(Rect2(p - Vector2(5, 5), Vector2(10, 10)), c)
		"big_square":
			draw_rect(Rect2(p - Vector2(8.5, 8.5), Vector2(17, 17)), o)
			draw_rect(Rect2(p - Vector2(7, 7), Vector2(14, 14)), c)
			draw_rect(Rect2(p - Vector2(2.5, 2.5), Vector2(5, 5)), o)
		"half_circle":
			draw_colored_polygon(_arc(p + Vector2(0, 2.5), 8.0), o)
			draw_colored_polygon(_arc(p + Vector2(0, 2.0), 6.2), c)
		"triangle":
			draw_colored_polygon(_tri(p, 9.0), o)
			draw_colored_polygon(_tri(p, 6.8), c)
		"diamond", "diamond_dot":
			draw_colored_polygon(_diamond(p, 8.5), o)
			draw_colored_polygon(_diamond(p, 6.5), c)
			if shape == "diamond_dot":
				draw_circle(p, 2.2, o)


func _unit(kind: String, p: Vector2, c: Color) -> void:
	var o := Color(OUTLINE, OUTLINE.a * c.a)
	match kind:
		"walker":
			draw_colored_polygon(_chevron(p, 7.0), o)
			draw_colored_polygon(_chevron(p, 5.0), c)
		"heavy_walker":
			draw_colored_polygon(_chevron(p, 10.0), o)
			draw_colored_polygon(_chevron(p, 7.5), c)
		"anti_swarm":
			draw_rect(Rect2(p - Vector2(4.5, 4.5), Vector2(9, 9)), o)
			draw_rect(Rect2(p - Vector2(3, 3), Vector2(6, 6)), c)
		_:
			draw_circle(p, 3.0, o)
			draw_circle(p, 2.0, c)


static func _arc(p: Vector2, r: float) -> PackedVector2Array:
	var pts := PackedVector2Array()
	for k in 9:
		var a := PI + PI * k / 8.0
		pts.append(p + Vector2(cos(a), sin(a)) * r)
	return pts


static func _tri(p: Vector2, r: float) -> PackedVector2Array:
	return PackedVector2Array([p + Vector2(0, -r), p + Vector2(r * 0.87, r * 0.5), p + Vector2(-r * 0.87, r * 0.5)])


static func _diamond(p: Vector2, r: float) -> PackedVector2Array:
	return PackedVector2Array([p + Vector2(0, -r), p + Vector2(r, 0), p + Vector2(0, r), p + Vector2(-r, 0)])


static func _chevron(p: Vector2, r: float) -> PackedVector2Array:
	return PackedVector2Array([p + Vector2(0, -r), p + Vector2(r, r * 0.8), p + Vector2(0, r * 0.3),
		p + Vector2(-r, r * 0.8)])
