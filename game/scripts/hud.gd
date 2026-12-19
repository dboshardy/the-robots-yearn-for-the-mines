class_name Hud
extends Control
## Core HP bar, HP bars over damaged structures, the build bar, and the
## defeat screen.

signal restart_requested

var battle: Battle
var camera: Camera3D
var structures: StructureLayer
## Text for the build bar (set by BuildTool).
var build_text := ""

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
	# Core HP, top center.
	var w := 360.0
	var top := Rect2(Vector2((size.x - w) * 0.5, 14), Vector2(w, 14))
	draw_rect(top.grow(2), Color(0, 0, 0, 0.6))
	var hp: float = s.core_hp
	draw_rect(Rect2(top.position, Vector2(w * hp, top.size.y)), _hp_color(hp))
	draw_string(get_theme_default_font(), top.position + Vector2(0, 32), "Core %d%%" % roundi(hp * 100.0),
		HORIZONTAL_ALIGNMENT_CENTER, w, 14)
	# Damaged structures.
	if structures:
		for id in structures.records:
			var r: Dictionary = structures.records[id]
			var f: float = r.hp
			if f >= 0.999 or r.kind == "core":
				continue
			var p: Vector3 = r.pos + Vector3(0, 6.5 if r.on_wall else 4.5, 0)
			if camera.is_position_behind(p):
				continue
			var sp := camera.unproject_position(p)
			var bw := 34.0
			var rect := Rect2(sp - Vector2(bw * 0.5, 2.5), Vector2(bw, 5))
			draw_rect(rect.grow(1), Color(0, 0, 0, 0.7))
			draw_rect(Rect2(rect.position, Vector2(bw * f, 5)), _hp_color(f))
	if build_text != "":
		var font := get_theme_default_font()
		var pos := Vector2(14, size.y - 18)
		draw_rect(Rect2(pos - Vector2(6, 20), Vector2(size.x - 16, 28)), Color(0, 0, 0, 0.6))
		draw_string(font, pos, build_text, HORIZONTAL_ALIGNMENT_LEFT, -1, 15)


static func _hp_color(f: float) -> Color:
	if f > 0.6:
		return Color(0.4, 0.9, 0.4)
	if f > 0.3:
		return Color(1.0, 0.8, 0.25)
	return Color(1.0, 0.3, 0.25)
