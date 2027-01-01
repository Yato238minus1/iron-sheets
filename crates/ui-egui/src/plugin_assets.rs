use egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureOptions, TextureWrapMode};
use iron_sheets_app_core::plugins::{
    LoadedPluginTexture, PluginHost, TexFilter, TexWrap, TextureData,
};
use rustc_hash::FxHashMap;

#[derive(Default)]
pub struct PluginAssets {
    generation: u64,
    textures: FxHashMap<(String, String), (LoadedPluginTexture, Option<TextureHandle>)>,
    pub errors: Vec<String>,
}

fn tex_options(filter: TexFilter, wrap: TexWrap) -> TextureOptions {
    let f = match filter {
        TexFilter::Linear => TextureFilter::Linear,
        TexFilter::Nearest => TextureFilter::Nearest,
    };
    let w = match wrap {
        TexWrap::Clamp => TextureWrapMode::ClampToEdge,
        TexWrap::Repeat => TextureWrapMode::Repeat,
        TexWrap::MirroredRepeat => TextureWrapMode::MirroredRepeat,
    };
    TextureOptions {
        magnification: f,
        minification: f,
        wrap_mode: w,
        mipmap_mode: None,
    }
}

fn decode_texture(t: &LoadedPluginTexture) -> Result<ColorImage, String> {
    match &t.data {
        TextureData::Rgba8 {
            width,
            height,
            pixels,
        } => Ok(ColorImage::from_rgba_unmultiplied(
            [*width as usize, *height as usize],
            pixels,
        )),
        TextureData::Encoded(bytes) => {
            let fail = |e: image::ImageError| format!("plugin {} texture {}: {e}", t.plugin, t.id);
            let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes[..]))
                .with_guessed_format()
                .map_err(|e| fail(e.into()))?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(2048);
            limits.max_image_height = Some(2048);
            reader.limits(limits);
            let img = reader.decode().map_err(fail)?;
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
        }
    }
}

impl PluginAssets {
    pub fn sync(&mut self, ctx: &Context, host: Option<&PluginHost>) {
        let Some(host) = host else {
            if !self.textures.is_empty() {
                self.textures.clear();
                self.generation = 0;
            }
            return;
        };
        let tex_gen = host.textures_gen();
        if tex_gen == self.generation {
            return;
        }
        self.generation = tex_gen;
        self.update(ctx, host.textures());
    }

    fn update(&mut self, ctx: &Context, list: &[LoadedPluginTexture]) {
        self.textures
            .retain(|(p, id), _| list.iter().any(|t| &t.plugin == p && &t.id == id));
        for t in list {
            let key = (t.plugin.clone(), t.id.clone());
            let old = self.textures.get(&key);
            if old.is_some_and(|(seen, _)| seen == t) {
                continue;
            }
            let handle = match decode_texture(t) {
                Ok(img) => {
                    let name = format!("plugin:{}/{}", t.plugin, t.id);
                    Some(ctx.load_texture(name, img, tex_options(t.filter, t.wrap)))
                }
                Err(e) => {
                    self.errors.push(e);
                    old.and_then(|(_, handle)| handle.clone())
                }
            };
            self.textures.insert(key, (t.clone(), handle));
        }
    }

    pub fn get(&self, plugin: &str, id: &str) -> Option<&TextureHandle> {
        let (_, handle) = self.textures.get(&(plugin.to_string(), id.to_string()))?;
        handle.as_ref()
    }

    pub fn get_by_key(&self, key: &str) -> Option<&TextureHandle> {
        let (plugin, id) = key.strip_prefix("plugin:").unwrap_or(key).split_once('/')?;
        self.get(plugin, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(id: &str, size: u32) -> LoadedPluginTexture {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(size, size)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        LoadedPluginTexture {
            plugin: "p".into(),
            id: id.into(),
            data: TextureData::Encoded(bytes.into_inner().into()),
            filter: TexFilter::Linear,
            wrap: TexWrap::Clamp,
        }
    }

    fn uploads(ctx: &Context) -> usize {
        let mut delta = ctx.tex_manager().write().take_delta();
        let n = delta.set.len();
        delta.clear();
        n
    }

    #[test]
    fn only_new_or_changed_textures_are_decoded_and_uploaded() {
        let ctx = Context::default();
        uploads(&ctx);
        let mut bad = png("bad", 4);
        bad.data = TextureData::Encoded(b"not a picture".to_vec().into());
        let mut list = vec![png("a", 4), bad];
        let mut assets = PluginAssets::default();
        assets.update(&ctx, &list);
        assert_eq!((uploads(&ctx), assets.errors.len()), (1, 1));
        list.push(png("b", 4));
        assets.update(&ctx, &list);
        assert_eq!((uploads(&ctx), assets.errors.len()), (1, 1));
        list[0] = png("a", 8);
        assets.update(&ctx, &list);
        assert_eq!(uploads(&ctx), 1);
        assert_eq!(assets.get("p", "a").unwrap().resolution(), [8, 8]);
        list[0].data = list[1].data.clone();
        assets.update(&ctx, &list);
        assert!(
            assets.get("p", "a").is_some(),
            "the last good picture stays"
        );
    }

    #[test]
    fn a_picture_over_the_limit_is_refused_from_its_header() {
        let mut t = png("big", 3000);
        let TextureData::Encoded(bytes) = &t.data else {
            unreachable!()
        };
        t.data = TextureData::Encoded(bytes[..100].to_vec().into());
        let e = decode_texture(&t).unwrap_err();
        assert!(e.contains("limit"), "{e}");
    }
}
