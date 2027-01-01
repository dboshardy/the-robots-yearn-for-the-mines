// Shared model shading, stylized realistic: albedo from CUSTOM1.rgb (see
// ModelKit), metallic from CUSTOM1.a and roughness from CUSTOM0.w; subtle
// paint mottling and grime toward the ground in object space; standard
// physically based lighting. Define UNIT_INTERP before including to interpolate MultiMesh
// instances between game ticks using INSTANCE_CUSTOM. Define FX for per-object
// damage charring (`char_amount`) and barrel heat glow (`heat`). Units
// (UNIT_INTERP) also draw wounds: holes sized to the caliber that made them.

global uniform float tick_alpha;
#ifdef UNIT_INTERP
#include "res://shaders/walk.gdshaderinc"
// Hits taken per wound size (small, medium, large), 0 to 7 each.
varying flat vec3 v_wounds;
// 1 on another miner's unit.
varying flat float v_other;
#else
// 1 on another miner's structures.
uniform float other_miner : hint_range(0.0, 1.0) = 0.0;
#endif
// Paint color of the other miners (StructureLayer.OTHER).
const vec3 OTHER_PAINT = vec3(1.0, 0.26, 0.01);
varying vec3 v_albedo;
varying vec3 v_local;
varying float v_metal;
varying float v_rough;
#ifdef FX
uniform float char_amount : hint_range(0.0, 1.0) = 0.0;
uniform float heat : hint_range(0.0, 1.0) = 0.0;
varying vec3 v_world;
#endif

float cell_hash(vec3 p) {
	return fract(sin(dot(p, vec3(12.9898, 78.233, 37.719))) * 43758.5453);
}

// Smooth 3D value noise in [0, 1].
float value_noise(vec3 p) {
	vec3 i = floor(p);
	vec3 f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	float a = mix(cell_hash(i), cell_hash(i + vec3(1, 0, 0)), f.x);
	float b = mix(cell_hash(i + vec3(0, 1, 0)), cell_hash(i + vec3(1, 1, 0)), f.x);
	float c = mix(cell_hash(i + vec3(0, 0, 1)), cell_hash(i + vec3(1, 0, 1)), f.x);
	float d = mix(cell_hash(i + vec3(0, 1, 1)), cell_hash(i + vec3(1, 1, 1)), f.x);
	return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}

void vertex() {
	v_albedo = CUSTOM1.rgb;
	v_metal = CUSTOM1.a;
	v_rough = CUSTOM0.w;
	v_local = VERTEX;
#ifdef UNIT_INTERP
	float w = floor(INSTANCE_CUSTOM.z + 0.5);
	// 512 and up: another miner's (see snapshot::OTHER_MINER).
	v_other = step(512.0, w);
	w = mod(w, 512.0);
	v_wounds = vec3(mod(w, 8.0), mod(floor(w / 8.0), 8.0), floor(w / 64.0));
#endif
#ifdef FX
	v_world = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
#endif
#ifdef UNIT_INTERP
	VERTEX = walk(VERTEX, INSTANCE_CUSTOM, TIME, INSTANCE_ID);
	// Custom data: (prev x - x, prev z - z, wounds, prev heading - heading).
	float back = 1.0 - tick_alpha;
	float r = -INSTANCE_CUSTOM.w * back;
	float c = cos(r);
	float s = sin(r);
	mat3 rot = mat3(vec3(c, 0.0, -s), vec3(0.0, 1.0, 0.0), vec3(s, 0.0, c));
	VERTEX = rot * VERTEX;
	NORMAL = rot * NORMAL;
	VERTEX += transpose(mat3(MODEL_MATRIX)) * vec3(INSTANCE_CUSTOM.x, 0.0, INSTANCE_CUSTOM.y) * back;
#endif
}

#ifdef UNIT_INTERP
// One wound size: a grid of cells over the body (object space, so the holes
// stay put as the unit moves); `hits` of 7 opens about half the cells. Returns
// 1 in the hole, 0.5 on its torn rim, 0 elsewhere.
float wound(vec3 p, float cell, float radius, float hits, float seed) {
	if (hits < 0.5) {
		return 0.0;
	}
	vec3 c = floor(p / cell);
	float h = cell_hash(c + seed);
	if (h > hits / 7.0 * 0.5) {
		return 0.0;
	}
	vec3 centre = (c + 0.5 + (vec3(cell_hash(c + seed + 1.0), cell_hash(c + seed + 2.0), cell_hash(c + seed + 3.0)) - 0.5) * 0.4) * cell;
	// Torn edges: the radius wobbles with noise.
	float d = length(p - centre) / radius + (value_noise(p * 40.0) - 0.5) * 0.6;
	return d < 1.0 ? 1.0 : (d < 1.6 ? 0.5 : 0.0);
}
#endif

void fragment() {
	ALBEDO = v_albedo;
#ifdef FX
	// Char: blotches of soot in world space (two octaves of value noise), plus an
	// overall darkening, both growing with char_amount.
	float blotch = value_noise(v_world * 3.0) * 0.6 + value_noise(v_world * 9.0) * 0.4;
	float soot = step(blotch, char_amount);
	ALBEDO = mix(ALBEDO, ALBEDO * 0.45, char_amount);
	ALBEDO = mix(ALBEDO, vec3(0.06, 0.055, 0.05), soot * 0.9);
	// Heat: dull red to orange-yellow glow.
	vec3 glow = mix(vec3(0.55, 0.06, 0.0), vec3(1.0, 0.62, 0.15), heat);
	EMISSION = glow * smoothstep(0.15, 1.0, heat) * 2.5;
#endif
	// Another miner's paint: its color at the brightness of the original.
#ifdef UNIT_INTERP
	float other = v_other;
#else
	float other = other_miner;
#endif
	float light = dot(ALBEDO, vec3(0.3, 0.6, 0.1));
	ALBEDO = mix(ALBEDO, OTHER_PAINT * (0.25 + light * 1.1), other * 0.7);
	// Paint mottling, and dust and grime toward the ground.
	float m = value_noise(v_local * 2.3) * 0.6 + value_noise(v_local * 7.0) * 0.4;
	ALBEDO *= 0.88 + 0.22 * m;
	float low = 1.0 - smoothstep(0.0, 0.9, v_local.y);
	ALBEDO = mix(ALBEDO, vec3(0.30, 0.25, 0.20), low * 0.35 * (0.5 + m));
	METALLIC = v_metal;
	float rough = v_rough;
#ifdef UNIT_INTERP
	// Wounds: small arms pock the plating, autocannon rounds punch fist-sized
	// holes, shells tear the body open. Holes are near black; rims are bare,
	// bright metal.
	float hole = max(max(
		wound(v_local, 0.28, 0.05, v_wounds.x, 11.0),
		wound(v_local, 0.6, 0.14, v_wounds.y, 23.0)),
		wound(v_local, 1.2, 0.32, v_wounds.z, 37.0));
	if (hole > 0.75) {
		ALBEDO = vec3(0.03, 0.025, 0.02);
		METALLIC = 0.0;
		rough = 1.0;
	} else if (hole > 0.25) {
		ALBEDO = vec3(0.62, 0.6, 0.56);
		METALLIC = 1.0;
	}
#endif
	// Roughness above 1 marks a glowing part (see ModelKit.surface_of).
	float glow_part = max(rough - 1.0, 0.0);
#ifdef FX
	// Charred things lose their glow.
	glow_part *= 1.0 - char_amount;
#endif
	EMISSION += v_albedo * glow_part;
	ROUGHNESS = rough > 1.0 ? 0.4 : clamp(rough + (m - 0.5) * 0.2, 0.05, 1.0);
	SPECULAR = 0.5;
}
