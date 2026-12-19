shader_type spatial;
render_mode cull_back;

// Regolith: a few flat tone bands from noise, with the same toon lighting.
uniform sampler2D noise : filter_linear, repeat_enable;
uniform vec3 dark : source_color = vec3(0.30, 0.27, 0.25);
uniform vec3 mid : source_color = vec3(0.40, 0.36, 0.32);
uniform vec3 light_tone : source_color = vec3(0.49, 0.44, 0.39);
uniform float scale = 0.012;

varying vec3 world_pos;

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	float n = texture(noise, world_pos.xz * scale).r * 0.7 + texture(noise, world_pos.xz * scale * 4.0).r * 0.3;
	ALBEDO = n < 0.42 ? dark : (n < 0.58 ? mid : light_tone);
	ROUGHNESS = 1.0;
	SPECULAR = 0.0;
}

void light() {
	float ndl = dot(NORMAL, LIGHT);
	float band = smoothstep(-0.02, 0.02, ndl) * 0.6 + smoothstep(0.45, 0.5, ndl) * 0.4;
	DIFFUSE_LIGHT += band * ATTENUATION * LIGHT_COLOR / PI;
}
