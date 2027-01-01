use crate::editor::{EditorState, features::EditorFeatures};
use crate::palette::Palette;
#[cfg(any(feature = "excalidraw", feature = "svg"))]
use crate::preview::ExcalidrawPreview;
use crate::preview::{ImagePreview, PerTab, markdown::MarkdownPreview, typst::TypstPreview};
use crate::sidebar::{
    files::FilesPanel, links::LinksPanel, outline::OutlinePanel, search::SearchPanel,
    symbols::SymbolsPanel,
};
use crate::theme::Theme;
pub use iron_sheets_app_core::state::*;

#[cfg(feature = "plugins")]
#[derive(Clone, Debug)]
pub struct HostCameraState {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub fov_deg: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub reset_seq: u64,
    pub last_sent: Option<std::time::Instant>,
    pub dirty: bool,
    pub was_dragging: bool,
}

#[cfg(feature = "plugins")]
impl HostCameraState {
    pub fn from_spec(spec: &iron_sheets_app_core::plugins::Camera3DSpec) -> Self {
        let min_d = spec.min_distance.max(0.1);
        let max_d = spec.max_distance.max(min_d);
        Self {
            yaw: spec.yaw,
            pitch: spec.pitch.clamp(-1.38, 1.38),
            distance: spec.distance.clamp(min_d, max_d),
            target: spec.target,
            fov_deg: spec.fov_deg.clamp(15.0, 110.0),
            min_distance: min_d,
            max_distance: max_d,
            reset_seq: spec.reset_seq,
            last_sent: None,
            dirty: false,
            was_dragging: false,
        }
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw - dx * 0.0075).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + dy * 0.0075).clamp(-1.38, 1.38);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let (right, up) = self.right_up_vectors();
        let scale = self.distance * 0.0018;
        for k in 0..3 {
            self.target[k] =
                (self.target[k] - right[k] * dx * scale + up[k] * dy * scale).clamp(-14.0, 14.0);
        }
    }

    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance * factor).clamp(self.min_distance, self.max_distance);
        }
    }

    fn eye_pos(&self) -> [f32; 3] {
        let cp = self.pitch.cos();
        [
            self.target[0] + self.distance * cp * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * cp * self.yaw.cos(),
        ]
    }

    fn right_up_vectors(&self) -> ([f32; 3], [f32; 3]) {
        let eye = self.eye_pos();
        let fwd = norm3(sub3(self.target, eye));
        let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
        let up = cross3(right, fwd);
        (right, up)
    }

    pub fn gpu_uniforms(&self, aspect: f32) -> crate::plugin_gpu::GpuCamera3D {
        let eye = self.eye_pos();
        let f = norm3(sub3(self.target, eye));
        let s = norm3(cross3(f, [0.0, 1.0, 0.0]));
        let u = cross3(s, f);
        let view = [
            s[0],
            u[0],
            -f[0],
            0.0,
            s[1],
            u[1],
            -f[1],
            0.0,
            s[2],
            u[2],
            -f[2],
            0.0,
            -dot3(s, eye),
            -dot3(u, eye),
            dot3(f, eye),
            1.0,
        ];
        let asp = if aspect.is_finite() && aspect > 0.01 {
            aspect
        } else {
            1.0
        };
        let near = 0.08_f32;
        let far = 100.0_f32;
        let cot = 1.0 / (self.fov_deg.to_radians() * 0.5).tan();
        let nf = 1.0 / (near - far);
        let proj = [
            cot / asp,
            0.0,
            0.0,
            0.0,
            0.0,
            cot,
            0.0,
            0.0,
            0.0,
            0.0,
            (far + near) * nf,
            -1.0,
            0.0,
            0.0,
            (2.0 * far * near) * nf,
            0.0,
        ];
        let view_proj = mul_mat4(proj, view);
        let inv_view_proj = invert_mat4(view_proj).unwrap_or([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]);
        crate::plugin_gpu::GpuCamera3D {
            view_proj,
            inv_view_proj,
            cam_pos: eye,
            cam_right: s,
            cam_up: u,
        }
    }
}

#[cfg(feature = "plugins")]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[cfg(feature = "plugins")]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(feature = "plugins")]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(feature = "plugins")]
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-6 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(feature = "plugins")]
fn mul_mat4(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out
}

#[cfg(feature = "plugins")]
fn invert_mat4(m: [f32; 16]) -> Option<[f32; 16]> {
    let mut inv = [0.0_f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
        + m[9] * m[7] * m[14]
        + m[13] * m[6] * m[11]
        - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
        - m[8] * m[7] * m[14]
        - m[12] * m[6] * m[11]
        + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
        + m[8] * m[7] * m[13]
        + m[12] * m[5] * m[11]
        - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
        - m[8] * m[6] * m[13]
        - m[12] * m[5] * m[10]
        + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
        - m[9] * m[3] * m[14]
        - m[13] * m[2] * m[11]
        + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
        + m[8] * m[3] * m[14]
        + m[12] * m[2] * m[11]
        - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
        - m[8] * m[3] * m[13]
        - m[12] * m[1] * m[11]
        + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
        + m[8] * m[2] * m[13]
        + m[12] * m[1] * m[10]
        - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
        + m[5] * m[3] * m[14]
        + m[13] * m[2] * m[7]
        - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
        - m[4] * m[3] * m[14]
        - m[12] * m[2] * m[7]
        + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
        + m[4] * m[3] * m[13]
        + m[12] * m[1] * m[7]
        - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
        - m[4] * m[2] * m[13]
        - m[12] * m[1] * m[6]
        + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
        - m[5] * m[3] * m[10]
        - m[9] * m[2] * m[7]
        + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
        + m[4] * m[3] * m[10]
        + m[8] * m[2] * m[7]
        - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
        - m[4] * m[3] * m[9]
        - m[8] * m[1] * m[7]
        + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
        + m[4] * m[2] * m[9]
        + m[8] * m[1] * m[6]
        - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if !det.is_finite() || det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    for v in &mut inv {
        *v *= inv_det;
    }
    Some(inv)
}

#[cfg(feature = "plugins")]
pub struct PluginRuntime {
    pub app_start: std::time::Instant,
    pub last_activity: std::time::Instant,
    pub last_tab: Option<(u64, Option<std::path::PathBuf>)>,
    pub last_focus: bool,
    pub last_pointer_sent: Option<std::time::Instant>,
    pub frame_count: u64,
    pub active_pane_rect: Option<(u64, [f32; 4])>,
    pub pane_cameras: rustc_hash::FxHashMap<(String, String), HostCameraState>,
    pub dragging_camera_pane: bool,
}

#[cfg(feature = "plugins")]
impl Default for PluginRuntime {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Self {
            app_start: now,
            last_activity: now,
            last_tab: None,
            last_focus: true,
            last_pointer_sent: None,
            frame_count: 0,
            active_pane_rect: None,
            pane_cameras: rustc_hash::FxHashMap::default(),
            dragging_camera_pane: false,
        }
    }
}

#[derive(Default)]
pub struct EguiUi {
    pub theme: Theme,
    pub fonts_loading: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub search: SearchPanel,
    pub outline: OutlinePanel,
    pub history: crate::sidebar::history::HistoryPanel,
    pub links: LinksPanel,
    pub symbols: SymbolsPanel,
    pub tags: crate::sidebar::tags::TagsPanel,
    #[cfg(feature = "git")]
    pub git: crate::sidebar::git::GitPanel,
    #[cfg(feature = "git")]
    pub git_dialogs: crate::git_dialogs::GitDialogs,
    #[cfg(feature = "git")]
    pub git_hunk: crate::git_hunk::HunkPopup,
    #[cfg(feature = "calendar")]
    pub calendar: iron_sheets_app_core::calendar::CalendarModel,
    #[cfg(feature = "plugins")]
    pub plugins: crate::sidebar::plugins::PluginsPanel,
    #[cfg(feature = "plugins")]
    pub plugin_replace: Vec<(String, std::path::PathBuf)>,
    #[cfg(feature = "plugins")]
    pub plugin_assets: crate::plugin_assets::PluginAssets,
    #[cfg(feature = "plugins")]
    pub last_theme_sent_gen: u64,
    #[cfg(feature = "plugins")]
    pub plugin_rt: PluginRuntime,
    #[cfg(feature = "plugins")]
    pub plugin_gpu: std::sync::Arc<parking_lot::Mutex<crate::plugin_gpu::PluginGpu>>,
    #[cfg(feature = "plugins")]
    pub gpu_frame: crate::plugin_gpu::GpuFrameInfo,
    pub palette: Palette,
    pub md_preview: MarkdownPreview,
    pub page_popup: crate::preview::popup::PagePopup,
    pub typst_preview: TypstPreview,
    #[cfg(feature = "d2")]
    pub d2_export: crate::d2_export::D2Export,
    pub editor_features: EditorFeatures,
    pub editor: EditorState,
    pub files: FilesPanel,
    pub tree_clip: Vec<std::path::PathBuf>,
    pub trees: crate::sidebar::trees::Trees,
    pub image_preview: PerTab<ImagePreview, std::path::PathBuf>,
    pub newtab: crate::newtab::NewTabUi,
    pub eff: iron_sheets_app_core::effective::EffCache,
    #[cfg(any(feature = "excalidraw", feature = "svg"))]
    pub excalidraw_preview: ExcalidrawPreview,
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    pub to_math: crate::to_math::ToMath,
    #[cfg(feature = "office")]
    pub sheets: crate::sheet_view::Sheets,
    #[cfg(all(windows, feature = "office", feature = "pdf-view"))]
    pub office_exact: crate::office_exact::ExactViews,
    #[cfg(feature = "pdf-view")]
    pub pdf_preview: crate::pdf::PdfPreview,
    pub dock: crate::dock::Dock,
    #[cfg(feature = "kanban")]
    pub kanban: crate::kanban::Boards,
    pub split_shadows: rustc_hash::FxHashMap<u64, iron_sheets_app_core::tabs::Tab>,
    pub regex_help: bool,
    #[cfg(feature = "graph")]
    pub graph: crate::graph::GraphUi,
    pub settings_win: Option<crate::settings::SettingsWindow>,
    pub menu_focus: Option<(egui::Id, Option<egui::text_edit::TextEditState>)>,
    pub return_focus: Option<egui::Id>,
    pub modal_shown: bool,
    pub focus_tab: Option<(u64, u64)>,
    pub modals_at: egui::ViewportId,
    pub modal_focus: Option<egui::Id>,
    pub typed_early: String,
}

pub type AppState = iron_sheets_app_core::state::AppState<EguiUi>;

pub fn new_state(
    waker: std::sync::Arc<dyn iron_sheets_app_core::platform::Waker>,
    opts: AppOptions,
) -> AppState {
    AppState::new(waker, opts, EguiUi::default())
}

#[cfg(all(test, feature = "plugins"))]
mod tests {
    use super::*;

    #[test]
    fn camera_matrices_invert_and_centre_the_target() {
        let target = [1.5, -0.5, 2.0];
        let cam = HostCameraState::from_spec(&iron_sheets_app_core::plugins::Camera3DSpec {
            yaw: 2.1,
            pitch: -0.7,
            distance: 9.0,
            target,
            fov_deg: 70.0,
            min_distance: 1.0,
            max_distance: 20.0,
            reset_seq: 0,
        });
        let u = cam.gpu_uniforms(1.7);
        let id = mul_mat4(u.view_proj, u.inv_view_proj);
        for (i, v) in id.iter().enumerate() {
            let want = if i % 5 == 0 { 1.0 } else { 0.0 };
            assert!((v - want).abs() < 1e-3, "element {i}: {v}");
        }
        let m = u.view_proj;
        let clip: [f32; 4] = std::array::from_fn(|r| {
            m[r] * target[0] + m[4 + r] * target[1] + m[8 + r] * target[2] + m[12 + r]
        });
        assert!(clip[3] > 0.0);
        assert!((clip[0] / clip[3]).abs() < 1e-4 && (clip[1] / clip[3]).abs() < 1e-4);
    }
}
