mod active;
mod applications;
mod niri;
mod tray;

use san_core::Provider;

pub use applications::{
    ApplicationLaunchError, ApplicationLoadWarning, DesktopFileError,
    prepare_executable_search_path,
};

#[linkme::distributed_slice(san_core::BUILTIN_PROVIDERS)]
fn active_provider() -> Box<dyn Provider> {
    Box::new(active::Active::load())
}

#[linkme::distributed_slice(san_core::BUILTIN_PROVIDERS)]
fn applications_provider() -> Box<dyn Provider> {
    Box::new(applications::Applications::load())
}

#[linkme::distributed_slice(san_core::BUILTIN_PROVIDERS)]
fn tray_provider() -> Box<dyn Provider> {
    Box::new(tray::Tray::load())
}
