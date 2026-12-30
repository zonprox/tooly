use crate::models::{BrowserOptionId, SupportedBrowser};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserPolicyVal {
    DWord(u32),
}

#[derive(Debug, Clone, Copy)]
pub struct BrowserPolicyEntry {
    pub name: &'static str,
    pub value: BrowserPolicyVal,
}

const fn dword(name: &'static str, value: u32) -> BrowserPolicyEntry {
    BrowserPolicyEntry {
        name,
        value: BrowserPolicyVal::DWord(value),
    }
}

// ---------- Google Chrome Safe Policies ----------
// Strictly preserves Sign-In, Sync, Cookies, Passwords, Site Permissions, and Safe Browsing.

const CHROME_TELEMETRY: &[BrowserPolicyEntry] = &[
    dword("MetricsReportingEnabled", 0),
    dword("FeedbackSurveysEnabled", 0),
    dword("UserFeedbackAllowed", 0),
    dword("SafeBrowsingSurveysEnabled", 0),
    dword("DomainReliabilityAllowed", 0),
    dword("UrlKeyedAnonymizedDataCollectionEnabled", 0),
    dword("WebRtcEventLogCollectionAllowed", 0),
    dword("WebRtcTextLogCollectionAllowed", 0),
];

const CHROME_AI: &[BrowserPolicyEntry] = &[
    dword("GenAiDefaultSettings", 2),
    dword("AIModeSettings", 1),
    dword("AutofillGenAiSettings", 2),
    dword("CreateThemesSettings", 2),
    dword("DevToolsGenAiSettings", 2),
    dword("GeminiSettings", 1),
    dword("GeminiActOnWebSettings", 1),
    dword("GeminiChromeFileUploadSettings", 1),
    dword("GenAILocalFoundationalModelSettings", 1),
    dword("HelpMeWriteSettings", 2),
    dword("TabCompareSettings", 2),
    dword("SearchContentSharingSettings", 1),
    dword("SmartTabSharingSettings", 1),
    dword("ThirdPartyAiChatSettings", 1),
    dword("BuiltInAIAPIsEnabled", 0),
];

const CHROME_ADS_BLOAT: &[BrowserPolicyEntry] = &[
    dword("PromotionsEnabled", 0),
    dword("NTPCardsVisible", 0),
    dword("ShoppingListEnabled", 0),
    dword("SideSearchEnabled", 0),
    dword("GoogleSearchSidePanelEnabled", 0),
    dword("MediaRecommendationsEnabled", 0),
    dword("BrowserLabsEnabled", 0),
    dword("DefaultBrowserSettingEnabled", 0),
];

const CHROME_BACKGROUND: &[BrowserPolicyEntry] = &[dword("BackgroundModeEnabled", 0)];

const CHROME_OBSOLETE: &[&str] = &[
    "HistorySearchSettings",
    "RelatedWebsiteSetsEnabled",
    "SafeBrowsingExtendedReportingEnabled",
    "SuggestedContentEnabled",
    "GenAIWallpaperSettings",
    "GenAISmartGroupingSettings",
];

// ---------- Microsoft Edge Safe Policies ----------
// Strictly preserves Sign-In, Sync, Cookies, Passwords, Site Permissions, and SmartScreen.

const EDGE_TELEMETRY: &[BrowserPolicyEntry] = &[
    dword("DiagnosticData", 0),
    dword("PersonalizationReportingEnabled", 0),
    dword("Edge3PSerpTelemetryEnabled", 0),
    dword("UrlDiagnosticDataEnabled", 0),
    dword("ExperimentationAndConfigurationServiceControl", 0),
    dword("FeedbackSurveysEnabled", 0),
    dword("UserFeedbackAllowed", 0),
    dword("ConfigureDoNotTrack", 1),
];

const EDGE_AI: &[BrowserPolicyEntry] = &[
    dword("EdgeCopilotEnabled", 0),
    dword("Microsoft365CopilotChatIconEnabled", 0),
    dword("CopilotNewTabPageEnabled", 0),
    dword("AllowBrowsingWithCopilot", 0),
    dword("ComposeInlineEnabled", 0),
    dword("AIGenThemesEnabled", 0),
    dword("EdgeHistoryAISearchEnabled", 0),
    dword("CopilotAddressBarSuggestionsEnabled", 0),
    dword("ShareBrowsingHistoryWithCopilotSearchAllowed", 0),
];

const EDGE_ADS_BLOAT: &[BrowserPolicyEntry] = &[
    dword("HideFirstRunExperience", 1),
    dword("HubsSidebarEnabled", 0),
    dword("StandaloneHubsSidebarEnabled", 0),
    dword("EdgeShoppingAssistantEnabled", 0),
    dword("ShowMicrosoftRewards", 0),
    dword("ShowRecommendationsEnabled", 0),
    dword("NewTabPageContentEnabled", 0),
    dword("NewTabPageBingChatEnabled", 0),
    dword("NewTabPageQuickLinksEnabled", 0),
    dword("NewTabPageHideDefaultTopSites", 1),
    dword("NewTabPageAppLauncherEnabled", 0),
    dword("BingAdsSuppression", 1),
    dword("EdgeWorkspacesEnabled", 0),
    dword("EdgeEDropEnabled", 0),
    dword("DefaultBrowserSettingsCampaignEnabled", 0),
    dword("MicrosoftEdgeInsiderPromotionEnabled", 0),
    dword("ShowAcrobatSubscriptionButton", 0),
    dword("AllowGamesMenu", 0),
    dword("PromotionalTabsEnabled", 0),
    dword("WebWidgetAllowed", 0),
];

const EDGE_BACKGROUND: &[BrowserPolicyEntry] = &[
    dword("BackgroundModeEnabled", 0),
    dword("StartupBoostEnabled", 0),
];

const EDGE_OBSOLETE: &[&str] = &[
    "EdgeDiscoverEnabled",
    "EdgeCollectionsEnabled",
    "CryptoWalletEnabled",
    "EdgeFollowEnabled",
    "EdgeEnhanceImagesEnabled",
    "GamerModeEnabled",
    "MathSolverEnabled",
    "OutlookHubMenuEnabled",
];

// Official store entries for uBlock Origin Lite (Manifest V3)
pub const CHROME_UBLOCK_ID: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
pub const CHROME_UBLOCK_FORCELIST: &str =
    "ddkjiahejlhfcafbddmgiahcphecmpfh;https://clients2.google.com/service/update2/crx";

pub const EDGE_UBLOCK_ID: &str = "cimighlppcgcoapaliogpjjdehbnofhn";
pub const EDGE_UBLOCK_FORCELIST: &str =
    "cimighlppcgcoapaliogpjjdehbnofhn;https://edge.microsoft.com/extensionwebstorebase/v1/crx";

pub fn policies_for(
    browser: SupportedBrowser,
    option: BrowserOptionId,
) -> &'static [BrowserPolicyEntry] {
    match (browser, option) {
        (SupportedBrowser::Chrome, BrowserOptionId::Telemetry) => CHROME_TELEMETRY,
        (SupportedBrowser::Chrome, BrowserOptionId::AiCopilot) => CHROME_AI,
        (SupportedBrowser::Chrome, BrowserOptionId::AdsAndBloat) => CHROME_ADS_BLOAT,
        (SupportedBrowser::Chrome, BrowserOptionId::BackgroundMode) => CHROME_BACKGROUND,
        (SupportedBrowser::Edge, BrowserOptionId::Telemetry) => EDGE_TELEMETRY,
        (SupportedBrowser::Edge, BrowserOptionId::AiCopilot) => EDGE_AI,
        (SupportedBrowser::Edge, BrowserOptionId::AdsAndBloat) => EDGE_ADS_BLOAT,
        (SupportedBrowser::Edge, BrowserOptionId::BackgroundMode) => EDGE_BACKGROUND,
        (_, BrowserOptionId::UblockOriginLite) => &[],
    }
}

pub const fn ublock_forcelist_spec(browser: SupportedBrowser) -> (&'static str, &'static str) {
    match browser {
        SupportedBrowser::Chrome => (CHROME_UBLOCK_ID, CHROME_UBLOCK_FORCELIST),
        SupportedBrowser::Edge => (EDGE_UBLOCK_ID, EDGE_UBLOCK_FORCELIST),
    }
}

pub const fn obsolete_policy_names(browser: SupportedBrowser) -> &'static [&'static str] {
    match browser {
        SupportedBrowser::Chrome => CHROME_OBSOLETE,
        SupportedBrowser::Edge => EDGE_OBSOLETE,
    }
}
