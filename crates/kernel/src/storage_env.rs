//! Chooses the object-storage bucket of the running environment (`dev` | `staging` | `prod`).
//!
//! `DEPLOY_ENV` names the environment, and `S3_<NAME>_<DEV|STAGING|PROD>` overrides the shared
//! `S3_<NAME>`. `APP_ENV` cannot serve here: staging runs with `APP_ENV=production` to get the same
//! security checks as production.
//!
//! When environments have to share one bucket, `S3_BUCKET_DEV=<bucket>/<root>` gives dev a root folder of its own. The
//! stores open that folder as if it were a bucket, so no key can point outside it.
//!
//! A mistake must stop the service. Falling back to another bucket would silently mix the data of two
//! environments, which use identical object keys.

use crate::error::KernelError;
use crate::secret::SecretString;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeployEnv {
    Dev,
    Staging,
    Prod,
}

impl DeployEnv {
    pub const ALL: [Self; 3] = [Self::Dev, Self::Staging, Self::Prod];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Staging => "staging",
            Self::Prod => "prod",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Dev => "DEV",
            Self::Staging => "STAGING",
            Self::Prod => "PROD",
        }
    }

    fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw.to_ascii_lowercase().as_str() {
            "dev" | "development" => Ok(Self::Dev),
            "staging" => Ok(Self::Staging),
            "prod" | "production" => Ok(Self::Prod),
            other => Err(KernelError::Validation(format!(
                "DEPLOY_ENV '{other}' tidak dikenal; isi dev, staging, atau prod"
            ))),
        }
    }
}

/// Object-storage settings of the active environment. Empty strings mean "not configured".
#[derive(Debug, Clone)]
pub struct S3Env {
    /// `None` when only the shared `S3_BUCKET` is used and the environment was not named.
    pub deploy_env: Option<DeployEnv>,
    pub endpoint: String,
    pub region: String,
    /// Bucket, or `<bucket>/<root>`; see [`split_bucket`].
    pub bucket: String,
    pub access_key_id: SecretString,
    pub secret_access_key: SecretString,
}

/// Bucket name and root folder of `<bucket>[/<root>]`.
pub fn split_bucket(location: &str) -> (&str, Option<&str>) {
    match location.split_once('/') {
        Some((bucket, root)) => (bucket, Some(root)),
        None => (location, None),
    }
}

/// Folders every environment writes at its root; as a root of their own they would mix with another environment.
const DATA_FOLDERS: [&str; 7] = ["raw", "silver", "gold", "models", "memory", "curated", "_shadow"];

fn check_root(location: &str) -> Result<(), KernelError> {
    let (bucket, root) = split_bucket(location);
    let simple = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    match root {
        Some(root) if bucket.is_empty() || !simple(root) || DATA_FOLDERS.contains(&root) => {
            Err(KernelError::Validation(format!(
                "akar bucket '{root}' tidak valid; pakai satu nama folder seperti 'dev', bukan folder data"
            )))
        }
        _ => Ok(()),
    }
}

impl S3Env {
    pub fn from_process_env() -> Result<Self, KernelError> {
        Self::resolve(|key| std::env::var(key).ok())
    }

    pub fn resolve(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, KernelError> {
        let get = |key: &str| lookup(key).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let bucket_of = |env: DeployEnv| get(&format!("S3_BUCKET_{}", env.suffix()));

        let per_env: Vec<(DeployEnv, String)> =
            DeployEnv::ALL.into_iter().filter_map(|env| Some((env, bucket_of(env)?))).collect();
        for (i, (a, bucket)) in per_env.iter().enumerate() {
            if let Some((b, _)) = per_env[i + 1..].iter().find(|(_, other)| other == bucket) {
                return Err(KernelError::Validation(format!(
                    "S3_BUCKET_{} dan S3_BUCKET_{} menunjuk bucket yang sama; tiap lingkungan butuh bucket sendiri",
                    a.suffix(),
                    b.suffix()
                )));
            }
        }

        let hardened = get("APP_ENV")
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "prod" | "production"));
        let deploy_env = match get("DEPLOY_ENV") {
            Some(raw) => Some(DeployEnv::parse(&raw)?),
            None if !hardened => Some(DeployEnv::Dev),
            None if per_env.is_empty() => None,
            None => {
                return Err(KernelError::Validation(
                    "DEPLOY_ENV wajib diisi (staging atau prod) bila S3_BUCKET_<LINGKUNGAN> dipakai".into(),
                ));
            }
        };

        // A laptop that says "staging" would overwrite the data of the real staging server.
        if let Some(env @ (DeployEnv::Staging | DeployEnv::Prod)) = deploy_env
            && !hardened
        {
            return Err(KernelError::Validation(format!(
                "DEPLOY_ENV={0} hanya untuk server (APP_ENV=production); mesin pengembangan memakai DEPLOY_ENV=dev \
                 dengan S3_BUCKET_DEV sendiri, atau <bucket>/dev bila bucket masih berbagi",
                env.as_str()
            )));
        }

        if let Some(env) = deploy_env
            && !per_env.is_empty()
            && bucket_of(env).is_none()
        {
            return Err(KernelError::Validation(format!(
                "DEPLOY_ENV={} tetapi S3_BUCKET_{} kosong",
                env.as_str(),
                env.suffix()
            )));
        }

        let own = |name: &str| deploy_env.and_then(|env| get(&format!("{name}_{}", env.suffix())));
        if let Some(env) = deploy_env
            && own("S3_ACCESS_KEY_ID").is_some() != own("S3_SECRET_ACCESS_KEY").is_some()
        {
            return Err(KernelError::Validation(format!(
                "S3_ACCESS_KEY_ID_{0} dan S3_SECRET_ACCESS_KEY_{0} harus diisi berpasangan",
                env.suffix()
            )));
        }

        let bucket = own("S3_BUCKET").or_else(|| get("S3_BUCKET")).unwrap_or_default();
        check_root(&bucket)?;

        let pick = |name: &str| own(name).or_else(|| get(name)).unwrap_or_default();
        Ok(Self {
            deploy_env,
            endpoint: pick("S3_ENDPOINT"),
            region: get("S3_REGION").unwrap_or_else(|| "auto".into()),
            bucket,
            access_key_id: SecretString::new(pick("S3_ACCESS_KEY_ID")),
            secret_access_key: SecretString::new(pick("S3_SECRET_ACCESS_KEY")),
        })
    }

    pub fn is_configured(&self) -> bool {
        !(self.endpoint.is_empty()
            || self.bucket.is_empty()
            || self.access_key_id.is_empty()
            || self.secret_access_key.is_empty())
    }

    /// Environment name for logs.
    pub fn env_label(&self) -> &'static str {
        self.deploy_env.map_or("belum diisi", DeployEnv::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARED: &[(&str, &str)] = &[
        ("S3_ENDPOINT", "https://r2"),
        ("S3_BUCKET", "lama"),
        ("S3_ACCESS_KEY_ID", "ak"),
        ("S3_SECRET_ACCESS_KEY", "sk"),
    ];

    fn resolve(extra: &[(&str, &str)]) -> Result<S3Env, KernelError> {
        let all = [SHARED, extra].concat();
        S3Env::resolve(|key| all.iter().rev().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_string()))
    }

    fn error(extra: &[(&str, &str)]) -> String {
        resolve(extra).err().map(|e| e.to_string()).unwrap_or_default()
    }

    const THREE: &[(&str, &str)] =
        &[("S3_BUCKET_DEV", "d"), ("S3_BUCKET_STAGING", "s"), ("S3_BUCKET_PROD", "p")];

    #[test]
    fn each_environment_gets_its_own_bucket() {
        for (name, bucket) in [("dev", "d"), ("staging", "s"), ("prod", "p"), ("production", "p")] {
            // Staging and production share the hardened APP_ENV.
            let cfg = resolve(&[THREE, &[("APP_ENV", "production"), ("DEPLOY_ENV", name)]].concat());
            assert_eq!(cfg.map(|c| c.bucket).ok().as_deref(), Some(bucket), "{name}");
        }
        let dev = resolve(THREE).map(|c| (c.bucket, c.deploy_env)).ok();
        assert_eq!(dev, Some(("d".into(), Some(DeployEnv::Dev))), "tanpa DEPLOY_ENV, mesin dev memakai dev");
    }

    #[test]
    fn shared_bucket_still_works_until_environments_are_split() {
        // Empty per-environment lines, as in a freshly copied template, count as absent.
        let cfg = resolve(&[("S3_BUCKET_DEV", ""), ("APP_ENV", "production")]).ok();
        assert_eq!(cfg.map(|c| (c.bucket, c.deploy_env)), Some(("lama".into(), None)));
    }

    #[test]
    fn misconfiguration_never_falls_back_to_another_bucket() {
        assert!(error(&[("APP_ENV", "production"), ("DEPLOY_ENV", "prod"), ("S3_BUCKET_DEV", "d")]).contains("S3_BUCKET_PROD kosong"));
        assert!(error(&[("APP_ENV", "production"), ("S3_BUCKET_PROD", "p")]).contains("DEPLOY_ENV wajib"));
        assert!(error(&[("DEPLOY_ENV", "produksi")]).contains("tidak dikenal"));
        assert!(error(&[("S3_BUCKET_DEV", "x"), ("S3_BUCKET_PROD", "x")]).contains("bucket yang sama"));
        assert!(error(&[("S3_ACCESS_KEY_ID_DEV", "ak2")]).contains("berpasangan"));
    }

    #[test]
    fn a_development_machine_never_opens_the_bucket_of_a_server() {
        for name in ["staging", "prod"] {
            for app_env in ["", "development"] {
                let text = error(&[THREE, &[("APP_ENV", app_env), ("DEPLOY_ENV", name)]].concat());
                assert!(text.contains("hanya untuk server"), "{name}/{app_env}: {text}");
            }
        }
        // The bucket of staging named as the one of dev, or none for dev at all.
        assert!(error(&[("S3_BUCKET_DEV", "s"), ("S3_BUCKET_STAGING", "s")]).contains("bucket yang sama"));
        assert!(error(&[("DEPLOY_ENV", "dev"), ("S3_BUCKET_STAGING", "s")]).contains("S3_BUCKET_DEV kosong"));
    }

    #[test]
    fn dev_may_share_the_bucket_only_with_a_root_of_its_own() {
        let dev = resolve(&[("DEPLOY_ENV", "dev"), ("S3_BUCKET_DEV", "s/dev"), ("S3_BUCKET_STAGING", "s")]);
        assert_eq!(dev.map(|c| c.bucket).ok().as_deref(), Some("s/dev"));
        assert_eq!((split_bucket("s/dev"), split_bucket("s")), (("s", Some("dev")), ("s", None)));
        for bad in ["s/", "s/raw", "s/gold", "s/a/b", "s/..", "/dev"] {
            assert!(error(&[("S3_BUCKET_DEV", bad)]).contains("akar bucket"), "{bad}");
        }
    }

    #[test]
    fn own_credentials_win_and_stay_out_of_logs() {
        let cfg = resolve(&[
            ("APP_ENV", "production"),
            ("DEPLOY_ENV", "staging"),
            ("S3_BUCKET_STAGING", "s"),
            ("S3_ACCESS_KEY_ID_STAGING", "ak-s"),
            ("S3_SECRET_ACCESS_KEY_STAGING", "rahasia-s"),
            ("S3_SECRET_ACCESS_KEY_PROD", "rahasia-p"),
        ]);
        let Ok(cfg) = cfg else { panic!("harus valid") };
        assert_eq!((cfg.access_key_id.expose(), cfg.secret_access_key.expose()), ("ak-s", "rahasia-s"));
        assert_eq!(cfg.endpoint, "https://r2", "yang tidak dibedakan memakai nilai bersama");
        assert!(!format!("{cfg:?}").contains("rahasia"));
    }
}
