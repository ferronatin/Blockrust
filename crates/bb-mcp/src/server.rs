//! Model Context Protocol server: JSON-RPC 2.0 over stdio (Claude Desktop,
//! Claude Code, Codex and other local clients) or Streamable HTTP (remote
//! clients such as ChatGPT developer mode, through an HTTPS tunnel).

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use crate::tools::{self, Session};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Blockrust builds Minecraft-style models (blocks, items, swords, mobs with pixel-art textures, box UV, \
body templates with vanilla proportions, animation presets, Java resource packs, Bedrock add-ons, GeckoLib) and smooth low-poly 3D models \
(Blockbench .bbmodel, glTF, OBJ). Workflow: 1) call get_guide once (topic minecraft for Minecraft models), 2) start from a template \
(quadruped, biped, bird, fish, insect, slime, item, block) when one fits, 3) build_model with a full spec, 4) fix what the review in the \
result reports and refine with edit_model, 5) check other views and animations with render_preview, 6) save_model / export_model \
(make_variants for colour variants, tool sets and block states). Units are 1/16 block, y is up, models face -Z and stand on y = 0.";

const MINECRAFT_PROMPT: &str = "Create a beautiful Minecraft-style model with Blockrust: {subject}.\n\n\
1. Call get_guide with topic minecraft and follow its art direction; look at the closest mc_ example.\n\
2. Start from a template when one fits (quadruped, biped, bird, fish, insect, slime, item, block) and customise palette, face, material, markings and parts; if I shared a picture, use palette_from_image.\n\
3. Call build_model with the complete spec. Entities get idle and walk animations (presets) and more if they fit.\n\
4. Fix everything the review in the result reports (aim for 90+), then critique the preview yourself (readable face/sprite, contrast) and refine with edit_model.\n\
5. Check other views, display slots for items/blocks, and every animation as a contact sheet.\n\
6. Save it with save_model and export: java_resource_pack (items/blocks), bedrock_addon (mobs; items become animated attachables) or geckolib (animated mobs/items for Java mods); tell me where the files are and how to use them in game.";

const PROMPT_TEXT: &str = "Create a beautiful low-poly 3D model with Blockrust: {subject}.\n\n\
1. Call get_guide and follow its art direction.\n\
2. Decide the silhouette, a 4-8 color palette with hue-shifted shades, and the parts (bones) with pivots where they bend.\n\
3. Call build_model with the complete spec, including at least an idle animation (and walk/fly/sway if it fits).\n\
4. Look at the preview critically (proportions, gaps, floating parts, colors) and fix issues with edit_model.\n\
5. Check render_preview from the back and side, and each animation as a contact sheet.\n\
6. Save it with save_model and tell me where it is.";

pub struct Server {
    workdir: PathBuf,
    sessions: HashMap<String, Session>,
}

fn ok(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn err(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

impl Server {
    pub fn new(workdir: PathBuf) -> Server {
        Server {
            workdir,
            sessions: HashMap::new(),
        }
    }

    fn session(&mut self, id: &str) -> &mut Session {
        let workdir = self.workdir.clone();
        self.sessions
            .entry(id.to_owned())
            .or_insert_with(|| Session::new(workdir))
    }

    /// Handles one JSON-RPC message; `None` for notifications.
    pub fn handle(&mut self, session: &str, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = id else {
            // Notifications (initialized, cancelled, ...) need no answer.
            return None;
        };
        // A message without a method is a response to a request we never sent.
        msg.get("method")?;
        let result = match method {
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL_VERSION);
                let version = if SUPPORTED_VERSIONS.contains(&requested) {
                    requested
                } else {
                    PROTOCOL_VERSION
                };
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": {"listChanged": false},
                        "prompts": {"listChanged": false},
                        "resources": {"listChanged": false, "subscribe": false}
                    },
                    "serverInfo": {"name": "blockrust", "title": "Blockrust low-poly modeler", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": tools::definitions()}),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args: Map<String, Value> = params
                    .get("arguments")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let known = tools::definitions()
                    .as_array()
                    .is_some_and(|t| t.iter().any(|d| d["name"] == name));
                if !known {
                    return Some(err(&id, -32602, &format!("unknown tool: {name}")));
                }
                self.session(session).call(name, &args).to_json()
            }
            "prompts/list" => json!({"prompts": [{
                "name": "minecraft_model",
                "title": "Create a Minecraft-style model",
                "description": "Guided workflow for a Minecraft-style block, item or animated mob with pixel-art textures, exported as a resource pack or add-on.",
                "arguments": [{"name": "subject", "description": "What to make, e.g. 'an enchanted ruby sword' or 'a cute snail mob'", "required": true}]
            }, {
                "name": "lowpoly_model",
                "title": "Create a low-poly model",
                "description": "Guided workflow to design, build, check and save a beautiful animated low-poly model.",
                "arguments": [{"name": "subject", "description": "What to make, e.g. 'a sleepy red fox'", "required": true}]
            }]}),
            "prompts/get" => {
                let subject = params
                    .pointer("/arguments/subject")
                    .and_then(Value::as_str)
                    .unwrap_or("something charming");
                json!({
                    "description": "Create a low-poly model",
                    "messages": [{"role": "user", "content": {"type": "text", "text": if params.get("name").and_then(Value::as_str) == Some("minecraft_model") { MINECRAFT_PROMPT } else { PROMPT_TEXT }.replace("{subject}", subject)}}]
                })
            }
            "resources/list" => {
                let mut list = vec![
                    json!({"uri": "blockrust://guide/design", "name": "design-guide", "title": "Low-poly design guide", "mimeType": "text/markdown"}),
                    json!({"uri": "blockrust://guide/spec", "name": "spec", "title": "Model spec reference", "mimeType": "text/markdown"}),
                ];
                for (n, _) in tools::EXAMPLES {
                    list.push(json!({"uri": format!("blockrust://examples/{n}"), "name": n, "title": format!("Example: {n}"), "mimeType": "application/json"}));
                }
                json!({"resources": list})
            }
            "resources/templates/list" => json!({"resourceTemplates": []}),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                let (mime, text) = match uri {
                    "blockrust://guide/design" => ("text/markdown", tools::GUIDE),
                    "blockrust://guide/spec" => ("text/markdown", tools::SPEC_REFERENCE),
                    _ => match uri
                        .strip_prefix("blockrust://examples/")
                        .and_then(|n| tools::EXAMPLES.iter().find(|(x, _)| *x == n))
                    {
                        Some((_, s)) => ("application/json", *s),
                        None => {
                            return Some(err(&id, -32002, &format!("resource not found: {uri}")));
                        }
                    },
                };
                json!({"contents": [{"uri": uri, "mimeType": mime, "text": text}]})
            }
            "logging/setLevel" => json!({}),
            "completion/complete" => json!({"completion": {"values": [], "hasMore": false}}),
            _ => return Some(err(&id, -32601, &format!("method not found: {method}"))),
        };
        Some(ok(&id, result))
    }

    /// Handles a message or a batch.
    pub fn handle_text(&mut self, session: &str, text: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(batch)) => {
                let out: Vec<Value> = batch
                    .iter()
                    .filter_map(|m| self.handle(session, m))
                    .collect();
                (!out.is_empty()).then_some(Value::Array(out))
            }
            Ok(msg) => self.handle(session, &msg),
            Err(e) => Some(err(&Value::Null, -32700, &format!("parse error: {e}"))),
        }
    }
}

/// Newline-delimited JSON-RPC on stdin/stdout. Logs go to stderr.
pub fn run_stdio(workdir: PathBuf) -> std::io::Result<()> {
    let mut server = Server::new(workdir);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_text("stdio", &line) {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn new_session_id() -> String {
    bb_core::new_uuid().simple().to_string()
}

/// Streamable HTTP transport on `addr` (e.g. 127.0.0.1:8848), endpoint `/mcp`.
/// Replies are plain JSON (allowed by the spec); GET streams are not offered.
/// `token`: when set, requests need `Authorization: Bearer <token>`.
pub fn run_http(workdir: PathBuf, addr: &str, token: Option<String>) -> Result<(), String> {
    let http =
        tiny_http::Server::http(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    eprintln!("Blockrust MCP server listening on http://{addr}/mcp");
    let server = Arc::new(Mutex::new(Server::new(workdir)));
    for mut request in http.incoming_requests() {
        let url = request.url().to_owned();
        let path = url.split('?').next().unwrap_or("");
        let method = request.method().clone();
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|h| {
                (
                    h.field.as_str().as_str().to_ascii_lowercase(),
                    h.value.as_str().to_owned(),
                )
            })
            .collect();
        let get = |name: &str| {
            let name = name.to_ascii_lowercase();
            headers
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.clone())
        };
        let cors = [
            header("Access-Control-Allow-Origin", "*"),
            header(
                "Access-Control-Allow-Headers",
                "content-type, authorization, mcp-session-id, mcp-protocol-version",
            ),
            header("Access-Control-Expose-Headers", "mcp-session-id"),
            header("Access-Control-Allow-Methods", "POST, GET, DELETE, OPTIONS"),
        ];
        let respond = |request: tiny_http::Request,
                       status: u16,
                       body: String,
                       extra: Vec<tiny_http::Header>| {
            let mut r = tiny_http::Response::from_string(body).with_status_code(status);
            for h in cors.iter().cloned().chain(extra) {
                r.add_header(h);
            }
            let _ = request.respond(r);
        };
        if method == tiny_http::Method::Options {
            respond(request, 204, String::new(), vec![]);
            continue;
        }
        if path == "/" || path == "/health" {
            respond(
                request,
                200,
                "Blockrust MCP server. Endpoint: /mcp".into(),
                vec![header("Content-Type", "text/plain")],
            );
            continue;
        }
        if path != "/mcp" {
            respond(request, 404, "not found".into(), vec![]);
            continue;
        }
        if let Some(t) = &token
            && get("Authorization").as_deref() != Some(&format!("Bearer {t}"))
        {
            respond(
                request,
                401,
                "missing or wrong bearer token".into(),
                vec![header("WWW-Authenticate", "Bearer")],
            );
            continue;
        }
        match method {
            tiny_http::Method::Post => {
                let mut body = String::new();
                if request.as_reader().read_to_string(&mut body).is_err() {
                    respond(request, 400, "unreadable body".into(), vec![]);
                    continue;
                }
                let is_init = serde_json::from_str::<Value>(&body)
                    .ok()
                    .is_some_and(|v| v.get("method").and_then(Value::as_str) == Some("initialize"));
                let session = match get("Mcp-Session-Id") {
                    Some(s) => s,
                    None if is_init => new_session_id(),
                    // Clients that skip sessions share one model.
                    None => "default".into(),
                };
                let reply = server
                    .lock()
                    .map_err(|_| "server state poisoned".to_string())?
                    .handle_text(&session, &body);
                let mut headers = vec![header("Mcp-Session-Id", &session)];
                match reply {
                    Some(v) => {
                        headers.push(header("Content-Type", "application/json"));
                        respond(request, 200, v.to_string(), headers);
                    }
                    None => respond(request, 202, String::new(), headers),
                }
            }
            tiny_http::Method::Delete => {
                if let Some(s) = get("Mcp-Session-Id")
                    && let Ok(mut srv) = server.lock()
                {
                    srv.sessions.remove(&s);
                }
                respond(request, 200, String::new(), vec![]);
            }
            _ => respond(
                request,
                405,
                "use POST".into(),
                vec![header("Allow", "POST, DELETE, OPTIONS")],
            ),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_and_tools() {
        let mut s = Server::new(std::env::temp_dir());
        let init = s
            .handle_text("t", r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#)
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(
            s.handle_text(
                "t",
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
        );
        let list = s
            .handle_text("t", r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"build_model") && names.contains(&"render_preview"));
        let guide = s
            .handle_text("t", r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_guide","arguments":{"topic":"spec"}}}"#)
            .unwrap();
        assert_eq!(guide["result"]["isError"], false);
        let bad = s
            .handle_text("t", r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"build_model","arguments":{"spec":{"parts":[]}}}}"#)
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let missing = s
            .handle_text("t", r#"{"jsonrpc":"2.0","id":5,"method":"nope"}"#)
            .unwrap();
        assert_eq!(missing["error"]["code"], -32601);
    }

    #[test]
    fn every_example_builds() {
        for (name, text) in tools::EXAMPLES {
            let spec: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let (p, _, stats) = crate::spec::build(&spec).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!p.elements.is_empty(), "{name}");
            assert!(stats.warnings.is_empty(), "{name}: {:?}", stats.warnings);
            // Java blocks/items cannot be animated in Minecraft.
            if p.meta.model_format != "java_block" {
                assert!(!p.animations.is_empty(), "{name} should be animated");
            }
        }
    }
}
