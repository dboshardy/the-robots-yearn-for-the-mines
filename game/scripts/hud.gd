class_name Hud
extends Control
## Resource bar and Hive countdown, Core HP bar, HP and construction bars
## and status tags over structures, the build bar, the landing site picker,
## the panel for a selected structure, and the defeat screen.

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
}
const NAMES := {
	"core": "Core", "wall": "Wall", "machine_gun": "Machine gun", "autocannon": "Autocannon",
	"mortar": "Mortar", "drill_large": "Large drill", "drill_small": "Small drill",
	"crystal_drill": "Crystal drill", "munitions_plant": "Munitions plant",
	"factory_small": "Small robotics factory", "conveyor": "Conveyor", "hub": "Hub",
}

var _defeat: PanelContainer


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	_defeat = PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.05, 0.02, 0.03, 0.85)
	sb.set_content_margin_all(28)
	_defeat.add_theme_stylebox_override("panel", sb)
	var label := Label.new()
	label.text = "The Core has fallen.\n\nPress R to restart."
	label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	label.add_theme_font_size_override("font_size", 30)
	label.add_theme_color_override("font_color", Color(1.0, 0.55, 0.5))
	_defeat.add_child(label)
	_defeat.visible = false
	_defeat.set_anchors_preset(Control.PRESET_CENTER)
	add_child(_defeat)


func _process(_delta: float) -> void:
	queue_redraw()
	if battle == null:
		return
	var s := battle.stats()
	var defeated: bool = not s.is_empty() and bool(s.defeated)
	if defeated != _defeat.visible:
		_defeat.visible = defeated
		_defeat.position = (size - _defeat.size) * 0.5


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if k and k.pressed and not k.echo and k.keycode == KEY_R and _defeat.visible:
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
	if not landed:
		_draw_site_picker(font)
	else:
		_draw_top(font, s)
	if structures:
		_draw_tags(font)
		_draw_panel(font)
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
	var line := "Ore %d    Crystals %d    Ammunition %d%%" % [
		int(s.ore), int(s.crystals), roundi(float(s.ammo) / ammo_cap * 100.0)]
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
	if r.kind == "factory_small":
		lines.append("Queue %d/5   %d%%" % [r.queue, roundi(float(r.queue_t) * 100.0)])
		lines.append("Q: builder bot (%d ore)   C: cancel last" % 60)
	var w := 300.0
	var h := 14.0 + lines.size() * 20.0
	var box := Rect2(Vector2(size.x - w - 10, size.y - h - 46), Vector2(w, h))
	draw_rect(box, Color(0, 0, 0, 0.72))
	for i in lines.size():
		draw_string(font, box.position + Vector2(10, 22 + i * 20), lines[i], HORIZONTAL_ALIGNMENT_LEFT, -1,
			16 if i == 0 else 14, Color(1, 1, 1) if i == 0 else Color(0.85, 0.88, 0.92))


static func _hp_color(f: float) -> Color:
	if f > 0.6:
		return Color(0.4, 0.9, 0.4)
	if f > 0.3:
		return Color(1.0, 0.8, 0.25)
	return Color(1.0, 0.3, 0.25)
