//! Plays a movie of the install on Ruffle's own offscreen device and saves a frame:
//! `render <name.gfx> <out.png> [frames] [width height]`. Bevy is not in it: this is the movie alone.
//! With `HIT=x,y[;x,y...]` set, it prints what the engine's hit test (any shape, and a clip with a handler) finds at those points (#278).
use paragon_assets::atlas::Atlases;
use paragon_gui::gfx;
use paragon_gui::player::{ExternalValue, Gui, Host};
use ruffle_render_wgpu::backend::WgpuRenderBackend;
use ruffle_render_wgpu::target::TextureTarget;
use std::any::Any;
use std::path::PathBuf;

/// The talk table's strings for `GetTlkString`, as the game answers it.
struct Tlk(paragon_formats::tlk::Table);

impl Host for Tlk {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<paragon_gui::player::Reply> {
        if name != "GetTlkString" {
            return None;
        }
        let id: u32 = args.split_whitespace().next()?.parse().ok()?;
        self.0.find_string(id).map(|s| ExternalValue::String(s).into())
    }

    fn external(&mut self, _name: &str, _args: &[ExternalValue]) -> ExternalValue {
        ExternalValue::Undefined
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args[0].clone();
    let out = args[1].clone();
    let frames: usize = args.get(2).map_or(30, |s| s.parse().unwrap());
    let size: (u32, u32) = (
        args.get(3).map_or(1024, |s| s.parse().unwrap()),
        args.get(4).map_or(768, |s| s.parse().unwrap()),
    );
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins".into(),
        PathBuf::from,
    );
    let cache = std::env::temp_dir().join("paragon-index");
    let index = std::sync::Arc::new(paragon_assets::Index::build(&game, None, Some(&cache)).expect("install"));
    let mut atlases = Atlases::new(index.clone());

    let (swf, report) = gfx::to_swf(&index.read(&name).expect("movie"), &mut |n| atlases.image(n)).expect("convert");
    println!("{report:?}");
    // Other movies a movie asks for (fonts): converted when asked.
    let files_index = index.clone();
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = files_index.read(&file.replace(".swf", ".gfx")).ok()?;
        gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| s)
    });

    let backend =
        WgpuRenderBackend::for_offscreen(size, wgpu::Backends::PRIMARY, wgpu::PowerPreference::HighPerformance)
            .expect("device");
    let mut gui = Gui::new(
        Box::new(backend),
        &swf,
        &name.replace(".gfx", ".swf"),
        size,
        files,
        None,
        &[],
    )
    .expect("player");
    let tlk = std::fs::read(game.join("packages/core/data/talktables/core_en-us.tlk")).expect("talk table");
    gui.set_host(Box::new(Tlk(
        paragon_formats::tlk::Table::parse(tlk).expect("talk table")
    )));
    gui.register_font(
        &["$BodyFont", "Dragon Text"],
        &index.read("nogard_text.ttf").expect("font"),
    );
    gui.register_font(&["$TitleFont", "Nogard"], &index.read("nogard.ttf").expect("font"));
    let mut started = false;
    for i in 0..frames {
        gui.tick(33.0);
        if gui.is_ready() && !started {
            // As the engine opens a screen: StartSceneFromGame, then PlayScene.
            started = true;
            println!(
                "StartSceneFromGame -> {:?}",
                gui.invoke("_root", "StartSceneFromGame", &[])
            );
        }
        if i == 0 || gui.is_ready() {
            gui.render();
        }
    }
    println!(
        "ready {}, frame {:?}",
        gui.is_ready(),
        gui.with_player(|p| p.current_frame())
    );
    gui.set_variable("_root.dao_test", ExternalValue::Number(42.0));
    println!(
        "round trip: _root.dao_test = {:?}, _root._name = {:?}, _root.fsc_retval = {:?}",
        gui.get_variable("_root.dao_test"),
        gui.get_variable("_root._name"),
        gui.get_variable("_root.fsc_retval")
    );
    for t in gui.take_traces() {
        println!("trace: {t}");
    }
    for c in gui.take_commands() {
        println!("fscommand: {c}");
    }
    if let Ok(points) = std::env::var("HIT") {
        for p in points.split(';') {
            let (x, y) = p.split_once(',').expect("x,y");
            let (x, y): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
            gui.mouse_move(x, y);
            println!(
                "hit {x},{y}: over {} any {:?} handler {:?}",
                gui.over(),
                gui.top_entity(true),
                gui.top_entity(false)
            );
        }
    }
    let image = gui.with_player(|p| {
        let renderer: &mut dyn Any = p.renderer_mut();
        renderer
            .downcast_mut::<WgpuRenderBackend<TextureTarget>>()
            .expect("offscreen")
            .capture_frame()
    });
    image.expect("frame").save(out).expect("png");
}
