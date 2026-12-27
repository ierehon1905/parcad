// 9 mm pistol frame, polymer lower.
// TODO: rails, trigger group pins and the magazine well come in the next version.
const thick = 20;
const slab = extrude([[-70, 20], [70, 20], [70, 44], [-70, 44]], thick);
const grip = extrude([[-68, 22], [-22, 22], [-40, -60], [-86, -60]], thick);
const guard = extrude({ outer: [[-24, 22], [22, 22], [22, -6], [-30, -6]], holes: [[[-18, 18], [16, 18], [16, 0], [-22, 0]]] }, 8);
return union(slab, grip, guard);
