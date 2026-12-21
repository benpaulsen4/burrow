//! Byte ranges: coalescing hits and excluded spans into sorted, disjoint runs.

use std::ops::Range;

/// `ranges` sorted, with overlapping ones joined and empty ones dropped.
/// Ranges that only touch (`0..3` and `3..5`) join when `join_touching`.
pub(crate) fn merge_ranges<T: Ord + Copy>(
    mut ranges: Vec<Range<T>>,
    join_touching: bool,
) -> Vec<Range<T>> {
    ranges.retain(|r| r.start < r.end);
    ranges.sort_unstable_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<T>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start < last.end || (join_touching && r.start == last.end) => {
                last.end = last.end.max(r.end);
            }
            _ => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The merge of `ranges` as `(start, end)` pairs.
    fn merged(ranges: &[(usize, usize)], join_touching: bool) -> Vec<(usize, usize)> {
        let ranges = ranges.iter().map(|&(a, b)| a..b).collect();
        merge_ranges(ranges, join_touching)
            .into_iter()
            .map(|r| (r.start, r.end))
            .collect()
    }

    #[test]
    fn sorts_and_joins_overlapping_ranges() {
        for join_touching in [true, false] {
            assert_eq!(
                merged(&[(8, 12), (0, 3), (2, 5)], join_touching),
                [(0, 5), (8, 12)]
            );
        }
    }

    #[test]
    fn a_range_inside_another_disappears() {
        assert_eq!(merged(&[(0, 10), (2, 4)], false), [(0, 10)]);
        assert_eq!(merged(&[(2, 4), (0, 10)], true), [(0, 10)]);
    }

    #[test]
    fn touching_ranges_join_only_when_asked() {
        assert_eq!(merged(&[(0, 3), (3, 5)], true), [(0, 5)]);
        assert_eq!(merged(&[(3, 5), (0, 3)], false), [(0, 3), (3, 5)]);
    }

    #[test]
    fn ranges_with_a_gap_stay_apart_either_way() {
        for join_touching in [true, false] {
            assert_eq!(merged(&[(0, 3), (4, 5)], join_touching), [(0, 3), (4, 5)]);
        }
    }

    #[test]
    fn empty_ranges_are_dropped_either_way() {
        for join_touching in [true, false] {
            assert_eq!(
                merged(&[(5, 5), (0, 3), (3, 3), (9, 9)], join_touching),
                [(0, 3)]
            );
            assert!(merged(&[(2, 2)], join_touching).is_empty());
        }
    }

    #[test]
    fn nothing_in_nothing_out() {
        assert!(merged(&[], true).is_empty());
        assert!(merged(&[], false).is_empty());
    }

    #[test]
    fn equal_ranges_collapse() {
        assert_eq!(merged(&[(1, 4), (1, 4), (1, 4)], false), [(1, 4)]);
    }
}
