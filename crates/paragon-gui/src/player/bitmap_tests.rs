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

/// Windows' software adapter (WARP), so that no GPU is needed; where there is none (macOS), the machine's own.
fn device() -> Device {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = |force_fallback_adapter| {
        futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter,
            ..Default::default()
        }))
    };
    let adapter = adapter(true).or_else(|_| adapter(false)).expect("an adapter");
    let (device, queue) = futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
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
#[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
fn bind_render_target_image_0x0051a5d0_binds_an_image_under_the_name() {
    let device = device();
    let mut g = gui(&device);
    assert!(g.bind_bitmap("pic", halves(&device, PICTURE)));
    assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF, 0, 0, 0xFF]);
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: no resource under the name (the lookup at 0x0051A673 gives none,
/// 0x0051A6A6) gives the empty handle; the movie draws its own picture as before.
#[test]
#[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
fn bind_render_target_image_0x0051a5d0_binds_nothing_without_the_name() {
    let device = device();
    let mut g = gui(&device);
    assert!(!g.bind_bitmap("none", halves(&device, PICTURE)));
    assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF; 4]);
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: a resource under the name that is not an image (its type's high
/// byte not 1, 0x0051A6BA) gives the empty handle.
#[test]
#[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
fn bind_render_target_image_0x0051a5d0_binds_no_resource_but_an_image() {
    let device = device();
    let mut g = gui(&device);
    assert!(!g.bind_bitmap("clip", halves(&device, PICTURE)));
}

/// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: the target is given the image at the picture's own size
/// (`GImageInfo::SetTexture` 0x0090D440 with the image info's width and height, 0x0051A838-0x0051A848), so a target
/// of another size is stretched over the picture: one twice as wide shows its right half over the picture's right
/// half.
#[test]
#[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
fn bind_render_target_image_0x0051a5d0_stretches_the_target_over_the_picture() {
    let device = device();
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
    const SIDE: u32 = 146;
    let device = device();
    let files: Files = Box::new(|url| {
        (url == "img://portrait_a0").then(|| {
            crate::smooth::image_as_swf(
                &paragon_assets::atlas::Image {
                    width: 2,
                    height: 2,
                    rgba: vec![0xFF; 16],
                },
                SIDE,
                SIDE,
            )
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
    let target = solid(&device, [0xFF, 0, 0, 0xFF]);
    assert!(g.bind_url_bitmap("img://portrait_a0", target.clone()));
    g.invoke(
        "_root",
        "createEmptyMovieClip",
        &[ExternalValue::String("c".into()), ExternalValue::Number(5.0)],
    );
    g.invoke(
        "_root.c",
        "loadMovie",
        &[ExternalValue::String("img://portrait_a0".into())],
    );
    for _ in 0..3 {
        g.tick(33.0);
    }
    let width = |g: &mut Gui| g.get_variable("_root.c._width");
    assert_eq!(width(&mut g), ExternalValue::Number(f64::from(SIDE)));
    assert_eq!(
        drawn(&device, &mut g, (10, 10)),
        [0xFF, 0, 0, 0xFF],
        "the target, not the served copy"
    );
    fill(&device, &target, [0, 0, 0xFF, 0xFF]);
    for _ in 0..3 {
        g.tick(33.0);
        assert_eq!(width(&mut g), ExternalValue::Number(f64::from(SIDE)), "never empty");
    }
    assert_eq!(drawn(&device, &mut g, (10, 10)), [0, 0, 0xFF, 0xFF], "drawn in place");
}
