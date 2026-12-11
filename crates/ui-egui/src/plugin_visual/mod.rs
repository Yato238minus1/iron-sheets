pub mod galaxy;
pub mod galaxy_gl;

#[derive(Default)]
pub struct PluginVisualState {
    pub galaxy: galaxy::GalaxyPanel,
}

impl PluginVisualState {
    pub fn destroy(&self, gl: &eframe::glow::Context) {
        self.galaxy.destroy(gl);
    }
}
