extends Node
## Pictures for the command card and selection panel. Structure and unit
## icons are the game's own models, rendered once at startup in an
## off-screen viewport. Commands without a model get a drawn glyph
## (`draw_glyph`).

const M := preload("res://scripts/models.gd")
const K := preload("res://scripts/model_kit.gd")

const SIZE := 128
const MODELS := [
	"core", "wall", "machine_gun", "autocannon", "mortar", "conveyor", "hub", "depot",
	"drill_small", "drill_large", "crystal_drill", "munitions_plant",
	"factory_small", "factory_medium", "factory_large", "seismic_sensor", "trench", "mine_field",
	"reactor", "solar_array", "wind_turbine_full",
	"laser_field", "arc_field", "lancer", "arc_projector", "heavy_cannon", "gatling", "flamethrower",
	"autocannon_double",
	"walker", "crew", "builder_bot", "scout", "anti_swarm", "heavy_walker", "drone",
	"breacher", "warrior", "tunneler", "strider", "colossus",
]

## Model name -> Texture2D, filled as the renders finish.
static var cache := {}

var _vp: SubViewport
var _mi: MeshInstance3D
var _cam: Camera3D


func _ready() -> void:
	_vp = SubViewport.new()
	_vp.size = Vector2i(SIZE, SIZE)
	_vp.transparent_bg = true
	_vp.own_world_3d = true
	_vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	add_child(_vp)
	var env := WorldEnvironment.new()
	env.environment = Environment.new()
	env.environment.background_mode = Environment.BG_CLEAR_COLOR
	env.environment.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	env.environment.ambient_light_color = Color(0.75, 0.75, 0.8)
	_vp.add_child(env)
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-55, -35, 0)
	_vp.add_child(sun)
	_cam = Camera3D.new()
	_cam.projection = Camera3D.PROJECTION_ORTHOGONAL
	_vp.add_child(_cam)
	_mi = MeshInstance3D.new()
	_mi.material_override = K.toon_material()
	_vp.add_child(_mi)
	_render_all()


func _render_all() -> void:
	for name in MODELS:
		if cache.has(name):
			continue
		var mesh := M.get_mesh(name)
		_mi.mesh = mesh
		var box := mesh.get_aabb()
		var c := box.get_center()
		var r := maxf(box.size.length() * 0.5, 0.5)
		_cam.size = r * 2.05
		_cam.position = c + Vector3(0.75, 0.62, 1.0).normalized() * r * 4.0
		_cam.look_at(c)
		await RenderingServer.frame_post_draw
		await RenderingServer.frame_post_draw
		var img := _vp.get_texture().get_image()
		cache[name] = ImageTexture.create_from_image(img)
	_vp.render_target_update_mode = SubViewport.UPDATE_DISABLED


## The picture for a command card action or a model name, or null.
static func for_action(action: String) -> Texture2D:
	var name := action
	if action.begins_with("build:"):
		name = action.substr(6)
	elif action.begins_with("unit:"):
		name = action.substr(5)
	if name == "wind_turbine":
		name = "wind_turbine_full"
	elif action == "menu_b":
		name = "machine_gun"
	elif action == "menu_v":
		name = "drill_large"
	elif action == "up:tier":
		name = "gatling"
	return cache.get(name)


## Draws a simple glyph for a command with no model into `r`.
static func draw_glyph(ci: CanvasItem, action: String, r: Rect2, col: Color) -> void:
	var c := r.get_center()
	var s := r.size.x * 0.32
	var w := maxf(2.0, r.size.x * 0.06)
	var key := action.split(":")[0]
	match key:
		"move":
			ci.draw_line(c + Vector2(-s, s), c + Vector2(s, -s), col, w)
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(s, -s), c + Vector2(s * 0.1, -s), c + Vector2(s, -s * 0.1)]), col)
		"hold":
			ci.draw_rect(Rect2(c - Vector2(s, s) * 0.8, Vector2(s, s) * 1.6), col, false, w)
			ci.draw_line(c + Vector2(-s * 0.8, s * 0.8), c + Vector2(s * 0.8, s * 0.8), col, w * 2.0)
		"patrol":
			ci.draw_line(c + Vector2(-s, -s * 0.4), c + Vector2(s, -s * 0.4), col, w)
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(s, -s * 0.4), c + Vector2(s * 0.5, -s * 0.8), c + Vector2(s * 0.5, 0)]), col)
			ci.draw_line(c + Vector2(s, s * 0.4), c + Vector2(-s, s * 0.4), col, w)
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(-s, s * 0.4), c + Vector2(-s * 0.5, 0), c + Vector2(-s * 0.5, s * 0.8)]), col)
		"guard", "free":
			var p := PackedVector2Array([c + Vector2(0, -s), c + Vector2(s * 0.85, -s * 0.6), c + Vector2(s * 0.7, s * 0.4),
				c + Vector2(0, s), c + Vector2(-s * 0.7, s * 0.4), c + Vector2(-s * 0.85, -s * 0.6), c + Vector2(0, -s)])
			ci.draw_polyline(p, col, w)
		"retreat":
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(0, -s), c + Vector2(s, -s * 0.1), c + Vector2(-s, -s * 0.1)]), col)
			ci.draw_rect(Rect2(c + Vector2(-s * 0.7, -s * 0.1), Vector2(s * 1.4, s * 1.1)), col, false, w)
		"holdfire", "cancel", "cancelup", "cancelres", "demolish", "menu_close":
			ci.draw_line(c + Vector2(-s, -s), c + Vector2(s, s), col, w * 1.4)
			ci.draw_line(c + Vector2(-s, s), c + Vector2(s, -s), col, w * 1.4)
		"field":
			ci.draw_arc(c + Vector2(0, s * 0.6), s * 1.3, -PI * 0.8, -PI * 0.2, 16, col, w)
			ci.draw_line(c + Vector2(0, s * 0.6), c + Vector2(0, s * 0.6) + Vector2.from_angle(-PI * 0.8) * s * 1.3, col, w * 0.6)
			ci.draw_line(c + Vector2(0, s * 0.6), c + Vector2(0, s * 0.6) + Vector2.from_angle(-PI * 0.2) * s * 1.3, col, w * 0.6)
		"cover", "focus", "spot", "barrage":
			ci.draw_arc(c, s * 0.8, 0, TAU, 24, col, w)
			ci.draw_line(c + Vector2(-s, 0), c + Vector2(s, 0), col, w * 0.7)
			ci.draw_line(c + Vector2(0, -s), c + Vector2(0, s), col, w * 0.7)
			if key == "barrage":
				for k in 3:
					ci.draw_circle(c + Vector2(-s * 0.5 + k * s * 0.5, -s * 1.1), w, col)
		"bp_copy":
			# A dashed selection box over two small blocks.
			var q := Rect2(c - Vector2(s, s), Vector2(s, s) * 2.0)
			for k in 4:
				var t0 := float(k) / 4.0
				var t1 := t0 + 0.14
				for e in [[q.position, Vector2(q.end.x, q.position.y)], [Vector2(q.end.x, q.position.y), q.end],
						[q.end, Vector2(q.position.x, q.end.y)], [Vector2(q.position.x, q.end.y), q.position]]:
					ci.draw_line(e[0].lerp(e[1], t0), e[0].lerp(e[1], t1), col, w)
			ci.draw_rect(Rect2(c + Vector2(-s * 0.6, -s * 0.2), Vector2(s * 0.5, s * 0.5)), col)
			ci.draw_rect(Rect2(c + Vector2(s * 0.1, -s * 0.2), Vector2(s * 0.5, s * 0.5)), col)
		"bp_stamp":
			# A stamp coming down on a box outline.
			ci.draw_rect(Rect2(c + Vector2(-s, s * 0.2), Vector2(s * 2.0, s * 0.8)), col, false, w)
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(-s * 0.45, -s * 0.2), c + Vector2(s * 0.45, -s * 0.2), c + Vector2(0, s * 0.35)]), col)
			ci.draw_line(c + Vector2(0, -s), c + Vector2(0, -s * 0.2), col, w * 1.4)
		"flare":
			ci.draw_circle(c, s * 0.35, col)
			for k in 8:
				var d := Vector2.from_angle(k * TAU / 8.0)
				ci.draw_line(c + d * s * 0.55, c + d * s, col, w * 0.7)
		"ability":
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(s * 0.2, -s), c + Vector2(-s * 0.5, s * 0.1), c + Vector2(0, s * 0.1),
				c + Vector2(-s * 0.2, s), c + Vector2(s * 0.5, -s * 0.1), c + Vector2(0, -s * 0.1)]), col)
		"up":
			for k in 2:
				var y := c.y + s * 0.4 - k * s * 0.7
				ci.draw_polyline(PackedVector2Array([Vector2(c.x - s * 0.8, y + s * 0.4), Vector2(c.x, y - s * 0.4), Vector2(c.x + s * 0.8, y + s * 0.4)]), col, w)
		"res":
			ci.draw_polyline(PackedVector2Array([c + Vector2(-s * 0.25, -s), c + Vector2(-s * 0.25, -s * 0.2), c + Vector2(-s * 0.8, s * 0.8),
				c + Vector2(s * 0.8, s * 0.8), c + Vector2(s * 0.25, -s * 0.2), c + Vector2(s * 0.25, -s)]), col, w)
		"filter", "priority":
			ci.draw_colored_polygon(PackedVector2Array([c + Vector2(-s, -s * 0.7), c + Vector2(s, -s * 0.7), c + Vector2(s * 0.2, s * 0.2),
				c + Vector2(s * 0.2, s), c + Vector2(-s * 0.2, s), c + Vector2(-s * 0.2, s * 0.2)]), col)
		"ore", "crates":
			ci.draw_rect(Rect2(c - Vector2(s, s * 0.6), Vector2(s * 2.0, s * 1.4)), col, false, w)
			ci.draw_line(c + Vector2(-s, -s * 0.1), c + Vector2(s, -s * 0.1), col, w * 0.7)
		"wait":
			ci.draw_arc(c, s * 0.85, 0, TAU, 24, col, w)
			ci.draw_line(c, c + Vector2(0, -s * 0.6), col, w)
			ci.draw_line(c, c + Vector2(s * 0.45, 0), col, w)
		_:
			ci.draw_circle(c, s * 0.3, col)


## Draws the picture of a resource (ore, crystal, ammo or power) into `r`,
## in the colors the items have on conveyors.
static func draw_resource(ci: CanvasItem, key: String, r: Rect2) -> void:
	var at := func(x: float, y: float) -> Vector2: return r.position + Vector2(x, y) * r.size
	match key:
		"ore":
			# A rock with a lit top face.
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.05, 0.62), at.call(0.22, 0.25), at.call(0.55, 0.1),
				at.call(0.88, 0.3), at.call(0.97, 0.68), at.call(0.7, 0.92), at.call(0.25, 0.9)]), Palette.ORE)
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.22, 0.25), at.call(0.55, 0.1), at.call(0.88, 0.3),
				at.call(0.5, 0.48)]), Palette.ORE.lightened(0.4))
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.5, 0.48), at.call(0.88, 0.3), at.call(0.97, 0.68),
				at.call(0.7, 0.92)]), Palette.ORE.darkened(0.3))
		"crystal":
			# A tall cut stone, one side lit.
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.5, 0.0), at.call(0.82, 0.32), at.call(0.5, 1.0), at.call(0.18, 0.32)]),
				Palette.CRYSTAL)
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.5, 0.0), at.call(0.5, 1.0), at.call(0.18, 0.32)]),
				Palette.CRYSTAL.lightened(0.4))
		"ammo":
			# Three rounds side by side.
			for k in 3:
				var x := 0.08 + k * 0.31
				ci.draw_colored_polygon(PackedVector2Array([at.call(x, 0.36), at.call(x + 0.03, 0.18), at.call(x + 0.11, 0.05),
					at.call(x + 0.19, 0.18), at.call(x + 0.22, 0.36)]), Palette.AMMO.lightened(0.45))
				ci.draw_rect(Rect2(at.call(x, 0.4), Vector2(0.22, 0.55) * r.size), Palette.AMMO)
		"power":
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.62, 0.0), at.call(0.15, 0.58), at.call(0.46, 0.58)]), Palette.ASC_GLOW)
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.38, 1.0), at.call(0.85, 0.42), at.call(0.54, 0.42)]), Palette.ASC_GLOW)
			ci.draw_colored_polygon(PackedVector2Array([at.call(0.46, 0.58), at.call(0.15, 0.58), at.call(0.54, 0.42), at.call(0.85, 0.42)]), Palette.ASC_GLOW)
