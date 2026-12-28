// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing on the windows of the nested backend. One renderer draws on all of
//! them.

use std::{error::Error, sync::Arc};

use smithay::{
    backend::{
        egl::{
            EGLContext, EGLDisplay, EGLSurface,
            context::{GlAttributes, PixelFormatRequirements},
            ffi,
            native::{EGLNativeDisplay, EGLPlatform, XlibWindow},
        },
        renderer::{Bind, damage::OutputDamageTracker, gles::GlesRenderer},
    },
    egl_platform,
    reexports::winit::{
        event_loop::OwnedDisplayHandle,
        raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
        window::Window,
    },
    utils::{Physical, Scale, Size, Transform},
};
use wayland_egl::WlEglSurface;

use crate::render::OutputElement;

/// The host's display. smithay takes a window instead, which would then stay
/// open for as long as the renderer is there.
struct HostDisplay(OwnedDisplayHandle);

impl EGLNativeDisplay for HostDisplay {
    fn supported_platforms(&self) -> Vec<EGLPlatform<'_>> {
        match self.0.display_handle().map(|handle| handle.as_raw()) {
            Ok(RawDisplayHandle::Wayland(handle)) => {
                let display = handle.display.as_ptr();
                vec![
                    egl_platform!(PLATFORM_WAYLAND_KHR, display, &["EGL_KHR_platform_wayland"]),
                    egl_platform!(PLATFORM_WAYLAND_EXT, display, &["EGL_EXT_platform_wayland"]),
                ]
            }
            Ok(RawDisplayHandle::Xlib(handle)) => {
                let Some(display) = handle.display else {
                    return Vec::new();
                };
                let display = display.as_ptr();
                vec![
                    egl_platform!(PLATFORM_X11_KHR, display, &["EGL_KHR_platform_x11"]),
                    egl_platform!(PLATFORM_X11_EXT, display, &["EGL_EXT_platform_x11"]),
                ]
            }
            _ => Vec::new(),
        }
    }
}

pub(super) fn renderer(display: OwnedDisplayHandle) -> Result<GlesRenderer, Box<dyn Error>> {
    // SAFETY: the display keeps the connection to the host open
    let display = unsafe { EGLDisplay::new(HostDisplay(display))? };
    let attributes = GlAttributes {
        version: (3, 0),
        profile: None,
        debug: cfg!(debug_assertions),
        vsync: false,
    };
    let context =
        EGLContext::new_with_config(&display, attributes, PixelFormatRequirements::_10_bit())
            .or_else(|_| {
                EGLContext::new_with_config(&display, attributes, PixelFormatRequirements::_8_bit())
            })?;
    // SAFETY: the context is only used on this thread
    Ok(unsafe { GlesRenderer::new(context)? })
}

/// A window to draw on.
pub(super) struct Canvas {
    // Dropped before the window it is on
    surface: EGLSurface,
    window: Arc<Window>,
    /// The size the surface has
    size: Size<i32, Physical>,
    damage: Option<(Scale<f64>, OutputDamageTracker)>,
}

impl Canvas {
    pub(super) fn new(
        renderer: &mut GlesRenderer,
        window: Arc<Window>,
    ) -> Result<Self, Box<dyn Error>> {
        let size = window_size(&window);
        let context = renderer.egl_context();
        let format = context.pixel_format().ok_or("EGL has no pixel format")?;
        let config = context.config_id();
        let display = context.display().clone();
        let handle = window.window_handle()?.as_raw();
        // SAFETY: the configuration is the one of the context, and the window
        // outlives the surface
        let mut surface = unsafe {
            match handle {
                RawWindowHandle::Wayland(handle) => {
                    let native = WlEglSurface::new_from_raw(
                        handle.surface.as_ptr().cast(),
                        size.w.max(1),
                        size.h.max(1),
                    )?;
                    EGLSurface::new(&display, format, config, native)
                }
                RawWindowHandle::Xlib(handle) => {
                    EGLSurface::new(&display, format, config, XlibWindow(handle.window))
                }
                _ => return Err("the host is neither Wayland nor X11".into()),
            }
        }?;
        // The host says when to draw. Swapping must not wait for a window that
        // it does not show, which would stop all the others.
        renderer.bind(&mut surface)?;
        // SAFETY: the surface was made current by binding it
        unsafe {
            ffi::egl::SwapInterval(**display.get_display_handle(), 0);
        }
        Ok(Self {
            surface,
            window,
            size,
            damage: None,
        })
    }

    pub(super) fn window(&self) -> &Window {
        &self.window
    }

    pub(super) fn size(&self) -> Size<i32, Physical> {
        window_size(&self.window)
    }

    /// Draws a frame of elements made for `scale`.
    pub(super) fn draw(
        &mut self,
        renderer: &mut GlesRenderer,
        scale: Scale<f64>,
        clear_color: [f32; 4],
        elements: &[OutputElement],
    ) -> Result<(), Box<dyn Error>> {
        let size = self.size();
        // Before binding, which picks the buffer
        if size != self.size {
            self.surface.resize(size.w, size.h, 0, 0);
            self.size = size;
            self.damage = None;
        }
        let (_, damage) = self
            .damage
            .take_if(|(old, _)| *old == scale)
            .unwrap_or_else(|| {
                // OpenGL counts from the bottom
                let tracker = OutputDamageTracker::new(size, scale, Transform::Flipped180);
                (scale, tracker)
            });
        let (_, damage) = self.damage.insert((scale, damage));
        {
            let mut framebuffer = renderer.bind(&mut self.surface)?;
            damage.render_output(renderer, &mut framebuffer, 0, elements, clear_color)?;
        }
        self.window.pre_present_notify();
        self.surface.swap_buffers(None)?;
        Ok(())
    }
}

fn window_size(window: &Window) -> Size<i32, Physical> {
    let (width, height): (i32, i32) = window.inner_size().into();
    (width, height).into()
}
