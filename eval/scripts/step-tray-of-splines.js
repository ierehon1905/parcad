// Two splines meeting at two corners, hollowed by an inset. The inset of each
// spline is an offset curve, which STEP does not let bound a face.
const outline = [[-25, 0], { spline: [[-12, -12], [0, -8], [12, -12]] }, [25, 0], { spline: [[12, 12], [0, 8], [-12, 12]] }];
return extrude(outline, 10).cut(extrude(inset(outline, 2), 10).at(0, 0, 2));
