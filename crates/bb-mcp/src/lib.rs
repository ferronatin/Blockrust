//! Blockrust for AI agents: a declarative low-poly model spec, a builder
//! that turns it into Blockbench projects with palette textures and
//! animations, previews rendered on the GPU (or a software rasterizer), and
//! an MCP server exposing all of it to Claude, ChatGPT and other clients.

pub mod obj;
pub mod palette;
pub mod server;
pub mod spec;
pub mod tools;
