//! Renders the fixtures on whatever GPU (or software rasteriser) is around.
//! Skipped when no adapter exists, e.g. on CI machines without drivers.

use bb_render::headless;

fn fixture(name: &str) -> bb_core::Project {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    bb_formats::bbmodel::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn renders_fixtures() {
    if let Err(e) = headless::device() {
        eprintln!("skipping GPU test: {e}");
        return;
    }
    for name in ["java_block.bbmodel", "bedrock_entity.bbmodel"] {
        let project = fixture(name);
        let img = headless::render_project(&project, None, [320, 240], None).unwrap();
        let bg = img.get_pixel(0, 0).0;
        let covered = img.pixels().filter(|p| {
            let d: i32 = (0..3).map(|i| (p.0[i] as i32 - bg[i] as i32).abs()).sum();
            d > 40
        });
        let ratio = covered.count() as f32 / (320.0 * 240.0);
        assert!(
            ratio > 0.05,
            "{name}: model covers only {:.1}% of the image",
            ratio * 100.0
        );
    }
}
