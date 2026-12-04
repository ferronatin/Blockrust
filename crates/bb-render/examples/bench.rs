//! Rough timings for a large model.
//!
//! cargo run --release -p bb-render --example bench -- [cubes]

use std::time::Instant;

use bb_core::{Cube, Element, Project};
use bb_formats::bbmodel;
use bb_render::{SceneMesh, SceneOptions, Viewport, headless};

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let count: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10_000);
    let mut project = Project::new("free");
    let side = (count as f64).cbrt().ceil() as usize;
    for i in 0..count {
        let (x, y, z) = (i % side, (i / side) % side, i / (side * side));
        let from = [x as f64 * 2.0, y as f64 * 2.0, z as f64 * 2.0];
        project.add_element(
            Element::Cube(Cube {
                from,
                to: [from[0] + 1.5, from[1] + 1.5, from[2] + 1.5],
                origin: from,
                rotation: [0.0, (i % 4) as f64 * 22.5, 0.0],
                color: (i % 10) as i64,
                ..Default::default()
            }),
            None,
        );
    }

    let t = Instant::now();
    let text = bbmodel::compile(&project, false);
    let save = ms(t);
    let t = Instant::now();
    let parsed = bbmodel::parse(&text).unwrap();
    let open = ms(t);
    assert_eq!(parsed.elements.len(), count);

    let t = Instant::now();
    let scene = SceneMesh::build(&project, &SceneOptions::default(), &|_| None);
    let build = ms(t);

    println!("cubes:            {count}");
    println!("file size:        {:.1} MB", text.len() as f64 / 1e6);
    println!("save .bbmodel:    {save:.1} ms");
    println!("open .bbmodel:    {open:.1} ms");
    println!(
        "build mesh:       {build:.1} ms ({} triangles)",
        scene.indices.len() / 3
    );

    match headless::device() {
        Ok((device, queue, name)) => {
            let mut vp = Viewport::new(&device, &queue);
            let t = Instant::now();
            vp.upload_scene(&device, &queue, &scene);
            let upload = ms(t);
            let camera = headless::framed_camera(&project);
            vp.render(&device, &queue, [1280, 720], &camera);
            vp.read_pixels(&device, &queue);
            let frames = 20;
            let t = Instant::now();
            for _ in 0..frames {
                vp.render(&device, &queue, [1280, 720], &camera);
            }
            vp.read_pixels(&device, &queue);
            println!("upload to GPU:    {upload:.1} ms");
            println!(
                "render 1280x720:  {:.2} ms/frame on {name}",
                ms(t) / frames as f64
            );
        }
        Err(e) => println!("GPU: {e}"),
    }
}
