class_name DebugOverlay
extends PanelContainer
## F3 overlay: frame rate, tick time per stage, threads, unit counts.

var battle: Battle
## The overlay sits below the HUD's top left text.
var hud: Hud
var _label := Label.new()


func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0, 0, 0, 0.6)
	sb.set_content_margin_all(8)
	add_theme_stylebox_override("panel", sb)
	_label.add_theme_font_size_override("font_size", 14)
	_label.add_theme_constant_override("line_spacing", 2)
	add_child(_label)


func _process(_delta: float) -> void:
	if not visible or battle == null:
		return
	position = Vector2(12, hud.top_end + 10.0)
	var s := battle.stats()
	if s.is_empty():
		_label.text = "Waiting for first tick"
		return
	_label.text = "\n".join([
		"FPS %d   frame %.1f ms" % [Engine.get_frames_per_second(), 1000.0 / maxf(1.0, Engine.get_frames_per_second())],
		"Tick %d   speed %dx" % [s.tick, s.speed],
		"Tick %.2f ms  (grid %.2f, steer %.2f, move %.2f, combat %.2f)" % [s.tick_ms, s.grid_ms, s.steer_ms, s.integrate_ms, s.combat_ms],
		"Snapshot %.2f ms   budget 50 ms" % s.snapshot_ms,
		"Worker threads %d" % s.threads,
		"Units: colony %d   hive %d   structures %d" % [s.colony_units, s.hive_units, s.structures],
		"Seed %d   spawning %s   next wave %d s" % [battle.seed(), "on" if s.spawning else "off", ceili(s.next_wave_s)],
		"Ore %d   crystals %d   items on belts %d   debug %s" % [int(s.ore), int(s.crystals), s.items, "on" if s.debug else "off"],
		"` console   F3 overlay   F8 debug mode   F9 wave of 2,000   P production",
		"B build menu, X demolish, Tab auto/manual   Click a structure: its orders are on the command card",
		"Drag/click select, double-click kind, Shift add   Right-click move   H hold  T patrol  G guard  R retreat",
		"Ctrl+number: control group   number: select it (twice: go there)",
	])
