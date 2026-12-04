//! Renders a `.bbmodel` to a PNG without opening a window.
//!
//! cargo run -p bb-render --example render_png -- model.bbmodel out.png [width] [height]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: render_png <model.bbmodel> <out.png> [width] [height]");
        std::process::exit(2);
    }
    let path = std::path::Path::new(&args[1]);
    let width = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(800);
    let height = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(600);
    let text = std::fs::read_to_string(path).expect("cannot read model");
    let project = bb_formats::bbmodel::parse(&text).expect("invalid .bbmodel");
    match bb_render::headless::device() {
        Ok((_, _, name)) => eprintln!("adapter: {name}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    let start = std::time::Instant::now();
    let img = bb_render::headless::render_project(&project, path.parent(), [width, height], None)
        .expect("render failed");
    eprintln!("rendered {}x{} in {:?}", width, height, start.elapsed());
    img.save(&args[2]).expect("cannot write png");
}
