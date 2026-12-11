// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! linux-dmabuf: buffers that clients draw on the GPU.

use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        drm::DrmNode,
        egl::EGLDevice,
        renderer::{ImportDma, gles::GlesRenderer},
    },
    delegate_dmabuf,
    wayland::dmabuf::{
        DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
    },
};

use crate::state::Aurora;

impl DmabufHandler for Aurora {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }

    // The renderer belongs to the backend, which answers in import_dmabufs()
    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        self.dmabuf_imports.push((dmabuf, notifier));
    }
}

delegate_dmabuf!(Aurora);

/// The render node of the GPU a renderer draws with, when EGL tells.
pub(crate) fn render_node(renderer: &GlesRenderer) -> Option<DrmNode> {
    let device = EGLDevice::device_for_display(renderer.egl_context().display()).ok()?;
    device.try_get_render_node().ok().flatten()
}

impl Aurora {
    /// Announces linux-dmabuf with the formats the renderer imports. Clients
    /// learn which GPU to draw with from the feedback, so without a known
    /// device only version 3 is offered.
    pub(crate) fn create_dmabuf_global(
        &mut self,
        renderer: &GlesRenderer,
        device: Option<DrmNode>,
    ) -> DmabufGlobal {
        let formats = renderer.dmabuf_formats();
        let feedback = device.and_then(|device| {
            DmabufFeedbackBuilder::new(device.dev_id(), formats.clone())
                .build()
                .inspect_err(|error| eprintln!("Could not describe dmabuf feedback: {error}"))
                .ok()
        });
        match feedback {
            Some(feedback) => self
                .dmabuf
                .create_global_with_default_feedback::<Self>(&self.display, &feedback),
            None => {
                eprintln!("The GPU is unknown: offering linux-dmabuf without feedback");
                self.dmabuf.create_global::<Self>(&self.display, formats)
            }
        }
    }

    /// Answers the imports clients asked for since the last call.
    pub(crate) fn import_dmabufs(&mut self, renderer: &mut GlesRenderer) {
        for (dmabuf, notifier) in self.dmabuf_imports.drain(..) {
            match renderer.import_dmabuf(&dmabuf, None) {
                Ok(_) => {
                    // The client may be gone already
                    let _ = notifier.successful::<Self>();
                }
                Err(_) => notifier.failed(),
            }
        }
    }
}
