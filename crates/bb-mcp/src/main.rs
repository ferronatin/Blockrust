//! `blockrust-mcp`: the Blockrust MCP server and command-line builder.

use std::path::PathBuf;

const USAGE: &str = "\
blockrust-mcp — build beautiful low-poly models with AI agents

USAGE:
  blockrust-mcp                          MCP server on stdio (Claude Desktop, Claude Code, Codex)
  blockrust-mcp --http [ADDR]            MCP server over Streamable HTTP at http://ADDR/mcp
                                         (default 127.0.0.1:8848; for ChatGPT put an HTTPS tunnel in front)
        [--token TOKEN]                  require `Authorization: Bearer TOKEN`
  blockrust-mcp build SPEC.json OUT.bbmodel [--png OUT.png] [--obj OUT.obj]
                                         build a model from a spec file
  blockrust-mcp render MODEL.bbmodel OUT.png [--view three_quarter] [--size 768]
                                         [--animation NAME --times 0,0.25,0.5]
  blockrust-mcp review MODEL.bbmodel     quality review (score + concrete fixes)
  blockrust-mcp export MODEL.bbmodel FORMAT OUT [--namespace NS]
                                         java_resource_pack, bedrock_addon, geckolib, gltf, ...
  blockrust-mcp example NAME             print a built-in example spec (fox, pine_tree, ...)

OPTIONS:
  --workdir DIR                          base directory for relative paths (default: current)
";

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let workdir = arg_value(&args, "--workdir")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    match args.first().map(String::as_str) {
        None => {
            if let Err(e) = bb_mcp::server::run_stdio(workdir) {
                fail(e);
            }
        }
        Some("--workdir") if args.len() == 2 => {
            if let Err(e) = bb_mcp::server::run_stdio(workdir) {
                fail(e);
            }
        }
        Some("--http") => {
            let addr = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .unwrap_or_else(|| "127.0.0.1:8848".into());
            let token =
                arg_value(&args, "--token").or_else(|| std::env::var("BLOCKRUST_MCP_TOKEN").ok());
            if let Err(e) = bb_mcp::server::run_http(workdir, &addr, token) {
                fail(e);
            }
        }
        Some("build") => {
            let (Some(spec_path), Some(out)) = (args.get(1), args.get(2)) else {
                fail(USAGE);
            };
            let text = std::fs::read_to_string(spec_path)
                .unwrap_or_else(|e| fail(format!("{spec_path}: {e}")));
            let spec: serde_json::Value =
                serde_json::from_str(&text).unwrap_or_else(|e| fail(format!("{spec_path}: {e}")));
            let mut session = bb_mcp::tools::Session::new(workdir);
            let mut call = |name: &str, a: serde_json::Value| {
                let r = session.call(name, a.as_object().expect("object"));
                for c in &r.content {
                    if let bb_mcp::tools::Content::Text(t) = c {
                        eprintln!("{t}");
                    }
                }
                if r.is_error {
                    std::process::exit(1);
                }
            };
            call(
                "build_model",
                serde_json::json!({"spec": spec, "save_path": out, "preview": false}),
            );
            if let Some(png) = arg_value(&args, "--png") {
                call(
                    "render_preview",
                    serde_json::json!({"views": ["three_quarter", "front", "left", "back"], "size": 512, "save_path": png}),
                );
            }
            if let Some(obj) = arg_value(&args, "--obj") {
                call(
                    "export_model",
                    serde_json::json!({"format": "obj", "path": obj}),
                );
            }
        }
        Some("render") => {
            let (Some(model), Some(out)) = (args.get(1), args.get(2)) else {
                fail(USAGE);
            };
            let mut session = bb_mcp::tools::Session::new(workdir);
            let r = session.call(
                "open_model",
                serde_json::json!({"path": model, "preview": false})
                    .as_object()
                    .expect("object"),
            );
            if r.is_error {
                fail("cannot open the model");
            }
            let views: Vec<String> = arg_value(&args, "--view")
                .unwrap_or_else(|| "three_quarter".into())
                .split(',')
                .map(str::to_owned)
                .collect();
            let size: u64 = arg_value(&args, "--size")
                .and_then(|s| s.parse().ok())
                .unwrap_or(768);
            let times: Vec<f64> = arg_value(&args, "--times")
                .map(|s| s.split(',').filter_map(|t| t.trim().parse().ok()).collect())
                .unwrap_or_default();
            let mut a = serde_json::json!({"views": views, "size": size, "save_path": out});
            if let Some(anim) = arg_value(&args, "--animation") {
                a["animation"] = anim.into();
            }
            if !times.is_empty() {
                a["times"] = times.into();
            }
            let r = session.call("render_preview", a.as_object().expect("object"));
            if r.is_error {
                for c in &r.content {
                    if let bb_mcp::tools::Content::Text(t) = c {
                        eprintln!("{t}");
                    }
                }
                std::process::exit(1);
            }
            eprintln!("wrote {out}");
        }
        Some("review") => {
            let Some(model) = args.get(1) else {
                fail(USAGE);
            };
            let mut session = bb_mcp::tools::Session::new(workdir);
            let r = session.call(
                "open_model",
                serde_json::json!({"path": model, "preview": false})
                    .as_object()
                    .expect("object"),
            );
            if r.is_error {
                fail("cannot open the model");
            }
            let r = session.call("review_model", &serde_json::Map::new());
            for c in &r.content {
                if let bb_mcp::tools::Content::Text(t) = c {
                    println!("{t}");
                }
            }
        }
        Some("export") => {
            let (Some(model), Some(format), Some(out)) = (args.get(1), args.get(2), args.get(3))
            else {
                fail(USAGE);
            };
            let mut session = bb_mcp::tools::Session::new(workdir);
            let r = session.call(
                "open_model",
                serde_json::json!({"path": model, "preview": false})
                    .as_object()
                    .expect("object"),
            );
            if r.is_error {
                fail("cannot open the model");
            }
            let mut a = serde_json::json!({"format": format, "path": out});
            if let Some(ns) = arg_value(&args, "--namespace") {
                a["namespace"] = ns.into();
            }
            let r = session.call("export_model", a.as_object().expect("object"));
            for c in &r.content {
                if let bb_mcp::tools::Content::Text(t) = c {
                    println!("{t}");
                }
            }
            if r.is_error {
                std::process::exit(1);
            }
        }
        Some("example") => {
            let name = args.get(1).map(String::as_str).unwrap_or("");
            match bb_mcp::tools::EXAMPLES.iter().find(|(n, _)| *n == name) {
                Some((_, s)) => println!("{s}"),
                None => fail(format!(
                    "examples: {}",
                    bb_mcp::tools::EXAMPLES
                        .iter()
                        .map(|(n, _)| *n)
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            }
        }
        Some("-h") | Some("--help") | Some("help") => print!("{USAGE}"),
        Some(other) => fail(format!("unknown command {other}\n\n{USAGE}")),
    }
}
