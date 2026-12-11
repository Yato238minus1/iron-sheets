pub mod codeblock;
pub mod crt;
pub mod galaxy;
pub mod galaxy_gl;
pub mod spotlight;

#[derive(Default)]
pub struct PluginVisualState {
    pub crt: crt::CrtState,
    pub galaxy: galaxy::GalaxyPanel,
    pub spotlight: spotlight::SpotlightState,
}

impl PluginVisualState {
    pub fn destroy(&self, gl: &eframe::glow::Context) {
        self.crt.destroy(gl);
        self.galaxy.destroy(gl);
        self.spotlight.destroy(gl);
    }
}
