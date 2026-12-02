# A recorded night of Keep Hunting While I Am Away

The report tests (`src/tests/report.rs`) read these as a settings folder's `automation` logs:
`Ethangar.log` holds a short run the player stopped and then a run of 7 hours 52 minutes with a
death, stuck spells, loot and two vendor trips, stopped at its 8 hour limit and logged out;
`Ethangar.last-stop.txt` is its crash record; `Mira.log` is a shop on another character the same
night. The lines are in the engine's log format, in the words each activity writes.

`make_night.py` writes them: `python3 -I make_night.py .` from this folder. The numbers the tests
check are the ones it sets out (each hour's experience and kills, 27 items kept, 140 sold for
212,400 pyreals, Mira's 23 sales for 34,600 pyreals in the run's hours).
