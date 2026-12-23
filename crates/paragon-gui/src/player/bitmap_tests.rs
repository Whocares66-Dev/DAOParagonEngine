use super::*;
use std::io::Write;

/// Fixture: the stage, as big as the view so that a stage pixel is a view pixel (`view_scale` 1).
const STAGE: (u32, u32) = (1024, 768);
/// Fixture: twips a pixel (the SWF format's unit).
const TWIPS: i64 = 20;
/// Fixture: the movie's picture, 2 by 2 pixels.
const PICTURE: u32 = 2;

/// SWF's bit-packed records, most significant bit first.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: u8,
}

impl Bits {
    fn put(&mut self, value: i64, n: u32) {
        for i in (0..n).rev() {
            if self.used == 0 {
                self.bytes.push(0);
            }
            if (value >> i) & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 0x80 >> self.used;
            }
            self.used = (self.used + 1) % 8;
        }
    }

    fn done(self) -> Vec<u8> {
        self.bytes
    }
}

fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = (code << 6 | 0x3F).to_le_bytes().to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

fn rect(bits: &mut Bits, w: i64, h: i64) {
    bits.put(16, 5);
    for v in [0, w, 0, h] {
        bits.put(v, 16);
    }
}

/// A movie of `STAGE` whose picture (id 1, `PICTURE` pixels a side, white) is exported as "pic", drawn by a shape
/// over the whole stage (its fill's matrix stretches the picture's own pixels over it, clipped, not smoothed), with
/// a clip (id 3) exported as "clip".
fn movie() -> Vec<u8> {
    let (w, h) = (i64::from(STAGE.0) * TWIPS, i64::from(STAGE.1) * TWIPS);
    let mut swf = Vec::new();
    // DefineBitsLossless (20): 32-bit ARGB, zlib.
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&[0xFF; (PICTURE * PICTURE * 4) as usize]).unwrap();
    let mut bitmap = 1u16.to_le_bytes().to_vec();
    bitmap.push(5);
    bitmap.extend((PICTURE as u16).to_le_bytes());
    bitmap.extend((PICTURE as u16).to_le_bytes());
    bitmap.extend(z.finish().unwrap());
    swf.extend(tag(20, &bitmap));
    // DefineShape (2): a rectangle over the stage filled with the picture.
    let mut shape = 2u16.to_le_bytes().to_vec();
    let mut bits = Bits::default();
    rect(&mut bits, w, h);
    shape.extend(bits.done());
    shape.extend([1, 0x43]); // one fill: clipped bitmap, not smoothed
    shape.extend(1u16.to_le_bytes());
    let mut bits = Bits::default();
    bits.put(1, 1); // HasScale
    bits.put(31, 5);
    bits.put((w / i64::from(PICTURE)) << 16, 31);
    bits.put((h / i64::from(PICTURE)) << 16, 31);
    bits.put(0, 1); // no rotation
    bits.put(0, 5); // no translation
    shape.extend(bits.done());
    shape.push(0); // no line styles
    let mut bits = Bits::default();
    bits.put(1, 4); // fill bits
    bits.put(0, 4); // line bits
    bits.put(0b000101, 6); // style change: fill style 1, move to
    bits.put(2, 5);
    bits.put(0, 2);
    bits.put(0, 2);
    bits.put(1, 1);
    for (dx, dy) in [(w, 0), (0, h), (-w, 0), (0, -h)] {
        bits.put(0b11, 2); // an edge, straight
        bits.put(14, 4); // 16 bits
        bits.put(0, 1); // vertical or horizontal
        bits.put(i64::from(dx == 0), 1);
        bits.put(if dx == 0 { dy } else { dx }, 16);
    }
    bits.put(0, 6); // end
    shape.extend(bits.done());
    swf.extend(tag(2, &shape));
    // DefineSprite (39): an empty clip.
    let mut sprite = 3u16.to_le_bytes().to_vec();
    sprite.extend(1u16.to_le_bytes());
    sprite.extend(tag(1, &[]));
    sprite.extend(tag(0, &[]));
    swf.extend(tag(39, &sprite));
    // ExportAssets (56).
    let mut exports = 2u16.to_le_bytes().to_vec();
    exports.extend(1u16.to_le_bytes());
    exports.extend(b"pic\0");
    exports.extend(3u16.to_le_bytes());
    exports.extend(b"clip\0");
    swf.extend(tag(56, &exports));
    // PlaceObject2 (26): the shape at depth 1.
    let mut place = vec![0x02];
    place.extend(1u16.to_le_bytes());
    place.extend(2u16.to_le_bytes());
    swf.extend(tag(26, &place));
    swf.extend(tag(1, &[]));
    swf.extend(tag(0, &[]));
    let mut bits = Bits::default();
    rect(&mut bits, w, h);
    let mut out = b"FWS\x08\0\0\0\0".to_vec();
    out.extend(bits.done());
    out.extend_from_slice(&[0, 30, 1, 0]);
    out.extend(swf);
    let len = out.len() as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

/// The one device the GPU tests share: the machine's adapter first, falling back to a software adapter (WARP) where
/// there is no GPU, with the lock each test holds while it draws. One device, one test drawing at a time: the players
/// keep one device's descriptors for the process (player.rs `descriptors`), and the tests running in parallel, each on
/// a device of its own, crashed the test binary in wgpu's resource storage. Every test of the crate that needs a device
/// takes this one, the layers' (layers.rs) too: its own instance and device, dropped as it ended while a test here was
/// on this one, ended the binary with an access violation (0xC0000005).
pub(crate) fn device() -> (Device, std::sync::MutexGuard<'static, ()>) {
    static DEVICE: std::sync::OnceLock<Device> = std::sync::OnceLock::new();
    static DRAWING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let drawing = DRAWING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    (DEVICE.get_or_init(new_device).clone(), drawing)
}

fn new_device() -> Device {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = |force_fallback_adapter| {
        futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter,
            ..Default::default()
        }))
    };
    let adapter = adapter(false).or_else(|_| adapter(true)).expect("an adapter");
    let (device, queue) = futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("a device");
    Device {
        instance,
        adapter,
        device,
        queue,
    }
}

/// The movie, loaded and its first frame run, not drawn.
fn gui(device: &Device) -> Gui {
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "test",
        STAGE,
        Box::new(|_| None),
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.tick(0.0);
    assert!(g.is_ready());
    g
}

/// A texture `width` by 1 whose left half is red and right half blue.
fn halves(device: &Device, width: u32) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let pixels: Vec<u8> = (0..width)
        .flat_map(|x| {
            if x < width / 2 {
                [0xFF, 0, 0, 0xFF]
            } else {
                [0, 0, 0xFF, 0xFF]
            }
        })
        .collect();
    device.queue.write_texture(
        texture.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        size,
    );
    texture
}

/// The movie's picture drawn, read back: its pixel at `(x, y)`, RGBA.
fn drawn(device: &Device, g: &mut Gui, (x, y): (u32, u32)) -> [u8; 4] {
    g.render();
    let texture = g.texture().unwrap();
    let row = texture.width() * 4;
    let buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * texture.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    device.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap();
    let at = (y * row + x * 4) as usize;
    [data[at], data[at + 1], data[at + 2], data[at + 3]]
}

/// Ruffle keeps a clip's place in whole twips in an `i32` (`swf::Twips`, 20 a pixel): the farthest pixel it holds.
const TWIPS_REACH: f64 = i32::MAX as f64 / TWIPS as f64;

/// The movie with a script's view of it: its first frame run on a renderer that draws nothing, so no device is needed.
fn headless() -> Gui {
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: STAGE.0,
        height: STAGE.1,
        scale_factor: view_scale(STAGE),
    });
    let mut g = Gui::new(
        Box::new(renderer),
        &movie(),
        "test",
        STAGE,
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    g.tick(0.0);
    g
}

/// #587: a clip placed past what Ruffle's twips hold (an engine's place far off the stage, or a script's infinity:
/// the game's Scaleform keeps places as floats and takes either) still gives its `_width` to a script, as the movies'
/// layouts read it straight after a place (FloatyLayer's `SetFloatyPosition`), and is stepped and drawn. Ruffle wraps
/// its place into the bounds (`Matrix * Rectangle`) and took the width with a checked subtraction, which ended a debug
/// build (`twips.rs:187: attempt to subtract with overflow`); its release build wraps there too.
#[test]
fn a_clip_placed_past_the_twips_reach_gives_its_width() {
    for x in [TWIPS_REACH * 2.0, f64::INFINITY, f64::NEG_INFINITY] {
        let mut g = headless();
        g.set_variable("_root._x", ExternalValue::Number(x));
        g.tick(0.0);
        g.render();
        assert!(
            matches!(g.get_variable("_root._width"), ExternalValue::Number(_)),
            "x {x}"
        );
    }
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: a movie with an image under the name is given the target, which
/// its shapes then draw in the picture's place.
#[test]
fn bind_render_target_image_0x0051a5d0_binds_an_image_under_the_name() {
    let (device, _drawing) = device();
    let mut g = gui(&device);
    assert!(g.bind_bitmap("pic", halves(&device, PICTURE)));
    assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF, 0, 0, 0xFF]);
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: no resource under the name (the lookup at 0x0051A673 gives none,
/// 0x0051A6A6) gives the empty handle; the movie draws its own picture as before.
#[test]
fn bind_render_target_image_0x0051a5d0_binds_nothing_without_the_name() {
    let (device, _drawing) = device();
    let mut g = gui(&device);
    assert!(!g.bind_bitmap("none", halves(&device, PICTURE)));
    assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF; 4]);
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: a resource under the name that is not an image (its type's high
/// byte not 1, 0x0051A6BA) gives the empty handle.
#[test]
fn bind_render_target_image_0x0051a5d0_binds_no_resource_but_an_image() {
    let (device, _drawing) = device();
    let mut g = gui(&device);
    assert!(!g.bind_bitmap("clip", halves(&device, PICTURE)));
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: the target is given the image at the picture's own size
/// (`GImageInfo::SetTexture` 0x0090D440 with the image info's width and height, 0x0051A838-0x0051A848), so a target
/// of another size is stretched over the picture: one twice as wide shows its right half over the picture's right
/// half.
#[test]
fn bind_render_target_image_0x0051a5d0_stretches_the_target_over_the_picture() {
    let (device, _drawing) = device();
    let mut g = gui(&device);
    assert!(g.bind_bitmap("pic", halves(&device, PICTURE * 2)));
    let left = drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2));
    let right = drawn(&device, &mut g, (STAGE.0 * 3 / 4, STAGE.1 / 2));
    assert_eq!((left, right), ([0xFF, 0, 0, 0xFF], [0, 0, 0xFF, 0xFF]));
}

/// A 2 by 2 texture of one colour, sampled and written into, on `device`.
fn solid(device: &Device, rgba: [u8; 4]) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width: 2,
        height: 2,
        depth_or_array_layers: 1,
    };
    let texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    fill(device, &texture, rgba);
    texture
}

/// Every pixel of `texture` (2 by 2) made `rgba`: a picture drawn into the target again.
fn fill(device: &Device, texture: &wgpu::Texture, rgba: [u8; 4]) {
    device.queue.write_texture(
        texture.as_image_copy(),
        &rgba.repeat(4),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: None,
        },
        texture.size(),
    );
}

/// A movie that loads `img://<name>` bound to a target (`Gui::bind_url_bitmap`, as the engine resolves an image URL to
/// a portrait's render target, `PortraitRenderer::Setup` 0x007F3E20) shows what is drawn into the target: a portrait
/// made again (`Render` 0x007F46E0) is drawn in place with no reload, so the clip is never left empty.
#[test]
fn a_bound_picture_url_shows_what_is_drawn_into_its_target_with_no_reload() {
    let (device, _drawing) = device();
    for url in ["img://portrait_a0", "img://portrait_a0.dds?Width=146&Height=146"] {
        check_live_picture(&device, url);
    }
}

fn check_live_picture(device: &Device, requested: &'static str) {
    const SIDE: u32 = 146;
    let files: Files = Box::new(move |url| {
        (url == requested).then(|| {
            Arc::from(crate::smooth::image_as_swf(
                &paragon_assets::atlas::Image {
                    width: 2,
                    height: 2,
                    rgba: vec![0xFF; 16],
                },
                SIDE,
                SIDE,
            ))
        })
    });
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "test",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.tick(0.0);
    let target = solid(device, [0xFF, 0, 0, 0xFF]);
    assert!(g.bind_url_bitmap("img://portrait_a0", target.clone()));
    g.invoke(
        "_root",
        "createEmptyMovieClip",
        &[ExternalValue::String("c".into()), ExternalValue::Number(5.0)],
    );
    g.invoke("_root.c", "loadMovie", &[ExternalValue::String(requested.into())]);
    for _ in 0..3 {
        g.tick(33.0);
    }
    let width = |g: &mut Gui| g.get_variable("_root.c._width");
    assert_eq!(width(&mut g), ExternalValue::Number(f64::from(SIDE)));
    assert_eq!(
        drawn(device, &mut g, (10, 10)),
        [0xFF, 0, 0, 0xFF],
        "the target, not the served copy"
    );
    fill(device, &target, [0, 0, 0xFF, 0xFF]);
    for _ in 0..3 {
        g.tick(33.0);
        assert_eq!(width(&mut g), ExternalValue::Number(f64::from(SIDE)), "never empty");
    }
    assert_eq!(drawn(device, &mut g, (10, 10)), [0, 0, 0xFF, 0xFF], "drawn in place");
}

/// A GFX movie of `STAGE` with the exporter's gradient-images flag, one gradient image (`g.dds`, gradient 0, 256 a side)
/// and a rectangle over the stage filled with a linear gradient (green to green) whose square spans the stage.
fn gradient_movie() -> Vec<u8> {
    use ruffle_core::swf::{
        self, Color, FillStyle, Fixed8, Fixed16, Gradient, GradientInterpolation, GradientRecord, GradientSpread,
        Header, Matrix, PlaceObject, PlaceObjectAction, Point, PointDelta, Rectangle, Shape, ShapeFlag, ShapeRecord,
        ShapeStyles, StyleChangeData, Tag, Twips,
    };
    let (w, h) = (
        Twips::from_pixels(f64::from(STAGE.0)),
        Twips::from_pixels(f64::from(STAGE.1)),
    );
    let bounds = Rectangle {
        x_min: Twips::ZERO,
        x_max: w,
        y_min: Twips::ZERO,
        y_max: h,
    };
    let green = Color::from_rgba(0xFF00FF00);
    let gradient = Gradient {
        matrix: Matrix {
            a: Fixed16::from_f64(f64::from(w.get()) / 32768.0),
            d: Fixed16::from_f64(f64::from(h.get()) / 32768.0),
            tx: Twips::new(w.get() / 2),
            ty: Twips::new(h.get() / 2),
            ..Matrix::IDENTITY
        },
        spread: GradientSpread::Pad,
        interpolation: GradientInterpolation::Rgb,
        records: vec![
            GradientRecord { ratio: 0, color: green },
            GradientRecord {
                ratio: 255,
                color: green,
            },
        ],
    };
    let edge = |dx: Twips, dy: Twips| ShapeRecord::StraightEdge {
        delta: PointDelta::new(dx, dy),
    };
    let shape = Shape {
        version: 3,
        id: 1,
        shape_bounds: bounds,
        edge_bounds: bounds,
        flags: ShapeFlag::empty(),
        styles: ShapeStyles {
            fill_styles: vec![FillStyle::LinearGradient(gradient)],
            line_styles: Vec::new(),
        },
        shape: vec![
            ShapeRecord::StyleChange(Box::new(StyleChangeData {
                move_to: Some(Point::new(Twips::ZERO, Twips::ZERO)),
                fill_style_0: None,
                fill_style_1: Some(1),
                line_style: None,
                new_styles: None,
            })),
            edge(w, Twips::ZERO),
            edge(Twips::ZERO, h),
            edge(-w, Twips::ZERO),
            edge(Twips::ZERO, -h),
        ],
    };
    let place = PlaceObject {
        version: 2,
        action: PlaceObjectAction::Place(1),
        depth: 1,
        matrix: None,
        color_transform: None,
        ratio: None,
        name: None,
        clip_depth: None,
        class_name: None,
        filters: None,
        background_color: None,
        blend_mode: None,
        clip_actions: None,
        has_image: false,
        is_bitmap_cached: None,
        is_visible: None,
        amf_data: None,
    };
    let header = Header {
        compression: swf::Compression::None,
        version: 8,
        stage_size: bounds,
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut fws = Vec::new();
    swf::write_swf(
        &header,
        &[
            Tag::DefineShape(Box::new(shape)),
            Tag::PlaceObject(Box::new(place)),
            Tag::ShowFrame,
        ],
        &mut fws,
    )
    .unwrap();
    // The exporter's tags after the frame's header: ExporterInfo (tool 0x10A, flags 2: the gradient images), then the
    // gradient image (gradient 0, format 0, 256 a side, "g.dds").
    let header_end = 8 + (5 + 4 * usize::from(fws[8] >> 3)).div_ceil(8) + 4;
    let mut exporter = vec![0x0A, 0x01];
    exporter.extend(2u32.to_le_bytes());
    exporter.extend([0, 0, 0, 0]);
    let mut image = vec![0, 0, 0, 0, 0, 1, 5];
    image.extend_from_slice(b"g.dds");
    let mut tags = Vec::new();
    for (code, data) in [(1000u16, exporter), (1003, image)] {
        tags.extend((code << 6 | 0x3F).to_le_bytes());
        tags.extend((data.len() as u32).to_le_bytes());
        tags.extend(data);
    }
    let mut gfx = b"GFX".to_vec();
    gfx.extend_from_slice(&fws[3..header_end]);
    gfx.extend(tags);
    gfx.extend_from_slice(&fws[header_end..]);
    let len = gfx.len() as u32;
    gfx[4..8].copy_from_slice(&len.to_le_bytes());
    gfx
}

/// A gradient fill whose gradient has an external image, the exporter's flag set, draws that image across its square in
/// place of its ramp. [GFx_DefineExternalGradientImageLoader 0x00911290; GFxFillStyle::GetFillTexture 0x009D0350]
#[test]
fn a_gradient_with_an_external_image_draws_the_image() {
    let (device, _drawing) = device();
    let halves = |_: &str| {
        Some(paragon_assets::atlas::Image {
            width: 256,
            height: 256,
            rgba: (0..256 * 256)
                .flat_map(|i| {
                    if i % 256 < 128 {
                        [0xFF, 0, 0, 0xFF]
                    } else {
                        [0, 0, 0xFF, 0xFF]
                    }
                })
                .collect(),
        })
    };
    let (swf, report) = crate::gfx::to_swf(&gradient_movie(), &mut |name| halves(name)).unwrap();
    assert_eq!((report.external, report.resolved), (1, 1));
    let mut g = Gui::on_device(
        device.clone(),
        &swf,
        "test",
        STAGE,
        Box::new(|_| None),
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.tick(0.0);
    assert_eq!(
        drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)),
        [0xFF, 0, 0, 0xFF],
        "the picture's left half"
    );
    assert_eq!(
        drawn(&device, &mut g, (3 * STAGE.0 / 4, STAGE.1 / 2)),
        [0, 0, 0xFF, 0xFF],
        "its right half"
    );
}

/// HTML `<img src="img://...">` inside a `TextField` resolves through `UiBackend::load_html_image` and renders pixels.
#[test]
fn html_img_tag_renders_scaleform_img_url_in_text_field() {
    let (device, _drawing) = device();
    let files: Files = Box::new(|url| {
        (url == "img://coin.dds").then(|| {
            Arc::from(crate::gfx::encode_png_uncompressed(&paragon_assets::atlas::Image {
                width: 8,
                height: 8,
                rgba: [0xFF, 0, 0, 0xFF].repeat(64),
            }))
        })
    });
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "html_img",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.tick(0.0);
    g.invoke(
        "_root",
        "createTextField",
        &[
            ExternalValue::String("tf".into()),
            ExternalValue::Number(10.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(120.0),
            ExternalValue::Number(80.0),
        ],
    );
    g.set_variable("_root.tf.html", ExternalValue::Bool(true));
    g.set_variable(
        "_root.tf.htmlText",
        ExternalValue::String(r#"<img src="img://coin.dds" width="40" height="40">"#.into()),
    );
    g.tick(33.0);
    // Inside the 40x40 red icon (after TextField's 2px gutter), pixels must be red, not the white background.
    assert_eq!(drawn(&device, &mut g, (20, 20)), [0xFF, 0, 0, 0xFF]);
}

/// `Gui::unbind_url_bitmap` removes both the bare `img://<name>` binding and its `.dds` alias from Ruffle's
/// library so stale portrait GPU textures drop cleanly on resize and later loads resolve from `Files` again.
#[test]
fn unbind_url_bitmap_clears_bare_and_dds_aliases_and_releases_texture_binding() {
    let (device, _drawing) = device();
    let files: Files = Box::new(|url| {
        (url == "img://portrait_a0.dds?Width=64&Height=64").then(|| {
            Arc::from(crate::smooth::image_as_swf(
                &paragon_assets::atlas::Image {
                    width: 2,
                    height: 2,
                    rgba: [0, 0xFF, 0, 0xFF].repeat(4),
                },
                64,
                64,
            ))
        })
    });
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "unbind_test",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.tick(0.0);

    let target = solid(&device, [0xFF, 0, 0, 0xFF]);
    assert!(g.bind_url_bitmap("img://portrait_a0", target));
    let has_mapping = |gui: &mut Gui, url: &str| {
        gui.with_player(|p| p.mutate_with_update_context(|ctx| ctx.library.url_bitmap(url).is_some()))
    };
    assert!(has_mapping(&mut g, "img://portrait_a0"));
    assert!(has_mapping(&mut g, "img://portrait_a0.dds"));

    assert!(g.unbind_url_bitmap("img://portrait_a0"));
    assert!(!has_mapping(&mut g, "img://portrait_a0"));
    assert!(!has_mapping(&mut g, "img://portrait_a0.dds"));
    assert!(!g.unbind_url_bitmap("img://portrait_a0"));

    // After unbinding, loading the URL uses the Files payload (green) instead of the unbound red target.
    g.invoke(
        "_root",
        "createEmptyMovieClip",
        &[ExternalValue::String("c".into()), ExternalValue::Number(5.0)],
    );
    g.invoke(
        "_root.c",
        "loadMovie",
        &[ExternalValue::String("img://portrait_a0.dds?Width=64&Height=64".into())],
    );
    for _ in 0..3 {
        g.tick(33.0);
    }
    assert_eq!(drawn(&device, &mut g, (10, 10)), [0, 0xFF, 0, 0xFF]);
}

/// HTML `<img>` uses `Gui::set_html_images` direct decoded RGBA pixels without calling `Files` or PNG encoding.
#[test]
fn html_img_uses_direct_rgba_provider_without_calling_files() {
    let (device, _drawing) = device();
    let files_called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let files_called_clone = files_called.clone();
    let files: Files = Box::new(move |_| {
        files_called_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        None
    });
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "html_direct_rgba",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.set_html_images(Box::new(|url| {
        (url == "img://gem.dds?Width=40&Height=40").then(|| paragon_assets::atlas::Image {
            width: 8,
            height: 8,
            rgba: [0, 0, 0xFF, 0xFF].repeat(64),
        })
    }));
    g.tick(0.0);
    g.invoke(
        "_root",
        "createTextField",
        &[
            ExternalValue::String("tf".into()),
            ExternalValue::Number(10.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(120.0),
            ExternalValue::Number(80.0),
        ],
    );
    g.set_variable("_root.tf.html", ExternalValue::Bool(true));
    g.set_variable(
        "_root.tf.htmlText",
        ExternalValue::String(r#"<img src="img://gem.dds?Width=40&Height=40" width="40" height="40">"#.into()),
    );
    g.tick(33.0);
    assert_eq!(drawn(&device, &mut g, (20, 20)), [0, 0, 0xFF, 0xFF]);
    assert_eq!(
        files_called.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "direct RGBA HTML image loader must bypass Files/PNG round-trip"
    );
}

/// HTML `<img>` bitmaps with straight-alpha transparent pixels (e.g. DDS rune icons storing `(255, 255, 255, 0)`
/// outside the rune silhouette) are premultiplied before uploading to Ruffle so transparent pixels stay transparent
/// instead of rendering opaque white square backgrounds.
#[test]
fn html_img_premultiplies_straight_alpha_transparent_pixels() {
    let (device, _drawing) = device();
    let files: Files = Box::new(|_| None);
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "html_premultiply_rgba",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.set_html_images(Box::new(|url| {
        if url != "img://ico_rune.dds" {
            return None;
        }
        // Left half: transparent white `(255, 255, 255, 0)`; right half: opaque green `(0, 255, 0, 255)`.
        let mut rgba = Vec::with_capacity(8 * 8 * 4);
        for _y in 0..8 {
            for x in 0..8 {
                if x < 4 {
                    rgba.extend_from_slice(&[255, 255, 255, 0]);
                } else {
                    rgba.extend_from_slice(&[0, 255, 0, 255]);
                }
            }
        }
        Some(paragon_assets::atlas::Image {
            width: 8,
            height: 8,
            rgba,
        })
    }));
    g.tick(0.0);
    g.invoke(
        "_root",
        "createTextField",
        &[
            ExternalValue::String("tf".into()),
            ExternalValue::Number(10.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(0.0),
            ExternalValue::Number(120.0),
            ExternalValue::Number(80.0),
        ],
    );
    g.set_variable("_root.tf.background", ExternalValue::Bool(true));
    g.set_variable("_root.tf.backgroundColor", ExternalValue::Number(0.0));
    g.set_variable("_root.tf.html", ExternalValue::Bool(true));
    g.set_variable(
        "_root.tf.htmlText",
        ExternalValue::String(r#"<img src="img://ico_rune.dds" width="40" height="40">"#.into()),
    );
    g.tick(33.0);
    assert_eq!(
        drawn(&device, &mut g, (10, 20)),
        [0, 0, 0, 0xFF],
        "transparent white pixels must premultiply to clear over the black field rather than white"
    );
    assert_eq!(
        drawn(&device, &mut g, (30, 20)),
        [0, 0xFF, 0, 0xFF],
        "opaque half of the rune icon still renders"
    );
}

/// A kept over-the-frame movie with a bound host texture skips GPU re-encoding when its display list is
/// unchanged, and re-renders immediately once the host calls `Gui::mark_bitmaps_changed`.
#[test]
fn kept_movie_with_bound_host_texture_skips_unchanged_frames_until_marked_changed() {
    use crate::layers::Layer;
    let (device, _drawing) = device();
    let layers = Layers::default();
    layers.set(true, false, &device.device, STAGE, 0);
    let requested = "img://portrait_a0";
    let files: Files = Box::new(move |url| {
        (url == requested).then(|| {
            Arc::from(crate::smooth::image_as_swf(
                &paragon_assets::atlas::Image {
                    width: 2,
                    height: 2,
                    rgba: vec![0xFF; 16],
                },
                64,
                64,
            ))
        })
    });
    let mut g = Gui::on_device(
        device.clone(),
        &movie(),
        "kept_host_skip",
        STAGE,
        files,
        None,
        &[],
        (layers.clone(), 0),
    )
    .unwrap();
    g.tick(0.0);
    let target = solid(&device, [0xFF, 0, 0, 0xFF]);
    assert!(g.bind_url_bitmap(requested, target.clone()));
    g.invoke(
        "_root",
        "createEmptyMovieClip",
        &[ExternalValue::String("c".into()), ExternalValue::Number(5.0)],
    );
    g.invoke("_root.c", "loadMovie", &[ExternalValue::String(requested.into())]);
    for _ in 0..3 {
        g.tick(33.0);
    }

    let step_frame = |gui: &mut Gui| -> bool {
        gui.render();
        assert!(gui.show_kept());
        layers.extract();
        let over = layers.take().expect("extracted over-frame");
        let mut recorded_cmd = false;
        for (_, layer) in over.buffers {
            if let Layer::Kept { buffer: Some(buf), .. } = layer {
                device.queue.submit([buf]);
                recorded_cmd = true;
            }
        }
        layers.finish_frame();
        recorded_cmd
    };

    // Frame 1 draws into the kept texture.
    assert!(step_frame(&mut g), "initial frame must record GPU commands");
    // Frame 2: Flash advances an idle frame (`needs_render` becomes true), but commands and host texture are unchanged.
    g.tick(33.0);
    assert!(g.needs_render());
    assert!(
        !step_frame(&mut g),
        "unchanged kept movie with bound host texture must skip GPU re-encoding"
    );
    // Frame 3: host writes new pixels into the bound texture and notifies the movie.
    fill(&device, &target, [0, 0, 0xFF, 0xFF]);
    g.mark_bitmaps_changed();
    assert!(
        step_frame(&mut g),
        "mark_bitmaps_changed must force GPU re-encoding on next render"
    );
}

/// Non-selectable (`NO_SELECT`) overflowing multiline HTML `TextField`s — such as `abilities.gfx`'s
/// description pane — scroll on mouse wheel when hovered, clamp to `1..=maxscroll`, expose scrolled-into-view
/// `<a href="...">` formula links via `hovered_link_url`, and do not double-scroll when hovering a link that
/// Ruffle's own `EditText::event_dispatch` already scrolled.
#[test]
fn mouse_wheel_scrolls_overflowing_non_selectable_text_field_without_double_scroll() {
    use ruffle_core::swf::{
        self, Compression, Fixed8, Font2, FontFlag, FontLayout, Glyph, Header, Language, Rectangle, SwfStr, Tag, Twips,
    };

    // Build a minimal embedded font library so Ruffle computes deterministic non-zero line heights
    // without requiring system or game install fonts.
    let glyphs: Vec<Glyph> = (32u16..=126)
        .map(|code| Glyph {
            shape_records: Vec::new(),
            code,
            advance: 600,
            bounds: Some(Rectangle::default()),
        })
        .collect();
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels(100.0),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels(100.0),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut font_swf = Vec::new();
    swf::write_swf(
        &header,
        &[
            Tag::DefineFont2(Box::new(Font2 {
                version: 2,
                id: 1,
                name: SwfStr::from_utf8_str("TestFont"),
                language: Language::Latin,
                layout: Some(FontLayout {
                    ascent: 800,
                    descent: 200,
                    leading: 100,
                    kerning: Vec::new(),
                }),
                glyphs,
                flags: FontFlag::HAS_LAYOUT | FontFlag::HAS_WIDE_OFFSETS | FontFlag::HAS_WIDE_CODES,
            })),
            Tag::ShowFrame,
        ],
        &mut font_swf,
    )
    .expect("write synthetic font swf");

    let (device, _drawing) = device();
    let files: Files = Box::new(|_| None);
    let mut g = Gui::on_device(
        device,
        &movie(),
        "wheel_scroll",
        STAGE,
        files,
        None,
        &[],
        (Layers::default(), 0),
    )
    .unwrap();
    g.register_global_font_library(&font_swf);
    g.tick(0.0);

    g.invoke(
        "_root",
        "createTextField",
        &[
            ExternalValue::String("desc".into()),
            ExternalValue::Number(10.0),
            ExternalValue::Number(10.0),
            ExternalValue::Number(10.0),
            ExternalValue::Number(140.0),
            ExternalValue::Number(60.0),
        ],
    );
    g.set_variable("_root.desc.multiline", ExternalValue::Bool(true));
    g.set_variable("_root.desc.wordWrap", ExternalValue::Bool(true));
    g.set_variable("_root.desc.selectable", ExternalValue::Bool(false));
    g.set_variable("_root.desc.embedFonts", ExternalValue::Bool(true));
    g.set_variable("_root.desc.html", ExternalValue::Bool(true));

    let mut html = String::from(r#"<font face="TestFont" size="12">"#);
    for i in 1..=14 {
        html.push_str(&format!("Line {i}<br>"));
    }
    html.push_str(r#"<a href="paragon-formula:bottom">Bottom formula link</a></font>"#);
    g.set_variable("_root.desc.htmlText", ExternalValue::String(html));
    g.tick(33.0);

    let scroll = |gui: &mut Gui| -> usize {
        match gui.get_variable("_root.desc.scroll") {
            ExternalValue::Number(n) => n as usize,
            other => panic!("expected numeric scroll, got {other:?}"),
        }
    };
    let maxscroll = match g.get_variable("_root.desc.maxscroll") {
        ExternalValue::Number(n) => n as usize,
        other => panic!("expected numeric maxscroll, got {other:?}"),
    };
    assert_eq!(scroll(&mut g), 1);
    assert!(
        maxscroll >= 8,
        "expected overflowing text field, got maxscroll={maxscroll}"
    );

    // Scrolling while pointer is outside the TextField does not scroll it.
    g.mouse_move(2.0, 2.0);
    g.mouse_wheel(-3.0);
    assert_eq!(scroll(&mut g), 1);

    // Hover inside the non-selectable TextField (plain text, not a link) and scroll down 3 lines.
    g.mouse_move(40.0, 30.0);
    g.mouse_wheel(-3.0);
    assert_eq!(scroll(&mut g), 4, "single wheel notch down must advance by 3 lines");

    // Scroll to the bottom and verify clamping + that the bottom `<a href>` link is now reachable.
    g.mouse_wheel(-100.0);
    assert_eq!(scroll(&mut g), maxscroll);

    let mut link_pos = None;
    for y in (12..=68).step_by(2) {
        if g.hovered_link_url(30, y).as_deref() == Some("paragon-formula:bottom") {
            link_pos = Some((30.0, f64::from(y)));
            break;
        }
    }
    let (lx, ly) = link_pos.expect("scrolled-into-view bottom link must be hit-testable via hovered_link_url");

    // Hover directly over the `<a href>` link (where Ruffle's AVM1 mouse pick matches) and scroll up 2 lines:
    // must advance by 2 lines, NOT 4 (no double-scroll!).
    g.mouse_move(lx, ly);
    g.mouse_wheel(2.0);
    assert_eq!(
        scroll(&mut g),
        maxscroll - 2,
        "wheel over link inside NO_SELECT field must not double-scroll"
    );

    // Scroll back to top and verify clamping to 1.
    g.mouse_move(40.0, 30.0);
    g.mouse_wheel(100.0);
    assert_eq!(scroll(&mut g), 1);
}
