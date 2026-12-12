# Cross-platform build helper (compatible with GNU make on macOS/Linux and nmake on Windows).
#
# Pre-bake all Dragon Age: Origins SpeedTree meshes (.ptree) and wind tables (.pwnd)
# into <GAME>/paragon/speedtree:
#   make speedtree
#   make speedtree GAME=/path/to/dao
#   nmake speedtree GAME="C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"

GAME =
CARGO = cargo

speedtree:
	$(CARGO) run --release -p paragon-engine --bin bake_speedtree -- $(GAME)
