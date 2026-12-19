// Shared toon shading: albedo from CUSTOM1 (see ModelKit), flat (faceted) normals, two
// light bands. Define UNIT_INTERP before including to interpolate MultiMesh
// instances between game ticks using INSTANCE_CUSTOM. Define FX for per-object
// damage charring (`char_amount`) and barrel heat glow (`heat`).

global uniform float tick_alpha;
#ifdef UNIT_INTERP
#include "res://shaders/walk.gdshaderinc"
#endif
varying vec3 v_albedo;
#ifdef FX
uniform float char_amount : hint_range(0.0, 1.0) = 0.0;
uniform float heat : hint_range(0.0, 1.0) = 0.0;
varying vec3 v_world;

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
#endif

void vertex() {
	v_albedo = CUSTOM1.rgb;
#ifdef FX
	v_world = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
#endif
#ifdef UNIT_INTERP
	VERTEX = walk(VERTEX, INSTANCE_CUSTOM, TIME, INSTANCE_ID);
	// Custom data: (prev x - x, prev z - z, HP fraction, prev heading - heading).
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
	// Faceted look: normal of the triangle, facing the camera.
	vec3 n = normalize(cross(dFdx(VERTEX), dFdy(VERTEX)));
	NORMAL = dot(n, -VERTEX) < 0.0 ? -n : n;
	ROUGHNESS = 1.0;
	SPECULAR = 0.0;
}

void light() {
	float ndl = dot(NORMAL, LIGHT);
	float band = smoothstep(-0.02, 0.02, ndl) * 0.6 + smoothstep(0.45, 0.5, ndl) * 0.4;
	DIFFUSE_LIGHT += band * ATTENUATION * LIGHT_COLOR / PI * 1.8;
}
