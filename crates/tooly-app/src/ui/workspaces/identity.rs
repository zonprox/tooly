use crate::state::{IdentitySegment, InspectorTarget, ToolyAction};
use crate::theme::{card, color_amber, color_green, color_red, pill, subtle_chip};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use tooly_core::models::{CertExportFormat, CertStoreLocation};

pub fn render_identity(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let seg = view.data.identity_segment;

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    Button::new("id-seg-acc")
                        .small()
                        .with_variant(if seg == IdentitySegment::AccountsDomain {
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Ghost
                        })
                        .label("Accounts & Domain")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.identity_segment = IdentitySegment::AccountsDomain;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("id-seg-bak")
                        .small()
                        .with_variant(if seg == IdentitySegment::ProfileBackup {
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Ghost
                        })
                        .label("Profile Backup & Restore")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.identity_segment = IdentitySegment::ProfileBackup;
                            cx.notify();
                        })),
                ),
        )
        .child(match seg {
            IdentitySegment::AccountsDomain => render_accounts_domain(view, cx).into_any_element(),
            IdentitySegment::ProfileBackup => render_profile_backup(view, cx).into_any_element(),
        })
}

fn render_accounts_domain(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let accounts = view.data.local_accounts.clone();
    let disjoin_safe = view.data.is_domain_disjoin_safe();
    let reach = view.data.domain_reachability.clone();
    let join_open = view.data.domain_join_open;
    let current_user = view.services.host_identity.current_username();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Local Accounts Directory
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().font_semibold().child(format!(
                            "Local Accounts ({}) - Click user to manage",
                            accounts.len()
                        )))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("id-enable-500")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Enable Admin (-500)")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::EnableBuiltInAdmin,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("id-new-acc")
                                        .xsmall()
                                        .primary()
                                        .icon(IconName::Plus)
                                        .label("New Account")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.inspector = InspectorTarget::NewLocalAccount;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("id-refresh")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::RefreshCw)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RefreshLocalAccounts,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .children(accounts.into_iter().map(|acc| {
                    let uname = acc.username.clone();
                    let is_cur = uname.eq_ignore_ascii_case(&current_user);
                    let selected =
                        view.data.inspector == InspectorTarget::LocalAccount(uname.clone());
                    div()
                        .id(SharedString::from(format!("acc-row-{uname}")))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if selected { t.primary } else { t.border })
                        .bg(if selected {
                            t.primary.opacity(0.12)
                        } else {
                            t.background.opacity(0.45)
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.data.inspector = InspectorTarget::LocalAccount(uname.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().text_sm().font_medium().child(acc.username))
                                .children(
                                    acc.is_built_in_admin.then(|| subtle_chip("SID -500", cx)),
                                )
                                .children(acc.is_admin.then(|| {
                                    pill("Admin", rgb(0x0C4A6E).into(), rgb(0x38BDF8).into())
                                }))
                                .children(is_cur.then(|| subtle_chip("Current", cx))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(pill(
                                    if acc.is_locked {
                                        "Locked"
                                    } else if acc.is_enabled {
                                        "Enabled"
                                    } else {
                                        "Disabled"
                                    },
                                    if acc.is_enabled && !acc.is_locked {
                                        rgb(0x064E3B).into()
                                    } else {
                                        rgb(0x7F1D1D).into()
                                    },
                                    if acc.is_enabled && !acc.is_locked {
                                        rgb(0x4ADE80).into()
                                    } else {
                                        rgb(0xFCA5A5).into()
                                    },
                                ))
                                .child(IconName::ChevronRight),
                        )
                })),
        )
        // 2. Active Directory & Domain Controls + Lockout Defense Readiness
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .child("Zero-RSAT Active Directory & Domain"),
                                )
                                .child(pill(
                                    if disjoin_safe {
                                        "Lockout Defense: Ready"
                                    } else {
                                        "Lockout Risk: No Local Admin"
                                    },
                                    if disjoin_safe {
                                        rgb(0x064E3B).into()
                                    } else {
                                        rgb(0x7F1D1D).into()
                                    },
                                    if disjoin_safe {
                                        rgb(0x4ADE80).into()
                                    } else {
                                        rgb(0xFCA5A5).into()
                                    },
                                )),
                        )
                        .child(
                            Button::new("id-dom-join-tog")
                                .xsmall()
                                .ghost()
                                .label("Join / Disjoin")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.domain_join_open = !this.data.domain_join_open;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.domain_name).small()),
                        )
                        .child(
                            Button::new("id-dom-test")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Test SRV & Ports")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let d = this.inputs.domain_name.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::TestDomainReachability(d),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(reach.map(|r| {
                    div()
                        .text_xs()
                        .text_color(if r.is_reachable {
                            color_green()
                        } else {
                            color_amber()
                        })
                        .child(r.diagnostics_summary)
                }))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.domain_unlock_user).small()),
                        )
                        .child(
                            Button::new("id-dom-unlock")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Unlock Domain User")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let d = this.inputs.domain_name.read(cx).value().to_string();
                                    let u =
                                        this.inputs.domain_unlock_user.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::UnlockDomainUser {
                                            domain: d,
                                            username: u,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(join_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.domain_join_user).small()),
                                )
                                .child(
                                    div().flex_1().child(
                                        Input::new(&view.inputs.domain_join_pass)
                                            .small()
                                            .mask_toggle(),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("id-dom-join-go")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Join Domain")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            let d = this
                                                .inputs
                                                .domain_name
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            let u = this
                                                .inputs
                                                .domain_join_user
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            let p = this
                                                .inputs
                                                .domain_join_pass
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            this.inputs
                                                .domain_join_pass
                                                .update(cx, |st, cx| st.set_value("", w, cx));
                                            this.dispatch_action(
                                                ToolyAction::JoinDomain {
                                                    domain: d,
                                                    username: u,
                                                    password: p,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("id-dom-disjoin")
                                        .small()
                                        .danger()
                                        .disabled(busy || !disjoin_safe)
                                        .label(if disjoin_safe {
                                            "Disjoin to WORKGROUP"
                                        } else {
                                            "Disjoin Blocked (Enable Local Admin First)"
                                        })
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::DisjoinDomain {
                                                    workgroup: "WORKGROUP".into(),
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                })),
        )
}

fn render_profile_backup(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let profile = view.data.profile_map.clone();
    let inc_bm = view.data.backup_bookmarks;
    let inc_certs = view.data.backup_certs;
    let cert_loc = view.data.backup_cert_location;
    let cert_fmt = view.data.backup_cert_format;
    let mirror = view.data.backup_mirror;
    let manifest = view.data.backup_manifest;
    let val = view.data.last_backup_validation.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Smart Profile Map
        .children(profile.map(|p| {
            card(cx)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child(format!("Active Profile: {}", p.username)),
                        )
                        .children(p.is_onedrive_redirected.then(|| {
                            pill(
                                "OneDrive Redirected",
                                rgb(0x0C4A6E).into(),
                                rgb(0x38BDF8).into(),
                            )
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(format!("Desktop: {}", p.desktop_path)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(format!("Documents: {}", p.documents_path)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(format!("Downloads: {}", p.downloads_path)),
                )
        }))
        // 2. Verified Backup Card
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("Profile Backup & SHA-256 Manifest"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.backup_dest_dir).small()),
                        )
                        .child(
                            Button::new("bak-dest-browse")
                                .small()
                                .ghost()
                                .icon(IconName::Folder)
                                .label("Browse")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                        let s = p.to_string_lossy().into_owned();
                                        this.inputs
                                            .backup_dest_dir
                                            .update(cx, |st, cx| st.set_value(s, w, cx));
                                    }
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .child(
                            Switch::new("bak-bm")
                                .small()
                                .checked(inc_bm)
                                .label("Chrome/Edge Bookmarks")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.backup_bookmarks = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("bak-cert")
                                .small()
                                .checked(inc_certs)
                                .label("X.509 Certificates")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.backup_certs = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("bak-mir")
                                .small()
                                .checked(mirror)
                                .label("Robocopy /MIR")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.backup_mirror = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("bak-man")
                                .small()
                                .checked(manifest)
                                .label("SHA-256 Manifest")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.backup_manifest = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .children(inc_certs.then(|| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            Button::new("cert-cu")
                                .xsmall()
                                .with_variant(if cert_loc == CertStoreLocation::CurrentUser {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("CurrentUser")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_cert_location = CertStoreLocation::CurrentUser;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cert-lm")
                                .xsmall()
                                .with_variant(if cert_loc == CertStoreLocation::LocalMachine {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("LocalMachine")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_cert_location =
                                        CertStoreLocation::LocalMachine;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cert-pfx")
                                .xsmall()
                                .with_variant(if cert_fmt == CertExportFormat::Pfx {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label(".PFX")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_cert_format = CertExportFormat::Pfx;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cert-cer")
                                .xsmall()
                                .with_variant(if cert_fmt == CertExportFormat::Cer {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label(".CER")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_cert_format = CertExportFormat::Cer;
                                    cx.notify();
                                })),
                        )
                        .children((cert_fmt == CertExportFormat::Pfx).then(|| {
                            div().w(px(180.0)).child(
                                Input::new(&view.inputs.backup_cert_pass)
                                    .xsmall()
                                    .mask_toggle(),
                            )
                        }))
                }))
                .child(
                    Button::new("bak-run")
                        .small()
                        .primary()
                        .disabled(busy)
                        .label("Start Verified Profile Backup")
                        .on_click(cx.listener(|this, _, w, cx| {
                            let dest = this.inputs.backup_dest_dir.read(cx).value().to_string();
                            let pw = this.inputs.backup_cert_pass.read(cx).value().to_string();
                            this.inputs
                                .backup_cert_pass
                                .update(cx, |st, cx| st.set_value("", w, cx));
                            this.dispatch_action(
                                ToolyAction::ExecuteProfileBackup {
                                    username: None,
                                    dest_dir: dest,
                                    include_bookmarks: this.data.backup_bookmarks,
                                    include_certs: this.data.backup_certs,
                                    cert_location: this.data.backup_cert_location,
                                    cert_format: this.data.backup_cert_format,
                                    cert_password: pw,
                                    mirror: this.data.backup_mirror,
                                    create_manifest: this.data.backup_manifest,
                                },
                                w,
                                cx,
                            );
                        })),
                ),
        )
        // 3. Manifest Verification & Restore
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("Manifest Verification & Profile Restore"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.restore_src_dir).small()),
                        )
                        .child(
                            Button::new("res-browse")
                                .small()
                                .ghost()
                                .icon(IconName::Folder)
                                .label("Browse")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                        let s = p.to_string_lossy().into_owned();
                                        this.inputs
                                            .restore_src_dir
                                            .update(cx, |st, cx| st.set_value(s, w, cx));
                                    }
                                })),
                        ),
                )
                .children(val.map(|v| {
                    div()
                        .text_xs()
                        .text_color(if v.is_intact {
                            color_green()
                        } else {
                            color_red()
                        })
                        .child(format!(
                            "Manifest {}: {} matched, {} missing, {} corrupted",
                            if v.is_intact { "INTACT" } else { "FAILED" },
                            v.matched_count,
                            v.missing_count,
                            v.corrupted_count
                        ))
                }))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            Button::new("res-val")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Validate Manifest")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let dir =
                                        this.inputs.restore_src_dir.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::ValidateBackupManifest { backup_dir: dir },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("res-go")
                                .small()
                                .warning()
                                .disabled(busy)
                                .label("Restore Verified Profile")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let dir =
                                        this.inputs.restore_src_dir.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::RestoreProfileData {
                                            backup_dir: dir,
                                            target_user: None,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
}
