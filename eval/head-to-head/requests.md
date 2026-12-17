# The requests

What each model was asked for, word for word. `{name}` stood for the file to deliver.

## Plate, then a longer plate

```text
Make an 80 × 50 × 6 mm plate. Round its four vertical corner edges to r = 4 mm,
and give it four through holes of Ø6 mm, each centred 10 mm in from both of
its nearest edges. Deliver it as {plate}.

Then change that design so the plate is 100 mm long: the holes stay 10 mm in
from the edges and the same four vertical corners stay rounded. Change the
existing design rather than starting over. Deliver it as {plate-edited}.
```

## Lidded box

```text
Make a lidded box as two separate bodies in one STEP file.
Base: a 60 × 40 × 20 mm box with a 56 × 36 × 18 mm pocket open at the top, so
walls and floor are 2 mm thick.
Lid: a 60 × 40 × 3 mm plate whose underside carries a centred 55.4 × 35.4 × 4 mm
lip. Place the lid so its underside sits 0.5 mm above the base's rim and the
lip hangs down into the pocket with 0.3 mm clearance on every side.
Deliver both bodies together as {lidded-box}.
```

## Beads on a sphere

```text
Make one solid: a sphere of radius 8 mm at the origin, with 16 spheres of
radius 1 mm fused onto it. The small spheres' centres are equally spaced on a
circle of radius 7.4 mm in the XY plane. Deliver it as {beads}.
```

## Boss with a thin wall

```text
Make a cylindrical boss of radius 3.5 mm and height 10 mm with a through hole
of radius 1.5 mm. The hole's axis is parallel to the boss's axis, offset by
(2, 2) mm from it. Deliver it as {boss}.
It will be printed on an FDM printer whose minimum wall is 1.2 mm. Tell me
whether this part meets that minimum wall.
```

## Plate, then a notch

```text
Make an 80 × 50 × 6 mm plate with its four vertical corner edges rounded to
r = 4 mm. Deliver it as {rounded-plate}.

Then change that design: cut a rectangular notch 10 mm wide and 8 mm deep
straight through the plate, centred on one of its 80 mm edges. The four outer
corners stay rounded at r = 4 mm; the notch's own corners stay sharp. Change
the existing design rather than starting over. Deliver it as {notch}.
```

## Retainer

```text
Make one solid. Start with a block 59.49 mm in X, 118.381 mm in Y and 13.314 mm
in Z, with one corner at the origin and the rest in +X, +Y, +Z. Add a cylinder
of radius 29.745 mm and height 36.664 mm standing on the same base plane
(z = 0 to 36.664), its axis vertical through x = 29.745, y = 118.381 (the middle
of the block's far 59.49 mm edge), so half of it sticks out past the block.
Fuse them, and round the concave edge where the cylinder's wall meets the
block's top face with a 2 mm fillet. Deliver it as {retainer}.
```

## Plate stand (added after the first run)

```text
Design a 3D-printable stand that holds 8 dinner plates upright on a shelf.

- Base: a flat plate 6 mm thick with its corners rounded (r = 10 mm). It prints
  base-down: its underside is the print bed at z = 0 and nothing may stick out
  below it. The whole stand must fit a 256 × 256 mm bed.
- Each plate stands in its own through slot in the base, 16 mm wide, and leans
  against two pegs. The slots run across the base, 28 mm apart.
- Pegs stand in two rows, a front row and a back row, 100 mm apart centre to
  centre where they meet the base. Each row has a peg on either side of every
  plate, 28 mm apart along the row, with the slots midway between pegs.
- Each peg is a cone, Ø12 mm where it meets the base's top face tapering to
  Ø6 mm, 40 mm long, leaning 10° outward (away from the other row). Blend each
  peg's root into the base with a 4 mm radius and round its tip.

Deliver it as {plate-stand}.
```
