pub mod galaxy;

use crate::modules::Module;

#[derive(Default)]
pub struct LarpModule;

impl Module for LarpModule {
    fn id(&self) -> &'static str {
        crate::modules::LARP
    }
}
