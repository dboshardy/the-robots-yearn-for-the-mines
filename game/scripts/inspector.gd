class_name Inspector
extends Node
## Click a structure (with no build tool active) to show it in the HUD
## panel. Esc clears. Orders for the structure shown are in OrderTool.

var battle: Battle
var selection: Selection
var structures: StructureLayer
var hud: Hud
var build: BuildTool


func _unhandled_input(event: InputEvent) -> void:
	if build.placing():
		return
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index != MOUSE_BUTTON_LEFT or not mb.pressed or mb.shift_pressed or mb.double_click:
			return
		var hit = selection.ground_hit(mb.position)
		if hit == null:
			return
		var id := structure_at(Vector2(hit.x, hit.z))
		hud.inspect_id = id
		if id >= 0:
			selection.selected.clear()
			get_viewport().set_input_as_handled()
	elif event is InputEventKey and event.pressed and not event.echo:
		var k := (event as InputEventKey).keycode
		if k == KEY_ESCAPE and hud.inspect_id >= 0:
			hud.inspect_id = -1
			get_viewport().set_input_as_handled()


## The structure under a ground point: inside a footprint, or on a wall or
## conveyor line. -1 for none.
func structure_at(p: Vector2) -> int:
	var best := -1
	var best_d := INF
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var d: float
		if r.kind in ["mine_field", "laser_field", "arc_field"]:
			var lo: Vector2 = r.a
			var hi: Vector2 = r.b
			if p.x < lo.x or p.y < lo.y or p.x > hi.x or p.y > hi.y:
				continue
			# Anything standing in the field is picked first.
			d = 50.0
		elif r.kind == "wall" or r.kind == "conveyor" or r.kind == "trench":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b))
			if d > (1.0 if r.kind == "conveyor" else 1.6):
				continue
			# Conveyors end at node centers: a click on a node picks the node.
			if r.kind == "conveyor":
				d += 2.0
		else:
			var h := Battle.footprint(r.kind) * 0.5 + 0.5
			var c := Vector2(r.pos.x, r.pos.z)
			if absf(p.x - c.x) > h or absf(p.y - c.y) > h:
				continue
			d = p.distance_to(c)
		if d < best_d:
			best_d = d
			best = id
	return best
