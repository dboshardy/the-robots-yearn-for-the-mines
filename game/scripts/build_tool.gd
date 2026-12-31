class_name BuildTool
extends Node3D
## Placing walls, conveyors, guns and buildings.
##
## Two build menus, StarCraft style, also shown as buttons on the command
## card. B, defense and logistics: W wall, G machine gun, A autocannon,
## M mortar, Y Gatling gun, F flamethrower, L lancer, P arc projector, K heavy cannon, C conveyor, H hub,
## D depot, E seismic sensor, T trench, N mine field, Z laser mine field,
## Q electric mine field. V, mining and production: S small
## drill, L large drill, C crystal drill, P munitions plant, F small
## robotics factory, M medium factory, H heavy (large) factory, G the generator
## the landing site suits (solar array, wind turbine or reactor). X demolish.
## While placing, B or V goes back to that menu; Esc or right click leaves.
## Sites build from the Core's store when the conveyor network joins them
## to the Core (walls: when an end meets a gun or building on it), within
## 64 m of the Core, or from a built depot's stock within 32 m of it;
## otherwise the ghost says "not supplied" and shows those rings. Conveyors
## and depots build anywhere.
## Trenches: left-drag like a wall; units walk over them. Mine fields (all three):
## left-drag a rectangle (up to 32 m a side); the mouse wheel sets the mine
## spacing (2.5 to 8 m) and the ghost shows each mine, the count and cost.
## Walls and conveyors: left-drag from start to end. Angles snap to 15
## degrees (G toggles snapping, hold Ctrl for a free angle). Wall ends snap
## to nearby wall ends and guns. Conveyors need one end on a building with a
## free port or at the end of a conveyor; the other may be open ground to
## continue from. Which end is drawn first does not matter.
## Guns and buildings: left click to place. Tab switches Auto and Manual:
## Auto also lays the conveyor that connects the new node to the nearest
## one that can feed it (drills: that can take their ore); Manual places the
## node only and shows that connection as a ghost. Guns face away from the
## Core (R turns them 45 degrees); guns placed on a wall stand on top of it.
## The ghost is green when the spot is valid, red with the reason when not,
## and the label shows the cost in ore.

const M := preload("res://scripts/models.gd")
## Menu key -> structure kind, in button order.
const MENU_B := {
	KEY_W: "wall", KEY_G: "machine_gun", KEY_A: "autocannon", KEY_M: "mortar",
	KEY_Y: "gatling", KEY_F: "flamethrower", KEY_L: "lancer", KEY_P: "arc_projector", KEY_K: "heavy_cannon",
	KEY_C: "conveyor", KEY_H: "hub", KEY_D: "depot", KEY_E: "seismic_sensor",
	KEY_T: "trench", KEY_N: "mine_field", KEY_Z: "laser_field", KEY_Q: "arc_field",
}
## Mine fields: dragged as a rectangle, priced per mine.
const FIELDS := ["mine_field", "laser_field", "arc_field"]
## Ghost and field model of one mine, by field kind.
const FIELD_MINE := {"mine_field": "field_mine", "laser_field": "field_mine_laser", "arc_field": "field_mine_arc"}
const MENU_V := {
	KEY_S: "drill_small", KEY_L: "drill_large", KEY_C: "crystal_drill", KEY_P: "munitions_plant",
	KEY_F: "factory_small", KEY_M: "factory_medium", KEY_H: "factory_large", KEY_G: "generator",
}
## One line per kind for the menu button tooltips.
const TIPS := {
	"wall": "Drag between two points. Blocks drones; carries a conveyor line.",
	"machine_gun": "Fast fire, short range. Good against swarms.",
	"autocannon": "Slower, harder hits, longer range.",
	"mortar": "Shells an area at long range; has a minimum range.",
	"gatling": "Rotary barrels: twice the machine gun's rate, a little shorter range. Sweeps across a swarm. Takes chain, exploding or incendiary rounds.",
	"flamethrower": "A burning stream out to 16 m that hits everything along it and sets the swarm alight. Fuel comes as ammunition by conveyor.",
	"lancer": "Energy beam at long range. Breaks Ascendant shields. Needs no ammunition; costs crystals. Passes conveyor items on.",
	"arc_projector": "Energy arcs over a group at 32 m. Breaks Ascendant shields. Needs no ammunition; costs crystals. Passes conveyor items on.",
	"heavy_cannon": "Very heavy shells at 50 m; slow to fire and turn, 6 m minimum range. Breaks Ascendant shields. Fed by conveyor.",
	"conveyor": "Drag between two buildings or guns, either way. One line carries ammunition, the other ore and crystals; each runs whichever way it is needed. Joins sites to the Core's store.",
	"hub": "Splits and merges conveyor lines; filter and priority rules.",
	"depot": "Holds ore far from the Core; sites near it build from it.",
	"seismic_sensor": "Detects Hive tunnels within 40 m and marks where and when they surface. Shell the mark with mortars to collapse the tunnel.",
	"trench": "Drag between two points. Drones and breachers crawl through it at a fifth of their speed, warriors and tunnelers at 70%. Colony units in it take half damage.",
	"mine_field": "Drag a rectangle. Buried mines go off under the Hive (150 damage, 4 m splash). Builders rearm spent mines for 5 ore each. Mouse wheel: spacing.",
	"laser_field": "Drag a rectangle. Each mine fires a beam up into the one that sets it off (400 energy damage). Breaks Ascendant shields. Rearm: half the mine's ore. Mouse wheel: spacing.",
	"arc_field": "Drag a rectangle. Each mine discharges over 6 m (90 energy damage to everything in it). Rearm: half the mine's ore. Mouse wheel: spacing.",
	"reactor": "Supplies power. This site holds reactor fuel.",
	"solar_array": "Supplies power. This site gets the most sun.",
	"wind_turbine": "Supplies power. This site is windy.",
	"drill_small": "Mines ore from a deposit.",
	"drill_large": "Mines ore faster from a deposit.",
	"crystal_drill": "Mines crystals from a crystal deposit.",
	"munitions_plant": "Turns ore into shells for the guns.",
	"factory_small": "Builds builder bots. Scouts and anti-swarm units need robotics level 1 (research at the Core).",
	"factory_medium": "Builds walkers. Needs robotics level 2 (research at the Core).",
	"factory_large": "Builds heavy walkers. Needs robotics level 3 (research at the Core).",
}
## Button names where the full name does not fit.
const SHORT := {
	"factory_small": "Small factory", "factory_medium": "Medium factory",
	"factory_large": "Heavy factory", "munitions_plant": "Munitions plant",
	"seismic_sensor": "Seismic sensor", "mine_field": "Mine field",
	"laser_field": "Laser mines", "arc_field": "Electric mines", "arc_projector": "Arc projector",
	"heavy_cannon": "Heavy cannon", "reactor": "Reactor",
}
const MENU_NAMES := {"menu_b": "Defense and logistics", "menu_v": "Mining and production"}
const LABELS := {
	"wall": "Wall",
	"machine_gun": "Machine gun",
	"autocannon": "Autocannon",
	"mortar": "Mortar",
	"conveyor": "Conveyor",
	"hub": "Hub",
	"drill_small": "Small drill",
	"drill_large": "Large drill",
	"crystal_drill": "Crystal drill",
	"munitions_plant": "Munitions plant",
	"factory_small": "Small robotics factory",
	"factory_medium": "Medium robotics factory",
	"factory_large": "Large robotics factory",
	"depot": "Depot",
	"seismic_sensor": "Seismic sensor",
	"trench": "Trench",
	"mine_field": "Mine field",
	"laser_field": "Laser mine field",
	"arc_field": "Electric mine field",
	"lancer": "Lancer",
	"gatling": "Gatling gun",
	"flamethrower": "Flamethrower",
	"arc_projector": "Arc projector",
	"heavy_cannon": "Heavy cannon",
	"reactor": "Nuclear reactor",
	"solar_array": "Solar array",
	"wind_turbine": "Wind turbine",
	"menu_b": "Defense and logistics",
	"menu_v": "Mining and production",
	"demolish": "Demolish",
	"core": "Core",
}
const SNAP_DEG := 15.0
const END_SNAP := 3.0
const WALL_MAX := 48.0
const WALL_PIECE := 8.0
const WALL_HEIGHT := 3.6

var battle: Battle
var selection: Selection
var structures: StructureLayer
var hud: Hud
## Off until the colony has landed.
var enabled := false

var mode := ""
var snap := true
var auto := true
var _turn := 0.0  # extra facing for guns, radians
var _drag_from = null  # Vector2 while drawing a wall, trench, conveyor or mine field
## Meters between mines in a new mine field.
var mine_spacing := 4.0
var _ghost: Node3D
var _label: Label3D
var _ok_mat := _ghost_material(Color(0.35, 1.0, 0.45, 0.45))
var _bad_mat := _ghost_material(Color(1.0, 0.3, 0.25, 0.45))
var _link_mat := _ghost_material(Color(0.3, 0.9, 1.0, 0.5))
var _manual_mat := _ghost_material(Color(0.85, 0.55, 1.0, 0.4))
var _ring_mat := _ghost_material(Color(1.0, 1.0, 1.0, 0.35))
var _other_ring_mat := _ghost_material(Color(0.6, 0.8, 1.0, 0.18))
var _reach_mat := _ghost_material(Color(1.0, 0.85, 0.3, 0.3))


func _ready() -> void:
	_ghost = Node3D.new()
	_ghost.name = "Ghost"
	add_child(_ghost)
	_label = Label3D.new()
	_label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	_label.no_depth_test = true
	_label.font_size = 40
	_label.fixed_size = true
	_label.pixel_size = 0.0005
	_label.outline_size = 10
	add_child(_label)
	_set_mode("")


func _set_mode(m: String) -> void:
	mode = m
	_drag_from = null
	_turn = 0.0
	_clear_ghost()
	_label.text = ""
	_update_bar()


func _update_bar() -> void:
	if hud == null:
		return
	if not enabled:
		hud.build_text = ""
		return
	if mode == "":
		hud.build_text = "B defense and logistics   V mining and production   X demolish"
	elif in_menu():
		hud.build_text = "%s: pick a button or press its key   Esc close" % MENU_NAMES[mode]
	else:
		var extra := ""
		match mode:
			"wall", "conveyor", "trench":
				extra = "drag to draw   G snap %s   Ctrl free angle" % ("on" if snap else "off")
			"mine_field", "laser_field", "arc_field":
				extra = "drag a rectangle   mouse wheel: spacing %.1f m" % mine_spacing
			"demolish":
				extra = "click a structure (half its ore comes back)"
			_:
				extra = "click to place   Tab %s   R turn" % ("Auto (lays its conveyor)" if auto else "Manual (node only)")
		hud.build_text = "%s: %s   Esc or right click to leave" % [LABELS[mode], extra]


func _unhandled_input(event: InputEvent) -> void:
	if not enabled:
		return
	if event is InputEventKey and event.pressed and not event.echo:
		var k := (event as InputEventKey).keycode
		# B and V open their menu, close it, or switch to the other one.
		if k == KEY_B or k == KEY_V:
			var m := "menu_b" if k == KEY_B else "menu_v"
			_set_mode("" if mode == m else m)
			get_viewport().set_input_as_handled()
			return
		if k == KEY_X:
			_set_mode("" if mode == "demolish" else "demolish")
			get_viewport().set_input_as_handled()
			return
		if in_menu():
			var menu := _menu()
			if menu.has(k):
				choose(menu[k])
				get_viewport().set_input_as_handled()
				return
		if mode == "":
			return
		match k:
			KEY_ESCAPE:
				_set_mode("")
			KEY_G:
				snap = not snap
				_update_bar()
			KEY_TAB:
				auto = not auto
				_update_bar()
			KEY_R:
				_turn += PI / 4.0
			_:
				return
		get_viewport().set_input_as_handled()
		return
	if mode == "" or in_menu():
		return
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mode in FIELDS and mb.pressed and mb.button_index in [MOUSE_BUTTON_WHEEL_UP, MOUSE_BUTTON_WHEEL_DOWN]:
			var step := 0.5 if mb.button_index == MOUSE_BUTTON_WHEEL_UP else -0.5
			mine_spacing = clampf(mine_spacing + step, 2.5, 8.0)
			_update_bar()
			get_viewport().set_input_as_handled()
			return
		if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
			_set_mode("")
			get_viewport().set_input_as_handled()
		elif mb.button_index == MOUSE_BUTTON_LEFT:
			var hit = selection.ground_hit(mb.position)
			get_viewport().set_input_as_handled()
			if hit == null:
				return
			var p := Vector2(hit.x, hit.z)
			match mode:
				"wall":
					if mb.pressed:
						_drag_from = _snap_end(p)
					elif _drag_from != null:
						var plan := _wall_plan(_drag_from, p, mb.ctrl_pressed)
						if plan.ok:
							battle.place("wall", plan.a.x, plan.a.y, plan.b.x, plan.b.y, 0.0)
						_drag_from = null
				"trench":
					if mb.pressed:
						_drag_from = (p / 2.0).round() * 2.0
					elif _drag_from != null:
						var plan := _trench_plan(_drag_from, p, mb.ctrl_pressed)
						if plan.ok:
							battle.place("trench", plan.a.x, plan.a.y, plan.b.x, plan.b.y, 0.0)
						_drag_from = null
				"mine_field", "laser_field", "arc_field":
					if mb.pressed:
						_drag_from = p
					elif _drag_from != null:
						var c: Dictionary = battle.check_field(mode, _drag_from.x, _drag_from.y, p.x, p.y, mine_spacing)
						if c.ok:
							battle.place(mode, _drag_from.x, _drag_from.y, p.x, p.y, mine_spacing)
						_drag_from = null
				"conveyor":
					if mb.pressed:
						_drag_from = p
					elif _drag_from != null:
						var plan := _belt_plan(_drag_from, p, mb.ctrl_pressed)
						if plan.ok:
							battle.place("conveyor", plan.ax, plan.az, plan.bx, plan.bz, 0.0)
						_drag_from = null
				"demolish":
					if mb.pressed:
						var id := structures.structure_near(p, 4.0)
						if id >= 0 and structures.records[id].kind != "core":
							battle.demolish(id)
				_:
					if mb.pressed:
						var c: Dictionary = battle.check_place(mode, p.x, p.y, p.x, p.y)
						if c.ok:
							var link: Dictionary = battle.plan_link(mode, c.x, c.z)
							battle.place(mode, c.x, c.z, c.x, c.z, _facing(Vector2(c.x, c.z)))
							if auto and link.ok:
								battle.place("conveyor", link.ax, link.az, link.bx, link.bz, 0.0)
	elif event is InputEventMouseMotion and _drag_from != null:
		get_viewport().set_input_as_handled()


## True while a placement or demolish tool takes clicks.
func placing() -> bool:
	return mode != "" and not in_menu()


func in_menu() -> bool:
	return mode == "menu_b" or mode == "menu_v"


## The open menu: key -> kind, with the generator the landing site suits.
func _menu() -> Dictionary:
	if mode == "menu_b":
		return MENU_B
	var menu := MENU_V.duplicate()
	var gen := String(battle.stats().get("generator", ""))
	if gen == "":
		menu.erase(KEY_G)
	else:
		menu[KEY_G] = gen
	return menu


## Starts placing `kind` from a menu, if it can be afforded.
func choose(kind: String) -> void:
	if unavailable(kind) == "":
		_set_mode(kind)


## Why `kind` cannot be built now, or "".
func unavailable(kind: String) -> String:
	var st: Dictionary = battle.stats()
	if bool(st.get("debug", false)):
		return ""
	if float(st.get("ore", 0.0)) < Battle.ore_cost(kind) and not kind in ["wall", "conveyor", "trench"] + FIELDS:
		return "Not enough ore (%d needed)" % int(Battle.ore_cost(kind))
	if float(st.get("crystals", 0.0)) < Battle.crystal_cost(kind):
		return "Not enough crystals (%d needed)" % int(Battle.crystal_cost(kind))
	var load := Battle.power_load(kind)
	var free := float(st.get("power_supply", 0.0)) - float(st.get("power_used", 0.0))
	if bool(st.get("power_metered", false)) and kind != "conveyor" and load > 0.0 and load > free + 0.001:
		return "Not enough power (%s MW needed, %s free): build a generator (V, G)" % [Hud.mw(load), Hud.mw(maxf(free, 0.0))]
	return ""


## Power part of a price: what `kind` uses or supplies, or "".
static func power_text(kind: String) -> String:
	if Battle.power_output(kind) > 0.0:
		return "+%s MW" % Hud.mw(Battle.power_output(kind))
	var load := Battle.power_load(kind)
	if load <= 0.0:
		return ""
	if kind == "conveyor":
		return "%.2f MW/m" % load
	if kind in FIELDS:
		return "%.2f MW/mine" % load
	return "%s MW" % Hud.mw(load)


## Buttons for the open menu: [key, label, tooltip, action, disabled reason].
func menu_buttons() -> Array:
	var out := []
	var menu := _menu()
	for k in menu:
		var kind: String = menu[k]
		var cost := "%d ore" % int(Battle.ore_cost(kind))
		if kind in ["wall", "conveyor", "trench"]:
			cost = "%d ore/m" % int(Battle.ore_cost(kind))
		elif kind in FIELDS:
			cost = "%d ore/mine" % int(Battle.ore_cost(kind))
		if Battle.crystal_cost(kind) > 0.0:
			cost += " %d cr" % int(Battle.crystal_cost(kind))
		var power := power_text(kind)
		if power != "":
			cost += "   " + power
		var why := unavailable(kind)
		out.append([OS.get_keycode_string(k), SHORT.get(kind, LABELS[kind]), TIPS.get(kind, ""),
			"build:%s" % kind, why, cost])
	out.append(["Esc", "Back", "Close this menu.", "menu_close", "", ""])
	return out


func _process(_delta: float) -> void:
	if not enabled or not placing() or battle == null:
		_clear_ghost()
		return
	var vp := get_viewport()
	var hit = selection.ground_hit(vp.get_mouse_position())
	if hit == null:
		_clear_ghost()
		_label.text = ""
		return
	var p := Vector2(hit.x, hit.z)
	_clear_ghost()
	match mode:
		"wall":
			if _drag_from == null:
				_add_marker(_snap_end(p), _ok_mat)
				_label.text = ""
			else:
				_wall_ghost(_wall_plan(_drag_from, p, Input.is_key_pressed(KEY_CTRL)))
		"trench":
			if _drag_from == null:
				_add_marker((p / 2.0).round() * 2.0, _ok_mat)
				_label.text = ""
			else:
				_trench_ghost(_trench_plan(_drag_from, p, Input.is_key_pressed(KEY_CTRL)))
		"mine_field", "laser_field", "arc_field":
			_field_ghost(_drag_from if _drag_from != null else p, p)
		"conveyor":
			if _drag_from == null:
				_add_marker(p, _link_mat)
				_label.position = Vector3(p.x, battle.height_at(p.x, p.y) + 4.0, p.y)
				_label.text = "%d ore per m" % int(Battle.ore_cost("conveyor"))
				_label.modulate = Color(0.6, 1, 0.6)
			else:
				_belt_ghost(_belt_plan(_drag_from, p, Input.is_key_pressed(KEY_CTRL)))
		"demolish":
			var id := structures.structure_near(p, 4.0)
			_label.text = ""
			if id >= 0:
				var r: Dictionary = structures.records[id]
				_label.text = "core cannot be removed" if r.kind == "core" else "remove %s" % LABELS.get(r.kind, r.kind)
				_label.modulate = Color(1, 0.5, 0.4)
				_label.position = r.pos + Vector3(0, 6, 0)
		_:
			_node_ghost(p)
	var lines := ["wall", "trench"] + FIELDS
	if mode != "conveyor" and mode != "demolish" and mode != "depot" and not battle.in_reach(mode, p.x, p.y, auto and not mode in lines):
		_label.text += "\nnot supplied: connect it by conveyor (Tab: Auto lays one), or build within %d m of the Core or %d m of a depot" % [
			int(Battle.supply_reach().x), int(Battle.supply_reach().y)]
		_label.modulate = Color(1, 0.8, 0.35)
		_show_reach()


## Rings around the Core and each depot: where sites can draw ore.
func _show_reach() -> void:
	var reach := Battle.supply_reach()
	for id in structures.records:
		var s: Dictionary = structures.records[id]
		if s.kind == "core" or (s.kind == "depot" and s.built):
			var r: float = reach.x if s.kind == "core" else reach.y
			_add_ring(Vector3(s.pos.x, s.pos.y + 0.2, s.pos.z), r, _reach_mat)


## Wall end snapping: to a nearby wall end or gun, else to the 2 m grid.
func _snap_end(p: Vector2) -> Vector2:
	var best := p
	var best_d := END_SNAP
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var pts: Array = [r.a, r.b] if r.kind == "wall" else [Vector2(r.pos.x, r.pos.z)]
		if r.kind != "wall" and Battle.weapon_range(r.kind).y == 0.0:
			continue
		for q in pts:
			var d := p.distance_to(q)
			if d < best_d:
				best_d = d
				best = q
	if best_d < END_SNAP:
		return best
	return (p / 2.0).round() * 2.0


## End point of a drag from `a` toward `p`, snapped to 15 degree steps.
func _snapped(a: Vector2, p: Vector2, free: bool) -> Vector2:
	var d := p - a
	var length := minf(d.length(), WALL_MAX)
	var ang := d.angle()
	if snap and not free:
		var step := deg_to_rad(SNAP_DEG)
		ang = roundf(ang / step) * step
	return a + Vector2.from_angle(ang) * length


func _wall_plan(a: Vector2, p: Vector2, free: bool) -> Dictionary:
	var b := _snapped(a, p, free)
	# An end close to a wall end or gun joins it exactly.
	var joined := _snap_end(b)
	if joined.distance_to(b) < END_SNAP and joined != (b / 2.0).round() * 2.0:
		b = joined
	var c: Dictionary = battle.check_place("wall", a.x, a.y, b.x, b.y)
	return {"a": a, "b": b, "ok": c.ok, "reason": c.reason, "cost": c.get("cost", 0.0)}


## Conveyor from a drag: the core snaps the ends to buildings and conveyor
## ends; angles snap from the snapped start.
func _belt_plan(a: Vector2, p: Vector2, free: bool) -> Dictionary:
	var first: Dictionary = battle.check_belt(a.x, a.y, p.x, p.y)
	var start := Vector2(first.ax, first.az)
	var b := _snapped(start, p, free)
	var c: Dictionary = battle.check_belt(start.x, start.y, b.x, b.y)
	if not c.ok and first.ok:
		# The exact cursor point may reach a building the snapped one misses.
		c = first
	return c


func _wall_ghost(plan: Dictionary) -> void:
	var a: Vector2 = plan.a
	var b: Vector2 = plan.b
	var length := a.distance_to(b)
	var mat: Material = _ok_mat if plan.ok else _bad_mat
	if length > 0.5:
		var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
		var d := (b - a) / pieces
		for k in pieces:
			var c := a + d * (k + 0.5)
			var mi := MeshInstance3D.new()
			mi.mesh = M.get_mesh("wall")
			mi.material_override = mat
			mi.position = Vector3(c.x, battle.height_at(c.x, c.y), c.y)
			mi.rotation.y = -atan2(d.y, d.x)
			mi.scale = Vector3(d.length() / WALL_PIECE, 1, 1)
			_ghost.add_child(mi)
	var mid := a.lerp(b, 0.5)
	_label.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 6.0, mid.y)
	_label.text = "%.0f m, %d ore" % [length, int(plan.cost)] if plan.ok else "%.0f m: %s" % [length, plan.reason]
	_label.modulate = Color(0.6, 1, 0.6) if plan.ok else Color(1, 0.5, 0.4)


func _trench_plan(a: Vector2, p: Vector2, free: bool) -> Dictionary:
	var b := _snapped(a, p, free)
	var c: Dictionary = battle.check_place("trench", a.x, a.y, b.x, b.y)
	return {"a": a, "b": b, "ok": c.ok, "reason": c.reason, "cost": c.get("cost", 0.0)}


func _trench_ghost(plan: Dictionary) -> void:
	var a: Vector2 = plan.a
	var b: Vector2 = plan.b
	var length := a.distance_to(b)
	var mat: Material = _ok_mat if plan.ok else _bad_mat
	if length > 0.5:
		var pieces := maxi(1, ceili(length / WALL_PIECE - 0.15))
		var d := (b - a) / pieces
		for k in pieces:
			var c := a + d * (k + 0.5)
			var mi := MeshInstance3D.new()
			mi.mesh = M.get_mesh("trench")
			mi.material_override = mat
			mi.position = Vector3(c.x, battle.height_at(c.x, c.y) + 0.05, c.y)
			mi.rotation.y = -atan2(d.y, d.x)
			mi.scale = Vector3(d.length() / WALL_PIECE, 2.0, 1)
			_ghost.add_child(mi)
	var mid := a.lerp(b, 0.5)
	_label.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 4.0, mid.y)
	_label.text = "Trench %.0f m, %d ore" % [length, int(plan.cost)] if plan.ok else "%.0f m: %s" % [length, plan.reason]
	_label.modulate = Color(0.6, 1, 0.6) if plan.ok else Color(1, 0.5, 0.4)


## Mine field ghost: the snapped rectangle's border and every mine.
func _field_ghost(a: Vector2, p: Vector2) -> void:
	var c: Dictionary = battle.check_field(mode, a.x, a.y, p.x, p.y, mine_spacing)
	if not c.has("lo"):
		return
	var ok: bool = c.ok or _drag_from == null
	var mat: Material = _ok_mat if ok else _bad_mat
	var lo: Vector2 = c.lo
	var hi: Vector2 = c.hi
	var corners := [lo, Vector2(hi.x, lo.y), hi, Vector2(lo.x, hi.y)]
	for k in 4:
		var p0: Vector2 = corners[k]
		var p1: Vector2 = corners[(k + 1) % 4]
		var mi := MeshInstance3D.new()
		mi.mesh = M.get_mesh("field_tape")
		mi.material_override = mat
		var mid := (p0 + p1) * 0.5
		mi.position = Vector3(mid.x, battle.height_at(mid.x, mid.y), mid.y)
		mi.rotation.y = -atan2(p1.y - p0.y, p1.x - p0.x)
		mi.scale = Vector3(p0.distance_to(p1), 3.0, 6.0)
		_ghost.add_child(mi)
	if _drag_from != null:
		for m in c.mines:
			var mi := MeshInstance3D.new()
			mi.mesh = M.get_mesh(FIELD_MINE[mode])
			mi.material_override = mat
			mi.position = Vector3(m.x, battle.height_at(m.x, m.y) + 0.05, m.y)
			mi.scale = Vector3(1.3, 3.0, 1.3)
			_ghost.add_child(mi)
	var top := (lo + hi) * 0.5
	_label.position = Vector3(top.x, battle.height_at(top.x, top.y) + 4.0, top.y)
	var size := "%.0f x %.0f m" % [hi.x - lo.x, hi.y - lo.y]
	if _drag_from == null:
		_label.text = "%s: drag a rectangle, spacing %.1f m (mouse wheel)" % [LABELS[mode], mine_spacing]
	elif c.ok:
		_label.text = LABELS[mode] + " %s: %d mines %.1f m apart, %d ore" % [size, c.mines.size(), float(c.spacing), int(c.cost)]
		if float(c.mw) > 0.0:
			_label.text += ", %s MW" % Hud.mw(c.mw)
	else:
		_label.text = "%s: %s" % [size, c.reason]
	_label.modulate = Color(0.6, 1, 0.6) if ok else Color(1, 0.5, 0.4)


func _belt_ghost(plan: Dictionary) -> void:
	var a := Vector2(plan.ax, plan.az)
	var b := Vector2(plan.bx, plan.bz)
	# Square out of each port: the run may turn at up to two corners.
	var pts: PackedFloat32Array = plan.get("points", PackedFloat32Array([a.x, a.y, b.x, b.y]))
	for k in range(0, pts.size() - 2, 2):
		_add_belt(Vector2(pts[k], pts[k + 1]), Vector2(pts[k + 2], pts[k + 3]), _link_mat if plan.ok else _bad_mat)
	# The ports the ends attach to.
	_add_marker(a, _link_mat if plan.ok else _bad_mat)
	_add_marker(b, _link_mat if plan.ok else _bad_mat)
	var mid := a.lerp(b, 0.5)
	_label.position = Vector3(mid.x, battle.height_at(mid.x, mid.y) + 4.0, mid.y)
	if plan.ok:
		_label.text = "%.0f m, %d ore, %.1f MW%s" % [plan.len, int(plan.cost), float(plan.len) * Battle.power_load("conveyor"), "" if plan.linked else ", continue from its end"]
	else:
		_label.text = "%.0f m: %s" % [plan.len, plan.reason]
	_label.modulate = Color(0.6, 1, 0.6) if plan.ok else Color(1, 0.5, 0.4)


func _node_ghost(p: Vector2) -> void:
	var c: Dictionary = battle.check_place(mode, p.x, p.y, p.x, p.y)
	var at := Vector2(c.x, c.z)
	var y := battle.height_at(at.x, at.y)
	var on_wall: bool = c.get("on_wall", false)
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh(mode)
	mi.material_override = _ok_mat if c.ok else _bad_mat
	mi.position = Vector3(at.x, y + (WALL_HEIGHT if on_wall else 0.0), at.y)
	mi.rotation.y = -_facing(at) - PI / 2.0
	_ghost.add_child(mi)
	var r := Battle.weapon_range(mode)
	var sense := Battle.sensor_range(mode)
	if sense > 0.0:
		_add_ring(Vector3(at.x, y + 0.2, at.y), sense, _reach_mat)
		for id in structures.records:
			var s: Dictionary = structures.records[id]
			var sr := Battle.sensor_range(s.kind)
			var sp := Vector2(s.pos.x, s.pos.z)
			if sr > 0.0 and sp.distance_to(at) < sr + sense:
				_add_ring(Vector3(sp.x, s.pos.y + 0.15, sp.y), sr, _other_ring_mat)
	if r.y > 0.0:
		_add_ring(Vector3(at.x, y + 0.2, at.y), r.y, _ring_mat)
		if r.x > 0.0:
			_add_ring(Vector3(at.x, y + 0.2, at.y), r.x, _bad_mat)
		# Ranges of the guns nearby, to see what the new one would overlap.
		for id in structures.records:
			var s: Dictionary = structures.records[id]
			var sr := Battle.weapon_range(s.kind)
			if sr.y == 0.0:
				continue
			var sp := Vector2(s.pos.x, s.pos.z)
			if sp.distance_to(at) < sr.y + r.y:
				_add_ring(Vector3(sp.x, s.pos.y + 0.15, sp.y), sr.y, _other_ring_mat)
	var cost := int(Battle.ore_cost(mode))
	var link_text := ""
	if c.ok:
		var link: Dictionary = battle.plan_link(mode, at.x, at.y)
		if link.ok:
			_add_belt(Vector2(link.ax, link.az), Vector2(link.bx, link.bz), _link_mat if auto else _manual_mat)
			link_text = " + %d conveyor" % int(link.cost) if auto else " (conveyor ~%d, lay it yourself)" % int(link.cost)
		elif not mode.begins_with("factory") and Battle.power_output(mode) <= 0.0:
			link_text = ", no conveyor in reach"
	_label.position = Vector3(at.x, y + 7.0, at.y)
	if c.ok:
		var crystals := int(Battle.crystal_cost(mode))
		var price := "%d ore" % cost if crystals == 0 else "%d ore, %d crystals" % [cost, crystals]
		if power_text(mode) != "":
			price += ", " + power_text(mode)
		_label.text = "%s%s: %s%s" % [LABELS[mode], " on wall" if on_wall else "", price, link_text]
	else:
		_label.text = c.reason
	_label.modulate = Color(0.6, 1, 0.6) if c.ok else Color(1, 0.5, 0.4)


## Guns face away from the Core, plus any R turns.
func _facing(at: Vector2) -> float:
	if mode == "wind_turbine":
		return StructureLayer.WIND_YAW
	var core := _core_pos()
	var d := at - core
	return (d.angle() if d.length() > 0.1 else 0.0) + _turn


func _core_pos() -> Vector2:
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		if r.kind == "core":
			return Vector2(r.pos.x, r.pos.z)
	return Vector2.ZERO


func _add_belt(a: Vector2, b: Vector2, mat: Material) -> void:
	var d := b - a
	if d.length() < 0.1:
		return
	var c := a.lerp(b, 0.5)
	var mi := MeshInstance3D.new()
	mi.mesh = M.get_mesh("belt")
	mi.material_override = mat
	mi.position = Vector3(c.x, battle.height_at(c.x, c.y) + 0.1, c.y)
	mi.rotation.y = -atan2(d.y, d.x)
	mi.scale = Vector3(d.length(), 1.4, 1)
	_ghost.add_child(mi)
	# Arrow head at the end shows which way items flow.
	var head := MeshInstance3D.new()
	var cm := CylinderMesh.new()
	cm.top_radius = 0.0
	cm.bottom_radius = 0.8
	cm.height = 1.6
	cm.radial_segments = 3
	head.mesh = cm
	head.material_override = mat
	var e := a + d * maxf(0.0, 1.0 - 2.0 / d.length())
	head.position = Vector3(e.x, battle.height_at(e.x, e.y) + 0.8, e.y)
	head.rotation = Vector3(0, -atan2(d.y, d.x), -PI / 2.0)
	_ghost.add_child(head)


func _add_marker(p: Vector2, mat: Material) -> void:
	var s := SphereMesh.new()
	s.radius = 0.6
	s.height = 1.2
	var mi := MeshInstance3D.new()
	mi.mesh = s
	mi.material_override = mat
	mi.position = Vector3(p.x, battle.height_at(p.x, p.y) + 0.6, p.y)
	_ghost.add_child(mi)


func _add_ring(at: Vector3, radius: float, mat: Material) -> void:
	var t := TorusMesh.new()
	t.inner_radius = radius - 0.25
	t.outer_radius = radius + 0.25
	t.rings = 64
	t.ring_segments = 3
	var mi := MeshInstance3D.new()
	mi.mesh = t
	mi.material_override = mat
	mi.position = at
	mi.scale = Vector3(1, 0.2, 1)
	_ghost.add_child(mi)


func _clear_ghost() -> void:
	for c in _ghost.get_children():
		c.queue_free()


static func _ghost_material(color: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.no_depth_test = false
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	return m
