use std::{collections::HashMap, rc::Rc, sync::Arc};

use skia_safe::{
    BlurStyle, Canvas, ClipOp, Color, Color4f, FontMgr, FontStyle, Image, MaskFilter, Paint, PaintStyle, Point, RRect,
    Rect, Surface, TileMode,
    gradient::{Colors as GradientColors, Gradient, Interpolation, shaders},
    image_filters,
    textlayout::{
        FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextStyle, TypefaceFontProvider,
    },
};

use crate::{HEIGHT, WIDTH, assets::Assets};

const CARD_COLS: usize = 5;
const CARD_ROWS: usize = 4;
const CARD_W: f32 = 300.0;
const CARD_H: f32 = 190.0;
const CARD_GAP: f32 = 40.0;
const GRID_X: f32 = 130.0;
const GRID_Y: f32 = 150.0;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub shadows: bool,
    pub glow: bool,
    pub text: bool,
    pub rotation: bool,
    pub text_cache: bool,
    pub cached_blur: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { shadows: true, glow: true, text: true, rotation: true, text_cache: true, cached_blur: true }
    }
}

pub struct Painter {
    assets: Arc<Assets>,
    fonts: FontCollection,
    opts: Options,
    cache: HashMap<u64, Rc<Paragraph>>,
    shadow_mask: Image,
    glow_mask: Image,
}

impl Painter {
    pub fn new(assets: Arc<Assets>) -> Self {
        Self::with_options(assets, Options::default())
    }

    pub fn with_options(assets: Arc<Assets>, opts: Options) -> Self {
        let mut provider = TypefaceFontProvider::new();
        provider.register_typeface(assets.regular.clone(), Some("Inter"));
        provider.register_typeface(assets.semibold.clone(), Some("Inter"));
        let mut fonts = FontCollection::new();
        fonts.set_default_font_manager(FontMgr::from(provider), Some("Inter"));
        // Our text cache handles repeated strings; Skia's cache only fills with unique animated text.
        fonts.paragraph_cache_mut().turn_on(false);
        let (shadow_mask, glow_mask) = if opts.cached_blur {
            (make_shadow_mask(), make_glow_mask())
        } else {
            (transparent_image(), transparent_image())
        };
        Self { assets, fonts, opts, cache: HashMap::new(), shadow_mask, glow_mask }
    }

    #[allow(clippy::too_many_arguments)]
    fn paragraph(
        &mut self,
        text: &str,
        size: f32,
        color: Color,
        bold: bool,
        width: f32,
        align: TextAlign,
        cacheable: bool,
    ) -> Rc<Paragraph> {
        let key = style_key(text, size, color, bold, width);
        if cacheable
            && self.opts.text_cache
            && let Some(paragraph) = self.cache.get(&key)
        {
            return paragraph.clone();
        }
        let mut style = ParagraphStyle::new();
        style.set_text_align(align);
        let mut ts = TextStyle::new();
        ts.set_color(color);
        ts.set_font_size(size);
        ts.set_font_families(&["Inter"]);
        ts.set_height(1.1);
        if bold {
            ts.set_font_style(FontStyle::bold());
        }
        let mut builder = ParagraphBuilder::new(&style, self.fonts.clone());
        builder.push_style(&ts);
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(width);
        let paragraph = Rc::new(paragraph);
        if cacheable && self.opts.text_cache {
            self.cache.insert(key, paragraph.clone());
        }
        paragraph
    }

    pub fn render(&mut self, canvas: &Canvas, frame: usize) {
        let k = frame as f32;
        self.background(canvas, k);
        if self.opts.glow {
            self.glow(canvas, k);
        }
        self.cards(canvas, k);
        if self.opts.text {
            self.header(canvas, frame);
        }
    }

    fn background(&self, canvas: &Canvas, k: f32) {
        let angle = k * 0.004;
        let (sin, cos) = angle.sin_cos();
        let start = Point::new(WIDTH as f32 * 0.5 - cos * 1400.0, HEIGHT as f32 * 0.5 - sin * 800.0);
        let end = Point::new(WIDTH as f32 * 0.5 + cos * 1400.0, HEIGHT as f32 * 0.5 + sin * 800.0);
        let colors = [Color::from_rgb(9, 12, 26), Color::from_rgb(24, 16, 48), Color::from_rgb(5, 7, 15)];
        let colors4f: Vec<Color4f> = colors.iter().map(|c| Color4f::from(*c)).collect();
        let grad = Gradient::new(
            GradientColors::new_evenly_spaced(&colors4f, TileMode::Clamp, None),
            Interpolation::default(),
        );
        let shader = shaders::linear_gradient((start, end), &grad, None);
        let mut paint = Paint::default();
        paint.set_shader(shader);
        canvas.draw_rect(Rect::from_wh(WIDTH as f32, HEIGHT as f32), &paint);
    }

    fn glow(&self, canvas: &Canvas, k: f32) {
        let center = Point::new(960.0 + (k * 0.05).sin() * 260.0, 540.0 + (k * 0.037).cos() * 140.0);
        let mut paint = Paint::default();
        if self.opts.cached_blur {
            let tl = Point::new(center.x - G_GIO / 2.0, center.y - G_GIO / 2.0);
            canvas.draw_image(&self.glow_mask, tl, None);
        } else {
            paint.set_anti_alias(true);
            paint.set_color(Color::from_argb(90, 64, 196, 255));
            paint.set_image_filter(image_filters::blur((38.0, 38.0), None, None, None));
            canvas.draw_circle(center, 230.0, &paint);
        }
    }

    fn cards(&mut self, canvas: &Canvas, k: f32) {
        for i in 0..(CARD_COLS * CARD_ROWS) {
            let col = i % CARD_COLS;
            let row = i / CARD_COLS;
            let phase = i as f32 * 0.73;
            let dx = (k * 0.09 + phase).sin() * 10.0;
            let dy = (k * 0.11 + phase * 0.6).cos() * 8.0;
            let x = GRID_X + col as f32 * (CARD_W + CARD_GAP) + dx;
            let y = GRID_Y + row as f32 * (CARD_H + CARD_GAP) + dy;
            let rect = Rect::from_xywh(x, y, CARD_W, CARD_H);
            let rrect = RRect::new_rect_xy(rect, 18.0, 18.0);

            let rotate = if self.opts.rotation { (k * 0.02 + phase).sin() * 1.4 } else { 0.0 };
            canvas.save();
            canvas.rotate(rotate, Some(rect.center()));

            if self.opts.shadows {
                if self.opts.cached_blur {
                    canvas.draw_image(&self.shadow_mask, Point::new(x - SHADOW_PAD, y - SHADOW_PAD), None);
                } else {
                    let mut shadow = Paint::default();
                    shadow.set_anti_alias(true);
                    shadow.set_color(Color::from_argb(70, 0, 0, 0));
                    shadow.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 12.0, None));
                    let shadow_rrect = RRect::new_rect_xy(rect.with_offset((0.0, 12.0)), 18.0, 18.0);
                    canvas.draw_rrect(shadow_rrect, &shadow);
                }
            }

            let mut fill = Paint::default();
            fill.set_anti_alias(true);
            let tint = 16 + (i as u8 % 5) * 3;
            fill.set_color(Color::from_rgb(tint, tint + 2, tint + 10));
            canvas.draw_rrect(rrect, &fill);

            let hue = i as f32 / 20.0;
            let accent = Color::from_rgb(
                (60.0 + 195.0 * hue) as u8,
                (110.0 + 80.0 * (hue * std::f32::consts::TAU).sin()) as u8,
                (255.0 - 140.0 * hue) as u8,
            );
            let bar = RRect::new_rect_xy(Rect::from_xywh(x + 18.0, y + 18.0, 5.0, 44.0), 2.5, 2.5);
            let mut accent_paint = Paint::default();
            accent_paint.set_anti_alias(true);
            accent_paint.set_color(accent);
            canvas.draw_rrect(bar, &accent_paint);

            let mut border = Paint::default();
            border.set_anti_alias(true);
            border.set_style(PaintStyle::Stroke);
            border.set_stroke_width(1.5);
            border.set_color(Color::from_argb(44, 255, 255, 255));
            canvas.draw_rrect(rrect, &border);

            if self.opts.text {
                let title = self.paragraph(
                    &format!("Card {:02}", i + 1),
                    21.0,
                    Color::from_rgb(196, 206, 230),
                    true,
                    180.0,
                    TextAlign::Left,
                    true,
                );
                title.paint(canvas, (x + 34.0, y + 20.0));

                let value = format!("{:>4}", (frame_value(i, k) * 10.0) as i32);
                let value_p = self.paragraph(&value, 40.0, Color::WHITE, true, 180.0, TextAlign::Left, false);
                value_p.paint(canvas, (x + 34.0, y + 54.0));

                let caption = self.paragraph(
                    "frames / sec · live",
                    16.0,
                    Color::from_rgb(120, 130, 155),
                    false,
                    180.0,
                    TextAlign::Left,
                    true,
                );
                caption.paint(canvas, (x + 34.0, y + 112.0));
            }

            if i % 5 == 2 || i % 7 == 3 {
                let image: &Image = if i % 2 == 0 { &self.assets.img_a } else { &self.assets.img_b };
                let img_rect = Rect::from_xywh(x + CARD_W - 108.0, y + CARD_H - 108.0, 88.0, 88.0);
                let clip = RRect::new_rect_xy(img_rect, 14.0, 14.0);
                canvas.save();
                canvas.clip_rrect(clip, ClipOp::Intersect, true);
                let mut img_paint = Paint::default();
                img_paint.set_anti_alias(true);
                canvas.draw_image_rect(image, None, img_rect, &img_paint);
                canvas.restore();
            }

            canvas.restore();
        }
    }

    fn header(&mut self, canvas: &Canvas, frame: usize) {
        let title =
            self.paragraph("Super Motion · painter spike", 42.0, Color::WHITE, true, 1000.0, TextAlign::Left, true);
        title.paint(canvas, (130.0, 48.0));
        let subtitle = self.paragraph(
            &format!("frame {:04} · 1920×1080 · 30 fps", frame),
            24.0,
            Color::from_rgb(140, 155, 190),
            false,
            1000.0,
            TextAlign::Left,
            false,
        );
        subtitle.paint(canvas, (132.0, 98.0));

        let mut chip = Paint::default();
        chip.set_anti_alias(true);
        chip.set_color(Color::from_argb(30, 120, 210, 255));
        canvas.draw_rrect(
            RRect::new_rect_xy(Rect::from_xywh(WIDTH as f32 - 310.0, 52.0, 180.0, 44.0), 22.0, 22.0),
            &chip,
        );
        let chip_text =
            self.paragraph("Skia · 1080p", 20.0, Color::from_rgb(150, 225, 255), true, 160.0, TextAlign::Center, true);
        chip_text.paint(canvas, (WIDTH as f32 - 310.0, 63.0));
    }
}

const SHADOW_PAD: f32 = 40.0;
const G_GIO: f32 = 700.0;

fn transparent_image() -> Image {
    let mut surface = skia_safe::surfaces::raster_n32_premul((1, 1)).expect("1x1 surface");
    surface.canvas().clear(Color::TRANSPARENT);
    surface.image_snapshot()
}

fn make_shadow_mask() -> Image {
    let w = (CARD_W + SHADOW_PAD * 2.0) as i32;
    let h = (CARD_H + SHADOW_PAD * 2.0) as i32;
    let mut surface = skia_safe::surfaces::raster_n32_premul((w, h)).expect("shadow surface");
    {
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        let mut shadow = Paint::default();
        shadow.set_anti_alias(true);
        shadow.set_color(Color::from_argb(70, 0, 0, 0));
        shadow.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 12.0, None));
        let rect = Rect::from_xywh(SHADOW_PAD, SHADOW_PAD + 12.0, CARD_W, CARD_H);
        canvas.draw_rrect(RRect::new_rect_xy(rect, 18.0, 18.0), &shadow);
    }
    surface.image_snapshot()
}

fn make_glow_mask() -> Image {
    let mut surface = skia_safe::surfaces::raster_n32_premul((G_GIO as i32, G_GIO as i32)).expect("glow surface");
    {
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_color(Color::from_argb(90, 64, 196, 255));
        paint.set_image_filter(image_filters::blur((38.0, 38.0), None, None, None));
        canvas.draw_circle(Point::new(G_GIO / 2.0, G_GIO / 2.0), 230.0, &paint);
    }
    surface.image_snapshot()
}

fn frame_value(i: usize, k: f32) -> f32 {
    ((k * 0.03 + i as f32 * 0.9).sin() * 0.5 + 0.5) * 99.0
}

fn style_key(text: &str, size: f32, color: Color, bold: bool, width: f32) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in text.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    for v in [size, width, color.a() as f32, color.r() as f32, color.g() as f32, color.b() as f32, bold as u8 as f32] {
        hash ^= v.to_bits() as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    hash
}

pub fn new_surface() -> Surface {
    skia_safe::surfaces::raster_n32_premul((WIDTH, HEIGHT)).expect("raster surface")
}
