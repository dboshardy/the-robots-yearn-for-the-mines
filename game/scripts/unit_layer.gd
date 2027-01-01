class_name UnitLayer
extends Node3D
## Draws every unit kind with one MultiMesh, fed straight from the game
## core's render buffers. The main thread only copies one buffer per kind per
## tick; the shader interpolates between ticks using the `tick_alpha` global.

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")

## Half the largest map width (`map::WIDTH_RANGE`) plus a margin; used as a fixed bounding box so Godot
## does not recompute bounds from 20,000 instances every tick.
const BOUNDS_HALF := 800.0

## Walk cycle per kind: leg height, stride, steps per second (radians), top
## speed m/s, body bob. See shaders/walk.gdshaderinc.
const GAIT := {
	"drone": [0.3, 0.12, 22.0, 6.0, 0.04],
	"walker": [1.0, 0.35, 7.0, 3.5, 0.08],
	"crew": [0.8, 0.16, 11.0, 2.5, 0.04],
	"builder_bot": [0.3, 0.05, 14.0, 4.0, 0.02],
	"scout": [0.8, 0.3, 16.0, 9.0, 0.06],
	"anti_swarm": [0.2, 0.03, 12.0, 3.0, 0.02],
	"heavy_walker": [1.6, 0.4, 5.0, 2.5, 0.1],
	"breacher": [0.3, 0.12, 18.0, 5.0, 0.06],
	"warrior": [0.6, 0.3, 10.0, 4.2, 0.08],
	"tunneler": [0.35, 0.15, 12.0, 3.5, 0.04],
	"strider": [1.4, 0.5, 5.0, 3.0, 0.1],
	"colossus": [2.0, 0.6, 3.5, 2.0, 0.12],
}

var _multimeshes: Array[MultiMesh] = []
var _capacity: Array[int] = []


func setup(battle: Battle) -> void:
	for k in Battle.kind_count():
		var mm := MultiMesh.new()
		mm.transform_format = MultiMesh.TRANSFORM_3D
		mm.use_custom_data = true
		mm.mesh = M.get_mesh(Battle.kind_name(k))
		mm.custom_aabb = AABB(Vector3(-BOUNDS_HALF, -5, -BOUNDS_HALF),
			Vector3(BOUNDS_HALF * 2.0, 30, BOUNDS_HALF * 2.0))
		mm.instance_count = 0
		var mi := MultiMeshInstance3D.new()
		mi.name = "Units_%s" % Battle.kind_name(k)
		mi.multimesh = mm
		mi.material_override = _gait_material(Battle.kind_name(k))
		# Thousands of tiny drone shadows cost more than they add.
		if Battle.kind_name(k) == "drone":
			mi.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		# Nests and gates are drawn by the map layer, seen or not.
		if Battle.kind_name(k) in ["nest", "gate"]:
			mi.visible = false
		add_child(mi)
		_multimeshes.append(mm)
		_capacity.append(0)


## Copies the latest render buffers. Call after `battle.poll()` returns true.
func upload(battle: Battle) -> void:
	for k in _multimeshes.size():
		var mm := _multimeshes[k]
		var count := battle.instance_count(k)
		if count > _capacity[k] or count < _capacity[k] / 4:
			# Grow in powers of two; shrink only when far too large.
			_capacity[k] = 0 if count == 0 else maxi(64, nearest_po2(count))
			mm.instance_count = _capacity[k]
		if _capacity[k] > 0:
			RenderingServer.multimesh_set_buffer(mm.get_rid(), battle.instance_buffer(k, _capacity[k]))
		mm.visible_instance_count = count


## The unit material with this kind's walk cycle set (on the outline pass
## too, when there is one).
static func _gait_material(kind: String) -> ShaderMaterial:
	var body: ShaderMaterial = K.unit_material().duplicate()
	var passes := [body]
	if body.next_pass:
		body.next_pass = body.next_pass.duplicate()
		passes.append(body.next_pass)
	var g: Array = GAIT.get(kind, [0.0, 0.0, 0.0, 1.0, 0.0])
	for m in passes:
		m.set_shader_parameter("leg_height", g[0])
		m.set_shader_parameter("stride", g[1])
		m.set_shader_parameter("step_rate", g[2])
		m.set_shader_parameter("top_speed", g[3])
		m.set_shader_parameter("bob", g[4])
	return body
