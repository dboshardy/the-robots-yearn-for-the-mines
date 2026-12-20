class_name Inspector
extends Node
## Click a structure (with no build tool active) to show it in the HUD
## panel. With a factory shown, Q queues a builder bot and C cancels the
## last one. Esc clears.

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
		if k == KEY_ESCAPE:
			hud.inspect_id = -1
			return
		var r: Dictionary = structures.records.get(hud.inspect_id, {})
		if r.is_empty() or r.kind != "factory_small":
			return
		if k == KEY_Q:
			battle.queue_bot(hud.inspect_id)
			get_viewport().set_input_as_handled()
		elif k == KEY_C:
			battle.cancel_unit(hud.inspect_id)
			get_viewport().set_input_as_handled()


## The structure under a ground point: inside a footprint, or on a wall or
## conveyor line. -1 for none.
func structure_at(p: Vector2) -> int:
	var best := -1
	var best_d := INF
	for id in structures.records:
		var r: Dictionary = structures.records[id]
		var d: float
		if r.kind == "wall" or r.kind == "conveyor":
			d = p.distance_to(Geometry2D.get_closest_point_to_segment(p, r.a, r.b))
			if d > (1.6 if r.kind == "wall" else 1.0):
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
