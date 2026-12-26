pub mod office;
pub mod office_c2r;
pub mod outlook;
pub mod packages;
pub mod tuning;
pub mod winget_parser;

pub use office::OfficeService;
pub use office_c2r::{
    ODT_CDN_SETUP_URL, ODT_DOWNLOAD_CENTER_URL, OFFICE_C2R_PRODUCTS, OFFICE_SPP_APPLICATION_ID,
    OfficeC2rService, describe_odt_exit_code, find_office_product, office_app_display_name,
};
pub use outlook::{OutlookService, decode_mapi_ansi, decode_mapi_unicode};
pub use packages::{PackageService, compare_versions};
pub use tuning::TuningService;
pub use winget_parser::WingetCliParser;
