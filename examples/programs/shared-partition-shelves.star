# Fixed shelves on either side of a shared partition. The second row is
# explicitly staggered; validation still determines machining clearance.
partition = board("partition", (18, 400, 600))
left = board("left shelf", (300, 400, 18), at = (-300, 0, 240))
right = board("right shelf", (300, 400, 18), at = (18, 0, 240))
HOLE = "Takes a dowel that carries a shelf on the partition."
dowels(partition, left, count = 2, margin = 50, title = "Dowel hole", note = HOLE)
dowels(partition, right, count = 2, margin = 50, offset = 11, title = "Dowel hole", note = HOLE)
describe(partition, title = "Partition", note = "Carries a shelf on either side.")
describe(left, title = "Left shelf", note = "Fixed to the partition with dowels.")
describe(right, title = "Right shelf", note = "Fixed to the partition with dowels, moved aside to miss those of the left shelf.")
group("fixed shelves", [partition, left, right], grounded = True)
