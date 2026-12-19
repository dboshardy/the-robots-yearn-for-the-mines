class_name SelectBox
extends Control
## Draws the drag-select rectangle set by Selection (meta "rect").


func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)


func _draw() -> void:
	var r: Rect2 = get_meta("rect", Rect2())
	if r.size == Vector2.ZERO:
		return
	draw_rect(r, Color(0.35, 1.0, 0.45, 0.12), true)
	draw_rect(r, Color(0.35, 1.0, 0.45, 0.9), false, 1.5)
