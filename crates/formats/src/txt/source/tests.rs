use super::*;

fn placed(was: &str, now: &str) -> Vec<Place> {
    let lines = |text: &str| text.split(' ').filter(|line| !line.is_empty()).map(|line| line.to_string().into()).collect::<Vec<_>>();
    places(&lines(was), &lines(now))
}

#[test]
fn a_line_is_found_where_it_stayed_and_a_changed_one_where_it_was() {
    use Place::{Instead, New, Same};
    assert_eq!(placed("a b c", "a b c"), [Same(0), Same(1), Same(2)]);
    assert_eq!(placed("a b c", "a x c"), [Same(0), Instead(1), Same(2)]);
    // The first of three equal ones was changed: the others stay where they were.
    assert_eq!(placed("a a a b", "x a a b"), [Instead(0), Same(1), Same(2), Same(3)]);
    assert_eq!(placed("a b a b a", "a b x b a"), [Same(0), Same(1), Instead(2), Same(3), Same(4)]);
    // One more and one less.
    assert_eq!(placed("a b c", "a x b c"), [Same(0), New, Same(1), Same(2)]);
    assert_eq!(placed("a b c d", "a c d"), [Same(0), Same(2), Same(3)]);
    assert_eq!(placed("a b c d", "x a c y d"), [New, Same(0), Same(2), New, Same(3)]);
    // Two for one: the first takes its place.
    assert_eq!(placed("a b c", "a x y c"), [Same(0), Instead(1), New, Same(2)]);
    // One that was moved is still that one, and one that was copied is there once.
    assert_eq!(placed("a b c d", "b c d a"), [Same(1), Same(2), Same(3), Same(0)]);
    assert_eq!(placed("a b c", "a b c a"), [Same(0), Same(1), Same(2), New]);
    assert_eq!(placed("", "a"), [New]);
    assert_eq!(placed("a", ""), []);
}

/// Whatever was changed: each line of the file has one place at most, one that says the same is taken for it
/// as often as there is one, and what stays stays in order.
#[test]
fn every_line_that_is_still_there_is_found_once() {
    let mut seed = 7_u32;
    let mut next = |below: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % below
    };
    for _ in 0..3_000 {
        let letters = 1 + next(12);
        let mut some = |most: u32| (0..next(most)).map(|_| Cow::from(next(letters).to_string())).collect::<Vec<Cow<str>>>();
        let (was, now) = (some(24), some(24));
        let places = places(&was, &now);
        assert_eq!(places.len(), now.len());
        let mut taken: Vec<usize> = places.iter().filter_map(|place| place.line()).collect();
        let found = taken.len();
        taken.sort_unstable();
        taken.dedup();
        assert_eq!(taken.len(), found, "{was:?} {now:?} {places:?}");
        let same = |place: &Place| matches!(place, Place::Same(_));
        assert!(
            places.iter().zip(&now).all(|(place, now)| place.line().is_none_or(|line| (was[line] == *now) == same(place))),
            "{was:?} {now:?} {places:?}"
        );
        let count = |of: &[Cow<str>], what: &Cow<str>| of.iter().filter(|line| *line == what).count();
        let mut all: Vec<_> = now.clone();
        all.sort_unstable();
        all.dedup();
        assert_eq!(places.iter().filter(|place| same(place)).count(), all.iter().map(|line| count(&was, line).min(count(&now, line))).sum::<usize>());
    }
}

/// A large file whose halves changed places, and one made to be parted again and again, take no time.
#[test]
fn large_files_are_compared_in_a_moment() {
    let lines = |of: &mut dyn Iterator<Item = usize>| of.map(|line| Cow::from(line.to_string())).collect::<Vec<Cow<str>>>();
    let count = 60_000;
    let began = std::time::Instant::now();
    let was = lines(&mut (0..count).map(|at| usize::from(at >= count / 2)));
    let now = lines(&mut (0..count).map(|at| usize::from(at < count / 2)));
    let moved = places(&was, &now).iter().filter(|place| !matches!(place, Place::Same(_))).count();
    assert_eq!(moved, 0);
    // Each number is there once only between the two before it.
    let nested = |shift: usize| (0..count / 2).map(move |at| (at + shift) / 2).chain((0..count / 2).rev());
    let (was, now) = (lines(&mut nested(0)), lines(&mut nested(1)));
    assert_eq!(places(&was, &now).len(), count);
    assert!(cfg!(coverage) || began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}
