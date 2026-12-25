use crate::state::{InspectorTarget, ToolyAction};
use crate::theme::{card, color_amber, color_green, color_red, pill, subtle_chip};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Styled, Window, div, px, rgb,
};

/// Renders the contextual `380px` Right Slide-Over Inspector when an entity is selected.
pub fn render_inspector(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> Option<impl IntoElement + use<>> {
    if view.data.inspector == InspectorTarget::None {
        return None;
    }

    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let target = view.data.inspector.clone();

    let (header_title, header_sub, body): (String, String, gpui_kit::Div) = match target {
        InspectorTarget::None => return None,
        InspectorTarget::Adapter(name) => {
            let adapter = view.data.adapters.iter().find(|a| a.name == name).cloned();
            let sub = adapter
                .as_ref()
                .map(|a| format!("{} | {}", a.status, a.mac_address))
                .unwrap_or_else(|| "Network Adapter".into());
            let is_up = adapter
                .as_ref()
                .is_some_and(|a| a.status.eq_ignore_ascii_case("Up"));
            let use_dhcp_ip = view.data.adapter_use_dhcp_ip;
            let use_dhcp_dns = view.data.adapter_use_dhcp_dns;
            let n_toggle = name.clone();
            let n_dhcp = name.clone();
            let n_restart = name.clone();
            let n_ip = name.clone();
            let n_dns = name.clone();
            let n_mtu = name.clone();

            let panel = div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(div().text_xs().font_semibold().child("Quick Controls"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    Button::new("insp-ad-toggle")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label(if is_up { "Disable" } else { "Enable" })
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::AdapterToggle {
                                                    name: n_toggle.clone(),
                                                    enable: !is_up,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("insp-ad-dhcp")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Renew DHCP")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::AdapterRenewDhcp(n_dhcp.clone()),
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("insp-ad-restart")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Restart")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::AdapterRestart(n_restart.clone()),
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("IPv4 Addressing"))
                        .child(
                            Switch::new("insp-dhcp-ip")
                                .small()
                                .checked(use_dhcp_ip)
                                .label("Obtain IP automatically (DHCP)")
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.data.adapter_use_dhcp_ip = *checked;
                                    cx.notify();
                                })),
                        )
                        .children((!use_dhcp_ip).then(|| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(Input::new(&view.inputs.adapter_ip).small())
                                .child(Input::new(&view.inputs.adapter_mask).small())
                                .child(Input::new(&view.inputs.adapter_gateway).small())
                        }))
                        .child(
                            Button::new("insp-save-ip")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Save IPv4")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let ip = this.inputs.adapter_ip.read(cx).value().to_string();
                                    let mask =
                                        this.inputs.adapter_mask.read(cx).value().to_string();
                                    let gw =
                                        this.inputs.adapter_gateway.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::AdapterApplyIp {
                                            name: n_ip.clone(),
                                            use_dhcp: this.data.adapter_use_dhcp_ip,
                                            ip,
                                            mask,
                                            gateway: gw,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("DNS Servers"))
                        .child(
                            Switch::new("insp-dhcp-dns")
                                .small()
                                .checked(use_dhcp_dns)
                                .label("Obtain DNS automatically")
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.data.adapter_use_dhcp_dns = *checked;
                                    cx.notify();
                                })),
                        )
                        .children((!use_dhcp_dns).then(|| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(Input::new(&view.inputs.adapter_dns1).small())
                                .child(Input::new(&view.inputs.adapter_dns2).small())
                        }))
                        .child(
                            Button::new("insp-save-dns")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Save DNS")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let p = this.inputs.adapter_dns1.read(cx).value().to_string();
                                    let a = this.inputs.adapter_dns2.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::AdapterApplyDns {
                                            name: n_dns.clone(),
                                            use_dhcp: this.data.adapter_use_dhcp_dns,
                                            primary: p,
                                            alternate: a,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("MTU (576 - 9000)"))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.adapter_mtu).small()),
                                )
                                .child(
                                    Button::new("insp-save-mtu")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Apply MTU")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            let raw = this
                                                .inputs
                                                .adapter_mtu
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            let mtu = raw.trim().parse::<u32>().unwrap_or(0);
                                            this.dispatch_action(
                                                ToolyAction::AdapterApplyMtu {
                                                    name: n_mtu.clone(),
                                                    mtu,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                );
            (name, sub, panel)
        }
        InspectorTarget::Printer(name) => {
            let p = view.data.printers.iter().find(|x| x.name == name).cloned();
            let sub = p
                .as_ref()
                .map(|x| format!("{} | {}", x.port_name, x.driver_name))
                .unwrap_or_else(|| "Installed Printer".into());
            let n1 = name.clone();
            let n2 = name.clone();
            let n3 = name.clone();
            let n4 = name.clone();

            let panel = div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(p.map(|pr| {
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .text_xs()
                        .child(format!("Status: {}", pr.status))
                        .child(format!("Pending Jobs: {}", pr.pending_job_count))
                        .child(format!(
                            "Type: {} | Default: {}",
                            if pr.is_network { "Network" } else { "Local" },
                            if pr.is_default { "Yes" } else { "No" }
                        ))
                }))
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("Printer Actions"))
                        .child(
                            Button::new("insp-pr-test")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Print Test Page")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::PrinterTestPage(n1.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("insp-pr-purge")
                                .small()
                                .warning()
                                .disabled(busy)
                                .label("Purge Printer Queue")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::PrinterPurgeQueue(n2.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("insp-pr-default")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Set as Default Printer")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::PrinterSetDefault(n3.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("insp-pr-reset")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Reset UNC Connection")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::PrinterResetConnection(n4.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                );
            (name, sub, panel)
        }
        InspectorTarget::MapiStore(file_path) => {
            let store = view
                .data
                .mapi_stores
                .iter()
                .find(|s| s.file_path.eq_ignore_ascii_case(&file_path))
                .cloned();
            let title = store
                .as_ref()
                .map(|s| s.display_name.clone())
                .unwrap_or_else(|| "Outlook Data Store".into());
            let profile_name = store.as_ref().map(|s| s.profile_name());
            let reg_path = store
                .as_ref()
                .map(|s| s.registry_path.clone())
                .filter(|s| !s.is_empty());
            let size_bytes = store.as_ref().map(|s| s.file_size_bytes).unwrap_or(0);
            let pct_of_50gb = ((size_bytes as f64 / (50.0 * 1024.0 * 1024.0 * 1024.0)) * 100.0)
                .clamp(0.0, 100.0) as f32;
            let bar_col = if pct_of_50gb >= 80.0 {
                color_red()
            } else if pct_of_50gb >= 60.0 {
                color_amber()
            } else {
                color_green()
            };

            let fp_scan = file_path.clone();
            let fp_pipe = file_path.clone();
            let fp_reloc = file_path.clone();
            let fp_bak = file_path.clone();

            let panel = div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_xs()
                                .child("Store Size (vs 50 GB legacy limit)")
                                .child(
                                    store
                                        .as_ref()
                                        .map(|s| s.formatted_size())
                                        .unwrap_or_default(),
                                ),
                        )
                        .child(
                            Progress::new("insp-pst-bar")
                                .xsmall()
                                .value(pct_of_50gb)
                                .color(bar_col),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child(file_path.clone()),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("Mailbox Maintenance"))
                        .child(
                            Button::new("insp-mail-quick")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Quick Mail Repair (Keeps Autocomplete)")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::QuickMailRepair {
                                            profile_name: profile_name.clone(),
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("insp-mail-scanpst")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Inspect & Launch SCANPST.EXE")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::InspectStoreCompaction {
                                            file_path: fp_scan.clone(),
                                            launch_scanpst: true,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("insp-mail-100gb")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Expand PST/OST Limits to 100 GB")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ExpandOutlook100Gb, w, cx);
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child("New Default PST Pipeline"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.pst_target_path).small()),
                                )
                                .child(
                                    Button::new("insp-pst-browse")
                                        .small()
                                        .ghost()
                                        .icon(IconName::Folder)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            if let Some(p) = rfd::FileDialog::new()
                                                .add_filter("Outlook PST", &["pst"])
                                                .set_file_name("NewDefaultStore.pst")
                                                .save_file()
                                            {
                                                let s = p.to_string_lossy().into_owned();
                                                this.inputs
                                                    .pst_target_path
                                                    .update(cx, |st, cx| st.set_value(s, w, cx));
                                            }
                                        })),
                                ),
                        )
                        .child(
                            Button::new("insp-pst-run")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Clone Folders & Migrate Rules")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let target =
                                        this.inputs.pst_target_path.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::RunNewDefaultPstPipeline {
                                            source_path: Some(fp_pipe.clone()),
                                            target_path: target,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child("SHA-256 Verified Relocate / Backup"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.pst_dest_dir).small()),
                                )
                                .child(
                                    Button::new("insp-pst-dir-browse")
                                        .small()
                                        .ghost()
                                        .icon(IconName::Folder)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                                let s = p.to_string_lossy().into_owned();
                                                this.inputs
                                                    .pst_dest_dir
                                                    .update(cx, |st, cx| st.set_value(s, w, cx));
                                            }
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("insp-pst-reloc")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Relocate Store")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            let dst = this
                                                .inputs
                                                .pst_dest_dir
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            this.dispatch_action(
                                                ToolyAction::RelocateMapiStore {
                                                    source_path: fp_reloc.clone(),
                                                    dest_dir: dst,
                                                    registry_path: reg_path.clone(),
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("insp-pst-bak")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Backup Store")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            let dst = this
                                                .inputs
                                                .pst_dest_dir
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            this.dispatch_action(
                                                ToolyAction::BackupMapiStore {
                                                    source_path: fp_bak.clone(),
                                                    backup_dir: dst,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                );
            (
                title,
                store
                    .map(|s| format!("{} | Profile: {}", s.format_label(), s.profile_name()))
                    .unwrap_or_else(|| "MAPI Store".into()),
                panel,
            )
        }
        InspectorTarget::LocalAccount(username) => {
            let acc = view
                .data
                .local_accounts
                .iter()
                .find(|a| a.username.eq_ignore_ascii_case(&username))
                .cloned();
            let is_enabled = acc.as_ref().is_some_and(|a| a.is_enabled);
            let is_built_in = acc.as_ref().is_some_and(|a| a.is_built_in_admin);
            let current_user = view.services.host_identity.current_username();
            let is_current = username.eq_ignore_ascii_case(&current_user);
            let can_delete = !is_built_in && !is_current;
            let sid = acc.as_ref().map(|a| a.sid.clone());

            let u1 = username.clone();
            let u2 = username.clone();
            let u3 = username.clone();
            let u4 = username.clone();
            let u5 = username.clone();

            let panel = div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(acc.map(|a| {
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(4.0))
                                .child(pill(
                                    if a.is_enabled { "Enabled" } else { "Disabled" },
                                    if a.is_enabled {
                                        rgb(0x064E3B).into()
                                    } else {
                                        rgb(0x7F1D1D).into()
                                    },
                                    if a.is_enabled {
                                        rgb(0x4ADE80).into()
                                    } else {
                                        rgb(0xFCA5A5).into()
                                    },
                                ))
                                .children(a.is_admin.then(|| {
                                    pill(
                                        "Administrators",
                                        rgb(0x0C4A6E).into(),
                                        rgb(0x38BDF8).into(),
                                    )
                                }))
                                .children(
                                    a.is_built_in_admin
                                        .then(|| subtle_chip("Built-in -500", cx)),
                                )
                                .children(is_current.then(|| subtle_chip("Active Session", cx))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child(format!("SID: {}", a.sid)),
                        )
                }))
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().font_semibold().child("Account State"))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("insp-acc-unlock")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Unlock")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::UnlockLocalAccount(u1.clone()),
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("insp-acc-toggle")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label(if is_enabled { "Disable" } else { "Enable" })
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::ToggleLocalAccount {
                                                    username: u2.clone(),
                                                    enable: !is_enabled,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child("Reset Password (Masked)"),
                        )
                        .child(
                            Input::new(&view.inputs.account_reset_password)
                                .small()
                                .mask_toggle(),
                        )
                        .child(
                            Button::new("insp-acc-resetpw")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Set New Password")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let pw = this
                                        .inputs
                                        .account_reset_password
                                        .read(cx)
                                        .value()
                                        .to_string();
                                    this.inputs
                                        .account_reset_password
                                        .update(cx, |st, cx| st.set_value("", w, cx));
                                    this.dispatch_action(
                                        ToolyAction::ResetLocalAccountPassword {
                                            username: u3.clone(),
                                            password: pw,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child("Quick Profile Backup"),
                        )
                        .child(
                            Button::new("insp-acc-bak")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Backup This User Profile")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let dest = format!(
                                        "{}\\{}",
                                        this.inputs
                                            .backup_dest_dir
                                            .read(cx)
                                            .value()
                                            .trim_end_matches(['\\', '/']),
                                        u4
                                    );
                                    this.dispatch_action(
                                        ToolyAction::ExecuteProfileBackup {
                                            username: Some(u4.clone()),
                                            dest_dir: dest,
                                            include_bookmarks: true,
                                            include_certs: false,
                                            cert_location: this.data.backup_cert_location,
                                            cert_format: this.data.backup_cert_format,
                                            cert_password: String::new(),
                                            mirror: false,
                                            create_manifest: true,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    card(cx)
                        .border_color(color_red().opacity(0.45))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(color_red())
                                .child("Danger Zone"),
                        )
                        .child(
                            Button::new("insp-acc-del")
                                .small()
                                .danger()
                                .disabled(busy || !can_delete)
                                .label(if can_delete {
                                    "Remove Local Account"
                                } else {
                                    "Protected Account (Delete Blocked)"
                                })
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RemoveLocalAccount {
                                            username: u5.clone(),
                                            sid: sid.clone(),
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                );
            (username, "Local User Account".into(), panel)
        }
        InspectorTarget::NewLocalAccount => {
            let is_admin = view.data.new_account_is_admin;
            let panel = card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(Input::new(&view.inputs.new_acc_user).small())
                .child(Input::new(&view.inputs.new_acc_pass).small().mask_toggle())
                .child(Input::new(&view.inputs.new_acc_desc).small())
                .child(
                    Switch::new("insp-new-admin")
                        .small()
                        .checked(is_admin)
                        .label("Add to local Administrators group")
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.data.new_account_is_admin = *checked;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("insp-new-create")
                        .small()
                        .primary()
                        .disabled(busy)
                        .label("Create Local Account")
                        .on_click(cx.listener(|this, _, w, cx| {
                            let u = this.inputs.new_acc_user.read(cx).value().to_string();
                            let p = this.inputs.new_acc_pass.read(cx).value().to_string();
                            let d = this.inputs.new_acc_desc.read(cx).value().to_string();
                            this.inputs
                                .new_acc_pass
                                .update(cx, |st, cx| st.set_value("", w, cx));
                            this.dispatch_action(
                                ToolyAction::CreateLocalAccount {
                                    username: u,
                                    password: p,
                                    description: d,
                                    is_admin: this.data.new_account_is_admin,
                                },
                                w,
                                cx,
                            );
                        })),
                );
            (
                "New Local Account".into(),
                "Provision local SAM user".into(),
                panel,
            )
        }
        InspectorTarget::Package {
            id,
            name,
            version,
            available,
            installed,
        } => {
            let id1 = id.clone();
            let id2 = id.clone();
            let id3 = id.clone();
            let has_update = available.is_some();
            let panel = card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(div().text_xs().child(format!("Package ID: {id}")))
                .child(div().text_xs().child(format!("Version: {version}")))
                .children(available.as_ref().map(|av| {
                    div()
                        .text_xs()
                        .text_color(color_green())
                        .child(format!("Available: {av}"))
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children((!installed).then(|| {
                            Button::new("insp-pkg-inst")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Install via Winget")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::WingetInstallPackage(id1.clone()),
                                        w,
                                        cx,
                                    );
                                }))
                        }))
                        .children(has_update.then(|| {
                            Button::new("insp-pkg-upd")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Upgrade Package")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::WingetUpgradePackage(id2.clone()),
                                        w,
                                        cx,
                                    );
                                }))
                        }))
                        .children(installed.then(|| {
                            Button::new("insp-pkg-uninst")
                                .small()
                                .danger()
                                .disabled(busy)
                                .label("Uninstall")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::WingetUninstallPackage(id3.clone()),
                                        w,
                                        cx,
                                    );
                                }))
                        })),
                );
            (name, format!("Winget Package ({id})"), panel)
        }
    };

    Some(
        div()
            .w(px(360.0))
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(t.border)
            .bg(t.background.opacity(if t.is_dark() { 0.86 } else { 0.94 }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .truncate()
                                    .child(header_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .truncate()
                                    .child(header_sub),
                            ),
                    )
                    .child(
                        Button::new("insp-close")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.inspector = InspectorTarget::None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("inspector-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .p(px(12.0))
                    .child(body),
            ),
    )
}
