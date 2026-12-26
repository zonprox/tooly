use crate::assets::Lucide;
use crate::state::{AdminDetail, AdminSection, DomainActionChoice, ToolyAction};
use crate::theme::{
    color_accent_indigo, color_danger, color_primary, color_success, color_warning, status_dot,
    subtle_chip, surface,
};
use crate::ui::components::{
    MedallionSize, icon_sized, labeled_input, led_tile, medallion, selectable_icon_tile,
    wizard_stepper,
};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use tooly_core::domains::apps::tuning::{
    DEFAULT_BROWSER_DEBLOAT_URL, DEFAULT_SOPHIA_URL, DEFAULT_WIN11_DEBLOAT_URL, DEFAULT_WINUTIL_URL,
};

pub fn render_admin(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let sec = view.data.admin_section;
    let safe = view.data.is_domain_disjoin_safe();
    let safe_col = if safe {
        color_success(cx)
    } else {
        color_danger(cx)
    };

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Header + Section Switch
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(medallion(
                            Lucide::UserShield,
                            color_accent_indigo(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(div().text_sm().font_semibold().child("Admin"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_xs()
                                .text_color(safe_col)
                                .child(icon_sized(
                                    if safe {
                                        Lucide::ShieldCheck
                                    } else {
                                        Lucide::ShieldAlert
                                    },
                                    13.0,
                                    safe_col,
                                ))
                                .child(if safe { "Safe" } else { "No Admin" }),
                        ),
                )
                .child(
                    surface(cx)
                        .p(px(3.0))
                        .rounded(px(8.0))
                        .flex()
                        .gap(px(2.0))
                        .children(
                            [
                                (AdminSection::Accounts, "Accounts"),
                                (AdminSection::Domain, "Domain"),
                                (AdminSection::Defaults, "Defaults"),
                            ]
                            .into_iter()
                            .map(|(s, lbl)| {
                                Button::new(SharedString::from(format!("adm-sec-{lbl}")))
                                    .xsmall()
                                    .with_variant(if sec == s {
                                        gpui_kit::component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_kit::component::button::ButtonVariant::Ghost
                                    })
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.data.admin_section = s;
                                        this.data.admin_detail = AdminDetail::None;
                                        cx.notify();
                                    }))
                            }),
                        ),
                ),
        )
        .child(match sec {
            AdminSection::Accounts => render_accounts(view, cx).into_any_element(),
            AdminSection::Domain => render_domain_wizard(view, cx).into_any_element(),
            AdminSection::Defaults => render_defaults(view, cx).into_any_element(),
        })
}

fn render_accounts(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();

    match view.data.admin_detail.clone() {
        AdminDetail::NewLocalAccount => {
            let is_admin = view.data.new_account_is_admin;
            return div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Button::new("adm-new-back")
                                .xsmall()
                                .secondary()
                                .icon(Lucide::ArrowLeft)
                                .label("Back")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.admin_detail = AdminDetail::None;
                                    cx.notify();
                                })),
                        )
                        .child(div().text_xs().font_semibold().child("New Local Account")),
                )
                .child(
                    surface(cx)
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(labeled_input(
                            "Username",
                            &view.inputs.new_acc_user,
                            false,
                            cx,
                        ))
                        .child(labeled_input(
                            "Password",
                            &view.inputs.new_acc_pass,
                            true,
                            cx,
                        ))
                        .child(labeled_input(
                            "Description",
                            &view.inputs.new_acc_desc,
                            false,
                            cx,
                        ))
                        .child(
                            Switch::new("adm-new-is-admin")
                                .small()
                                .checked(is_admin)
                                .label("Administrators group")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.new_account_is_admin = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div().flex().justify_end().child(
                                Button::new("adm-new-submit")
                                    .small()
                                    .primary()
                                    .disabled(busy)
                                    .label("Create")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        let u =
                                            this.inputs.new_acc_user.read(cx).value().to_string();
                                        let p =
                                            this.inputs.new_acc_pass.read(cx).value().to_string();
                                        let d =
                                            this.inputs.new_acc_desc.read(cx).value().to_string();
                                        this.inputs
                                            .new_acc_pass
                                            .update(cx, |st, cx| st.set_value("", w, cx));
                                        this.data.admin_detail = AdminDetail::None;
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
                            ),
                        ),
                )
                .into_any_element();
        }
        AdminDetail::LocalAccount(username) => {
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
            let (u1, u2, u3, u4, u5) = (
                username.clone(),
                username.clone(),
                username.clone(),
                username.clone(),
                username.clone(),
            );

            return div()
                .flex()
                .flex_col()
                .gap(px(12.0))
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
                                    Button::new("adm-acc-back")
                                        .xsmall()
                                        .secondary()
                                        .icon(Lucide::ArrowLeft)
                                        .label("Back")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.admin_detail = AdminDetail::None;
                                            cx.notify();
                                        })),
                                )
                                .child(div().text_xs().font_semibold().child(username.clone())),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("adm-acc-unlock")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(Lucide::LockOpen)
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
                                    Button::new("adm-acc-toggle")
                                        .xsmall()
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
                    surface(cx)
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(labeled_input(
                            "New Password",
                            &view.inputs.account_reset_password,
                            true,
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    Button::new("adm-acc-bak")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(Lucide::HardDriveUpload)
                                        .label("Backup Profile")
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
                                )
                                .child(
                                    Button::new("adm-acc-pw-go")
                                        .small()
                                        .primary()
                                        .disabled(busy)
                                        .label("Set Password")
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
                        ),
                )
                .child(
                    div().flex().justify_end().child(
                        Button::new("adm-acc-del")
                            .xsmall()
                            .danger()
                            .disabled(busy || !can_delete)
                            .icon(Lucide::Trash)
                            .label(if can_delete { "Remove" } else { "Protected" })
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
                )
                .into_any_element();
        }
        AdminDetail::None => {}
    }

    let accounts = view.data.local_accounts.clone();
    let current_user = view.services.host_identity.current_username();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("adm-enable-500")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .icon(Lucide::UserShield)
                                .label("Enable -500")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::EnableBuiltInAdmin, w, cx);
                                })),
                        )
                        .child(
                            Button::new("adm-new-acc")
                                .xsmall()
                                .primary()
                                .icon(Lucide::UserPlus)
                                .label("New Account")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.admin_detail = AdminDetail::NewLocalAccount;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    Button::new("adm-acc-ref")
                        .xsmall()
                        .ghost()
                        .disabled(busy)
                        .icon(Lucide::RefreshCw)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.dispatch_action(ToolyAction::RefreshLocalAccounts, w, cx);
                        })),
                ),
        )
        .child(surface(cx).overflow_hidden().flex().flex_col().children(
            accounts.into_iter().enumerate().map(|(i, acc)| {
                let uname = acc.username.clone();
                let is_cur = uname.eq_ignore_ascii_case(&current_user);
                let dot_col = if acc.is_enabled && !acc.is_locked {
                    color_success(cx)
                } else {
                    color_danger(cx)
                };
                let (ico, tint) = if acc.is_admin {
                    (Lucide::UserShield, color_primary(cx))
                } else {
                    (Lucide::UserCheck, color_success(cx))
                };
                div()
                    .id(SharedString::from(format!("adm-row-{uname}")))
                    .px(px(14.0))
                    .py(px(10.0))
                    .when(i > 0, |d| d.border_t_1().border_color(t.border))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.data.admin_detail = AdminDetail::LocalAccount(uname.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(medallion(ico, tint, MedallionSize::Sm, cx))
                            .child(div().text_xs().font_semibold().child(acc.username))
                            .children(acc.is_built_in_admin.then(|| subtle_chip("-500", cx)))
                            .children(acc.is_admin.then(|| subtle_chip("Admin", cx)))
                            .children(is_cur.then(|| subtle_chip("Current", cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(status_dot(dot_col))
                            .child(icon_sized(Lucide::ChevronRight, 14.0, t.muted_foreground)),
                    )
            }),
        ))
        .into_any_element()
}

fn render_domain_wizard(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let step = view.data.domain_wizard_step;
    let choice = view.data.domain_action_choice;
    let reach = view.data.domain_reachability.clone();
    let safe = view.data.is_domain_disjoin_safe();

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(wizard_stepper(
            "dom-wizard-stepper",
            ["Probe", "Action", "Apply"],
            step,
            cx,
            |this, idx, _, cx| {
                this.data.domain_wizard_step = idx;
                cx.notify();
            },
        ))
        .child(match step {
            0 => surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(medallion(
                            Lucide::Building2,
                            color_primary(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.domain_name).small()),
                        )
                        .child(
                            Button::new("dom-test-btn")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Test")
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
                        .flex()
                        .gap(px(8.0))
                        .child(led_tile("SRV", r.dns_srv_resolved, cx))
                        .child(led_tile("LDAP 389", r.ldap_port_open, cx))
                        .child(led_tile("SMB 445", r.smb_port_open, cx))
                        .child(led_tile("KRB 88", r.kerberos_port_open, cx))
                }))
                .child(
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_xs()
                                .text_color(if safe {
                                    color_success(cx)
                                } else {
                                    color_danger(cx)
                                })
                                .child(icon_sized(
                                    if safe {
                                        Lucide::ShieldCheck
                                    } else {
                                        Lucide::ShieldAlert
                                    },
                                    14.0,
                                    if safe {
                                        color_success(cx)
                                    } else {
                                        color_danger(cx)
                                    },
                                ))
                                .child(if safe {
                                    "Lockout Defense OK"
                                } else {
                                    "No Local Admin"
                                }),
                        )
                        .children((!safe).then(|| {
                            Button::new("dom-fix-lockout")
                                .xsmall()
                                .primary()
                                .disabled(busy)
                                .label("Enable -500")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::EnableBuiltInAdmin, w, cx);
                                }))
                        })),
                )
                .into_any_element(),
            1 => div()
                .flex()
                .gap(px(10.0))
                .child(
                    selectable_icon_tile(
                        "dom-act-unlock",
                        "Unlock User",
                        Lucide::KeyRound,
                        color_primary(cx),
                        choice == DomainActionChoice::UnlockUser,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.domain_action_choice = DomainActionChoice::UnlockUser;
                        cx.notify();
                    })),
                )
                .child(
                    selectable_icon_tile(
                        "dom-act-join",
                        "Join AD",
                        Lucide::Building2,
                        color_success(cx),
                        choice == DomainActionChoice::Join,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.domain_action_choice = DomainActionChoice::Join;
                        cx.notify();
                    })),
                )
                .child(
                    selectable_icon_tile(
                        "dom-act-disjoin",
                        "Disjoin",
                        Lucide::ShieldAlert,
                        color_danger(cx),
                        choice == DomainActionChoice::Disjoin,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.domain_action_choice = DomainActionChoice::Disjoin;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            _ => surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(match choice {
                    DomainActionChoice::UnlockUser => labeled_input(
                        "Domain sAMAccountName",
                        &view.inputs.domain_unlock_user,
                        false,
                        cx,
                    )
                    .into_any_element(),
                    DomainActionChoice::Join => div()
                        .flex()
                        .gap(px(8.0))
                        .child(labeled_input(
                            "Admin User",
                            &view.inputs.domain_join_user,
                            false,
                            cx,
                        ))
                        .child(labeled_input(
                            "Admin Password",
                            &view.inputs.domain_join_pass,
                            true,
                            cx,
                        ))
                        .into_any_element(),
                    DomainActionChoice::Disjoin => div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_xs()
                        .text_color(if safe {
                            color_warning(cx)
                        } else {
                            color_danger(cx)
                        })
                        .child(icon_sized(
                            if safe {
                                Lucide::ShieldCheck
                            } else {
                                Lucide::ShieldAlert
                            },
                            15.0,
                            if safe {
                                color_warning(cx)
                            } else {
                                color_danger(cx)
                            },
                        ))
                        .child(if safe {
                            "Disjoin to WORKGROUP (reboot required)"
                        } else {
                            "Blocked: enable Local Admin in Step 1"
                        })
                        .into_any_element(),
                })
                .into_any_element(),
        })
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("dom-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.domain_wizard_step =
                                this.data.domain_wizard_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("dom-wiz-next")
                        .small()
                        .primary()
                        .label("Next")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.domain_wizard_step =
                                (this.data.domain_wizard_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    let disjoin_blocked = choice == DomainActionChoice::Disjoin && !safe;
                    let mut btn = Button::new("dom-wiz-apply")
                        .small()
                        .disabled(busy || disjoin_blocked)
                        .label("Apply");
                    btn = if choice == DomainActionChoice::Disjoin {
                        btn.danger()
                    } else {
                        btn.primary()
                    };
                    btn.on_click(cx.listener(move |this, _, w, cx| {
                        let domain = this.inputs.domain_name.read(cx).value().to_string();
                        match choice {
                            DomainActionChoice::UnlockUser => {
                                let user =
                                    this.inputs.domain_unlock_user.read(cx).value().to_string();
                                this.dispatch_action(
                                    ToolyAction::UnlockDomainUser {
                                        domain,
                                        username: user,
                                    },
                                    w,
                                    cx,
                                );
                            }
                            DomainActionChoice::Join => {
                                let user =
                                    this.inputs.domain_join_user.read(cx).value().to_string();
                                let pass =
                                    this.inputs.domain_join_pass.read(cx).value().to_string();
                                this.inputs
                                    .domain_join_pass
                                    .update(cx, |st, cx| st.set_value("", w, cx));
                                this.dispatch_action(
                                    ToolyAction::JoinDomain {
                                        domain,
                                        username: user,
                                        password: pass,
                                    },
                                    w,
                                    cx,
                                );
                            }
                            DomainActionChoice::Disjoin => {
                                this.dispatch_action(
                                    ToolyAction::DisjoinDomain {
                                        workgroup: "WORKGROUP".into(),
                                    },
                                    w,
                                    cx,
                                );
                            }
                        }
                    }))
                }),
        )
}

fn render_defaults(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let custom_open = view.data.tuning_custom_open;

    let suites = [
        ("Win11Debloat", DEFAULT_WIN11_DEBLOAT_URL),
        ("BrowserDebloat", DEFAULT_BROWSER_DEBLOAT_URL),
        ("WinUtil", DEFAULT_WINUTIL_URL),
        ("Sophia Script", DEFAULT_SOPHIA_URL),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // 3 Visual Default Tiles
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    surface(cx)
                        .id("def-tile-chrome")
                        .flex_1()
                        .p(px(14.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::SetDefaultBrowserChrome, w, cx);
                            }
                        }))
                        .child(medallion(
                            Lucide::Globe,
                            color_primary(cx),
                            MedallionSize::Lg,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("Chrome")),
                )
                .child(
                    surface(cx)
                        .id("def-tile-foxit")
                        .flex_1()
                        .p(px(14.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::SetDefaultPdfFoxit, w, cx);
                            }
                        }))
                        .child(medallion(
                            Lucide::FileText,
                            color_warning(cx),
                            MedallionSize::Lg,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("Foxit PDF")),
                )
                .child(
                    surface(cx)
                        .id("def-tile-ublock")
                        .flex_1()
                        .p(px(14.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::ConfigureUblockPolicy, w, cx);
                            }
                        }))
                        .child(medallion(
                            Lucide::ShieldCheck,
                            color_success(cx),
                            MedallionSize::Lg,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("uBlock Lite")),
                ),
        )
        // Debloat Suites
        .child(
            surface(cx)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(medallion(
                                    Lucide::WandSparkles,
                                    color_accent_indigo(cx),
                                    MedallionSize::Sm,
                                    cx,
                                ))
                                .child(div().text_xs().font_semibold().child("Debloat Suites")),
                        )
                        .child(
                            Button::new("def-custom-url-tog")
                                .xsmall()
                                .ghost()
                                .label("Custom URL")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.tuning_custom_open = !this.data.tuning_custom_open;
                                    cx.notify();
                                })),
                        ),
                )
                .children(suites.into_iter().map(|(name, url)| {
                    let n = name.to_string();
                    let u = url.to_string();
                    div()
                        .px(px(14.0))
                        .py(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().font_medium().child(name))
                        .child(
                            Button::new(SharedString::from(format!("def-suite-{name}")))
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Launch")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RunDebloatSuite {
                                            tool_name: n.clone(),
                                            url: u.clone(),
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                }))
                .children(custom_open.then(|| {
                    div()
                        .p(px(12.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.custom_debloat_url).small()),
                        )
                        .child(
                            Button::new("def-custom-run")
                                .small()
                                .warning()
                                .disabled(busy)
                                .label("Run")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let url =
                                        this.inputs.custom_debloat_url.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::RunDebloatSuite {
                                            tool_name: "CustomDebloat".into(),
                                            url,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                })),
        )
}
