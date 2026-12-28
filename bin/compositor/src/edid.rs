// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a monitor says about itself in its EDID.

use libdisplay_info::{edid::DetailedTimingDef, info::Info};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};

/// What stands for a make or model that is not known
const UNKNOWN: &str = "Unknown";

/// The identity and size of a monitor, as far as they are known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Monitor {
    pub(crate) make: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) serial: Option<String>,
    /// Physical size in millimeters, zero when unknown
    pub(crate) size_mm: (i32, i32),
    /// The mode it is made for
    pub(crate) mode: Option<Mode>,
}

impl Monitor {
    /// Reads an EDID, or returns nothing if it is not one.
    pub(crate) fn parse(blob: &[u8]) -> Option<Monitor> {
        let info = Info::parse_edid(blob).ok()?;
        let edid = info.edid()?;
        // The first detailed timing is the preferred one
        let timing = edid.detailed_timing_defs().next();
        let size = edid.screen_size();
        let centimeters = (size.width_cm.unwrap_or(0), size.height_cm.unwrap_or(0));
        let size_mm = timing
            .as_ref()
            .map(|timing| (timing.horiz_image_mm, timing.vert_image_mm))
            // Projectors have none, and some monitors put an aspect ratio there
            .filter(|size| is_about(*size, centimeters))
            .unwrap_or((centimeters.0 * 10, centimeters.1 * 10));
        Some(Monitor {
            make: info.make(),
            model: info.model(),
            serial: info.serial(),
            size_mm,
            mode: timing.as_ref().and_then(mode),
        })
    }

    /// The output for this monitor, named after its connector.
    pub(crate) fn output(&self, name: String) -> Output {
        let or_unknown = |text: &Option<String>| text.clone().unwrap_or_else(|| UNKNOWN.into());
        Output::new(
            name,
            PhysicalProperties {
                size: self.size_mm.into(),
                subpixel: Subpixel::Unknown,
                make: or_unknown(&self.make),
                model: or_unknown(&self.model),
            },
        )
    }
}

/// Whether a size in millimeters is the one in whole centimeters, rounded
fn is_about(millimeters: (i32, i32), centimeters: (i32, i32)) -> bool {
    let near = |mm: i32, cm: i32| mm > 0 && (mm - cm * 10).abs() <= 10;
    near(millimeters.0, centimeters.0) && near(millimeters.1, centimeters.1)
}

fn mode(timing: &DetailedTimingDef) -> Option<Mode> {
    let total = i64::from(timing.horiz_video + timing.horiz_blank)
        * i64::from(timing.vert_video + timing.vert_blank);
    if total <= 0 {
        return None;
    }
    let refresh = (i64::from(timing.pixel_clock_hz) * 1000 + total / 2) / total;
    Some(Mode {
        size: (timing.horiz_video, timing.vert_video).into(),
        refresh: refresh as i32,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The EDID of a monitor that does not exist
    pub(crate) fn blob(name: &str, serial: &str) -> Vec<u8> {
        let mut edid = vec![0; 128];
        edid[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        // Three letters of five bits each, which no maker uses
        let maker = b"QQZ"
            .iter()
            .fold(0u16, |id, letter| id << 5 | u16::from(letter - b'A' + 1));
        edid[8..10].copy_from_slice(&maker.to_be_bytes());
        edid[10..12].copy_from_slice(&0x1234u16.to_le_bytes());
        edid[12..16].copy_from_slice(&7u32.to_le_bytes());
        // Week, year since 1990, version 1.4
        edid[16..20].copy_from_slice(&[1, 36, 1, 4]);
        // Digital, 60 by 34 cm, gamma 2.2, sRGB with a preferred timing
        edid[20..25].copy_from_slice(&[0xa5, 60, 34, 120, 0x06]);
        for standard in edid[38..54].chunks_mut(2) {
            standard.copy_from_slice(&[1, 1]);
        }
        // 2560x1440 at 59.95 Hz, 597 by 336 mm
        let (clock, h, hblank, v, vblank) = (24150u16, 2560u16, 160u16, 1440u16, 41u16);
        let (hsize, vsize) = (597u16, 336u16);
        let high = |a: u16, b: u16| ((a >> 8) << 4 | b >> 8) as u8;
        edid[54..56].copy_from_slice(&clock.to_le_bytes());
        edid[56..72].copy_from_slice(&[
            h as u8,
            hblank as u8,
            high(h, hblank),
            v as u8,
            vblank as u8,
            high(v, vblank),
            48,
            32,
            0x35,
            0,
            hsize as u8,
            vsize as u8,
            high(hsize, vsize),
            0,
            0,
            0x1e,
        ]);
        for (at, tag, text) in [(72, 0xfc, name), (90, 0xff, serial)] {
            edid[at..at + 5].copy_from_slice(&[0, 0, 0, tag, 0]);
            let mut line = [b' '; 13];
            line[..text.len()].copy_from_slice(text.as_bytes());
            line[text.len()] = b'\n';
            edid[at + 5..at + 18].copy_from_slice(&line);
        }
        // Nothing in the last descriptor
        edid[108..113].copy_from_slice(&[0, 0, 0, 0x10, 0]);
        let sum = edid.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        edid[127] = sum.wrapping_neg();
        edid
    }

    #[test]
    fn the_monitor_is_told_from_its_edid() {
        let monitor = Monitor::parse(&blob("Fluo Test", "FT0001")).unwrap();
        assert_eq!(monitor.make.as_deref(), Some("PNP(QQZ)"));
        assert_eq!(monitor.model.as_deref(), Some("Fluo Test"));
        assert_eq!(monitor.serial.as_deref(), Some("FT0001"));
        assert_eq!(monitor.size_mm, (597, 336));
        let mode = monitor.mode.unwrap();
        assert_eq!((mode.size.w, mode.size.h), (2560, 1440));
        assert_eq!(mode.refresh, 59_951);

        let output = monitor.output("DP-1".into());
        assert_eq!(output.name(), "DP-1");
        assert_eq!(output.physical_properties().model, "Fluo Test");
    }

    #[test]
    fn what_is_not_an_edid_says_nothing() {
        assert_eq!(Monitor::parse(&[]), None);
        assert_eq!(Monitor::parse(&[0; 128]), None);
        assert_eq!(Monitor::parse(&blob("Fluo Test", "1")[..100]), None);
        let properties = Monitor::default()
            .output("DP-1".into())
            .physical_properties();
        assert_eq!(properties.make, "Unknown");
        assert_eq!(properties.model, "Unknown");
    }

    #[test]
    fn an_aspect_ratio_is_not_a_size() {
        assert!(is_about((597, 336), (60, 34)));
        assert!(!is_about((16, 9), (60, 34)));
        assert!(!is_about((0, 0), (0, 0)));
    }
}
