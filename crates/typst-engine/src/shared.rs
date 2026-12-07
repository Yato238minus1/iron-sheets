use std::sync::{Arc, OnceLock};

use parking_lot::RwLock;
use typst::foundations::Bytes;
use typst::text::{Font, FontBook, FontInfo};
use typst::utils::LazyHash;
use typst::{Feature, Library, LibraryExt};
use typst_kit::fonts::{FontPath, FontStore};
use typst_kit::packages::SystemPackages;

macro_rules! font {
    ($file:literal) => {
        include_bytes!(concat!("../assets/fonts/", $file)).as_slice()
    };
}

pub static EMBEDDED_FONTS: [&[u8]; 1] = [font!("NewCMMath-Book.otf")];

pub struct Fonts {
    pub store: FontStore,
    pub generation: u64,
}

impl Fonts {
    pub fn book(&self) -> &LazyHash<FontBook> {
        self.store.book()
    }
}

pub struct Shared {
    pub library: LazyHash<Library>,
    html_library: OnceLock<LazyHash<Library>>,
    embedded: Vec<(Font, FontInfo)>,
    fonts: RwLock<Arc<Fonts>>,
    pub packages: SystemPackages,
}

#[cfg(feature = "packages")]
fn downloader() -> impl typst_kit::downloader::Downloader {
    typst_kit::downloader::SystemDownloader::new(concat!(
        "iron-sheets-typst/",
        env!("CARGO_PKG_VERSION")
    ))
}

#[cfg(not(feature = "packages"))]
fn downloader() -> impl typst_kit::downloader::Downloader {
    struct Offline;
    impl typst_kit::downloader::Downloader for Offline {
        fn stream(
            &self,
            _: &dyn std::any::Any,
            _: &str,
        ) -> std::io::Result<(Option<usize>, Box<dyn std::io::Read>)> {
            Err(std::io::Error::other(
                "package downloads are not compiled in (enable the `typst-packages` feature)",
            ))
        }
    }
    Offline
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub fn new() -> Shared {
        let (library, embedded) = std::thread::scope(|s| {
            let fonts = s.spawn(|| {
                let fonts = EMBEDDED_FONTS
                    .iter()
                    .flat_map(|&data| Font::iter(Bytes::new(data)));
                fonts
                    .map(|font| (font.clone(), font.info().clone()))
                    .collect::<Vec<_>>()
            });
            let library = LazyHash::new(Library::builder().build());
            (library, fonts.join().unwrap_or_default())
        });
        let mut store = FontStore::new();
        for (font, info) in &embedded {
            store.push((font.clone(), info.clone()));
        }
        let packages = SystemPackages::new(downloader());
        Shared {
            library,
            html_library: OnceLock::new(),
            embedded,
            fonts: RwLock::new(Arc::new(Fonts {
                store,
                generation: 0,
            })),
            packages,
        }
    }

    pub fn html_library(&self) -> &LazyHash<Library> {
        self.html_library.get_or_init(|| {
            LazyHash::new(
                Library::builder()
                    .with_features([Feature::Html].into_iter().collect())
                    .build(),
            )
        })
    }

    pub fn fonts(&self) -> Arc<Fonts> {
        self.fonts.read().clone()
    }

    pub fn scan_system_fonts() -> Vec<(FontPath, FontInfo)> {
        typst_kit::fonts::system().collect()
    }

    pub fn install_system_fonts(&self, system: Vec<(FontPath, FontInfo)>) {
        let mut store = FontStore::new();
        for (font, info) in &self.embedded {
            store.push((font.clone(), info.clone()));
        }
        store.extend(system);
        let mut slot = self.fonts.write();
        let generation = slot.generation + 1;
        *slot = Arc::new(Fonts { store, generation });
    }

    pub fn embedded_font_infos(&self) -> Vec<FontInfo> {
        self.embedded.iter().map(|(_, i)| i.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::text::FontStyle;

    #[test]
    fn embedded_fonts_order() {
        let faces: Vec<(String, u16, bool)> = EMBEDDED_FONTS
            .iter()
            .map(|&d| {
                let f = Font::new(Bytes::new(d), 0).expect("embedded font parses");
                let v = f.info().variant;
                (
                    f.info().family.clone(),
                    v.weight.to_number(),
                    v.style != FontStyle::Normal,
                )
            })
            .collect();
        let want = [("New Computer Modern Math", 450, false)];
        let want: Vec<(String, u16, bool)> = want
            .iter()
            .map(|&(f, w, i)| (f.to_string(), w, i))
            .collect();
        assert_eq!(faces, want);
    }
}
