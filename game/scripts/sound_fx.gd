class_name SoundFx
extends Node3D
## Weapon, fire and explosion sounds, played in 3D from a small pool of
## players. The sounds are made by tools/make_sounds.py.
##
## Each sound has a shortest gap between plays, so a battery of machine guns
## or a swarm going up reads as one steady sound instead of hundreds.

const POOL := 32
## Sound name to [volume dB, shortest gap s, pitch spread].
const SOUNDS := {
	"rifle": [-10.0, 0.08, 0.12],
	"machine_gun": [-8.0, 0.06, 0.1],
	"gatling": [-6.0, 0.12, 0.05],
	"autocannon": [-4.0, 0.09, 0.08],
	"mortar": [-4.0, 0.15, 0.1],
	"cannon": [-2.0, 0.15, 0.08],
	"flame": [-6.0, 0.22, 0.1],
	"burn": [-14.0, 0.35, 0.2],
	"laser": [-8.0, 0.1, 0.1],
	"energy": [-4.0, 0.2, 0.1],
	"arc": [-8.0, 0.12, 0.15],
	"explosion_small": [-3.0, 0.07, 0.15],
	"explosion_large": [0.0, 0.25, 0.1],
}

var _streams := {}
var _next := {}
var _players: Array[AudioStreamPlayer3D] = []
var _head := 0


func _ready() -> void:
	for n: String in SOUNDS:
		_streams[n] = load("res://sounds/%s.wav" % n)
		_next[n] = 0.0
	for k in POOL:
		var p := AudioStreamPlayer3D.new()
		p.attenuation_model = AudioStreamPlayer3D.ATTENUATION_INVERSE_DISTANCE
		# The camera sits 20 to 80 m above the ground.
		p.unit_size = 30.0
		p.max_distance = 220.0
		p.max_polyphony = 1
		add_child(p)
		_players.append(p)


## Plays a sound at a spot, unless the same sound played too recently.
func play(sound: String, at: Vector3, volume := 0.0) -> void:
	var now := Time.get_ticks_msec() / 1000.0
	if now < _next[sound]:
		return
	var s: Array = SOUNDS[sound]
	_next[sound] = now + float(s[1])
	# Take a free player, or the one that started longest ago.
	var p := _players[_head]
	for k in POOL:
		var q := _players[(_head + k) % POOL]
		if not q.playing:
			p = q
			break
	_head = (_players.find(p) + 1) % POOL
	p.stream = _streams[sound]
	p.volume_db = float(s[0]) + volume
	p.pitch_scale = 1.0 + randf_range(-1.0, 1.0) * float(s[2])
	p.global_position = at
	p.play()
