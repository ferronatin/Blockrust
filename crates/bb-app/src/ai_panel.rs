//! "Assistente IA": a chat panel inside Blockrust. The request goes to the
//! Claude API with the same tools as the MCP server (build, edit, render,
//! review...), working on the model that is open; the result comes back as
//! one undo step. Needs an Anthropic API key (typed in the panel or in the
//! `ANTHROPIC_API_KEY` environment variable); it is kept in memory only.

use std::sync::mpsc::{Receiver, Sender, channel};

use base64::Engine;
use bb_core::Project;
use serde_json::{Value, json};

pub const MODELS: &[(&str, &str)] = &[
    ("claude-sonnet-5-5", "Claude Sonnet 5.5 (equilibrado)"),
    ("claude-opus-5-5", "Claude Opus 5.5 (mais capaz)"),
    ("claude-haiku-5-5", "Claude Haiku 5.5 (mais rápido)"),
];

/// Tools the panel exposes: everything that works on the open model, not
/// the ones that read or write arbitrary files.
const TOOLS: &[&str] = &[
    "get_guide",
    "list_examples",
    "get_example",
    "build_model",
    "edit_model",
    "get_model",
    "render_preview",
    "review_model",
];

const SYSTEM: &str = "Você é o assistente de modelagem do Blockrust, um editor de modelos 3D em blocos (estilo Minecraft). O usuário fala português do Brasil: responda em português, curto e direto.\n\nO modelo aberto no editor já está carregado nas ferramentas. Para mudar o modelo use edit_model (ou build_model para recriar do zero); depois confira com render_preview e review_model e corrija o que estiver feio antes de responder. Se o modelo não tiver spec (foi feito à mão), recrie-o com build_model a partir do que você vê no render, mantendo nomes, proporções e cores. Para modelos de Minecraft siga o guia (get_guide topic minecraft): 1 texel por unidade, esqueletos-base (template), materiais e rostos em pixel art. Ao terminar, diga em uma ou duas frases o que mudou.";

pub enum AiEvent {
    Status(String),
    Text(String),
    Project(Box<Project>),
    Done(Vec<Value>),
    Error(String),
}

pub struct ChatLine {
    pub user: bool,
    pub text: String,
}

pub struct AiPanel {
    pub open: bool,
    pub input: String,
    pub key: String,
    pub model: usize,
    pub lines: Vec<ChatLine>,
    pub status: Option<String>,
    pub busy: bool,
    rx: Option<Receiver<AiEvent>>,
    /// The API conversation, so follow-ups keep the context.
    history: Vec<Value>,
}

impl Default for AiPanel {
    fn default() -> Self {
        AiPanel {
            open: false,
            input: String::new(),
            key: std::env::var("ANTHROPIC_API_KEY").unwrap_or_default(),
            model: 0,
            lines: Vec::new(),
            status: None,
            busy: false,
            rx: None,
            history: Vec::new(),
        }
    }
}

fn tool_specs() -> Vec<Value> {
    bb_mcp::tools::definitions()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t["name"].as_str().is_some_and(|n| TOOLS.contains(&n)))
        .map(|t| json!({"name": t["name"], "description": t["description"], "input_schema": t["inputSchema"]}))
        .collect()
}

fn to_blocks(r: &bb_mcp::tools::ToolResult) -> Vec<Value> {
    r.content
        .iter()
        .map(|c| match c {
            bb_mcp::tools::Content::Text(t) => json!({"type": "text", "text": t}),
            bb_mcp::tools::Content::Image(png) => json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png)}}),
        })
        .collect()
}

fn api(key: &str, body: &Value) -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(180))
        .build();
    match agent
        .post("https://api.anthropic.com/v1/messages")
        .set("x-api-key", key)
        .set("anthropic-version", "2023-06-01")
        .set("content-type", "application/json")
        .send_json(body.clone())
    {
        Ok(r) => r.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, r)) => {
            let text = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or(text);
            Err(match code {
                401 => "chave da API inválida (confira a chave da Anthropic)".into(),
                429 => format!("limite de uso atingido, tente de novo em instantes ({msg})"),
                _ => format!("erro {code} da API: {msg}"),
            })
        }
        Err(e) => Err(format!("sem conexão com a API: {e}")),
    }
}

/// The agent loop, on a background thread.
fn work(
    key: String,
    model: String,
    mut history: Vec<Value>,
    project: Project,
    tx: Sender<AiEvent>,
) {
    let dir = std::env::temp_dir().join("blockrust-ai");
    let _ = std::fs::create_dir_all(&dir);
    let mut session = bb_mcp::tools::Session::new(dir);
    session.spec = project.extra.get("blockrust_spec").cloned();
    let had_elements = !project.elements.is_empty();
    session.project = Some(project);
    if had_elements {
        // Let the model see what is open before deciding.
        let r = session.call(
            "render_preview",
            json!({"views": ["three_quarter", "front"], "size": 384})
                .as_object()
                .expect("object"),
        );
        if let Some(last) = history.last_mut()
            && let Some(Value::Array(content)) = last.get_mut("content")
        {
            content.push(json!({"type": "text", "text": if session.spec.is_some() { "(O modelo aberto, com spec do Blockrust:)" } else { "(O modelo aberto, feito à mão, sem spec:)" }}));
            content.extend(to_blocks(&r).into_iter().filter(|b| b["type"] == "image"));
        }
    }
    let tools = tool_specs();
    let mut changed = false;
    for _ in 0..24 {
        let body = json!({"model": model, "max_tokens": 4096, "system": SYSTEM, "tools": tools, "messages": history});
        let resp = match api(&key, &body) {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(AiEvent::Error(e));
                return;
            }
        };
        let content = resp.get("content").cloned().unwrap_or_else(|| json!([]));
        history.push(json!({"role": "assistant", "content": content}));
        let mut results = Vec::new();
        for block in content.as_array().into_iter().flatten() {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(t) = block.get("text").and_then(Value::as_str)
                        && !t.trim().is_empty()
                    {
                        let _ = tx.send(AiEvent::Text(t.to_owned()));
                    }
                }
                Some("tool_use") => {
                    let name = block["name"].as_str().unwrap_or("");
                    let _ = tx.send(AiEvent::Status(format!("usando {name}...")));
                    let input = block["input"].as_object().cloned().unwrap_or_default();
                    let r = session.call(name, &input);
                    if !r.is_error && matches!(name, "build_model" | "edit_model") {
                        changed = true;
                    }
                    results.push(json!({"type": "tool_result", "tool_use_id": block["id"], "content": to_blocks(&r), "is_error": r.is_error}));
                }
                _ => {}
            }
        }
        if results.is_empty() || resp.get("stop_reason").and_then(Value::as_str) != Some("tool_use")
        {
            break;
        }
        history.push(json!({"role": "user", "content": results}));
    }
    if changed && let Some(p) = session.project.take() {
        let _ = tx.send(AiEvent::Project(Box::new(p)));
    }
    // Keep the history small for follow-ups: drop images.
    for m in &mut history {
        if let Some(Value::Array(c)) = m.get_mut("content") {
            for b in c.iter_mut() {
                if let Some(Value::Array(inner)) = b.get_mut("content") {
                    inner.retain(|x| x["type"] != "image");
                }
            }
            c.retain(|b| b["type"] != "image");
        }
    }
    let _ = tx.send(AiEvent::Done(history));
}

impl AiPanel {
    pub fn send(&mut self, project: &Project) {
        let text = self.input.trim().to_owned();
        if text.is_empty() || self.busy {
            return;
        }
        if self.key.trim().is_empty() {
            self.status = Some("Cole sua chave da API da Anthropic para usar o assistente.".into());
            return;
        }
        self.lines.push(ChatLine {
            user: true,
            text: text.clone(),
        });
        self.input.clear();
        self.busy = true;
        self.status = Some("pensando...".into());
        let mut history = self.history.clone();
        history.push(json!({"role": "user", "content": [{"type": "text", "text": text}]}));
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let (key, model, project) = (
            self.key.trim().to_owned(),
            MODELS[self.model].0.to_owned(),
            project.clone(),
        );
        std::thread::spawn(move || work(key, model, history, project, tx));
    }

    /// New events since the last frame; a changed model is returned to apply.
    pub fn poll(&mut self) -> Option<Project> {
        let mut out = None;
        let Some(rx) = &self.rx else { return None };
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AiEvent::Status(s) => self.status = Some(s),
                AiEvent::Text(t) => self.lines.push(ChatLine {
                    user: false,
                    text: t,
                }),
                AiEvent::Project(p) => out = Some(*p),
                AiEvent::Done(h) => {
                    self.history = h;
                    self.busy = false;
                    self.status = None;
                }
                AiEvent::Error(e) => {
                    self.lines.push(ChatLine {
                        user: false,
                        text: format!("Erro: {e}"),
                    });
                    self.busy = false;
                    self.status = None;
                }
            }
        }
        if !self.busy {
            self.rx = None;
        }
        out
    }

    pub fn clear(&mut self) {
        if !self.busy {
            self.lines.clear();
            self.history.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_have_anthropic_shape() {
        let t = tool_specs();
        assert_eq!(t.len(), TOOLS.len());
        assert!(t.iter().all(|x| x["input_schema"]["type"] == "object"));
    }
}
