shader_type spatial;
render_mode blend_mix, cull_back, depth_draw_opaque;

// Lake surface at the water level. Ground heights come in as a texture
// (one texel per terrain cell corner), so depth is known per pixel: deeper
// water is darker and more opaque, the shore fades out with a foam line,
// and the surface ripples slowly.
uniform sampler2D heights : filter_linear, repeat_disable;
uniform float level = 0.0;
uniform float map_size = 512.0;
// 1 / texels per side.
uniform float texel = 0.004;
uniform vec3 shallow : source_color = vec3(0.24, 0.42, 0.42);
uniform vec3 deep : source_color = vec3(0.05, 0.16, 0.22);
uniform vec3 foam : source_color = vec3(0.85, 0.88, 0.86);

varying vec3 world_pos;

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

float ground_at(vec2 p) {
	vec2 uv = (p / map_size + 0.5) * (1.0 - texel) + 0.5 * texel;
	return texture(heights, uv).r;
}

void fragment() {
	vec2 p = world_pos.xz;
	float depth = level - ground_at(p);
	if (depth <= 0.0) {
		discard;
	}
	float d = smoothstep(0.0, 5.0, depth);
	vec3 col = mix(shallow, deep, d);
	// Foam where the water meets the shore, broken up as it moves.
	float wave = sin(p.x * 0.35 + TIME * 0.8) * sin(p.y * 0.31 - TIME * 0.6);
	float edge = 1.0 - smoothstep(0.0, 0.35 + 0.1 * wave, depth);
	col = mix(col, foam, edge * 0.7);
	ALBEDO = col;
	ALPHA = clamp(mix(0.45, 0.92, d) + edge * 0.3, 0.0, 1.0) * smoothstep(0.0, 0.05, depth);
	ROUGHNESS = 0.08;
	METALLIC = 0.0;
	SPECULAR = 0.6;
	// Ripples: two slow wave sets bend the normal.
	vec2 g = vec2(
		cos(p.x * 0.45 + TIME * 1.1) * 0.5 + cos((p.x + p.y) * 0.21 - TIME * 0.7) * 0.4,
		cos(p.y * 0.41 - TIME * 0.9) * 0.5 + cos((p.x - p.y) * 0.19 + TIME * 0.8) * 0.4);
	vec3 n = normalize(vec3(-g.x * 0.06, 1.0, -g.y * 0.06));
	NORMAL = normalize((VIEW_MATRIX * vec4(n, 0.0)).xyz);
}
