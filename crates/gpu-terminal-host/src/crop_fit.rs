//! `cropFit.ts`: the grid a host proposes, with the blank columns and rows the program leaves at
//! its left and top added back so the visible area still fits the host.

use crate::contract::Size;

/// The xterm FitAddon's own floors.
const MINIMUM_COLS: i64 = 2;
const MINIMUM_ROWS: i64 = 1;

/// The padding the terminal element draws, which the fit subtracts from its host.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Padding {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// The grid the host's box proposes: `Math.max(min, Math.floor(available / cell))`, the scrollbar
/// width coming off the width while scrollback is on, and `None` while no cell is measured.
pub fn propose(
    host_width: f64,
    host_height: f64,
    cell_width: f64,
    cell_height: f64,
    scrollbar_width: f64,
    padding: Padding,
) -> Option<Size> {
    if cell_width <= 0.0 || cell_height <= 0.0 {
        return None;
    }

    let available_width = (host_width - padding.right - padding.left - scrollbar_width).max(0.0);
    let available_height = (host_height - padding.top - padding.bottom).max(0.0);
    let cols = (available_width / cell_width).floor() as i64;
    let rows = (available_height / cell_height).floor() as i64;

    Some(Size {
        cols: cols.max(MINIMUM_COLS) as u16,
        rows: rows.max(MINIMUM_ROWS) as u16,
    })
}

/// `cropFit.propose`: the host proposal plus the crop, so the terminal grid grows by the blank
/// margins the program leaves.
pub fn propose_with_crop(
    host_width: f64,
    host_height: f64,
    cell_width: f64,
    cell_height: f64,
    scrollbar_width: f64,
    padding: Padding,
    crop: Size,
) -> Option<Size> {
    let proposed = propose(
        host_width,
        host_height,
        cell_width,
        cell_height,
        scrollbar_width,
        padding,
    )?;

    Some(Size {
        cols: proposed.cols.saturating_add(crop.cols),
        rows: proposed.rows.saturating_add(crop.rows),
    })
}

/// `cropFit.fit`: the grid to resize to. With no crop that is the host proposal; with a crop the
/// proposal grows by it. `None` means nothing to do yet (no measured cell).
pub fn fit(
    host_width: f64,
    host_height: f64,
    cell_width: f64,
    cell_height: f64,
    scrollbar_width: f64,
    padding: Padding,
    crop: Size,
) -> Option<Size> {
    if crop.cols == 0 && crop.rows == 0 {
        return propose(
            host_width,
            host_height,
            cell_width,
            cell_height,
            scrollbar_width,
            padding,
        );
    }

    propose_with_crop(
        host_width,
        host_height,
        cell_width,
        cell_height,
        scrollbar_width,
        padding,
        crop,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_PADDING: Padding = Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    #[test]
    fn u7211_a_proposal_floors_the_cells_the_host_fits() {
        assert_eq!(
            propose(800.0, 600.0, 10.0, 20.0, 0.0, NO_PADDING),
            Some(Size { cols: 80, rows: 30 })
        );
        // A fractional leftover floors down.
        assert_eq!(
            propose(805.0, 605.0, 10.0, 20.0, 0.0, NO_PADDING),
            Some(Size { cols: 80, rows: 30 })
        );
    }

    #[test]
    fn u7211_a_proposal_keeps_the_addon_s_minimums() {
        assert_eq!(
            propose(5.0, 5.0, 10.0, 20.0, 0.0, NO_PADDING),
            Some(Size { cols: 2, rows: 1 })
        );
        assert_eq!(
            propose(0.0, 0.0, 10.0, 20.0, 0.0, NO_PADDING),
            Some(Size { cols: 2, rows: 1 })
        );
    }

    #[test]
    fn u7211_a_proposal_needs_a_measured_cell() {
        assert_eq!(propose(800.0, 600.0, 0.0, 20.0, 0.0, NO_PADDING), None);
        assert_eq!(propose(800.0, 600.0, 10.0, 0.0, 0.0, NO_PADDING), None);
    }

    #[test]
    fn u7211_padding_and_the_scrollbar_come_off_the_host() {
        let padding = Padding {
            top: 4.0,
            right: 8.0,
            bottom: 6.0,
            left: 2.0,
        };

        assert_eq!(
            propose(1000.0, 610.0, 10.0, 20.0, 15.0, padding),
            Some(Size { cols: 97, rows: 30 })
        );
    }

    #[test]
    fn u7211_a_crop_grows_the_grid_by_the_margins() {
        let crop = Size { cols: 4, rows: 2 };

        assert_eq!(
            propose_with_crop(800.0, 600.0, 10.0, 20.0, 0.0, NO_PADDING, crop),
            Some(Size { cols: 84, rows: 32 })
        );
        // `fit` only grows the grid while a crop stands.
        assert_eq!(
            fit(800.0, 600.0, 10.0, 20.0, 0.0, NO_PADDING, crop),
            Some(Size { cols: 84, rows: 32 })
        );
        assert_eq!(
            fit(
                800.0,
                600.0,
                10.0,
                20.0,
                0.0,
                NO_PADDING,
                Size { cols: 0, rows: 0 }
            ),
            Some(Size { cols: 80, rows: 30 })
        );
        assert_eq!(fit(800.0, 600.0, 0.0, 20.0, 0.0, NO_PADDING, crop), None);
    }
}
