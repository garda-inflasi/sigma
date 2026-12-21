//! Executive dashboard read-model port (#09) — clean domain naming (no `g1` wave naming).

use async_trait::async_trait;
use kernel::KernelError;
use serde_json::Value;

#[async_trait]
pub trait EksekutifReadPort: Send + Sync {
    async fn ringkasan_eksekutif(&self, wilayah: Option<&str>) -> Result<Value, KernelError>;
}
