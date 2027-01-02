class_name Hud
extends Control
## Resource cells (ResourceBar) and Hive countdown, Core HP bar, HP and construction bars
## and status tags over structures, the build bar, the landing site picker,
## the panel for a selected structure, the selection panel and command
## card, production statistics (P), and the end screens (Core lost, or left).

signal restart_requested

var battle: Battle
## The battle report; the end panels hide while it is open.
var report: Control
var camera: Camera3D
var structures: StructureLayer
## The other miners' structures.
var others: StructureLayer
## Text for the build bar (set by BuildTool).
var build_text := ""
## Landing sites (from MapLayer) while choosing where to land.
var sites: Array = []
## Structure shown in the panel, or -1 (set by Inspector).
var inspect_id := -1
## Structures of the shown one's kind that its orders also go to (see
## Inspector.same_kind_on_screen); empty for the shown one alone.
var inspect_group := []
## Selected units, for the selection panel.
var selection: Selection
## Command card: [key, label, tooltip, action] (set by OrderTool), and the
## rectangles drawn for them: [Rect2, action].
var card_buttons: Array = []
## Heading over the command card (the open build menu), or "".
var card_title := ""
var card_rects: Array = []
## Prompt for an order waiting for a click (set by OrderTool).
var pending_text := ""
## Production statistics panel (P).
var show_prod := false

const TAGS := {
	2: ["KIT", Color(0.3, 0.9, 1.0)],
	3: ["NO ORE", Color(1.0, 0.45, 0.35)],
	4: ["NO AMMO", Color(1.0, 0.3, 0.25)],
	5: ["LOW AMMO", Color(1.0, 0.75, 0.2)],
	6: ["NO LINE", Color(0.7, 0.7, 0.7)],
	7: ["NO INPUT", Color(1.0, 0.75, 0.2)],
	8: ["BLOCKED", Color(1.0, 0.75, 0.2)],
	9: ["BACKED UP", Color(1.0, 0.75, 0.2)],
	10: ["DEPLETED", Color(0.7, 0.7, 0.7)],
	11: ["NOT CONNECTED", Color(0.7, 0.7, 0.7)],
	12: ["OUT OF REACH", Color(1.0, 0.75, 0.2)],
	13: ["LOW POWER", Color(1.0, 0.45, 0.35)],
	14: ["NO ROUTE OUT", Color(1.0, 0.45, 0.35)],
	15: ["WAITING", Color(0.7, 0.7, 0.7)],
}
const SITE_TAGS := {
	1: ["SELF-SUSTAINING", Color(0.45, 1.0, 0.5)],
	2: ["NEEDS SUPPLY", Color(1.0, 0.7, 0.25)],
	3: ["UNDER CONSTRUCTION", Color(0.3, 0.9, 1.0)],
}
const POWER_NAMES := {"reactor": "nuclear", "solar_array": "solar", "wind_turbine": "wind"}
const ORDER_NAMES := ["idle", "moving", "holding", "patrolling", "guarding", "attacking"]
## Units that carry a magazine (game_core::kinds::UnitKind::magazine).
const ARMED_UNITS := ["walker", "anti_swarm", "heavy_walker"]
const UNIT_NAMES := {
	"walker": "Walker", "crew": "Crew", "builder_bot": "Builder bot", "scout": "Scout",
	"anti_swarm": "Anti-swarm unit", "heavy_walker": "Heavy walker",
	"drone": "Drone", "breacher": "Breacher", "warrior": "Warrior", "tunneler": "Tunneler",
	"strider": "Ascendant strider", "colossus": "Ascendant colossus",
	"nest": "Hive nest", "gate": "Ascendant gate",
}
const NAMES := {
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

## Width of the Core HP bar, top center.
const CORE_BAR_W := 360.0

## Icons and amounts, top left.
var resources := ResourceBar.new()
## Where the text at the top left ends; the guide and the F3 overlay start
## below it.
var top_end := 0.0
var _defeat: PanelContainer
var _left: PanelContainer


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(resources)
	_defeat = _screen("The Core has fallen.\n\nPress R to restart.", Color(1.0, 0.55, 0.5))
	_left = _screen("You have left the map.\n\nPress R to play again, F7 for the report.", Color(0.55, 1.0, 0.6))


func _screen(text: String, color: Color) -> PanelContainer:
	var panel := PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.03, 0.04, 0.05, 0.85)
	sb.set_content_margin_all(28)
	panel.add_theme_stylebox_override("panel", sb)
	var label := Label.new()
	label.text = text
	label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	label.add_theme_font_size_override("font_size", 30)
	label.add_theme_color_override("font_color", color)
	panel.add_child(label)
	panel.visible = false
	panel.set_anchors_preset(Control.PRESET_CENTER)
	add_child(panel)
	return panel


func _process(_delta: float) -> void:
	queue_redraw()
	if battle == null:
		return
	var s := battle.stats()
	var covered := report != null and report.visible
	var defeated: bool = not s.is_empty() and bool(s.defeated) and not covered
	if defeated != _defeat.visible:
		_defeat.visible = defeated
		_defeat.position = (size - _defeat.size) * 0.5
	var left: bool = not s.is_empty() and bool(s.left) and not covered
	if left != _left.visible:
		_left.visible = left
		_left.position = (size - _left.size) * 0.5


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if not (k and k.pressed and not k.echo):
		return
	if k.keycode == KEY_R and (_defeat.visible or _left.visible):
		restart_requested.emit()
		get_viewport().set_input_as_handled()


func _draw() -> void:
	if battle == null or camera == null:
		return
	var s := battle.stats()
	if s.is_empty():
		return
	var font := get_theme_default_font()
	var landed: bool = int(s.landed) >= 0
	resources.visible = landed
	if not landed:
		_draw_site_picker(font)
	else:
		_draw_top(font, s)
	if structures:
		_draw_miner_hp()
		_draw_tags(font)
		_draw_panel(font)
	card_rects = []
	if landed:
		_draw_selection(font)
		_draw_card(font)
		if show_prod:
			_draw_prod(font, s)
	if pending_text != "":
		var tw := font.get_string_size(pending_text, HORIZONTAL_ALIGNMENT_LEFT, -1, 16).x
		var at := Vector2((size.x - tw) * 0.5, 84)
		draw_rect(Rect2(at - Vector2(10, 20), Vector2(tw + 20, 28)), Color(0, 0, 0, 0.7))
		draw_string(font, at, pending_text, HORIZONTAL_ALIGNMENT_LEFT, -1, 16, Color(1.0, 0.9, 0.5))
	if build_text != "":
		var pos := Vector2(14, size.y - 18)
		draw_rect(Rect2(pos - Vector2(6, 20), Vector2(size.x - 16, 28)), Color(0, 0, 0, 0.6))
		draw_string(font, pos, build_text, HORIZONTAL_ALIGNMENT_LEFT, -1, 15)


func _draw_top(font: Font, s: Dictionary) -> void:
	# Core HP, top center.
	var w := CORE_BAR_W
	var top := Rect2(Vector2((size.x - w) * 0.5, 14), Vector2(w, 14))
	draw_rect(top.grow(2), Color(0, 0, 0, 0.6))
	var hp: float = s.core_hp
	draw_rect(Rect2(top.position, Vector2(w * hp, top.size.y)), _hp_color(hp))
	draw_string(font, top.position + Vector2(0, 32), "Core %d%%" % roundi(hp * 100.0),
		HORIZONTAL_ALIGNMENT_CENTER, w, 14)
	draw_string_outline(font, top.position + Vector2(0, 50), _biome_text(),
		HORIZONTAL_ALIGNMENT_CENTER, w, 13, 4, Color(0, 0, 0, 0.85))
	draw_string(font, top.position + Vector2(0, 50), _biome_text(),
		HORIZONTAL_ALIGNMENT_CENTER, w, 13, Color(0.85, 0.9, 0.95))
	# Resources, top left; the wave and the goals below them.
	resources.update(s)
	var wave := ""
	var t: float = s.next_wave_s
	if not bool(s.spawning):
		wave = "%s spawning off" % Aliens.name_of(battle)
	elif int(s.waves_sent) == 0:
		wave = "%s arrives in %d:%02d" % [Aliens.name_of(battle), int(t) / 60, int(t) % 60]
	else:
		wave = "Wave %d    Next wave in %d:%02d" % [int(s.waves_sent), int(t) / 60, int(t) % 60]
	if int(s.get("plan_curve", -1)) >= 0:
		var pt := int(s.plan_t)
		wave += "    Curve %d:%02d, %d supply per wave%s" % [pt / 60, pt % 60, roundi(float(s.plan_supply)),
			" (holding)" if bool(s.plan_holding) else ""]
	if String(s.get("difficulty", "off")) != "off":
		wave += "    Sentry x%.2f" % float(s.sentry_mult)
	if bool(s.get("adapts", false)):
		wave += "    %s %s, adapting %d%%" % [Aliens.name_of(battle), "flanking" if bool(s.flanking) else "direct", roundi(float(s.adapt) * 100.0)]
		if float(s.adapt_rate) >= 0.1:
			wave += " (score falls at x%.1f of design)" % float(s.adapt_rate)
		if int(s.surge_waves) > 0:
			wave += ", surge: %d waves x%.1f" % [int(s.surge_waves), float(s.surge_size)]
	if bool(s.spawning) and float(s.escalate_every_s) > 0.0:
		var e := int(s.next_escalation_s)
		wave += "    Spawning x%.2f, x%s in %d:%02d" % [float(s.spawn_scale),
			String.num(float(s.escalate_factor), 2), e / 60, e % 60]
	if battle.speed() > 1:
		wave += "    Speed x%d" % battle.speed()
	if bool(s.debug):
		wave += "    DEBUG MODE"
	var goal := ""
	if int(s.get("nests_total", 0)) > 0:
		var short := ceilf(float(s.quota) - float(s.ore))
		goal = "To win: quota %s    %ss %d/%d standing" % ["met" if short <= 0.0 else "%s short" % ResourceBar.num(short),
			Aliens.nest(battle), int(s.nests_left), int(s.nests_total)]
	if bool(s.won) and not bool(s.left):
		var over := float(s.ore) - float(s.quota)
		goal = "Won: leave with %s ore from the pause menu (F10)" % ResourceBar.num(floorf(maxf(over, 0.0)))
	var y := resources.bottom + 4.0
	var box_w := maxf(font.get_string_size(wave, HORIZONTAL_ALIGNMENT_LEFT, -1, 15).x,
		font.get_string_size(goal, HORIZONTAL_ALIGNMENT_LEFT, -1, 15).x) + 18.0
	top_end = y + (28.0 if goal == "" else 50.0)
	draw_rect(Rect2(Vector2(8, y), Vector2(box_w, top_end - y)), Color(0, 0, 0, 0.6))
	var urgent: bool = bool(s.spawning) and t < 30.0
	draw_string(font, Vector2(16, y + 19), wave, HORIZONTAL_ALIGNMENT_LEFT, -1, 15,
		Color(1, 0.4, 0.35) if urgent else Color(0.85, 0.85, 0.9))
	if goal != "":
		draw_string(font, Vector2(16, y + 41), goal, HORIZONTAL_ALIGNMENT_LEFT, -1, 15, Color(0.7, 1.0, 0.75))


## The map's biome and crater intensity, e.g. "Desert, light craters".
func _biome_text() -> String:
	var c := battle.craters()
	return battle.biome_name() if c == "none" else "%s, %s craters" % [battle.biome_name(), c]


func _draw_site_picker(font: Font) -> void:
	var w := 712.0
	var h := 64.0 + sites.size() * 58.0
	var r := Rect2(Vector2(size.x - w - 14, 14), Vector2(w, h))
	draw_rect(r, Color(0, 0, 0, 0.72))
	draw_string(font, r.position + Vector2(16, 28), "Land: click a marker or press 1-%d.  Quota: %s ore.  Other miners: %d" % [sites.size(), ResourceBar.num(float(battle.stats().quota)), int(battle.stats().other_miners)],
		HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Color(0.6, 1.0, 0.7))
	var mission := battle.mission_name()
	var hint := "%s, %d m.  %s" % [_biome_text(), roundi(battle.terrain_half() * 2.0),
		"The Ascendant come from the blue area; machine guns barely hurt them." if Aliens.ascendant(battle) else "The red area is where the Hive comes from."]
	if mission != "":
		hint = "%s.  %s" % [mission, hint]
	draw_string(font, r.position + Vector2(16, 48), hint,
		HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Aliens.color(battle).lightened(0.4))
	for i in sites.size():
		var st: Dictionary = sites[i]
		var y := r.position.y + 76.0 + i * 58.0
		var title := "%d  %s: %s" % [i + 1, st.style, st.blurb]
		draw_string(font, Vector2(r.position.x + 16, y), title, HORIZONTAL_ALIGNMENT_LEFT, -1, 16)
		var crystal := "none near" if float(st.crystal_dist) < 0.0 else "%d m" % int(st.crystal_dist)
		var detail := "Enemy %d m by path   approaches %d   open %d%%   ore x%.1f   other ore %d   crystals %s   power: %s" % [
			int(st.hive_path), int(st.approaches), roundi(float(st.open) * 100.0),
			float(st.richness), int(st.ore_near), crystal, POWER_NAMES.get(st.generator, "")]
		draw_string(font, Vector2(r.position.x + 34, y + 22), detail, HORIZONTAL_ALIGNMENT_LEFT, -1, 13,
			Color(0.8, 0.85, 0.9))


## HP bars over other miners' damaged structures.
func _draw_miner_hp() -> void:
	if others == null:
		return
	for id in others.records:
		var r: Dictionary = others.records[id]
		var f: float = r.hp
		if f >= 0.999 or not r.built or r.kind in ["core", "conveyor"]:
			continue
		var p: Vector3 = r.pos + Vector3(0, 6.5 if r.on_wall else 4.5, 0)
		if camera.is_position_behind(p):
			continue
		var rect := Rect2(camera.unproject_position(p) - Vector2(17, 2.5), Vector2(34, 5))
		draw_rect(rect.grow(1), Color(0, 0, 0, 0.7))
		draw_rect(Rect2(rect.position, Vector2(34.0 * f, 5)), StructureLayer.OTHER)


func _draw_tags(font: Font) -> void:
	var mouse := get_local_mouse_position()
	var hover_st := 0
	var hover_box := Rect2()
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var lift := 6.5 if r.on_wall else 4.5
		var at: Vector3 = r.pos
		if r.kind == "conveyor":
			var m: Vector2 = (r.a + r.b) * 0.5
			at = Vector3(m.x, r.pos.y, m.y)
			lift = 1.5
		var p: Vector3 = at + Vector3(0, lift, 0)
		if camera.is_position_behind(p):
			continue
		var sp := camera.unproject_position(p)
		if sp.x < -50 or sp.y < -50 or sp.x > size.x + 50 or sp.y > size.y + 50:
			continue
		var bw := 34.0
		var f: float = r.hp
		if not r.built:
			var rect := Rect2(sp - Vector2(bw * 0.5, 2.5), Vector2(bw, 5))
			draw_rect(rect.grow(1), Color(0, 0, 0, 0.7))
			draw_rect(Rect2(rect.position, Vector2(bw * float(r.progress), 5)), Color(0.3, 0.9, 1.0))
		elif f < 0.999 and r.kind != "core":
			var rect := Rect2(sp - Vector2(bw * 0.5, 2.5), Vector2(bw, 5))
			draw_rect(rect.grow(1), Color(0, 0, 0, 0.7))
			draw_rect(Rect2(rect.position, Vector2(bw * f, 5)), _hp_color(f))
		var st: int = r.status
		if TAGS.has(st):
			# Conveyors only tag a missing kit; their load is in the panel.
			if r.kind == "conveyor" and st != 2:
				continue
			var tag: Array = TAGS[st]
			var tw := font.get_string_size(tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 11).x + 8
			var box := Rect2(sp + Vector2(-tw * 0.5, -20), Vector2(tw, 14))
			draw_rect(box, Color(0, 0, 0, 0.75))
			draw_string(font, box.position + Vector2(4, 11), tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 11, tag[1])
			if box.grow(3).has_point(mouse):
				hover_st = st
				hover_box = box
		var site: int = r.get("site", 0)
		if SITE_TAGS.has(site) and r.kind == "depot":
			var tag: Array = SITE_TAGS[site]
			var tw := font.get_string_size(tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 12).x + 10
			var box := Rect2(sp + Vector2(-tw * 0.5, -40), Vector2(tw, 16))
			draw_rect(box, Color(0, 0, 0, 0.75))
			draw_string(font, box.position + Vector2(5, 12), tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 12, tag[1])
	if hover_st != 0:
		_draw_status_tip(font, hover_st, hover_box)


## Tooltip over a status tag: the status and how to clear it.
func _draw_status_tip(font: Font, st: int, box: Rect2) -> void:
	var w := 340.0
	var body := Battle.status_help(st)
	var h := 32.0 + font.get_multiline_string_size(body, HORIZONTAL_ALIGNMENT_LEFT, w - 16, 13).y
	var at := Vector2(clampf(box.get_center().x - w * 0.5, 8.0, size.x - w - 8.0), box.position.y - h - 6.0)
	if at.y < 8.0:
		at.y = box.end.y + 6.0
	draw_rect(Rect2(at, Vector2(w, h)), Color(0, 0, 0, 0.9))
	draw_rect(Rect2(at, Vector2(w, h)), Color(0.45, 0.5, 0.55), false, 1.0)
	var tag: Array = TAGS.get(st, [Battle.status_name(st).to_upper(), Color(0.3, 0.9, 1.0)])
	draw_string(font, at + Vector2(8, 18), tag[0], HORIZONTAL_ALIGNMENT_LEFT, w - 16, 14, tag[1])
	draw_multiline_string(font, at + Vector2(8, 36), body, HORIZONTAL_ALIGNMENT_LEFT, w - 16, 13, -1, Color(0.85, 0.88, 0.92))


## One line of a conveyor for the panel: items per minute, which way on the
## map it runs, and whether it is backed up
## (nothing at its end takes items). `key` is "ammo" or "res".
static func _line_text(title: String, r: Dictionary, key: String) -> String:
	var flow := int(r[key + "_flow"])
	if flow == 0:
		return "%s: idle" % title
	var d: Vector2 = (r.b - r.a) * flow
	var way: String = ["E", "SE", "S", "SW", "W", "NW", "N", "NE"][posmod(roundi(d.angle() / (PI / 4.0)), 8)]
	var text := "%s: %d/min to %s" % [title, int(r[key + "_rate"]), way]
	if float(r[key + "_stall"]) >= LoadOverlay.BACKED_UP:
		text += " (full)"
	return text


func _draw_panel(font: Font) -> void:
	if inspect_id < 0 or not structures.records.has(inspect_id):
		return
	var r: Dictionary = structures.records[inspect_id]
	var lines: Array[String] = []
	lines.append(NAMES.get(r.kind, r.kind))
	if inspect_group.size() > 1:
		lines.append("%d selected: orders go to all" % inspect_group.size())
	if not r.built:
		lines.append("Under construction %d%%" % roundi(float(r.progress) * 100.0))
		if r.kind in ["conveyor", "hub"] and int(r.status) == 1:
			lines.append("Worker present: builds faster" if r.helped else "No worker near: builds slower")
	lines.append("HP %d%%" % roundi(float(r.hp) * 100.0))
	var st: int = r.status
	if st != 0:
		lines.append("Status: %s (?)" % Battle.status_name(st))
	var out_mw := Battle.power_output(r.kind)
	if out_mw > 0.0:
		lines.append("Supplies %s MW%s" % [mw(out_mw), "" if r.built else " once built"])
	elif float(r.mw) > 0.0:
		lines.append("Uses %s MW" % mw(r.mw))
	if r.kind in ["lancer", "arc_projector"]:
		lines.append("Energy weapon: no ammunition")
	elif Battle.weapon_range(r.kind).y > 0.0:
		lines.append("Magazine %d%%" % roundi(float(r.mag) * 100.0))
	if r.kind == "conveyor":
		if r.end_free or r.start_free:
			lines.append("One end leads nowhere")
	elif Battle.ports(r.kind) > 0:
		lines.append("Free conveyor ports: %d" % int(r.free_ports))
	var passes := Battle.turret_line_rate(r.kind)
	if passes > 0.0:
		lines.append("Passes on %d/min per line" % int(passes))
	if r.kind.begins_with("factory"):
		lines.append("Queue %d/5   %d%%" % [r.queue, roundi(float(r.queue_t) * 100.0)])
	match r.kind:
		"machine_gun", "autocannon", "mortar", "lancer", "arc_projector", "heavy_cannon", "gatling", "flamethrower", "wall":
			if int(r.level) > 0:
				lines.append("Upgrade level %d/3" % int(r.level))
		"hub":
			lines.append("Level %d/3" % (int(r.level) + 1))
		"conveyor":
			lines.append("Lines %d/4   Speed %d/3" % [int(r.level) + 1, int(r.speed_level)])
	if r.kind in ["mine_field", "laser_field", "arc_field"]:
		lines.append("Mines armed %d/%d   %.1f m apart" % [int(r.mines_armed), int(r.mines), float(r.spacing)])
	if r.kind == "trench":
		lines.append("Drones, breachers x0.2 speed; warriors, tunnelers x0.7; Colony units in it take half damage")
	if int(r.addon) > 0:
		var add := "Add-on: %s" % Battle.addon_name(int(r.addon)).capitalize()
		if int(r.mines) > 0:
			add += "   mines armed %d/%d" % [int(r.mines_armed), int(r.mines)]
		lines.append(add)
	if int(r.upgrading) != 0:
		var what: String = ["", "level", "speed", Battle.addon_name(int(r.up_addon))][int(r.upgrading)]
		if r.up_kit:
			lines.append("Upgrading %s %d%%" % [what, roundi(float(r.up_progress) * 100.0)])
		else:
			lines.append("Upgrading %s: waiting for a builder" % what)
	if r.kind == "core":
		var rs: Dictionary = battle.research_state()
		if not rs.is_empty():
			var lv: PackedInt32Array = rs.levels
			var parts: PackedStringArray = []
			for i in lv.size():
				parts.append("%s %d" % [String(OrderTool.RESEARCH_KEYS[i][2]).to_lower(), lv[i]])
			lines.append("Research levels (of 3):")
			lines.append("  " + ", ".join(parts.slice(0, 3)))
			lines.append("  " + ", ".join(parts.slice(3, 5)))
			lines.append("  " + ", ".join(parts.slice(5)))
			if int(rs.active) >= 0:
				lines.append("Researching %s: %d s left" % [Battle.research_name(int(rs.active)), ceili(float(rs.left))])
	if r.kind == "autocannon" and int(r.speed_level) > 0:
		lines.append("Double autocannon: twice the rate")
	if Battle.takes_ammo_types(r.kind):
		lines.append("Ammunition: %s" % Battle.ammo_name(int(r.ammo)))
	if r.kind in OrderTool.GUNS and r.built:
		lines.append("Orders: %s" % battle.fire_order(inspect_id).name)
	if r.kind == "mortar" and r.built:
		if r.barrage:
			lines.append("Barrage firing")
		elif float(r.ability_cd) > 0.0:
			lines.append("Barrage ready in %d s" % ceili(float(r.ability_cd)))
		else:
			lines.append("Barrage ready (Q)")
	if r.kind == "hub":
		lines.append("Lets through: %s" % OrderTool.FILTER_NAMES.get(int(r.filter), "some items"))
		lines.append("Outputs: %s" % ("fill in order" if r.priority else "split evenly"))
	if r.kind == "conveyor":
		lines.append("Carries: %s" % OrderTool.FILTER_NAMES.get(int(r.filter), "some items"))
		if r.built:
			lines.append(_line_text("Ammo", r, "ammo"))
			lines.append(_line_text("Resources", r, "res"))
			lines.append("Most per line: %d/min" % int(r.max_rate))
	if r.kind == "depot":
		lines.append("Ore %d / %d    Crates %d / %d" % [int(r.stock_ore), r.target_ore, r.stock_ammo, r.target_ammo])
		lines.append("Supplies sites and guns within %d m" % int(Battle.supply_reach().y))
	if (r.kind == "depot" or r.kind == "core") and int(r.get("site", 0)) > 0:
		lines.append("Area: %s" % Battle.site_name(int(r.site)))
	# Name and health go beside the picture; the rest in two columns.
	lines.remove_at(0)
	lines = lines.filter(func(l: String) -> bool: return not l.begins_with("HP "))
	var box := _info_box(INFO_H + maxf(0.0, ceilf(lines.size() / 2.0) - 6.0) * 18.0)
	_portrait(box, r.kind, NAMES.get(r.kind, r.kind), float(r.hp), font)
	var col_w := (box.size.x - 150.0) * 0.5
	for i in lines.size():
		var at := box.position + Vector2(150.0 + (i / ceili(lines.size() / 2.0)) * col_w, 62 + (i % ceili(lines.size() / 2.0)) * 18)
		draw_string(font, at, lines[i], HORIZONTAL_ALIGNMENT_LEFT, col_w - 8, 13, Color(0.85, 0.88, 0.92))
		if lines[i].begins_with("Status: "):
			var hit := Rect2(at - Vector2(0, 14), Vector2(col_w - 8, 18))
			if hit.has_point(get_local_mouse_position()):
				_draw_status_tip(font, st, hit)


const ICONS := preload("res://scripts/icons.gd")
const CARD_COLS := 5
const BTN := 70.0
const BTN_GAP := 4.0
const CARD_W := CARD_COLS * (BTN + BTN_GAP) + 8.0
const INFO_H := 150.0


func _card_height() -> float:
	if card_buttons.is_empty():
		return 0.0
	return 8.0 + ceilf(card_buttons.size() / float(CARD_COLS)) * (BTN + BTN_GAP)


## Command card, bottom right: a grid of picture buttons, each with its
## hotkey (top left) and name (bottom); a build button also shows its cost.
## It shows the orders of what is selected. Hovering a button shows what it
## does; an unavailable one is grey and its tooltip says why.
func _draw_card(font: Font) -> void:
	if card_buttons.is_empty():
		return
	var h := _card_height()
	var box := Rect2(Vector2(size.x - CARD_W - 10, size.y - h - 40), Vector2(CARD_W, h))
	draw_rect(box, Color(0.03, 0.04, 0.05, 0.85))
	draw_rect(box, Color(0.45, 0.5, 0.55, 0.9), false, 1.0)
	if card_title != "":
		draw_rect(Rect2(box.position - Vector2(0, 24), Vector2(CARD_W, 24)), Color(0, 0, 0, 0.8))
		draw_string(font, box.position + Vector2(8, -7), card_title, HORIZONTAL_ALIGNMENT_LEFT, CARD_W - 16, 14, Color(1.0, 0.85, 0.4))
	var mouse := get_viewport().get_mouse_position()
	var tip_b: Array = []
	for i in card_buttons.size():
		var b: Array = card_buttons[i]
		var r := Rect2(box.position + Vector2(6 + (i % CARD_COLS) * (BTN + BTN_GAP), 6 + (i / CARD_COLS) * (BTN + BTN_GAP)),
			Vector2(BTN, BTN))
		var hover := r.has_point(mouse)
		# A fifth entry, when not empty, says why the button is unavailable.
		var off: bool = b.size() > 4 and String(b[4]) != ""
		var bg := Color(0.24, 0.29, 0.34) if not off else Color(0.1, 0.1, 0.11)
		if hover and not off:
			bg = Color(0.26, 0.33, 0.4)
		draw_rect(r, bg)
		var action: String = b[3]
		var tex: Texture2D = ICONS.for_action(action)
		var tint := Color(1, 1, 1) if not off else Color(0.35, 0.35, 0.35)
		var pic := Rect2(r.position + Vector2(4, 2), Vector2(BTN - 8, BTN - 18))
		if tex:
			var side := minf(pic.size.x, pic.size.y)
			draw_texture_rect(tex, Rect2(pic.get_center() - Vector2(side, side) * 0.5, Vector2(side, side)), false, tint)
		else:
			ICONS.draw_glyph(self, action, pic, Color(0.85, 0.9, 0.95) * tint)
		# Hotkey, top left.
		var key: String = b[0]
		var kw := font.get_string_size(key, HORIZONTAL_ALIGNMENT_LEFT, -1, 12).x
		draw_rect(Rect2(r.position, Vector2(kw + 6, 15)), Color(0, 0, 0, 0.7))
		draw_string(font, r.position + Vector2(3, 12), key, HORIZONTAL_ALIGNMENT_LEFT, -1, 12,
			Color(0.55, 0.5, 0.4) if off else Color(1.0, 0.85, 0.4))
		# Name, bottom; two lines when it does not fit on one.
		var name: String = b[1]
		var two := font.get_string_size(name, HORIZONTAL_ALIGNMENT_LEFT, -1, 10).x > BTN - 4
		var nh := 25.0 if two else 14.0
		draw_rect(Rect2(r.position + Vector2(0, BTN - nh), Vector2(BTN, nh)), Color(0, 0, 0, 0.65))
		draw_multiline_string(font, r.position + Vector2(2, BTN - nh + 10), name, HORIZONTAL_ALIGNMENT_CENTER, BTN - 4, 10, 2,
			Color(0.5, 0.5, 0.5) if off else Color(1, 1, 1))
		draw_rect(r, Color(1.0, 0.85, 0.4) if hover and not off else Color(0.4, 0.45, 0.5), false, 1.0)
		card_rects.append([r, action])
		if hover:
			tip_b = b
	if not tip_b.is_empty():
		_draw_tip(font, tip_b, mouse, box.position.y - (24.0 if card_title != "" else 0.0))


## Tooltip over the card: name and hotkey, cost, what it does, and why it
## is unavailable.
func _draw_tip(font: Font, b: Array, mouse: Vector2, bottom: float) -> void:
	var lines: Array = [["%s  (%s)" % [b[1], b[0]], 15, Color(1, 1, 1)]]
	if b.size() > 5 and String(b[5]) != "":
		lines.append([String(b[5]), 13, Color(1.0, 0.85, 0.4)])
	var w := 360.0
	var body: String = b[2]
	var off: bool = b.size() > 4 and String(b[4]) != ""
	var h := 12.0 + lines.size() * 20.0 + font.get_multiline_string_size(body, HORIZONTAL_ALIGNMENT_LEFT, w - 16, 13).y + (20.0 if off else 0.0)
	var at := Vector2(clampf(mouse.x - w * 0.5, 8.0, size.x - w - 8.0), bottom - h - 6.0)
	draw_rect(Rect2(at, Vector2(w, h)), Color(0, 0, 0, 0.9))
	draw_rect(Rect2(at, Vector2(w, h)), Color(0.45, 0.5, 0.55), false, 1.0)
	var y := at.y + 20.0
	for l in lines:
		draw_string(font, Vector2(at.x + 8, y), l[0], HORIZONTAL_ALIGNMENT_LEFT, w - 16, l[1], l[2])
		y += 20.0
	draw_multiline_string(font, Vector2(at.x + 8, y - 4), body, HORIZONTAL_ALIGNMENT_LEFT, w - 16, 13, -1, Color(0.85, 0.88, 0.92))
	if off:
		draw_string(font, Vector2(at.x + 8, at.y + h - 8), String(b[4]), HORIZONTAL_ALIGNMENT_LEFT, w - 16, 13, Color(1.0, 0.5, 0.4))


## Selected units, bottom left: count per kind and what they are doing.
func _draw_selection(font: Font) -> void:
	if selection == null or selection.selected.is_empty():
		return
	var ids := battle.colony_ids()
	var kinds := battle.colony_kinds()
	var orders := battle.colony_orders()
	var ammo := battle.colony_ammo()
	var counts := {}
	var ammo_sum := {}
	var armed := {}
	for k in ids.size():
		if not selection.selected.has(ids[k]):
			continue
		var kind := Battle.kind_name(kinds[k])
		var name: String = UNIT_NAMES.get(kind, kind)
		var o: String = ORDER_NAMES[orders[k]] if k < orders.size() else ""
		var key := "%s|%s" % [name, o]
		counts[key] = counts.get(key, 0) + 1
		if kind in ARMED_UNITS and k < ammo.size():
			ammo_sum[key] = float(ammo_sum.get(key, 0.0)) + ammo[k]
			armed[key] = true
	var box := _info_box(INFO_H)
	var n := selection.selected.size()
	if counts.size() == 1:
		# One kind: its picture, name, and what it is doing.
		var key: String = counts.keys()[0]
		var parts: PackedStringArray = key.split("|")
		var kind := ""
		for k in UNIT_NAMES:
			if UNIT_NAMES[k] == parts[0]:
				kind = k
		_portrait(box, kind, parts[0] if n == 1 else "%s x%d" % [parts[0], n], -1.0, font)
		var at := box.position + Vector2(150, 48)
		draw_string(font, at, "Orders: %s" % parts[1], HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Color(0.85, 0.88, 0.92))
		if armed.has(key):
			_bar(Rect2(at + Vector2(0, 12), Vector2(200, 8)), float(ammo_sum[key]) / int(counts[key]), Color(1.0, 0.8, 0.3))
			draw_string(font, at + Vector2(208, 20), "ammunition", HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(0.8, 0.8, 0.8))
		return
	# Several kinds: one tile per kind and order with its count.
	draw_string(font, box.position + Vector2(12, 22), "%d selected" % n, HORIZONTAL_ALIGNMENT_LEFT, -1, 16)
	var i := 0
	for key in counts:
		var parts: PackedStringArray = (key as String).split("|")
		var kind := ""
		for k in UNIT_NAMES:
			if UNIT_NAMES[k] == parts[0]:
				kind = k
		var t := Rect2(box.position + Vector2(12 + (i % 8) * 70, 32 + (i / 8) * 58), Vector2(64, 54))
		if t.end.x > box.end.x:
			break
		draw_rect(t, Color(0.12, 0.15, 0.18))
		var tex: Texture2D = ICONS.for_action(kind)
		if tex:
			draw_texture_rect(tex, Rect2(t.position + Vector2(12, 0), Vector2(40, 40)), false)
		draw_string(font, t.position + Vector2(3, 13), "x%d" % counts[key], HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(1.0, 0.85, 0.4))
		draw_string(font, t.position + Vector2(0, 51), parts[1], HORIZONTAL_ALIGNMENT_CENTER, 64, 10, Color(0.8, 0.85, 0.9))
		if armed.has(key):
			_bar(Rect2(t.position + Vector2(4, 40), Vector2(56, 3)), float(ammo_sum[key]) / int(counts[key]), Color(1.0, 0.8, 0.3))
		draw_rect(t, Color(0.4, 0.45, 0.5), false, 1.0)
		i += 1


## The selection panel, bottom center between the minimap and the card.
func _info_box(h: float) -> Rect2:
	var x0 := 232.0
	var x1 := size.x - CARD_W - 20.0
	var w := minf(x1 - x0, 620.0)
	var box := Rect2(Vector2(x0 + (x1 - x0 - w) * 0.5, size.y - h - 40.0), Vector2(w, h))
	draw_rect(box, Color(0.03, 0.04, 0.05, 0.85))
	draw_rect(box, Color(0.45, 0.5, 0.55, 0.9), false, 1.0)
	return box


## Picture of `kind`, its name, and a health bar when `hp` >= 0.
func _portrait(box: Rect2, kind: String, name: String, hp: float, font: Font) -> void:
	var pic := Rect2(box.position + Vector2(10, 10), Vector2(128, 128))
	draw_rect(pic, Color(0.12, 0.15, 0.18))
	var tex: Texture2D = ICONS.for_action(kind)
	if tex:
		draw_texture_rect(tex, pic, false)
	draw_rect(pic, Color(0.4, 0.45, 0.5), false, 1.0)
	draw_string(font, box.position + Vector2(150, 24), name, HORIZONTAL_ALIGNMENT_LEFT, box.size.x - 160, 17)
	if hp >= 0.0:
		_bar(Rect2(box.position + Vector2(150, 30), Vector2(200, 8)), hp, _hp_color(hp))
		draw_string(font, box.position + Vector2(358, 38), "%d%%" % roundi(hp * 100.0), HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(0.85, 0.88, 0.92))


func _bar(r: Rect2, f: float, col: Color) -> void:
	draw_rect(r, Color(0, 0, 0, 0.8))
	draw_rect(Rect2(r.position, Vector2(r.size.x * clampf(f, 0.0, 1.0), r.size.y)), col)


## Production statistics (P): the last minute and since landing.
func _draw_prod(font: Font, s: Dictionary) -> void:
	var m: PackedFloat32Array = s.prod_minute
	var t: PackedFloat32Array = s.prod_total
	var hist: PackedFloat32Array = s.get("prod_history", PackedFloat32Array())
	var ratios: PackedFloat32Array = s.get("ratios", PackedFloat32Array())
	if m.size() < 5:
		return
	var names := ["Ore mined", "Crystals mined", "Ammunition made (rounds)", "Ammunition fired (rounds)",
		"Ore spent building and repairing"]
	var w := 640.0
	var row_h := 30.0
	var box := Rect2(Vector2(size.x - w - 10, 70), Vector2(w, 50 + names.size() * row_h + 116))
	draw_rect(box, Color(0, 0, 0, 0.78))
	var x := box.position.x
	var muted := Color(0.7, 0.75, 0.8)
	draw_string(font, box.position + Vector2(10, 22), "Production (P)", HORIZONTAL_ALIGNMENT_LEFT, -1, 16)
	draw_string(font, Vector2(x + 260, box.position.y + 22), "last min", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, muted)
	draw_string(font, Vector2(x + 335, box.position.y + 22), "total", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, muted)
	var minutes := hist.size() / 5
	draw_string(font, Vector2(x + 410, box.position.y + 22), "per minute, last %d min" % minutes if minutes > 0 else "per minute (after the first minute)",
		HORIZONTAL_ALIGNMENT_LEFT, -1, 13, muted)
	for i in names.size():
		var y := box.position.y + 50 + i * row_h
		draw_string(font, Vector2(x + 10, y), names[i], HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		draw_string(font, Vector2(x + 260, y), "%d" % int(m[i]), HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		draw_string(font, Vector2(x + 335, y), "%d" % int(t[i]), HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		_spark(Rect2(x + 410, y - 16, w - 420, 20), hist, i, minutes)
	# Rated capacity: what the built drills, plants and guns can do.
	if ratios.size() >= 5:
		var y := box.position.y + 50 + names.size() * row_h + 6
		draw_line(Vector2(x + 10, y - 14), Vector2(box.end.x - 10, y - 14), Color(1, 1, 1, 0.15))
		draw_string(font, Vector2(x + 10, y), "Capacity per minute (built drills, plants and guns)",
			HORIZONTAL_ALIGNMENT_LEFT, -1, 14, muted)
		var ore_line := "Ore: drills %d, munitions plants take up to %d" % [int(ratios[0]), int(ratios[2])]
		var cr_line := "Crystals: drills %d" % int(ratios[1])
		var ammo_need := ratios[4]
		var ammo_ratio := ratios[3] / ammo_need if ammo_need > 0.0 else 0.0
		var ammo_line := "Ammunition: plants make up to %d rounds; guns firing nonstop use %d (%.2f : 1)" % [
			int(ratios[3]), int(ammo_need), ammo_ratio]
		draw_string(font, Vector2(x + 10, y + 22), ore_line, HORIZONTAL_ALIGNMENT_LEFT, -1, 14,
			Color(0.5, 1.0, 0.55) if ratios[0] >= ratios[2] else Color(1.0, 0.75, 0.3))
		draw_string(font, Vector2(x + 10, y + 44), cr_line, HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		draw_string(font, Vector2(x + 10, y + 66), ammo_line, HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
	var net := float(m[2]) - float(m[3])
	draw_string(font, Vector2(x + 10, box.end.y - 8),
		"Ammunition, last minute: %s%d rounds" % ["+" if net >= 0.0 else "", int(net)], HORIZONTAL_ALIGNMENT_LEFT, -1, 13,
		Color(0.5, 1.0, 0.55) if net >= 0.0 else Color(1.0, 0.5, 0.4))


## One statistic over whole minutes as thin bars, scaled to its own peak,
## with the peak labeled.
func _spark(r: Rect2, hist: PackedFloat32Array, stat: int, minutes: int) -> void:
	draw_line(Vector2(r.position.x, r.end.y), Vector2(r.end.x - 50, r.end.y), Color(1, 1, 1, 0.2))
	if minutes == 0:
		return
	var peak := 0.0
	for k in minutes:
		peak = maxf(peak, hist[k * 5 + stat])
	if peak <= 0.0:
		return
	var slots := 30
	var bw := (r.size.x - 50) / slots
	for k in minutes:
		var v := hist[k * 5 + stat]
		var h := maxf(v / peak * r.size.y, 1.0)
		var bx := r.position.x + (slots - minutes + k) * bw
		draw_rect(Rect2(bx + 1, r.end.y - h, maxf(bw - 2, 1), h), Color(0.45, 0.75, 1.0))
	draw_string(get_theme_default_font(), Vector2(r.end.x - 46, r.end.y), "%d" % int(peak),
		HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(0.7, 0.75, 0.8))


## Megawatts as text: one decimal unless whole.
static func mw(v: float) -> String:
	return "%d" % roundi(v) if absf(v - roundf(v)) < 0.05 else "%.1f" % v


static func _hp_color(f: float) -> Color:
	if f > 0.6:
		return Color(0.4, 0.9, 0.4)
	if f > 0.3:
		return Color(1.0, 0.8, 0.25)
	return Color(1.0, 0.3, 0.25)
