//! Concrete `ProfileService` validating E.164 phone numbers and password strength.

use kernel::KernelError;

use super::super::domain::auth::validate_password_strength;
use super::super::domain::profile::validate_e164_phone;

#[derive(Debug, Default, Clone, Copy)]
pub struct ProfileService;

impl ProfileService {
    pub fn validate_phone(&self, raw: &str) -> Result<String, KernelError> {
        validate_e164_phone(raw)
    }

    pub fn validate_new_password(&self, password: &str) -> Result<(), KernelError> {
        validate_password_strength(password)
    }
}
