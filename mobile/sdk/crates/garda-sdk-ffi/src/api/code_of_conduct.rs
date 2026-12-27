use garda_sdk::domain::code_of_conduct;

use super::error::SdkException;
use super::sdk::Sdk;

#[derive(Debug)]
pub struct CodeOfConductPoint {
    pub title: Option<String>,
    pub text: String,
}

#[derive(Debug)]
pub struct CodeOfConduct {
    pub version: String,
    pub title: String,
    pub points: Vec<CodeOfConductPoint>,
    /// Milliseconds since 1970; `None` while this version is not accepted.
    pub accepted_at: Option<i64>,
}

impl From<code_of_conduct::CodeOfConduct> for CodeOfConduct {
    fn from(code: code_of_conduct::CodeOfConduct) -> Self {
        let points = code.points.into_iter().map(|point| CodeOfConductPoint {
            title: point.title,
            text: point.text,
        });
        Self {
            version: code.version,
            title: code.title,
            points: points.collect(),
            accepted_at: code.accepted_at.map(|time| time.timestamp_millis()),
        }
    }
}

impl Sdk {
    /// `None` when no code of conduct is in force, or none was loaded yet.
    pub async fn cached_code_of_conduct(&self) -> Result<Option<CodeOfConduct>, SdkException> {
        let code = self.composition.load_code_of_conduct.cached(&self.vault).await?;
        Ok(code.map(Into::into))
    }

    pub async fn load_code_of_conduct(&self) -> Result<Option<CodeOfConduct>, SdkException> {
        let code = self.composition.load_code_of_conduct.execute(&self.vault).await?;
        Ok(code.map(Into::into))
    }

    /// Works offline; sent before any price.
    pub async fn accept_code_of_conduct(&self, version: String) -> Result<(), SdkException> {
        let use_case = &self.composition.accept_code_of_conduct;
        Ok(use_case.execute(&self.vault, &version).await?)
    }
}
