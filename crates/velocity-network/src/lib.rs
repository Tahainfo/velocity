//! Network layer: policy enforcement (SSRF / DNS rebinding / redirects),
//! HTTP client construction and resource inspection.

pub mod client;
pub mod inspect;
pub mod page;
pub mod policy;

pub use client::{
    build_client, is_stale_connection, map_reqwest_error, send_idempotent, ClientConfig,
};
pub use inspect::{inspect, inspect_open};
pub use page::shows_foreign_frame;
pub use policy::NetworkPolicy;
