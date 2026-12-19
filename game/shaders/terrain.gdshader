shader_type spatial;
render_mode cull_back;

// Battle terrain: regolith in flat tone bands from noise, rock (COLOR.r = 1)
// in darker bands by height. The mesh carries one normal per face; lighting
// is the same two-band toon light as the models.
uniform sampler2D noise : filter_linear, repeat_enable;
uniform vec3 dark : source_color = vec3(0.25, 0.225, 0.21);
uniform vec3 mid : source_color = vec3(0.32, 0.29, 0.26);
uniform vec3 light_tone : source_color = vec3(0.38, 0.345, 0.31);
uniform vec3 rock_dark : source_color = vec3(0.17, 0.165, 0.175);
uniform vec3 rock_light : source_color = vec3(0.26, 0.25, 0.255);
uniform float scale = 0.012;

varying vec3 world_pos;
varying float rock;

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	rock = COLOR.r;
}

void fragment() {
	float n = texture(noise, world_pos.xz * scale).r * 0.7 + texture(noise, world_pos.xz * scale * 4.0).r * 0.3;
	vec3 ground = n < 0.42 ? dark : (n < 0.58 ? mid : light_tone);
	vec3 stone = (n + world_pos.y * 0.08) < 0.6 ? rock_dark : rock_light;
	ALBEDO = rock > 0.5 ? stone : ground;
	ROUGHNESS = 1.0;
	SPECULAR = 0.0;
}

void light() {
	float ndl = dot(NORMAL, LIGHT);
	float band = smoothstep(-0.02, 0.02, ndl) * 0.6 + smoothstep(0.45, 0.5, ndl) * 0.4;
	DIFFUSE_LIGHT += band * ATTENUATION * LIGHT_COLOR / PI;
}
