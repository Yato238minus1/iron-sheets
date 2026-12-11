pub mod galaxy;
pub mod galaxy_gl;
pub mod spotlight;

#[derive(Default)]
pub struct PluginVisualState {
    pub galaxy: galaxy::GalaxyPanel,
    pub spotlight: spotlight::SpotlightState,
}

impl PluginVisualState {
    pub fn destroy(&self, gl: &eframe::glow::Context) {
        self.galaxy.destroy(gl);
        self.spotlight.destroy(gl);
    }
}
