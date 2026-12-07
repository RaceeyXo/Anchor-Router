//! anchor-router: find Stellar anchors that actually work for a given asset.

pub mod http;
pub mod probe;
pub mod strkey;
pub mod toml;

pub use probe::{probe_anchor, AnchorReport, EndpointCheck, EndpointStatus};
