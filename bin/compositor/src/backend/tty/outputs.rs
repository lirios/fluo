// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connectors of a GPU, and which one Fluo drives.

use std::io;

use smithay::reexports::drm::control::{
    Device as ControlDevice, Mode, ModeTypeFlags, connector, crtc,
};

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
}

impl ConnectorInfo {
    fn usable(&self) -> bool {
        self.connected && !self.modes.is_empty() && !self.crtcs.is_empty()
    }

    /// The panel of a laptop or tablet.
    fn built_in(&self) -> bool {
        matches!(
            self.interface,
            connector::Interface::EmbeddedDisplayPort
                | connector::Interface::LVDS
                | connector::Interface::DSI
        )
    }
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
            Some(ConnectorInfo {
                handle,
                name: format!("{}-{}", info.interface().as_str(), info.interface_id()),
                interface: info.interface(),
                connected: info.state() == connector::State::Connected,
                modes: info.modes().to_vec(),
                crtcs,
                size_mm: info.size().unwrap_or((0, 0)),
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

/// The connector to drive: the built-in panel, or else the first screen
/// plugged in. Not the panel behind a closed lid, unless it is all there is:
/// then the system is about to sleep.
pub(super) fn choose_connector(connectors: &[ConnectorInfo], lid_closed: bool) -> Option<usize> {
    if docked(connectors, lid_closed) {
        return connectors
            .iter()
            .position(|connector| connector.usable() && !connector.built_in());
    }
    connectors
        .iter()
        .position(|connector| connector.usable() && connector.built_in())
        .or_else(|| connectors.iter().position(ConnectorInfo::usable))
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
        }
    }

    #[test]
    fn the_built_in_panel_comes_first() {
        let connectors = [
            connector(1, Interface::HDMIA, true),
            connector(2, Interface::EmbeddedDisplayPort, true),
        ];
        assert_eq!(choose_connector(&connectors, false), Some(1));
    }

    #[test]
    fn otherwise_the_first_screen_plugged_in() {
        let connectors = [
            connector(1, Interface::EmbeddedDisplayPort, false),
            connector(2, Interface::DisplayPort, false),
            connector(3, Interface::HDMIA, true),
            connector(4, Interface::DVID, true),
        ];
        assert_eq!(choose_connector(&connectors, false), Some(2));
        assert_eq!(choose_connector(&connectors[..2], false), None);
        assert_eq!(choose_connector(&[], false), None);
    }

    #[test]
    fn a_closed_lid_turns_the_panel_off_when_there_is_another_screen() {
        let connectors = [
            connector(1, Interface::EmbeddedDisplayPort, true),
            connector(2, Interface::HDMIA, true),
        ];
        assert!(docked(&connectors, true));
        assert_eq!(choose_connector(&connectors, true), Some(1));
        // Open again, the panel comes back
        assert!(!docked(&connectors, false));
        assert_eq!(choose_connector(&connectors, false), Some(0));
    }

    #[test]
    fn a_closed_lid_keeps_the_only_screen() {
        let panel = [connector(1, Interface::EmbeddedDisplayPort, true)];
        assert!(!docked(&panel, true));
        assert_eq!(choose_connector(&panel, true), Some(0));
        // An external screen that is not plugged in, or cannot be used
        let mut unusable = connector(3, Interface::DisplayPort, true);
        unusable.modes.clear();
        let connectors = [
            panel[0].clone(),
            connector(2, Interface::HDMIA, false),
            unusable,
        ];
        assert!(!docked(&connectors, true));
        assert_eq!(choose_connector(&connectors, true), Some(0));
    }

    #[test]
    fn screens_without_modes_or_crtcs_are_skipped() {
        let mut no_modes = connector(1, Interface::EmbeddedDisplayPort, true);
        no_modes.modes.clear();
        let mut no_crtcs = connector(2, Interface::HDMIA, true);
        no_crtcs.crtcs.clear();
        let fine = connector(3, Interface::DisplayPort, true);
        assert_eq!(
            choose_connector(&[no_modes, no_crtcs, fine], false),
            Some(2)
        );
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
