pub mod clean;
mod generated;
mod sibling;

#[path = "redirected.rs"]
mod redirected;

#[cfg(target_os = "linux")]
#[path = "generated/choice.rs"]
mod choice;
#[cfg(not(target_os = "linux"))]
#[path = "choice.rs"]
mod choice;

use crate::generated as generated_alias;

pub fn boundary() {
    generated_alias::generated_function();
    self::redirected::redirected_function();
    renamed::shared_function();
    choice::selected();
}
