class_name Hud
extends Control
## Resource bar and Hive countdown, Core HP bar, HP and construction bars
## and status tags over structures, the build bar, the landing site picker,
## the panel for a selected structure, the selection panel and command
## card, production statistics (P), and the defeat and victory screens.

signal restart_requested

var battle: Battle
var camera: Camera3D
var structures: StructureLayer
## Text for the build bar (set by BuildTool).
var build_text := ""
## Landing sites (from MapLayer) while choosing where to land.
var sites: Array = []
## Structure shown in the panel, or -1 (set by Inspector).
var inspect_id := -1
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
}
const SITE_TAGS := {
	1: ["SELF-SUSTAINING", Color(0.45, 1.0, 0.5)],
	2: ["NEEDS SUPPLY", Color(1.0, 0.7, 0.25)],
	3: ["UNDER CONSTRUCTION", Color(0.3, 0.9, 1.0)],
}
const ORDER_NAMES := ["idle", "moving", "holding", "patrolling", "guarding"]
## Units that carry a magazine (game_core::kinds::UnitKind::magazine).
const ARMED_UNITS := ["walker", "anti_swarm", "heavy_walker"]
const UNIT_NAMES := {
	"walker": "Walker", "crew": "Crew", "builder_bot": "Builder bot", "scout": "Scout",
	"anti_swarm": "Anti-swarm unit", "heavy_walker": "Heavy walker",
}
const NAMES := {
	"core": "Core", "wall": "Wall", "machine_gun": "Machine gun", "autocannon": "Autocannon",
	"mortar": "Mortar", "drill_large": "Large drill", "drill_small": "Small drill",
	"crystal_drill": "Crystal drill", "munitions_plant": "Munitions plant",
	"factory_small": "Small robotics factory", "conveyor": "Conveyor", "hub": "Hub",
	"depot": "Depot", "factory_medium": "Medium robotics factory",
	"factory_large": "Large robotics factory",
}

var _defeat: PanelContainer
var _victory: PanelContainer
var _victory_label: Label


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	_defeat = _screen("The Core has fallen.\n\nPress R to restart.", Color(1.0, 0.55, 0.5))
	_victory = _screen("", Color(0.55, 1.0, 0.6))
	_victory_label = _victory.get_child(0)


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
	var defeated: bool = not s.is_empty() and bool(s.defeated)
	if defeated != _defeat.visible:
		_defeat.visible = defeated
		_defeat.position = (size - _defeat.size) * 0.5
	var won: bool = not s.is_empty() and bool(s.won) and not defeated and not _victory.has_meta("dismissed")
	if won != _victory.visible:
		_victory_label.text = "Extraction target reached: %d ore held.\n\nPress R to play again, Esc to keep playing." % int(s.extraction_target)
		_victory.visible = won
		_victory.position = (size - _victory.size) * 0.5


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if not (k and k.pressed and not k.echo):
		return
	if k.keycode == KEY_R and (_defeat.visible or _victory.visible):
		restart_requested.emit()
		get_viewport().set_input_as_handled()
	elif k.keycode == KEY_ESCAPE and _victory.visible:
		_victory.visible = false
		_victory.set_meta("dismissed", true)
		get_viewport().set_input_as_handled()


func _draw() -> void:
	if battle == null or camera == null:
		return
	var s := battle.stats()
	if s.is_empty():
		return
	var font := get_theme_default_font()
	var landed: bool = int(s.landed) >= 0
	if not landed:
		_draw_site_picker(font)
	else:
		_draw_top(font, s)
	if structures:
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
	var w := 360.0
	var top := Rect2(Vector2((size.x - w) * 0.5, 14), Vector2(w, 14))
	draw_rect(top.grow(2), Color(0, 0, 0, 0.6))
	var hp: float = s.core_hp
	draw_rect(Rect2(top.position, Vector2(w * hp, top.size.y)), _hp_color(hp))
	draw_string(font, top.position + Vector2(0, 32), "Core %d%%" % roundi(hp * 100.0),
		HORIZONTAL_ALIGNMENT_CENTER, w, 14)
	# Resources, top left.
	var ammo_cap: float = maxf(float(s.ammo_cap), 1.0)
	var line := "Ore %d / %d    Crystals %d    Ammunition %d%%" % [
		int(s.ore), int(s.extraction_target), int(s.crystals), roundi(float(s.ammo) / ammo_cap * 100.0)]
	if bool(s.debug):
		line += "    DEBUG MODE"
	draw_rect(Rect2(Vector2(8, 8), Vector2(430, 52)), Color(0, 0, 0, 0.6))
	draw_string(font, Vector2(16, 28), line, HORIZONTAL_ALIGNMENT_LEFT, -1, 15,
		Color(1, 0.9, 0.7))
	var wave := ""
	var t: float = s.next_wave_s
	if not bool(s.spawning):
		wave = "Hive spawning off"
	elif int(s.waves_sent) == 0:
		wave = "Hive arrives in %d:%02d" % [int(t) / 60, int(t) % 60]
	else:
		wave = "Wave %d    Next wave in %d:%02d" % [int(s.waves_sent), int(t) / 60, int(t) % 60]
	var urgent: bool = bool(s.spawning) and t < 30.0
	draw_string(font, Vector2(16, 50), wave, HORIZONTAL_ALIGNMENT_LEFT, -1, 15,
		Color(1, 0.4, 0.35) if urgent else Color(0.85, 0.85, 0.9))


func _draw_site_picker(font: Font) -> void:
	var w := 560.0
	var h := 64.0 + sites.size() * 58.0
	var r := Rect2(Vector2(size.x - w - 14, 14), Vector2(w, h))
	draw_rect(r, Color(0, 0, 0, 0.72))
	draw_string(font, r.position + Vector2(16, 28), "Choose a landing site: click a marker or press 1-%d" % sites.size(),
		HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Color(0.6, 1.0, 0.7))
	draw_string(font, r.position + Vector2(16, 48), "The red area is where the Hive comes from.",
		HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Color(1.0, 0.55, 0.5))
	for i in sites.size():
		var st: Dictionary = sites[i]
		var y := r.position.y + 76.0 + i * 58.0
		var title := "%d  %s: %s" % [i + 1, st.style, st.blurb]
		draw_string(font, Vector2(r.position.x + 16, y), title, HORIZONTAL_ALIGNMENT_LEFT, -1, 16)
		var crystal := "none near" if float(st.crystal_dist) < 0.0 else "%d m" % int(st.crystal_dist)
		var detail := "Hive %d m by path   approaches %d   open %d%%   ore x%.1f   other ore %d   crystals %s" % [
			int(st.hive_path), int(st.approaches), roundi(float(st.open) * 100.0),
			float(st.richness), int(st.ore_near), crystal]
		draw_string(font, Vector2(r.position.x + 34, y + 22), detail, HORIZONTAL_ALIGNMENT_LEFT, -1, 13,
			Color(0.8, 0.85, 0.9))


func _draw_tags(font: Font) -> void:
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
		var site: int = r.get("site", 0)
		if SITE_TAGS.has(site) and r.kind == "depot":
			var tag: Array = SITE_TAGS[site]
			var tw := font.get_string_size(tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 12).x + 10
			var box := Rect2(sp + Vector2(-tw * 0.5, -40), Vector2(tw, 16))
			draw_rect(box, Color(0, 0, 0, 0.75))
			draw_string(font, box.position + Vector2(5, 12), tag[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 12, tag[1])


func _draw_panel(font: Font) -> void:
	if inspect_id < 0 or not structures.records.has(inspect_id):
		return
	var r: Dictionary = structures.records[inspect_id]
	var lines: Array[String] = []
	lines.append(NAMES.get(r.kind, r.kind))
	if not r.built:
		lines.append("Under construction %d%%" % roundi(float(r.progress) * 100.0))
	lines.append("HP %d%%" % roundi(float(r.hp) * 100.0))
	var st: int = r.status
	if st != 0:
		lines.append("Status: %s" % Battle.status_name(st))
	if Battle.weapon_range(r.kind).y > 0.0:
		lines.append("Magazine %d%%" % roundi(float(r.mag) * 100.0))
	if r.kind == "conveyor":
		lines.append("Load %d%%" % roundi(float(r.load) * 100.0))
		if r.end_free:
			lines.append("End leads nowhere")
	elif int(r.free_in) + int(r.free_out) > 0 or r.kind != "wall":
		lines.append("Free ports: %d in, %d out" % [r.free_in, r.free_out])
	if r.kind.begins_with("factory"):
		lines.append("Queue %d/5   %d%%" % [r.queue, roundi(float(r.queue_t) * 100.0)])
	match r.kind:
		"machine_gun", "autocannon", "mortar", "wall":
			if int(r.level) > 0:
				lines.append("Upgrade level %d/3" % int(r.level))
		"hub":
			lines.append("Level %d/3" % (int(r.level) + 1))
		"conveyor":
			lines.append("Lines %d/4   Speed %d/3" % [int(r.level) + 1, int(r.speed_level)])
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
			lines.append("  " + ", ".join(parts.slice(3)))
			if int(rs.active) >= 0:
				lines.append("Researching %s: %d s left" % [Battle.research_name(int(rs.active)), ceili(float(rs.left))])
	if r.kind in ["machine_gun", "autocannon", "mortar"] and r.built:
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
	if r.kind == "depot":
		lines.append("Ore %d / %d    Crates %d / %d" % [int(r.stock_ore), r.target_ore, r.stock_ammo, r.target_ammo])
		lines.append("Supplies sites and guns within %d m" % int(Battle.supply_reach().y))
	if (r.kind == "depot" or r.kind == "core") and int(r.get("site", 0)) > 0:
		lines.append("Area: %s" % Battle.site_name(int(r.site)))
	var w := 300.0
	var h := 14.0 + lines.size() * 20.0
	var box := Rect2(Vector2(size.x - w - 10, size.y - h - 46 - _card_height()), Vector2(w, h))
	draw_rect(box, Color(0, 0, 0, 0.72))
	for i in lines.size():
		draw_string(font, box.position + Vector2(10, 22 + i * 20), lines[i], HORIZONTAL_ALIGNMENT_LEFT, -1,
			16 if i == 0 else 14, Color(1, 1, 1) if i == 0 else Color(0.85, 0.88, 0.92))


const CARD_W := 340.0
const CARD_ROW := 26.0


## Build menu buttons carry a cost line (sixth entry) and are taller.
func _row_h() -> float:
	return 42.0 if not card_buttons.is_empty() and card_buttons[0].size() > 5 else CARD_ROW


func _card_height() -> float:
	return 0.0 if card_buttons.is_empty() else 12.0 + ceilf(card_buttons.size() / 2.0) * _row_h()


## Command card, bottom right: two columns of buttons with their hotkeys.
## Hovering a button shows what it does.
func _draw_card(font: Font) -> void:
	if card_buttons.is_empty():
		return
	var h := _card_height()
	var box := Rect2(Vector2(size.x - CARD_W - 10, size.y - h - 40), Vector2(CARD_W, h))
	draw_rect(box, Color(0, 0, 0, 0.72))
	if card_title != "":
		draw_rect(Rect2(box.position - Vector2(0, 24), Vector2(CARD_W, 24)), Color(0, 0, 0, 0.72))
		draw_string(font, box.position + Vector2(8, -7), card_title, HORIZONTAL_ALIGNMENT_LEFT, CARD_W - 16, 14, Color(1.0, 0.85, 0.4))
	var mouse := get_viewport().get_mouse_position()
	var tip := ""
	var rh := _row_h()
	for i in card_buttons.size():
		var b: Array = card_buttons[i]
		var col := i % 2
		var row := i / 2
		var r := Rect2(box.position + Vector2(6 + col * (CARD_W - 6) * 0.5, 6 + row * rh),
			Vector2((CARD_W - 18) * 0.5, rh - 4))
		var hover := r.has_point(mouse)
		# A fifth entry, when not empty, says why the button is unavailable.
		var off: bool = b.size() > 4 and String(b[4]) != ""
		draw_rect(r, Color(0.25, 0.3, 0.36, 0.95) if hover and not off else Color(0.14, 0.17, 0.2, 0.95))
		draw_string(font, r.position + Vector2(6, 16), b[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 12,
			Color(0.55, 0.5, 0.4) if off else Color(1.0, 0.85, 0.4))
		draw_string(font, r.position + Vector2(40, 16), b[1], HORIZONTAL_ALIGNMENT_LEFT, (CARD_W - 18) * 0.5 - 44, 13,
			Color(0.5, 0.5, 0.5) if off else Color(1, 1, 1))
		if b.size() > 5:
			draw_string(font, r.position + Vector2(40, 32), b[5], HORIZONTAL_ALIGNMENT_LEFT, (CARD_W - 18) * 0.5 - 44, 11,
				Color(0.9, 0.5, 0.4) if off else Color(0.7, 0.75, 0.8))
		card_rects.append([r, b[3]])
		if hover:
			tip = b[2]
	if tip != "":
		var tw := minf(font.get_string_size(tip, HORIZONTAL_ALIGNMENT_LEFT, -1, 13).x + 16, 520.0)
		var at := Vector2(minf(mouse.x, size.x - tw - 8), box.position.y - (54 if card_title != "" else 30))
		draw_rect(Rect2(at, Vector2(tw, 24)), Color(0, 0, 0, 0.85))
		draw_string(font, at + Vector2(8, 17), tip, HORIZONTAL_ALIGNMENT_LEFT, tw - 16, 13, Color(0.9, 0.92, 0.95))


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
	var lines: Array[String] = ["Selected: %d" % selection.selected.size()]
	for key in counts:
		var parts: PackedStringArray = (key as String).split("|")
		var line := "%s x%d   %s" % [parts[0], counts[key], parts[1]]
		if armed.has(key):
			line += "   ammo %d%%" % roundi(float(ammo_sum[key]) / int(counts[key]) * 100.0)
		lines.append(line)
	var w := 280.0
	var h := 12.0 + lines.size() * 20.0
	# Right of the minimap.
	var box := Rect2(Vector2(232, size.y - h - 46), Vector2(w, h))
	draw_rect(box, Color(0, 0, 0, 0.72))
	for i in lines.size():
		draw_string(font, box.position + Vector2(10, 20 + i * 20), lines[i], HORIZONTAL_ALIGNMENT_LEFT, -1,
			15 if i == 0 else 14, Color(1, 1, 1) if i == 0 else Color(0.85, 0.88, 0.92))


## Production statistics (P): the last minute and since landing.
func _draw_prod(font: Font, s: Dictionary) -> void:
	var m: PackedFloat32Array = s.prod_minute
	var t: PackedFloat32Array = s.prod_total
	if m.size() < 5:
		return
	var rows := [
		["Ore mined", m[0], t[0]],
		["Crystals mined", m[1], t[1]],
		["Ammunition made (rounds)", m[2], t[2]],
		["Ammunition fired (rounds)", m[3], t[3]],
		["Ore spent building and repairing", m[4], t[4]],
	]
	var w := 470.0
	var box := Rect2(Vector2(size.x - w - 10, 70), Vector2(w, 46 + rows.size() * 22))
	draw_rect(box, Color(0, 0, 0, 0.75))
	draw_string(font, box.position + Vector2(10, 22), "Production (P)", HORIZONTAL_ALIGNMENT_LEFT, -1, 16)
	draw_string(font, box.position + Vector2(290, 22), "last min", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, Color(0.7, 0.75, 0.8))
	draw_string(font, box.position + Vector2(380, 22), "total", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, Color(0.7, 0.75, 0.8))
	for i in rows.size():
		var y := box.position.y + 46 + i * 22
		var row: Array = rows[i]
		draw_string(font, Vector2(box.position.x + 10, y), row[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		draw_string(font, Vector2(box.position.x + 290, y), "%d" % int(row[1]), HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
		draw_string(font, Vector2(box.position.x + 380, y), "%d" % int(row[2]), HORIZONTAL_ALIGNMENT_LEFT, -1, 14)
	var net := float(m[2]) - float(m[3])
	draw_string(font, Vector2(box.position.x + 10, box.end.y - 6),
		"Ammunition, last minute: %s%d rounds" % ["+" if net >= 0.0 else "", int(net)], HORIZONTAL_ALIGNMENT_LEFT, -1, 13,
		Color(0.5, 1.0, 0.55) if net >= 0.0 else Color(1.0, 0.5, 0.4))


static func _hp_color(f: float) -> Color:
	if f > 0.6:
		return Color(0.4, 0.9, 0.4)
	if f > 0.3:
		return Color(1.0, 0.8, 0.25)
	return Color(1.0, 0.3, 0.25)
