pub mod office;
pub mod outlook;
pub mod packages;
pub mod tuning;
pub mod winget_parser;

pub use office::OfficeService;
pub use outlook::{OutlookService, decode_mapi_ansi, decode_mapi_unicode};
pub use packages::PackageService;
pub use tuning::TuningService;
pub use winget_parser::WingetCliParser;
