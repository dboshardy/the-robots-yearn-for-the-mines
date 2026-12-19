// Shared toon shading: albedo from CUSTOM1 (see ModelKit), flat (faceted) normals, two
// light bands. Define UNIT_INTERP before including to interpolate MultiMesh
// instances between game ticks using INSTANCE_CUSTOM.

global uniform float tick_alpha;
varying vec3 v_albedo;

void vertex() {
	v_albedo = CUSTOM1.rgb;
#ifdef UNIT_INTERP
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
	// Faceted look: normal of the triangle, facing the camera.
	vec3 n = normalize(cross(dFdx(VERTEX), dFdy(VERTEX)));
	NORMAL = dot(n, -VERTEX) < 0.0 ? -n : n;
	ROUGHNESS = 1.0;
	SPECULAR = 0.0;
}

void light() {
	float ndl = dot(NORMAL, LIGHT);
	float band = smoothstep(-0.02, 0.02, ndl) * 0.6 + smoothstep(0.45, 0.5, ndl) * 0.4;
	DIFFUSE_LIGHT += band * ATTENUATION * LIGHT_COLOR / PI;
}
