class_name Aliens
## Names and colors of the map's enemy: the Hive or the Ascendant.

const HIVE := Color(0.9, 0.2, 0.3)
const ASCENDANT := Color(0.3, 0.75, 1.0)


static func ascendant(battle: Battle) -> bool:
	return battle != null and battle.aliens() == "ascendant"


## "Hive" or "Ascendant".
static func name_of(battle: Battle) -> String:
	return "Ascendant" if ascendant(battle) else "Hive"


## What their waves come from: "nest" or "gate".
static func nest(battle: Battle) -> String:
	return "gate" if ascendant(battle) else "nest"


## "Hive nest" or "Ascendant gate".
static func full_nest(battle: Battle) -> String:
	return "%s %s" % [name_of(battle), nest(battle)]


static func color(battle: Battle) -> Color:
	return ASCENDANT if ascendant(battle) else HIVE
