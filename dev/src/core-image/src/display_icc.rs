// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-071：窓を表示している画面の ICC（第4章 14.3。Linux）。画面の接続口の名（例 `DP-1`）で、Wayland の
//! wp_color_management_v1（出力の説明が ICC か sRGB でない時は compositor が変えるので None。段1設計 決め23）→ X11 の
//! `_ICC_PROFILE`・`_ICC_PROFILE_n` → colord（`XRANDR_name`）→ None。

/// 窓を表示している画面の ICC（第4章 14.3）。`output` はその画面の接続口の名（GTK の `gdk_screen_get_monitor_plug_name`
/// と同じ字）。その名の画面がどの道にも無い時と名が無い時は、名を使わずに取る。その名の画面があって ICC が無い時と、
/// どれも無い時は None（sRGB のまま。ほかの画面の ICC で代えない）。Linux 以外は None（Windows・macOS は画面の部品が
/// sRGB を合わせる。第4章 9.4）。
pub fn display_icc(output: Option<&str>) -> Option<Vec<u8>> {
    platform::display_icc(output)
}

#[cfg(target_os = "linux")]
use linux as platform;

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    /// 道ごとの答え：ICC と、その名の画面をその道が知っていたか。
    pub(crate) type Found = (Option<Vec<u8>>, bool);

    /// Wayland の道の答え（段1設計 決め23）：compositor が出力の色を変える（出力の説明が ICC か sRGB でない数の形。印の無い
    /// 面は sRGB と扱われて出力へ変わるので、アプリは変えずに sRGB のまま）か、colord へ落とすか（出力の説明が sRGB か
    /// 取れない。bool はその名の出力を知っていたか）。
    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum Wl {
        Managed,
        Fallback(bool),
    }

    pub fn display_icc(output: Option<&str>) -> Option<Vec<u8>> {
        pick(output, &|o| {
            by(o, &wayland::icc, &|o| x11::icc(None, o), &colord::icc)
        })
    }

    /// 名で探し、その名の画面がどの道にも無い時と名が無い時は名を使わずに取る。その名の画面を知っている道があって ICC
    /// が無ければ None（sRGB。ほかの画面の ICC で代えない。第4章 14.3）。
    pub(crate) fn pick(
        output: Option<&str>,
        by: &dyn Fn(Option<&str>) -> Found,
    ) -> Option<Vec<u8>> {
        if let Some(name) = output {
            let (icc, known) = by(Some(name));
            if icc.is_some() || known {
                return icc;
            }
        }
        by(None).0
    }

    /// 道を順に通し、最初の ICC を返す（知っていたかは通した道のどれか）。`wayland` は Wayland の表示に繋がらない時に
    /// None で、その時だけ X11 の道を通す（X11 の属性は X11 の表示の窓のための物。Wayland の机で X に繋ぐと XWayland を
    /// 起こしうる。第4章 14.3。段2設計の実装の敵対的監査 DI27）。
    pub(crate) fn by(
        output: Option<&str>,
        wayland: &dyn Fn(Option<&str>) -> Option<Wl>,
        x11: &dyn Fn(Option<&str>) -> Found,
        colord: &dyn Fn(Option<&str>) -> Found,
    ) -> Found {
        let known = match wayland(output) {
            // compositor が sRGB の面を出力へ変えるので、アプリは変えない（二重に変えない。決め23）
            Some(Wl::Managed) => return (None, true),
            Some(Wl::Fallback(k)) => k,
            None => {
                let (icc, k) = x11(output);
                if icc.is_some() {
                    return (icc, true);
                }
                k
            }
        };
        let (icc, k) = colord(output);
        (icc, known || k)
    }

    /// 名の並びから選ぶ番号：名があればその名の番号、名が無ければ並びの最初（段2設計 1）。
    pub(crate) fn by_name(names: &[Option<String>], output: Option<&str>) -> Option<usize> {
        match output {
            Some(n) => names.iter().position(|x| x.as_deref() == Some(n)),
            None => (!names.is_empty()).then_some(0),
        }
    }

    /// X11 の root の属性の名：RandR の画面の並びの0番目は `_ICC_PROFILE`、n 番目は `_ICC_PROFILE_n`（GIMP 2.10 の
    /// `gimp_screen_get_color_profile` と同じ番号の付け方。ICC Profiles In X 0.4 の本文は配布元が消えて読めない）。
    pub(crate) fn x11_atom(index: usize) -> String {
        if index == 0 {
            "_ICC_PROFILE".to_string()
        } else {
            format!("_ICC_PROFILE_{index}")
        }
    }

    /// colord の画面の装置1つ（`Metadata` の `XRANDR_name`・`OutputPriority`、`Profiles` の最初＝既定の profile のファイル）。
    pub(crate) struct ColordDevice {
        pub xrandr_name: Option<String>,
        pub primary: bool,
        pub profile: Option<String>,
    }

    /// 名があれば `XRANDR_name` が同じ装置（colord-gtk の `cd_window_get_profile` と同じ）。名が無ければ
    /// `OutputPriority` が `primary` の装置、無ければ最初の装置。選んだ装置に profile が無ければ None。
    pub(crate) fn colord_pick(devs: &[ColordDevice], output: Option<&str>) -> Option<usize> {
        let i = match output {
            Some(n) => devs
                .iter()
                .position(|d| d.xrandr_name.as_deref() == Some(n))?,
            None => devs
                .iter()
                .position(|d| d.primary)
                .or((!devs.is_empty()).then_some(0))?,
        };
        devs[i].profile.is_some().then_some(i)
    }

    pub(crate) mod wayland {
        use super::Wl;
        use wayland_client::protocol::{wl_output, wl_registry};
        use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
        use wayland_protocols::wp::color_management::v1::client::wp_color_manager_v1::{
            Primaries, TransferFunction,
        };
        use wayland_protocols::wp::color_management::v1::client::{
            wp_color_management_output_v1, wp_color_manager_v1, wp_image_description_info_v1,
            wp_image_description_v1,
        };

        #[derive(Default)]
        struct State {
            manager: Option<wp_color_manager_v1::WpColorManagerV1>,
            /// 出力ごとの（出力、名）。名は版4の `name`（bind の後に送られる。wayland.xml）。
            outputs: Vec<(wl_output::WlOutput, Option<String>)>,
            /// 出力の説明の形（決め23）：ICC が来たか、名の付いた原色と転送の関数。ICC の中身は使わない（受けた fd は
            /// 捨てる）。
            icc: bool,
            primaries: Option<WEnum<Primaries>>,
            tf: Option<WEnum<TransferFunction>>,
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
                    } else if interface == "wl_output" {
                        let i = st.outputs.len();
                        let out =
                            reg.bind::<wl_output::WlOutput, _, _>(name, version.min(4), qh, i);
                        st.outputs.push((out, None));
                    }
                }
            }
        }
        impl Dispatch<wl_output::WlOutput, usize> for State {
            fn event(
                st: &mut Self,
                _: &wl_output::WlOutput,
                ev: wl_output::Event,
                i: &usize,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let wl_output::Event::Name { name } = ev {
                    if let Some(o) = st.outputs.get_mut(*i) {
                        o.1 = Some(name);
                    }
                }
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
                    wp_image_description_info_v1::Event::IccFile { .. } => st.icc = true,
                    wp_image_description_info_v1::Event::PrimariesNamed { primaries } => {
                        st.primaries = Some(primaries)
                    }
                    wp_image_description_info_v1::Event::TfNamed { tf } => st.tf = Some(tf),
                    wp_image_description_info_v1::Event::Done => st.done = true,
                    _ => {}
                }
            }
        }

        /// Wayland の表示に繋がらない時（往復もできない時）は None（X11 の道へ）。
        pub fn icc(output: Option<&str>) -> Option<Wl> {
            icc_with(Connection::connect_to_env().ok()?, output)
        }

        /// 繋いだ表示で（試験は偽の compositor を socketpair で渡す。段1設計 決め22・23）。名の出力が無ければ
        /// `Fallback(false)`。色管理の物が無い、説明が取れない、出力の説明が sRGB の数の形なら `Fallback(名を知っていたか)`。
        /// 出力の説明が ICC か sRGB でない数の形なら `Managed`。
        pub(crate) fn icc_with(conn: Connection, output: Option<&str>) -> Option<Wl> {
            let display = conn.display();
            let mut queue = conn.new_event_queue::<State>();
            let qh = queue.handle();
            let _registry = display.get_registry(&qh, ());
            let mut st = State::default();
            // 1度目の往復で全体の物を受けて bind し、2度目で出力の `name` を受ける
            if queue.roundtrip(&mut st).is_err() || queue.roundtrip(&mut st).is_err() {
                return None;
            }
            let names: Vec<Option<String>> = st.outputs.iter().map(|o| o.1.clone()).collect();
            let Some(i) = super::by_name(&names, output) else {
                return Some(Wl::Fallback(false));
            };
            let known = output.is_some();
            let Some(manager) = st.manager.clone() else {
                return Some(Wl::Fallback(known));
            };
            let cm_output = manager.get_output(&st.outputs[i].0, &qh, ());
            let desc = cm_output.get_image_description(&qh, ());
            for _ in 0..8 {
                if queue.roundtrip(&mut st).is_err() {
                    return Some(Wl::Fallback(known));
                }
                if st.done || st.failed {
                    break;
                }
            }
            desc.destroy();
            Some(if !st.done {
                Wl::Fallback(known)
            } else if st.icc {
                Wl::Managed
            } else {
                match (st.primaries, st.tf) {
                    (None, None) => Wl::Fallback(known),
                    (Some(p), Some(t)) if srgb(p, t) => Wl::Fallback(known),
                    _ => Wl::Managed,
                }
            })
        }

        /// 出力の説明が sRGB の数の形か（原色 srgb、転送 gamma22・srgb・compound_power_2_4。mutter の SDR の出力は
        /// srgb と gamma22。決め23）。
        fn srgb(p: WEnum<Primaries>, t: WEnum<TransferFunction>) -> bool {
            matches!(p, WEnum::Value(Primaries::Srgb))
                && matches!(
                    t,
                    WEnum::Value(
                        TransferFunction::Gamma22
                            | TransferFunction::Srgb
                            | TransferFunction::CompoundPower24
                    )
                )
        }
    }

    pub(crate) mod x11 {
        use x11rb::connection::Connection;
        use x11rb::protocol::randr::ConnectionExt as _;
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
        use x11rb::rust_connection::RustConnection;

        /// `display` は X の表示の名（None は環境の `DISPLAY`。試験は Xvfb の名を渡す）。
        pub(crate) fn icc(display: Option<&str>, output: Option<&str>) -> super::Found {
            let Ok((conn, screen)) = x11rb::connect(display) else {
                return (None, false);
            };
            let Some(root) = conn.setup().roots.get(screen).map(|s| s.root) else {
                return (None, false);
            };
            let (index, known) = match output {
                None => (0, false),
                Some(n) => match monitor_index(&conn, root, n) {
                    Some(i) => (i, true),
                    None => return (None, false),
                },
            };
            (property(&conn, root, &super::x11_atom(index)), known)
        }

        /// RandR の画面の並び（`RRGetMonitors`。GDK3 の X11 の画面の番号と同じ並び）でその名の番号。
        fn monitor_index(conn: &RustConnection, root: Window, name: &str) -> Option<usize> {
            conn.randr_query_version(1, 5).ok()?.reply().ok()?;
            let monitors = conn
                .randr_get_monitors(root, true)
                .ok()?
                .reply()
                .ok()?
                .monitors;
            let names: Vec<Option<String>> = monitors
                .iter()
                .map(|m| {
                    let r = conn.get_atom_name(m.name).ok()?.reply().ok()?;
                    Some(String::from_utf8_lossy(&r.name).into_owned())
                })
                .collect();
            super::by_name(&names, Some(name))
        }

        /// root の属性の値（型は問わない。GIMP 2.10 の読み方と同じ。8ビットの並びの時だけ使う）。
        fn property(conn: &RustConnection, root: Window, atom_name: &str) -> Option<Vec<u8>> {
            let atom = conn
                .intern_atom(true, atom_name.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom;
            if atom == 0 {
                return None;
            }
            let reply = conn
                .get_property(false, root, atom, AtomEnum::ANY, 0, u32::MAX)
                .ok()?
                .reply()
                .ok()?;
            (reply.format == 8 && !reply.value.is_empty()).then_some(reply.value)
        }
    }

    mod colord {
        use std::collections::HashMap;

        use zbus::blocking::{Connection, Proxy};
        use zbus::zvariant::OwnedObjectPath;

        const BUS: &str = "org.freedesktop.ColorManager";

        pub fn icc(output: Option<&str>) -> super::Found {
            let devs = devices().unwrap_or_default();
            let known =
                output.is_some_and(|n| devs.iter().any(|d| d.xrandr_name.as_deref() == Some(n)));
            let icc = super::colord_pick(&devs, output)
                .and_then(|i| devs[i].profile.as_ref())
                .and_then(|f| std::fs::read(f).ok())
                .filter(|b| !b.is_empty());
            (icc, known)
        }

        /// 画面の装置の並び（読めない装置は飛ばす。1つが読めなくても全体を捨てない）。
        fn devices() -> Option<Vec<super::ColordDevice>> {
            let conn = Connection::system().ok()?;
            let manager = Proxy::new(&conn, BUS, "/org/freedesktop/ColorManager", BUS).ok()?;
            let paths: Vec<OwnedObjectPath> =
                manager.call("GetDevicesByKind", &("display",)).ok()?;
            Some(paths.into_iter().filter_map(|p| device(&conn, p)).collect())
        }

        fn device(conn: &Connection, path: OwnedObjectPath) -> Option<super::ColordDevice> {
            let dev = Proxy::new(conn, BUS, path, "org.freedesktop.ColorManager.Device").ok()?;
            let meta: HashMap<String, String> = dev.get_property("Metadata").unwrap_or_default();
            let profiles: Vec<OwnedObjectPath> = dev.get_property("Profiles").unwrap_or_default();
            let profile = profiles
                .first()
                .and_then(|p| {
                    Proxy::new(conn, BUS, p.clone(), "org.freedesktop.ColorManager.Profile")
                        .ok()?
                        .get_property::<String>("Filename")
                        .ok()
                })
                .filter(|f| !f.is_empty());
            Some(super::ColordDevice {
                xrandr_name: meta.get("XRANDR_name").cloned(),
                primary: meta.get("OutputPriority").map(String::as_str) == Some("primary"),
                profile,
            })
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    pub fn display_icc(_output: Option<&str>) -> Option<Vec<u8>> {
        None
    }
}
