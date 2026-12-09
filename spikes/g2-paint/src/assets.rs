use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use skia_safe::{
    AlphaType, Color, Color4f, ColorType, Data, EncodedImageFormat, FontMgr, Image, ImageInfo, Paint, PaintStyle,
    Point, Rect, TileMode, Typeface,
    gradient::{Colors as GradientColors, Gradient, Interpolation, shaders},
};

use crate::WIDTH;

pub struct Assets {
    pub regular: Typeface,
    pub semibold: Typeface,
    pub img_a: Image,
    pub img_b: Image,
}

fn font_path(assets_dir: &Path, name: &str) -> PathBuf {
    let bundled = assets_dir.join(name);
    if bundled.exists() {
        return bundled;
    }
    // Arial ships with every macOS install and is only a fallback for the spike.
    PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf")
}

pub fn ensure_pngs(assets_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(assets_dir).map_err(|e| e.to_string())?;
    for (name, seed) in [("img-a.png", 0.0f32), ("img-b.png", 2.1)] {
        let path = assets_dir.join(name);
        if path.exists() {
            continue;
        }
        let mut surface = skia_safe::surfaces::raster_n32_premul((512, 512)).ok_or("raster surface")?;
        {
            let canvas = surface.canvas();
            let colors = if seed == 0.0 {
                vec![Color::from_rgb(35, 108, 255), Color::from_rgb(146, 70, 255)]
            } else {
                vec![Color::from_rgb(255, 128, 48), Color::from_rgb(255, 62, 140)]
            };
            let colors4f: Vec<Color4f> = colors.iter().map(|c| Color4f::from(*c)).collect();
            let grad = Gradient::new(
                GradientColors::new_evenly_spaced(&colors4f, TileMode::Clamp, None),
                Interpolation::default(),
            );
            let shader = shaders::linear_gradient((Point::new(0.0, 0.0), Point::new(512.0, 512.0)), &grad, None);
            let mut paint = Paint::default();
            paint.set_shader(shader);
            canvas.draw_rect(Rect::from_wh(512.0, 512.0), &paint);
            for i in 0..7 {
                let t = i as f32;
                let mut p = Paint::default();
                p.set_anti_alias(true);
                p.set_style(PaintStyle::Fill);
                p.set_color(Color::from_argb(70, 255, 255, 255));
                canvas.draw_circle(
                    Point::new(120.0 + (seed + t * 1.7).cos() * 160.0, 130.0 + t * 54.0),
                    26.0 + (i % 3) as f32 * 18.0,
                    &p,
                );
            }
        }
        let image = surface.image_snapshot();
        let data = image.encode(None, EncodedImageFormat::PNG, 92).ok_or("png encode")?;
        fs::write(&path, data.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl Assets {
    pub fn load(assets_dir: &Path) -> Result<Arc<Self>, String> {
        let fm = FontMgr::new();
        let regular_bytes = fs::read(font_path(assets_dir, "Inter-Regular.ttf")).map_err(|e| e.to_string())?;
        let semibold_bytes = fs::read(font_path(assets_dir, "Inter-SemiBold.ttf")).map_err(|e| e.to_string())?;
        let regular = fm.new_from_bytes(&regular_bytes, None).ok_or("load Inter Regular")?;
        let semibold = fm.new_from_bytes(&semibold_bytes, None).ok_or("load Inter SemiBold")?;

        let img_a_bytes = fs::read(assets_dir.join("img-a.png")).map_err(|e| e.to_string())?;
        let img_b_bytes = fs::read(assets_dir.join("img-b.png")).map_err(|e| e.to_string())?;
        let img_a = Image::from_encoded(Data::new_copy(&img_a_bytes)).ok_or("decode img-a.png")?;
        let img_b = Image::from_encoded(Data::new_copy(&img_b_bytes)).ok_or("decode img-b.png")?;

        Ok(Arc::new(Self { regular, semibold, img_a, img_b }))
    }
}

// Keeps the compiler honest about the alpha type used for pixel readback.
pub fn readback_info(alpha: AlphaType) -> ImageInfo {
    ImageInfo::new((WIDTH, crate::HEIGHT), ColorType::RGBA8888, alpha, None)
}
