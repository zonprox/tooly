use crate::assets::Lucide;
use crate::state::{BackupMode, ToolyAction};
use crate::theme::{
    color_accent_cyan, color_accent_indigo, color_danger, color_primary, color_success,
    color_warning, disk_color, surface,
};
use crate::ui::components::{
    MedallionSize, icon_sized, medallion, mini_bar, selectable_icon_tile, wizard_stepper,
};
use crate::ui::shell::{PathPickerKind, ToolyWorkbench};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use tooly_core::models::{CertExportFormat, CertStoreLocation};
use tooly_core::utilities::formatters::format_bytes;

pub fn render_backup(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let mode = view.data.backup_mode;
    let profile = view.data.profile_map.clone();
    let username = profile
        .as_ref()
        .map(|p| p.username.clone())
        .unwrap_or_else(|| view.services.host_identity.current_username());
    let onedrive = profile.as_ref().is_some_and(|p| p.is_onedrive_redirected);
    let dest_preview = view.inputs.backup_dest_dir.read(cx).value().to_string();

    let free_bytes = view.data.telemetry.system_drive_free_bytes;
    let free_pct = view.data.telemetry.system_drive_free_percent() as f32;

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Header + Backup / Restore Mode Switch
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
                            Lucide::HardDriveUpload,
                            color_primary(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(div().text_sm().font_semibold().child("Backup"))
                        .children(onedrive.then(|| {
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(t.muted)
                                .text_color(t.muted_foreground)
                                .text_xs()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(icon_sized(Lucide::CloudCheck, 12.0, color_primary(cx)))
                                .child("OneDrive")
                        })),
                )
                .child(
                    surface(cx)
                        .p(px(3.0))
                        .rounded(px(8.0))
                        .flex()
                        .gap(px(2.0))
                        .child(
                            Button::new("bak-mode-backup")
                                .xsmall()
                                .with_variant(if mode == BackupMode::Backup {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("Backup")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_mode = BackupMode::Backup;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("bak-mode-restore")
                                .xsmall()
                                .with_variant(if mode == BackupMode::Restore {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("Restore")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.backup_mode = BackupMode::Restore;
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Visual 3-Node Pipeline Strip
        .child(
            surface(cx)
                .px(px(14.0))
                .py(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(medallion(
                            Lucide::Laptop,
                            color_primary(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .child(username.clone()),
                        ),
                )
                .child(div().flex_1().h(px(1.5)).bg(t.border))
                .child(medallion(
                    Lucide::BadgeCheck,
                    color_success(cx),
                    MedallionSize::Sm,
                    cx,
                ))
                .child(div().flex_1().h(px(1.5)).bg(t.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .max_w(px(210.0))
                        .child(medallion(
                            Lucide::HardDrive,
                            color_accent_cyan(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .truncate()
                                .child(if mode == BackupMode::Backup {
                                    dest_preview.clone()
                                } else {
                                    view.inputs.restore_src_dir.read(cx).value().to_string()
                                }),
                        ),
                ),
        )
        .child(match mode {
            BackupMode::Backup => {
                render_backup_wizard(view, free_bytes, free_pct, &username, busy, cx)
                    .into_any_element()
            }
            BackupMode::Restore => render_restore_wizard(view, busy, cx).into_any_element(),
        })
}

fn render_backup_wizard(
    view: &mut ToolyWorkbench,
    free_bytes: u64,
    free_pct: f32,
    username: &str,
    busy: bool,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let step = view.data.backup_wizard_step;
    let inc_bm = view.data.backup_bookmarks;
    let inc_certs = view.data.backup_certs;
    let cert_loc = view.data.backup_cert_location;
    let cert_fmt = view.data.backup_cert_format;
    let mirror = view.data.backup_mirror;
    let manifest = view.data.backup_manifest;
    let dest = view.inputs.backup_dest_dir.read(cx).value().to_string();

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(wizard_stepper(
            "bak-wizard-stepper",
            ["Data", "Target", "Run"],
            step,
            cx,
            |this, idx, _, cx| {
                this.data.backup_wizard_step = idx;
                cx.notify();
            },
        ))
        .child(match step {
            0 => div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(selectable_icon_tile(
                            "bak-tile-prof",
                            "Profile",
                            Lucide::FolderSync,
                            color_primary(cx),
                            true,
                            cx,
                        ))
                        .child(
                            selectable_icon_tile(
                                "bak-tile-bm",
                                "Bookmarks",
                                Lucide::FolderBookmark,
                                color_warning(cx),
                                inc_bm,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.backup_bookmarks = !this.data.backup_bookmarks;
                                cx.notify();
                            })),
                        )
                        .child(
                            selectable_icon_tile(
                                "bak-tile-certs",
                                "Certificates",
                                Lucide::KeyRound,
                                color_accent_indigo(cx),
                                inc_certs,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.backup_certs = !this.data.backup_certs;
                                cx.notify();
                            })),
                        )
                        .child(
                            selectable_icon_tile(
                                "bak-tile-sha",
                                "SHA-256",
                                Lucide::BadgeCheck,
                                color_success(cx),
                                manifest,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.backup_manifest = !this.data.backup_manifest;
                                cx.notify();
                            })),
                        ),
                )
                .children(inc_certs.then(|| {
                    surface(cx)
                        .p(px(12.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Button::new("bak-cert-cu")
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
                            Button::new("bak-cert-lm")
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
                            Button::new("bak-cert-pfx")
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
                            Button::new("bak-cert-cer")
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
                    Switch::new("bak-mirror-sw")
                        .small()
                        .checked(mirror)
                        .label("Robocopy /MIR")
                        .on_change(cx.listener(|this, v, _, cx| {
                            this.data.backup_mirror = *v;
                            cx.notify();
                        })),
                )
                .into_any_element(),
            1 => surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child("Target Folder"),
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
                            Button::new("bak-browse")
                                .small()
                                .secondary()
                                .icon(Lucide::Folder)
                                .label("Browse")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.pick_path_async(
                                        PathPickerKind::Folder,
                                        this.inputs.backup_dest_dir.clone(),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(mini_bar(
                            (100.0 - free_pct).clamp(5.0, 100.0),
                            disk_color(free_bytes, cx),
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .child(format!("{} free", format_bytes(free_bytes)))
                                .child(div().text_color(color_success(cx)).child("1.2x Guard")),
                        ),
                )
                .into_any_element(),
            _ => surface(cx)
                .p(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .font_family(t.mono_font_family.clone())
                .text_xs()
                .child(username.to_string())
                .child(icon_sized(Lucide::ArrowRight, 14.0, t.muted_foreground))
                .child(div().flex_1().truncate().child(dest))
                .child(div().text_color(color_success(cx)).child(if manifest {
                    "SHA-256"
                } else {
                    "Copy"
                }))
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
                    Button::new("bak-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.backup_wizard_step =
                                this.data.backup_wizard_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("bak-wiz-next")
                        .small()
                        .primary()
                        .label("Next")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.backup_wizard_step =
                                (this.data.backup_wizard_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    Button::new("bak-wiz-run")
                        .small()
                        .primary()
                        .disabled(busy)
                        .label("Start")
                        .on_click(cx.listener(|this, _, w, cx| {
                            let d = this.inputs.backup_dest_dir.read(cx).value().to_string();
                            let pw = this.inputs.backup_cert_pass.read(cx).value().to_string();
                            this.inputs
                                .backup_cert_pass
                                .update(cx, |st, cx| st.set_value("", w, cx));
                            this.dispatch_action(
                                ToolyAction::ExecuteProfileBackup {
                                    username: None,
                                    dest_dir: d,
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
                        }))
                }),
        )
}

fn render_restore_wizard(
    view: &mut ToolyWorkbench,
    busy: bool,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let step = view.data.restore_wizard_step;
    let val = view.data.last_backup_validation.clone();
    let intact = val.as_ref().is_some_and(|v| v.is_intact);

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(wizard_stepper(
            "res-wizard-stepper",
            ["Source", "Verify", "Restore"],
            step,
            cx,
            |this, idx, _, cx| {
                let can_enter_restore = this
                    .data
                    .last_backup_validation
                    .as_ref()
                    .is_some_and(|v| v.is_intact);
                if idx < 2 || can_enter_restore {
                    this.data.restore_wizard_step = idx;
                    cx.notify();
                }
            },
        ))
        .child(match step {
            0 => surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child("Backup Folder"),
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
                                .secondary()
                                .icon(Lucide::Folder)
                                .label("Browse")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.pick_path_async(
                                        PathPickerKind::Folder,
                                        this.inputs.restore_src_dir.clone(),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .into_any_element(),
            1 => surface(cx)
                .p(px(14.0))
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
                                .child(medallion(
                                    Lucide::BadgeCheck,
                                    if intact {
                                        color_success(cx)
                                    } else {
                                        color_primary(cx)
                                    },
                                    MedallionSize::Sm,
                                    cx,
                                ))
                                .child(div().text_xs().font_semibold().child("SHA-256")),
                        )
                        .child(
                            Button::new("res-validate")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Verify")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let dir =
                                        this.inputs.restore_src_dir.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::ValidateBackupManifest { backup_dir: dir },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(val.map(|v| {
                    let col = if v.is_intact {
                        color_success(cx)
                    } else {
                        color_danger(cx)
                    };
                    let total = (v.matched_count + v.missing_count + v.corrupted_count).max(1);
                    let pct = (v.matched_count as f32 / total as f32) * 100.0;
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(mini_bar(pct, col, cx))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .text_color(col)
                                .child(format!("{} matched", v.matched_count))
                                .child(format!(
                                    "{} missing | {} corrupt",
                                    v.missing_count, v.corrupted_count
                                )),
                        )
                }))
                .into_any_element(),
            _ => surface(cx)
                .p(px(14.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(medallion(
                    Lucide::ArchiveRestore,
                    color_success(cx),
                    MedallionSize::Md,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_xs().font_semibold().child("Verified"))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .text_color(t.muted_foreground)
                                .child(view.inputs.restore_src_dir.read(cx).value().to_string()),
                        ),
                )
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
                    Button::new("res-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.restore_wizard_step =
                                this.data.restore_wizard_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("res-wiz-next")
                        .small()
                        .primary()
                        .disabled(step == 1 && !intact)
                        .label("Next")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.restore_wizard_step =
                                (this.data.restore_wizard_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    Button::new("res-wiz-run")
                        .small()
                        .danger()
                        .disabled(busy || !intact)
                        .label("Restore")
                        .on_click(cx.listener(|this, _, w, cx| {
                            let dir = this.inputs.restore_src_dir.read(cx).value().to_string();
                            this.dispatch_action(
                                ToolyAction::RestoreProfileData {
                                    backup_dir: dir,
                                    target_user: None,
                                },
                                w,
                                cx,
                            );
                        }))
                }),
        )
}
