# Loot grades

Makes `core/presentation/src/loot_grade_tables.rs`, the tables the item details use to color rolled loot
modifiers by how good they are.

Set `AC_ROOT` to the folder holding `ACE-master`, `dereth` and `AC1999` (the tools also look for it above
themselves), then run, with `python3 -I`:

1. `gen_bases.py`: each random-loot item's own values by weenie id, per era, into `data/bases.json`. Reads the
   ACE world databases that Empyrean caches in `~/Library/Caches/Empyrean/world-database`.
2. `analyze_abs.py`, `analyze_2005.py`, `launch.py`: what the End of Retail, February 2005 and Launch loot
   generators roll for every modifier, pooled over their loot tiers, and where each grade starts, into
   `data/grade-map-*.json`. `mutsim.py` reads the mutation scripts.
3. `gen_tables.py`: the Rust tables.

The grades: the top 40% of rolls is Fine, 15% Superior, 5% Epic and 1% Legendary, every loot tier counting
equally. The best possible value is Legendary when it is already 5% or rarer.
