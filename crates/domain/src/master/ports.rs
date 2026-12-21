//! Active outbound repository port for master data (#04).

use async_trait::async_trait;
use kernel::KernelError;
use uuid::Uuid;

use super::domain::UsulanPerubahan;

#[async_trait]
pub trait MasterRepository: Send + Sync {
    async fn get_usulan(&self, id: Uuid) -> Result<Option<UsulanPerubahan>, KernelError>;
    async fn save_usulan(&self, usulan: &UsulanPerubahan) -> Result<(), KernelError>;
}
