// Inverted-hull outline. Extrudes along the smooth normal stored in CUSTOM0
// (see ModelKit), so hard-edged parts get a closed outline. Width grows with
// distance so it stays readable when zoomed out.

global uniform float tick_alpha;
#ifdef UNIT_INTERP
#include "res://shaders/walk.gdshaderinc"
#endif
uniform vec4 outline_color : source_color = vec4(0.06, 0.05, 0.06, 1.0);
uniform float width = 0.06;

void vertex() {
	vec3 n = CUSTOM0.xyz;
#ifdef UNIT_INTERP
	VERTEX = walk(VERTEX, INSTANCE_CUSTOM, TIME, INSTANCE_ID);
	float back = 1.0 - tick_alpha;
	float r = -INSTANCE_CUSTOM.w * back;
	float c = cos(r);
	float s = sin(r);
	mat3 rot = mat3(vec3(c, 0.0, -s), vec3(0.0, 1.0, 0.0), vec3(s, 0.0, c));
	VERTEX = rot * VERTEX;
	n = rot * n;
	VERTEX += transpose(mat3(MODEL_MATRIX)) * vec3(INSTANCE_CUSTOM.x, 0.0, INSTANCE_CUSTOM.y) * back;
#endif
	float d = -(MODELVIEW_MATRIX * vec4(VERTEX, 1.0)).z;
	VERTEX += n * width * clamp(d / 40.0, 0.75, 5.0);
}

void fragment() {
	ALBEDO = outline_color.rgb;
}
