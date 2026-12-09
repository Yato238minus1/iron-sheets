use egui_kittest::Harness;
use iron_sheets::icons::{self, Icon};

const ALL: &[Icon] = &[
    Icon::Copy,
    Icon::Check,
    Icon::Window,
    Icon::Fullscreen,
    Icon::ZoomIn,
    Icon::ZoomOut,
    Icon::Reset,
    Icon::Up,
    Icon::Down,
    Icon::Close,
    Icon::Minimize,
    Icon::Maximize,
    Icon::Folder,
    Icon::Search,
    Icon::List,
    Icon::Link,
    Icon::Sigma,
    Icon::Calendar,
    #[cfg(feature = "git")]
    Icon::GitBranch,
    Icon::More,
    Icon::Grip,
    Icon::GripH,
    Icon::Plus,
    Icon::Minus,
    Icon::Left,
    Icon::Right,
    Icon::Back,
    Icon::Forward,
    Icon::Undo,
    Icon::Redo,
    Icon::Trash,
    Icon::Edit,
    Icon::External,
    Icon::Source,
    Icon::Live,
    Icon::Split,
    Icon::Preview,
    Icon::Sync,
    Icon::Sort,
    Icon::Fit,
    Icon::FitWidth,
    Icon::FitHeight,
    Icon::ActualSize,
    Icon::Contrast,
    Icon::Case,
    Icon::Word,
    Icon::Regex,
    Icon::Today,
    #[cfg(feature = "git")]
    Icon::Push,
    #[cfg(feature = "git")]
    Icon::Pull,
    #[cfg(feature = "git")]
    Icon::Fetch,
    #[cfg(feature = "git")]
    Icon::Remotes,
    #[cfg(feature = "git")]
    Icon::Stage,
];

const COLS: usize = 8;
const CELL: f32 = 40.0;
const SIDE: f32 = 18.0;

fn cell(i: usize) -> egui::Rect {
    let min = egui::pos2((i % COLS) as f32 * CELL, (i / COLS) as f32 * CELL);
    egui::Rect::from_min_size(min, egui::vec2(CELL, CELL))
}

fn sheet(dark: bool, ppp: f32) -> image::RgbaImage {
    let rows = ALL.len().div_ceil(COLS);
    let bg = if dark {
        egui::Color32::from_gray(30)
    } else {
        egui::Color32::from_gray(250)
    };
    let fg = if dark {
        egui::Color32::from_gray(220)
    } else {
        egui::Color32::from_gray(40)
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(COLS as f32 * CELL, rows as f32 * CELL))
        .with_pixels_per_point(ppp)
        .build_ui(move |ui| {
            let p = ui.painter();
            p.rect_filled(ui.ctx().content_rect(), 0.0, bg);
            for (i, &icon) in ALL.iter().enumerate() {
                let r = egui::Rect::from_center_size(cell(i).center(), egui::vec2(SIDE, SIDE));
                icons::paint(p, r, icon, fg);
            }
        });
    h.run();
    let _g = crate::common::GPU_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    h.render().expect("render")
}

#[test]
fn every_icon_draws_inside_its_box_and_the_sheet_is_saved() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
    std::fs::create_dir_all(&dir).expect("shots dir");
    for dark in [false, true] {
        for ppp in [1.0f32, 2.0] {
            let img = sheet(dark, ppp);
            let name = format!(
                "icons-sheet-{}-{}x",
                if dark { "dark" } else { "light" },
                ppp as u32
            );
            img.save(dir.join(format!("{name}.png"))).expect("save png");
            let bg = *img.get_pixel(0, 0);
            for (i, icon) in ALL.iter().enumerate() {
                let c = cell(i);
                let inner = egui::Rect::from_center_size(c.center(), egui::vec2(SIDE, SIDE));
                let (mut ink, mut stray) = (0, 0);
                for y in (c.top() * ppp) as u32..(c.bottom() * ppp) as u32 {
                    for x in (c.left() * ppp) as u32..(c.right() * ppp) as u32 {
                        if *img.get_pixel(x, y) == bg {
                            continue;
                        }
                        let pt = egui::pos2(x as f32 + 0.5, y as f32 + 0.5) / ppp;
                        if inner.expand(1.0).contains(pt) {
                            ink += 1;
                        } else {
                            stray += 1;
                        }
                    }
                }
                assert!(ink > 0, "{name}: {icon:?} draws nothing");
                assert_eq!(stray, 0, "{name}: {icon:?} spills out of its box");
            }
        }
    }
}
