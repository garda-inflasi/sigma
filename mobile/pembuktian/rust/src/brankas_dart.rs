//! Brankas yang dijalankan Dart, di isolate yang membuka SDK.
use flutter_rust_bridge::DartFnFuture;

use crate::inti::Brankas;

type Baca = dyn Fn(String) -> DartFnFuture<Option<String>> + Send + Sync;
type Tulis = dyn Fn(String, String) -> DartFnFuture<bool> + Send + Sync;

pub struct BrankasDart {
    baca: Box<Baca>,
    tulis: Box<Tulis>,
}

impl Brankas for BrankasDart {
    async fn baca(&self, kunci: &str) -> Option<String> {
        (self.baca)(kunci.into()).await
    }
    async fn tulis(&self, kunci: &str, nilai: String) -> bool {
        (self.tulis)(kunci.into(), nilai).await
    }
}

impl BrankasDart {
    pub fn baru(
        baca: impl Fn(String) -> DartFnFuture<Option<String>> + Send + Sync + 'static,
        tulis: impl Fn(String, String) -> DartFnFuture<bool> + Send + Sync + 'static,
    ) -> Self {
        Self { baca: Box::new(baca), tulis: Box::new(tulis) }
    }
}
