// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connectors of a GPU, which ones Fluo drives, and with which CRTC.

use std::{cmp::Reverse, io};

use smithay::reexports::drm::control::{
    Device as ControlDevice, Mode, ModeTypeFlags, connector, crtc,
};

use crate::edid::Monitor;

/// What Fluo needs to know about a connector to drive it.
#[derive(Clone, Debug)]
pub(super) struct ConnectorInfo {
    pub(super) handle: connector::Handle,
    /// Such as `eDP-1` or `HDMI-A-1`
    pub(super) name: String,
    pub(super) interface: connector::Interface,
    pub(super) connected: bool,
    pub(super) modes: Vec<Mode>,
    /// The CRTCs that can drive it
    pub(super) crtcs: Vec<crtc::Handle>,
    /// Physical size in millimeters, zero when unknown
    pub(super) size_mm: (u32, u32),
    /// What the monitor says about itself, empty when it says nothing
    pub(super) edid: Vec<u8>,
    /// Not for a desktop, such as a headset
    pub(super) non_desktop: bool,
}

impl ConnectorInfo {
    fn usable(&self) -> bool {
        self.connected && !self.non_desktop && !self.modes.is_empty() && !self.crtcs.is_empty()
    }

    /// The panel of a laptop or tablet.
    pub(super) fn built_in(&self) -> bool {
        matches!(
            self.interface,
            connector::Interface::EmbeddedDisplayPort
                | connector::Interface::LVDS
                | connector::Interface::DSI
        )
    }

    /// Whether this is still the same monitor on the same connector.
    pub(super) fn is_same_monitor(&self, other: &ConnectorInfo) -> bool {
        self.handle == other.handle && self.name == other.name && self.edid == other.edid
    }

    /// Who made the monitor and so on, as its EDID says.
    pub(super) fn monitor(&self) -> Monitor {
        let mut monitor = Monitor::parse(&self.edid).unwrap_or_default();
        let (width, height) = self.size_mm;
        if width > 0 && height > 0 {
            // The kernel knows about broken EDIDs
            monitor.size_mm = (width as i32, height as i32);
        }
        monitor
    }

    /// The mode that clients know as `wanted`.
    pub(super) fn find_mode(&self, wanted: smithay::output::Mode) -> Option<Mode> {
        let mut same = self
            .modes
            .iter()
            .filter(|mode| smithay::output::Mode::from(**mode) == wanted);
        same.clone()
            .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| same.next())
            .copied()
    }
}

/// The EDID of a connector, and whether it is not for desktops.
fn properties(device: &impl ControlDevice, handle: connector::Handle) -> (Vec<u8>, bool) {
    let mut edid = Vec::new();
    let mut non_desktop = false;
    let Ok(properties) = device.get_properties(handle) else {
        return (edid, non_desktop);
    };
    for (&property, &value) in properties.iter() {
        let Ok(info) = device.get_property(property) else {
            continue;
        };
        match info.name().to_bytes() {
            // Zero without one
            b"EDID" if value != 0 => edid = device.get_property_blob(value).unwrap_or_default(),
            b"non-desktop" => non_desktop = value == 1,
            _ => {}
        }
    }
    (edid, non_desktop)
}

/// Asks the GPU for its connectors, probing what is plugged in.
pub(super) fn scan(device: &impl ControlDevice) -> io::Result<Vec<ConnectorInfo>> {
    let resources = device.resource_handles()?;
    let connectors = resources
        .connectors()
        .iter()
        .filter_map(|&handle| {
            let info = device.get_connector(handle, true).ok()?;
            let crtcs = info
                .encoders()
                .iter()
                .filter_map(|&encoder| device.get_encoder(encoder).ok())
                .flat_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()))
                .fold(Vec::new(), |mut crtcs, crtc| {
                    if !crtcs.contains(&crtc) {
                        crtcs.push(crtc);
                    }
                    crtcs
                });
            let (edid, non_desktop) = properties(device, handle);
            Some(ConnectorInfo {
                handle,
                name: format!("{}-{}", info.interface().as_str(), info.interface_id()),
                interface: info.interface(),
                connected: info.state() == connector::State::Connected,
                modes: info.modes().to_vec(),
                crtcs,
                size_mm: info.size().unwrap_or((0, 0)),
                edid,
                non_desktop,
            })
        })
        .collect();
    Ok(connectors)
}

/// Whether the lid is closed with another screen to use instead of the
/// built-in panel, which is then off.
pub(super) fn docked(connectors: &[ConnectorInfo], lid_closed: bool) -> bool {
    lid_closed
        && connectors
            .iter()
            .any(|connector| connector.usable() && !connector.built_in())
}

/// The connectors to drive, the most important first: the built-in panel, and
/// then the screens plugged in. Not the panel behind a closed lid, unless it
/// is all there is: then the system is about to sleep.
pub(super) fn choose_connectors(
    connectors: &[ConnectorInfo],
    lid_closed: bool,
) -> Vec<&ConnectorInfo> {
    let docked = docked(connectors, lid_closed);
    let mut chosen: Vec<_> = connectors
        .iter()
        .filter(|connector| connector.usable() && !(docked && connector.built_in()))
        .collect();
    // Keeps the order of the others
    chosen.sort_by_key(|connector| !connector.built_in());
    chosen
}

/// Gives each connector a CRTC of its own, from the ones that can drive it and
/// the one it has now. Connectors keep theirs when they can. When there are
/// not enough, the first connectors get one.
pub(super) fn assign_crtcs(
    connectors: &[(&[crtc::Handle], Option<crtc::Handle>)],
) -> Vec<Option<crtc::Handle>> {
    /// Finds a CRTC for `index`, moving the ones before it if that helps
    fn assign(
        index: usize,
        choices: &[Vec<crtc::Handle>],
        assigned: &mut [Option<crtc::Handle>],
        tried: &mut Vec<crtc::Handle>,
    ) -> bool {
        let free = choices[index]
            .iter()
            .find(|crtc| !assigned.contains(&Some(**crtc)));
        if let Some(&crtc) = free {
            assigned[index] = Some(crtc);
            return true;
        }
        for &crtc in &choices[index] {
            if tried.contains(&crtc) {
                continue;
            }
            tried.push(crtc);
            let holder = assigned.iter().position(|other| *other == Some(crtc));
            if holder.is_none_or(|holder| assign(holder, choices, assigned, tried)) {
                assigned[index] = Some(crtc);
                return true;
            }
        }
        false
    }

    let in_use: Vec<_> = connectors
        .iter()
        .filter_map(|(_, current)| *current)
        .collect();
    let choices: Vec<_> = connectors
        .iter()
        .map(|(crtcs, current)| {
            let mut crtcs = crtcs.to_vec();
            // Rather the one of a less important connector than another
            crtcs.sort_by_key(|crtc| {
                let holder = in_use.iter().position(|other| other == crtc);
                (*current != Some(*crtc), holder.is_some(), Reverse(holder))
            });
            crtcs
        })
        .collect();
    let mut assigned = vec![None; connectors.len()];
    for index in 0..connectors.len() {
        assign(index, &choices, &mut assigned, &mut Vec::new());
    }
    assigned
}

/// The mode the screen prefers, or else the largest and fastest.
pub(super) fn choose_mode(modes: &[Mode]) -> Option<Mode> {
    modes
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| {
            modes.iter().max_by_key(|mode| {
                let (width, height) = mode.size();
                (u32::from(width) * u32::from(height), mode.vrefresh())
            })
        })
        .copied()
}

#[cfg(test)]
mod tests {
    use drm_ffi::drm_mode_modeinfo;
    use smithay::reexports::drm::control::{connector::Interface, from_u32};

    use super::*;
    use crate::edid::tests::blob;

    fn mode(width: u16, height: u16, refresh: u32, preferred: bool) -> Mode {
        Mode::from(drm_mode_modeinfo {
            hdisplay: width,
            vdisplay: height,
            vrefresh: refresh,
            type_: if preferred {
                ModeTypeFlags::PREFERRED.bits()
            } else {
                0
            },
            ..Default::default()
        })
    }

    fn connector(id: u32, interface: Interface, connected: bool) -> ConnectorInfo {
        ConnectorInfo {
            handle: from_u32(id).unwrap(),
            name: format!("{}-1", interface.as_str()),
            interface,
            connected,
            modes: vec![mode(1920, 1080, 60, true)],
            crtcs: vec![from_u32(100).unwrap()],
            size_mm: (0, 0),
            edid: Vec::new(),
            non_desktop: false,
        }
    }

    /// The ids of the connectors to drive, in order
    fn chosen(connectors: &[ConnectorInfo], lid_closed: bool) -> Vec<u32> {
        choose_connectors(connectors, lid_closed)
            .iter()
            .map(|connector| u32::from(connector.handle))
            .collect()
    }

    #[test]
    fn every_screen_plugged_in_is_used_the_built_in_panel_first() {
        let connectors = [
            connector(1, Interface::HDMIA, true),
            connector(2, Interface::DisplayPort, false),
            connector(3, Interface::EmbeddedDisplayPort, true),
            connector(4, Interface::DVID, true),
        ];
        assert_eq!(chosen(&connectors, false), [3, 1, 4]);
        assert_eq!(chosen(&connectors[..2], false), [1]);
        assert_eq!(chosen(&connectors[1..2], false), []);
        assert_eq!(chosen(&[], false), []);
    }

    #[test]
    fn a_closed_lid_turns_the_panel_off_when_there_is_another_screen() {
        let connectors = [
            connector(1, Interface::EmbeddedDisplayPort, true),
            connector(2, Interface::HDMIA, true),
            connector(3, Interface::DisplayPort, true),
        ];
        assert!(docked(&connectors, true));
        assert_eq!(chosen(&connectors, true), [2, 3]);
        // Open again, the panel comes back
        assert!(!docked(&connectors, false));
        assert_eq!(chosen(&connectors, false), [1, 2, 3]);
    }

    #[test]
    fn a_closed_lid_keeps_the_only_screen() {
        let panel = [connector(1, Interface::EmbeddedDisplayPort, true)];
        assert!(!docked(&panel, true));
        assert_eq!(chosen(&panel, true), [1]);
        // An external screen that is not plugged in, or cannot be used
        let mut unusable = connector(3, Interface::DisplayPort, true);
        unusable.modes.clear();
        let connectors = [
            panel[0].clone(),
            connector(2, Interface::HDMIA, false),
            unusable,
        ];
        assert!(!docked(&connectors, true));
        assert_eq!(chosen(&connectors, true), [1]);
    }

    #[test]
    fn screens_that_cannot_show_a_desktop_are_skipped() {
        let mut no_modes = connector(1, Interface::EmbeddedDisplayPort, true);
        no_modes.modes.clear();
        let mut no_crtcs = connector(2, Interface::HDMIA, true);
        no_crtcs.crtcs.clear();
        let mut headset = connector(3, Interface::DisplayPort, true);
        headset.non_desktop = true;
        let fine = connector(4, Interface::DisplayPort, true);
        assert_eq!(chosen(&[no_modes, no_crtcs, headset, fine], false), [4]);
    }

    /// Assigns CRTCs by number, from the possible ones and the current one
    fn assign(connectors: &[(&[u32], Option<u32>)]) -> Vec<Option<u32>> {
        let crtc = |id: u32| from_u32::<crtc::Handle>(id).unwrap();
        let connectors: Vec<(Vec<_>, _)> = connectors
            .iter()
            .map(|(crtcs, current)| (crtcs.iter().copied().map(crtc).collect(), current.map(crtc)))
            .collect();
        let connectors: Vec<_> = connectors
            .iter()
            .map(|(crtcs, current)| (&crtcs[..], *current))
            .collect();
        assign_crtcs(&connectors)
            .into_iter()
            .map(|crtc| crtc.map(u32::from))
            .collect()
    }

    #[test]
    fn every_screen_gets_a_crtc_of_its_own() {
        assert_eq!(
            assign(&[(&[1, 2, 3], None), (&[1, 2, 3], None)]),
            [Some(1), Some(2)]
        );
        // The first one makes room for one that has no other choice
        assert_eq!(assign(&[(&[1, 2], None), (&[1], None)]), [Some(2), Some(1)]);
    }

    #[test]
    fn screens_keep_their_crtc_when_others_come() {
        assert_eq!(
            assign(&[(&[1, 2, 3], None), (&[1, 2, 3], Some(1))]),
            [Some(2), Some(1)]
        );
        // Unless the new one cannot do with another
        assert_eq!(
            assign(&[(&[1], None), (&[1, 2], Some(1))]),
            [Some(1), Some(2)]
        );
    }

    #[test]
    fn the_first_screens_win_when_there_are_not_enough_crtcs() {
        assert_eq!(
            assign(&[(&[1, 2], None), (&[1, 2], Some(1)), (&[1, 2], Some(2))]),
            [Some(2), Some(1), None]
        );
        assert_eq!(assign(&[(&[], None), (&[1], None)]), [None, Some(1)]);
    }

    #[test]
    fn a_monitor_is_told_by_its_edid() {
        let mut first = connector(1, Interface::HDMIA, true);
        first.edid = blob("Fluo Test", "1");
        let mut second = first.clone();
        assert!(first.is_same_monitor(&second));
        second.edid = blob("Fluo Test", "2");
        assert!(!first.is_same_monitor(&second));

        assert_eq!(first.monitor().serial.as_deref(), Some("1"));
        assert_eq!(first.monitor().size_mm, (597, 336));
        first.size_mm = (600, 340);
        assert_eq!(first.monitor().size_mm, (600, 340));
        first.edid.clear();
        assert_eq!(first.monitor().make, None);
    }

    #[test]
    fn the_preferred_mode_wins() {
        let modes = [mode(3840, 2160, 60, false), mode(2560, 1440, 144, true)];
        assert_eq!(choose_mode(&modes).unwrap().size(), (2560, 1440));
    }

    #[test]
    fn otherwise_the_largest_and_fastest_mode() {
        let modes = [
            mode(1920, 1080, 144, false),
            mode(2560, 1440, 60, false),
            mode(2560, 1440, 120, false),
        ];
        let chosen = choose_mode(&modes).unwrap();
        assert_eq!((chosen.size(), chosen.vrefresh()), ((2560, 1440), 120));
        assert!(choose_mode(&[]).is_none());
    }
}
