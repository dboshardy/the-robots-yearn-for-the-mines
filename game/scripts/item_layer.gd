class_name ItemLayer
extends MultiMeshInstance3D
## Items on conveyors: ore, crystals and ammunition crates, one MultiMesh,
## colored per item. Positions are interpolated between ticks in the bridge.

const M := preload("res://scripts/models.gd")
const BOUNDS_HALF := 280.0

var _capacity := 0


func _ready() -> void:
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.use_colors = true
	mm.mesh = M.get_mesh("item")
	mm.custom_aabb = AABB(Vector3(-BOUNDS_HALF, -10, -BOUNDS_HALF),
		Vector3(BOUNDS_HALF * 2.0, 40, BOUNDS_HALF * 2.0))
	multimesh = mm
	var mat := StandardMaterial3D.new()
	mat.vertex_color_use_as_albedo = true
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_PER_VERTEX
	material_override = mat
	cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF


## Every frame: items move a little between ticks.
func refresh(battle: Battle) -> void:
	var n := battle.item_count()
	if n > _capacity:
		_capacity = maxi(maxi(n, _capacity * 2), 256)
		multimesh.instance_count = _capacity
	var buf := battle.items_buffer()
	buf.resize(_capacity * Battle.ITEM_FLOATS)
	RenderingServer.multimesh_set_buffer(multimesh.get_rid(), buf)
	multimesh.visible_instance_count = n
