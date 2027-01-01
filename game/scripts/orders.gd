class_name OrderTool
extends Node3D
## Orders for selected units and for the structure shown in the panel,
## control groups, and the command card the HUD draws.
##
## Units: right click moves (Selection). M then click: move. T then click:
## patrol between where each unit stands and that point. G then click a
## structure: guard it. R: retreat to the Core. H: hold ground (Selection).
## Ctrl+number: make a control group of the selection. Shift+number: add
## the selection to it. Number: select the group; twice quickly: center the
## camera on it.
##
## Guns: F free fire, H hold fire. A then drag around the gun: field of
## fire, from where the drag starts to where it ends, out to the farthest
## point dragged (at most the gun's range). C then click: cover point.
## T then click near an enemy: focus on it. Mortars: S then click: fire
## at that spot; Shift-click adds more spots, shelled in turn.
## Hubs: F cycles what passes (anything, ore only, ammunition only), O
## switches between splitting evenly and filling outputs in order.
## Conveyors: F cycles what they carry. Depots: Q and W lower and raise the
## ore target by 50, E and R the crate target by 4.
## Factories: Q, W, E queue the units the factory builds, C cancels the last.
## Upgrades: U raises a gun's, wall's or hub's level, or adds a conveyor
## line; S speeds a conveyor up. Walls take one add-on: W concertina wire,
## O obstacles, C claymores, E bouncing betties, Z electrified. Backspace
## cancels an upgrade in progress (its cost comes back).
## Core: research R range, D damage, A health and armor, W wall durability,
## S conveyor speed, E conveyor durability, C combat robotics; Backspace cancels it.
## Abilities: E makes every selected unit that has one use it (walker
## Overdrive, scout Sprint, builder bot Emergency repair). Mortars: Q then
## click: Barrage, 8 shells on that point over 3 s. Scouts: F then click:
## Flare, lights up 20 m around a point within 80 m for 15 s.
## Esc or right click cancels a pending order.

const ABILITY_LABELS := {"builder_bot": "Repair"}
const ABILITY_TIPS := {
	"walker": "double fire rate for 6 s",
	"scout": "double speed for 5 s",
	"builder_bot": "heals structures within 12 m by 30% of their health",
}
const GROUP_KEYS := [KEY_1, KEY_2, KEY_3, KEY_4, KEY_5, KEY_6, KEY_7, KEY_8, KEY_9, KEY_0]
## Item bits: 1 ore, 2 crystals, 4 ammunition.
const FILTERS := [7, 1, 2, 4, 3, 5]
const FILTER_NAMES := {7: "anything", 1: "ore only", 2: "crystals only", 4: "ammunition only",
	3: "ore and crystals", 5: "ore and ammunition", 6: "crystals and ammunition", 0: "nothing"}
const GUNS := ["machine_gun", "autocannon", "mortar", "lancer", "arc_projector", "heavy_cannon", "gatling", "flamethrower"]
## What each ammunition type does, by number (Battle.ammo_name).
const AMMO_TIPS := [
	"Standard rounds.",
	"Chain shot: 90% on the target and 60% on up to 2 units just behind it. 1.5x rounds per shot.",
	"Exploding shot: 80% on the target, 50% to the rest within 1.8 m. 1.5x rounds per shot.",
	"Incendiary: 70% on the target; sets it and those within 1.2 m alight. 1.5x rounds per shot.",
]
const DOUBLE_TAP := 0.4
const FACTORY_KEYS := [KEY_Q, KEY_W, KEY_E]
const FACTORY_KEY_TEXT := ["Q", "W", "E"]
## Wall add-ons: key, key text, add-on key for Battle.upgrade, label, what it does.
const ADDONS := [
	[KEY_W, "W", "concertina", "Wire", "Two strips of wire outside the wall: the Hive crossing it is slowed by half and cut."],
	[KEY_O, "O", "obstacles", "Obstacles", "Two rows of steel obstacles outside the wall: the Hive is slowed most and paths around them."],
	[KEY_C, "C", "claymore", "Claymores", "Directional mines outside the wall that fire outward once at the Hive in front. Crew rearm them."],
	[KEY_E, "E", "betty", "Betties", "Mines outside the wall that burst at waist height when the Hive steps close. Crew rearm them."],
	[KEY_Z, "Z", "electric", "Electrified", "Shocks whatever strikes the wall."],
]
## Research topics in game_core::upgrades::Research order: key, key text,
## short name.
const RESEARCH_KEYS := [
	[KEY_R, "R", "Range"], [KEY_D, "D", "Damage"], [KEY_A, "A", "Gun armor"],
	[KEY_W, "W", "Wall armor"], [KEY_S, "S", "Belt speed"], [KEY_E, "E", "Belt armor"],
	[KEY_C, "C", "Robotics"],
]
## Index of combat robotics in RESEARCH_KEYS, and what each level unlocks.
const ROBOTICS := 6
const ROBOTICS_UNLOCKS := ["scouts and anti-swarm units (small factory)", "walkers (medium factory)", "heavy walkers (large factory)"]

var battle: Battle
var selection: Selection
var structures: StructureLayer
var hud: Hud
var build: BuildTool
var blueprints: BlueprintTool
var rig: CameraRig

## Pending order waiting for a click: "", "move", "patrol", "guard",
## "field", "cover", "focus", "spot", "barrage".
var pending := ""
var groups := {}  # number -> Array of unit ids
var _last_group := -1
var _last_group_t := 0.0
var _had_units := false
## Field of fire being drawn: start angle, swept angle, last angle, range.
var _drag := {}
var _spots := PackedVector2Array()
var _overlay: MeshInstance3D
var _mesh := ImmediateMesh.new()
var _fill := _material(Color(1.0, 0.85, 0.3, 0.22))


func _ready() -> void:
	_overlay = MeshInstance3D.new()
	_overlay.mesh = _mesh
	_overlay.material_override = _fill
	_overlay.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(_overlay)


func _units() -> PackedInt64Array:
	return selection.selected_ids()


func _inspected() -> Dictionary:
	if hud.inspect_id < 0:
		return {}
	return structures.records.get(hud.inspect_id, {})


## Buttons for the HUD's command card: [key text, label, tooltip, action].
func card() -> Array:
	var out := []
	if build.in_menu():
		return build.menu_buttons()
	if build.placing() or (blueprints and blueprints.active()):
		return out
	if not selection.selected.is_empty():
		out.append(["RMB", "Move", "Right click a point (Shift: add a waypoint), or another miner's structure to attack it. M then click moves too.", "move"])
		out.append(["H", "Hold ground", "Stay here and fight anything that comes close.", "hold"])
		out.append(["T", "Patrol", "Then click: walk back and forth between here and there, firing on the way.", "patrol"])
		out.append(["G", "Guard", "Then click a structure: stand by it and go after enemies near it.", "guard"])
		out.append(["R", "Retreat", "Walk back to the Core at once.", "retreat"])
		_ability_card(out)
		return out
	var r := _inspected()
	if r.is_empty():
		out.append(["B", "Defense", "Defense and logistics: walls, guns, conveyors, hubs, depots.", "menu_b"])
		out.append(["V", "Production", "Mining and production: drills, munitions plant, robotics factories.", "menu_v"])
		out.append(["X", "Demolish", "Click a structure to remove it; half its ore comes back.", "demolish"])
		out.append(["Ctrl+C", "Blueprint", "Drag a rectangle over walls, guns and conveyors to copy them, then stamp the copy elsewhere.", "bp_copy"])
		if blueprints and blueprints.count() > 0:
			out.append(["Ctrl+V", "Stamp", "Place the last copy (%d pieces) as construction sites. R turns it." % blueprints.count(), "bp_stamp"])
		return out
	if not r.built:
		return out
	if r.kind == "core":
		_research_card(out)
		return out
	_upgrade_card(r, out)
	if r.kind in GUNS:
		out.append(["F", "Free fire", "Fire at any target in range.", "free"])
		out.append(["H", "Hold fire", "Never fire.", "holdfire"])
		out.append(["A", "Field of fire", "Then drag around the gun from one edge of the arc to the other. Fires only inside it.", "field"])
		out.append(["C", "Cover point", "Then click: targets near that point come first.", "cover"])
		out.append(["T", "Focus target", "Then click an enemy unit or another miner's structure: shoot it first.", "focus"])
		if Battle.takes_ammo_types(r.kind):
			var next := (int(r.ammo) + 1) % AMMO_TIPS.size()
			out.append(["W", Battle.ammo_name(int(r.ammo)).capitalize(), "Loaded: %s Press to load %s: %s" % [
				AMMO_TIPS[int(r.ammo)], Battle.ammo_name(next), AMMO_TIPS[next]], "ammo"])
		if r.kind == "mortar":
			out.append(["S", "Fire at spot", "Then click: shell that point, targets or not. Shift-click adds spots.", "spot"])
			var cd := float(r.ability_cd)
			if r.barrage:
				pass
			elif cd > 0.0:
				out.append(["Q", "Barrage %ds" % ceili(cd), "Barrage is cooling down.", "wait"])
			elif float(r.mag) <= 0.0:
				out.append(["Q", "Barrage", "Needs shells in the magazine.", "wait"])
			else:
				out.append(["Q", "Barrage", "Then click a point in range: 8 shells on it over 3 s. 60 s cooldown.", "barrage"])
	elif r.kind == "hub":
		out.append(["F", "Lets through", "Cycle: anything, ore, crystals, ammunition, ore and crystals, ore and ammunition.", "filter"])
		out.append(["O", "Outputs", "Switch between splitting evenly and filling outputs in order.", "priority"])
	elif r.kind == "conveyor":
		out.append(["F", "Carries", "Cycle: anything, ore, crystals, ammunition, ore and crystals, ore and ammunition.", "filter"])
	elif r.kind == "depot":
		out.append(["Q/W", "Ore target", "Lower or raise the ore the depot keeps by 50.", "ore"])
		out.append(["E/R", "Crate target", "Lower or raise the ammunition crates it keeps by 4.", "crates"])
	elif r.kind.begins_with("factory"):
		var kinds := Battle.factory_units(r.kind)
		for i in kinds.size():
			var c := Battle.unit_cost(kinds[i])
			var name: String = Hud.UNIT_NAMES.get(kinds[i], kinds[i])
			out.append([FACTORY_KEY_TEXT[i], name, "Queue a %s; it is built in %d s." % [name.to_lower(), int(c.z)],
				"unit:%s" % kinds[i], _unit_locked(kinds[i]), _price(c.x, c.y)])
		out.append(["C", "Cancel", "Remove the last unit from the queue (its cost comes back).", "cancel"])
	return out


## Why a factory cannot build `kind` yet, or "".
func _unit_locked(kind: String) -> String:
	var need := Battle.unit_robotics_level(kind)
	var s: Dictionary = battle.research_state()
	if need == 0 or s.is_empty() or bool(battle.stats().get("debug", false)):
		return ""
	if int(s.levels[ROBOTICS]) >= need:
		return ""
	return "Needs robotics %d (at the Core)" % need


## ", 1.5 MW more" for an upgrade that adds load, and whether that fits.
func _more_power(id: int, what: String) -> String:
	var more := battle.upgrade_power(id, what)
	if more <= 0.0:
		return ""
	var out := ", %s MW more" % Hud.mw(more)
	var st := battle.stats()
	var free := float(st.get("power_supply", 0.0)) - float(st.get("power_used", 0.0))
	if bool(st.get("power_metered", false)) and more > free + 0.001 and hud.structures.records[id].kind != "conveyor":
		out += " (not enough power: %s MW free)" % Hud.mw(maxf(free, 0.0))
	return out


static func _price(ore: float, crystals: float) -> String:
	if crystals <= 0.0:
		return "%d ore" % int(ore)
	if ore <= 0.0:
		return "%d crystals" % int(crystals)
	return "%d ore, %d crystals" % [int(ore), int(crystals)]


## One button per ability in the selection: name, how many are ready.
func _ability_card(out: Array) -> void:
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var ab := battle.colony_abilities()
	var seen := {}
	for k in ids.size():
		if not selection.selected.has(ids[k]) or k >= ab.size():
			continue
		var kind := Battle.kind_name(kinds[k])
		var info: Dictionary = Battle.unit_ability(kind)
		if String(info.name) == "":
			continue
		if not seen.has(kind):
			seen[kind] = [info, 0, 0]
		seen[kind][1] += 1
		if ab[k].x <= 0.0:
			seen[kind][2] += 1
	for kind in seen:
		var info: Dictionary = seen[kind][0]
		var label := "%s %d/%d" % [ABILITY_LABELS.get(kind, info.name), seen[kind][2], seen[kind][1]]
		var tip := "%s (%s). Ready: %d of %d. Cooldown %d s." % [info.name, ABILITY_TIPS.get(kind, ""),
			seen[kind][2], seen[kind][1], int(info.cooldown)]
		out.append(["E", label, tip, "ability:%s" % kind])
	if seen.has("scout"):
		var n := _scouts_ready()
		out.append(["F", "Flare %d/%d" % [n, seen["scout"][1]],
			"Flare: lights up 20 m around a point within 80 m of a scout for 15 s. Cooldown 30 s.",
			"flare" if n > 0 else "wait"])


## Selected scouts whose flare is ready.
func _scouts_ready() -> int:
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var ab := battle.colony_abilities()
	var n := 0
	for k in ids.size():
		if k < ab.size() and selection.selected.has(ids[k]) and Battle.kind_name(kinds[k]) == "scout" and ab[k].z <= 0.0:
			n += 1
	return n


## The nearest selected scout with a flare ready throws it at `p`.
func _throw_flare(p: Vector2) -> void:
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var pos := battle.colony_positions()
	var ab := battle.colony_abilities()
	var best := -1
	var best_d := INF
	for k in ids.size():
		if k >= ab.size() or not selection.selected.has(ids[k]) or Battle.kind_name(kinds[k]) != "scout" or ab[k].z > 0.0:
			continue
		var d := Vector2(pos[k].x, pos[k].z).distance_to(p)
		if d < best_d:
			best_d = d
			best = k
	if best >= 0:
		battle.flare(ids[best], p.x, p.y)


## Upgrade buttons for a built structure, or Cancel while one runs.
func _upgrade_card(r: Dictionary, out: Array) -> void:
	var id := hud.inspect_id
	if int(r.upgrading) != 0:
		out.append(["Bksp", "Cancel", "Stop the upgrade in progress; its cost comes back.", "cancelup"])
		return
	var level_tip := ""
	match r.kind:
		"machine_gun", "autocannon", "mortar", "lancer", "arc_projector", "heavy_cannon", "gatling", "flamethrower":
			var extra := ", range"
			if r.kind in ["machine_gun", "gatling"]:
				extra = ", fire rate"
			elif r.kind in ["lancer", "arc_projector"]:
				extra = ", shorter cooldown"
			level_tip = "Level %d of 3: more damage, health and armor%s." % [int(r.level) + 1, extra]
		"wall":
			level_tip = "Level %d of 3: more health and armor." % (int(r.level) + 1)
		"hub":
			level_tip = "Level %d of 3: more conveyor ports (10, then 16)." % (int(r.level) + 2)
		"conveyor":
			level_tip = "Add a parallel line: carries more items (line %d of 4)." % (int(r.level) + 2)
	if level_tip != "":
		var c := battle.upgrade_cost(id, "level")
		if c.x >= 0.0:
			var label := "Add line" if r.kind == "conveyor" else "Upgrade"
			out.append(["U", label, "%s %s. A builder carries the kit in." % [level_tip, _price(c.x, c.y) + _more_power(id, "level")], "up:level"])
	if r.kind == "machine_gun":
		var c := battle.upgrade_cost(id, "tier")
		if c.x >= 0.0:
			out.append(["Y", "Gatling gun", "Rebuild as a Gatling gun where it stands, keeping its level, orders and ammunition: twice the rate. %s. A builder carries the kit in; it fires until the kit is fitted." % (_price(c.x, c.y) + _more_power(id, "tier")), "up:tier"])
	if r.kind == "autocannon":
		var c := battle.upgrade_cost(id, "speed")
		if c.x >= 0.0:
			out.append(["D", "Double barrel", "Fit a second barrel: twice the rate of fire (and ammunition use). %s. A builder carries the kit in." % _price(c.x, c.y), "up:speed"])
	if r.kind == "conveyor":
		var c := battle.upgrade_cost(id, "speed")
		if c.x >= 0.0:
			out.append(["S", "Speed", "Speed %d of 3: items move faster. %s." % [int(r.speed_level) + 1, _price(c.x, c.y)], "up:speed"])
	if r.kind == "wall":
		for a in ADDONS:
			var c := battle.upgrade_cost(id, a[2])
			if c.x >= 0.0:
				out.append([a[1], a[3], "%s %s per wall. Replaces any add-on it has." % [a[4], _price(c.x, c.y) + _more_power(id, a[2])], "up:%s" % a[2]])


## Research buttons on the Core panel.
func _research_card(out: Array) -> void:
	var s: Dictionary = battle.research_state()
	if s.is_empty():
		return
	if int(s.active) >= 0:
		out.append(["Bksp", "Cancel", "Stop %s research; what it cost comes back." % Battle.research_name(int(s.active)), "cancelres"])
		return
	var levels: PackedInt32Array = s.levels
	var ore: PackedFloat32Array = s.ore
	var crystals: PackedFloat32Array = s.crystals
	var seconds: PackedFloat32Array = s.seconds
	for i in RESEARCH_KEYS.size():
		if levels[i] >= 3:
			continue
		var name := Battle.research_name(i)
		var tip := "Research %s level %d of 3: %s, %d s." % [name, levels[i] + 1, _price(ore[i], crystals[i]), int(seconds[i])]
		if i == ROBOTICS:
			tip += " Unlocks %s." % ROBOTICS_UNLOCKS[levels[i]]
		out.append([RESEARCH_KEYS[i][1], RESEARCH_KEYS[i][2], tip, "res:%d" % i])


func _unhandled_input(event: InputEvent) -> void:
	if battle == null or not build.enabled:
		return
	if event is InputEventMouseButton:
		_mouse_button(event as InputEventMouseButton)
	elif event is InputEventMouseMotion and not _drag.is_empty():
		_drag_motion((event as InputEventMouseMotion).position)
		get_viewport().set_input_as_handled()
	elif event is InputEventKey and event.pressed and not event.echo:
		_key(event as InputEventKey)


func _mouse_button(mb: InputEventMouseButton) -> void:
	if mb.pressed and mb.button_index == MOUSE_BUTTON_LEFT and pending == "":
		var a := _card_action_at(mb.position)
		if a != "":
			_act(a, mb.shift_pressed)
			get_viewport().set_input_as_handled()
		return
	if pending == "":
		return
	if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed:
		_cancel()
		get_viewport().set_input_as_handled()
		return
	if mb.button_index != MOUSE_BUTTON_LEFT:
		return
	get_viewport().set_input_as_handled()
	var hit = selection.ground_hit(mb.position)
	if pending == "field":
		if mb.pressed and hit != null:
			_drag_start(Vector2(hit.x, hit.z))
		elif not mb.pressed and not _drag.is_empty():
			_drag_finish()
		return
	if not mb.pressed or hit == null:
		return
	var p := Vector2(hit.x, hit.z)
	var id := hud.inspect_id
	match pending:
		"move":
			battle.order_move(_units(), p.x, p.y, mb.shift_pressed)
		"patrol":
			battle.order_patrol(_units(), p.x, p.y)
		"guard":
			var sid := structures.structure_near(p, 6.0)
			if sid < 0:
				return
			battle.order_guard(_units(), sid)
		"cover":
			battle.fire_cover(id, p.x, p.y)
		"focus":
			battle.fire_focus_at(id, p.x, p.y)
		"barrage":
			battle.barrage(id, p.x, p.y)
		"flare":
			_throw_flare(p)
		"spot":
			_spots.append(p)
			if mb.shift_pressed:
				return
			battle.fire_spot(id, _spots)
			_spots = PackedVector2Array()
	pending = ""


func _key(k: InputEventKey) -> void:
	var code := k.keycode
	if code == KEY_ESCAPE and pending != "":
		_cancel()
		get_viewport().set_input_as_handled()
		return
	if code == KEY_ENTER and pending == "spot" and _spots.size() > 0:
		battle.fire_spot(hud.inspect_id, _spots)
		_spots = PackedVector2Array()
		pending = ""
		get_viewport().set_input_as_handled()
		return
	var g := GROUP_KEYS.find(code)
	if g >= 0 and not build.placing() and not build.in_menu():
		_group_key(g, k.ctrl_pressed or k.meta_pressed, k.shift_pressed)
		get_viewport().set_input_as_handled()
		return
	var action := ""
	var units := not selection.selected.is_empty()
	var r := _inspected()
	if units:
		match code:
			KEY_M: action = "move"
			KEY_T: action = "patrol"
			KEY_G: action = "guard"
			KEY_R: action = "retreat"
			KEY_E: action = "ability"
			KEY_F: action = "flare" if _scouts_ready() > 0 else ""
	elif not r.is_empty() and r.built:
		action = _upgrade_key(r, code)
		if action != "":
			pass
		elif r.kind in GUNS:
			match code:
				KEY_F: action = "free"
				KEY_H: action = "holdfire"
				KEY_A: action = "field"
				KEY_C: action = "cover"
				KEY_T: action = "focus"
				KEY_W: action = "ammo" if Battle.takes_ammo_types(r.kind) else ""
				KEY_S: action = "spot" if r.kind == "mortar" else ""
				KEY_Q: action = "barrage" if r.kind == "mortar" and float(r.ability_cd) <= 0.0 and not r.barrage and float(r.mag) > 0.0 else ""
		elif r.kind == "hub":
			match code:
				KEY_F: action = "filter"
				KEY_O: action = "priority"
		elif r.kind == "conveyor":
			if code == KEY_F:
				action = "filter"
		elif r.kind == "depot":
			match code:
				KEY_Q: action = "ore-"
				KEY_W: action = "ore+"
				KEY_E: action = "crates-"
				KEY_R: action = "crates+"
		elif r.kind.begins_with("factory"):
			var i := FACTORY_KEYS.find(code)
			var kinds := Battle.factory_units(r.kind)
			if i >= 0 and i < kinds.size() and _unit_locked(kinds[i]) == "":
				action = "unit:%s" % kinds[i]
			elif code == KEY_C:
				action = "cancel"
	if action != "":
		_act(action, k.shift_pressed)
		get_viewport().set_input_as_handled()


## The upgrade or research action for a key on the structure shown, or "".
func _upgrade_key(r: Dictionary, code: int) -> String:
	if r.kind == "core":
		var s: Dictionary = battle.research_state()
		if s.is_empty():
			return ""
		if code == KEY_BACKSPACE:
			return "cancelres" if int(s.active) >= 0 else ""
		for i in RESEARCH_KEYS.size():
			if RESEARCH_KEYS[i][0] == code:
				return "res:%d" % i
		return ""
	if code == KEY_BACKSPACE:
		return "cancelup" if int(r.upgrading) != 0 else ""
	if code == KEY_U and r.kind in GUNS + ["wall", "hub", "conveyor"]:
		return "up:level"
	if code == KEY_S and r.kind == "conveyor":
		return "up:speed"
	if code == KEY_D and r.kind == "autocannon":
		return "up:speed"
	if code == KEY_Y and r.kind == "machine_gun":
		return "up:tier"
	if r.kind == "wall":
		for a in ADDONS:
			if a[0] == code:
				return "up:%s" % a[2]
	return ""


## Runs a command card action.
func _act(a: String, _shift: bool) -> void:
	var id := hud.inspect_id
	var r := _inspected()
	if a.begins_with("ability"):
		_use_ability(a.substr(8) if a.begins_with("ability:") else "")
		return
	if a == "wait":
		return
	if a == "bp_copy":
		blueprints.start_copy()
		return
	if a == "bp_stamp":
		blueprints.start_stamp()
		return
	if a.begins_with("build:"):
		build.choose(a.substr(6))
		return
	if a in ["menu_b", "menu_v", "demolish"]:
		build._set_mode(a)
		return
	if a == "menu_close":
		build._set_mode("")
		return
	if a.begins_with("unit:"):
		battle.queue_unit(id, a.substr(5))
		return
	if a.begins_with("up:"):
		for g in _group():
			battle.upgrade(g, a.substr(3))
		return
	if a.begins_with("res:"):
		battle.research(int(a.substr(4)))
		return
	match a:
		"cancelup":
			for g in _group():
				battle.cancel_upgrade(g)
		"cancelres":
			battle.cancel_research()
		"move", "patrol", "guard", "field", "cover", "focus", "spot", "barrage", "flare":
			pending = a
			_spots = PackedVector2Array()
		"hold":
			battle.order_hold(_units())
		"retreat":
			battle.order_retreat(_units())
		"free":
			for g in _group():
				battle.fire_free(g)
		"holdfire":
			for g in _group():
				battle.fire_hold(g)
		"ammo":
			for g in _group():
				battle.set_ammo(g, (int(r.ammo) + 1) % AMMO_TIPS.size())
		"filter":
			var k := FILTERS.find(int(r.filter))
			var next: int = FILTERS[(k + 1) % FILTERS.size()]
			if r.kind == "hub":
				battle.hub_rule(id, next, bool(r.priority))
			else:
				battle.belt_filter(id, next)
		"priority":
			battle.hub_rule(id, int(r.filter), not bool(r.priority))
		"ore", "ore+":
			battle.depot_target(id, int(r.target_ore) + 50, int(r.target_ammo))
		"ore-":
			battle.depot_target(id, maxi(0, int(r.target_ore) - 50), int(r.target_ammo))
		"crates", "crates+":
			battle.depot_target(id, int(r.target_ore), int(r.target_ammo) + 4)
		"crates-":
			battle.depot_target(id, int(r.target_ore), maxi(0, int(r.target_ammo) - 4))
		"cancel":
			battle.cancel_unit(id)


## The structure shown and, after a double-click, the others of its kind
## taken with it.
func _group() -> Array:
	var id := hud.inspect_id
	if hud.inspect_group.size() > 1 and hud.inspect_group.has(id):
		return hud.inspect_group.filter(func(g: int) -> bool: return structures.records.has(g))
	return [id]


## Selected units of `kind` (all kinds if empty) use their abilities.
func _use_ability(kind: String) -> void:
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var use := PackedInt64Array()
	for k in ids.size():
		if selection.selected.has(ids[k]) and (kind == "" or Battle.kind_name(kinds[k]) == kind):
			use.append(ids[k])
	battle.use_ability(use)


func _cancel() -> void:
	pending = ""
	_drag = {}
	_spots = PackedVector2Array()


func _group_key(g: int, bind: bool, add: bool) -> void:
	var n := (g + 1) % 10
	if bind or add:
		if selection.selected.is_empty():
			return
		var ids: Array = [] if bind or not groups.has(n) else groups[n]
		for id in selection.selected:
			if not ids.has(id):
				ids.append(id)
		groups[n] = ids
		return
	if not groups.has(n):
		return
	var alive := {}
	for id in battle.colony_ids():
		alive[id] = true
	var ids: Array = groups[n].filter(func(id): return alive.has(id))
	groups[n] = ids
	selection.selected.clear()
	for id in ids:
		selection.selected[id] = true
	hud.inspect_id = -1
	var now := Time.get_ticks_msec() / 1000.0
	if _last_group == n and now - _last_group_t < DOUBLE_TAP:
		var c = selection._selection_center()
		if c != null and rig:
			rig.position = Vector3(c.x, 0, c.z)
	_last_group = n
	_last_group_t = now


# --- Field of fire drawing ----------------------------------------------

func _gun_pos() -> Vector2:
	var r := _inspected()
	return Vector2.ZERO if r.is_empty() else Vector2(r.pos.x, r.pos.z)


func _drag_start(p: Vector2) -> void:
	var a := (p - _gun_pos()).angle()
	_drag = {"from": a, "sweep": 0.0, "last": a, "range": (p - _gun_pos()).length()}


func _drag_motion(screen: Vector2) -> void:
	var hit = selection.ground_hit(screen)
	if hit == null:
		return
	var d := Vector2(hit.x, hit.z) - _gun_pos()
	var a := d.angle()
	_drag.sweep = clampf(float(_drag.sweep) + angle_difference(float(_drag.last), a), -TAU, TAU)
	_drag.last = a
	_drag.range = maxf(float(_drag.range), d.length())


func _drag_finish() -> void:
	var max_r := Battle.weapon_range(_inspected().get("kind", "")).y
	var sweep: float = _drag.sweep
	# A click or a tiny drag gives a 20 degree arc around that direction.
	if absf(sweep) < deg_to_rad(5.0):
		_drag.from = float(_drag.from) - deg_to_rad(10.0)
		sweep = deg_to_rad(20.0)
	battle.fire_field(hud.inspect_id, _drag.from, sweep, minf(float(_drag.range), max_r))
	_drag = {}
	pending = ""


# --- Overlay --------------------------------------------------------------

func _process(_delta: float) -> void:
	if selection == null:
		return
	# Selecting units closes the structure panel.
	var has_units := not selection.selected.is_empty()
	if has_units and not _had_units:
		hud.inspect_id = -1
	_had_units = has_units
	if pending in ["field", "cover", "focus", "spot", "barrage"] and _inspected().is_empty():
		_cancel()
	if pending in ["move", "patrol", "guard", "flare"] and not has_units:
		_cancel()
	hud.card_buttons = card()
	hud.card_title = String(build.MENU_NAMES.get(build.mode, ""))
	hud.pending_text = _pending_text()
	_draw_overlay()


func _pending_text() -> String:
	match pending:
		"move": return "Click where to move"
		"patrol": return "Click the far end of the patrol"
		"guard": return "Click a structure to guard"
		"field": return "Drag around the gun from one edge of the arc to the other"
		"cover": return "Click the point to cover"
		"focus": return "Click an enemy unit or structure to focus on"
		"barrage": return "Click a point in range for the barrage"
		"flare": return "Click where the flare goes (within 80 m of a scout)"
		"spot": return "Click a spot to shell (Shift-click for more, Enter to finish)" if _spots.is_empty() else "%d spots: click the last one, or Enter" % _spots.size()
	return ""


func _card_action_at(p: Vector2) -> String:
	for b in hud.card_rects:
		if (b[0] as Rect2).has_point(p):
			return b[1]
	return ""


func _draw_overlay() -> void:
	_mesh.clear_surfaces()
	var r := _inspected()
	if r.is_empty() or not (r.kind in GUNS):
		return
	var gun := Vector2(r.pos.x, r.pos.z)
	var y0: float = r.pos.y
	var max_r := Battle.weapon_range(r.kind).y
	if not _drag.is_empty():
		_wedge(gun, y0, _drag.from, _drag.sweep, minf(float(_drag.range), max_r))
		return
	var o: Dictionary = battle.fire_order(hud.inspect_id)
	match int(o.code):
		3:
			_wedge(gun, y0, o.from, o.sweep, o.range)
		4:
			_disc(o.point, 14.0)
		5:
			for p in o.points:
				_disc(p, 2.5)
	for p in _spots:
		_disc(p, 2.5)


## A filled wedge on the ground from `from`, sweeping `sweep` radians.
func _wedge(c: Vector2, y: float, from: float, sweep: float, radius: float) -> void:
	var steps := maxi(3, ceili(absf(sweep) / deg_to_rad(4.0)))
	_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	for k in steps:
		var a0 := from + sweep * float(k) / steps
		var a1 := from + sweep * float(k + 1) / steps
		var p0 := c + Vector2.from_angle(a0) * radius
		var p1 := c + Vector2.from_angle(a1) * radius
		_mesh.surface_add_vertex(Vector3(c.x, y + 0.4, c.y))
		_mesh.surface_add_vertex(_ground(p0))
		_mesh.surface_add_vertex(_ground(p1))
	_mesh.surface_end()


func _disc(c: Vector2, radius: float) -> void:
	var steps := 24
	_mesh.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	var mid := _ground(c)
	for k in steps:
		var p0 := c + Vector2.from_angle(TAU * k / steps) * radius
		var p1 := c + Vector2.from_angle(TAU * (k + 1) / steps) * radius
		_mesh.surface_add_vertex(mid)
		_mesh.surface_add_vertex(_ground(p0))
		_mesh.surface_add_vertex(_ground(p1))
	_mesh.surface_end()


func _ground(p: Vector2) -> Vector3:
	return Vector3(p.x, battle.height_at(p.x, p.y) + 0.4, p.y)


static func _material(color: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	m.albedo_color = color
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	m.no_depth_test = true
	m.render_priority = 1
	return m
