//! `hold-mcp.exe`: the MCP server agents launch, on stdin and stdout. It passes their calls to
//! the Hold that runs, or that it starts, over its named pipe ([`link`]), and writes paths as the
//! agent does ([`paths`]). It never touches the files itself.

pub mod link;
pub mod paths;
pub mod tools;
