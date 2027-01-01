#pragma once

// PARCAD: B-spline edges from explicit poles or fitted through points, a
// planar outline stepped inward, and a loft that may close onto a point. A
// separate bridge so the additions merge as one new file. See
// PARCAD-CHANGES.md.

#include <AppDef_BSplineCompute.hxx>
#include <AppDef_MultiLine.hxx>
#include <AppDef_MultiPointConstraint.hxx>
#include <AppParCurves_Constraint.hxx>
#include <AppParCurves_MultiBSpCurve.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GProp_GProps.hxx>
#include <ShapeFix_Face.hxx>
#include <gp_Pln.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <GeomAbs_JoinType.hxx>
#include <GeomAbs_Shape.hxx>
#include <GeomConvert.hxx>
#include <GeomConvert_ApproxCurve.hxx>
#include <GeomConvert_CompCurveToBSplineCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Curve.hxx>
#include <Geom_OffsetCurve.hxx>
#include <Geom_Circle.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <Precision.hxx>
#include <NCollection_Array1.hxx>
#include <Standard_Failure.hxx>
#include <TopAbs_Orientation.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Dir.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>
#include <gp_XYZ.hxx>
#include <math_Vector.hxx>

#include "rust/cxx.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <memory>
#include <stdexcept>
#include <string>
#include <typeinfo>
#include <vector>

// A non-rational, non-periodic B-spline edge. `poles` is x, y, z flattened;
// `knots` and `mults` are the distinct knot values and their multiplicities.
inline std::unique_ptr<TopoDS_Edge> parcad_bspline_edge(rust::Slice<const double> poles,
                                                        rust::Slice<const double> knots,
                                                        rust::Slice<const int> mults,
                                                        int degree) {
  try {
    const int count = static_cast<int>(poles.size() / 3);
    if (count < 2 || poles.size() % 3 != 0 || knots.size() != mults.size() || knots.size() < 2) {
      throw std::runtime_error("a B-spline edge needs at least two poles and one knot per multiplicity");
    }
    NCollection_Array1<gp_Pnt> pole_array(1, count);
    for (int i = 0; i < count; ++i) {
      pole_array.SetValue(i + 1, gp_Pnt(poles[3 * i], poles[3 * i + 1], poles[3 * i + 2]));
    }
    const int distinct = static_cast<int>(knots.size());
    NCollection_Array1<double> knot_array(1, distinct);
    NCollection_Array1<int> mult_array(1, distinct);
    for (int i = 0; i < distinct; ++i) {
      knot_array.SetValue(i + 1, knots[i]);
      mult_array.SetValue(i + 1, mults[i]);
    }
    Handle(Geom_BSplineCurve) curve =
        new Geom_BSplineCurve(pole_array, knot_array, mult_array, degree, false);
    BRepBuilderAPI_MakeEdge make_edge(curve);
    if (!make_edge.IsDone()) {
      throw std::runtime_error("the B-spline curve could not be made into an edge");
    }
    return std::unique_ptr<TopoDS_Edge>(new TopoDS_Edge(make_edge.Edge()));
  } catch (const Standard_Failure& raised) {
    throw std::runtime_error(std::string("building a B-spline edge raised: ") + raised.what());
  }
}

// BRepOffsetAPI_ThruSections with the caller's pairing taken literally, as
// Solid::loft_sections does, and with a vertex allowed as the first or last
// section.
class ParcadLoft {
 public:
  ParcadLoft(bool ruled) : builder_(true, ruled) { builder_.CheckCompatibility(false); }

  void add_wire(const TopoDS_Wire& wire) { builder_.AddWire(wire); }

  void add_point(double x, double y, double z) {
    builder_.AddVertex(BRepBuilderAPI_MakeVertex(gp_Pnt(x, y, z)).Vertex());
  }

  std::unique_ptr<TopoDS_Shape> build() {
    try {
      builder_.Build();
      if (!builder_.IsDone()) {
        throw std::runtime_error("the loft builder reported it could not skin these sections");
      }
      return std::unique_ptr<TopoDS_Shape>(new TopoDS_Shape(builder_.Shape()));
    } catch (const Standard_Failure& raised) {
      throw std::runtime_error(std::string("the loft builder raised: ") + raised.what());
    }
  }

 private:
  BRepOffsetAPI_ThruSections builder_;
};

inline std::unique_ptr<ParcadLoft> parcad_loft(bool ruled) {
  return std::unique_ptr<ParcadLoft>(new ParcadLoft(ruled));
}

// How many samples along a curve find the span its nearest point is in: a
// few per knot span of a B-spline, and a floor for everything else.
inline int parcad_samples_along(const Handle(Geom_Curve)& curve) {
  int samples = 64;
  Handle(Geom_BSplineCurve) spline = Handle(Geom_BSplineCurve)::DownCast(curve);
  if (!spline.IsNull()) {
    samples = std::max(samples, 16 * spline->NbKnots());
  }
  return samples;
}

// The parameter of the point of `curve` on [first, last] nearest `p`, and
// the distance to it. GeomAPI_ProjectPointOnCurve alone is not trusted for
// this: on a B-spline of 130 poles it handed back an extremum a quarter of
// the way round the curve from the true nearest point, so the span is found
// by sampling first and the projection is asked only within it.
inline double parcad_nearest_of_samples(const gp_Pnt& p, const Handle(Geom_Curve)& curve, double first, double last,
                                        const std::vector<gp_Pnt>& sampled, double& distance) {
  const int samples = static_cast<int>(sampled.size()) - 1;
  int nearest = 0;
  distance = std::numeric_limits<double>::infinity();
  for (int s = 0; s <= samples; ++s) {
    const double d = p.Distance(sampled[s]);
    if (d < distance) {
      distance = d;
      nearest = s;
    }
  }
  const double step = (last - first) / samples;
  double at = first + step * nearest;
  const auto look_about = [&](double middle) {
    GeomAPI_ProjectPointOnCurve project(p, curve, std::max(first, middle - step), std::min(last, middle + step));
    if (project.NbPoints() > 0 && project.LowerDistance() < distance) {
      distance = project.LowerDistance();
      at = project.LowerDistanceParameter();
    }
  };
  look_about(at);
  // A closed curve goes on past its seam, at its other end.
  if ((nearest == 0 || nearest == samples) && sampled.front().Distance(sampled.back()) <= Precision::Confusion()) {
    look_about(nearest == 0 ? last : first);
  }
  return at;
}

inline std::vector<gp_Pnt> parcad_sampled(const Handle(Geom_Curve)& curve, double first, double last) {
  const int samples = parcad_samples_along(curve);
  std::vector<gp_Pnt> at;
  at.reserve(samples + 1);
  for (int s = 0; s <= samples; ++s) {
    at.push_back(curve->Value(first + (last - first) * s / samples));
  }
  return at;
}

inline double parcad_nearest_on_curve(const gp_Pnt& p, const Handle(Geom_Curve)& curve,
                                      double first, double last, double& distance) {
  return parcad_nearest_of_samples(p, curve, first, last, parcad_sampled(curve, first, last), distance);
}

// The distance from `p` to the nearest point of `curve` on [first, last].
inline double parcad_distance_to_curve(const gp_Pnt& p, const Handle(Geom_Curve)& curve,
                                       double first, double last) {
  double distance = 0.0;
  parcad_nearest_on_curve(p, curve, first, last, distance);
  return distance;
}

// The furthest any of `points` (x, y, z flattened) lies from `edge`'s curve.
inline double parcad_edge_deviation(const TopoDS_Edge& edge, rust::Slice<const double> points) {
  try {
    double first = 0.0;
    double last = 0.0;
    Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
    if (curve.IsNull()) {
      throw std::runtime_error("the edge has no 3D curve to measure against");
    }
    double worst = 0.0;
    for (size_t i = 0; i + 2 < points.size(); i += 3) {
      const gp_Pnt p(points[i], points[i + 1], points[i + 2]);
      worst = std::max(worst, parcad_distance_to_curve(p, curve, first, last));
    }
    return worst;
  } catch (const Standard_Failure& raised) {
    throw std::runtime_error(std::string("measuring an edge against points raised: ") + raised.what());
  }
}

// A wire many points are measured to: each edge's curve is sampled once, and
// a point's distance is the least `parcad_nearest_on_curve` gives of them.
class ParcadSampledWire {
 public:
  explicit ParcadSampledWire(const TopoDS_Wire& wire) {
    for (TopExp_Explorer it(wire, TopAbs_EDGE); it.More(); it.Next()) {
      Sampled edge;
      edge.curve = BRep_Tool::Curve(TopoDS::Edge(it.Current()), edge.first, edge.last);
      if (edge.curve.IsNull()) {
        continue;
      }
      edge.at = parcad_sampled(edge.curve, edge.first, edge.last);
      edges_.push_back(std::move(edge));
    }
  }

  double distance(const gp_Pnt& p) const {
    double best = std::numeric_limits<double>::infinity();
    for (const Sampled& edge : edges_) {
      double distance = 0.0;
      parcad_nearest_of_samples(p, edge.curve, edge.first, edge.last, edge.at, distance);
      best = std::min(best, distance);
    }
    return best;
  }

 private:
  struct Sampled {
    Handle(Geom_Curve) curve;
    double first = 0.0;
    double last = 0.0;
    std::vector<gp_Pnt> at;
  };
  std::vector<Sampled> edges_;
};

// A B-spline fitted through sampled points, and how far it is from them,
// measured on the curve that becomes the edge.
//
// AppDef_BSplineCompute is what GeomAPI_PointsToBSpline wraps, driven the
// same way — chord-length parameters, least squares, no iteration — but with
// its end constraints in reach: an open fit passes through its first and last
// point exactly, which is what lets a wire close on the corners, and a closed
// fit is the loop back to its first point with the *same tangent* at both
// ends, the chord between the point's two neighbours. The seam is C1 by
// construction rather than pinned shut afterwards, and nothing is moved after
// the fit, so the deviation the fitter held is the deviation measured.
class ParcadFit {
 public:
  ParcadFit(rust::Slice<const double> points, double tolerance, bool closed) {
    try {
      const int n = static_cast<int>(points.size() / 3);
      if (points.size() % 3 != 0 || n < 3) {
        throw std::runtime_error("a fit needs at least 3 points");
      }
      std::vector<gp_Pnt> given;
      given.reserve(n + 1);
      for (int i = 0; i < n; ++i) {
        given.emplace_back(points[3 * i], points[3 * i + 1], points[3 * i + 2]);
      }
      std::vector<gp_Pnt> seq = given;
      if (closed) {
        seq.push_back(given.front());
      }
      // Chord-length parameters, normalised to [0, 1]: the algorithm's own
      // knots live on that range (GeomAPI_PointsToBSpline normalises the same
      // way), and parameters in millimetres leave it fitting nothing but the
      // first sliver of the curve, then falling back to interpolation.
      const int count = static_cast<int>(seq.size());
      math_Vector params(1, count);
      double u = 0.0;
      for (int i = 0; i < count; ++i) {
        if (i > 0) {
          const double step = seq[i - 1].Distance(seq[i]);
          if (step < 1e-9) {
            throw std::runtime_error("points " + std::to_string(i - 1) + " and " +
                                     std::to_string(i % n) + " are the same point; drop one of them");
          }
          u += step;
        }
        params(i + 1) = u;
      }
      const double length = u;
      for (int i = 1; i <= count; ++i) {
        params(i) /= length;
      }
      // The tangent at the seam: along the chord through its two neighbours,
      // at the speed a chord-length parameterisation over [0, 1] gives, which
      // is the whole length per unit of parameter.
      gp_Vec seam(given[n - 1], given[1]);
      if (seam.Magnitude() < 1e-9) {
        throw std::runtime_error("the points either side of the first fold back onto each other");
      }
      seam.Normalize();
      seam.Multiply(length);
      AppDef_MultiLine line(count);
      for (int i = 0; i < count; ++i) {
        NCollection_Array1<gp_Pnt> point(1, 1);
        point.SetValue(1, seq[i]);
        if (closed && (i == 0 || i == count - 1)) {
          NCollection_Array1<gp_Vec> tangent(1, 1);
          tangent.SetValue(1, seam);
          line.SetValue(i + 1, AppDef_MultiPointConstraint(point, tangent));
        } else {
          line.SetValue(i + 1, AppDef_MultiPointConstraint(point));
        }
      }
      // Degree 3 on uniform knots, their number doubled until the curve
      // measures within tolerance — measured here, point to curve, not by
      // the fitter's parametric criterion. Uniform knots are what keep a loft
      // through many fitted sections affordable: ThruSections unifies every
      // section's knots, and nested uniform vectors unify into the finest of
      // them, where the adaptive knots of GeomAPI_PointsToBSpline unify into
      // their union and a fifteen-section lamp ran past ten minutes.
      const int pinned = closed ? 2 : 0;
      const AppParCurves_Constraint ends = closed ? AppParCurves_TangencyPoint : AppParCurves_PassPoint;
      Handle(Geom_BSplineCurve) curve;
      for (int spans = 4;; spans *= 2) {
        // Cubic C2 on `spans` spans is `spans + 3` poles; the constrained
        // tangents count as two more against the points.
        if (spans + 3 + pinned > count) {
          throw std::runtime_error("holding " + std::to_string(tolerance) +
                                   " mm would need a pole per point, which is interpolation rather than a fit");
        }
        NCollection_Array1<double> knots(1, spans + 1);
        for (int i = 1; i <= spans + 1; ++i) {
          knots.SetValue(i, double(i - 1) / spans);
        }
        // The fitter's own tolerance is set out of reach so it keeps its one
        // least-squares answer; whether that answer holds is measured below.
        AppDef_BSplineCompute fit(params, 3, 3, 1e100, 1e100, 0, false, true);
        fit.SetKnots(knots);
        fit.SetContinuity(2);
        fit.SetConstraints(ends, ends);
        fit.Perform(line);
        if (!fit.IsAllApproximated()) {
          throw std::runtime_error("the least squares on " + std::to_string(spans) + " spans did not solve");
        }
        const AppParCurves_MultiBSpCurve& result = fit.Value();
        NCollection_Array1<gp_Pnt> poles(1, result.NbPoles());
        result.Curve(1, poles);
        curve = new Geom_BSplineCurve(poles, result.Knots(), result.Multiplicities(), result.Degree());
        const double first = curve->FirstParameter();
        const double last = curve->LastParameter();
        deviation_ = 0.0;
        for (const gp_Pnt& p : given) {
          deviation_ = std::max(deviation_, parcad_distance_to_curve(p, curve, first, last));
        }
        if (deviation_ <= tolerance) {
          break;
        }
      }

      const double first = curve->FirstParameter();
      const double last = curve->LastParameter();
      poles_ = curve->NbPoles();
      degree_ = curve->Degree();
      // Dense samples of the curve, several per span between two points,
      // for the caller to check the loops a fit can make between them.
      const int per_span = 8;
      const int spans = count - 1;
      samples_.reserve(static_cast<size_t>(spans * per_span + 1) * 3);
      for (int s = 0; s <= spans * per_span; ++s) {
        const gp_Pnt at = curve->Value(first + (last - first) * s / (spans * per_span));
        samples_.push_back(at.X());
        samples_.push_back(at.Y());
        samples_.push_back(at.Z());
      }
      curve_ = curve;
      BRepBuilderAPI_MakeEdge make_edge(curve);
      if (!make_edge.IsDone()) {
        throw std::runtime_error("the fitted curve could not be made into an edge");
      }
      edge_ = make_edge.Edge();
    } catch (const Standard_Failure& raised) {
      // An OCCT raise often carries no text; its type is the only clue.
      const char* what = raised.GetMessageString();
      std::string message = what ? what : "";
      if (message.empty()) {
        message = "the kernel raised ";
        message += typeid(raised).name();
      }
      throw std::runtime_error(message);
    }
  }

  std::unique_ptr<TopoDS_Edge> edge() const { return std::unique_ptr<TopoDS_Edge>(new TopoDS_Edge(edge_)); }
  double deviation() const { return deviation_; }
  int poles() const { return poles_; }
  int degree() const { return degree_; }
  // The fitted curve itself: its poles as x, y, z triples, and its full knot
  // vector, each knot repeated by its multiplicity. Empty when periodic.
  rust::Vec<double> curve_poles() const {
    rust::Vec<double> out;
    if (curve_.IsNull() || curve_->IsPeriodic()) {
      return out;
    }
    for (int i = 1; i <= curve_->NbPoles(); ++i) {
      const gp_Pnt& p = curve_->Pole(i);
      out.push_back(p.X());
      out.push_back(p.Y());
      out.push_back(p.Z());
    }
    return out;
  }
  rust::Vec<double> curve_knots() const {
    rust::Vec<double> out;
    if (curve_.IsNull() || curve_->IsPeriodic()) {
      return out;
    }
    for (int i = 1; i <= curve_->NbKnots(); ++i) {
      for (int k = 0; k < curve_->Multiplicity(i); ++k) {
        out.push_back(curve_->Knot(i));
      }
    }
    return out;
  }
  rust::Vec<double> samples() const {
    rust::Vec<double> out;
    out.reserve(samples_.size());
    for (double v : samples_) {
      out.push_back(v);
    }
    return out;
  }

 private:
  TopoDS_Edge edge_;
  Handle(Geom_BSplineCurve) curve_;
  double deviation_ = 0.0;
  int poles_ = 0;
  int degree_ = 0;
  std::vector<double> samples_;
};

inline std::unique_ptr<ParcadFit> parcad_fit(rust::Slice<const double> points, double tolerance,
                                             bool closed) {
  return std::unique_ptr<ParcadFit>(new ParcadFit(points, tolerance, closed));
}

// The edges of a wire in the order it runs through them, each oriented the
// way the wire traverses it.
inline std::vector<TopoDS_Edge> parcad_ordered_edges(const TopoDS_Wire& wire) {
  std::vector<TopoDS_Edge> out;
  for (BRepTools_WireExplorer it(wire); it.More(); it.Next()) {
    out.push_back(it.Current());
  }
  if (out.empty()) {
    throw std::runtime_error("the wire has no edges");
  }
  return out;
}

// Where an oriented edge starts, and which way it heads from there.
inline void parcad_edge_start(const TopoDS_Edge& edge, gp_Pnt& at, gp_Vec& heading) {
  double first = 0.0;
  double last = 0.0;
  Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
  if (curve.IsNull()) {
    throw std::runtime_error("an edge of the inset carries no 3D curve");
  }
  if (edge.Orientation() == TopAbs_REVERSED) {
    curve->D1(last, at, heading);
    heading.Reverse();
  } else {
    curve->D1(first, at, heading);
  }
}

// Where an oriented edge ends, and which way it was heading when it got there.
inline void parcad_edge_end(const TopoDS_Edge& edge, gp_Pnt& at, gp_Vec& heading) {
  double first = 0.0;
  double last = 0.0;
  Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
  if (curve.IsNull()) {
    throw std::runtime_error("an edge of the outline carries no 3D curve");
  }
  if (edge.Orientation() == TopAbs_REVERSED) {
    curve->D1(first, at, heading);
    heading.Reverse();
  } else {
    curve->D1(last, at, heading);
  }
}

// The inset's edges begun at the corner nearest where `outline` begins and
// run the way the outline runs. A loft pairs sections by their first vertex
// and direction, taken literally, so an offset that starts wherever the
// builder left it would pair a wall with a twist.
inline std::vector<TopoDS_Edge> parcad_aligned_edges(const TopoDS_Wire& inset,
                                                     const TopoDS_Wire& outline) {
  gp_Pnt origin;
  gp_Vec heading;
  parcad_edge_start(parcad_ordered_edges(outline).front(), origin, heading);
  std::vector<TopoDS_Edge> edges = parcad_ordered_edges(inset);
  gp_Pnt at;
  gp_Vec along;
  parcad_edge_start(edges.front(), at, along);
  if (along.Dot(heading) < 0.0) {
    std::reverse(edges.begin(), edges.end());
    for (TopoDS_Edge& edge : edges) {
      edge.Reverse();
    }
  }
  size_t nearest = 0;
  double best = std::numeric_limits<double>::infinity();
  for (size_t i = 0; i < edges.size(); ++i) {
    parcad_edge_start(edges[i], at, along);
    const double d = at.Distance(origin);
    if (d < best) {
      best = d;
      nearest = i;
    }
  }
  std::rotate(edges.begin(), edges.begin() + static_cast<std::ptrdiff_t>(nearest), edges.end());
  return edges;
}

// One closed edge with the geometry of a whole wire: every edge's curve as a
// B-spline, concatenated in wire order, then begun at the point nearest
// where `outline` begins. A B-spline may be C0 at a knot, so a corner the
// wire had is a corner the edge has.
inline TopoDS_Wire parcad_one_edge(const TopoDS_Wire& inset, const TopoDS_Wire& outline) {
  GeomConvert_CompCurveToBSplineCurve joined;
  for (const TopoDS_Edge& edge : parcad_aligned_edges(inset, outline)) {
    double first = 0.0;
    double last = 0.0;
    Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
    if (curve.IsNull()) {
      throw std::runtime_error("an edge of the inset carries no 3D curve");
    }
    Handle(Geom_BSplineCurve) piece =
        GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(curve, first, last));
    if (edge.Orientation() == TopAbs_REVERSED) {
      piece->Reverse();
    }
    if (!joined.Add(piece, 1e-6, true, true, 0)) {
      throw std::runtime_error("the inset's edges do not meet end to end");
    }
  }
  Handle(Geom_BSplineCurve) curve = joined.BSplineCurve();

  gp_Pnt origin;
  gp_Vec heading;
  parcad_edge_start(parcad_ordered_edges(outline).front(), origin, heading);
  const double first = curve->FirstParameter();
  const double last = curve->LastParameter();
  {
    double distance = 0.0;
    const double u = parcad_nearest_on_curve(origin, curve, first, last, distance);
    const double slack = 1e-6 * (last - first);
    if (u - first > slack && last - u > slack) {
      Handle(Geom_BSplineCurve) tail = Handle(Geom_BSplineCurve)::DownCast(curve->Copy());
      Handle(Geom_BSplineCurve) head = Handle(Geom_BSplineCurve)::DownCast(curve->Copy());
      tail->Segment(u, last);
      head->Segment(first, u);
      GeomConvert_CompCurveToBSplineCurve reset(tail);
      if (!reset.Add(head, 1e-6, true, true, 0)) {
        throw std::runtime_error("the inset curve could not be begun at the outline's start");
      }
      curve = reset.BSplineCurve();
    }
  }

  // The joined pieces meet within their join tolerance, not to the bit, and
  // an edge whose ends differ by a micron is an open edge to the loft that
  // skins it. Closing it on its own start pole is the guard's business to
  // measure afterwards.
  curve->SetPole(curve->NbPoles(), curve->Pole(1));
  BRepBuilderAPI_MakeEdge make_edge(curve);
  if (!make_edge.IsDone()) {
    throw std::runtime_error("the joined inset curve could not be made into an edge");
  }
  BRepBuilderAPI_MakeWire make_wire(make_edge.Edge());
  if (!make_wire.IsDone()) {
    throw std::runtime_error("the joined inset edge could not be made into a wire");
  }
  return make_wire.Wire();
}

// The edge with an offset curve written out as the B-spline it is within
// `tolerance`, between the same vertices. The offset builder leaves a
// Geom_OffsetCurve beside its exact image on the builder's own plane; joined
// to an edge that lacks that image, the wire is laid on a new plane, onto
// which ProjLib was measured to put an offset curve 0.0068 mm off, far enough
// for neighbours to cross. A B-spline's poles go onto a plane exactly.
inline std::unique_ptr<TopoDS_Edge> parcad_edge_written_out(const TopoDS_Edge& edge, double tolerance) {
  double first = 0.0;
  double last = 0.0;
  Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
  if (curve.IsNull()) {
    throw std::runtime_error("the edge carries no 3D curve");
  }
  double error = 0.0;
  if (curve->IsKind(STANDARD_TYPE(Geom_OffsetCurve))) {
    GeomConvert_ApproxCurve written(new Geom_TrimmedCurve(curve, first, last), tolerance, GeomAbs_C2, 200, 14);
    if (!written.HasResult() || written.MaxError() > tolerance) {
      throw std::runtime_error("an offset curve could not be written as a B-spline within " + std::to_string(tolerance) +
                               " mm");
    }
    error = written.MaxError();
    curve = written.Curve();
    first = curve->FirstParameter();
    last = curve->LastParameter();
  }
  TopoDS_Vertex begins;
  TopoDS_Vertex ends;
  TopExp::Vertices(TopoDS::Edge(edge.Oriented(TopAbs_FORWARD)), begins, ends);
  BRep_Builder builder;
  TopoDS_Edge result;
  builder.MakeEdge(result, curve, std::max(error, BRep_Tool::Tolerance(edge)));
  builder.Add(result, begins.Oriented(TopAbs_FORWARD));
  builder.Add(result, ends.Oriented(TopAbs_REVERSED));
  builder.Range(result, first, last);
  result.Orientation(edge.Orientation());
  for (const TopoDS_Vertex& vertex : {begins, ends}) {
    builder.UpdateVertex(vertex, BRep_Tool::Tolerance(result));
  }
  return std::unique_ptr<TopoDS_Edge>(new TopoDS_Edge(result));
}

// The wire round the `index`th hole of a face, null past the last.
inline std::unique_ptr<TopoDS_Wire> parcad_hole_wire(const TopoDS_Face& face, int index) {
  const TopoDS_Wire outer = BRepTools::OuterWire(face);
  for (TopExp_Explorer it(face, TopAbs_WIRE); it.More(); it.Next()) {
    if (!it.Current().IsSame(outer) && index-- == 0) {
      return std::unique_ptr<TopoDS_Wire>(new TopoDS_Wire(TopoDS::Wire(it.Current())));
    }
  }
  return nullptr;
}

// The inset's edges rewired to begin and run as the outline does.
inline TopoDS_Wire parcad_aligned_wire(const TopoDS_Wire& inset, const TopoDS_Wire& outline) {
  BRepBuilderAPI_MakeWire make_wire;
  for (const TopoDS_Edge& edge : parcad_aligned_edges(inset, outline)) {
    make_wire.Add(edge);
  }
  if (!make_wire.IsDone()) {
    throw std::runtime_error("the inset's edges could not be rewired in the outline's order");
  }
  return make_wire.Wire();
}

// Twice the area a closed planar wire encloses, as the vector along the
// normal its edges run anticlockwise about: Green's theorem over dense
// samples of its edges in wire order, in whatever plane the wire lies. Not
// BRepGProp::SurfaceProperties: on a planar face bounded by a wavy B-spline
// that integral read 8488 mm² where the curve's own samples enclose 8835
// (docs/GOTCHAS.md, "The volume integral misreads a wavy B-spline wall"), and
// a guard built on it refused a good inset for growing.
inline gp_Vec parcad_sampled_area_vector(const TopoDS_Wire& wire) {
  gp_XYZ twice;
  bool have_first = false;
  gp_Pnt first_point;
  gp_Pnt previous;
  for (BRepTools_WireExplorer it(wire); it.More(); it.Next()) {
    const TopoDS_Edge& edge = it.Current();
    double first = 0.0;
    double last = 0.0;
    Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
    if (curve.IsNull()) {
      continue;
    }
    const int samples = parcad_samples_along(curve);
    const bool reversed = edge.Orientation() == TopAbs_REVERSED;
    for (int s = 0; s <= samples; ++s) {
      const double along = reversed ? double(samples - s) / samples : double(s) / samples;
      const gp_Pnt at = curve->Value(first + (last - first) * along);
      if (!have_first) {
        first_point = at;
        have_first = true;
      } else {
        twice += previous.XYZ() ^ at.XYZ();
      }
      previous = at;
    }
  }
  if (have_first) {
    twice += previous.XYZ() ^ first_point.XYZ();
  }
  return gp_Vec(twice);
}

inline double parcad_sampled_area(const TopoDS_Wire& wire) {
  return parcad_sampled_area_vector(wire).Magnitude() / 2.0;
}

// Where one edge of a closed wire ends and the next begins, and how the wire
// turns there: `turn` is the angle between the two tangents, `inward` says
// it turns toward the inside — the valley an intersection join puts a corner
// in — and `inside` are the unit normals of the two tangent lines pointing
// into the wire, the arriving edge's first. `normal` is the one the wire
// runs anticlockwise about.
struct ParcadCorner {
  gp_Pnt at;
  double turn = 0.0;
  bool inward = false;
  gp_Vec inside[2];
};

inline std::vector<ParcadCorner> parcad_corners(const TopoDS_Wire& wire, const gp_Dir& normal) {
  const std::vector<TopoDS_Edge> edges = parcad_ordered_edges(wire);
  std::vector<ParcadCorner> corners;
  for (size_t i = 0; i < edges.size(); ++i) {
    gp_Pnt at;
    gp_Pnt next_begins;
    gp_Vec arriving;
    gp_Vec leaving;
    parcad_edge_end(edges[i], at, arriving);
    parcad_edge_start(edges[(i + 1) % edges.size()], next_begins, leaving);
    ParcadCorner corner;
    corner.at = at;
    corner.turn = std::atan2((arriving ^ leaving).Magnitude(), arriving.Dot(leaving));
    corner.inward = (arriving ^ leaving).Dot(normal) < 0.0;
    corner.inside[0] = gp_Vec(normal) ^ arriving.Normalized();
    corner.inside[1] = gp_Vec(normal) ^ leaving.Normalized();
    corners.push_back(corner);
  }
  return corners;
}

// A candidate inset of `outline` measured against it, point by point. Every
// point of the inset should lie `distance` from the outline, within
// `tolerance`, with one exception: where the outline turns inward by θ the
// two offsets meet on the bisector, `distance / cos(θ/2)` from that corner
// rather than `distance` — the wall thickens into the valley. A point is in
// such a valley when it lies `distance` from the tangent line of one of the
// corner's two edges, on the inside, and no further than that from the
// corner. `short` is the most any point falls inside the distance (a fold, a
// wall thinner than asked), `excess` the most any point lies beyond it with
// no valley to explain it (a dropped stretch), `valley` the furthest a point
// in a valley is from its corner, each with the point it was measured at. The
// two areas say which way the inset went. A `distance` under zero steps
// outward: the same rule with outside and outward corners for inside and
// inward ones.
class ParcadInsetMeasure {
 public:
  ParcadInsetMeasure() = default;

  ParcadInsetMeasure(const TopoDS_Wire& outline, const TopoDS_Wire& inset, double stepped_in, double tolerance) {
    const bool outward = stepped_in < 0.0;
    const double side = outward ? -1.0 : 1.0;
    const double distance = std::abs(stepped_in);
    try {
      const gp_Vec outline_area = parcad_sampled_area_vector(outline);
      outline_area_ = outline_area.Magnitude() / 2.0;
      if (outline_area_ <= 0.0) {
        throw std::runtime_error("the outline encloses no area");
      }
      const std::vector<ParcadCorner> corners = parcad_corners(outline, gp_Dir(outline_area));
      area_ = parcad_sampled_area(inset);

      const ParcadSampledWire sampled(outline);
      for (TopExp_Explorer it(inset, TopAbs_EDGE); it.More(); it.Next()) {
        double first = 0.0;
        double last = 0.0;
        Handle(Geom_Curve) curve = BRep_Tool::Curve(TopoDS::Edge(it.Current()), first, last);
        if (curve.IsNull()) {
          throw std::runtime_error("an edge of the inset carries no 3D curve");
        }
        // A sample every millimetre, and the ends, which is where a valley's
        // corner and a fold's crossing are: a dip in the distance narrower than
        // the spacing is the only thing this cannot see.
        const double length = GCPnts_AbscissaPoint::Length(GeomAdaptor_Curve(curve, first, last));
        const int samples = std::min(2048, std::max(parcad_samples_along(curve), int(std::ceil(length))));
        for (int s = 0; s <= samples; ++s) {
          const gp_Pnt p = curve->Value(first + (last - first) * s / samples);
          const double measured = sampled.distance(p);
          if (measured < distance - short_) {
            short_ = distance - measured;
            short_at_ = p;
            continue;
          }
          if (measured <= distance + tolerance) {
            continue;
          }
          double from_corner = std::numeric_limits<double>::infinity();
          for (const ParcadCorner& corner : corners) {
            if (corner.inward == outward) {
              continue;
            }
            const gp_Vec away(corner.at, p);
            const bool on_an_offset_line = std::abs(side * away.Dot(corner.inside[0]) - distance) <= tolerance ||
                                           std::abs(side * away.Dot(corner.inside[1]) - distance) <= tolerance;
            if (on_an_offset_line && away.Magnitude() <= distance / std::cos(corner.turn / 2.0) + tolerance) {
              from_corner = std::min(from_corner, away.Magnitude());
            }
          }
          if (from_corner < std::numeric_limits<double>::infinity()) {
            if (from_corner > valley_) {
              valley_ = from_corner;
              valley_at_ = p;
            }
          } else if (measured - distance > excess_) {
            excess_ = measured - distance;
            excess_at_ = p;
          }
        }
      }
      look_for_what_was_dropped(outline, inset, sampled, corners, gp_Dir(outline_area), side * distance);
      for (TopExp_Explorer it(inset, TopAbs_EDGE); it.More(); it.Next()) {
        double first = 0.0;
        double last = 0.0;
        Handle(Geom_BSplineCurve) spline =
            Handle(Geom_BSplineCurve)::DownCast(BRep_Tool::Curve(TopoDS::Edge(it.Current()), first, last));
        if (!spline.IsNull()) {
          poles_ += spline->NbPoles();
        }
      }
    } catch (const Standard_Failure& raised) {
      throw std::runtime_error(std::string("measuring the inset against its outline raised: ") + raised.what());
    }
  }

  double short_mm() const { return short_; }
  std::array<double, 3> short_at() const { return parcad_xyz(short_at_); }
  double excess_mm() const { return excess_; }
  std::array<double, 3> excess_at() const { return parcad_xyz(excess_at_); }
  double valley_mm() const { return valley_; }
  std::array<double, 3> valley_at() const { return parcad_xyz(valley_at_); }
  double dropped_mm() const { return dropped_; }
  std::array<double, 3> dropped_at() const { return parcad_xyz(dropped_at_); }
  int poles() const { return poles_; }
  double area() const { return area_; }
  double outline_area() const { return outline_area_; }

 private:
  // Each point of the outline stepped along its own normal is on the inset,
  // unless another stretch of the outline is nearer to it or it lies under the
  // corner two offsets were extended to. One that is not is a stretch the offset
  // builder dropped: it returns one wire where a closed neck leaves a second loop.
  void look_for_what_was_dropped(const TopoDS_Wire& outline, const TopoDS_Wire& inset, const ParcadSampledWire& sampled,
                                 const std::vector<ParcadCorner>& corners, const gp_Dir& normal, double inward) {
    const double distance = std::abs(inward);
    const ParcadSampledWire built(inset);
    for (const TopoDS_Edge& edge : parcad_ordered_edges(outline)) {
      double first = 0.0;
      double last = 0.0;
      Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
      if (curve.IsNull()) continue;
      const int samples = parcad_samples_along(curve);
      for (int s = 1; s < samples; ++s) {
        gp_Pnt at;
        gp_Vec along;
        curve->D1(first + (last - first) * s / samples, at, along);
        if (along.Magnitude() <= gp::Resolution()) continue;
        if (edge.Orientation() == TopAbs_REVERSED) along.Reverse();
        const gp_Pnt stepped = at.Translated((gp_Vec(normal) ^ along.Normalized()) * inward);
        const bool under_a_corner = std::any_of(corners.begin(), corners.end(), [&](const ParcadCorner& corner) {
          return corner.inward == (inward > 0.0) &&
                 stepped.Distance(corner.at) <= distance / std::cos(corner.turn / 2.0) + Precision::Confusion();
        });
        if (under_a_corner || sampled.distance(stepped) < distance - 1e-5) continue;
        const double away = built.distance(stepped);
        if (away > dropped_) {
          dropped_ = away;
          dropped_at_ = stepped;
        }
      }
    }
  }

  static std::array<double, 3> parcad_xyz(const gp_Pnt& p) { return {p.X(), p.Y(), p.Z()}; }

  double short_ = 0.0;
  gp_Pnt short_at_;
  double excess_ = 0.0;
  gp_Pnt excess_at_;
  double valley_ = 0.0;
  gp_Pnt valley_at_;
  double dropped_ = 0.0;
  gp_Pnt dropped_at_;
  double area_ = 0.0;
  double outline_area_ = 0.0;
  int poles_ = 0;
};

inline std::unique_ptr<ParcadInsetMeasure> parcad_measure_inset(const TopoDS_Wire& outline, const TopoDS_Wire& inset,
                                                                double distance, double tolerance) {
  return std::unique_ptr<ParcadInsetMeasure>(new ParcadInsetMeasure(outline, inset, distance, tolerance));
}

// How stepping an outline inward ended: built, or one of the three ways the
// offset builder has of leaving nothing to measure.
enum class ParcadInsetOutcome : int { Built = 0, NothingLeft = 1, Split = 2, NotBuilt = 3 };

// The circle an outline of one edge runs once round, null where it is
// anything else.
inline Handle(Geom_Circle) parcad_whole_circle(const TopoDS_Edge& edge) {
  double first = 0.0;
  double last = 0.0;
  Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
  while (!curve.IsNull() && curve->IsKind(STANDARD_TYPE(Geom_TrimmedCurve))) {
    curve = Handle(Geom_TrimmedCurve)::DownCast(curve)->BasisCurve();
  }
  Handle(Geom_Circle) circle = Handle(Geom_Circle)::DownCast(curve);
  if (circle.IsNull() || std::abs(last - first - 2.0 * M_PI) > 1e-9) return nullptr;
  circle = Handle(Geom_Circle)::DownCast(circle->Copy());
  // Begun where the outline begins, as an inset of any other outline is.
  circle->Rotate(circle->Axis(), first);
  return circle;
}

// A closed planar outline stepped inward by `distance` with
// BRepOffsetAPI_MakeOffset (intersection joins, so a corner stays a corner
// and the edge count of a polygon is kept), then measured against the
// outline as `ParcadInsetMeasure` does; stepped outward where `distance` is
// under zero. Loops the offset removed leave
// corners; loops it failed to remove show up as short.
class ParcadInset {
 public:
  ParcadInset(const TopoDS_Wire& outline, double distance, double tolerance) {
    try {
      int outline_edges = 0;
      for (TopExp_Explorer it(outline, TopAbs_EDGE); it.More(); it.Next()) {
        ++outline_edges;
      }
      // The offset builder returns nothing for a loop that is one closed
      // edge, at any distance; the same loop as two edges offsets. So a
      // one-edge outline is split at its middle parameter to be offset, and
      // joined back into one edge afterwards.
      TopoDS_Wire spine = outline;
      if (outline_edges == 1) {
        const TopoDS_Edge whole = TopoDS::Edge(TopExp_Explorer(outline, TopAbs_EDGE).Current());
        double first = 0.0;
        double last = 0.0;
        Handle(Geom_Curve) curve = BRep_Tool::Curve(whole, first, last);
        if (curve.IsNull()) {
          throw std::runtime_error("the outline's edge carries no 3D curve");
        }
        if (Handle(Geom_Circle) circle = parcad_whole_circle(whole); !circle.IsNull()) {
          step_circle(outline, circle, distance, tolerance);
          return;
        }
        const double mid = (first + last) / 2.0;
        BRepBuilderAPI_MakeWire halves(BRepBuilderAPI_MakeEdge(curve, first, mid).Edge(),
                                       BRepBuilderAPI_MakeEdge(curve, mid, last).Edge());
        if (!halves.IsDone()) {
          throw std::runtime_error("the outline could not be split in two to be offset");
        }
        spine = halves.Wire();
      }
      BRepBuilderAPI_MakeFace make_face(spine, true);
      if (!make_face.IsDone()) {
        throw std::runtime_error("the outline is not one closed planar loop");
      }
      const TopoDS_Face face = make_face.Face();

      BRepOffsetAPI_MakeOffset offset(face, GeomAbs_Intersection, false);
      offset.Perform(-distance);
      if (!offset.IsDone()) {
        outcome_ = ParcadInsetOutcome::NotBuilt;
        return;
      }
      std::vector<TopoDS_Wire> wires;
      for (TopExp_Explorer it(offset.Shape(), TopAbs_WIRE); it.More(); it.Next()) {
        wires.push_back(TopoDS::Wire(it.Current()));
      }
      loops_ = static_cast<int>(wires.size());
      if (wires.empty()) {
        outcome_ = ParcadInsetOutcome::NothingLeft;
        return;
      }
      if (wires.size() > 1) {
        outcome_ = ParcadInsetOutcome::Split;
        return;
      }
      TopoDS_Wire inset = outline_edges == 1 ? parcad_one_edge(wires.front(), outline)
                                             : parcad_aligned_wire(wires.front(), outline);

      BRepBuilderAPI_MakeFace inset_face(inset, true);
      if (!inset_face.IsDone()) {
        throw std::runtime_error("the inset is not one closed planar loop");
      }
      measure_ = ParcadInsetMeasure(outline, inset, distance, tolerance);
      wire_ = inset;
      outcome_ = ParcadInsetOutcome::Built;
    } catch (const Standard_Failure& raised) {
      throw std::runtime_error(std::string("stepping the outline inward raised: ") + raised.what());
    }
  }

  int outcome() const { return static_cast<int>(outcome_); }
  int loops() const { return loops_; }
  std::unique_ptr<TopoDS_Wire> wire() const { return std::unique_ptr<TopoDS_Wire>(new TopoDS_Wire(wire_)); }
  std::unique_ptr<ParcadInsetMeasure> measure() const {
    return std::unique_ptr<ParcadInsetMeasure>(new ParcadInsetMeasure(measure_));
  }

 private:
  // A circle stepped in is a circle. Joined from the offset builder's halves it
  // was the same curve as a B-spline, and the wall extruded from that lost a
  // rounded ring whole in one boolean in three (docs/DEV_GOTCHAS.md, "A round piece
  // was stepped in with a spline").
  void step_circle(const TopoDS_Wire& outline, const Handle(Geom_Circle)& circle, double distance, double tolerance) {
    loops_ = 1;
    if (circle->Radius() - distance <= Precision::Confusion()) {
      loops_ = 0;
      outcome_ = ParcadInsetOutcome::NothingLeft;
      return;
    }
    circle->SetRadius(circle->Radius() - distance);
    const TopoDS_Wire stepped = BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(circle).Edge()).Wire();
    wire_ = parcad_aligned_wire(stepped, outline);
    measure_ = ParcadInsetMeasure(outline, wire_, distance, tolerance);
    outcome_ = ParcadInsetOutcome::Built;
  }

  ParcadInsetOutcome outcome_ = ParcadInsetOutcome::NotBuilt;
  int loops_ = 0;
  TopoDS_Wire wire_;
  ParcadInsetMeasure measure_;
};

inline std::unique_ptr<ParcadInset> parcad_inset(const TopoDS_Wire& outline, double distance, double tolerance) {
  return std::unique_ptr<ParcadInset>(new ParcadInset(outline, distance, tolerance));
}

// Planar face in z = const from one outer wire and one or more inner hole wires,
// enforcing exact B-rep containment (every hole strictly inside the outer wire),
// exact pairwise hole disjointness, opposite inner/outer orientations, and exact
// closed-form area conservation.
class ParcadFaceWithHoles {
 public:
  ParcadFaceWithHoles(double z, const TopoDS_Wire& outer) : z_(z), outer_(outer) {}

  void add_hole(const TopoDS_Wire& hole) { holes_.push_back(hole); }

  std::unique_ptr<TopoDS_Face> build() const {
    try {
      const gp_Pln pln(gp_Pnt(0.0, 0.0, z_), gp_Dir(0.0, 0.0, 1.0));
      const LoopInfo outer = prepare_loop(pln, outer_, "outer profile");
      std::vector<LoopInfo> holes;
      holes.reserve(holes_.size());
      for (size_t i = 0; i < holes_.size(); ++i) {
        holes.push_back(prepare_loop(pln, holes_[i], "hole " + std::to_string(i + 1)));
      }

      constexpr double kClearanceTol = 1e-5;
      constexpr double kClassifyTol = 1e-6;

      for (size_t i = 0; i < holes.size(); ++i) {
        BRepExtrema_DistShapeShape dist(outer.ccw, holes[i].ccw);
        if (!dist.IsDone()) {
          throw std::runtime_error("could not measure clearance between outer profile and hole " +
                                   std::to_string(i + 1));
        }
        const double d = dist.Value();
        if (d <= kClearanceTol) {
          char buf[64];
          std::snprintf(buf, sizeof(buf), "%.4f", d);
          throw std::runtime_error("hole " + std::to_string(i + 1) +
                                   " touches or crosses the outer profile boundary (minimum clearance " +
                                   std::string(buf) +
                                   " mm); every hole must lie strictly inside the outer profile");
        }
        BRepClass_FaceClassifier clf(outer.face, holes[i].sample, kClassifyTol);
        if (clf.State() != TopAbs_IN) {
          throw std::runtime_error("hole " + std::to_string(i + 1) +
                                   " lies outside the outer profile; move every hole strictly inside the outer outline");
        }
      }

      for (size_t i = 0; i < holes.size(); ++i) {
        for (size_t j = i + 1; j < holes.size(); ++j) {
          BRepExtrema_DistShapeShape dist(holes[i].ccw, holes[j].ccw);
          if (!dist.IsDone()) {
            throw std::runtime_error("could not measure separation between hole " +
                                     std::to_string(i + 1) + " and hole " + std::to_string(j + 1));
          }
          const double d = dist.Value();
          if (d <= kClearanceTol) {
            char buf[64];
            std::snprintf(buf, sizeof(buf), "%.4f", d);
            throw std::runtime_error("hole " + std::to_string(i + 1) + " and hole " +
                                     std::to_string(j + 1) + " touch or overlap (minimum distance " +
                                     std::string(buf) + " mm); holes must be strictly separate");
          }
          BRepClass_FaceClassifier clf_ji(holes[i].face, holes[j].sample, kClassifyTol);
          if (clf_ji.State() == TopAbs_IN) {
            throw std::runtime_error("hole " + std::to_string(j + 1) + " lies inside hole " +
                                     std::to_string(i + 1) + " (overlapping holes); holes must be strictly separate");
          }
          BRepClass_FaceClassifier clf_ij(holes[j].face, holes[i].sample, kClassifyTol);
          if (clf_ij.State() == TopAbs_IN) {
            throw std::runtime_error("hole " + std::to_string(i + 1) + " lies inside hole " +
                                     std::to_string(j + 1) + " (overlapping holes); holes must be strictly separate");
          }
        }
      }

      BRepBuilderAPI_MakeFace mf(pln, outer.ccw, true);
      double sum_holes = 0.0;
      for (const LoopInfo& hole : holes) {
        mf.Add(TopoDS::Wire(hole.ccw.Reversed()));
        sum_holes += hole.area;
      }
      if (!mf.IsDone()) {
        throw std::runtime_error("the planar face builder could not cut the holes from the outer profile");
      }
      ShapeFix_Face fix(mf.Face());
      fix.FixOrientation();
      fix.Perform();
      TopoDS_Face result = fix.Face();
      if (result.Orientation() == TopAbs_REVERSED) {
        result.Reverse();
      }

      GProp_GProps props;
      BRepGProp::SurfaceProperties(result, props);
      const double actual = std::abs(props.Mass());
      const double expected = outer.area - sum_holes;
      if (!(expected > 0.0) || std::abs(actual - expected) > expected * 1e-3 + 1e-4) {
        char buf[128];
        std::snprintf(buf, sizeof(buf),
                      "holed face area %.4f mm^2 disagrees with expected %.4f mm^2 (outer %.4f - holes %.4f)",
                      actual, expected, outer.area, sum_holes);
        throw std::runtime_error(buf);
      }
      return std::unique_ptr<TopoDS_Face>(new TopoDS_Face(result));
    } catch (const Standard_Failure& raised) {
      throw std::runtime_error(std::string("building planar face with holes raised: ") + raised.what());
    }
  }

 private:
  struct LoopInfo {
    TopoDS_Face face;
    TopoDS_Wire ccw;
    double area = 0.0;
    gp_Pnt sample;
  };

  TopoDS_Wire orient_ccw(const gp_Pln& pln, const TopoDS_Wire& raw) const {
    Bnd_Box box;
    BRepBndLib::Add(raw, box);
    double x0 = 0.0, y0 = 0.0, z0 = 0.0, x1 = 0.0, y1 = 0.0, z1 = 0.0;
    box.Get(x0, y0, z0, x1, y1, z1);
    const gp_Pnt outside(x1 + 1000.0, y1 + 1000.0, z_);
    BRepBuilderAPI_MakeFace test(pln, raw, false);
    if (test.IsDone()) {
      BRepClass_FaceClassifier clf(test.Face(), outside, 1e-6);
      if (clf.State() == TopAbs_IN) {
        return TopoDS::Wire(raw.Reversed());
      }
      return raw;
    }
    BRepBuilderAPI_MakeFace fallback(pln, raw, true);
    if (!fallback.IsDone()) {
      return raw;
    }
    return BRepTools::OuterWire(fallback.Face());
  }

  LoopInfo prepare_loop(const gp_Pln& pln, const TopoDS_Wire& raw, const std::string& label) const {
    TopoDS_Wire ccw = orient_ccw(pln, raw);
    BRepBuilderAPI_MakeFace mk(pln, ccw, true);
    if (!mk.IsDone()) {
      throw std::runtime_error("the " + label + " does not bound a valid planar face");
    }
    ShapeFix_Face fix(mk.Face());
    fix.FixOrientation();
    fix.Perform();
    TopoDS_Face face = fix.Face();
    if (face.Orientation() == TopAbs_REVERSED) {
      face.Reverse();
    }
    ccw = orient_ccw(pln, BRepTools::OuterWire(face));
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    const double area = std::abs(props.Mass());
    if (!(std::isfinite(area) && area > 1e-9)) {
      throw std::runtime_error("the " + label + " encloses zero area");
    }
    gp_Pnt sample(0.0, 0.0, z_);
    bool found = false;
    for (TopExp_Explorer it(ccw, TopAbs_EDGE); it.More(); it.Next()) {
      const TopoDS_Edge edge = TopoDS::Edge(it.Current());
      BRepAdaptor_Curve curve(edge);
      const double u0 = curve.FirstParameter();
      const double u1 = curve.LastParameter();
      if (std::isfinite(u0) && std::isfinite(u1) && std::abs(u1 - u0) > 1e-12) {
        sample = curve.Value(0.5 * (u0 + u1));
        found = true;
        break;
      }
    }
    if (!found) {
      throw std::runtime_error("the " + label + " has no non-degenerate edges");
    }
    return LoopInfo{face, ccw, area, sample};
  }

  double z_;
  TopoDS_Wire outer_;
  std::vector<TopoDS_Wire> holes_;
};

inline std::unique_ptr<ParcadFaceWithHoles> parcad_face_with_holes(double z, const TopoDS_Wire& outer) {
  return std::unique_ptr<ParcadFaceWithHoles>(new ParcadFaceWithHoles(z, outer));
}
