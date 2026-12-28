//! Desktop icon metrics: the icon size, the grid cell and the label font, in DIP.
//!
//! Kept apart from the shell code so the numbers can be reasoned about (and tested) without Windows.

/// (icon, cell width, cell height) in DIP for the desktop size preset `scale` (percent).
///
/// Modelled on the Windows 11 presets: the default is Medium (48 DIP), not the 32 DIP Small, and
/// the cell only grows with the icon plus the label it has to fit, not linearly with the preset.
pub(crate) fn desktop_metrics(scale: u32) -> (i32, i32, i32) {
    match scale {
        75 => (32, 76, 78),   // Small
        85 => (40, 76, 88),   // Compact-Medium (kept for the old preset)
        125 => (64, 92, 114), // Large
        _ => (48, 78, 98),    // 100: Medium, the Windows 11 default
    }
}

/// Label font size in px from the system icon font height `base_h`.
///
/// `base_h` is the shell's own icon title LOGFONT height (e.g. 12 at 100% DPI, 15 at 125%), so it
/// is used as-is: the same character height the system desktop draws its labels with.
///
/// The bounds are DIP sizes, so they grow with the display scale `dpi`: at 250% the system font is
/// about 30 px (#3476). The icon preset has no say: Windows keeps the icon title font whatever it is.
pub(crate) fn label_font_px(base_h: i32, dpi: f32) -> f32 {
    (base_h as f32).clamp(10.5 * dpi, 22.0 * dpi)
}

/// A label font height at the label size `label` (percent), the user's own choice next to the icon size (#1112).
pub(crate) fn scaled_label_px(px: i32, label: u32) -> i32 {
    (px * label as i32 + 50) / 100
}

/// What a bigger label adds to the cell height, in DIP: the cell is made for two 16 DIP lines at 100%.
pub(crate) fn label_cell_extra(label: u32) -> i32 {
    (32 * (label as i32 - 100) / 100).max(0)
}

/// A size in px at `scale` times the desktop window's own scale (a monitor with another scale, desk::Area).
pub(crate) fn scaled(v: i32, scale: f32) -> i32 {
    if scale == 1.0 || v == 0 { v } else { ((v as f32 * scale).round() as i32).max(1) }
}

/// A monitor's scale over the window's (`window`: 1.0 at 96 DPI). Exactly 1.0 when they match, so nothing is rounded there.
pub(crate) fn relative_scale(monitor_dpi: u32, window: f32) -> f32 {
    let f = monitor_dpi as f32 / 96.0 / window;
    if monitor_dpi == 0 || !f.is_finite() || (f - 1.0).abs() < 0.01 { 1.0 } else { f }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_a_monitors_scale() {
        assert_eq!(relative_scale(144, 1.5), 1.0);
        let f = relative_scale(96, 1.5); // a 100 % monitor next to a 150 % one
        assert_eq!((scaled(72, f), scaled(117, f), scaled(147, f)), (48, 78, 98)); // the sizes of a 100 % desktop
        assert_eq!(scaled(48, relative_scale(144, 1.0)), 72); // and the other way round
        assert_eq!(scaled(5, 1.0), 5);
        assert_eq!(scaled(0, f), 0); // no margin stays none: the primary's grid starts at its top edge
        assert_eq!(relative_scale(0, 1.5), 1.0); // no answer: like the window
    }

    #[test]
    fn windows_11_sizes() {
        // Medium, the Windows 11 default: 48 DIP icons in a 78x98 cell
        assert_eq!(desktop_metrics(100), (48, 78, 98));
        // Small, Compact-Medium, Large
        assert_eq!(desktop_metrics(75), (32, 76, 78));
        assert_eq!(desktop_metrics(85), (40, 76, 88));
        assert_eq!(desktop_metrics(125), (64, 92, 114));
        // an unknown value falls back to the default instead of a tiny icon
        assert_eq!(desktop_metrics(37), (48, 78, 98));
    }

    #[test]
    fn cell_grows_with_the_icon_not_faster() {
        // the cell follows the icon: at 125% the icon is half again as wide, the gap must not double
        let (i100, cx100, cy100) = desktop_metrics(100);
        let (i125, cx125, cy125) = desktop_metrics(125);
        assert!(i125 > i100);
        assert!(
            cx125 - i125 <= cx100 - i100,
            "cell padding grew with the icon size"
        );
        assert!(
            cy125 - i125 <= cy100 - i100,
            "cell padding grew with the icon size"
        );
    }

    #[test]
    fn label_font_bounds_follow_the_display_scale() {
        assert_eq!(label_font_px(30, 2.5), 30.0); // 250%: not cut down to 22 px
        assert_eq!(label_font_px(12, 1.0), 12.0);
        assert_eq!(label_font_px(40, 1.0), 22.0);
    }

    #[test]
    fn label_size_is_the_users_choice() {
        // Small, Normal, Large at 100% and 150% scaling
        assert_eq!([85, 100, 125].map(|l| scaled_label_px(12, l)), [10, 12, 15]);
        assert_eq!([85, 100, 125].map(|l| scaled_label_px(18, l)), [15, 18, 23]);
        // two larger lines still fit in the cell, and a smaller label leaves the grid as it is
        assert_eq!([85, 100, 125].map(label_cell_extra), [0, 0, 8]);
    }
}
