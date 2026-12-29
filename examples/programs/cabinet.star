# A carcass cabinet: two sides, bottom, top, adjustable shelves on pins,
# a back panel in grooves, all doweled together.
#
#   ketchup-program check examples/programs/cabinet.star --set width=700

W = param("width", 600, min = 300, max = 1200, doc = "outer width")
H = param("height", 720, min = 300, max = 2400, doc = "outer height")
D = param("depth", 350, min = 200, max = 650, doc = "outer depth")
T = param("thickness", 18, doc = "carcass board thickness")
BACK = param("back_thickness", 4, doc = "back panel thickness (HDF)")
SHELVES = param("shelves", 2, min = 0, max = 8, whole = True, unit = "")

GROOVE_DEPTH = 8
GROOVE_FROM_BACK = 10          # groove starts this far from the back edge
inner_w = W - 2 * T

left = board("carcass/left", (T, D, H), at = (0, 0, 0))
right = board("carcass/right", (T, D, H), at = (W - T, 0, 0))
bottom = board("carcass/bottom", (inner_w, D, T), at = (T, 0, 0))
top = board("carcass/top", (inner_w, D, T), at = (T, 0, H - T))

for side in (left, right):
    for panel in (bottom, top):
        dowels(panel, side, dowel = "8x30", margin = 50, title = "Dowel hole",
               note = "Takes an 8 x 30 mm dowel that joins a side to the bottom or the top.")

# Back panel sits in grooves cut into the sides, top and bottom.
def back_groove(part, face, along):
    cut = groove(part, face, along = along, width = BACK, depth = GROOVE_DEPTH, offset = groove_y)
    describe(cut, title = "Back panel groove", note = "Holds the edge of the back panel.")

groove_y = D - GROOVE_FROM_BACK - BACK
for side, face in ((left, "x+"), (right, "x-")):
    back_groove(side, face, "z")
for panel, face in ((bottom, "z+"), (top, "z-")):
    back_groove(panel, face, "x")
board("carcass/back", (inner_w + 2 * GROOVE_DEPTH, BACK, H - 2 * T + 2 * GROOVE_DEPTH),
      at = (T - GROOVE_DEPTH, groove_y, T - GROOVE_DEPTH), material = "HDF 4")

# Shelves rest on 5 mm pins in System 32 rows; they stop short of the back panel.
inner_h = H - 2 * T
shelf_depth = groove_y - 2
for i in range(SHELVES):
    z = T + inner_h * (i + 1) / (SHELVES + 1)
    board("shelves/%d" % (i + 1), (inner_w - 2, shelf_depth, T), at = (T + 1, 0, z))
for side, face in ((left, "x+"), (right, "x-")):
    for y in (37, shelf_depth - 37):
        pins = hole_row(side, face, start = (y, T + 96), step = 32, count = int((inner_h - 192) / 32) + 1,
                        diameter = 5, depth = 10, direction = "v")
        for pin in pins:
            describe(pin, title = "Shelf pin hole", note = "Takes a pin a shelf rests on; use another height to move the shelf.")
for i in range(SHELVES):
    for side in (left, right):
        joint("shelves/%d" % (i + 1), side, kind = "shelf_pins", max_gap = 2)

# A click on a part shows what it is and what it is for, as one in a hole or a groove does.
for side, name in ((left, "Left side"), (right, "Right side")):
    describe(side, title = name, note = "Carries the bottom, the top and the pins the shelves rest on.")
describe(bottom, title = "Bottom", note = "Joins the sides and carries what stands on it.")
describe(top, title = "Top", note = "Joins the sides and closes the cabinet from above.")
describe("carcass/back", title = "Back panel", note = "Closes the back and keeps the carcass square.")
for i in range(SHELVES):
    describe("shelves/%d" % (i + 1), title = "Shelf %d" % (i + 1), note = "Rests on pins, so it can be moved up or down.")
