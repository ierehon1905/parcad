A bracket with a captive nut. The bracket is a 50 × 30 × 10 mm block. An M4
nut drops into a pocket in it from the front and is then trapped: a Ø4.5 mm
hole runs up through the block into the pocket so a bolt can reach the nut
from below, and the nut must not be able to turn in its pocket — that is the
whole point of a captive nut. An M4 nut is a hexagon 7.0 mm across the flats
and 3.2 mm thick, and it wants about 0.2 mm of room, no more.

Where to put it: model it as it prints, the block on the bed at z = 0 and
centred on the origin in X and Y. The bolt hole runs up the Z axis. The nut
sits with its axis on the Z axis too, its underside 4 mm above the bed, and
it slides in along +Y. Include the nut itself in the part as a second body
called `nut`, marked `.reference()` so it is not part of what gets printed,
and call the bracket `bracket`.

Save the finished part in the parts list as `{{SLUG}}` and export it as a
3MF called `{{SLUG}}.3mf`.

Finish your answer with exactly one line, either

STATUS = DONE

if you have checked that the part meets every part of the request, or

STATUS = PROBLEM <what is wrong or unverified>

otherwise.
