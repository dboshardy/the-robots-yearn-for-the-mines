shader_type spatial;
render_mode cull_back;

// Battle terrain, stylized realistic: regolith with continuous color
// variation, fine grit and small bumps; rock (COLOR.r, blended at the cliff
// edge, plus steep slopes) with height strata and darker cracks. Standard
// physically based lighting.
uniform sampler2D noise : filter_linear_mipmap, repeat_enable;
uniform vec3 dark : source_color = vec3(0.30, 0.265, 0.235);
uniform vec3 mid : source_color = vec3(0.42, 0.37, 0.32);
uniform vec3 light_tone : source_color = vec3(0.53, 0.47, 0.40);
uniform vec3 rock_dark : source_color = vec3(0.22, 0.21, 0.21);
uniform vec3 rock_light : source_color = vec3(0.40, 0.38, 0.36);
uniform float scale = 0.012;
uniform float bump = 0.3;
// Fog of war: one texel per fog cell holding 0 unexplored, 1 explored,
// 2 visible (raw bytes, so the red channel reads 0, 1/255, 2/255).
uniform sampler2D fog_tex : filter_linear, repeat_disable;
uniform float fog_on = 0.0;
uniform float fog_size = 512.0;

varying vec3 world_pos;
varying vec3 world_n;
varying float rock;

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_n = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
	rock = COLOR.r;
}

float n2(vec2 p) {
	return texture(noise, p).r;
}

// Layered noise in [0, 1]: broad patches, medium mottling, fine grit.
float ground_noise(vec2 p) {
	return n2(p * scale) * 0.55 + n2(p * scale * 4.3) * 0.3 + n2(p * scale * 17.0) * 0.15;
}

void fragment() {
	vec2 p = world_pos.xz;
	float g = ground_noise(p);
	vec3 ground = mix(dark, mid, smoothstep(0.25, 0.5, g));
	ground = mix(ground, light_tone, smoothstep(0.5, 0.75, g));
	// Fine grit and small dark pebbles.
	float grit = n2(p * 0.9);
	ground *= 0.9 + 0.2 * grit;
	ground = mix(ground, ground * 0.6, smoothstep(0.78, 0.85, n2(p * 0.35 + 7.0)));

	// Rock: strata by height, broken up by noise; cracks darker.
	float strata = sin(world_pos.y * 2.2 + n2(p * 0.05) * 6.0) * 0.5 + 0.5;
	float rn = n2(p * 0.08 + world_pos.y * 0.03);
	vec3 stone = mix(rock_dark, rock_light, clamp(strata * 0.55 + rn * 0.6 - 0.1, 0.0, 1.0));
	float crack = smoothstep(0.62, 0.7, n2(p * 0.22 + vec2(world_pos.y * 0.2)));
	stone *= 1.0 - crack * 0.35;

	float slope = 1.0 - clamp(world_n.y, 0.0, 1.0);
	// Relief cues: valleys darker, high ground paler, hillsides a shade
	// darker than level ground, so hills read from far away.
	ground *= mix(0.8, 1.12, smoothstep(-35.0, 25.0, world_pos.y));
	ground *= 1.0 - smoothstep(0.01, 0.2, slope) * 0.22;
	float r = clamp(smoothstep(0.35, 0.75, rock) + smoothstep(0.35, 0.6, slope), 0.0, 1.0);
	// Dust settles on flat rock tops.
	stone = mix(stone, ground * 0.9, smoothstep(0.85, 0.98, world_n.y) * 0.5);
	ALBEDO = mix(ground, stone, r);

	// Bump from the noise gradient, stronger on rock.
	float e = 0.6;
	float h0 = ground_noise(p) + r * n2(p * 0.07) * 1.2;
	float hx = ground_noise(p + vec2(e, 0.0)) + r * n2((p + vec2(e, 0.0)) * 0.07) * 1.2;
	float hz = ground_noise(p + vec2(0.0, e)) + r * n2((p + vec2(0.0, e)) * 0.07) * 1.2;
	vec3 wn = normalize(world_n - vec3(hx - h0, 0.0, hz - h0) * bump / e);
	NORMAL = normalize((VIEW_MATRIX * vec4(wn, 0.0)).xyz);

	if (fog_on > 0.5) {
		vec2 uv = world_pos.xz / fog_size + 0.5;
		bool inside = all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)));
		// Five taps a cell apart soften the cell edges.
		float t = 1.0 / float(textureSize(fog_tex, 0).x);
		float raw = texture(fog_tex, uv).r * 2.0 + texture(fog_tex, uv + vec2(t, 0.0)).r
			+ texture(fog_tex, uv - vec2(t, 0.0)).r + texture(fog_tex, uv + vec2(0.0, t)).r
			+ texture(fog_tex, uv - vec2(0.0, t)).r;
		float f = inside ? clamp(raw / 6.0 * 127.5, 0.0, 1.0) : 0.0;
		// Unexplored 15%, explored 50%, visible full brightness.
		ALBEDO *= f < 0.5 ? mix(0.15, 0.5, f * 2.0) : mix(0.5, 1.0, f * 2.0 - 1.0);
	}
	ROUGHNESS = mix(0.95, 0.8, r);
	SPECULAR = 0.35;
}
