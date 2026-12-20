#pragma once

// PARCAD: exact B-rep geometry and topological adjacency inspection via
// BRepAdaptor_Curve, BRepAdaptor_Surface, GCPnts_AbscissaPoint, and
// TopExp::MapShapesAndAncestors. Added for Core v2 Phase 1A; see PARCAD-CHANGES.md.

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepGProp.hxx>
#include <BRepGProp_Face.hxx>
#include <BRep_Tool.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GProp_GProps.hxx>
#include <Geom2d_Curve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAbs_CurveType.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_Surface.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopAbs_Orientation.hxx>
#include <TopAbs_ShapeEnum.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Circ.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Dir.hxx>
#include <gp_Elips.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Vec.hxx>

#include "rust/cxx.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

namespace parcad_inspect {

constexpr double kPi = 3.14159265358979323846;

inline std::array<double, 3> pnt_array(const gp_Pnt& p) { return {p.X(), p.Y(), p.Z()}; }
inline std::array<double, 3> vec_array(const gp_Vec& v) { return {v.X(), v.Y(), v.Z()}; }
inline std::array<double, 3> dir_array(const gp_Dir& d) { return {d.X(), d.Y(), d.Z()}; }

// Arc length and parameter at arc-length 0.5 * length. Closed-form for lines
// and circles; GCPnts_AbscissaPoint for general curves, falling back to the
// parameter midpoint when the numerical solver cannot converge.
inline void arc_length_and_mid_param(const BRepAdaptor_Curve& curve, double first, double last,
                                     const gp_Pnt& p_start, const gp_Pnt& p_end, double& length,
                                     double& u_mid) {
  const GeomAbs_CurveType gtype = curve.GetType();
  u_mid = 0.5 * (first + last);
  if (gtype == GeomAbs_Line) {
    length = p_start.Distance(p_end);
    return;
  }
  if (gtype == GeomAbs_Circle) {
    length = curve.Circle().Radius() * (last - first);
    return;
  }
  double len = 0.0;
  try {
    len = GCPnts_AbscissaPoint::Length(curve, first, last, 1e-6);
  } catch (const Standard_Failure&) {
    len = p_start.Distance(p_end);
  }
  if (!std::isfinite(len) || len < 0.0) {
    len = p_start.Distance(p_end);
  }
  length = len;
  if (length > Precision::Confusion()) {
    try {
      GCPnts_AbscissaPoint ab(curve, 0.5 * length, first);
      if (ab.IsDone()) {
        const double u = ab.Parameter();
        if (std::isfinite(u) && u >= first && u <= last) {
          u_mid = u;
        }
      }
    } catch (const Standard_Failure&) {
      // keep parameter midpoint fallback
    }
  }
}

// Unit tangent at parameter `u` along `curve`, falling back to a slight inward
// step if the derivative vanishes at `u`.
inline bool unit_tangent_at(const BRepAdaptor_Curve& curve, double first, double last, double u,
                            gp_Pnt& at, gp_Vec& tangent) {
  curve.D1(u, at, tangent);
  if (tangent.SquareMagnitude() > 1e-24) {
    tangent.Normalize();
    return true;
  }
  const double span = last - first;
  const double step = span * 1e-4;
  const double alt = (u - first < 0.5 * span) ? (u + step) : (u - step);
  if (alt >= first && alt <= last) {
    gp_Pnt p_alt;
    curve.D1(alt, p_alt, tangent);
    if (tangent.SquareMagnitude() > 1e-24) {
      tangent.Normalize();
      return true;
    }
    gp_Vec chord = (alt > u) ? gp_Vec(at, p_alt) : gp_Vec(p_alt, at);
    if (chord.SquareMagnitude() > 1e-24) {
      chord.Normalize();
      tangent = chord;
      return true;
    }
  }
  return false;
}

// Outward unit normal of `face` at point `at` (which lies on `edge_in_face` at
// curve parameter `u`). Uses the plane normal directly, then the exact pcurve
// on `face`, falling back to surface projection when no matching pcurve exists.
inline bool face_outward_normal_at(const TopoDS_Face& face, const TopoDS_Edge& edge_in_face,
                                   double u, const gp_Pnt& at, gp_Vec& normal) {
  TopLoc_Location loc;
  if (BRep_Tool::Surface(face, loc).IsNull()) {
    return false;
  }
  const bool reversed = face.Orientation() == TopAbs_REVERSED;
  try {
    BRepAdaptor_Surface surf(face, false);
    if (surf.GetType() == GeomAbs_Plane) {
      gp_Pnt p0;
      gp_Vec du, dv;
      surf.D1(0.0, 0.0, p0, du, dv);
      normal = du.Crossed(dv);
      if (normal.SquareMagnitude() > 1e-24) {
        normal.Normalize();
        if (reversed) {
          normal.Reverse();
        }
        return true;
      }
    }

    if (BRep_Tool::SameParameter(edge_in_face)) {
      double pf = 0.0, pl = 0.0;
      const opencascade::handle<Geom2d_Curve> pc =
          BRep_Tool::CurveOnSurface(edge_in_face, face, pf, pl);
      if (!pc.IsNull() && u >= pf - Precision::PConfusion() && u <= pl + Precision::PConfusion()) {
        const gp_Pnt2d uv = pc->Value(u);
        gp_Pnt ps;
        gp_Vec du, dv;
        surf.D1(uv.X(), uv.Y(), ps, du, dv);
        const double max_gap = std::max(1e-2, 10.0 * BRep_Tool::Tolerance(edge_in_face));
        if (ps.Distance(at) <= max_gap) {
          normal = du.Crossed(dv);
          if (normal.SquareMagnitude() > 1e-24) {
            normal.Normalize();
            if (reversed) {
              normal.Reverse();
            }
            return true;
          }
        }
      }
    }

    const opencascade::handle<Geom_Surface> gs = BRep_Tool::Surface(face);
    if (gs.IsNull()) {
      return false;
    }
    GeomAPI_ProjectPointOnSurf projector(at, gs);
    if (projector.NbPoints() == 0) {
      return false;
    }
    double pu = 0.0, pv = 0.0;
    projector.LowerDistanceParameters(pu, pv);
    gp_Pnt ps;
    BRepGProp_Face gface(face);
    gface.Normal(pu, pv, ps, normal);
    if (normal.SquareMagnitude() > 1e-24) {
      normal.Normalize();
      return true;
    }
  } catch (const Standard_Failure&) {
    return false;
  }
  return false;
}

}  // namespace parcad_inspect

class ParcadCurveInfo {
 public:
  bool valid = false;
  uint8_t kind = 5;
  bool closed = false;
  bool is_straight = false;
  std::array<double, 3> start = {0.0, 0.0, 0.0};
  std::array<double, 3> end = {0.0, 0.0, 0.0};
  std::array<double, 3> midpoint = {0.0, 0.0, 0.0};
  std::array<double, 3> mid_tangent = {1.0, 0.0, 0.0};
  std::array<double, 3> start_tangent = {1.0, 0.0, 0.0};
  std::array<double, 3> centroid = {0.0, 0.0, 0.0};
  double length = 0.0;
  std::array<double, 3> axis = {0.0, 0.0, 0.0};
  std::array<double, 3> center = {0.0, 0.0, 0.0};
  double radius = 0.0;

  bool is_valid() const { return valid; }
  uint8_t curve_kind() const { return kind; }
  bool is_closed() const { return closed; }
  bool straight() const { return is_straight; }
  std::array<double, 3> start_pnt() const { return start; }
  std::array<double, 3> end_pnt() const { return end; }
  std::array<double, 3> mid_pnt() const { return midpoint; }
  std::array<double, 3> mid_tan() const { return mid_tangent; }
  std::array<double, 3> start_tan() const { return start_tangent; }
  std::array<double, 3> center_pnt() const { return centroid; }
  double arc_length() const { return length; }
  std::array<double, 3> curve_axis() const { return axis; }
  std::array<double, 3> curve_center() const { return center; }
  double curve_radius() const { return radius; }
};

inline std::unique_ptr<ParcadCurveInfo> parcad_edge_curve_info(const TopoDS_Edge& edge) {
  auto out = std::make_unique<ParcadCurveInfo>();
  if (edge.IsNull() || BRep_Tool::Degenerated(edge)) {
    return out;
  }
  try {
    BRepAdaptor_Curve curve(edge);
    const double first = curve.FirstParameter();
    const double last = curve.LastParameter();
    if (!std::isfinite(first) || !std::isfinite(last) || !(last > first)) {
      return out;
    }
    const gp_Pnt p_start = curve.Value(first);
    const gp_Pnt p_end = curve.Value(last);
    double length = 0.0;
    double u_mid = 0.5 * (first + last);
    parcad_inspect::arc_length_and_mid_param(curve, first, last, p_start, p_end, length, u_mid);

    const GeomAbs_CurveType gtype = curve.GetType();
    switch (gtype) {
      case GeomAbs_Line: {
        out->kind = 0;
        const gp_Lin lin = curve.Line();
        out->axis = parcad_inspect::dir_array(lin.Direction());
        out->closed = false;
        out->is_straight = length > 1e-8;
        break;
      }
      case GeomAbs_Circle: {
        out->kind = 1;
        const gp_Circ circ = curve.Circle();
        out->center = parcad_inspect::pnt_array(circ.Location());
        out->axis = parcad_inspect::dir_array(circ.Axis().Direction());
        out->radius = circ.Radius();
        out->closed = (last - first) >= (2.0 * parcad_inspect::kPi - 1e-5);
        out->is_straight = false;
        break;
      }
      case GeomAbs_Ellipse: {
        out->kind = 2;
        const gp_Elips el = curve.Ellipse();
        out->center = parcad_inspect::pnt_array(el.Location());
        out->axis = parcad_inspect::dir_array(el.Axis().Direction());
        out->radius = el.MajorRadius();
        out->closed = (last - first) >= (2.0 * parcad_inspect::kPi - 1e-5);
        out->is_straight = false;
        break;
      }
      case GeomAbs_BSplineCurve:
      case GeomAbs_BezierCurve: {
        out->kind = (gtype == GeomAbs_BSplineCurve) ? 3 : 4;
        const double chord_len = p_start.Distance(p_end);
        out->closed = chord_len <= std::max(1e-5, Precision::Confusion()) &&
                      length > Precision::Confusion();
        // Convex-hull property: a B-spline or Bezier whose poles all lie on the
        // chord and whose arc length matches the chord is an exact line segment
        // (e.g. ruled loft walls or non-uniformly scaled box edges).
        if (!out->closed && chord_len > 1e-8 && std::abs(length - chord_len) <= chord_len * 1e-5 + 1e-6) {
          const gp_Vec unit = gp_Vec(p_start, p_end) / chord_len;
          const double tol = chord_len * 1e-6;
          bool collinear = true;
          if (gtype == GeomAbs_BSplineCurve) {
            const opencascade::handle<Geom_BSplineCurve> bs = curve.BSpline();
            for (int i = 1; i <= bs->NbPoles(); ++i) {
              if (gp_Vec(p_start, bs->Pole(i)).Crossed(unit).Magnitude() > tol) {
                collinear = false;
                break;
              }
            }
          } else {
            const opencascade::handle<Geom_BezierCurve> bz = curve.Bezier();
            for (int i = 1; i <= bz->NbPoles(); ++i) {
              if (gp_Vec(p_start, bz->Pole(i)).Crossed(unit).Magnitude() > tol) {
                collinear = false;
                break;
              }
            }
          }
          if (collinear) {
            out->is_straight = true;
            out->axis = parcad_inspect::vec_array(unit);
          }
        }
        break;
      }
      default: {
        out->kind = 5;
        const double chord_len = p_start.Distance(p_end);
        out->closed = chord_len <= std::max(1e-5, Precision::Confusion()) &&
                      length > Precision::Confusion();
        break;
      }
    }

    gp_Pnt p_mid;
    gp_Vec t_mid;
    if (!parcad_inspect::unit_tangent_at(curve, first, last, u_mid, p_mid, t_mid)) {
      p_mid = curve.Value(u_mid);
      gp_Vec chord(p_start, p_end);
      t_mid = chord.SquareMagnitude() > 1e-24 ? chord.Normalized() : gp_Vec(1.0, 0.0, 0.0);
    }

    gp_Pnt p_first;
    gp_Vec t_start;
    if (!parcad_inspect::unit_tangent_at(curve, first, last, first, p_first, t_start)) {
      t_start = t_mid;
    }

    out->start = parcad_inspect::pnt_array(p_start);
    out->end = parcad_inspect::pnt_array(p_end);
    out->midpoint = parcad_inspect::pnt_array(p_mid);
    out->mid_tangent = parcad_inspect::vec_array(t_mid);
    out->start_tangent = parcad_inspect::vec_array(t_start);
    out->length = length;

    if (out->closed) {
      if (gtype == GeomAbs_Circle || gtype == GeomAbs_Ellipse) {
        out->centroid = out->center;
      } else {
        GProp_GProps props;
        BRepGProp::LinearProperties(edge, props);
        out->centroid = (props.Mass() > Precision::Confusion())
                            ? parcad_inspect::pnt_array(props.CentreOfMass())
                            : out->midpoint;
      }
    } else {
      out->centroid = out->midpoint;
    }

    out->valid = true;
  } catch (const Standard_Failure&) {
    out->valid = false;
  }
  return out;
}

class ParcadSurfaceInfo {
 public:
  bool valid = false;
  uint8_t kind = 6;
  bool reversed = false;
  bool has_origin = false;
  std::array<double, 3> origin = {0.0, 0.0, 0.0};
  bool has_normal = false;
  std::array<double, 3> normal = {0.0, 0.0, 0.0};
  bool has_axis = false;
  std::array<double, 3> axis = {0.0, 0.0, 0.0};
  bool has_radius = false;
  double radius = 0.0;
  bool has_minor_radius = false;
  double minor_radius = 0.0;
  bool has_semi_angle = false;
  double semi_angle = 0.0;

  bool is_valid() const { return valid; }
  uint8_t surface_kind() const { return kind; }
  bool is_reversed() const { return reversed; }
  bool origin_present() const { return has_origin; }
  std::array<double, 3> surface_origin() const { return origin; }
  bool normal_present() const { return has_normal; }
  std::array<double, 3> surface_normal() const { return normal; }
  bool axis_present() const { return has_axis; }
  std::array<double, 3> surface_axis() const { return axis; }
  bool radius_present() const { return has_radius; }
  double surface_radius() const { return radius; }
  bool minor_radius_present() const { return has_minor_radius; }
  double surface_minor_radius() const { return minor_radius; }
  bool semi_angle_present() const { return has_semi_angle; }
  double surface_semi_angle() const { return semi_angle; }
};

inline std::unique_ptr<ParcadSurfaceInfo> parcad_face_surface_info(const TopoDS_Face& face) {
  auto out = std::make_unique<ParcadSurfaceInfo>();
  if (face.IsNull()) {
    return out;
  }
  TopLoc_Location loc;
  if (BRep_Tool::Surface(face, loc).IsNull()) {
    return out;
  }
  try {
    BRepAdaptor_Surface surf(face, false);
    const bool reversed = face.Orientation() == TopAbs_REVERSED;
    out->reversed = reversed;
    switch (surf.GetType()) {
      case GeomAbs_Plane: {
        out->kind = 0;
        const gp_Pln pln = surf.Plane();
        out->has_origin = true;
        out->origin = parcad_inspect::pnt_array(pln.Location());
        gp_Pnt p0;
        gp_Vec du, dv;
        surf.D1(0.0, 0.0, p0, du, dv);
        gp_Vec n = du.Crossed(dv);
        if (n.SquareMagnitude() > 1e-24) {
          n.Normalize();
          if (reversed) {
            n.Reverse();
          }
          out->normal = parcad_inspect::vec_array(n);
        } else {
          gp_Dir d = pln.Axis().Direction();
          if (!pln.Position().Direct()) {
            d.Reverse();
          }
          if (reversed) {
            d.Reverse();
          }
          out->normal = parcad_inspect::dir_array(d);
        }
        out->has_normal = true;
        break;
      }
      case GeomAbs_Cylinder: {
        out->kind = 1;
        const gp_Cylinder cyl = surf.Cylinder();
        out->has_origin = true;
        out->origin = parcad_inspect::pnt_array(cyl.Location());
        out->has_axis = true;
        out->axis = parcad_inspect::dir_array(cyl.Axis().Direction());
        out->has_radius = true;
        out->radius = cyl.Radius();
        break;
      }
      case GeomAbs_Cone: {
        out->kind = 2;
        const gp_Cone cone = surf.Cone();
        out->has_origin = true;
        out->origin = parcad_inspect::pnt_array(cone.Location());
        out->has_axis = true;
        out->axis = parcad_inspect::dir_array(cone.Axis().Direction());
        out->has_radius = true;
        out->radius = cone.RefRadius();
        out->has_semi_angle = true;
        out->semi_angle = cone.SemiAngle();
        break;
      }
      case GeomAbs_Sphere: {
        out->kind = 3;
        const gp_Sphere sph = surf.Sphere();
        out->has_origin = true;
        out->origin = parcad_inspect::pnt_array(sph.Location());
        out->has_radius = true;
        out->radius = sph.Radius();
        break;
      }
      case GeomAbs_Torus: {
        out->kind = 4;
        const gp_Torus tor = surf.Torus();
        out->has_origin = true;
        out->origin = parcad_inspect::pnt_array(tor.Location());
        out->has_axis = true;
        out->axis = parcad_inspect::dir_array(tor.Axis().Direction());
        out->has_radius = true;
        out->radius = tor.MajorRadius();
        out->has_minor_radius = true;
        out->minor_radius = tor.MinorRadius();
        break;
      }
      case GeomAbs_BSplineSurface: {
        out->kind = 5;
        break;
      }
      default: {
        out->kind = 6;
        break;
      }
    }
    out->valid = true;
  } catch (const Standard_Failure&) {
    out->valid = false;
  }
  return out;
}

class ParcadEdgeFaceMap {
 public:
  explicit ParcadEdgeFaceMap(const TopoDS_Shape& shape) {
    if (!shape.IsNull()) {
      TopExp::MapShapes(shape, TopAbs_FACE, faces_);
      TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, edge_faces_);
    }
  }

  size_t edge_count() const { return static_cast<size_t>(edge_faces_.Extent()); }
  size_t face_count() const { return static_cast<size_t>(faces_.Extent()); }

  int edge_index(const TopoDS_Edge& edge) const { return edge_faces_.FindIndex(edge); }
  int face_index(const TopoDS_Face& face) const { return faces_.FindIndex(face); }

  std::unique_ptr<TopoDS_Edge> edge_at(size_t index) const {
    return std::make_unique<TopoDS_Edge>(TopoDS::Edge(edge_faces_.FindKey(static_cast<int>(index) + 1)));
  }

  std::unique_ptr<TopoDS_Face> face_at(size_t index) const {
    return std::make_unique<TopoDS_Face>(TopoDS::Face(faces_.FindKey(static_cast<int>(index) + 1)));
  }

  rust::Vec<size_t> face_indices_at(size_t edge_idx) const {
    rust::Vec<size_t> out;
    if (edge_idx >= edge_count()) {
      return out;
    }
    const NCollection_List<TopoDS_Shape>& ancestors = edge_faces_.FindFromIndex(static_cast<int>(edge_idx) + 1);
    for (const TopoDS_Shape& anc : ancestors) {
      const int fi = faces_.FindIndex(anc);
      if (fi <= 0) {
        continue;
      }
      const size_t idx = static_cast<size_t>(fi - 1);
      if (std::find(out.begin(), out.end(), idx) == out.end()) {
        out.push_back(idx);
      }
    }
    return out;
  }

  bool is_free_at(size_t edge_idx) const {
    if (edge_idx >= edge_count()) {
      return false;
    }
    const TopoDS_Edge edge = TopoDS::Edge(edge_faces_.FindKey(static_cast<int>(edge_idx) + 1));
    if (BRep_Tool::Degenerated(edge)) {
      return false;
    }
    const rust::Vec<size_t> indices = face_indices_at(edge_idx);
    if (indices.size() != 1) {
      return false;
    }
    const TopoDS_Face face = TopoDS::Face(faces_.FindKey(static_cast<int>(indices[0]) + 1));
    return !BRep_Tool::IsClosed(edge, face);
  }

  // Flat 10-double records per adjacent face:
  // [face_idx, nx, ny, nz, atx, aty, atz, alongx, alongy, alongz].
  // Samples outward normals and wire tangents at the edge's arc-length midpoint
  // (falling back to 0.25, 0.75, start, end if degenerate).
  rust::Vec<double> adjacent_faces_at(size_t edge_idx) const {
    rust::Vec<double> out;
    if (edge_idx >= edge_count()) {
      return out;
    }
    const TopoDS_Edge edge = TopoDS::Edge(edge_faces_.FindKey(static_cast<int>(edge_idx) + 1));
    if (BRep_Tool::Degenerated(edge)) {
      return out;
    }
    struct Ancestor {
      size_t face_idx;
      TopoDS_Face face;
      TopoDS_Edge edge_in_face;
    };
    std::vector<Ancestor> ancestors;
    for (const size_t fi : face_indices_at(edge_idx)) {
      const TopoDS_Face face = TopoDS::Face(faces_.FindKey(static_cast<int>(fi) + 1));
      for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
        if (it.Current().IsSame(edge)) {
          ancestors.push_back(Ancestor{fi, face, TopoDS::Edge(it.Current())});
          break;
        }
      }
    }
    if (ancestors.empty()) {
      return out;
    }
    try {
      BRepAdaptor_Curve curve(edge);
      const double first = curve.FirstParameter();
      const double last = curve.LastParameter();
      if (!std::isfinite(first) || !std::isfinite(last) || !(last > first)) {
        return out;
      }
      const gp_Pnt p_start = curve.Value(first);
      const gp_Pnt p_end = curve.Value(last);
      double length = 0.0;
      double u_mid = 0.5 * (first + last);
      parcad_inspect::arc_length_and_mid_param(curve, first, last, p_start, p_end, length, u_mid);

      const double candidates[5] = {
          u_mid,
          first + 0.25 * (last - first),
          first + 0.75 * (last - first),
          first,
          last,
      };

      struct Sampled {
        size_t face_idx;
        gp_Vec normal;
        gp_Pnt at;
        gp_Vec along;
      };
      std::vector<Sampled> best;
      for (const double u : candidates) {
        gp_Pnt at;
        gp_Vec tangent;
        if (!parcad_inspect::unit_tangent_at(curve, first, last, u, at, tangent)) {
          continue;
        }
        std::vector<Sampled> current;
        current.reserve(ancestors.size());
        for (const Ancestor& anc : ancestors) {
          gp_Vec normal;
          if (!parcad_inspect::face_outward_normal_at(anc.face, anc.edge_in_face, u, at, normal)) {
            continue;
          }
          const gp_Vec along =
              (anc.edge_in_face.Orientation() == TopAbs_REVERSED) ? tangent.Reversed() : tangent;
          current.push_back(Sampled{anc.face_idx, normal, at, along});
        }
        if (current.size() > best.size()) {
          best = std::move(current);
          if (best.size() == ancestors.size()) {
            break;
          }
        }
      }
      out.reserve(best.size() * 10);
      for (const Sampled& s : best) {
        out.push_back(static_cast<double>(s.face_idx));
        out.push_back(s.normal.X());
        out.push_back(s.normal.Y());
        out.push_back(s.normal.Z());
        out.push_back(s.at.X());
        out.push_back(s.at.Y());
        out.push_back(s.at.Z());
        out.push_back(s.along.X());
        out.push_back(s.along.Y());
        out.push_back(s.along.Z());
      }
    } catch (const Standard_Failure&) {
      out.clear();
    }
    return out;
  }

 private:
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces_;
  NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher>
      edge_faces_;
};

inline std::unique_ptr<ParcadEdgeFaceMap> parcad_edge_face_map(const TopoDS_Shape& shape) {
  return std::make_unique<ParcadEdgeFaceMap>(shape);
}
