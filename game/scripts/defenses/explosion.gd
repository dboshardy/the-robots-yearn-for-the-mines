class_name Explosion
## Entry point for blasts, kept so callers read `Explosion.spawn(...)`.
##
## Every blast goes through the pooled effects pipeline (`Effects`): flash,
## fireball, smoke, sparks, debris in the given colors, and a dust ring and
## shockwave on the ground. `power` 1 = a panel blown off, 3 = a turret
## destroyed. If no pipeline is in the tree yet, one is made under the
## scene root.


static func spawn(parent: Node, at: Vector3, p: float, colors: Array = [], ground_y := 0.0) -> void:
	var fx := Effects.instance
	if fx == null or not is_instance_valid(fx):
		fx = Effects.new()
		fx.name = "Effects"
		parent.get_tree().root.add_child(fx)
	fx.explode(at, p, colors, ground_y)
