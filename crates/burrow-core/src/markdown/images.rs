//! How big to show an image (ED-11).

use super::SizeHint;

/// Space reserved while an image loads, and the size of a placeholder.
pub const PLACEHOLDER: (i32, i32) = (240, 60);

/// The size to show an image at (ED-11): its natural size, or the hinted
/// width (and height, or the natural aspect ratio), capped at the column
/// width and never upscaled past its natural size. `natural` is None while
/// it loads: then the hinted size, or the placeholder. (A missing, failed
/// or remote image is always `PLACEHOLDER`; the caller doesn't ask.)
pub fn display_size(
    natural: Option<(i32, i32)>,
    hint: Option<SizeHint>,
    column: i32,
) -> (i32, i32) {
    let column = column.max(1);
    let Some((nw, nh)) = natural.filter(|(w, h)| *w > 0 && *h > 0) else {
        return match hint {
            Some(SizeHint { width, height }) => {
                let w = (width as i32).min(column);
                (w, height.map_or(PLACEHOLDER.1, |h| h as i32))
            }
            None => PLACEHOLDER,
        };
    };
    let (mut w, mut h) = match hint {
        Some(SizeHint {
            width,
            height: Some(height),
        }) => (width as i32, height as i32),
        Some(SizeHint { width, .. }) => {
            let w = width as i32;
            (w, (nh as i64 * w as i64 / nw as i64) as i32)
        }
        None => (nw, nh),
    };
    // Never upscale, and never wider than the column; keep the ratio.
    for cap in [nw, column] {
        if w > cap {
            h = (h as i64 * cap as i64 / w as i64) as i32;
            w = cap;
        }
    }
    (w.max(1), h.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_size_capped_at_the_column_never_upscaled() {
        assert_eq!(display_size(Some((400, 200)), None, 760), (400, 200));
        assert_eq!(display_size(Some((1520, 400)), None, 760), (760, 200));
        let hint = |w, h| {
            Some(SizeHint {
                width: w,
                height: h,
            })
        };
        assert_eq!(
            display_size(Some((400, 200)), hint(200, None), 760),
            (200, 100)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(800, None), 760),
            (400, 200)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(300, Some(50)), 760),
            (300, 50)
        );
    }

    #[test]
    fn reserves_the_hint_or_the_placeholder_until_loaded() {
        assert_eq!(display_size(None, None, 760), PLACEHOLDER);
        let hint = Some(SizeHint {
            width: 380,
            height: None,
        });
        assert_eq!(display_size(None, hint, 760), (380, 60));
        let hint = Some(SizeHint {
            width: 380,
            height: Some(120),
        });
        assert_eq!(display_size(None, hint, 300), (300, 120));
    }
}
