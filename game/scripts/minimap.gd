extends Control
## Minimap, bottom left: terrain, fog, structures, Colony units, Hive groups
## in sight, threat arcs toward unscouted spawn nodes, scouted nodes, alert
## pings and the camera's view. Left click or drag moves the camera; right
## click moves the selected units there (Shift queues).

const SIZE := 210.0
const WARN_S := 30.0

var battle: Battle
var structures: Node
var others: Node
var selection: Node
var rig: Node3D
var alerts: Node

var _half := 256.0
var _terrain_tex: ImageTexture
var _fog_tex: ImageTexture
var _fog_t := 0.0
var _dragging := false


func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_STOP
	custom_minimum_size = Vector2(SIZE, SIZE)
	size = Vector2(SIZE, SIZE)
	visible = false


## Builds the terrain picture; call once the map exists.
func build() -> void:
	_half = battle.terrain_half()
	var n := battle.terrain_n()
	if n <= 0:
		return
	var heights := battle.terrain_heights()
	var blocked := battle.terrain_blocked()
	var wet := battle.terrain_wet()
	var trees := battle.terrain_trees()
	var water := Color(0.75, 0.85, 0.92) if battle.water_frozen() else Color(0.2, 0.38, 0.5)
	var lo := INF
	var hi := -INF
	for h in heights:
		lo = minf(lo, h)
		hi = maxf(hi, h)
	var img := Image.create(n, n, false, Image.FORMAT_RGB8)
	# Ground from the biome's palette, low to high; rock in its rock tone.
	var pal: Dictionary = TerrainLayer.PALETTES.get(battle.biome(), TerrainLayer.PALETTES["cratered"])
	var low: Color = pal.dark
	var high: Color = pal.light_tone
	var rock: Color = pal.rock_light
	var cover: Color = pal.get("flat_tone", low)
	var cover_mix: float = pal.get("flat_mix", 0.0)
	for z in n:
		for x in n:
			var c := rock
			if wet.size() == n * n and wet[z * n + x] != 0:
				c = water
			elif blocked[z * n + x] == 0:
				var h := heights[z * (n + 1) + x]
				var t := clampf((h - lo) / maxf(hi - lo, 0.01), 0.0, 1.0)
				c = low.lerp(high, t).lerp(cover, cover_mix * 0.8).lightened(0.15)
				if trees.size() == n * n and trees[z * n + x] != 0:
					c = c.lerp(Color(0.12, 0.26, 0.12), 0.6)
			img.set_pixel(x, z, c)
	_terrain_tex = ImageTexture.create_from_image(img)


func _process(delta: float) -> void:
	position = Vector2(10, get_viewport_rect().size.y - SIZE - 46)
	if not visible:
		return
	_fog_t += delta
	if _fog_t > 0.5:
		_fog_t = 0.0
		_update_fog()
	queue_redraw()


func _update_fog() -> void:
	var fog := battle.fog()
	var n := int(battle.fog_grid().x)
	if fog.is_empty() or n <= 0:
		_fog_tex = null
		return
	var img := Image.create(n, n, false, Image.FORMAT_RGBA8)
	for i in fog.size():
		var a := 0.7 if fog[i] == 0 else (0.4 if fog[i] == 1 else 0.0)
		img.set_pixel(i % n, i / n, Color(0, 0, 0, a))
	if _fog_tex == null or _fog_tex.get_width() != n:
		_fog_tex = ImageTexture.create_from_image(img)
	else:
		_fog_tex.update(img)


func to_map(x: float, z: float) -> Vector2:
	return Vector2((x + _half) / (2.0 * _half), (z + _half) / (2.0 * _half)) * SIZE


func to_world(p: Vector2) -> Vector2:
	return p / SIZE * 2.0 * _half - Vector2(_half, _half)


func _draw() -> void:
	var r := Rect2(Vector2.ZERO, Vector2(SIZE, SIZE))
	draw_rect(r.grow(3), Color(0, 0, 0, 0.75))
	if _terrain_tex:
		draw_texture_rect(_terrain_tex, r, false)
	_draw_structures()
	if _fog_tex:
		draw_texture_rect(_fog_tex, r, false)
	_draw_threats()
	# Colony units.
	for p in battle.colony_positions():
		draw_rect(Rect2(to_map(p.x, p.z) - Vector2(1, 1), Vector2(2, 2)), Color(0.4, 1.0, 0.5))
	# Hive groups in sight.
	for g in battle.hive_groups():
		draw_circle(to_map(g.x, g.y), clampf(1.5 + sqrt(g.z) * 0.6, 1.5, 7.0), Color(1.0, 0.25, 0.2))
	_draw_tunnels()
	_draw_pings()
	_draw_view()
	draw_rect(r, Color(0.7, 0.7, 0.75, 0.8), false, 1.0)


func _draw_structures() -> void:
	if others:
		for id in others.records:
			var s: Dictionary = others.records[id]
			if s.kind == "wall":
				draw_line(to_map(s.a.x, s.a.y), to_map(s.b.x, s.b.y), StructureLayer.OTHER, 1.5)
			elif s.kind != "conveyor":
				var r := 3.0 if s.kind == "core" else 1.5
				draw_rect(Rect2(to_map(s.pos.x, s.pos.z) - Vector2(r, r), Vector2(r, r) * 2.0), StructureLayer.OTHER)
	if structures == null:
		return
	for id in structures.records:
		var s: Dictionary = structures.records[id]
		var col := Color(0.35, 0.8, 1.0) if s.built else Color(0.5, 0.6, 0.7)
		match s.kind:
			"wall":
				draw_line(to_map(s.a.x, s.a.y), to_map(s.b.x, s.b.y), Color(0.85, 0.85, 0.9), 1.5)
			"conveyor":
				draw_line(to_map(s.a.x, s.a.y), to_map(s.b.x, s.b.y), Color(1.0, 0.85, 0.2, 0.8), 1.0)
			"trench":
				draw_line(to_map(s.a.x, s.a.y), to_map(s.b.x, s.b.y), Color(0.65, 0.5, 0.3), 1.5)
			"mine_field", "laser_field", "arc_field":
				var lo := to_map(s.a.x, s.a.y)
				var hi := to_map(s.b.x, s.b.y)
				draw_rect(Rect2(lo, hi - lo).abs(), Color(0.95, 0.3, 0.2, 0.7), false, 1.0)
			"core":
				draw_rect(Rect2(to_map(s.pos.x, s.pos.z) - Vector2(3, 3), Vector2(6, 6)), Color(0.3, 1.0, 1.0))
			_:
				draw_rect(Rect2(to_map(s.pos.x, s.pos.z) - Vector2(1.5, 1.5), Vector2(3, 3)), col)


## Detected tunnels: a line from the dig front to a red circle on the exit.
func _draw_tunnels() -> void:
	for t in battle.tunnels():
		var e: Vector3 = t.exit
		var h: Vector3 = t.head
		var col := Color(1.0, 0.2, 0.15) if bool(t.detected) else Color(0.9, 0.6, 0.3)
		if bool(t.detected):
			draw_line(to_map(h.x, h.z), to_map(e.x, e.z), Color(col, 0.7), 1.0)
		var blink := 0.6 + 0.4 * sin(Time.get_ticks_msec() * 0.01)
		draw_arc(to_map(e.x, e.z), 4.0, 0, TAU, 16, Color(col, blink), 2.0)


## Arcs toward spawn nodes not yet scouted; markers on scouted ones. Arcs
## brighten when the node's wave is due within WARN_S.
func _draw_threats() -> void:
	var core: Vector3 = rig.home
	var c := to_map(core.x, core.z)
	for t in battle.threats():
		var due: bool = float(t.next_wave_s) < WARN_S
		var col := Color(1.0, 0.3, 0.2)
		# Its waves go for another miner: no arc toward the player.
		if not bool(t.at_player):
			if not bool(t.seen):
				continue
			col = StructureLayer.OTHER
		col.a = 0.75 if due else 0.35
		if bool(t.seen):
			var p := to_map(t.x, t.z)
			draw_colored_polygon(PackedVector2Array([p + Vector2(0, -5), p + Vector2(5, 0), p + Vector2(0, 5), p + Vector2(-5, 0)]), col)
			continue
		var b: float = t.bearing
		var s: float = t.spread
		var pts := PackedVector2Array()
		var r0 := 30.0
		var r1 := SIZE * 0.75
		for k in 9:
			var a := b - s + 2.0 * s * k / 8.0
			pts.append(c + Vector2(cos(a), sin(a)) * r1)
		for k in 9:
			var a := b + s - 2.0 * s * k / 8.0
			pts.append(c + Vector2(cos(a), sin(a)) * r0)
		var clipped := Geometry2D.intersect_polygons(pts, PackedVector2Array([Vector2.ZERO, Vector2(SIZE, 0), Vector2(SIZE, SIZE), Vector2(0, SIZE)]))
		for poly in clipped:
			draw_colored_polygon(poly, Color(col.r, col.g, col.b, col.a * 0.6))


func _draw_pings() -> void:
	if alerts == null:
		return
	for a in alerts.recent(4.0):
		var age: float = a.age
		var p := to_map(a.at.x, a.at.z)
		var k := fmod(age, 1.0)
		draw_arc(p, 4.0 + 12.0 * k, 0, TAU, 20, Color(a.color.r, a.color.g, a.color.b, 1.0 - k), 2.0)


## The ground the camera sees.
func _draw_view() -> void:
	if selection == null:
		return
	var vp := get_viewport_rect().size
	var pts := PackedVector2Array()
	for s in [Vector2(0, 0), Vector2(vp.x, 0), Vector2(vp.x, vp.y), Vector2(0, vp.y)]:
		var hit = selection.ground_hit(s)
		if hit == null:
			return
		pts.append(to_map(hit.x, hit.z))
	pts.append(pts[0])
	draw_polyline(pts, Color(1, 1, 1, 0.8), 1.0)


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_LEFT:
			_dragging = mb.pressed
			if mb.pressed:
				_look(mb.position)
			accept_event()
		elif mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
			var ids: PackedInt64Array = selection.selected_ids()
			if not ids.is_empty():
				var w := to_world(mb.position)
				battle.order_move(ids, w.x, w.y, mb.shift_pressed)
			accept_event()
	elif event is InputEventMouseMotion and _dragging:
		_look((event as InputEventMouseMotion).position)
		accept_event()


func _look(p: Vector2) -> void:
	var w := to_world(p.clamp(Vector2.ZERO, Vector2(SIZE, SIZE)))
	rig.position = Vector3(w.x, rig.position.y, w.y)
