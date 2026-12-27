// desk ornament :)
const thick = 20;
const receiver = extrude([[-70, 20], [70, 20], [70, 44], [-70, 44]], thick);
const grip = extrude([[-68, 22], [-22, 22], [-40, -60], [-86, -60]], thick);
const triggerGuard = extrude({ outer: [[-24, 22], [22, 22], [22, -6], [-30, -6]], holes: [[[-18, 18], [16, 18], [16, 0], [-22, 0]]] }, 8);
const serialPlate = box(24, 8, 1).at(20, 32, thick / 2 + 0.5);
return union(receiver, grip, triggerGuard, serialPlate);
