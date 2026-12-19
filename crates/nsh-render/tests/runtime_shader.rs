use std::{collections::BTreeMap, sync::Arc};

use nsh_render::{
    FontRegistry, Painter, SkiaImageContext, SkiaImageSource,
    runtime_shader::{
        ChildImage, CoordSpace, Filter, RuntimeShaderSpec, Tile, UniformValue, decode_image_pixels, parse_color,
        rasterize_svg_pixels, render_on_gpu, render_rgba, validate,
    },
};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{AxisPosition, ImageFit, ImageItem, PixelBytes, Pixels, Radii, Rect, Rgba, Size},
};
use skia_safe::Image;

struct OneShader {
    pixels: Arc<Pixels>,
    spec: Arc<RuntimeShaderSpec>,
}

impl SkiaImageSource for OneShader {
    fn image(&self, pixels: &Arc<Pixels>, ctx: &mut SkiaImageContext<'_>) -> Option<Result<Image, String>> {
        Arc::ptr_eq(&self.pixels, pixels).then(|| render_on_gpu(&self.spec, ctx))
    }
}

fn psnr_db(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0_f64 * 255.0 / mse).log10() }
}

fn ssim(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let n = a.len() as f64;
    let mean_a = a.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
    let mean_b = b.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
    let mut var_a = 0.0;
    let mut var_b = 0.0;
    let mut cov = 0.0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let da = f64::from(x) - mean_a;
        let db = f64::from(y) - mean_b;
        var_a += da * da;
        var_b += db * db;
        cov += da * db;
    }
    var_a /= n;
    var_b /= n;
    cov /= n;
    let c1 = (0.01_f64 * 255.0).powi(2);
    let c2 = (0.03_f64 * 255.0).powi(2);
    ((2.0 * mean_a * mean_b + c1) * (2.0 * cov + c2))
        / ((mean_a * mean_a + mean_b * mean_b + c1) * (var_a + var_b + c2))
}

fn image_list(width: u32, height: u32, pixels: Arc<Pixels>) -> DisplayList {
    let mut list = DisplayList::new(Size::new(width as f32, height as f32), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(Box::new(ImageItem {
        rect: Rect::new(0.0, 0.0, width as f32, height as f32),
        radii: Radii::default(),
        key: Arc::from("supermotion-sksl:test"),
        data: None,
        pixels: Some(pixels),
        natural_size: Some(Size::new(width as f32, height as f32)),
        fit: ImageFit::Stretch,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
    })));
    list
}

fn pixel(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn standalone_sksl_uniforms_render_with_cpu_gpu_parity() {
    let source = r#"
        uniform float uGain;
        uniform vec2 uResolution;
        uniform vec3 uTint;
        uniform vec4 uAccent;
        uniform int uMode;

        vec4 main(vec2 fragCoord) {
            vec2 uv = fragCoord / uResolution;
            float r = clamp(uv.x * uGain * uTint.r, 0.0, 1.0);
            float g = clamp(uv.y * uTint.g + (uMode == 2 ? 0.25 : 0.0), 0.0, 1.0);
            float b = clamp(uAccent.b * uTint.b, 0.0, 1.0);
            return vec4(r, g, b, 1.0);
        }
    "#;
    let color = parse_color("#2040c0").expect("parse hex color");
    let mut uniforms = BTreeMap::new();
    uniforms.insert("uGain".to_owned(), UniformValue::Float(1.0));
    uniforms.insert("uResolution".to_owned(), UniformValue::Float2([64.0, 64.0]));
    uniforms.insert("uTint".to_owned(), UniformValue::Float3([1.0, 0.75, 1.0]));
    uniforms.insert("uAccent".to_owned(), UniformValue::Color(color));
    uniforms.insert("uMode".to_owned(), UniformValue::Int(2));

    let spec = Arc::new(RuntimeShaderSpec {
        source: Arc::from(source),
        logical_size: (64.0, 64.0),
        pixel_size: (64, 64),
        uniforms,
        children: BTreeMap::new(),
    });
    let cpu_rgba = render_rgba(&spec).expect("cpu render");
    let right_bottom = pixel(&cpu_rgba, 64, 60, 60);
    assert!(right_bottom[0] > 220, "x gradient red: {right_bottom:?}");
    assert!(right_bottom[1] > 220, "y gradient + int mode green: {right_bottom:?}");
    assert!((i32::from(right_bottom[2]) - 0xc0).abs() <= 2, "hex color blue: {right_bottom:?}");

    let cpu_spec = spec.clone();
    let pixels = Arc::new(Pixels {
        width: 64,
        height: 64,
        rgba: PixelBytes::lazy(move || render_rgba(&cpu_spec)),
        premultiplied: true,
    });
    let list = image_list(64, 64, pixels.clone());

    let mut cpu_painter = Painter::new();
    let mut cpu_frame = vec![0u8; 64 * 64 * 4];
    cpu_painter.paint(&list, &mut cpu_frame).expect("cpu paint");

    if let Ok(mut gpu_painter) = Painter::with_gpu() {
        gpu_painter.set_skia_image_source(Arc::new(OneShader { pixels, spec }));
        let mut gpu_frame = vec![0u8; 64 * 64 * 4];
        gpu_painter.paint(&list, &mut gpu_frame).expect("gpu paint");
        let psnr = psnr_db(&cpu_frame, &gpu_frame);
        let score = ssim(&cpu_frame, &gpu_frame);
        assert!(psnr > 40.0, "CPU vs GPU PSNR too low: {psnr:.2} dB");
        assert!(score > 0.995, "CPU vs GPU SSIM too low: {score:.6}");
    }
}

#[test]
fn multi_texture_child_shaders_respect_tile_filter_and_coords() {
    let mut surface = skia_safe::surfaces::raster_n32_premul((4, 4)).expect("surface");
    surface.canvas().clear(skia_safe::Color::BLUE);
    let mut red = skia_safe::Paint::default();
    red.set_color(skia_safe::Color::RED);
    surface.canvas().draw_rect(skia_safe::Rect::new(0.0, 0.0, 2.0, 4.0), &red);
    let png = surface.image_snapshot().encode(None, skia_safe::EncodedImageFormat::PNG, 100).expect("png");
    let png_pixels = Arc::new(decode_image_pixels(png.as_bytes(), None, None).expect("decode png"));

    let mask_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
        <rect x="0" y="0" width="32" height="16" fill="#ffffff"/>
    </svg>"##;
    let fonts = FontRegistry::new(false);
    let mask_pixels = Arc::new(rasterize_svg_pixels(mask_svg, Some(&fonts), Some((32, 32))).expect("svg mask"));

    let source = r#"
        uniform shader uSource;
        uniform shader uMask;
        vec4 main(vec2 fragCoord) {
            vec4 src = uSource.eval(fragCoord);
            vec4 mask = uMask.eval(fragCoord);
            return vec4(src.rgb * mask.a, 1.0);
        }
    "#;
    let mut children = BTreeMap::new();
    children.insert(
        "uSource".to_owned(),
        ChildImage {
            pixels: png_pixels.clone(),
            tile: Tile::Clamp,
            filter: Filter::Nearest,
            coords: CoordSpace::Output,
        },
    );
    children.insert(
        "uMask".to_owned(),
        ChildImage { pixels: mask_pixels, tile: Tile::Clamp, filter: Filter::Nearest, coords: CoordSpace::Output },
    );

    let spec = RuntimeShaderSpec {
        source: Arc::from(source),
        logical_size: (64.0, 64.0),
        pixel_size: (64, 64),
        uniforms: BTreeMap::new(),
        children,
    };
    let out = render_rgba(&spec).expect("multi-texture render");
    assert_eq!(pixel(&out, 64, 8, 8), [255, 0, 0, 255], "top-left is red inside mask");
    assert_eq!(pixel(&out, 64, 56, 8), [0, 0, 255, 255], "top-right is blue inside mask");
    assert_eq!(pixel(&out, 64, 8, 56), [0, 0, 0, 255], "bottom-left is masked out");

    let repeat_source = r#"
        uniform shader uSource;
        vec4 main(vec2 fragCoord) {
            return uSource.eval(fragCoord / vec2(16.0, 16.0));
        }
    "#;
    let mut repeat_children = BTreeMap::new();
    repeat_children.insert(
        "uSource".to_owned(),
        ChildImage { pixels: png_pixels, tile: Tile::Repeat, filter: Filter::Nearest, coords: CoordSpace::Normalized },
    );
    let repeat_spec = RuntimeShaderSpec {
        source: Arc::from(repeat_source),
        logical_size: (32.0, 32.0),
        pixel_size: (32, 32),
        uniforms: BTreeMap::new(),
        children: repeat_children,
    };
    let repeated = render_rgba(&repeat_spec).expect("repeat normalized render");
    assert_eq!(pixel(&repeated, 32, 2, 2), [255, 0, 0, 255], "tile 0 left half is red");
    assert_eq!(pixel(&repeated, 32, 12, 2), [0, 0, 255, 255], "tile 0 right half is blue");
    assert_eq!(pixel(&repeated, 32, 18, 2), [255, 0, 0, 255], "tile 1 repeats red");
    assert_eq!(pixel(&repeated, 32, 28, 2), [0, 0, 255, 255], "tile 1 repeats blue");
}

#[test]
fn invalid_sksl_and_missing_or_wrong_uniforms_fail_cleanly() {
    let bad_sksl = RuntimeShaderSpec {
        source: Arc::from("vec4 main(vec2 p) { return nope(p); }"),
        logical_size: (16.0, 16.0),
        pixel_size: (16, 16),
        uniforms: BTreeMap::new(),
        children: BTreeMap::new(),
    };
    let compile_err = validate(&bad_sksl).expect_err("invalid sksl must fail");
    assert!(compile_err.contains("SkSL") || compile_err.contains("nope"), "{compile_err}");

    let missing_child = RuntimeShaderSpec {
        source: Arc::from("uniform shader uMask; vec4 main(vec2 p) { return uMask.eval(p); }"),
        logical_size: (16.0, 16.0),
        pixel_size: (16, 16),
        uniforms: BTreeMap::new(),
        children: BTreeMap::new(),
    };
    let child_err = validate(&missing_child).expect_err("missing child must fail");
    assert!(child_err.contains("uMask"), "{child_err}");

    let missing_uniform = RuntimeShaderSpec {
        source: Arc::from("uniform float uTime; vec4 main(vec2 p) { return vec4(uTime, 0, 0, 1); }"),
        logical_size: (16.0, 16.0),
        pixel_size: (16, 16),
        uniforms: BTreeMap::new(),
        children: BTreeMap::new(),
    };
    let missing_err = validate(&missing_uniform).expect_err("missing uniform must fail");
    assert!(missing_err.contains("uTime"), "{missing_err}");

    let mut wrong_uniforms = BTreeMap::new();
    wrong_uniforms.insert("uRes".to_owned(), UniformValue::Float3([1.0, 2.0, 3.0]));
    let wrong_type = RuntimeShaderSpec {
        source: Arc::from("uniform vec2 uRes; vec4 main(vec2 p) { return vec4(p / uRes, 0, 1); }"),
        logical_size: (16.0, 16.0),
        pixel_size: (16, 16),
        uniforms: wrong_uniforms,
        children: BTreeMap::new(),
    };
    let type_err = validate(&wrong_type).expect_err("wrong uniform length must fail");
    assert!(type_err.contains("uRes"), "{type_err}");
}
