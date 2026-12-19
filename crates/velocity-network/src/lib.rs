//! Network layer: policy enforcement (SSRF / DNS rebinding / redirects),
//! HTTP client construction and resource inspection.

pub mod client;
pub mod inspect;
pub mod policy;

pub use client::{build_client, map_reqwest_error, ClientConfig};
pub use inspect::inspect;
pub use policy::NetworkPolicy;
