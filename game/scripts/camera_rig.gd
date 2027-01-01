class_name CameraRig
extends Node3D
## RTS camera: free 3D orbit around a point on the ground.
##
## Pan: arrow keys, screen-edge, or middle-drag. Zoom: mouse wheel (the camera
## tilts down as it zooms out). Rotate and tilt: Ctrl + middle-drag, or
## [ and ]. Home resets.

@export var min_distance := 18.0
@export var max_distance := 560.0
@export var pan_speed := 0.9  # screen-heights per second at any zoom
@export var edge_margin := 8
@export var map_half := 256.0

var yaw := deg_to_rad(-30.0)
var pitch := deg_to_rad(52.0)
var distance := 90.0
var target_distance := 90.0
var _dragging := false
var _rotating := false

@onready var camera: Camera3D = $Camera3D


func _ready() -> void:
	_apply()


## Ground height at (x, z); the orbit point rides on the ground so hills
## do not swallow the camera. Unset: stays at y = 0.
var ground_height: Callable

## Where Home returns to (the Core once landed).
var home := Vector3.ZERO


func reset_view() -> void:
	position = home
	yaw = deg_to_rad(-30.0)
	target_distance = 90.0


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		match mb.button_index:
			MOUSE_BUTTON_WHEEL_UP:
				if mb.pressed:
					target_distance = maxf(min_distance, target_distance / 1.15)
			MOUSE_BUTTON_WHEEL_DOWN:
				if mb.pressed:
					target_distance = minf(max_distance, target_distance * 1.15)
			MOUSE_BUTTON_MIDDLE:
				_rotating = mb.pressed and mb.ctrl_pressed
				_dragging = mb.pressed and not mb.ctrl_pressed
	elif event is InputEventMouseMotion:
		var mm := event as InputEventMouseMotion
		if _rotating:
			yaw -= mm.relative.x * 0.006
			pitch = clampf(pitch + mm.relative.y * 0.004, deg_to_rad(25.0), deg_to_rad(85.0))
		elif _dragging:
			var per_px := _ground_per_pixel()
			_pan(Vector2(-mm.relative.x, -mm.relative.y) * per_px)
	elif event is InputEventKey and event.pressed and event.keycode == KEY_HOME:
		reset_view()


func _process(delta: float) -> void:
	var v := Vector2.ZERO
	if Input.is_key_pressed(KEY_LEFT):
		v.x -= 1
	if Input.is_key_pressed(KEY_RIGHT):
		v.x += 1
	if Input.is_key_pressed(KEY_UP):
		v.y -= 1
	if Input.is_key_pressed(KEY_DOWN):
		v.y += 1
	if Input.is_key_pressed(KEY_BRACKETLEFT):
		yaw += 1.6 * delta
	if Input.is_key_pressed(KEY_BRACKETRIGHT):
		yaw -= 1.6 * delta
	var vp := get_viewport()
	if vp and DisplayServer.window_is_focused() and not _dragging and not _rotating:
		var m := vp.get_mouse_position()
		var size := vp.get_visible_rect().size
		if m.x >= 0 and m.y >= 0 and m.x <= size.x and m.y <= size.y:
			if m.x < edge_margin:
				v.x -= 1
			elif m.x > size.x - edge_margin:
				v.x += 1
			if m.y < edge_margin:
				v.y -= 1
			elif m.y > size.y - edge_margin:
				v.y += 1
	if v != Vector2.ZERO:
		var h := _ground_per_pixel() * get_viewport().get_visible_rect().size.y
		_pan(v.normalized() * h * pan_speed * delta)
	distance = lerpf(distance, target_distance, 1.0 - exp(-12.0 * delta))
	if ground_height.is_valid():
		# Average a few points so small bumps do not shake the view.
		var r := clampf(distance * 0.15, 4.0, 40.0)
		var h := 0.0
		for o in [Vector2.ZERO, Vector2(r, 0), Vector2(-r, 0), Vector2(0, r), Vector2(0, -r)]:
			h += float(ground_height.call(position.x + o.x, position.z + o.y))
		position.y = lerpf(position.y, h / 5.0, 1.0 - exp(-6.0 * delta))
	_apply()


## Ground meters per screen pixel at the orbit point.
func _ground_per_pixel() -> float:
	var h := float(get_viewport().get_visible_rect().size.y)
	return 2.0 * distance * tan(deg_to_rad(camera.fov) * 0.5) / maxf(h, 1.0)


## Pans by a screen-aligned offset in meters (x right, y down).
func _pan(d: Vector2) -> void:
	var right := Vector3(cos(yaw), 0, -sin(yaw))
	var down := Vector3(sin(yaw), 0, cos(yaw))
	position += right * d.x + down * d.y
	position.x = clampf(position.x, -map_half, map_half)
	position.z = clampf(position.z, -map_half, map_half)


func _apply() -> void:
	# Zoomed out looks further down; zoomed in looks more across.
	var t := inverse_lerp(min_distance, 560.0, minf(distance, 560.0))
	var p := clampf(pitch + t * deg_to_rad(12.0), deg_to_rad(25.0), deg_to_rad(85.0))
	var dir := Vector3(sin(yaw) * cos(p), sin(p), cos(yaw) * cos(p))
	camera.position = dir * distance
	camera.look_at(global_position, Vector3.UP)
