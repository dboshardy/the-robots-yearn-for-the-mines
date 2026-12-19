// Walk cycle for MultiMesh units, in model space. Vertices below
// `leg_height` swing forward and back; everything above bobs. Speed comes
// from INSTANCE_CUSTOM.xy (movement over the last tick), so units standing
// still do not animate. Set leg_height to 0 to turn it off.

uniform float leg_height = 0.0;
uniform float stride = 0.3;
uniform float step_rate = 8.0;
uniform float top_speed = 3.0;
uniform float bob = 0.05;

vec3 walk(vec3 v, vec4 custom, float time, int id) {
	if (leg_height <= 0.0) {
		return v;
	}
	// Custom xy is (previous - current) position over one 20 Hz tick.
	float k = clamp(length(custom.xy) * 20.0 / top_speed, 0.0, 1.0);
	if (k < 0.02) {
		return v;
	}
	float ph = time * step_rate * (0.6 + 0.4 * k) + float(id) * 1.618;
	// Left and right alternate; legs near the middle of the body take the
	// opposite beat from front and back ones (a tripod gait for six legs).
	float side = (v.x >= 0.0 ? 0.0 : 3.14159) + (abs(v.z) < 0.15 ? 3.14159 : 0.0);
	float leg = clamp(1.0 - v.y / leg_height, 0.0, 1.0);
	v.z += sin(ph + side) * stride * k * leg;
	v.y += max(0.0, sin(ph + side)) * stride * 0.4 * k * leg;
	v.y += (1.0 - leg) * abs(cos(ph)) * bob * k;
	return v;
}
