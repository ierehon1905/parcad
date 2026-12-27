//! How a part's bodies stand to each other, two at a time.

use super::{Fitted, MeasureCache};
use crate::backend;
use crate::protocol::{about, breadcrumb, BodyFit, Exactly, Response};
use crate::threads::{at_once, side_by_side};
use anyhow::{anyhow, Result};
use opencascade::primitives::Shape;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// How far into the body pairs the measure cache does not hold a reply goes.
#[derive(Clone, Copy)]
pub(super) enum Reach {
    All,
    Held,
    /// Starts no pair after this instant.
    Before(Instant),
    /// Starts no pair after this instant but the first.
    Until(Instant),
}

impl Reach {
    /// Whether another pair is started, `fitted` having been already.
    fn starts(self, fitted: usize) -> bool {
        match self {
            Reach::All => true,
            Reach::Held => false,
            Reach::Before(deadline) => Instant::now() < deadline,
            // At least one, so a slice shorter than any pair still gets through them.
            Reach::Until(deadline) => fitted == 0 || Instant::now() < deadline,
        }
    }

    /// Whether another is started beside others, where it takes several times
    /// as long: only while as much time is left as went by `since` the first,
    /// so what is under way at the deadline outlasted all that was done.
    fn starts_beside(self, since: Instant) -> bool {
        match self {
            Reach::All => true,
            Reach::Held => false,
            Reach::Before(deadline) | Reach::Until(deadline) => Instant::now() + since.elapsed() < deadline,
        }
    }
}

/// The part's settled body pairs in the order a reply lists them, and how
/// many are not settled yet. A pair is settled once measured, or bounded
/// where `exactly` wants no figure for it; absent, every pair is measured.
/// `reach` says how far into the rest this request measures, nearest bound
/// first, side by side unless `one_at_a_time`. The `known` pairs are none of
/// these, unless `exactly` wants one of their bounds measured.
pub(super) fn body_pairs(
    part: &backend::BuiltPart,
    doc: &parcad_core::graph::Doc,
    measures: &mut MeasureCache,
    reach: Reach,
    known: &[BodyFit],
    exactly: Option<&Exactly>,
    one_at_a_time: bool,
) -> Result<(Vec<BodyFit>, usize), Response> {
    let bodies: Vec<_> = part.bodies.iter().zip(&part.keys).collect();
    let mut outlines = Vec::new();
    if exactly.is_some() {
        for (body, key) in &bodies {
            breadcrumb(&format!("bounding body {}", body.name));
            let outline = measures.outline(&body.name, &body.shape, key).map_err(|e| Response::Error {
                stage: format!("bounding body {}", body.name),
                message: format!("{e:#}"),
            })?;
            outlines.push(outline);
        }
    }
    let pairs: Vec<(usize, usize)> = (0..bodies.len()).flat_map(|i| (i + 1..bodies.len()).map(move |j| (i, j))).collect();
    let shapes = |i: usize| (&bodies[i].0.shape, bodies[i].1);
    let measured = |a: &str, b: &str, (fit, seat): Fitted| BodyFit {
        press_fit: seat.map(|seat| seat.named(a, b)),
        ..BodyFit::measured(a, b, fit)
    };
    let mut fits = Vec::with_capacity(pairs.len());
    let mut held = Vec::with_capacity(pairs.len());
    for &(i, j) in &pairs {
        let (a, b) = (&bodies[i].0.name, &bodies[j].0.name);
        let host_holds = known.iter().find(|fit| fit.a == *a && fit.b == *b);
        held.push(host_holds.is_some());
        fits.push(match host_holds {
            Some(fit) => fit.clone(),
            None => match measures.held(shapes(i), shapes(j)) {
                Some(fit) => measured(a, b, fit),
                None if outlines.is_empty() => BodyFit::bounded(a, b, 0.0),
                None => BodyFit::bounded(a, b, measures.bound(shapes(i), shapes(j), (&outlines[i], &outlines[j]))),
            },
        });
    }

    let every = Exactly::every();
    let exactly = exactly.unwrap_or(&every);
    let reference = |name: &str| part.bodies.iter().any(|body| body.reference && body.name == name);
    let mut fresh = vec![false; fits.len()];
    let mut begun = 0;
    let since = Instant::now();
    loop {
        let sure = exactly.sure(&fits, &reference);
        let pair = |&k: &usize| {
            let (i, j) = pairs[k];
            Pair {
                named: format!("body {} against body {}", bodies[i].0.name, bodies[j].0.name),
                shapes: [&bodies[i].0.shape, &bodies[j].0.shape],
                apart: fits[k].clearance_at_least_mm.is_some_and(|bound| bound > 0.0),
                weight: if outlines.is_empty() { 0 } else { outlines[i].faces_meeting(&outlines[j]) },
            }
        };
        let next: Vec<_> = sure.iter().map(pair).collect();
        let fitted = fit_each(&next, |more| reach.starts(begun + more), || reach.starts_beside(since), one_at_a_time);
        let short = fitted.len() < sure.len();
        begun += fitted.len();
        for (at, fit) in fitted {
            let (i, j) = pairs[sure[at]];
            let fit = fit.map_err(|e| Response::Error { stage: format!("measuring {}", next[at].named), message: format!("{e:#}") })?;
            measures.keep_fit(shapes(i), shapes(j), &fit);
            fits[sure[at]] = measured(&bodies[i].0.name, &bodies[j].0.name, fit);
            fresh[sure[at]] = true;
        }
        if short || sure.is_empty() {
            break;
        }
    }
    // Read from this document each time: a pair the caller holds was measured under another's.
    for seat in fits.iter_mut().filter_map(|fit| fit.press_fit.as_mut()) {
        let prints = doc.bodies().and_then(|named| named.iter().find(|n| n.name == seat.hole)).filter(|n| n.printed());
        seat.axis_along_print = prints.map(|n| {
            let up = n.up();
            seat.runs_along([up.x, up.y, up.z])
        });
    }

    let wanted = exactly.wanted(&fits, &reference);
    let left = wanted.iter().filter(|wanted| **wanted).count();
    let between = fits
        .into_iter()
        .enumerate()
        .filter(|&(k, _)| !wanted[k] && (!held[k] || fresh[k]))
        .map(|(_, fit)| fit)
        .collect();
    Ok((between, left))
}

/// Two bodies to fit, named as a stage and a refusal name them.
struct Pair<'a> {
    named: String,
    shapes: [&'a Shape; 2],
    /// Whether a bound has put the two apart.
    apart: bool,
    /// How much work it looks, against the other pairs.
    weight: usize,
}

impl Pair<'_> {
    /// The fit, on copies no other pair reads: a boolean may widen tolerances
    /// on its arguments in place, so this is the two shapes' alone, whichever
    /// thread takes it and whatever was fitted before.
    fn fit(&self) -> Result<Fitted> {
        about(&self.named, || {
            breadcrumb("measuring the pair");
            let copy = |shape: &Shape| shape.private_copy().map_err(|why| anyhow!("the kernel could not copy a body to measure it: {why}"));
            let [first, second] = [copy(self.shapes[0])?, copy(self.shapes[1])?];
            if self.apart { Ok((backend::fit_apart(&first, &second)?, None)) } else { backend::fit_seated(&first, &second) }
        })
    }
}

/// Each of `pairs` that `starts` lets begin, told how many have, or
/// `starts_beside` beside others, by its place among them and in their order.
///
/// A pair heavier than a core's share of them goes first and alone, and so do
/// all of them where there are fewer than cores. OCCT splits one fit over
/// threads of its own, which beside other pairs are taken: the heaviest would
/// then end long after the rest.
fn fit_each(pairs: &[Pair], starts: impl Fn(usize) -> bool, starts_beside: impl Fn() -> bool + Sync, one_at_a_time: bool) -> Vec<(usize, Result<Fitted>)> {
    struct Read<'a>(&'a [Pair<'a>]);
    // A finished shape is only copied here, and OCCT reads one from many threads: docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn fit(&self, at: usize) -> Result<Fitted> {
            self.0[at].fit()
        }
    }
    let read = Read(pairs);
    let cores = at_once();
    let whole: usize = pairs.iter().map(|pair| pair.weight).sum();
    let heavy = |at: &usize| pairs[*at].weight * cores > whole;
    let (mut first, mut rest): (Vec<_>, Vec<_>) = (0..pairs.len()).partition(heavy);
    if one_at_a_time || rest.len() < cores.max(2) {
        (first, rest) = ((0..pairs.len()).collect(), Vec::new());
    }
    in_order(first, rest, starts, starts_beside, |at| read.fit(at))
}

/// `work` on each place of `alone`, one at a time, then on the `rest` side by
/// side while `starts_beside`, and on what is left of those one at a time
/// again, returned in order. A place after a refused one may be missing and
/// one before it never is for that, so the first refusal here is the one that
/// doing them all one at a time meets.
fn in_order<R: Send>(
    alone: Vec<usize>,
    rest: Vec<usize>,
    starts: impl Fn(usize) -> bool,
    starts_beside: impl Fn() -> bool + Sync,
    work: impl Fn(usize) -> Result<R> + Sync,
) -> Vec<(usize, Result<R>)> {
    let begun = AtomicUsize::new(0);
    let refused = AtomicUsize::new(usize::MAX);
    let given_up = |at: usize| refused.load(Ordering::Relaxed) < at;
    let begin = |at: usize| {
        begun.fetch_add(1, Ordering::Relaxed);
        let done = work(at);
        if done.is_err() {
            refused.fetch_min(at, Ordering::Relaxed);
        }
        (at, done)
    };
    let by_itself = |at: usize| (!given_up(at) && starts(begun.load(Ordering::Relaxed))).then(|| begin(at));
    let beside = |at: usize| if given_up(at) || !starts_beside() { Err(at) } else { Ok(begin(at)) };

    let mut done: Vec<_> = alone.into_iter().filter_map(by_itself).collect();
    let mut left = Vec::new();
    // The last is taken first.
    for tried in side_by_side(rest.into_iter().rev().collect(), beside) {
        match tried {
            Ok(fitted) => done.push(fitted),
            Err(at) => left.push(at),
        }
    }
    left.sort_unstable();
    done.extend(left.into_iter().filter_map(by_itself));
    done.sort_by_key(|(at, _)| *at);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// All one at a time, none, and some after others that go side by side.
    const ALONE: [fn(&usize) -> bool; 3] = [|_| true, |_| false, |at| at % 3 == 0];

    /// The slow second refuses after the quick fourth has: the answer is still
    /// the second's, and nothing before it is missing.
    #[test]
    fn the_first_refusal_is_the_one_met_one_at_a_time() {
        let work = |at: usize| {
            std::thread::sleep(Duration::from_millis(if at == 1 { 30 } else { 1 }));
            if at == 1 || at == 3 { Err(anyhow!("{at}")) } else { Ok(at) }
        };
        for alone in ALONE {
            let (alone, rest) = (0..200).partition(alone);
            let done = in_order(alone, rest, |_| true, || true, work);
            let first = done.iter().find_map(|(at, done)| done.as_ref().err().map(|e| (*at, e.to_string())));
            assert_eq!(first, Some((1, "1".to_string())));
            assert_eq!(done[0].0, 0);
            assert!(done.len() < 200, "work went on after a refusal");
        }
    }

    #[test]
    fn what_may_not_begin_beside_others_is_done_after_them() {
        for alone in ALONE {
            let done = |starts: fn(usize) -> bool, starts_beside: fn() -> bool| {
                let (alone, rest) = (0..50).partition(alone);
                in_order(alone, rest, starts, starts_beside, Ok).into_iter().map(|(at, _)| at).collect::<Vec<_>>()
            };
            assert_eq!(done(|_| true, || false), (0..50).collect::<Vec<_>>());
            assert_eq!(done(|begun| begun == 0, || false).len(), 1, "a slice too short for any still gets through one");
            assert_eq!(done(|begun| begun < 7, || false).len(), 7);
        }
    }

    #[test]
    fn none_begins_beside_others_past_half_the_time() {
        let now = Instant::now();
        let ago = |ms: u64| now.checked_sub(Duration::from_millis(ms)).unwrap();
        let reach = |ms: u64| Reach::Until(now + Duration::from_millis(ms));
        assert!(reach(60_000).starts_beside(ago(1_000)));
        assert!(!reach(60_000).starts_beside(ago(61_000)));
        assert!(!reach(0).starts_beside(now) && reach(0).starts(0) && !reach(0).starts(1));
        assert!(Reach::All.starts_beside(ago(61_000)) && !Reach::Held.starts_beside(now));
    }
}
