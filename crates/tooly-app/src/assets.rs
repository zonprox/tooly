use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub use gpui_kit::assets::IconName as Lucide;

gpui_kit::assets::icon_assets!(
    ExtraLucideAssets,
    [
        HeartPulse,
        Stethoscope,
        Package,
        HardDriveUpload,
        UserShield,
        ShieldCheck,
        ShieldAlert,
        MonitorCog,
        BroomSparkles,
        Sparkles,
        Wifi,
        EthernetPort,
        Router,
        Laptop,
        Printer,
        FolderSync,
        Mail,
        FileSpreadsheet,
        Presentation,
        KeyRound,
        DatabaseZap,
        ClockCheck,
        Boxes,
        Keyboard,
        Archive,
        Monitor,
        Wrench,
        FolderBookmark,
        CloudCheck,
        BadgeCheck,
        Trash,
        WandSparkles,
        ScanSearch,
        Server,
        Layers,
        Zap,
        Terminal,
        ArchiveRestore,
        FolderSymlink,
        UserPlus,
        UserCheck,
        LockOpen,
        Download,
    ]
);

/// Composite asset source bundling default GPUI Component icons plus Tooly's custom Lucide set.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToolyAssets;

impl AssetSource for ToolyAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Ok(Some(bytes)) = ExtraLucideAssets.load(path) {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit::assets::Assets.list(path)?;
        if let Ok(extra) = ExtraLucideAssets.list(path) {
            items.extend(extra);
        }
        Ok(items)
    }
}
