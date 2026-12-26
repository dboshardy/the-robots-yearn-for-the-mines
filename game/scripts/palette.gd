class_name Palette
extends RefCounted
## Shared colors. Friendly machines use gunmetal and olive plate with hazard
## stripes and one faction accent; the Hive uses chitin tones that never
## appear on friendly objects. See the design doc, "Visual language".

const GUNMETAL := Color(0.34, 0.37, 0.39)
const GUNMETAL_DARK := Color(0.20, 0.21, 0.23)
const OLIVE := Color(0.43, 0.46, 0.31)
const OLIVE_DARK := Color(0.30, 0.33, 0.22)
const CONCRETE := Color(0.55, 0.54, 0.50)
const HAZARD := Color(0.95, 0.76, 0.16)
const ACCENT := Color(0.18, 0.66, 0.76)  # faction color
const GLASS := Color(0.12, 0.30, 0.36)
const SUIT := Color(0.94, 0.50, 0.16)
const HELMET := Color(0.90, 0.90, 0.86)
const LAMP := Color(1.0, 0.92, 0.60)

const ORE := Color(0.74, 0.45, 0.22)
const CRYSTAL := Color(0.62, 0.42, 0.92)
const AMMO := Color(0.96, 0.66, 0.18)
const ROCK := Color(0.42, 0.39, 0.36)

const HIVE_CHITIN := Color(0.33, 0.15, 0.28)
const HIVE_DARK := Color(0.18, 0.08, 0.15)
const HIVE_GLOW := Color(0.88, 0.36, 0.52)
# Ascendant: smooth pale shells, dark joints, cyan light. Symmetric, no
# exposed machinery.
const ASC_SHELL := Color(0.78, 0.8, 0.86)
const ASC_DARK := Color(0.28, 0.3, 0.38)
const ASC_GLOW := Color(0.35, 0.85, 1.0)
