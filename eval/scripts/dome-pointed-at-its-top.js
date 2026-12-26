// A dome whose arc reaches the axis at a slant, 30 mm high on a radius of 30
// and bulged half a millimetre past the quarter circle, thickened 2 mm inward.
// The inner wall's point at the top is meshed so finely that corners of
// neighbouring triangles stand under a micron apart, and are still two corners.
return surfaceRevolve([[30, 0], { through: [21.7132034356, 21.2132034356] }, [0, 30]]).thicken(2, { side: "in" });
