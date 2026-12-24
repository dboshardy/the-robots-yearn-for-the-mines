extends Control
## Loads the tuning file (`res://data/tuning.toml`, or `--tuning=<path>`)
## into the core at start, then checks it once a second and loads it again
## when it changes. A panel at the top of the screen says "Tuning reloaded",
## or lists the file's errors until they are fixed (the previous values
## stay in force meanwhile).

const DEFAULT_PATH := "res://data/tuning.toml"
const CHECK_S := 1.0
const SHOW_OK_S := 3.0

var path := DEFAULT_PATH
var _mtime := 0
var _since := 0.0
var _errors := PackedStringArray()
var _ok_until := 0.0
var _loads := 0
## Errors of the mission file, shown under the tuning errors.
var mission_errors := PackedStringArray()
var mission_path := ""


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE


## Reads the file now. Returns false when it is missing or has errors.
func load_now() -> bool:
	if not FileAccess.file_exists(path):
		_errors = PackedStringArray(["%s: no such file; using the values in code" % path])
		queue_redraw()
		return false
	_mtime = FileAccess.get_modified_time(path)
	var text := FileAccess.get_file_as_string(path)
	_errors = Battle.load_tuning(text)
	_loads += 1
	if _errors.is_empty():
		print("Tuning loaded from %s" % path)
		# No panel for the load at start.
		if _loads > 1:
			_ok_until = Time.get_ticks_msec() / 1000.0 + SHOW_OK_S
	else:
		push_warning("Tuning file %s has errors:\n%s" % [path, "\n".join(_errors)])
	queue_redraw()
	return _errors.is_empty()


func _process(delta: float) -> void:
	_since += delta
	if _since >= CHECK_S:
		_since = 0.0
		if FileAccess.file_exists(path) and FileAccess.get_modified_time(path) != _mtime:
			load_now()
	if _ok_until > 0.0 and Time.get_ticks_msec() / 1000.0 > _ok_until:
		_ok_until = 0.0
		queue_redraw()


func _draw() -> void:
	var lines := PackedStringArray()
	var color := Color(0.6, 0.9, 0.6)
	if not _errors.is_empty():
		lines.append("Tuning file not applied (%s):" % path.get_file())
		for i in mini(_errors.size(), 8):
			lines.append(_errors[i])
		if _errors.size() > 8:
			lines.append("and %d more" % (_errors.size() - 8))
		color = Color(1.0, 0.55, 0.45)
	elif _ok_until > 0.0:
		lines.append("Tuning reloaded")
	if not mission_errors.is_empty():
		if lines.is_empty():
			color = Color(1.0, 0.55, 0.45)
		lines.append("Mission file not used (%s); map from a random seed:" % mission_path.get_file())
		for i in mini(mission_errors.size(), 8):
			lines.append(mission_errors[i])
	if lines.is_empty():
		return
	var font := get_theme_default_font()
	var w := 0.0
	for l in lines:
		w = maxf(w, font.get_string_size(l, HORIZONTAL_ALIGNMENT_LEFT, -1, 15).x)
	var box := Rect2(Vector2((size.x - w) * 0.5 - 12.0, 96.0), Vector2(w + 24.0, 12.0 + lines.size() * 20.0))
	draw_rect(box, Color(0, 0, 0, 0.8))
	for i in lines.size():
		draw_string(font, box.position + Vector2(12, 22 + i * 20), lines[i], HORIZONTAL_ALIGNMENT_LEFT, -1, 15,
			color if i == 0 else Color(0.94, 0.94, 0.94))
