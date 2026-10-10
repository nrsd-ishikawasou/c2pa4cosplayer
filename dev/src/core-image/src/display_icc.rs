// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-071：画面の ICC（第4章 14.3。Linux）。Wayland の wp_color_management_v1 → X11 の `_ICC_PROFILE` → colord → None。

/// 無ければ None（sRGB のまま）。Linux 以外は None（Windows・macOS は画面の部品が sRGB を合わせる。第4章 9.4）。
pub fn display_icc() -> Option<Vec<u8>> {
    platform::display_icc()
}

#[cfg(target_os = "linux")]
mod platform {
    pub fn display_icc() -> Option<Vec<u8>> {
        if let Some(icc) = wayland::icc() {
            return Some(icc);
        }
        if let Some(icc) = x11::icc() {
            return Some(icc);
        }
        colord::icc()
    }

    mod wayland {
        use std::io::Read;
        use std::os::fd::OwnedFd;

        use wayland_client::protocol::{wl_output, wl_registry};
        use wayland_client::{Connection, Dispatch, QueueHandle};
        use wayland_protocols::wp::color_management::v1::client::{
            wp_color_management_output_v1, wp_color_manager_v1, wp_image_description_info_v1,
            wp_image_description_v1,
        };

        #[derive(Default)]
        struct State {
            manager: Option<wp_color_manager_v1::WpColorManagerV1>,
            output: Option<wl_output::WlOutput>,
            icc: Option<(OwnedFd, u32)>,
            done: bool,
            failed: bool,
        }

        impl Dispatch<wl_registry::WlRegistry, ()> for State {
            fn event(
                st: &mut Self,
                reg: &wl_registry::WlRegistry,
                ev: wl_registry::Event,
                _: &(),
                _: &Connection,
                qh: &QueueHandle<Self>,
            ) {
                if let wl_registry::Event::Global {
                    name,
                    interface,
                    version,
                } = ev
                {
                    if interface == "wp_color_manager_v1" && st.manager.is_none() {
                        st.manager = Some(reg.bind::<wp_color_manager_v1::WpColorManagerV1, _, _>(
                            name,
                            version.min(1),
                            qh,
                            (),
                        ));
                    } else if interface == "wl_output" && st.output.is_none() {
                        st.output = Some(reg.bind::<wl_output::WlOutput, _, _>(
                            name,
                            version.min(1),
                            qh,
                            (),
                        ));
                    }
                }
            }
        }
        impl Dispatch<wl_output::WlOutput, ()> for State {
            fn event(
                _: &mut Self,
                _: &wl_output::WlOutput,
                _: wl_output::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
        impl Dispatch<wp_color_manager_v1::WpColorManagerV1, ()> for State {
            fn event(
                _: &mut Self,
                _: &wp_color_manager_v1::WpColorManagerV1,
                _: wp_color_manager_v1::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
        impl Dispatch<wp_color_management_output_v1::WpColorManagementOutputV1, ()> for State {
            fn event(
                _: &mut Self,
                _: &wp_color_management_output_v1::WpColorManagementOutputV1,
                _: wp_color_management_output_v1::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
        impl Dispatch<wp_image_description_v1::WpImageDescriptionV1, ()> for State {
            fn event(
                st: &mut Self,
                desc: &wp_image_description_v1::WpImageDescriptionV1,
                ev: wp_image_description_v1::Event,
                _: &(),
                _: &Connection,
                qh: &QueueHandle<Self>,
            ) {
                match ev {
                    wp_image_description_v1::Event::Ready { .. }
                    | wp_image_description_v1::Event::Ready2 { .. } => {
                        desc.get_information(qh, ());
                    }
                    wp_image_description_v1::Event::Failed { .. } => st.failed = true,
                    _ => {}
                }
            }
        }
        impl Dispatch<wp_image_description_info_v1::WpImageDescriptionInfoV1, ()> for State {
            fn event(
                st: &mut Self,
                _: &wp_image_description_info_v1::WpImageDescriptionInfoV1,
                ev: wp_image_description_info_v1::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match ev {
                    wp_image_description_info_v1::Event::IccFile { icc, icc_size } => {
                        st.icc = Some((icc, icc_size))
                    }
                    wp_image_description_info_v1::Event::Done => st.done = true,
                    _ => {}
                }
            }
        }

        pub fn icc() -> Option<Vec<u8>> {
            let conn = Connection::connect_to_env().ok()?;
            let display = conn.display();
            let mut queue = conn.new_event_queue::<State>();
            let qh = queue.handle();
            let _registry = display.get_registry(&qh, ());
            let mut st = State::default();
            queue.roundtrip(&mut st).ok()?;
            let (manager, output) = (st.manager.clone()?, st.output.clone()?);
            let cm_output = manager.get_output(&output, &qh, ());
            let desc = cm_output.get_image_description(&qh, ());
            for _ in 0..8 {
                queue.roundtrip(&mut st).ok()?;
                if st.done || st.failed {
                    break;
                }
            }
            desc.destroy();
            let (fd, size) = st.icc.take()?;
            let mut f = std::fs::File::from(fd);
            let mut buf = Vec::with_capacity(size as usize);
            f.read_to_end(&mut buf).ok()?;
            if buf.is_empty() {
                None
            } else {
                Some(buf)
            }
        }
    }

    mod x11 {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

        pub fn icc() -> Option<Vec<u8>> {
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            let atom = conn
                .intern_atom(true, b"_ICC_PROFILE")
                .ok()?
                .reply()
                .ok()?
                .atom;
            if atom == 0 {
                return None;
            }
            let reply = conn
                .get_property(false, root, atom, AtomEnum::CARDINAL, 0, u32::MAX)
                .ok()?
                .reply()
                .ok()?;
            if reply.value.is_empty() {
                None
            } else {
                Some(reply.value)
            }
        }
    }

    mod colord {
        use zbus::blocking::{Connection, Proxy};
        use zbus::zvariant::OwnedObjectPath;

        pub fn icc() -> Option<Vec<u8>> {
            let conn = Connection::system().ok()?;
            let manager = Proxy::new(
                &conn,
                "org.freedesktop.ColorManager",
                "/org/freedesktop/ColorManager",
                "org.freedesktop.ColorManager",
            )
            .ok()?;
            let devices: Vec<OwnedObjectPath> =
                manager.call("GetDevicesByKind", &("display",)).ok()?;
            for d in devices {
                let dev = Proxy::new(
                    &conn,
                    "org.freedesktop.ColorManager",
                    d,
                    "org.freedesktop.ColorManager.Device",
                )
                .ok()?;
                let profiles: Vec<OwnedObjectPath> = dev.get_property("Profiles").ok()?;
                if let Some(p) = profiles.first() {
                    let prof = Proxy::new(
                        &conn,
                        "org.freedesktop.ColorManager",
                        p.clone(),
                        "org.freedesktop.ColorManager.Profile",
                    )
                    .ok()?;
                    let filename: String = prof.get_property("Filename").ok()?;
                    if let Ok(b) = std::fs::read(&filename) {
                        if !b.is_empty() {
                            return Some(b);
                        }
                    }
                }
            }
            None
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    pub fn display_icc() -> Option<Vec<u8>> {
        None
    }
}
